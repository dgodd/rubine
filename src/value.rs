//! Runtime values and the object model.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use crate::ast::{BlockLit, Params};
use crate::interp::{Flow, Interp};

pub type RtResult = Result<Value, Flow>;

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Symbol(Rc<str>),
    Str(Rc<RefCell<StrObj>>),
    Array(Rc<RefCell<ArrayObj>>),
    Hash(Rc<RefCell<HashObj>>),
    Range(Rc<RangeObj>),
    Proc(Rc<ProcObj>),
    Obj(Rc<RefCell<ObjObj>>),
    Class(Class),
    Ex(ExVal),
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(f, "nil"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x:?}"),
            Value::Symbol(s) => write!(f, ":{s}"),
            Value::Str(_) => write!(f, "<String>"),
            Value::Array(_) => write!(f, "<Array>"),
            Value::Hash(_) => write!(f, "<Hash>"),
            Value::Range(_) => write!(f, "<Range>"),
            Value::Proc(_) => write!(f, "<Proc>"),
            Value::Obj(_) => write!(f, "<Object>"),
            Value::Class(c) => write!(f, "<Class {}>", c.borrow().name),
            Value::Ex(e) => write!(f, "<Exception {}>", e.borrow().message),
        }
    }
}

impl Value {
    pub fn string(s: impl Into<String>) -> Value {
        Value::Str(Rc::new(RefCell::new(StrObj {
            ivars: std::collections::HashMap::new(),
            s: s.into(),
            frozen: false,
            class: None,
            singleton_methods: HashMap::new(),
            bytes: None,
        })))
    }

    /// Build a string from raw bytes, keeping the bytes when they are not
    /// valid UTF-8 (Ruby strings are byte strings).
    pub fn string_from_bytes(raw: Vec<u8>) -> Value {
        match String::from_utf8(raw) {
            Ok(s) => Value::string(s),
            Err(e) => {
                let raw = e.into_bytes();
                let s = String::from_utf8_lossy(&raw).into_owned();
                Value::Str(Rc::new(RefCell::new(StrObj {
                    ivars: std::collections::HashMap::new(),
                    s,
                    frozen: false,
                    class: None,
                    singleton_methods: HashMap::new(),
                    bytes: Some(raw),
                })))
            }
        }
    }

    /// A string that is an instance of a user subclass of String.
    pub fn string_of_class(s: impl Into<String>, class: Class) -> Value {
        Value::Str(Rc::new(RefCell::new(StrObj {
            ivars: std::collections::HashMap::new(),
            s: s.into(),
            frozen: false,
            class: Some(class),
            singleton_methods: HashMap::new(),
            bytes: None,
        })))
    }

