//! Tree-walking evaluator.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crate::ast::*;
use crate::runtime::{Runtime, TestOutcome, TestStatus};
use crate::value::{
    ArrayObj, Class, Env, ExObj, ExVal, HashObj, Method, ObjObj, ProcKind, ProcObj, RangeObj,
    RtResult, RubyMethod, StrObj, Value, Vis, float_to_s, inspect_string,
};

#[derive(Debug, Clone)]
pub enum Flow {
    Error(Value),
    Return(Value),
    Break(Value),
    Next(Value),
    Redo,
    Retry,
}

pub struct Frame {
    pub self_val: Value,
    pub defining_class: Class,
    pub block: Option<Rc<ProcObj>>,
    pub method_name: String,
    pub method_class: Option<Class>,
    pub args: Vec<Value>,
    pub is_method: bool,
    pub singleton_for: Option<Value>,
    /// Lexical class for constants and class variables, when it differs from
    /// the definition target (a `class_eval` block reads constants from where
    /// it was written, not from the receiver).
    pub const_scope: Option<Class>,
    /// For a block/proc body, the default method visibility where it was
    /// written; a `def` inside it keeps that visibility when it runs later.
    pub block_vis: Option<Vis>,
}

pub struct Interp {
    pub rt: Rc<RefCell<Runtime>>,
    pub frames: Vec<Frame>,
    pub output: String,
    depth: usize,
    /// Depth of reentrant `#method_missing` dispatch, bounded to turn runaway
    /// recursion into `SystemStackError` instead of a native stack overflow.
    dispatch_depth: usize,
    /// Default visibility for method definitions in the current class bodies.
    vis_stack: Vec<VisScope>,
    /// Cached `->{}` procs keyed by (environment, literal) so that a lambda
    /// literal re-evaluated in the same environment yields the same object.
    lambda_cache: HashMap<(usize, usize), Value>,
    /// Remaining evaluator steps for this call, when a budget is set.
    steps_left: Option<u64>,
    /// Wall-clock deadline for this call, when a timeout is set.
    deadline: Option<Instant>,
    /// Counts evaluator steps between clock checks.
    clock: u32,
    max_depth: usize,
    /// Maximum length of a single String, in bytes.
    max_string_bytes: Option<usize>,
    /// Maximum number of elements in an Array or entries in a Hash.
    max_collection_len: Option<usize>,
}

#[derive(Clone, Copy)]
struct VisScope {
    singleton: bool,
    vis: Vis,
}

impl Interp {
    pub fn new(rt: Rc<RefCell<Runtime>>) -> Interp {
        let (steps_left, deadline, max_depth, max_string_bytes, max_collection_len) = {
            let r = rt.borrow();
            (
                r.limits.max_steps,
                r.limits.timeout.map(|t| Instant::now() + t),
                r.limits.max_depth.unwrap_or(1200),
                r.limits.max_string_bytes,
                r.limits.max_collection_len,
            )
        };
        Interp {
            rt,
            frames: Vec::new(),
            output: String::new(),
            depth: 0,
            dispatch_depth: 0,
            vis_stack: Vec::new(),
            lambda_cache: HashMap::new(),
            steps_left,
            deadline,
            clock: 0,
            max_depth,
            max_string_bytes,
            max_collection_len,
        }
    }

    /// Reject a String longer than the configured cap before it is allocated.
    pub fn check_string_size(&mut self, len: usize) -> Result<(), Flow> {
        if let Some(max) = self.max_string_bytes
            && len > max
        {
            return Err(self.raise_exc(
                "NoMemoryError",
                format!("string length {len} exceeds the configured limit of {max} bytes"),
            ));
        }
        Ok(())
    }

    /// Reject an Array/Hash longer than the configured cap before it grows.
    pub fn check_collection_size(&mut self, len: usize) -> Result<(), Flow> {
        if let Some(max) = self.max_collection_len
            && len > max
        {
            return Err(self.raise_exc(
                "NoMemoryError",
                format!("collection length {len} exceeds the configured limit of {max}"),
            ));
        }
        Ok(())
    }

    /// Account for one evaluator step, enforcing the configured budget.
    #[inline]
    pub fn tick(&mut self) -> Result<(), Flow> {
        if let Some(left) = self.steps_left {
            if left == 0 {
                return Err(self.timeout_flow());
            }
            self.steps_left = Some(left - 1);
        }
        if self.deadline.is_some() {
            self.clock += 1;
            if self.clock >= 2048 {
                self.clock = 0;
                if Instant::now() >= self.deadline.unwrap() {
                    return Err(self.timeout_flow());
                }
            }
        }
        Ok(())
    }

    fn timeout_flow(&mut self) -> Flow {
        self.raise_exc("TimeoutError", "execution expired")
    }

    pub fn run_program(&mut self, nodes: &[Node]) -> RtResult {
        let (main, object_class) = {
            let rt = self.rt.borrow();
            (rt.main.clone(), rt.object_class.clone())
        };
        self.frames.push(Frame {
            self_val: main,
            defining_class: object_class,
            block: None,
            method_name: "<main>".into(),
            method_class: None,
            args: Vec::new(),
            is_method: false,
            singleton_for: None,
            const_scope: None,
            block_vis: None,
        });
        let env = Env::root();
        let r = self.eval_nodes(nodes, &env);
        self.frames.pop();
        match r {
            Err(Flow::Return(v)) => Ok(v),
            other => other,
        }
    }

    pub fn call_function(&mut self, name: &str, args: Vec<Value>) -> RtResult {
        let (main, object_class) = {
            let rt = self.rt.borrow();
            (rt.main.clone(), rt.object_class.clone())
        };
        self.frames.push(Frame {
            self_val: main.clone(),
            defining_class: object_class,
            block: None,
            method_name: "<main>".into(),
            method_class: None,
            args: Vec::new(),
            is_method: false,
            singleton_for: None,
            const_scope: None,
            block_vis: None,
        });
        let r = self.send(main, name, args, None);
        self.frames.pop();
        match r {
            Err(Flow::Return(v)) => Ok(v),
            other => other,
        }
    }

    // ----- frame helpers --------------------------------------------------

    pub fn frame(&self) -> &Frame {
        self.frames.last().expect("interpreter has no active frame")
    }

    pub fn self_value(&self) -> Value {
        self.frame().self_val.clone()
    }

    pub fn defining_class(&self) -> Class {
        self.frame().defining_class.clone()
    }

    /// The class whose lexical scope answers constants and class variables for
    /// the current frame.
    pub fn const_class(&self) -> Class {
        let f = self.frame();
        f.const_scope
            .clone()
            .unwrap_or_else(|| f.defining_class.clone())
    }

    pub fn current_block(&self) -> Option<Rc<ProcObj>> {
        self.frame().block.clone()
    }

    /// The nearest enclosing method's name/owner, used for `super` inside
    /// blocks.
    fn nearest_super(&self) -> (Option<String>, Option<Class>) {
        for f in self.frames.iter().rev() {
            if f.is_method {
                return (Some(f.method_name.clone()), f.method_class.clone());
            }
        }
        (None, None)
    }

    pub fn respond_to(&self, recv: &Value, name: &str) -> bool {
        if let Value::Obj(o) = recv
            && o.borrow().singleton_methods.contains_key(name)
        {
            return true;
        }
        if let Value::Str(s) = recv
            && s.borrow().singleton_methods.contains_key(name)
        {
            return true;
        }
        if let Value::Proc(p) = recv
            && p.singleton_methods.borrow().contains_key(name)
        {
            return true;
        }
        if let Value::Hash(h) = recv
            && h.borrow().singleton_methods.contains_key(name)
        {
            return true;
        }
        if let Value::Class(c) = recv
            && self.rt.borrow().find_singleton_method(c, name).is_some()
        {
            return true;
        }
        let class = self.rt.borrow().class_of(recv);
        self.rt.borrow().lookup_method(&class, name).is_some()
    }

    pub fn write_out(&mut self, s: &str) {
        self.output.push_str(s);
    }

    /// Locate `#method_missing` for `recv` (a singleton one first, then the
    /// class ancestry).
    fn find_method_missing(&self, recv: &Value) -> Option<(Method, Option<Class>)> {
        match recv {
            Value::Obj(o) => {
                if let Some(m) = o.borrow().singleton_methods.get("method_missing") {
                    return Some((m.clone(), None));
                }
            }
            Value::Str(s) => {
                if let Some(m) = s.borrow().singleton_methods.get("method_missing") {
                    return Some((m.clone(), None));
                }
            }
            Value::Proc(p) => {
                if let Some(m) = p.singleton_methods.borrow().get("method_missing") {
                    return Some((m.clone(), None));
                }
            }
            Value::Hash(h) => {
                if let Some(m) = h.borrow().singleton_methods.get("method_missing") {
                    return Some((m.clone(), None));
                }
            }
            _ => {}
        }
        let class = self.rt.borrow().class_of(recv);
        self.rt
            .borrow()
            .find_method(&class, "method_missing")
            .map(|(m, o)| (m, Some(o)))
    }

    // ----- evaluation -----------------------------------------------------

    pub fn eval_nodes(&mut self, nodes: &[Node], env: &Rc<Env>) -> RtResult {
        let mut last = Value::Nil;
        for n in nodes {
            last = self.eval(n, env)?;
        }
        Ok(last)
    }

    pub fn eval(&mut self, node: &Node, env: &Rc<Env>) -> RtResult {
        self.depth += 1;
        if self.depth > self.max_depth {
            self.depth -= 1;
            return Err(self.raise_exc("SystemStackError", "stack level too deep"));
        }
        if let Err(f) = self.tick() {
            self.depth -= 1;
            return Err(f);
        }
        let result = self.eval_inner(node, env);
        self.depth -= 1;
        result
    }