    /// Decode a literal assembled by the lexer, turning raw-byte markers back
    /// into bytes.
    pub fn string_from_literal(s: String) -> Value {
        let has_marker = s.chars().any(|c| (0xE000..=0xE0FF).contains(&(c as u32)));
        if !has_marker {
            return Value::string(s);
        }
        let mut raw = Vec::with_capacity(s.len());
        for c in s.chars() {
            let u = c as u32;
            if (0xE000..=0xE0FF).contains(&u) {
                raw.push((u - 0xE000) as u8);
            } else {
                let mut buf = [0u8; 4];
                raw.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
        Value::string_from_bytes(raw)
    }

    pub fn symbol(s: impl Into<String>) -> Value {
        Value::Symbol(Rc::from(s.into().as_str()))
    }

    pub fn array(v: Vec<Value>) -> Value {
        Value::Array(Rc::new(RefCell::new(ArrayObj {
            ivars: std::collections::HashMap::new(),
            elems: v,
            frozen: false,
            class: None,
        })))
    }

    /// An array whose `class` is a user subclass of Array.
    pub fn array_of_class(v: Vec<Value>, class: Class) -> Value {
        Value::Array(Rc::new(RefCell::new(ArrayObj {
            ivars: std::collections::HashMap::new(),
            elems: v,
            frozen: false,
            class: Some(class),
        })))
    }

    pub fn hash(v: Vec<(Value, Value)>) -> Value {
        Value::Hash(Rc::new(RefCell::new(HashObj {
            keywords: false,
            entries: v,
            default: None,
            frozen: false,
            class: None,
            ivars: HashMap::new(),
            default_proc: None,
            compare_by_identity: false,
            singleton_methods: std::collections::HashMap::new(),
        })))
    }

    /// A hash whose `class` is a user subclass of Hash.
    pub fn hash_of_class(class: Class, default: Option<Value>) -> Value {
        Value::Hash(Rc::new(RefCell::new(HashObj {
            keywords: false,
            entries: Vec::new(),
            default,
            frozen: false,
            class: Some(class),
            ivars: HashMap::new(),
            default_proc: None,
            compare_by_identity: false,
            singleton_methods: std::collections::HashMap::new(),
        })))
    }

    pub fn truthy(&self) -> bool {
        !matches!(self, Value::Nil | Value::Bool(false))
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }

    pub fn as_str(&self) -> Option<String> {
        match self {
            Value::Str(s) => Some(s.borrow().s.clone()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nil => "NilClass",
            Value::Bool(true) => "TrueClass",
            Value::Bool(false) => "FalseClass",
            Value::Int(_) => "Integer",
            Value::Float(_) => "Float",
            Value::Symbol(_) => "Symbol",
            Value::Str(_) => "String",
            Value::Array(_) => "Array",
            Value::Hash(_) => "Hash",
            Value::Range(_) => "Range",
            Value::Proc(_) => "Proc",
            Value::Obj(_) => "Object",
            Value::Class(c) => {
                if c.borrow().is_module {
                    "Module"
                } else {
                    "Class"
                }
            }
            Value::Ex(_) => "Exception",
        }
    }
}

#[derive(Debug)]
pub struct StrObj {
    pub s: String,
    pub frozen: bool,
    /// Set when the string is an instance of a user subclass of String.
    pub class: Option<Class>,
    pub singleton_methods: HashMap<String, Method>,
    pub ivars: HashMap<String, Value>,
    /// Raw bytes when `s` is not a faithful UTF-8 rendering (Ruby strings are
    /// byte strings, so `"\xFF"` has one byte, not a UTF-8 encoding of U+00FF).
    pub bytes: Option<Vec<u8>>,
}

impl StrObj {
    pub fn raw_bytes(&self) -> Vec<u8> {
        match &self.bytes {
            Some(b) => b.clone(),
            None => self.s.as_bytes().to_vec(),
        }
    }
}

/// Length in bytes of a UTF-8 character starting at `i`, or 1 when the bytes
/// there do not spell a valid character (overlong, surrogate, out of range,
/// truncated). This matches mruby's character counting.
pub fn utf8_char_len(bytes: &[u8], i: usize) -> usize {
    let c = bytes[i];
    let n = if c < 0x80 {
        1
    } else if c < 0xC2 {
        1
    } else if c < 0xE0 {
        2
    } else if c < 0xF0 {
        3
    } else if c < 0xF5 {
        4
    } else {
        1
    };
    if n == 1 {
        return 1;
    }
    if i + n > bytes.len() {
        return 1;
    }
    for b in &bytes[i + 1..i + n] {
        if b & 0xC0 != 0x80 {
            return 1;
        }
    }
    let mut v = (c as u32) & (0x7F >> n);
    for b in &bytes[i + 1..i + n] {
        v = (v << 6) | ((*b as u32) & 0x3F);
    }
    let min = [0, 0x80, 0x800, 0x10000][n - 1];
    if v < min || v > 0x10FFFF || (0xD800..=0xDFFF).contains(&v) {
        1
    } else {
        n
    }
}

pub struct ArrayObj {
    pub elems: Vec<Value>,
    pub frozen: bool,
    /// Set when the array is an instance of a user subclass of Array.
    pub class: Option<Class>,
    pub ivars: HashMap<String, Value>,
}

impl fmt::Debug for ArrayObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArrayObj")
            .field("elems", &self.elems)
            .field("frozen", &self.frozen)
            .finish()
    }
}

pub struct HashObj {
    /// Insertion-ordered entries. Lookups use Ruby's `eql?` semantics.
    pub entries: Vec<(Value, Value)>,
    pub default: Option<Value>,
    pub frozen: bool,
    /// Set when the hash is an instance of a user subclass of Hash.
    pub class: Option<Class>,
    pub ivars: HashMap<String, Value>,
    pub default_proc: Option<Rc<ProcObj>>,
    /// When true, keys are matched by object identity instead of `eql?`.
    pub compare_by_identity: bool,
    /// True when this hash was built from call-site keyword syntax, so it may
    /// be consumed as keyword arguments rather than a positional Hash.
    pub keywords: bool,
    /// Methods defined on this particular hash (`def h.default`).
    pub singleton_methods: HashMap<String, Method>,
}

impl fmt::Debug for HashObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HashObj")
            .field("entries", &self.entries)
            .field("default", &self.default)
            .field("frozen", &self.frozen)
            .finish()
    }
}

impl HashObj {
    pub fn get(&self, key: &Value) -> Option<Value> {
        // Fast path for common primitive keys; `eql?` for the rest is done by
        // the interpreter before calling into this method.
        self.entries
            .iter()
            .find(|(k, _)| Value::eql_shallow(k, key))
            .map(|(_, v)| v.clone())
    }

    pub fn get_index(&self, key: &Value) -> Option<usize> {
        self.entries
            .iter()
            .position(|(k, _)| Value::eql_shallow(k, key))
    }

    pub fn insert(&mut self, key: Value, value: Value) -> Option<Value> {
        if let Some(i) = self.get_index(&key) {
            let old = std::mem::replace(&mut self.entries[i].1, value);
            Some(old)
        } else {
            self.entries.push((key, value));
            None
        }
    }
}

impl Value {
    /// Non-reentrant `eql?`: used for hash key lookup where calling a Ruby
    /// method would require the interpreter. User-defined objects fall back to
    /// identity here, which is adequate for the embedded use case.
    pub fn eql_shallow(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Float(x), Value::Float(y)) => x == y,
            (Value::Symbol(x), Value::Symbol(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x.borrow().s == y.borrow().s,
            (Value::Obj(x), Value::Obj(y)) => Rc::ptr_eq(x, y),
            (Value::Class(x), Value::Class(y)) => Rc::ptr_eq(x, y),
            (Value::Array(x), Value::Array(y)) => {
                if Rc::ptr_eq(x, y) {
                    return true;
                }
                let (x, y) = (x.borrow(), y.borrow());
                x.elems.len() == y.elems.len()
                    && x.elems
                        .iter()
                        .zip(y.elems.iter())
                        .all(|(a, b)| Value::eql_shallow(a, b))
            }
            (Value::Hash(x), Value::Hash(y)) => {
                if Rc::ptr_eq(x, y) {
                    return true;
                }
                let (x, y) = (x.borrow(), y.borrow());
                x.entries.len() == y.entries.len()
                    && x.entries.iter().all(|(k, v)| {
                        y.get_index(k)
                            .map(|i| Value::eql_shallow(&y.entries[i].1, v))
                            .unwrap_or(false)
                    })
            }
            (Value::Range(x), Value::Range(y)) => {
                x.exclude_end == y.exclude_end
                    && Value::eql_shallow(&x.begin, &y.begin)
                    && Value::eql_shallow(&x.end, &y.end)
            }
            (Value::Proc(x), Value::Proc(y)) => Rc::ptr_eq(x, y),
            (Value::Ex(x), Value::Ex(y)) => Rc::ptr_eq(x, y),
            _ => false,
        }
    }