    fn eval_inner(&mut self, node: &Node, env: &Rc<Env>) -> RtResult {
        match node {
            Node::Nil => Ok(Value::Nil),
            Node::True => Ok(Value::Bool(true)),
            Node::False => Ok(Value::Bool(false)),
            Node::SelfVal => Ok(self.self_value()),
            Node::Int(i) => Ok(Value::Int(*i)),
            Node::Float(f) => Ok(Value::Float(*f)),
            Node::Symbol(s) => Ok(Value::symbol(s.clone())),
            Node::Str(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrPart::Lit(t) => s.push_str(t),
                        StrPart::Interp(e) => {
                            let v = self.eval(e, env)?;
                            s.push_str(&self.to_s_value(&v)?);
                        }
                    }
                }
                Ok(Value::string_from_literal(s))
            }
            Node::Array(items) => {
                let mut out = Vec::new();
                for item in items {
                    match item {
                        Arg::Pos(n) => out.push(self.eval(n, env)?),
                        Arg::Splat(n) => {
                            let v = self.eval(n, env)?;
                            out.extend(self.splat_values(&v)?);
                        }
                        Arg::BlockPass(_) => {
                            return Err(
                                self.raise_exc("SyntaxError", "block argument in array literal")
                            );
                        }
                    }
                }
                Ok(Value::array(out))
            }
            Node::Hash(pairs) | Node::KwHash(pairs) => {
                let keywords = matches!(node, Node::KwHash(_));
                let h = Rc::new(RefCell::new(HashObj {
                    entries: Vec::new(),
                    default: None,
                    frozen: false,
                    class: None,
                    ivars: std::collections::HashMap::new(),
                    default_proc: None,
                    compare_by_identity: false,
                    keywords,
                    singleton_methods: std::collections::HashMap::new(),
                }));
                for (k, v) in pairs {
                    let kv = self.eval(k, env)?;
                    let vv = self.eval(v, env)?;
                    self.hash_set(&h, kv, vv)?;
                }
                Ok(Value::Hash(h))
            }
            Node::HashSplat(entries) => {
                let h = Rc::new(RefCell::new(HashObj {
                    keywords: false,
                    entries: Vec::new(),
                    default: None,
                    frozen: false,
                    class: None,
                    ivars: std::collections::HashMap::new(),
                    default_proc: None,
                    compare_by_identity: false,
                    singleton_methods: std::collections::HashMap::new(),
                }));
                for entry in entries {
                    match entry {
                        HashEntry::Pair(k, v) => {
                            let kv = self.eval(k, env)?;
                            let vv = self.eval(v, env)?;
                            self.hash_set(&h, kv, vv)?;
                        }
                        HashEntry::Splat(e) => {
                            let v = self.eval(e, env)?;
                            match v {
                                Value::Hash(other) => {
                                    for (k, val) in other.borrow().entries.clone() {
                                        self.hash_set(&h, k, val)?;
                                    }
                                }
                                _ => {
                                    return Err(self.type_error(format!(
                                        "no implicit conversion of {} into Hash",
                                        self.describe(&v)
                                    )));
                                }
                            }
                        }
                    }
                }
                Ok(Value::Hash(h))
            }
            Node::Range(a, b, excl) => {
                let av = self.eval(a, env)?;
                let bv = self.eval(b, env)?;
                let is_nan = |v: &Value| matches!(v, Value::Float(f) if f.is_nan());
                if !av.is_nil() && !bv.is_nil() && (is_nan(&av) || is_nan(&bv)) {
                    return Err(self.argument_error("bad value for range"));
                }
                Ok(Value::Range(Rc::new(RangeObj {
                    begin: av,
                    end: bv,
                    exclude_end: *excl,
                    class: None,
                })))
            }
            Node::Var(kind, name) => self.read_var(*kind, name, env),
            Node::Const(scope, name) => {
                let scope_val = match scope {
                    Some(e) => Some(self.eval(e, env)?),
                    None => None,
                };
                // A qualified lookup of a private constant is refused, unless
                // the class has its own const_missing to answer it.
                if let Some(Value::Class(sc)) = &scope_val {
                    let owner = self.rt.borrow().const_owner(sc, name);
                    if let Some(owner) = owner {
                        let private = owner.borrow().private_constants.contains(name);
                        if private {
                            let scope_val = scope_val.clone().unwrap();
                            if self.respond_to(&scope_val, "const_missing") {
                                return self.send(
                                    scope_val,
                                    "const_missing",
                                    vec![Value::symbol(name.clone())],
                                    None,
                                );
                            }
                            let full = format!("{}::{}", owner.borrow().name, name);
                            return Err(self.raise_named_error(
                                "NameError",
                                format!("private constant {full} referenced"),
                                name,
                            ));
                        }
                    }
                }
                match self.lookup_const(scope_val.as_ref(), name) {
                    Some(v) => Ok(v),
                    None => {
                        let owner = match &scope_val {
                            Some(Value::Class(c)) => c.clone(),
                            _ => self.const_class(),
                        };
                        let owner_val = Value::Class(owner);
                        if self.respond_to(&owner_val, "const_missing") {
                            return self.send(
                                owner_val,
                                "const_missing",
                                vec![Value::symbol(name.clone())],
                                None,
                            );
                        }
                        Err(self.raise_exc("NameError", format!("uninitialized constant {name}")))
                    }
                }
            }
            Node::Asgn(target, value) => {
                let v = self.eval(value, env)?;
                self.assign_node(target, v.clone(), env)?;
                Ok(v)
            }
            Node::MultiAsgn(targets, rhs) => {
                let values = match rhs {
                    Some(r) => self.eval(r, env)?,
                    None => Value::Nil,
                };
                let elems = match &values {
                    Value::Array(a) => a.borrow().elems.clone(),
                    other => vec![other.clone()],
                };
                self.assign_multi(targets, &elems, env)?;
                Ok(values)
            }
            Node::OpAsgn(target, op, value) => self.eval_op_assign(target, op, value, env),
            Node::BinOp(lhs, op, rhs) => {
                let l = self.eval(lhs, env)?;
                let r = self.eval(rhs, env)?;
                self.send(l, op, vec![r], None)
            }
            Node::UnOp(op, inner) => {
                let v = self.eval(inner, env)?;
                match op.as_str() {
                    "-" => self.send(v, "-@", Vec::new(), None),
                    "+" => self.send(v, "+@", Vec::new(), None),
                    "~" => self.send(v, "~", Vec::new(), None),
                    "!" => Ok(Value::Bool(!v.truthy())),
                    "*" => Ok(v),
                    "&" => Ok(v),
                    _ => Err(self.raise_exc("SyntaxError", format!("unknown unary {op}"))),
                }
            }
            Node::Not(inner) => {
                let v = self.eval(inner, env)?;
                Ok(Value::Bool(!v.truthy()))
            }
            Node::And(a, b) => {
                let l = self.eval(a, env)?;
                if l.truthy() { self.eval(b, env) } else { Ok(l) }
            }
            Node::Or(a, b) => {
                let l = self.eval(a, env)?;
                if l.truthy() { Ok(l) } else { self.eval(b, env) }
            }
            Node::If(cond, then_body, else_body) => {
                if self.eval(cond, env)?.truthy() {
                    self.eval_nodes(then_body, env)
                } else {
                    self.eval_nodes(else_body, env)
                }
            }
            Node::While { cond, body, until } => self.eval_while(cond, body, *until, env),
            Node::For { vars, iter, body } => self.eval_for(vars, iter, body, env),
            Node::Case {
                subject,
                whens,
                else_body,
            } => self.eval_case(subject.as_deref(), whens, else_body, env),
            Node::Def {
                name,
                params,
                body,
                singleton,
                receiver,
            } => self.eval_def(name, params, body, *singleton, receiver.as_deref(), env),
            Node::ClassDef {
                path,
                superclass,
                body,
                is_module,
                absolute,
                scope,
            } => self.eval_class(
                path,
                superclass.as_deref(),
                body,
                *is_module,
                *absolute,
                scope.as_deref(),
                env,
            ),
            Node::SingletonClass { target, body } => {
                let t = self.eval(target, env)?;
                let dclass = match &t {
                    Value::Class(c) => c.clone(),
                    _ => self.rt.borrow().class_of(&t),
                };
                self.frames.push(Frame {
                    self_val: t.clone(),
                    defining_class: dclass,
                    block: None,
                    method_name: "<singleton class>".into(),
                    method_class: None,
                    args: Vec::new(),
                    is_method: false,
                    singleton_for: Some(t.clone()),
                    const_scope: match &t {
                        Value::Class(c) => Some(c.clone()),
                        _ => None,
                    },
                    block_vis: None,
                });
                let cenv = Env::root();
                self.vis_stack.push(VisScope {
                    singleton: true,
                    vis: Vis::Public,
                });
                let r = if body.is_empty() {
                    Ok(Value::Nil)
                } else {
                    self.eval_nodes(body, &cenv)
                };
                self.vis_stack.pop();
                self.frames.pop();
                r
            }
            Node::DynSymbol(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrPart::Lit(t) => s.push_str(t),
                        StrPart::Interp(e) => {
                            let v = self.eval(e, env)?;
                            s.push_str(&self.to_s_value(&v)?);
                        }
                    }
                }
                Ok(Value::symbol(s))
            }
            Node::Return(v) => {
                let val = match v {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                Err(Flow::Return(val))
            }
            Node::Break(v) => {
                let val = match v {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                Err(Flow::Break(val))
            }
            Node::Next(v) => {
                let val = match v {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                Err(Flow::Next(val))
            }
            Node::Redo => Err(Flow::Redo),
            Node::Retry => Err(Flow::Retry),
            Node::Yield(args) => {
                let block = self.current_block();
                match block {
                    None => Err(self.raise_exc("LocalJumpError", "no block given (yield)")),
                    Some(b) => {
                        let argv = self.eval_args(args, env)?;
                        self.invoke_block(&b, argv)
                    }
                }
            }
            Node::Super {
                args,
                block,
                forward,
            } => self.eval_super(args, block.as_ref(), *forward, env),
            Node::Call {
                recv,
                name,
                args,
                block,
                safe_nav,
            } => {
                let receiver = match recv {
                    Some(r) => self.eval(r, env)?,
                    None => self.self_value(),
                };
                if *safe_nav && receiver.is_nil() {
                    return Ok(Value::Nil);
                }
                if recv.is_some() {
                    self.check_call_visibility(&receiver, name)?;
                }
                let argv = self.eval_args(args, env)?;
                let blk = self.eval_block_arg(args, block.as_ref(), env)?;
                self.send(receiver, name, argv, blk)
            }
            Node::Lambda(lit) => {
                let key = (Rc::as_ptr(env) as usize, lit as *const BlockLit as usize);
                if let Some(Value::Proc(p)) = self.lambda_cache.get(&key) {
                    return Ok(Value::Proc(p.clone()));
                }
                let (sn, sc) = self.nearest_super();
                let p = ProcObj::from_lambda(
                    lit,
                    env.clone(),
                    self.self_value(),
                    self.defining_class(),
                    self.current_block(),
                    sn,
                    sc,
                    Some(self.const_class()),
                    Some(self.current_vis(false)),
                );
                self.lambda_cache.insert(key, Value::Proc(p.clone()));
                Ok(Value::Proc(p))
            }
            Node::Index(recv, args) => {
                let receiver = self.eval(recv, env)?;
                let argv = self.eval_args(args, env)?;
                self.send(receiver, "[]", argv, None)
            }
            Node::Begin {
                body,
                rescues,
                else_body,
                ensure,
            } => self.eval_begin(body, rescues, else_body, ensure, env),
            Node::Defined(e) => Ok(self.eval_defined(e, env)),
            Node::Alias(new, old) => {
                let class = self.defining_class();
                let found = {
                    let rt = self.rt.borrow();
                    rt.find_method(&class, old).map(|(m, _)| m)
                };
                match found {
                    Some(m) => {
                        class.borrow_mut().methods.insert(new.clone(), m);
                        Ok(Value::Nil)
                    }
                    None => {
                        let msg = format!("undefined method `{old}' for alias");
                        Err(self.raise_exc("NameError", msg))
                    }
                }
            }
            Node::Undef(names) => {
                let target = self.frame().singleton_for.clone();
                let class = self.defining_class();
                for name in names {
                    match &target {
                        Some(Value::Class(c)) => {
                            let exists = self.rt.borrow().find_singleton_method(c, name).is_some();
                            if !exists {
                                return Err(self.raise_exc(
                                    "NameError",
                                    format!("undefined method `{name}' for class"),
                                ));
                            }
                            let mut b = c.borrow_mut();
                            b.singleton_methods.remove(name);
                            b.singleton_undef_methods.insert(name.clone());
                        }
                        Some(Value::Obj(o)) => {
                            o.borrow_mut().singleton_methods.remove(name);
                        }
                        Some(Value::Hash(h)) => {
                            h.borrow_mut().singleton_methods.remove(name);
                        }
                        _ => {
                            let exists = self.rt.borrow().find_method(&class, name).is_some();
                            if !exists {
                                return Err(self.raise_exc(
                                    "NameError",
                                    format!("undefined method `{name}' for class"),
                                ));
                            }
                            let mut b = class.borrow_mut();
                            b.methods.remove(name);
                            b.undef_methods.insert(name.clone());
                        }
                    }
                }
                Ok(Value::Nil)
            }
        }
    }

    fn eval_args(&mut self, args: &[Arg], env: &Rc<Env>) -> Result<Vec<Value>, Flow> {
        let mut out = Vec::new();
        for a in args {
            match a {
                Arg::Pos(n) => out.push(self.eval(n, env)?),
                Arg::Splat(n) => {
                    let v = self.eval(n, env)?;
                    out.extend(self.splat_values(&v)?);
                }
                Arg::BlockPass(_) => {}
            }
        }
        Ok(out)
    }

    fn eval_block_arg(
        &mut self,
        args: &[Arg],
        block: Option<&BlockLit>,
        env: &Rc<Env>,
    ) -> Result<Option<Rc<ProcObj>>, Flow> {
        for a in args.iter().rev() {
            if let Arg::BlockPass(n) = a {
                let v = self.eval(n, env)?;
                return match v {
                    Value::Nil => Ok(None),
                    Value::Proc(p) => Ok(Some(p)),
                    other => {
                        if self.respond_to(&other, "to_proc") {
                            let p = self.send(other, "to_proc", Vec::new(), None)?;
                            match p {
                                Value::Proc(p) => Ok(Some(p)),
                                _ => Err(self
                                    .raise_exc("TypeError", "wrong argument type (expected Proc)")),
                            }
                        } else {
                            Err(self.raise_exc("TypeError", "wrong argument type (expected Proc)"))
                        }
                    }
                };
            }
        }
        Ok(block.map(|b| {
            let (sn, sc) = self.nearest_super();
            ProcObj::from_block(
                b,
                env.clone(),
                self.self_value(),
                self.defining_class(),
                self.current_block(),
                sn,
                sc,
                Some(self.const_class()),
                Some(self.current_vis(false)),
            )
        }))
    }

    fn eval_while(&mut self, cond: &Node, body: &[Node], until: bool, env: &Rc<Env>) -> RtResult {
        loop {
            self.tick()?;
            let c = self.eval(cond, env)?.truthy();
            if c == until {
                break;
            }
            match self.eval_nodes(body, env) {
                Ok(_) | Err(Flow::Next(_)) | Err(Flow::Redo) => continue,
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Nil)
    }

    fn eval_for(&mut self, vars: &[Target], iter: &Node, body: &[Node], env: &Rc<Env>) -> RtResult {
        let it = self.eval(iter, env)?;
        let entries = self.each_entries(&it)?;
        for e in entries {
            self.tick()?;
            let values: Vec<Value> = match &e {
                Value::Array(a) => a.borrow().elems.clone(),
                other => vec![other.clone()],
            };
            for (i, t) in vars.iter().enumerate() {
                let v = values.get(i).cloned().unwrap_or(Value::Nil);
                self.assign_target(t, v, env)?;
            }
            match self.eval_nodes(body, env) {
                Ok(_) | Err(Flow::Next(_)) => continue,
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(it)
    }

    fn eval_case(
        &mut self,
        subject: Option<&Node>,
        whens: &[When],
        else_body: &[Node],
        env: &Rc<Env>,
    ) -> RtResult {
        let subj = match subject {
            Some(s) => Some(self.eval(s, env)?),
            None => None,
        };
        for w in whens {
            let mut matched = false;
            for v in &w.values {
                let pattern = self.eval(v, env)?;
                let is_match = match &subj {
                    Some(s) => self.send(pattern, "===", vec![s.clone()], None)?.truthy(),
                    None => pattern.truthy(),
                };
                if is_match {
                    matched = true;
                    break;
                }
            }
            if matched {
                return self.eval_nodes(&w.body, env);
            }
        }
        self.eval_nodes(else_body, env)
    }

    fn fire_method_added(
        &mut self,
        target: Value,
        name: &str,
        singleton: bool,
    ) -> Result<(), Flow> {
        let hook = if singleton {
            "singleton_method_added"
        } else {
            "method_added"
        };
        if name == hook || !self.respond_to(&target, hook) {
            return Ok(());
        }
        self.send(target, hook, vec![Value::symbol(name)], None)?;
        Ok(())
    }

    pub fn push_vis_scope(&mut self, singleton: bool) {
        self.vis_stack.push(VisScope {
            singleton,
            vis: Vis::Public,
        });
    }

    pub fn pop_vis_scope(&mut self) {
        self.vis_stack.pop();
    }

    pub fn current_vis(&self, singleton: bool) -> Vis {
        self.vis_stack
            .iter()
            .rev()
            .find(|s| s.singleton == singleton)
            .map(|s| s.vis)
            .unwrap_or(Vis::Public)
    }

    pub fn set_default_vis(&mut self, singleton: bool, vis: Vis) {
        if let Some(s) = self
            .vis_stack
            .iter_mut()
            .rev()
            .find(|s| s.singleton == singleton)
        {
            s.vis = vis;
        }
    }

    /// Raise `NoMethodError` when an explicit-receiver call reaches a private
    /// (or, from outside the hierarchy, protected) method.
    fn check_call_visibility(&mut self, recv: &Value, name: &str) -> Result<(), Flow> {
        let vis = self.rt.borrow().method_visibility(recv, name);
        let same_self = Value::identity_eq(&self.self_value(), recv);
        let cls_name = self.rt.borrow().class_of(recv).borrow().name.clone();
        match vis {
            Vis::Public => Ok(()),
            // A private method is reachable on `self` itself, but not through
            // any other explicit receiver.
            Vis::Private => {
                if same_self {
                    Ok(())
                } else {
                    Err(self.raise_exc(
                        "NoMethodError",
                        format!("private method '{name}' called for {cls_name}"),
                    ))
                }
            }
            Vis::Protected => {
                let class = self.rt.borrow().class_of(recv);
                let owner = self.rt.borrow().find_method(&class, name).map(|(_, o)| o);
                let self_v = self.self_value();
                let allowed = same_self
                    || match owner {
                        Some(o) => self.rt.borrow().is_a(&self_v, &o),
                        None => false,
                    };
                if allowed {
                    Ok(())
                } else {
                    Err(self.raise_exc(
                        "NoMethodError",
                        format!("protected method '{name}' called for {cls_name}"),
                    ))
                }
            }
        }
    }

    fn eval_def(
        &mut self,
        name: &str,
        params: &Params,
        body: &Rc<Vec<Node>>,
        singleton: bool,
        receiver: Option<&Node>,
        env: &Rc<Env>,
    ) -> RtResult {
        let class = self.defining_class();
        let self_val = self.self_value();
        let lex_singleton_target = self.frame().singleton_for.clone();
        let method = Method::Ruby(Rc::new(RubyMethod {
            name: name.to_string(),
            params: params.clone(),
            body: body.clone(),
            defining_class: class.clone(),
            const_scope: Some(self.const_class()),
            singleton_target: lex_singleton_target,
        }));
        let mut target = self.frame().singleton_for.clone();
        if let Some(r) = receiver {
            target = Some(self.eval(r, env)?);
        }
        let target_frozen = match &target {
            Some(Value::Class(c)) => c.borrow().frozen,
            Some(Value::Obj(o)) => o.borrow().frozen,
            Some(Value::Str(s)) => s.borrow().frozen,
            Some(Value::Hash(h)) => h.borrow().frozen,
            _ => false,
        };
        if target_frozen || (target.is_none() && class.borrow().frozen) {
            return Err(self.raise_exc("FrozenError", "can't modify frozen class/module"));
        }
        let in_singleton_body = self.frame().singleton_for.is_some();
        // An explicit receiver (`def self.x`, `def obj.x`) is always public,
        // even under a `private` in the enclosing body.
        let def_vis = if singleton || receiver.is_some() {
            Vis::Public
        } else if in_singleton_body {
            self.current_vis(true)
        } else {
            // A block/proc carries the default visibility where it was written;
            // a `def` in a lambda keeps it when the lambda runs later.
            self.frame()
                .block_vis
                .unwrap_or_else(|| self.current_vis(false))
        };
        if let Some(t) = target {
            match t {
                Value::Class(c) => {
                    c.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    let mut b = c.borrow_mut();
                    apply_vis(&mut b, true, name, def_vis);
                    drop(b);
                    self.fire_method_added(Value::Class(c.clone()), name, true)?;
                }
                Value::Obj(o) => {
                    o.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    self.fire_method_added(Value::Obj(o.clone()), name, true)?;
                }
                Value::Str(s) => {
                    s.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                }
                Value::Proc(p) => {
                    p.singleton_methods
                        .borrow_mut()
                        .insert(name.to_string(), method);
                }
                Value::Hash(h) => {
                    h.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    self.fire_method_added(Value::Hash(h.clone()), name, true)?;
                }
                _ => {}
            }
        } else if singleton {
            match &self_val {
                Value::Class(c) => {
                    c.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    self.fire_method_added(Value::Class(c.clone()), name, true)?;
                }
                Value::Obj(o) => {
                    o.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    self.fire_method_added(Value::Obj(o.clone()), name, true)?;
                }
                Value::Hash(h) => {
                    h.borrow_mut()
                        .singleton_methods
                        .insert(name.to_string(), method);
                    self.fire_method_added(Value::Hash(h.clone()), name, true)?;
                }
                _ => {
                    class.borrow_mut().methods.insert(name.to_string(), method);
                }
            }
        } else {
            // `module_function`'s toggle only affects defs lexically in the
            // module body, not a `def` executed later inside a method.
            if !self.frame().is_method && class.borrow().module_function_mode {
                // In module_function toggle mode the instance-side copy turns
                // private and a singleton copy is made.
                let mut b = class.borrow_mut();
                b.methods.insert(name.to_string(), method.clone());
                b.singleton_methods.insert(name.to_string(), method);
                b.private_methods.insert(name.to_string());
                drop(b);
            } else {
                class.borrow_mut().methods.insert(name.to_string(), method);
                let mut b = class.borrow_mut();
                apply_vis(&mut b, false, name, def_vis);
                drop(b);
            }
            self.fire_method_added(Value::Class(class.clone()), name, false)?;
        }
        Ok(Value::symbol(name))
    }

    fn eval_class(
        &mut self,
        path: &[String],
        superclass: Option<&Node>,
        body: &[Node],
        is_module: bool,
        absolute: bool,
        scope: Option<&Node>,
        env: &Rc<Env>,
    ) -> RtResult {
        let mut container: Option<Class> = if let Some(s) = scope {
            match self.eval(s, env)? {
                Value::Class(c) => Some(c),
                other => {
                    return Err(
                        self.type_error(format!("{} is not a class/module", self.describe(&other)))
                    );
                }
            }
        } else if absolute {
            Some(self.rt.borrow().object_class.clone())
        } else {
            None
        };
        for (i, name) in path.iter().enumerate() {
            let last = i + 1 == path.len();
            let found = match &container {
                Some(c) => {
                    let rt = self.rt.borrow();
                    rt.const_in(c, name)
                        .or_else(|| rt.object_class.borrow().constants.get(name).cloned())
                }
                None => {
                    // A bare `class Foo`/`module Foo` defines or reopens the
                    // constant in the lexical scope, not in Object (a top-level
                    // `class B` must not capture a nested `module B`).
                    let lex = self.const_class();
                    lex.borrow().constants.get(name).cloned()
                }
            };
            if last {
                let existing = match found {
                    Some(Value::Class(c)) => Some(c),
                    Some(_) => {
                        return Err(
                            self.raise_exc("TypeError", format!("{name} is not a class/module"))
                        );
                    }
                    None => None,
                };
                let class = if let Some(c) = existing {
                    if let Some(e) = superclass {
                        let v = self.eval(e, env)?;
                        let sup = match v {
                            Value::Class(s) if !s.borrow().is_module => s,
                            _ => {
                                return Err(
                                    self.raise_exc("TypeError", "superclass must be a Class")
                                );
                            }
                        };
                        let cur = c.borrow().superclass.clone();
                        if !cur.as_ref().map(|x| Rc::ptr_eq(x, &sup)).unwrap_or(false) {
                            return Err(self.raise_exc(
                                "TypeError",
                                format!("superclass mismatch for class {name}"),
                            ));
                        }
                    }
                    c
                } else {
                    let sup = if is_module {
                        None
                    } else {
                        match superclass {
                            Some(e) => {
                                let v = self.eval(e, env)?;
                                match v {
                                    Value::Class(c) if !c.borrow().is_module => Some(c),
                                    _ => {
                                        return Err(self
                                            .raise_exc("TypeError", "superclass must be a Class"));
                                    }
                                }
                            }
                            None => Some(self.rt.borrow().object_class.clone()),
                        }
                    };
                    let qualified = if let Some(parent) = &container {
                        format!("{}::{}", parent.borrow().name, name)
                    } else {
                        let d = self.const_class();
                        let dn = d.borrow().name.clone();
                        if !dn.is_empty() && !Rc::ptr_eq(&d, &self.rt.borrow().object_class) {
                            format!("{dn}::{name}")
                        } else {
                            name.clone()
                        }
                    };
                    let c = crate::value::new_class(qualified, sup.clone(), is_module);
                    let lexical_parent = container.clone().or_else(|| Some(self.const_class()));
                    c.borrow_mut().lexical_parent = lexical_parent;
                    if !is_module && let Some(s) = &sup {
                        let sup_val = Value::Class(s.clone());
                        if self.respond_to(&sup_val, "inherited") {
                            self.send(sup_val, "inherited", vec![Value::Class(c.clone())], None)?;
                        }
                    }
                    match &container {
                        Some(parent) => {
                            parent
                                .borrow_mut()
                                .constants
                                .insert(name.clone(), Value::Class(c.clone()));
                        }
                        None => {
                            self.const_class()
                                .borrow_mut()
                                .constants
                                .insert(name.clone(), Value::Class(c.clone()));
                        }
                    }
                    c
                };
                // Execute the body with `self` bound to the class.
                let class_val = Value::Class(class.clone());
                self.frames.push(Frame {
                    self_val: class_val.clone(),
                    defining_class: class.clone(),
                    block: None,
                    method_name: format!("<class:{}>", class.borrow().name),
                    method_class: None,
                    args: Vec::new(),
                    is_method: false,
                    singleton_for: None,
                    const_scope: None,
                    block_vis: None,
                });
                let cenv = Env::root();
                self.vis_stack.push(VisScope {
                    singleton: false,
                    vis: Vis::Public,
                });
                let r = if body.is_empty() {
                    Ok(Value::Nil)
                } else {
                    self.eval_nodes(body, &cenv)
                };
                self.vis_stack.pop();
                self.frames.pop();
                return r;
            } else {
                match found {
                    Some(Value::Class(c)) => container = Some(c),
                    _ => {
                        return Err(
                            self.raise_exc("NameError", format!("uninitialized constant {name}"))
                        );
                    }
                }
            }
        }
        Ok(Value::Nil)
    }

    fn eval_begin(
        &mut self,
        body: &[Node],
        rescues: &[Rescue],
        else_body: &[Node],
        ensure: &[Node],
        env: &Rc<Env>,
    ) -> RtResult {
        loop {
            let result = match self.eval_nodes(body, env) {
                Ok(v) => {
                    if !else_body.is_empty() {
                        self.eval_nodes(else_body, env)
                    } else {
                        Ok(v)
                    }
                }
                Err(Flow::Error(exc)) => {
                    let mut handled: Option<RtResult> = None;
                    for r in rescues {
                        if self.rescue_matches(&exc, &r.classes, env)? {
                            self.rt.borrow_mut().current_exception = match &exc {
                                Value::Ex(e) => Some(e.clone()),
                                _ => None,
                            };
                            if let Some(var) = &r.var {
                                self.assign_target(var, exc.clone(), env)?;
                            }
                            // `$!` names the handled exception for the body of
                            // the clause only.
                            let saved = self.get_bang();
                            self.set_bang(match &exc {
                                Value::Ex(e) => Some(e.clone()),
                                _ => None,
                            });
                            handled = Some(self.eval_nodes(&r.body, env));
                            self.set_bang(saved);
                            break;
                        }
                    }
                    match handled {
                        Some(res) => res,
                        None => Err(Flow::Error(exc)),
                    }
                }
                Err(e) => Err(e),
            };

            match result {
                Err(Flow::Retry) => continue,
                other => {
                    if ensure.is_empty() {
                        return other;
                    }
                    // While an `ensure` body runs during unwinding, `$!` names
                    // the exception being carried; it is put back afterwards.
                    let saved = self.get_bang();
                    if let Err(Flow::Error(Value::Ex(e))) = &other {
                        self.set_bang(Some(e.clone()));
                    }
                    let ensure_res = self.eval_nodes(ensure, env);
                    self.set_bang(saved);
                    return match ensure_res {
                        Err(e) => Err(e),
                        Ok(_) => other,
                    };
                }
            }
        }
    }

    fn rescue_matches(
        &mut self,
        exc: &Value,
        classes: &[Node],
        env: &Rc<Env>,
    ) -> Result<bool, Flow> {
        if classes.is_empty() {
            let std = self.rt.borrow().class("StandardError");
            return Ok(self.rt.borrow().is_a(exc, &std));
        }
        for c in classes {
            let v = self.eval(c, env)?;
            if let Value::Class(k) = v
                && self.rt.borrow().is_a(exc, &k)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn eval_super(
        &mut self,
        args: &[Arg],
        block: Option<&BlockLit>,
        forward: bool,
        env: &Rc<Env>,
    ) -> RtResult {
        let frame = self.frame();
        let recv = frame.self_val.clone();
        let name = frame.method_name.clone();
        let method_class = frame.method_class.clone();
        let frame_args = frame.args.clone();
        let frame_block = frame.block.clone();
        let (argv, blk) = if forward {
            (frame_args, frame_block)
        } else {
            let a = self.eval_args(args, env)?;
            let b = match block {
                Some(b) => Some(ProcObj::from_block(
                    b,
                    env.clone(),
                    self.self_value(),
                    self.defining_class(),
                    self.current_block(),
                    self.nearest_super().0,
                    self.nearest_super().1,
                    Some(self.const_class()),
                    Some(self.current_vis(false)),
                )),
                None => self.eval_block_arg(args, None, env)?,
            };
            (a, b)
        };
        let owner = match method_class {
            Some(c) => c,
            None => return Err(self.raise_exc("NoMethodError", "super called outside of method")),
        };
        let mut found = {
            let rt = self.rt.borrow();
            let rclass = rt.class_of(&recv);
            rt.find_method_after_in(&rclass, &owner, &name)
        };
        if found.is_none() {
            // Singleton methods live on the class itself rather than in the
            // instance ancestry, so walk the superclass chain for them too.
            let mut cur = owner.borrow().superclass.clone();
            while let Some(s) = cur {
                if s.borrow().singleton_undef_methods.contains(&name) {
                    break;
                }
                if let Some(m) = s.borrow().singleton_methods.get(&name) {
                    found = Some((m.clone(), s.clone()));
                    break;
                }
                cur = s.borrow().superclass.clone();
            }
        }
        if found.is_none() {
            // A `def self.x` on a class or module can call `super` into the
            // corresponding Class/Module instance method.
            if let Value::Class(c) = &recv {
                let meta = self.rt.borrow().class_of(&Value::Class(c.clone()));
                found = self.rt.borrow().find_method(&meta, &name);
            }
        }
        match found {
            Some((m, c)) => self.invoke_method(recv, &name, m, Some(c), argv, blk),
            None => {
                // No superclass method: hand the call to #method_missing. A
                // user-defined one runs; the default reports the missing
                // superclass method by name.
                match self.find_method_missing(&recv) {
                    Some((m, owner)) if !matches!(m, Method::Native(_)) => {
                        let mut call_args = Vec::with_capacity(argv.len() + 1);
                        call_args.push(Value::symbol(name));
                        call_args.extend(argv);
                        self.invoke_method(recv, "method_missing", m, owner, call_args, blk)
                    }
                    _ => {
                        let cls = self.rt.borrow().class_of(&recv).borrow().name.clone();
                        Err(self.raise_exc(
                            "NoMethodError",
                            format!("no superclass method '{name}' for {cls}"),
                        ))
                    }
                }
            }
        }
    }

    fn eval_defined(&mut self, node: &Node, env: &Rc<Env>) -> Value {
        let found = match node {
            Node::Var(VarKind::Local, name) => env.contains(name),
            Node::Var(VarKind::Instance, name) => !self.get_ivar(&self.self_value(), name).is_nil(),
            Node::Var(VarKind::Global, name) => {
                self.rt.borrow().globals.contains_key(name.as_str())
            }
            Node::Var(VarKind::Class, name) => {
                let c = self.const_class();
                self.rt.borrow().cvar_owner(&c, name).is_some()
            }
            Node::Const(scope, name) => {
                let sv = scope.as_ref().and_then(|s| self.eval(s, env).ok());
                let private = match &sv {
                    Some(Value::Class(c)) => self
                        .rt
                        .borrow()
                        .const_owner(c, name)
                        .map(|o| o.borrow().private_constants.contains(name))
                        .unwrap_or(false),
                    _ => false,
                };
                !private && self.lookup_const(sv.as_ref(), name).is_some()
            }
            Node::Call { recv, name, .. } => {
                let cls = match recv {
                    Some(r) => self
                        .eval(r, env)
                        .ok()
                        .map(|v| self.rt.borrow().class_of(&v)),
                    None => Some(self.rt.borrow().class_of(&self.self_value())),
                };
                cls.and_then(|c| self.rt.borrow().lookup_method(&c, name))
                    .is_some()
            }
            Node::Yield(_) => self.current_block().is_some(),
            _ => true,
        };
        if found {
            Value::string(match node {
                Node::Var(VarKind::Local, _) => "local-variable",
                Node::Var(VarKind::Instance, _) => "instance-variable",
                Node::Var(VarKind::Global, _) => "global-variable",
                Node::Var(VarKind::Class, _) => "class variable",
                Node::Const(_, _) => "constant",
                Node::Call { .. } => "method",
                Node::Yield(_) => "yield",
                _ => "expression",
            })
        } else {
            Value::Nil
        }
    }

    // ----- variables and assignment --------------------------------------

    fn read_var(&mut self, kind: VarKind, name: &str, env: &Rc<Env>) -> RtResult {
        match kind {
            VarKind::Local => Ok(env.get(name).unwrap_or(Value::Nil)),
            VarKind::Instance => Ok(self.get_ivar(&self.self_value(), name)),
            VarKind::Global => Ok(self
                .rt
                .borrow()
                .globals
                .get(name)
                .cloned()
                .unwrap_or(Value::Nil)),
            VarKind::Class => {
                let start = self.const_class();
                let owner = { self.rt.borrow().cvar_owner(&start, name) };
                match owner {
                    Some(o) => Ok(o.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil)),
                    None => Ok(Value::Nil),
                }
            }
        }
    }

    pub fn get_ivar(&self, recv: &Value, name: &str) -> Value {
        match recv {
            Value::Obj(o) => o.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            Value::Str(s) => s.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            Value::Array(a) => a.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            Value::Proc(p) => p.ivars.borrow().get(name).cloned().unwrap_or(Value::Nil),
            Value::Hash(h) => h.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            Value::Ex(e) => e.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            Value::Class(c) => c.borrow().ivars.get(name).cloned().unwrap_or(Value::Nil),
            _ => Value::Nil,
        }
    }

    pub fn set_ivar(&mut self, recv: &Value, name: &str, v: Value) -> RtResult {
        match recv {
            Value::Obj(o) => {
                o.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Str(s) => {
                if s.borrow().frozen {
                    return Err(self.raise_exc("FrozenError", "can't modify frozen String"));
                }
                s.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Array(a) => {
                if a.borrow().frozen {
                    return Err(self.raise_exc("FrozenError", "can't modify frozen Array"));
                }
                a.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Proc(p) => {
                p.ivars.borrow_mut().insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Range(_) => Err(self.raise_exc(
                "ArgumentError",
                "can't set instance variable on a frozen object",
            )),
            Value::Hash(h) => {
                h.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Ex(e) => {
                e.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            Value::Class(c) => {
                c.borrow_mut().ivars.insert(name.to_string(), v.clone());
                Ok(v)
            }
            _ => Err(self.raise_exc(
                "FrozenError",
                format!("can't modify frozen {}", recv.type_name()),
            )),
        }
    }

    fn assign_node(&mut self, target: &Node, value: Value, env: &Rc<Env>) -> RtResult {
        match target {
            Node::Var(VarKind::Local, name) => {
                env.set(name, value.clone());
                Ok(value)
            }
            Node::Var(VarKind::Instance, name) => {
                let s = self.self_value();
                self.set_ivar(&s, name, value)
            }
            Node::Var(VarKind::Global, name) => {
                self.rt
                    .borrow_mut()
                    .globals
                    .insert(name.clone(), value.clone());
                Ok(value)
            }
            Node::Var(VarKind::Class, name) => {
                let start = self.const_class();
                let owner = self.rt.borrow().cvar_owner(&start, name).unwrap_or(start);
                if owner.borrow().frozen {
                    return Err(self.raise_exc("FrozenError", "can't modify frozen class/module"));
                }
                owner.borrow_mut().ivars.insert(name.clone(), value.clone());
                Ok(value)
            }
            Node::Const(scope, name) => {
                match scope {
                    Some(e) => {
                        let sv = self.eval(e, env)?;
                        match sv {
                            Value::Class(c) => {
                                self.assign_const(c, name, value.clone())?;
                            }
                            _ => {
                                return Err(self.raise_exc(
                                    "TypeError",
                                    "constant scope must be a class/module",
                                ));
                            }
                        }
                    }
                    None => {
                        let c = self.const_class();
                        self.assign_const(c, name, value.clone())?;
                    }
                }
                Ok(value)
            }
            Node::Call {
                recv: Some(r),
                name,
                args,
                ..
            } if args.is_empty() => {
                let recv = self.eval(r, env)?;
                let setter = format!("{name}=");
                self.check_call_visibility(&recv, &setter)?;
                self.send(recv, &setter, vec![value.clone()], None)?;
                Ok(value)
            }
            Node::Index(r, idx) => {
                let recv = self.eval(r, env)?;
                self.check_call_visibility(&recv, "[]=")?;
                let mut argv = self.eval_args(idx, env)?;
                argv.push(value.clone());
                self.send(recv, "[]=", argv, None)?;
                Ok(value)
            }
            _ => Err(self.raise_exc("SyntaxError", "invalid assignment target")),
        }
    }

    /// Define `name` in `parent`, naming an anonymous class or module that is
    /// being bound to the constant.
    fn assign_const(&mut self, parent: Class, name: &str, value: Value) -> RtResult {
        if let Value::Class(c) = &value {
            let pname = parent.borrow().name.clone();
            let at_top = Rc::ptr_eq(&parent, &self.rt.borrow().object_class);
            let mut b = c.borrow_mut();
            if b.name.is_empty() {
                if at_top {
                    b.name = name.to_string();
                } else if !pname.is_empty() {
                    b.name = format!("{pname}::{name}");
                }
                // An anonymous parent leaves the name empty; `class_path`
                // resolves it through the lexical parent chain.
            }
            if b.lexical_parent.is_none() {
                b.lexical_parent = Some(parent.clone());
            }
            drop(b);
        }
        parent
            .borrow_mut()
            .constants
            .insert(name.to_string(), value.clone());
        Ok(value)
    }

    fn assign_target(&mut self, t: &Target, value: Value, env: &Rc<Env>) -> RtResult {
        match t {
            Target::Var(kind, name) => match kind {
                VarKind::Local => {
                    env.set(name, value.clone());
                    Ok(value)
                }
                VarKind::Instance => {
                    let s = self.self_value();
                    self.set_ivar(&s, name, value)
                }
                VarKind::Global => {
                    self.rt
                        .borrow_mut()
                        .globals
                        .insert(name.clone(), value.clone());
                    Ok(value)
                }
                VarKind::Class => {
                    let start = self.const_class();
                    let owner = self.rt.borrow().cvar_owner(&start, name).unwrap_or(start);
                    if owner.borrow().frozen {
                        return Err(
                            self.raise_exc("FrozenError", "can't modify frozen class/module")
                        );
                    }
                    owner.borrow_mut().ivars.insert(name.clone(), value.clone());
                    Ok(value)
                }
            },
            Target::Const(scope, name) => {
                match scope {
                    Some(e) => {
                        let sv = self.eval(e, env)?;
                        if let Value::Class(c) = sv {
                            self.assign_const(c, name, value.clone())?;
                        }
                    }
                    None => {
                        let c = self.const_class();
                        self.assign_const(c, name, value.clone())?;
                    }
                }
                Ok(value)
            }
            Target::Attr(r, name) => {
                let recv = self.eval(r, env)?;
                let setter = format!("{name}=");
                self.check_call_visibility(&recv, &setter)?;
                self.send(recv, &setter, vec![value.clone()], None)?;
                Ok(value)
            }
            Target::Index(r, idx) => {
                let recv = self.eval(r, env)?;
                self.check_call_visibility(&recv, "[]=")?;
                let mut argv = Vec::new();
                for a in idx {
                    argv.push(self.eval(a, env)?);
                }
                argv.push(value.clone());
                self.send(recv, "[]=", argv, None)?;
                Ok(value)
            }
            Target::Splat(inner) => self.assign_target(inner, value, env),
        }
    }

    fn assign_multi(&mut self, targets: &[Target], elems: &[Value], env: &Rc<Env>) -> RtResult {
        let splat_pos = targets.iter().position(|t| matches!(t, Target::Splat(_)));
        match splat_pos {
            None => {
                for (i, t) in targets.iter().enumerate() {
                    self.assign_target(t, elems.get(i).cloned().unwrap_or(Value::Nil), env)?;
                }
            }
            Some(sp) => {
                let after = targets.len() - sp - 1;
                for (i, t) in targets[..sp].iter().enumerate() {
                    self.assign_target(t, elems.get(i).cloned().unwrap_or(Value::Nil), env)?;
                }
                let end = elems.len().saturating_sub(after);
                let mid = if sp < end {
                    elems[sp..end].to_vec()
                } else {
                    Vec::new()
                };
                if let Target::Splat(inner) = &targets[sp] {
                    self.assign_target(inner, Value::array(mid), env)?;
                }
                for j in 0..after {
                    let val = elems
                        .get(elems.len() - after + j)
                        .cloned()
                        .unwrap_or(Value::Nil);
                    self.assign_target(&targets[sp + 1 + j], val, env)?;
                }
            }
        }
        Ok(Value::Nil)
    }

    fn eval_op_assign(&mut self, target: &Node, op: &str, value: &Node, env: &Rc<Env>) -> RtResult {
        if op == "||" || op == "&&" {
            let current = self.read_target(target, env)?;
            let short = if op == "||" {
                current.truthy()
            } else {
                !current.truthy()
            };
            if short {
                return Ok(current);
            }
            let v = self.eval(value, env)?;
            self.assign_node(target, v.clone(), env)?;
            return Ok(v);
        }
        let current = self.read_target(target, env)?;
        let rhs = self.eval(value, env)?;
        let v = self.send(current, op, vec![rhs], None)?;
        self.assign_node(target, v.clone(), env)?;
        Ok(v)
    }

    fn read_target(&mut self, target: &Node, env: &Rc<Env>) -> RtResult {
        match target {
            Node::Var(_, _) | Node::Const(_, _) => self.eval(target, env),
            Node::Call {
                recv: Some(r),
                name,
                ..
            } => {
                let recv = self.eval(r, env)?;
                self.send(recv, name, Vec::new(), None)
            }
            Node::Index(r, idx) => {
                let recv = self.eval(r, env)?;
                let argv = self.eval_args(idx, env)?;
                self.send(recv, "[]", argv, None)
            }
            _ => Err(self.raise_exc("SyntaxError", "invalid assignment target")),
        }
    }

    // ----- constants ------------------------------------------------------

    pub fn lookup_const(&self, scope: Option<&Value>, name: &str) -> Option<Value> {
        let rt = self.rt.borrow();
        match scope {
            Some(Value::Class(c)) => rt.const_in(c, name),
            Some(_) => None,
            None => {
                let rt = self.rt.borrow();
                for f in self.frames.iter().rev() {
                    let mut cur = Some(
                        f.const_scope
                            .clone()
                            .unwrap_or_else(|| f.defining_class.clone()),
                    );
                    while let Some(c) = cur {
                        if let Some(v) = rt.const_in(&c, name) {
                            return Some(v);
                        }
                        cur = c.borrow().lexical_parent.clone();
                    }
                }
                rt.const_in(&rt.object_class, name)
            }
        }
    }

    // ----- method dispatch ------------------------------------------------

    pub fn send(
        &mut self,
        recv: Value,
        name: &str,
        args: Vec<Value>,
        block: Option<Rc<ProcObj>>,
    ) -> RtResult {
        // Singleton methods on plain objects.
        if let Value::Obj(o) = &recv {
            let m = o.borrow().singleton_methods.get(name).cloned();
            if let Some(m) = m {
                return self.invoke_method(recv, name, m, None, args, block);
            }
        }
        if let Value::Str(s) = &recv {
            let m = s.borrow().singleton_methods.get(name).cloned();
            if let Some(m) = m {
                return self.invoke_method(recv, name, m, None, args, block);
            }
        }
        if let Value::Proc(p) = &recv {
            let m = p.singleton_methods.borrow().get(name).cloned();
            if let Some(m) = m {
                return self.invoke_method(recv, name, m, None, args, block);
            }
        }
        if let Value::Hash(h) = &recv {
            let m = h.borrow().singleton_methods.get(name).cloned();
            if let Some(m) = m {
                return self.invoke_method(recv, name, m, None, args, block);
            }
        }
        if let Value::Class(c) = &recv {
            let found = self.rt.borrow().find_singleton_method_with_owner(c, name);
            if let Some((m, owner)) = found {
                return self.invoke_method(recv, name, m, Some(owner), args, block);
            }
        }
        let class = self.rt.borrow().class_of(&recv);
        let found = self.rt.borrow().find_method(&class, name);
        match found {
            Some((m, owner)) => self.invoke_method(recv, name, m, Some(owner), args, block),
            None => {
                // Dispatch `#method_missing` (the default raises NoMethodError).
                if name != "method_missing" {
                    let found = self.find_method_missing(&recv);
                    if let Some((m, owner)) = found {
                        if self.dispatch_depth >= 500 {
                            return Err(self.raise_exc("SystemStackError", "stack level too deep"));
                        }
                        let mut call_args = Vec::with_capacity(args.len() + 1);
                        call_args.push(Value::symbol(name));
                        call_args.extend(args);
                        self.dispatch_depth += 1;
                        let r =
                            self.invoke_method(recv, "method_missing", m, owner, call_args, block);
                        self.dispatch_depth -= 1;
                        return r;
                    }
                }
                let cls_name = class.borrow().name.clone();
                Err(self.raise_exc(
                    "NoMethodError",
                    format!(
                        "undefined method `{name}' for {} ({cls_name})",
                        self.describe(&recv)
                    ),
                ))
            }
        }
    }

    pub fn invoke_method(
        &mut self,
        recv: Value,
        _name: &str,
        method: Method,
        _owner: Option<Class>,
        args: Vec<Value>,
        block: Option<Rc<ProcObj>>,
    ) -> RtResult {
        let had_block = block.is_some();
        let result = match method {
            Method::Native(f) => f(self, recv, args, block),
            Method::Proc(p) => self.invoke_proc(&p, args, block),
            Method::AttrReader(iv) => {
                if !args.is_empty() {
                    return Err(self.argument_error(format!(
                        "wrong number of arguments (given {}, expected 0)",
                        args.len()
                    )));
                }
                Ok(self.get_ivar(&recv, &iv))
            }
            Method::AttrWriter(iv) => {
                if args.len() != 1 {
                    return Err(self.argument_error(format!(
                        "wrong number of arguments (given {}, expected 1)",
                        args.len()
                    )));
                }
                let v = args.first().cloned().unwrap_or(Value::Nil);
                self.set_ivar(&recv, &iv, v)
            }
            Method::Ruby(rm) => {
                let env = Env::root();
                self.frames.push(Frame {
                    self_val: recv,
                    defining_class: rm.defining_class.clone(),
                    block: block.clone(),
                    method_name: rm.name.clone(),
                    method_class: Some(rm.defining_class.clone()),
                    args: args.clone(),
                    is_method: true,
                    singleton_for: rm.singleton_target.clone(),
                    const_scope: rm.const_scope.clone(),
                    block_vis: None,
                });
                let bind = self.bind_params(&rm.params, &args, block, &env, true);
                let r = match bind {
                    Ok(()) => self.eval_nodes(&rm.body, &env),
                    Err(f) => Err(f),
                };
                self.frames.pop();
                match r {
                    Err(Flow::Return(v)) => Ok(v),
                    other => other,
                }
            }
        };
        // `break` inside a block returns from the method the block was passed
        // to, whichever it is.
        match result {
            Err(Flow::Break(v)) if had_block => Ok(v),
            other => other,
        }
    }

    pub fn invoke_block(&mut self, p: &Rc<ProcObj>, args: Vec<Value>) -> RtResult {
        self.invoke_proc(p, args, None)
    }

    pub fn invoke_proc(
        &mut self,
        p: &Rc<ProcObj>,
        mut args: Vec<Value>,
        call_block: Option<Rc<ProcObj>>,
    ) -> RtResult {
        match &p.kind {
            ProcKind::Native(f) => f(self, args),
            ProcKind::Ruby {
                params,
                body,
                env,
                self_val,
                defining_class,
                yield_block,
                super_name,
                super_class,
                singleton_for,
                const_scope,
                lexical_vis,
            } => {
                let arity = params.arity();
                if !p.lambda {
                    if args.len() == 1 {
                        if let Value::Array(a) = &args[0]
                            && arity > 1
                        {
                            let expanded = a.borrow().elems.clone();
                            args = expanded;
                        }
                    } else if args.len() > 1 && arity == 1 && params.rest.is_none() {
                        args = vec![Value::array(args)];
                    }
                }
                let benv = Env::child(env, true);
                self.frames.push(Frame {
                    self_val: self_val.clone(),
                    defining_class: defining_class.clone(),
                    block: yield_block.clone(),
                    method_name: super_name.clone().unwrap_or_else(|| "<block>".into()),
                    method_class: super_class.clone(),
                    args: args.clone(),
                    is_method: false,
                    singleton_for: singleton_for.clone(),
                    const_scope: const_scope.clone(),
                    block_vis: *lexical_vis,
                });
                let bind = self.bind_params(params, &args, call_block, &benv, p.lambda);
                if bind.is_ok()
                    && params.required.is_empty()
                    && params.optional.is_empty()
                    && params.rest.is_none()
                    && params.post.is_empty()
                {
                    // Numbered parameters (`_1`, `_2`, ...).
                    for (i, a) in args.iter().enumerate() {
                        benv.define(&format!("_{}", i + 1), a.clone());
                    }
                }
                let r = match bind {
                    Ok(()) => self.eval_nodes(body, &benv),
                    Err(f) => Err(f),
                };
                self.frames.pop();
                match r {
                    Err(Flow::Next(v)) => Ok(v),
                    Err(Flow::Return(v)) if p.lambda => Ok(v),
                    other => other,
                }
            }
        }
    }

    fn bind_params(
        &mut self,
        params: &Params,
        args: &[Value],
        block: Option<Rc<ProcObj>>,
        env: &Rc<Env>,
        strict: bool,
    ) -> Result<(), Flow> {
        let mut args: Vec<Value> = args.to_vec();

        // Keyword arguments are passed as a trailing hash built from keyword
        // syntax. A braced Hash literal passed positionally is not consumed.
        let mut kwargs: Option<Value> = None;
        if (!params.keywords.is_empty() || params.kwrest.is_some())
            && let Some(Value::Hash(h)) = args.last()
            && h.borrow().keywords
        {
            kwargs = args.pop();
        }

        let req = params.required.len();
        let post = params.post.len();
        if strict {
            if args.len() < req + post {
                return Err(self.argument_error(format!(
                    "wrong number of arguments (given {}, expected {}{})",
                    args.len(),
                    req + post,
                    if params.rest.is_some() { "+" } else { "" }
                )));
            }
            if params.rest.is_none() && params.optional.is_empty() && args.len() > req + post {
                return Err(self.argument_error(format!(
                    "wrong number of arguments (given {}, expected {})",
                    args.len(),
                    req + post
                )));
            }
        }

        for i in 0..req {
            let v = args.get(i).cloned().unwrap_or(Value::Nil);
            env.define(&params.required[i], v.clone());
            for (idx, names) in &params.destructures {
                if *idx == i
                    && let Value::Array(a) = &v
                {
                    let elems = a.borrow().elems.clone();
                    for (j, n) in names.iter().enumerate() {
                        env.define(n, elems.get(j).cloned().unwrap_or(Value::Nil));
                    }
                }
            }
        }

        let post_start = args.len().saturating_sub(post).max(req);
        let mut idx = req;
        for (name, default) in &params.optional {
            let v = if idx < post_start {
                let v = args[idx].clone();
                idx += 1;
                v
            } else {
                self.eval(default, env)?
            };
            env.define(name, v);
        }

        match &params.rest {
            Some(name) => {
                let end = post_start.max(idx);
                let rest = if idx < end {
                    args[idx..end].to_vec()
                } else {
                    Vec::new()
                };
                env.define(name, Value::array(rest));
            }
            None => {
                if strict
                    && !params.optional.is_empty()
                    && args.len() > req + post + params.optional.len()
                {
                    return Err(self.argument_error(format!(
                        "wrong number of arguments (given {}, expected {}..{})",
                        args.len(),
                        req + post,
                        req + post + params.optional.len()
                    )));
                }
            }
        }

        for (j, name) in params.post.iter().enumerate() {
            let pos = post_start + j;
            let v = if pos < args.len() {
                args[pos].clone()
            } else {
                Value::Nil
            };
            env.define(name, v);
        }

        if let Some(bn) = &params.block {
            env.define(
                bn,
                match &block {
                    Some(p) => Value::Proc(p.clone()),
                    None => Value::Nil,
                },
            );
        }

        // Keywords.
        let rt = self.rt.borrow();
        let hash = kwargs.as_ref().and_then(|v| match v {
            Value::Hash(h) => Some(h.clone()),
            _ => None,
        });
        drop(rt);
        let mut used: Vec<String> = Vec::new();
        for (name, default) in &params.keywords {
            let key = Value::symbol(name.clone());
            let found = hash.as_ref().and_then(|h| {
                h.borrow()
                    .get_index(&key)
                    .map(|i| h.borrow().entries[i].1.clone())
            });
            let v = match found {
                Some(v) => {
                    used.push(name.clone());
                    v
                }
                None => match default {
                    Some(d) => self.eval(d, env)?,
                    None => return Err(self.argument_error(format!("missing keyword: :{name}"))),
                },
            };
            env.define(name, v);
        }
        if let Some(rest_name) = &params.kwrest {
            let mut rest = Vec::new();
            if let Some(h) = &hash {
                for (k, v) in &h.borrow().entries {
                    let keep = match k {
                        Value::Symbol(s) => !used.iter().any(|u| u.as_str() == &**s),
                        _ => true,
                    };
                    if keep {
                        rest.push((k.clone(), v.clone()));
                    }
                }
            }
            env.define(rest_name, Value::hash(rest));
        } else if let Some(h) = &hash {
            let extras: Vec<(Value, Value)> = h
                .borrow()
                .entries
                .iter()
                .filter(|(k, _)| match k {
                    Value::Symbol(s) => !used.iter().any(|u| u.as_str() == &**s),
                    _ => true,
                })
                .cloned()
                .collect();
            if !extras.is_empty() {
                return Err(self.argument_error(format!(
                    "unknown keyword: :{}",
                    extras
                        .iter()
                        .map(|(k, _)| self.symbol_name(k))
                        .collect::<Vec<_>>()
                        .join(", :")
                )));
            }
        }

        Ok(())
    }

    fn symbol_name(&self, v: &Value) -> String {
        match v {
            Value::Symbol(s) => s.to_string(),
            _ => "?".into(),
        }
    }

    // ----- iteration helpers ---------------------------------------------

    pub fn splat_values(&mut self, v: &Value) -> Result<Vec<Value>, Flow> {
        match v {
            Value::Array(a) => Ok(a.borrow().elems.clone()),
            Value::Nil => Ok(Vec::new()),
            Value::Range(_) => self.each_entries(v),
            other => Ok(vec![other.clone()]),
        }
    }

    /// Snapshot an enumerable into entries. Hashes yield `[key, value]` pairs.
    pub fn each_entries(&mut self, v: &Value) -> Result<Vec<Value>, Flow> {
        match v {
            Value::Array(a) => Ok(a.borrow().elems.clone()),
            Value::Hash(h) => Ok(h
                .borrow()
                .entries
                .iter()
                .map(|(k, val)| Value::array(vec![k.clone(), val.clone()]))
                .collect()),
            Value::Range(r) => self.range_entries(r),
            Value::Obj(_) | Value::Class(_) => {
                let collected = Rc::new(RefCell::new(Vec::<Value>::new()));
                let c2 = collected.clone();
                let proc = ProcObj::native(Rc::new(move |_i: &mut Interp, args: Vec<Value>| {
                    let v = if args.len() == 1 {
                        args[0].clone()
                    } else {
                        Value::array(args)
                    };
                    c2.borrow_mut().push(v);
                    Ok(Value::Nil)
                }));
                self.send(v.clone(), "each", Vec::new(), Some(proc))?;
                let out = collected.borrow().clone();
                Ok(out)
            }
            _ => Err(self.type_error("can't iterate")),
        }
    }

    pub fn range_entries(&mut self, r: &RangeObj) -> Result<Vec<Value>, Flow> {
        match (&r.begin, &r.end) {
            (Value::Int(a), Value::Int(b)) => {
                let mut out = Vec::new();
                let mut i = *a;
                loop {
                    if (r.exclude_end && i >= *b) || (!r.exclude_end && i > *b) {
                        break;
                    }
                    self.check_collection_size(out.len() + 1)?;
                    out.push(Value::Int(i));
                    i = match i.checked_add(1) {
                        Some(x) => x,
                        None => break,
                    };
                }
                Ok(out)
            }
            (Value::Int(a), Value::Float(f)) => {
                let f = *f;
                if f.is_nan() {
                    return Ok(Vec::new());
                }
                if f == f64::NEG_INFINITY || f < (i64::MIN as f64) {
                    return Ok(Vec::new());
                }
                if !f.is_finite()
                    || (r.exclude_end && f > (i64::MAX as f64))
                    || (!r.exclude_end && f >= (i64::MAX as f64))
                {
                    return Err(self.raise_exc("RangeError", "float value is out of range"));
                }
                let limit = if r.exclude_end {
                    if f >= (i64::MAX as f64) {
                        // `f` is 2^63; i64::MAX is still strictly below it.
                        i64::MAX
                    } else {
                        (f.ceil() as i64) - 1
                    }
                } else {
                    f.floor() as i64
                };
                let mut out = Vec::new();
                let mut i = *a;
                while i <= limit {
                    self.check_collection_size(out.len() + 1)?;
                    out.push(Value::Int(i));
                    i = match i.checked_add(1) {
                        Some(x) => x,
                        None => break,
                    };
                }
                Ok(out)
            }
            (Value::Nil, _) => {
                Err(self.raise_exc("RangeError", "cannot convert beginless range to an array"))
            }
            (_, Value::Nil) => {
                Err(self.raise_exc("RangeError", "cannot convert endless range to an array"))
            }
            (Value::Str(_), Value::Str(_)) => {
                let mut out = Vec::new();
                let mut cur = r.begin.clone();
                loop {
                    if !r.exclude_end && self.eq(&cur, &r.end)? {
                        out.push(cur.clone());
                        break;
                    }
                    if self
                        .send(cur.clone(), ">", vec![r.end.clone()], None)?
                        .truthy()
                    {
                        break;
                    }
                    if r.exclude_end && self.eq(&cur, &r.end)? {
                        break;
                    }
                    out.push(cur.clone());
                    cur = self.send(cur, "succ", Vec::new(), None)?;
                }
                Ok(out)
            }
            _ => Err(self.type_error("can't iterate range")),
        }
    }

    // ----- equality, conversion, output ----------------------------------

    fn eq_overridden(&self, v: &Value) -> bool {
        let class = self.rt.borrow().class_of(v);
        match self.rt.borrow().find_method(&class, "==") {
            Some((Method::Ruby(_), _)) | Some((Method::Proc(_), _)) => true,
            _ => false,
        }
    }

    pub fn eq(&mut self, a: &Value, b: &Value) -> Result<bool, Flow> {
        let mut seen = Vec::new();
        self.eq_seen(a, b, &mut seen)
    }

    fn eq_seen(
        &mut self,
        a: &Value,
        b: &Value,
        seen: &mut Vec<(usize, usize)>,
    ) -> Result<bool, Flow> {
        // `a == a` is answered from the objects themselves before `==` is
        // dispatched, so an object whose `==` says false is still equal to
        // itself when compared as an array element.
        match (a, b) {
            (Value::Obj(x), Value::Obj(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Class(x), Value::Class(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Str(x), Value::Str(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Array(x), Value::Array(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Hash(x), Value::Hash(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Proc(x), Value::Proc(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Ex(x), Value::Ex(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            _ => {}
        }
        if self.eq_overridden(a) || self.eq_overridden(b) {
            let r = self.send(a.clone(), "==", vec![b.clone()], None)?;
            return Ok(r.truthy());
        }
        match (a, b) {
            (Value::Nil, Value::Nil) => return Ok(true),
            (Value::Bool(x), Value::Bool(y)) => return Ok(x == y),
            (Value::Int(x), Value::Int(y)) => return Ok(x == y),
            (Value::Float(x), Value::Float(y)) => return Ok(x == y),
            (Value::Symbol(x), Value::Symbol(y)) => return Ok(x == y),
            (Value::Str(x), Value::Str(y)) => return Ok(x.borrow().s == y.borrow().s),
            (Value::Obj(x), Value::Obj(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Class(x), Value::Class(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Array(x), Value::Array(y)) => {
                if Rc::ptr_eq(x, y) {
                    return Ok(true);
                }
                // A pair already under comparison is treated as equal, so
                // self-referential arrays terminate (as mruby/CRuby do).
                let pair = (Rc::as_ptr(x) as usize, Rc::as_ptr(y) as usize);
                if seen.contains(&pair) {
                    return Ok(true);
                }
                seen.push(pair);
                let (xs, ys) = (x.borrow().elems.clone(), y.borrow().elems.clone());
                let result = if xs.len() != ys.len() {
                    false
                } else {
                    let mut ok = true;
                    for (l, r) in xs.iter().zip(ys.iter()) {
                        if !self.eq_seen(l, r, seen)? {
                            ok = false;
                            break;
                        }
                    }
                    ok
                };
                seen.pop();
                return Ok(result);
            }
            (Value::Hash(x), Value::Hash(y)) => {
                if Rc::ptr_eq(x, y) {
                    return Ok(true);
                }
                let pair = (Rc::as_ptr(x) as usize, Rc::as_ptr(y) as usize);
                if seen.contains(&pair) {
                    return Ok(true);
                }
                seen.push(pair);
                let (xe, ye) = (x.borrow().entries.clone(), y.borrow().entries.clone());
                let mut result = xe.len() == ye.len();
                if result {
                    'outer: for (k, v) in &xe {
                        let mut matched = None;
                        for (k2, v2) in &ye {
                            if self.eql_seen(k, k2, seen)? {
                                matched = Some(v2.clone());
                                break;
                            }
                        }
                        match matched {
                            Some(v2) => {
                                if !self.eq_seen(v, &v2, seen)? {
                                    result = false;
                                    break 'outer;
                                }
                            }
                            None => {
                                result = false;
                                break 'outer;
                            }
                        }
                    }
                }
                seen.pop();
                return Ok(result);
            }
            (Value::Range(x), Value::Range(y)) => {
                return Ok(x.exclude_end == y.exclude_end
                    && self.eq_seen(&x.begin, &y.begin, seen)?
                    && self.eq_seen(&x.end, &y.end, seen)?);
            }
            _ => {}
        }
        let r = self.send(a.clone(), "==", vec![b.clone()], None)?;
        Ok(r.truthy())
    }

    pub fn eql(&mut self, a: &Value, b: &Value) -> Result<bool, Flow> {
        let mut seen = Vec::new();
        self.eql_seen(a, b, &mut seen)
    }

    fn eql_seen(
        &mut self,
        a: &Value,
        b: &Value,
        seen: &mut Vec<(usize, usize)>,
    ) -> Result<bool, Flow> {
        if self.eq_overridden(a) || self.eq_overridden(b) {
            let r = self.send(a.clone(), "eql?", vec![b.clone()], None)?;
            return Ok(r.truthy());
        }
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => return Ok(x == y),
            (Value::Float(x), Value::Float(y)) => return Ok(x == y),
            (Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_)) => {
                return Ok(false);
            }
            (Value::Str(x), Value::Str(y)) => return Ok(x.borrow().s == y.borrow().s),
            (Value::Symbol(x), Value::Symbol(y)) => return Ok(x == y),
            (Value::Nil, Value::Nil) => return Ok(true),
            (Value::Bool(x), Value::Bool(y)) => return Ok(x == y),
            (Value::Obj(x), Value::Obj(y)) if Rc::ptr_eq(x, y) => return Ok(true),
            (Value::Array(x), Value::Array(y)) => {
                if Rc::ptr_eq(x, y) {
                    return Ok(true);
                }
                let pair = (Rc::as_ptr(x) as usize, Rc::as_ptr(y) as usize);
                if seen.contains(&pair) {
                    return Ok(true);
                }
                seen.push(pair);
                let (xs, ys) = (x.borrow().elems.clone(), y.borrow().elems.clone());
                let result = if xs.len() != ys.len() {
                    false
                } else {
                    let mut ok = true;
                    for (l, r) in xs.iter().zip(ys.iter()) {
                        if !self.eql_seen(l, r, seen)? {
                            ok = false;
                            break;
                        }
                    }
                    ok
                };
                seen.pop();
                return Ok(result);
            }
            (Value::Hash(x), Value::Hash(y)) => {
                if Rc::ptr_eq(x, y) {
                    return Ok(true);
                }
                let pair = (Rc::as_ptr(x) as usize, Rc::as_ptr(y) as usize);
                if seen.contains(&pair) {
                    return Ok(true);
                }
                seen.push(pair);
                let (xe, ye) = (x.borrow().entries.clone(), y.borrow().entries.clone());
                let mut result = xe.len() == ye.len();
                if result {
                    'outer: for (k, v) in &xe {
                        let mut matched = None;
                        for (k2, v2) in &ye {
                            if self.eql_seen(k, k2, seen)? {
                                matched = Some(v2.clone());
                                break;
                            }
                        }
                        match matched {
                            Some(v2) => {
                                if !self.eql_seen(v, &v2, seen)? {
                                    result = false;
                                    break 'outer;
                                }
                            }
                            None => {
                                result = false;
                                break 'outer;
                            }
                        }
                    }
                }
                seen.pop();
                return Ok(result);
            }
            _ => {}
        }
        let r = self.send(a.clone(), "eql?", vec![b.clone()], None)?;
        Ok(r.truthy())
    }

    pub fn hash_set(
        &mut self,
        h: &Rc<RefCell<HashObj>>,
        key: Value,
        val: Value,
    ) -> Result<(), Flow> {
        if h.borrow().compare_by_identity {
            let len = h.borrow().entries.len();
            for i in 0..len {
                if Value::identity_eq(&h.borrow().entries[i].0, &key) {
                    h.borrow_mut().entries[i].1 = val;
                    return Ok(());
                }
            }
            self.check_collection_size(len + 1)?;
            h.borrow_mut().entries.push((key, val));
            return Ok(());
        }
        let len = h.borrow().entries.len();
        for i in 0..len {
            let k = h.borrow().entries[i].0.clone();
            let same = if Value::eql_shallow(&k, &key) {
                true
            } else if is_primitive_hash_key(&k) && is_primitive_hash_key(&key) {
                false
            } else {
                // Ruby `eql?` may run; the key being stored answers it.
                let r = self.eql(&key, &k)?;
                self.hash_guard(h, len, i, &k)?;
                r
            };
            if same {
                h.borrow_mut().entries[i].1 = val;
                return Ok(());
            }
        }
        // Ruby stores a frozen copy of a mutable string key, so later changes
        // to the caller's string cannot change the hash's key.
        let key = match key {
            Value::Str(s) if !s.borrow().frozen => Value::Str(Rc::new(RefCell::new(StrObj {
                ivars: std::collections::HashMap::new(),
                s: s.borrow().s.clone(),
                frozen: true,
                class: None,
                singleton_methods: HashMap::new(),
                bytes: s.borrow().bytes.clone(),
            }))),
            other => other,
        };
        self.check_collection_size(h.borrow().entries.len() + 1)?;
        h.borrow_mut().entries.push((key, val));
        Ok(())
    }

    pub fn hash_get(
        &mut self,
        h: &Rc<RefCell<HashObj>>,
        key: &Value,
    ) -> Result<Option<Value>, Flow> {
        if h.borrow().compare_by_identity {
            let len = h.borrow().entries.len();
            for i in 0..len {
                if Value::identity_eq(&h.borrow().entries[i].0, key) {
                    return Ok(Some(h.borrow().entries[i].1.clone()));
                }
            }
            return Ok(None);
        }
        let len = h.borrow().entries.len();
        for i in 0..len {
            let k = h.borrow().entries[i].0.clone();
            let same = if Value::eql_shallow(&k, key) {
                true
            } else if is_primitive_hash_key(&k) && is_primitive_hash_key(key) {
                false
            } else {
                // The key being looked up answers `eql?` against the stored key,
                // as mruby does; a reentrant mutation is refused.
                let r = self.eql(key, &k)?;
                self.hash_guard(h, len, i, &k)?;
                r
            };
            if same {
                return Ok(Some(h.borrow().entries[i].1.clone()));
            }
        }
        Ok(None)
    }

    pub fn hash_delete(
        &mut self,
        h: &Rc<RefCell<HashObj>>,
        key: &Value,
    ) -> Result<Option<Value>, Flow> {
        if h.borrow().compare_by_identity {
            let len = h.borrow().entries.len();
            for i in 0..len {
                if Value::identity_eq(&h.borrow().entries[i].0, key) {
                    return Ok(Some(h.borrow_mut().entries.remove(i).1));
                }
            }
            return Ok(None);
        }
        let len = h.borrow().entries.len();
        for i in 0..len {
            let k = h.borrow().entries[i].0.clone();
            let same = if Value::eql_shallow(&k, key) {
                true
            } else if is_primitive_hash_key(&k) && is_primitive_hash_key(key) {
                false
            } else {
                let r = self.eql(key, &k)?;
                self.hash_guard(h, len, i, &k)?;
                r
            };
            if same {
                return Ok(Some(h.borrow_mut().entries.remove(i).1));
            }
        }
        Ok(None)
    }

    /// Refuse to keep reading a hash that a Ruby callback moved underneath us.
    fn hash_guard(
        &mut self,
        h: &Rc<RefCell<HashObj>>,
        len: usize,
        i: usize,
        key: &Value,
    ) -> Result<(), Flow> {
        let ok = {
            let hb = h.borrow();
            hb.entries.len() == len
                && i < hb.entries.len()
                && Value::identity_eq(&hb.entries[i].0, key)
        };
        if ok {
            Ok(())
        } else {
            Err(self.raise_exc("RuntimeError", "hash modified during iteration"))
        }
    }

    pub fn to_s_value(&mut self, v: &Value) -> Result<String, Flow> {
        Ok(match v {
            Value::Nil => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => float_to_s(*f),
            Value::Symbol(s) => s.to_string(),
            Value::Str(s) => s.borrow().s.clone(),
            Value::Array(_) | Value::Hash(_) | Value::Range(_) => self.inspect_value(v)?,
            Value::Proc(_) => format!("#<Proc:0x{:x}>", self.object_id(v)),
            Value::Class(c) => {
                // A class is an object: a `def self.to_s` is answered, while a
                // class that says nothing of its own is spelled by its path.
                let s = self.send(v.clone(), "to_s", Vec::new(), None)?;
                match s {
                    Value::Str(st) => st.borrow().s.clone(),
                    _ => c.borrow().name.clone(),
                }
            }
            Value::Obj(_) => {
                let s = self.send(v.clone(), "to_s", Vec::new(), None)?;
                match s {
                    Value::Str(st) => st.borrow().s.clone(),
                    // A `to_s` that answers no String is not taken at its
                    // word; the object gets its default representation.
                    _ => self.describe(v),
                }
            }
            Value::Ex(e) => {
                let e = e.borrow();
                if e.message.is_empty() {
                    e.class.borrow().name.clone()
                } else {
                    e.message.clone()
                }
            }
        })
    }

    pub fn inspect_value(&mut self, v: &Value) -> Result<String, Flow> {
        let mut seen = Vec::new();
        self.inspect_value_seen(v, &mut seen)
    }

    pub fn inspect_value_seen(&mut self, v: &Value, seen: &mut Vec<usize>) -> Result<String, Flow> {
        Ok(match v {
            Value::Nil => "nil".into(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => float_to_s(*f),
            Value::Symbol(s) => {
                if is_plain_symbol(s) {
                    format!(":{s}")
                } else {
                    format!(":{}", inspect_string(s))
                }
            }
            Value::Str(s) => inspect_string(&s.borrow().s),
            Value::Array(a) => {
                let id = Rc::as_ptr(a) as usize;
                if seen.contains(&id) {
                    "[...]".into()
                } else {
                    seen.push(id);
                    let elems = a.borrow().elems.clone();
                    let mut parts = Vec::with_capacity(elems.len());
                    for e in &elems {
                        parts.push(self.inspect_value_seen(e, seen)?);
                    }
                    seen.pop();
                    format!("[{}]", parts.join(", "))
                }
            }
            Value::Hash(h) => {
                let id = Rc::as_ptr(h) as usize;
                if seen.contains(&id) {
                    "{...}".into()
                } else {
                    seen.push(id);
                    let entries = h.borrow().entries.clone();
                    let mut parts = Vec::with_capacity(entries.len());
                    for (k, val) in &entries {
                        let key = match k {
                            Value::Symbol(s) if is_plain_symbol(s) => format!("{s}: "),
                            _ => format!("{} => ", self.inspect_value_seen(k, seen)?),
                        };
                        let value = self.inspect_value_seen(val, seen)?;
                        parts.push(format!("{key}{value}"));
                    }
                    seen.pop();
                    format!("{{{}}}", parts.join(", "))
                }
            }
            Value::Range(r) => {
                let begin = if r.begin.is_nil() {
                    String::new()
                } else {
                    self.inspect_value_seen(&r.begin, seen)?
                };
                let end = if r.end.is_nil() {
                    String::new()
                } else {
                    self.inspect_value_seen(&r.end, seen)?
                };
                format!("{begin}{}{end}", if r.exclude_end { "..." } else { ".." })
            }
            Value::Proc(_) => format!("#<Proc:0x{:x}>", self.object_id(v)),
            Value::Class(c) => c.borrow().name.clone(),
            Value::Obj(_) => {
                let s = self.send(v.clone(), "inspect", Vec::new(), None)?;
                match s {
                    Value::Str(st) => st.borrow().s.clone(),
                    other => self.to_s_value(&other)?,
                }
            }
            Value::Ex(e) => {
                let e = e.borrow();
                if e.message.is_empty() {
                    e.class.borrow().name.clone()
                } else {
                    format!("#<{}: {}>", e.class.borrow().name, e.message)
                }
            }
        })
    }

    pub fn object_id(&self, v: &Value) -> u64 {
        match v {
            Value::Nil => 8,
            Value::Bool(false) => 0,
            Value::Bool(true) => 20,
            Value::Int(i) => (*i as u64).wrapping_mul(2).wrapping_add(1),
            Value::Float(f) => f.to_bits() ^ 0x5a5a_5a5a,
            Value::Symbol(s) => s.as_ptr() as u64,
            Value::Str(s) => Rc::as_ptr(s) as u64,
            Value::Array(a) => Rc::as_ptr(a) as u64,
            Value::Hash(h) => Rc::as_ptr(h) as u64,
            Value::Range(r) => Rc::as_ptr(r) as u64,
            Value::Proc(p) => Rc::as_ptr(p) as u64,
            Value::Obj(o) => Rc::as_ptr(o) as u64,
            Value::Class(c) => Rc::as_ptr(c) as u64,
            Value::Ex(e) => Rc::as_ptr(e) as u64,
        }
    }

    pub fn type_error(&mut self, msg: impl Into<String>) -> Flow {
        self.raise_exc("TypeError", msg)
    }

    pub fn argument_error(&mut self, msg: impl Into<String>) -> Flow {
        self.raise_exc("ArgumentError", msg)
    }

    pub fn raise_exc(&mut self, class_name: &str, msg: impl Into<String>) -> Flow {
        let class = self
            .rt
            .borrow()
            .classes
            .get(class_name)
            .cloned()
            .unwrap_or_else(|| self.rt.borrow().class("RuntimeError"));
        let ex = ExObj::new(class, msg);
        // A C-level raise happens while whatever `$!` names is being handled,
        // so the new exception takes it as its cause. SystemStackError is
        // preallocated and shared, so it carries no cause.
        if class_name != "SystemStackError"
            && let Some(bang) = self.get_bang()
        {
            ex.borrow_mut().cause = Some(bang);
        }
        self.attach_backtrace(&ex);
        self.rt.borrow_mut().current_exception = Some(ex.clone());
        Flow::Error(Value::Ex(ex))
    }

    /// Record the current Ruby call stack on an exception that has none yet.
    pub fn attach_backtrace(&self, ex: &ExVal) {
        let mut e = ex.borrow_mut();
        if e.stack.is_empty() {
            e.stack = self
                .frames
                .iter()
                .rev()
                .map(|f| f.method_name.clone())
                .collect();
        }
    }

    /// The exception named by `$!` while a rescue/ensure clause runs.
    pub fn get_bang(&self) -> Option<crate::value::ExVal> {
        match self.rt.borrow().globals.get("$!") {
            Some(Value::Ex(e)) => Some(e.clone()),
            _ => None,
        }
    }

    pub fn set_bang(&mut self, e: Option<crate::value::ExVal>) {
        let v = match e {
            Some(e) => Value::Ex(e),
            None => Value::Nil,
        };
        self.rt.borrow_mut().globals.insert("$!".to_string(), v);
    }

    /// Set the `cause` of `ex` following `raise`'s rules. An explicit `nil`
    /// suppresss taking `$!` but leaves any cause already there; an explicit
    /// exception replaces it (unless it is `ex` itself or would form a cycle).
    pub fn apply_cause(
        &mut self,
        ex: &crate::value::ExVal,
        explicit: Option<&Value>,
    ) -> Result<(), Flow> {
        if ex.borrow().frozen {
            return Ok(());
        }
        match explicit {
            Some(Value::Nil) => {}
            Some(v) => {
                let c = match v {
                    Value::Ex(e) => e.clone(),
                    _ => return Err(self.type_error("exception object expected")),
                };
                if !Rc::ptr_eq(&c, ex) {
                    let mut cur = Some(c.clone());
                    let mut steps = 0;
                    while let Some(e) = cur {
                        if Rc::ptr_eq(&e, ex) {
                            return Err(self.raise_exc("ArgumentError", "circular causes"));
                        }
                        cur = e.borrow().cause.clone();
                        steps += 1;
                        if steps > 10_000 {
                            break;
                        }
                    }
                    ex.borrow_mut().cause = Some(c);
                }
            }
            None => {
                let needs = ex.borrow().cause.is_none();
                if needs && let Some(bang) = self.get_bang() {
                    // Taking a cause that already leads back here would make
                    // a cycle; leave the cause unset instead.
                    let mut cur = Some(bang.clone());
                    let mut steps = 0;
                    let mut cycle = false;
                    while let Some(e) = cur {
                        if Rc::ptr_eq(&e, ex) {
                            cycle = true;
                            break;
                        }
                        cur = e.borrow().cause.clone();
                        steps += 1;
                        if steps > 10_000 {
                            break;
                        }
                    }
                    if !cycle && !Rc::ptr_eq(&bang, ex) {
                        ex.borrow_mut().cause = Some(bang);
                    }
                }
            }
        }
        Ok(())
    }

    /// Raise a `NameError` that also names the offending symbol (`e.name`).
    pub fn raise_named_error(
        &mut self,
        class_name: &str,
        msg: impl Into<String>,
        name: &str,
    ) -> Flow {
        let f = self.raise_exc(class_name, msg);
        if let Flow::Error(Value::Ex(e)) = &f {
            e.borrow_mut()
                .ivars
                .insert("@name".to_string(), Value::symbol(name));
        }
        f
    }

    pub fn raise_value(&mut self, v: Value) -> Flow {
        match v {
            Value::Ex(e) => {
                self.attach_backtrace(&e);
                self.rt.borrow_mut().current_exception = Some(e.clone());
                Flow::Error(Value::Ex(e))
            }
            Value::Str(s) => self.raise_exc("RuntimeError", s.borrow().s.clone()),
            Value::Class(c) => {
                let msg = c.borrow().name.clone();
                let ex = ExObj::new(c.clone(), msg);
                self.attach_backtrace(&ex);
                self.rt.borrow_mut().current_exception = Some(ex.clone());
                Flow::Error(Value::Ex(ex))
            }
            other => {
                let msg = self
                    .to_s_value(&other)
                    .unwrap_or_else(|_| "uncaught throw".into());
                self.raise_exc("TypeError", msg)
            }
        }
    }

    pub fn describe(&self, v: &Value) -> String {
        match v {
            Value::Nil => "nil".into(),
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => float_to_s(*f),
            Value::Symbol(s) => format!(":{s}"),
            Value::Str(s) => inspect_string(&s.borrow().s),
            Value::Array(_) => "[...]".into(),
            Value::Hash(_) => "{...}".into(),
            Value::Range(_) => "(..)".into(),
            Value::Proc(_) => "#<Proc>".into(),
            Value::Obj(o) => format!("#<{}>", o.borrow().class.borrow().name),
            Value::Class(c) => c.borrow().name.clone(),
            Value::Ex(e) => format!("#<{}>", e.borrow().class.borrow().name),
        }
    }

    // ----- misc used by builtins -----------------------------------------

    pub fn check_arity(
        &mut self,
        args: &[Value],
        min: usize,
        max: Option<usize>,
        name: &str,
    ) -> Result<(), Flow> {
        if args.len() < min || max.map(|m| args.len() > m).unwrap_or(false) {
            let expected = match max {
                Some(m) if m == min => format!("{m}"),
                Some(m) => format!("{min}..{m}"),
                None => format!("{min}+"),
            };
            return Err(self.argument_error(format!(
                "wrong number of arguments (given {}, expected {expected}) for {name}",
                args.len()
            )));
        }
        Ok(())
    }

    pub fn expect_int(&mut self, v: &Value) -> Result<i64, Flow> {
        match v {
            Value::Int(i) => Ok(*i),
            _ => Err(self.type_error(format!(
                "no implicit conversion of {} into Integer",
                self.describe(v)
            ))),
        }
    }

    pub fn expect_str(&mut self, v: &Value) -> Result<String, Flow> {
        match v {
            Value::Str(s) => Ok(s.borrow().s.clone()),
            _ => Err(self.type_error(format!(
                "no implicit conversion of {} into String",
                self.describe(v)
            ))),
        }
    }

    pub fn expect_array(&mut self, v: &Value) -> Result<Rc<RefCell<ArrayObj>>, Flow> {
        match v {
            Value::Array(a) => Ok(a.clone()),
            _ => Err(self.type_error("expected Array")),
        }
    }

    pub fn expect_hash(&mut self, v: &Value) -> Result<Rc<RefCell<HashObj>>, Flow> {
        match v {
            Value::Hash(h) => Ok(h.clone()),
            _ => Err(self.type_error("expected Hash")),
        }
    }

    pub fn test_pass(&mut self, name: &str) {
        self.rt.borrow_mut().test_results.push(TestOutcome {
            name: name.into(),
            status: TestStatus::Pass,
            message: String::new(),
        });
    }

    pub fn test_fail(&mut self, name: &str, message: String) {
        self.rt.borrow_mut().test_results.push(TestOutcome {
            name: name.into(),
            status: TestStatus::Fail,
            message,
        });
    }

    pub fn test_skip(&mut self, name: &str) {
        self.rt.borrow_mut().test_results.push(TestOutcome {
            name: name.into(),
            status: TestStatus::Skip,
            message: String::new(),
        });
    }
}

fn is_plain_symbol(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false)
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '?' || c == '!' || c == '=')
}

impl Default for Interp {
    fn default() -> Self {
        Interp::new(Rc::new(RefCell::new(Runtime::new())))
    }
}

pub(crate) fn apply_vis(class: &mut crate::value::ClassObj, singleton: bool, name: &str, vis: Vis) {
    let (private, protected) = if singleton {
        (
            &mut class.singleton_private_methods,
            &mut class.singleton_protected_methods,
        )
    } else {
        (&mut class.private_methods, &mut class.protected_methods)
    };
    match vis {
        Vis::Public => {
            private.remove(name);
            protected.remove(name);
        }
        Vis::Private => {
            protected.remove(name);
            private.insert(name.to_string());
        }
        Vis::Protected => {
            private.remove(name);
            protected.insert(name.to_string());
        }
    }
}

// Keep the compiler aware that these types are part of the public value model.
const _: () = {
    fn _assert_types(_: &StrObj, _: &HashObj, _: &ObjObj, _: &ExVal) {}
};

/// Keys whose `eql?` never runs Ruby, so hash scans need no reentry guard for
/// them.
fn is_primitive_hash_key(v: &Value) -> bool {
    matches!(
        v,
        Value::Nil
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::Symbol(_)
    )
}