    /// Object identity used by `Hash#compare_by_identity`.
    pub fn identity_eq(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
            (Value::Symbol(x), Value::Symbol(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => Rc::ptr_eq(x, y),
            (Value::Array(x), Value::Array(y)) => Rc::ptr_eq(x, y),
            (Value::Hash(x), Value::Hash(y)) => Rc::ptr_eq(x, y),
            (Value::Range(x), Value::Range(y)) => Rc::ptr_eq(x, y),
            (Value::Proc(x), Value::Proc(y)) => Rc::ptr_eq(x, y),
            (Value::Obj(x), Value::Obj(y)) => Rc::ptr_eq(x, y),
            (Value::Class(x), Value::Class(y)) => Rc::ptr_eq(x, y),
            (Value::Ex(x), Value::Ex(y)) => Rc::ptr_eq(x, y),
            _ => false,
        }
    }
}

pub type Class = Rc<RefCell<ClassObj>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vis {
    Public,
    Private,
    Protected,
}

pub fn new_class(name: impl Into<String>, superclass: Option<Class>, is_module: bool) -> Class {
    Rc::new(RefCell::new(ClassObj {
        name: name.into(),
        is_module,
        superclass,
        methods: HashMap::new(),
        singleton_methods: HashMap::new(),
        constants: HashMap::new(),
        includes: Vec::new(),
        ivars: HashMap::new(),
        prepends: Vec::new(),
        private_methods: HashSet::new(),
        protected_methods: HashSet::new(),
        singleton_private_methods: HashSet::new(),
        singleton_protected_methods: HashSet::new(),
        undef_methods: HashSet::new(),
        singleton_undef_methods: HashSet::new(),
        frozen: false,
        dup_of: None,
        private_constants: HashSet::new(),
        deprecated_constants: HashSet::new(),
        module_function_mode: false,
        lexical_parent: None,
    }))
}

pub struct ClassObj {
    pub name: String,
    pub is_module: bool,
    pub superclass: Option<Class>,
    pub methods: HashMap<String, Method>,
    pub singleton_methods: HashMap<String, Method>,
    pub constants: HashMap<String, Value>,
    pub includes: Vec<Class>,
    pub ivars: HashMap<String, Value>,
    pub prepends: Vec<Class>,
    pub private_methods: HashSet<String>,
    pub protected_methods: HashSet<String>,
    pub singleton_private_methods: HashSet<String>,
    pub singleton_protected_methods: HashSet<String>,
    pub undef_methods: HashSet<String>,
    pub singleton_undef_methods: HashSet<String>,
    pub frozen: bool,
    /// When this class was produced by `dup`/`clone`, the class it copies, so
    /// `Class.new` can still tell which core value shape it represents.
    pub dup_of: Option<Class>,
    pub private_constants: HashSet<String>,
    pub deprecated_constants: HashSet<String>,
    /// Set by the no-argument `module_function`; later `def`s also become
    /// singleton methods and turn private.
    pub module_function_mode: bool,
    /// The class/module this one is lexically nested in, for constant lookup.
    pub lexical_parent: Option<Class>,
}

impl fmt::Debug for ClassObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClassObj")
            .field("name", &self.name)
            .field("is_module", &self.is_module)
            .finish()
    }
}

#[derive(Clone)]
pub enum Method {
    Native(NativeFn),
    Ruby(Rc<RubyMethod>),
    AttrReader(String),
    AttrWriter(String),
    Proc(Rc<ProcObj>),
}

pub type NativeFn = fn(&mut Interp, Value, Vec<Value>, Option<Rc<ProcObj>>) -> RtResult;

pub struct RubyMethod {
    pub name: String,
    pub params: Params,
    pub body: Rc<Vec<crate::ast::Node>>,
    pub defining_class: Class,
    /// Lexical class for constant lookup in the method body. Differs from
    /// `defining_class` when the method was written in a `class_eval` block.
    pub const_scope: Option<Class>,
    /// When the method was written inside a `class << target` body, this is
    /// that target; a `def` in the method body then defines singleton methods
    /// on it.
    pub singleton_target: Option<Value>,
}

impl fmt::Debug for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Method::Native(_) => write!(f, "Native"),
            Method::Ruby(m) => write!(f, "Ruby({})", m.name),
            Method::AttrReader(n) => write!(f, "AttrReader({n})"),
            Method::AttrWriter(n) => write!(f, "AttrWriter({n})"),
            Method::Proc(_) => write!(f, "Proc"),
        }
    }
}

pub struct Env {
    pub parent: Option<Rc<Env>>,
    pub vars: RefCell<HashMap<String, Value>>,
    pub is_block: bool,
}

impl Env {
    pub fn root() -> Rc<Env> {
        Rc::new(Env {
            parent: None,
            vars: RefCell::new(HashMap::new()),
            is_block: false,
        })
    }

    pub fn child(parent: &Rc<Env>, is_block: bool) -> Rc<Env> {
        Rc::new(Env {
            parent: Some(parent.clone()),
            vars: RefCell::new(HashMap::new()),
            is_block,
        })
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        if let Some(v) = self.vars.borrow().get(name) {
            return Some(v.clone());
        }
        self.parent.as_ref().and_then(|p| p.get(name))
    }

    /// Assign following Ruby block semantics: assignments to an existing
    /// variable in an enclosing block update it; otherwise the variable becomes
    /// local to the current scope.
    pub fn set(&self, name: &str, value: Value) {
        if self.vars.borrow().contains_key(name) {
            self.vars.borrow_mut().insert(name.to_string(), value);
            return;
        }
        if self.is_block
            && let Some(parent) = &self.parent
            && parent.contains(name)
        {
            parent.set(name, value);
            return;
        }
        self.vars.borrow_mut().insert(name.to_string(), value);
    }

    pub fn define(&self, name: &str, value: Value) {
        self.vars.borrow_mut().insert(name.to_string(), value);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.vars.borrow().contains_key(name)
            || self
                .parent
                .as_ref()
                .map(|p| p.contains(name))
                .unwrap_or(false)
    }
}

pub struct RangeObj {
    pub begin: Value,
    pub end: Value,
    pub exclude_end: bool,
    /// Set when the range is an instance of a user subclass of Range.
    pub class: Option<Class>,
}

pub struct ProcObj {
    pub kind: ProcKind,
    pub lambda: bool,
    pub ivars: std::cell::RefCell<HashMap<String, Value>>,
    pub singleton_methods: std::cell::RefCell<HashMap<String, Method>>,
}

pub enum ProcKind {
    Ruby {
        params: Params,
        body: Rc<Vec<crate::ast::Node>>,
        env: Rc<Env>,
        self_val: Value,
        defining_class: Class,
        yield_block: Option<Rc<ProcObj>>,
        /// Enclosing method name/class, so `super` inside a block resolves
        /// against the method the block was written in.
        super_name: Option<String>,
        super_class: Option<Class>,
        /// Set for blocks evaluated by `instance_eval`, so `def` inside them
        /// defines singleton methods on the receiver.
        singleton_for: Option<Value>,
        /// Lexical class for constant lookup, kept from where the block was
        /// written even when `class_eval` rebinds its definition target.
        const_scope: Option<Class>,
        /// Default method visibility of the scope the block was written in, so
        /// a `def` inside a lambda keeps it when the lambda runs later.
        lexical_vis: Option<Vis>,
    },
    Native(Rc<dyn Fn(&mut Interp, Vec<Value>) -> RtResult>),
}

impl fmt::Debug for ProcObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcObj")
            .field("lambda", &self.lambda)
            .field(
                "kind",
                &match &self.kind {
                    ProcKind::Ruby { .. } => "ruby",
                    ProcKind::Native(_) => "native",
                },
            )
            .finish()
    }
}

impl ProcObj {
    pub fn from_block(
        block: &BlockLit,
        env: Rc<Env>,
        self_val: Value,
        defining_class: Class,
        yield_block: Option<Rc<ProcObj>>,
        super_name: Option<String>,
        super_class: Option<Class>,
        const_scope: Option<Class>,
        lexical_vis: Option<Vis>,
    ) -> Rc<ProcObj> {
        Rc::new(ProcObj {
            ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
            singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
            lambda: false,
            kind: ProcKind::Ruby {
                params: block.params.clone(),
                body: block.body.clone(),
                env,
                self_val,
                defining_class,
                yield_block,
                super_name,
                super_class,
                singleton_for: None,
                const_scope,
                lexical_vis,
            },
        })
    }

    pub fn from_lambda(
        block: &BlockLit,
        env: Rc<Env>,
        self_val: Value,
        defining_class: Class,
        yield_block: Option<Rc<ProcObj>>,
        super_name: Option<String>,
        super_class: Option<Class>,
        const_scope: Option<Class>,
        lexical_vis: Option<Vis>,
    ) -> Rc<ProcObj> {
        Rc::new(ProcObj {
            ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
            singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
            lambda: true,
            kind: ProcKind::Ruby {
                params: block.params.clone(),
                body: block.body.clone(),
                env,
                self_val,
                defining_class,
                yield_block,
                super_name,
                super_class,
                singleton_for: None,
                const_scope,
                lexical_vis,
            },
        })
    }

    pub fn native(f: Rc<dyn Fn(&mut Interp, Vec<Value>) -> RtResult>) -> Rc<ProcObj> {
        Rc::new(ProcObj {
            ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
            singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
            lambda: false,
            kind: ProcKind::Native(f),
        })
    }
}

pub struct ObjObj {
    pub class: Class,
    pub ivars: HashMap<String, Value>,
    pub singleton_methods: HashMap<String, Method>,
    pub frozen: bool,
}

pub type ExVal = Rc<RefCell<ExObj>>;

pub struct ExObj {
    pub class: Class,
    pub message: String,
    pub ivars: HashMap<String, Value>,
    pub backtrace: Vec<String>,
    /// Host-facing call stack captured at raise time. Not exposed to Ruby (its
    /// `Exception#backtrace` stays empty, as before).
    pub stack: Vec<String>,
    pub cause: Option<ExVal>,
    pub frozen: bool,
}

impl ExObj {
    pub fn new(class: Class, message: impl Into<String>) -> ExVal {
        Rc::new(RefCell::new(ExObj {
            class,
            message: message.into(),
            ivars: HashMap::new(),
            backtrace: Vec::new(),
            stack: Vec::new(),
            cause: None,
            frozen: false,
        }))
    }
}

pub fn float_to_s(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let abs = f.abs();
    if abs >= 1e15 || abs < 1e-4 {
        // Ruby renders these with scientific notation, e.g. 1.0e+20.
        let s = format!("{:e}", f);
        // Rust: "1e20" / "1.5e-7"; Ruby: "1.0e+20" / "1.5e-07".
        let (mant, exp) = s.split_once('e').unwrap();
        let mant = if mant.contains('.') {
            mant.to_string()
        } else {
            format!("{mant}.0")
        };
        let (sign, digits) = if let Some(rest) = exp.strip_prefix('-') {
            ('-', rest)
        } else {
            ('+', exp)
        };
        let digits = if digits.len() < 2 {
            format!("0{digits}")
        } else {
            digits.to_string()
        };
        format!("{mant}e{sign}{digits}")
    } else {
        let s = format!("{f}");
        if s.contains('.') { s } else { format!("{s}.0") }
    }
}

pub fn inspect_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{0}' => out.push_str("\\0"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\u{1b}' => out.push_str("\\e"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
