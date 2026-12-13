//! Kernel, Object, Module/Class, Comparable and Enumerable.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use super::{
    arg, compare, defs, each_entries, enum_find, enum_map, enum_select, int, need_block, opt_int,
    ordering_of, sort_values, string_arg,
};
use crate::interp::{Flow, Interp, apply_vis};
use crate::runtime::Runtime;
use crate::value::{
    Class, ExObj, ExVal, Method, ObjObj, ProcKind, ProcObj, RangeObj, RtResult, Value, Vis,
    new_class,
};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Kernel",
        &[
            ("puts", k_puts),
            ("print", k_print),
            ("p", k_p),
            ("pp", k_p),
            ("warn", k_warn),
            ("raise", k_raise),
            ("fail", k_raise),
            ("lambda", k_lambda),
            ("proc", k_proc),
            ("loop", k_loop),
            ("block_given?", k_block_given),
            ("iterator?", k_block_given),
            ("__method__", k_method_name),
            ("Integer", k_integer),
            ("Float", k_float),
            ("String", k_string),
            ("Array", k_array),
            ("Hash", k_hash),
            ("format", k_format),
            ("sprintf", k_format),
            ("printf", k_printf),
            ("require", k_require),
            ("require_relative", k_require),
            ("load", k_require),
            ("__ENCODING__", k_encoding),
            ("rand", k_rand),
            ("srand", k_srand),
            ("caller", k_caller),
        ],
    );

    // Kernel's instance copies are private, and the same functions are
    // available as module functions on Kernel itself.
    {
        let k = rt.class("Kernel");
        let mut kb = k.borrow_mut();
        let names: Vec<String> = kb.methods.keys().cloned().collect();
        for name in names {
            if let Some(m) = kb.methods.get(&name).cloned() {
                kb.singleton_methods.insert(name.clone(), m);
            }
            kb.private_methods.insert(name);
        }
    }

    defs(
        rt,
        "Object",
        &[
            ("==", o_eq),
            ("!~", o_not_match),
            ("===", o_case_eq),
            ("!=", o_neq),
            ("===", o_eq),
            ("eql?", o_eql),
            ("equal?", o_equal),
            ("hash", o_hash),
            ("object_id", o_object_id),
            ("__id__", o_object_id),
            ("to_s", o_to_s),
            ("inspect", o_inspect),
            ("class", o_class),
            ("nil?", o_nil_p),
            ("is_a?", o_is_a),
            ("kind_of?", o_is_a),
            ("instance_of?", o_instance_of),
            ("respond_to?", o_respond_to),
            ("respond_to_missing?", o_respond_to_missing),
            ("method_missing", o_method_missing),
            ("send", o_send),
            ("__send__", o_send),
            ("public_send", o_send),
            ("freeze", o_freeze),
            ("frozen?", o_frozen),
            ("-@", o_uplus),
            ("+@", o_uplus),
            ("dup", o_dup),
            ("clone", o_clone),
            ("tap", o_tap),
            ("then", o_then),
            ("yield_self", o_then),
            ("instance_variables", o_instance_variables),
            ("instance_variable_get", o_ivar_get),
            ("instance_variable_set", o_ivar_set),
            ("remove_instance_variable", o_remove_ivar),
            ("display", k_print),
            ("initialize", o_initialize),
            ("stress", k_nil),
            ("extend", k_extend),
            ("instance_eval", k_instance_eval),
            ("initialize", o_initialize),
        ],
    );
    rt.object_class
        .borrow_mut()
        .private_methods
        .insert("initialize".to_string());
    {
        let mut o = rt.object_class.borrow_mut();
        o.private_methods.insert("respond_to_missing?".to_string());
        o.private_methods.insert("method_missing".to_string());
    }

    defs(
        rt,
        "NilClass",
        &[
            ("nil?", n_true),
            ("to_s", n_to_s),
            ("to_a", n_to_a),
            ("to_h", n_to_h),
            ("to_i", n_to_i),
            ("to_f", n_to_f),
            ("inspect", n_inspect),
            ("&", n_and),
            ("|", n_or),
            ("^", n_xor),
            ("==", n_eq),
            ("eql?", n_eq),
        ],
    );
    defs(
        rt,
        "TrueClass",
        &[
            ("to_s", b_to_s),
            ("inspect", b_to_s),
            ("&", b_and),
            ("|", b_or),
            ("^", b_xor),
            ("!", b_not),
            ("==", b_eq),
            ("eql?", b_eq),
        ],
    );
    defs(
        rt,
        "FalseClass",
        &[
            ("to_s", b_to_s),
            ("inspect", b_to_s),
            ("&", b_and),
            ("|", b_or),
            ("^", b_xor),
            ("!", b_not),
            ("==", b_eq),
            ("eql?", b_eq),
        ],
    );

    // Module / Class methods.
    defs(
        rt,
        "Module",
        &[
            ("name", m_name),
            ("to_s", m_name),
            ("inspect", m_name),
            ("include", m_include),
            ("prepend", m_prepend),
            ("ancestors", m_ancestors),
            ("attr_reader", m_attr_reader),
            ("attr_writer", m_attr_writer),
            ("attr_accessor", m_attr_accessor),
            ("const_defined?", m_const_defined),
            ("const_get", m_const_get),
            ("const_set", m_const_set),
            ("remove_const", m_remove_const),
            ("private_constant", m_private_constant),
            ("public_constant", m_public_constant),
            ("deprecate_constant", m_deprecate_constant),
            ("module_function", m_module_function),
            ("class_eval", m_class_eval),
            ("module_eval", m_class_eval),
            ("class_exec", m_class_eval),
            ("module_exec", m_class_eval),
            ("define_method", m_define_method),
            ("instance_methods", m_instance_methods),
            ("public_instance_methods", m_instance_methods),
            ("method_defined?", m_method_defined),
            ("alias_method", m_alias_method),
            ("dup", m_module_dup),
            ("clone", m_module_dup),
            ("undef_method", m_undef_method),
            ("remove_method", m_remove_method),
            ("private_class_method", m_private_class_method),
            ("public_class_method", m_public_class_method),
            ("append_features", m_append_features),
            ("prepend_features", m_prepend_features),
            ("extend_object", m_extend_object),
            ("included", m_noop),
            ("inherited", m_noop),
            ("prepended", m_noop),
            ("extended", m_noop),
            ("attr", m_attr_reader),
            ("private", m_private),
            ("public", m_public),
            ("protected", m_protected),
            ("include?", m_include_p),
            ("===", m_case_eq),
        ],
    );
    defs(
        rt,
        "Class",
        &[
            ("new", c_new),
            ("allocate", c_allocate),
            ("superclass", c_superclass),
            ("===", m_case_eq),
            ("==", c_eq),
        ],
    );
    defs(
        rt,
        "GC",
        &[
            ("start", k_nil),
            ("stress", k_nil),
            ("generational_mode", k_nil),
            ("generational_mode=", k_nil),
            ("interval_ratio", k_nil),
            ("interval_ratio=", k_nil),
            ("stat", gc_stat),
            ("disable", k_nil),
            ("enable", k_nil),
        ],
    );
    // Module functions are reachable as `GC.start` etc.
    let gc = rt.class("GC");
    let gc_methods = gc.borrow().methods.clone();
    gc.borrow_mut().singleton_methods.extend(gc_methods);

    // Comparable.
    defs(
        rt,
        "Comparable",
        &[
            ("<", cmp_lt),
            ("<=", cmp_le),
            (">", cmp_gt),
            (">=", cmp_ge),
            ("==", cmp_eq),
            ("between?", cmp_between),
            ("clamp", cmp_clamp),
        ],
    );

    // Enumerable.
    defs(
        rt,
        "Enumerable",
        &[
            ("to_a", e_to_a),
            ("entries", e_to_a),
            ("map", e_map),
            ("collect", e_map),
            ("flat_map", e_flat_map),
            ("collect_concat", e_flat_map),
            ("select", e_select),
            ("filter", e_select),
            ("find_all", e_select),
            ("reject", e_reject),
            ("find", e_find),
            ("detect", e_find),
            ("grep", e_grep),
            ("grep_v", e_grep_v),
            ("find_index", e_find_index),
            ("include?", e_include),
            ("member?", e_include),
            ("each_with_index", e_each_with_index),
            ("each_with_object", e_each_with_object),
            ("inject", e_inject),
            ("reduce", e_inject),
            ("min", e_min),
            ("max", e_max),
            ("min_by", e_min_by),
            ("max_by", e_max_by),
            ("minmax", e_minmax),
            ("sort", e_sort),
            ("sort_by", e_sort_by),
            ("count", e_count),
            ("any?", e_any),
            ("all?", e_all),
            ("none?", e_none),
            ("one?", e_one),
            ("first", e_first),
            ("take", e_take),
            ("drop", e_drop),
            ("take_while", e_take_while),
            ("drop_while", e_drop_while),
            ("group_by", e_group_by),
            ("partition", e_partition),
            ("zip", e_zip),
            ("sum", e_sum),
            ("uniq", e_uniq),
            ("reverse_each", e_reverse_each),
            ("each_slice", e_each_slice),
            ("each_cons", e_each_cons),
            ("tally", e_tally),
            ("cycle", e_cycle),
        ],
    );
}

// ----- Kernel ------------------------------------------------------------

fn k_puts(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.is_empty() {
        interp.write_out("\n");
        return Ok(Value::Nil);
    }
    for a in &args {
        puts_value(interp, a)?;
    }
    Ok(Value::Nil)
}

fn puts_value(interp: &mut Interp, v: &Value) -> Result<(), Flow> {
    if let Value::Array(a) = v {
        if a.borrow().elems.is_empty() {
            interp.write_out("\n");
        } else {
            let elems = a.borrow().elems.clone();
            for e in &elems {
                puts_value(interp, e)?;
            }
        }
        return Ok(());
    }
    let s = interp.to_s_value(v)?;
    interp.write_out(&s);
    interp.write_out("\n");
    Ok(())
}

fn k_print(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    for a in &args {
        let s = interp.to_s_value(a)?;
        interp.write_out(&s);
    }
    Ok(Value::Nil)
}

fn k_p(interp: &mut Interp, _recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    for a in &args {
        let s = interp.inspect_value(a)?;
        interp.write_out(&s);
        interp.write_out("\n");
    }
    Ok(match args.len() {
        0 => Value::Nil,
        1 => args[0].clone(),
        _ => Value::array(args),
    })
}

fn k_warn(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    for a in &args {
        let s = interp.to_s_value(a)?;
        interp.write_out(&s);
        interp.write_out("\n");
    }
    Ok(Value::Nil)
}

fn k_raise(
    interp: &mut Interp,
    _recv: Value,
    mut args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // A trailing keyword hash carrying `:cause` is the `cause:` argument.
    let mut explicit_cause: Option<Value> = None;
    if let Some(Value::Hash(h)) = args.last() {
        let cause = {
            let hb = h.borrow();
            hb.entries.iter().find_map(|(k, v)| match k {
                Value::Symbol(s) if &**s == "cause" => Some(v.clone()),
                Value::Str(s) if s.borrow().s == "cause" => Some(v.clone()),
                _ => None,
            })
        };
        if let Some(c) = cause {
            args.pop();
            explicit_cause = Some(c);
        }
    }

    let ex: ExVal = match args.len() {
        0 => {
            if explicit_cause.is_some() {
                return Err(
                    interp.raise_exc("ArgumentError", "only cause is given with no arguments")
                );
            }
            match interp.get_bang() {
                Some(e) => e,
                None => return Err(interp.raise_exc("RuntimeError", "unhandled exception")),
            }
        }
        1 => match args[0].clone() {
            Value::Ex(e) => e,
            Value::Str(s) => {
                let cls = interp.rt.borrow().class("RuntimeError");
                ExObj::new(cls, s.borrow().s.clone())
            }
            Value::Class(c) => ExObj::new(c, ""),
            _ => return Err(interp.type_error("exception class/object expected")),
        },
        2 => match &args[0] {
            Value::Class(c) => {
                let msg = match &args[1] {
                    Value::Str(s) => s.borrow().s.clone(),
                    other => interp.to_s_value(other)?,
                };
                ExObj::new(c.clone(), msg)
            }
            _ => return Err(interp.type_error("exception class/object expected")),
        },
        n => {
            return Err(interp.argument_error(format!(
                "wrong number of arguments (given {n}, expected 0..2)"
            )));
        }
    };

    interp.apply_cause(&ex, explicit_cause.as_ref())?;
    interp.attach_backtrace(&ex);
    interp.rt.borrow_mut().current_exception = Some(ex.clone());
    Err(Flow::Error(Value::Ex(ex)))
}

fn k_lambda(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    Ok(Value::Proc(make_lambda(&p)))
}

fn k_proc(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    Ok(Value::Proc(make_proc(&p)))
}

fn make_lambda(p: &Rc<ProcObj>) -> Rc<ProcObj> {
    Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: true,
        kind: clone_kind(&p.kind),
    })
}

fn make_proc(p: &Rc<ProcObj>) -> Rc<ProcObj> {
    Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: false,
        kind: clone_kind(&p.kind),
    })
}

fn clone_kind(kind: &ProcKind) -> ProcKind {
    match kind {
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
        } => ProcKind::Ruby {
            params: params.clone(),
            body: body.clone(),
            env: env.clone(),
            self_val: self_val.clone(),
            defining_class: defining_class.clone(),
            yield_block: yield_block.clone(),
            super_name: super_name.clone(),
            super_class: super_class.clone(),
            singleton_for: singleton_for.clone(),
            const_scope: const_scope.clone(),
            lexical_vis: *lexical_vis,
        },
        ProcKind::Native(f) => ProcKind::Native(f.clone()),
    }
}

fn k_loop(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    loop {
        interp.tick()?;
        match interp.invoke_block(&p, Vec::new()) {
            Ok(_) | Err(Flow::Next(_)) => continue,
            Err(Flow::Break(v)) => return Ok(v),
            Err(Flow::Error(e)) => {
                if let Value::Ex(ex) = &e {
                    let stop = interp.rt.borrow().class("StopIteration");
                    if interp.rt.borrow().is_a(&Value::Ex(ex.clone()), &stop) {
                        return Ok(Value::Nil);
                    }
                }
                return Err(Flow::Error(e));
            }
            Err(e) => return Err(e),
        }
    }
}

fn k_block_given(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(interp.current_block().is_some()))
}

fn k_method_name(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::symbol(interp.frame().method_name.clone()))
}

fn k_integer(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = arg(&args, 0);
    match &v {
        Value::Int(_) => Ok(v),
        Value::Float(f) => {
            if f.is_nan() || f.is_infinite() {
                Err(interp.raise_exc("FloatDomainError", "NaN"))
            } else {
                Ok(Value::Int(f.trunc() as i64))
            }
        }
        Value::Str(s) => {
            let base = opt_int(interp, &args, 1, 0)? as u32;
            let txt = s.borrow().s.trim().to_string();
            let (neg, digits) = if let Some(rest) = txt.strip_prefix('-') {
                (true, rest)
            } else if let Some(rest) = txt.strip_prefix('+') {
                (false, rest)
            } else {
                (false, txt.as_str())
            };
            let radix = if base == 0 {
                if digits.starts_with("0x") || digits.starts_with("0X") {
                    16
                } else if digits.starts_with("0b") || digits.starts_with("0B") {
                    2
                } else if digits.starts_with("0o") || digits.starts_with("0O") {
                    8
                } else if digits.len() > 1 && digits.starts_with('0') {
                    8
                } else {
                    10
                }
            } else {
                base
            };
            let cleaned: String = digits.chars().filter(|c| *c != '_').collect::<String>();
            let cleaned = if radix == 16 && (cleaned.starts_with("0x") || cleaned.starts_with("0X"))
            {
                cleaned[2..].to_string()
            } else if radix == 2 && (cleaned.starts_with("0b") || cleaned.starts_with("0B")) {
                cleaned[2..].to_string()
            } else if radix == 8 && (cleaned.starts_with("0o") || cleaned.starts_with("0O")) {
                cleaned[2..].to_string()
            } else {
                cleaned
            };
            i64::from_str_radix(&cleaned, radix)
                .map(|n| Value::Int(if neg { -n } else { n }))
                .map_err(|_| {
                    interp.argument_error(format!("invalid value for Integer(): {:?}", txt))
                })
        }
        Value::Nil => Err(interp.type_error("can't convert nil into Integer")),
        _ => Err(interp.type_error(format!(
            "can't convert {} into Integer",
            interp.describe(&v)
        ))),
    }
}

fn k_float(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = arg(&args, 0);
    match &v {
        Value::Float(_) => Ok(v),
        Value::Int(i) => Ok(Value::Float(*i as f64)),
        Value::Str(s) => {
            let txt = s.borrow().s.trim().to_string();
            txt.parse::<f64>()
                .map(Value::Float)
                .map_err(|_| interp.argument_error(format!("invalid value for Float(): {:?}", txt)))
        }
        Value::Nil => Err(interp.type_error("can't convert nil into Float")),
        _ => Err(interp.type_error(format!("can't convert {} into Float", interp.describe(&v)))),
    }
}

fn k_string(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = arg(&args, 0);
    Ok(Value::string(interp.to_s_value(&v)?))
}

fn k_array(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = arg(&args, 0);
    match &v {
        Value::Array(_) => Ok(v),
        Value::Nil => Ok(Value::array(Vec::new())),
        _ => {
            if interp.respond_to(&v, "to_ary") {
                let r = interp.send(v.clone(), "to_ary", Vec::new(), None)?;
                if !r.is_nil() {
                    return Ok(r);
                }
            }
            Ok(Value::array(vec![v]))
        }
    }
}

fn k_hash(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = arg(&args, 0);
    match &v {
        Value::Hash(_) => Ok(v),
        Value::Nil => Ok(Value::hash(Vec::new())),
        Value::Array(a) => {
            let h = Rc::new(RefCell::new(crate::value::HashObj {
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
            for e in a.borrow().elems.clone() {
                match e {
                    Value::Array(pair) if pair.borrow().elems.len() == 2 => {
                        let p = pair.borrow().elems.clone();
                        interp.hash_set(&h, p[0].clone(), p[1].clone())?;
                    }
                    _ => return Err(interp.argument_error("invalid element in Array for Hash")),
                }
            }
            Ok(Value::Hash(h))
        }
        _ => Err(interp.type_error(format!("can't convert {} into Hash", interp.describe(&v)))),
    }
}

fn k_format(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let fmt = string_arg(interp, &args, 0)?;
    let rest = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        Vec::new()
    };
    let s = crate::builtins::string::sprintf(interp, &fmt, &rest)?;
    Ok(Value::string(s))
}

fn k_printf(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let v = k_format(interp, recv, args, b)?;
    let s = interp.to_s_value(&v)?;
    interp.write_out(&s);
    Ok(Value::Nil)
}

fn k_require(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(false))
}

fn k_nil(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Nil)
}

fn gc_stat(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::hash(vec![
        (Value::symbol("debt"), Value::Int(0)),
        (Value::symbol("count"), Value::Int(0)),
    ]))
}

fn k_encoding(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string("UTF-8"))
}

fn k_caller(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(Vec::new()))
}

fn k_rand(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = match args.first() {
        None | Some(Value::Nil) => None,
        Some(_) => Some(int(interp, &args, 0)?),
    };
    let raw: u64 = {
        // xorshift seeded from time and address; engines that need
        // reproducibility can use Kernel#srand.
        let seed = interp
            .rt
            .borrow()
            .globals
            .get("$__rand_state")
            .and_then(|v| v.as_i64());
        let mut x = seed.unwrap_or(0x2545F4914F6CDD1D) as u64;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        interp
            .rt
            .borrow_mut()
            .globals
            .insert("$__rand_state".into(), Value::Int(x as i64));
        x
    };
    match n {
        None => Ok(Value::Float((raw % 1_000_000_000) as f64 / 1_000_000_000.0)),
        Some(0) => Ok(Value::Float((raw % 1_000_000_000) as f64 / 1_000_000_000.0)),
        Some(n) => {
            if n < 0 {
                Err(interp.argument_error("negative argument"))
            } else {
                Ok(Value::Int((raw % n as u64) as i64))
            }
        }
    }
}

fn k_srand(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let seed = opt_int(interp, &args, 0, 0)?;
    interp
        .rt
        .borrow_mut()
        .globals
        .insert("$__rand_state".into(), Value::Int(seed));
    Ok(Value::Int(seed))
}

// ----- Object ------------------------------------------------------------

fn same_value(a: &Value, b: &Value) -> bool {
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

pub fn o_eq(
    _interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // `Object#==` is identity; subclasses override it for value semantics.
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

fn o_neq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    // `!=` is by-value negated `==` (so `nan != nan` is true).
    Ok(Value::Bool(!interp.eq(&recv, &other)?))
}

fn o_not_match(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // `!~` is allocated on Object as the negation of `=~`; a type (or a
    // singleton) that defines `=~` is reached through it.
    let r = interp.send(recv, "=~", args, None)?;
    Ok(Value::Bool(!r.truthy()))
}

fn o_case_eq(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let other = arg(&args, 0);
    Ok(Value::Bool(interp.eq(&recv, &other)?))
}

fn o_eql(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    // `Object#eql?` is identity too.
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

fn o_equal(
    _interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

fn o_hash(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Int((interp.object_id(&recv) & 0x3fff_ffff) as i64))
}

fn o_object_id(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Int(
        (interp.object_id(&recv) & 0x7fff_ffff_ffff) as i64,
    ))
}

fn o_initialize(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Nil)
}

fn o_to_s(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // Build the default representation directly. Calling `interp.to_s_value`
    // for an Obj would dispatch back to `Object#to_s` and recurse forever.
    let s = match &recv {
        Value::Obj(o) => {
            if same_value(&recv, &interp.rt.borrow().main) {
                "main".to_string()
            } else {
                format!("#<{}>", o.borrow().class.borrow().name)
            }
        }
        other => interp.to_s_value(other)?,
    };
    Ok(Value::string(s))
}

fn o_inspect(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = match &recv {
        Value::Obj(o) => {
            if same_value(&recv, &interp.rt.borrow().main) {
                "main".to_string()
            } else {
                format!("#<{}>", o.borrow().class.borrow().name)
            }
        }
        other => interp.inspect_value(other)?,
    };
    Ok(Value::string(s))
}

fn o_class(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let c = interp.rt.borrow().class_of(&recv);
    Ok(Value::Class(c))
}

fn o_nil_p(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(recv.is_nil()))
}

fn o_is_a(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let target = arg(&args, 0);
    match target {
        Value::Class(c) => Ok(Value::Bool(interp.rt.borrow().is_a(&recv, &c))),
        _ => Err(interp.type_error("class or module required")),
    }
}

fn o_instance_of(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let target = arg(&args, 0);
    match target {
        Value::Class(c) => {
            let actual = interp.rt.borrow().class_of(&recv);
            Ok(Value::Bool(Rc::ptr_eq(&c, &actual)))
        }
        _ => Err(interp.type_error("class or module required")),
    }
}

fn o_respond_to(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.is_empty() || args.len() > 2 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 1..2)",
            args.len()
        )));
    }
    let name = match arg(&args, 0) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    let include_private = args.get(1).map(Value::truthy).unwrap_or(false);
    // A method is reachable when it exists and either the caller asked to see
    // private names or it is public. Anything else -- missing, private when not
    // asked for -- is offered to #respond_to_missing?.
    let reachable = interp.respond_to(&recv, &name)
        && (include_private || interp.rt.borrow().method_visibility(&recv, &name) == Vis::Public);
    if reachable {
        return Ok(Value::Bool(true));
    }
    if interp.respond_to(&recv, "respond_to_missing?") {
        let r = interp.send(
            recv,
            "respond_to_missing?",
            vec![Value::symbol(name), Value::Bool(include_private)],
            None,
        )?;
        return Ok(Value::Bool(r.truthy()));
    }
    Ok(Value::Bool(false))
}

fn o_respond_to_missing(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(false))
}

fn o_method_missing(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = match args.first() {
        Some(Value::Symbol(s)) => s.to_string(),
        Some(Value::Str(s)) => s.borrow().s.clone(),
        _ => "?".to_string(),
    };
    let class = interp.rt.borrow().class_of(&recv);
    let cls_name = class.borrow().name.clone();
    Err(interp.raise_exc(
        "NoMethodError",
        format!("undefined method '{name}' for {cls_name}"),
    ))
}

fn o_send(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    if args.is_empty() {
        return Err(interp.argument_error("no method name given"));
    }
    let name = match &args[0] {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    interp.send(recv, &name, args[1..].to_vec(), b)
}

fn o_freeze(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    super::freeze_value(interp, &recv)
}

fn o_frozen(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(super::is_frozen(&recv)))
}

fn o_uplus(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(recv)
}

fn o_dup(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    dup_value(interp, &recv, false)
}

fn o_clone(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    dup_value(interp, &recv, true)
}

fn dup_value(interp: &mut Interp, recv: &Value, keep_frozen: bool) -> RtResult {
    let _ = interp;
    Ok(match recv {
        Value::Str(s) => Value::Str(Rc::new(RefCell::new(crate::value::StrObj {
            ivars: s.borrow().ivars.clone(),
            s: s.borrow().s.clone(),
            frozen: keep_frozen && s.borrow().frozen,
            class: s.borrow().class.clone(),
            singleton_methods: if keep_frozen {
                s.borrow().singleton_methods.clone()
            } else {
                std::collections::HashMap::new()
            },
            bytes: s.borrow().bytes.clone(),
        }))),
        Value::Array(a) => Value::Array(Rc::new(RefCell::new(crate::value::ArrayObj {
            ivars: a.borrow().ivars.clone(),
            elems: a.borrow().elems.clone(),
            frozen: keep_frozen && a.borrow().frozen,
            class: a.borrow().class.clone(),
        }))),
        Value::Hash(h) => Value::Hash(Rc::new(RefCell::new(crate::value::HashObj {
            keywords: false,
            entries: h.borrow().entries.clone(),
            default: h.borrow().default.clone(),
            frozen: keep_frozen && h.borrow().frozen,
            class: h.borrow().class.clone(),
            ivars: h.borrow().ivars.clone(),
            default_proc: h.borrow().default_proc.clone(),
            compare_by_identity: false,
            singleton_methods: std::collections::HashMap::new(),
        }))),
        Value::Obj(o) => Value::Obj(Rc::new(RefCell::new(ObjObj {
            frozen: keep_frozen && o.borrow().frozen,
            class: o.borrow().class.clone(),
            ivars: o.borrow().ivars.clone(),
            singleton_methods: if keep_frozen {
                o.borrow().singleton_methods.clone()
            } else {
                HashMap::new()
            },
        }))),
        Value::Ex(e) => {
            let b = e.borrow();
            Value::Ex(Rc::new(RefCell::new(ExObj {
                class: b.class.clone(),
                message: b.message.clone(),
                ivars: b.ivars.clone(),
                backtrace: b.backtrace.clone(),
                stack: b.stack.clone(),
                cause: b.cause.clone(),
                frozen: keep_frozen && b.frozen,
            })))
        }
        other => other.clone(),
    })
}

fn o_tap(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    interp.invoke_block(&p, vec![recv.clone()])?;
    Ok(recv)
}

fn o_then(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    interp.invoke_block(&p, vec![recv])
}

fn o_instance_variables(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let names: Vec<String> = match &recv {
        Value::Obj(o) => o.borrow().ivars.keys().cloned().collect(),
        Value::Str(s) => s.borrow().ivars.keys().cloned().collect(),
        Value::Array(a) => a.borrow().ivars.keys().cloned().collect(),
        Value::Proc(p) => p.ivars.borrow().keys().cloned().collect(),
        Value::Hash(h) => h.borrow().ivars.keys().cloned().collect(),
        Value::Ex(e) => e.borrow().ivars.keys().cloned().collect(),
        Value::Class(c) => c.borrow().ivars.keys().cloned().collect(),
        _ => Vec::new(),
    };
    Ok(Value::array(names.into_iter().map(Value::symbol).collect()))
}

fn ivar_name(interp: &mut Interp, args: &[Value]) -> Result<String, Flow> {
    match arg(args, 0) {
        Value::Symbol(s) => {
            let name = s.to_string();
            if name.starts_with('@') {
                Ok(name)
            } else {
                Ok(format!("@{name}"))
            }
        }
        Value::Str(s) => {
            let name = s.borrow().s.clone();
            if name.starts_with('@') {
                Ok(name)
            } else {
                Ok(format!("@{name}"))
            }
        }
        _ => Err(interp.type_error("instance variable name must be a Symbol or String")),
    }
}

fn o_ivar_get(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = ivar_name(interp, &args)?;
    Ok(interp.get_ivar(&recv, &name))
}

fn o_ivar_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = ivar_name(interp, &args)?;
    interp.set_ivar(&recv, &name, arg(&args, 1))
}

fn o_remove_ivar(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = ivar_name(interp, &args)?;
    super::check_writable(interp, &recv)?;
    let removed = match &recv {
        Value::Obj(o) => o.borrow_mut().ivars.remove(&name),
        Value::Str(s) => s.borrow_mut().ivars.remove(&name),
        Value::Array(a) => a.borrow_mut().ivars.remove(&name),
        Value::Proc(p) => p.ivars.borrow_mut().remove(&name),
        Value::Ex(e) => e.borrow_mut().ivars.remove(&name),
        Value::Class(c) => c.borrow_mut().ivars.remove(&name),
        _ => None,
    };
    match removed {
        Some(v) => Ok(v),
        None => Err(interp.raise_exc("NameError", format!("instance variable {name} not defined"))),
    }
}

// ----- nil/true/false ----------------------------------------------------

fn n_true(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(recv.is_nil()))
}

fn n_to_s(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(""))
}
fn n_inspect(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string("nil"))
}
fn n_to_a(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(Vec::new()))
}
fn n_to_h(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::hash(Vec::new()))
}
fn n_to_i(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Int(0))
}
fn n_to_f(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Float(0.0))
}
fn n_and(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(false))
}
fn n_or(_interp: &mut Interp, _recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(arg(&args, 0).truthy()))
}
fn n_xor(
    _interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(arg(&args, 0).truthy()))
}
fn n_eq(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

fn b_to_s(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(if recv.truthy() { "true" } else { "false" }))
}
fn b_and(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(recv.truthy() && arg(&args, 0).truthy()))
}
fn b_or(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(recv.truthy() || arg(&args, 0).truthy()))
}
fn b_xor(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(recv.truthy() ^ arg(&args, 0).truthy()))
}
fn b_not(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(!recv.truthy()))
}
fn b_eq(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

// ----- Module / Class ----------------------------------------------------

/// The path of a class/module, resolving an anonymous class bound to a
/// constant lazily (so `Outer::SetInner` works even when the class was created
/// with `Class.new` and attached with `const_set`).
fn class_path(interp: &Interp, c: &Class) -> Option<String> {
    let (name, parent) = {
        let b = c.borrow();
        (b.name.clone(), b.lexical_parent.clone())
    };
    if !name.is_empty() {
        return Some(name);
    }
    let parent = parent?;
    let key = {
        let pb = parent.borrow();
        pb.constants.iter().find_map(|(k, v)| match v {
            Value::Class(x) if Rc::ptr_eq(x, c) => Some(k.clone()),
            _ => None,
        })
    }?;
    match class_path(interp, &parent) {
        Some(pn) if !pn.is_empty() => Some(format!("{pn}::{key}")),
        _ => {
            let kind = if parent.borrow().is_module {
                "Module"
            } else {
                "Class"
            };
            Some(format!(
                "#<{}:0x{:x}>::{key}",
                kind,
                interp.object_id(&Value::Class(parent.clone()))
            ))
        }
    }
}

fn m_name(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match recv {
        Value::Class(c) => match class_path(interp, &c) {
            Some(name) => Ok(Value::string(name)),
            None => {
                let kind = if c.borrow().is_module {
                    "Module"
                } else {
                    "Class"
                };
                Ok(Value::string(format!(
                    "#<{}:0x{:x}>",
                    kind,
                    interp.object_id(&Value::Class(c.clone()))
                )))
            }
        },
        _ => Ok(Value::Nil),
    }
}

/// Copy a method so it belongs to `class`; `super` from a cloned module's
/// method must resume after the clone in the including class's ancestry.
fn rebind_method(m: &Method, class: &Class) -> Method {
    match m {
        Method::Ruby(rm) => Method::Ruby(Rc::new(crate::value::RubyMethod {
            name: rm.name.clone(),
            params: rm.params.clone(),
            body: rm.body.clone(),
            defining_class: class.clone(),
            const_scope: rm.const_scope.clone(),
            singleton_target: rm.singleton_target.clone(),
        })),
        other => other.clone(),
    }
}

fn m_module_dup(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let src = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("dup called on non-module")),
    };
    let s = src.borrow();
    let copy = new_class("", s.superclass.clone(), s.is_module);
    {
        let mut c = copy.borrow_mut();
        c.methods = s
            .methods
            .iter()
            .map(|(k, m)| (k.clone(), rebind_method(m, &copy)))
            .collect();
        c.singleton_methods = s
            .singleton_methods
            .iter()
            .map(|(k, m)| (k.clone(), rebind_method(m, &copy)))
            .collect();
        c.constants = s.constants.clone();
        c.includes = s.includes.clone();
        c.prepends = s.prepends.clone();
        c.ivars = s.ivars.clone();
        c.private_methods = s.private_methods.clone();
        c.protected_methods = s.protected_methods.clone();
        c.singleton_private_methods = s.singleton_private_methods.clone();
        c.singleton_protected_methods = s.singleton_protected_methods.clone();
        c.private_constants = s.private_constants.clone();
        c.deprecated_constants = s.deprecated_constants.clone();
    }
    drop(s);
    copy.borrow_mut().dup_of = Some(src.clone());
    Ok(Value::Class(copy))
}

fn m_include(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Class(c) = &recv {
        if c.borrow().frozen {
            return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
        }
    } else {
        return Err(interp.type_error("include called on non-class"));
    }
    for a in args {
        let m = match a {
            Value::Class(m) => m,
            _ => return Err(interp.type_error("wrong argument type (expected Module)")),
        };
        interp.send(
            Value::Class(m.clone()),
            "append_features",
            vec![recv.clone()],
            None,
        )?;
        interp.send(Value::Class(m), "included", vec![recv.clone()], None)?;
    }
    Ok(recv)
}

fn m_prepend(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Class(c) = &recv {
        if c.borrow().frozen {
            return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
        }
    } else {
        return Err(interp.type_error("prepend called on non-class"));
    }
    for a in args.into_iter().rev() {
        let m = match a {
            Value::Class(m) => m,
            _ => return Err(interp.type_error("wrong argument type (expected Module)")),
        };
        interp.send(
            Value::Class(m.clone()),
            "prepend_features",
            vec![recv.clone()],
            None,
        )?;
        interp.send(Value::Class(m), "prepended", vec![recv.clone()], None)?;
    }
    Ok(recv)
}

fn m_undef_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("undef_method called on non-class")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    for a in &args {
        let name = match a {
            Value::Symbol(s) => s.to_string(),
            Value::Str(s) => s.borrow().s.clone(),
            _ => return Err(interp.type_error("method name must be a Symbol or String")),
        };
        if interp.rt.borrow().lookup_method(&class, &name).is_none() {
            return Err(interp.raise_exc("NameError", format!("undefined method `{name}'")));
        }
        let mut c = class.borrow_mut();
        c.methods.remove(&name);
        c.undef_methods.insert(name);
    }
    Ok(recv)
}

fn m_remove_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("remove_method called on non-class")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    for a in &args {
        let name = match a {
            Value::Symbol(s) => s.to_string(),
            Value::Str(s) => s.borrow().s.clone(),
            _ => return Err(interp.type_error("method name must be a Symbol or String")),
        };
        if class.borrow_mut().methods.remove(&name).is_none() {
            return Err(interp.raise_exc("NameError", format!("method `{name}' not defined")));
        }
    }
    Ok(recv)
}

fn m_private_class_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    set_class_method_visibility(interp, recv, args, Vis::Private)
}

fn m_public_class_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    set_class_method_visibility(interp, recv, args, Vis::Public)
}

fn set_class_method_visibility(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    vis: Vis,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("class method visibility called on non-class")),
    };
    for a in &args {
        let names: Vec<String> = match a {
            Value::Array(arr) => arr
                .borrow()
                .elems
                .iter()
                .filter_map(|v| match v {
                    Value::Symbol(s) => Some(s.to_string()),
                    Value::Str(s) => Some(s.borrow().s.clone()),
                    _ => None,
                })
                .collect(),
            Value::Symbol(s) => vec![s.to_string()],
            Value::Str(s) => vec![s.borrow().s.clone()],
            _ => return Err(interp.type_error("method name must be a Symbol or String")),
        };
        for name in names {
            if !interp.respond_to(&Value::Class(class.clone()), &name) {
                return Err(interp.raise_exc("NameError", format!("undefined method `{name}'")));
            }
            let mut c = class.borrow_mut();
            apply_vis(&mut c, true, &name, vis);
        }
    }
    Ok(recv)
}

fn m_append_features(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match (&recv, arg(&args, 0)) {
        (Value::Class(m), Value::Class(base)) => {
            interp.rt.borrow_mut().include_module(&base, m);
            Ok(recv)
        }
        _ => Err(interp.type_error("append_features: expected Module")),
    }
}

fn m_prepend_features(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match (&recv, arg(&args, 0)) {
        (Value::Class(m), Value::Class(base)) => {
            if !interp.rt.borrow_mut().prepend_module(&base, m) {
                return Err(interp.argument_error("cyclic prepend"));
            }
            Ok(recv)
        }
        _ => Err(interp.type_error("prepend_features: expected Module")),
    }
}

fn m_extend_object(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let m = match &recv {
        Value::Class(m) => m.clone(),
        _ => return Err(interp.type_error("extend_object: expected Module")),
    };
    let methods: Vec<(String, Method)> = m
        .borrow()
        .methods
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    match arg(&args, 0) {
        Value::Class(c) => {
            for (n, meth) in methods {
                c.borrow_mut().singleton_methods.insert(n, meth);
            }
        }
        Value::Obj(o) => {
            for (n, meth) in methods {
                o.borrow_mut().singleton_methods.insert(n, meth);
            }
        }
        _ => return Err(interp.type_error("can't extend")),
    }
    Ok(recv)
}

fn m_noop(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Nil)
}

fn k_extend(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    super::check_writable(interp, &recv)?;
    for a in args {
        let m = match a {
            Value::Class(m) => m,
            _ => return Err(interp.type_error("wrong argument type (expected Module)")),
        };
        interp.send(
            Value::Class(m.clone()),
            "extend_object",
            vec![recv.clone()],
            None,
        )?;
        interp.send(Value::Class(m), "extended", vec![recv.clone()], None)?;
    }
    Ok(recv)
}

fn k_instance_eval(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let dclass = interp.rt.borrow().class_of(&recv);
    let reclassed = Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: p.lambda,
        kind: match &p.kind {
            ProcKind::Ruby {
                params,
                body,
                env,
                defining_class,
                yield_block,
                super_name,
                super_class,
                const_scope,
                ..
            } => ProcKind::Ruby {
                params: params.clone(),
                body: body.clone(),
                env: env.clone(),
                self_val: recv.clone(),
                defining_class: dclass,
                yield_block: yield_block.clone(),
                super_name: super_name.clone(),
                super_class: super_class.clone(),
                singleton_for: Some(recv.clone()),
                const_scope: const_scope.clone().or_else(|| Some(defining_class.clone())),
                lexical_vis: None,
            },
            ProcKind::Native(f) => ProcKind::Native(f.clone()),
        },
    });
    interp.push_vis_scope(true);
    let r = interp.invoke_block(&reclassed, Vec::new());
    interp.pop_vis_scope();
    r
}

fn m_ancestors(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match &recv {
        Value::Class(c) => {
            let ancestors = interp.rt.borrow().ancestors(c);
            Ok(Value::array(
                ancestors.into_iter().map(Value::Class).collect(),
            ))
        }
        _ => Err(interp.type_error("ancestors called on non-class")),
    }
}

fn attr_def(
    interp: &mut Interp,
    recv: &Value,
    args: &[Value],
    reader: bool,
    writer: bool,
) -> RtResult {
    let class = match recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("attr_* called on non-class")),
    };
    if args.is_empty() {
        return Err(interp.argument_error("wrong number of arguments (given 0, expected 1+)"));
    }
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    let lex_target = interp.frames.last().and_then(|f| f.singleton_for.clone());
    let singleton = lex_target.is_some();
    // The default visibility of the enclosing body only applies when the
    // receiver is that body's class; `Other.attr_reader` is public.
    let in_body = interp
        .frames
        .last()
        .map(|f| !f.is_method && Rc::ptr_eq(&f.defining_class, &class))
        .unwrap_or(false);
    let module_function = in_body && !singleton && class.borrow().module_function_mode;
    let vis = if module_function {
        Vis::Private
    } else if singleton || in_body {
        interp.current_vis(singleton)
    } else {
        Vis::Public
    };
    let mut defined = Vec::new();
    for a in args {
        let name = match a {
            Value::Symbol(s) => s.to_string(),
            Value::Str(s) => s.borrow().s.clone(),
            _ => return Err(interp.type_error("attribute name must be a Symbol or String")),
        };
        if !valid_attr_name(&name) {
            return Err(interp.raise_exc("NameError", format!("invalid attribute name {name}")));
        }
        let mut c = class.borrow_mut();
        if singleton {
            if reader {
                c.singleton_methods
                    .insert(name.clone(), Method::AttrReader(format!("@{name}")));
            }
            if writer {
                c.singleton_methods
                    .insert(format!("{name}="), Method::AttrWriter(format!("@{name}")));
            }
        } else {
            if reader {
                c.methods
                    .insert(name.clone(), Method::AttrReader(format!("@{name}")));
            }
            if writer {
                c.methods
                    .insert(format!("{name}="), Method::AttrWriter(format!("@{name}")));
            }
        }
        if reader {
            apply_vis(&mut c, singleton, &name, vis);
        }
        if writer {
            apply_vis(&mut c, singleton, &format!("{name}="), vis);
        }
        if reader {
            defined.push(Value::symbol(name.clone()));
        }
        if writer {
            defined.push(Value::symbol(format!("{name}=")));
        }
    }
    Ok(Value::array(defined))
}

fn valid_attr_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn m_attr_reader(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    attr_def(interp, &recv, &args, true, false)
}
fn m_attr_writer(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    attr_def(interp, &recv, &args, false, true)
}
fn m_attr_accessor(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    attr_def(interp, &recv, &args, true, true)
}

fn const_name(interp: &mut Interp, v: &Value) -> Result<String, Flow> {
    let n = match v {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("constant name must be a Symbol or String")),
    };
    let ok = !n.is_empty()
        && n.trim_start_matches("::").split("::").all(|seg| {
            let mut chars = seg.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_uppercase())
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if !ok {
        return Err(interp.raise_exc("NameError", format!("wrong constant name {n}")));
    }
    Ok(n)
}

fn const_lookup_first(interp: &Interp, base: &Class, seg: &str, inherit: bool) -> Option<Value> {
    let rt = interp.rt.borrow();
    if inherit {
        if let Some(v) = rt.const_in(base, seg) {
            return Some(v);
        }
        // A module (which has no superclass) looks in Object last.
        if base.borrow().is_module {
            return rt.const_in(&rt.object_class, seg);
        }
        None
    } else {
        base.borrow().constants.get(seg).cloned()
    }
}

fn resolve_const_path(
    interp: &mut Interp,
    base: &Class,
    name: &str,
    inherit: bool,
) -> Result<Option<Value>, Flow> {
    let absolute = name.starts_with("::");
    let path = name.trim_start_matches("::");
    let segs: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return Ok(None);
    }
    let base = if absolute {
        interp.rt.borrow().object_class.clone()
    } else {
        base.clone()
    };
    let first_inherit = inherit && !absolute;
    let mut cur = match const_lookup_first(interp, &base, segs[0], first_inherit) {
        Some(Value::Class(c)) => c,
        Some(v) => {
            if segs.len() > 1 {
                return Err(interp.type_error("not a class/module"));
            }
            return Ok(Some(v));
        }
        None => return Ok(None),
    };
    let mut val = Value::Class(cur.clone());
    for (i, seg) in segs.iter().enumerate().skip(1) {
        let found = { cur.borrow().constants.get(*seg).cloned() };
        match found {
            Some(Value::Class(c)) => {
                cur = c.clone();
                val = Value::Class(c);
            }
            Some(other) => {
                if i + 1 < segs.len() {
                    return Err(interp.type_error("not a class/module"));
                }
                val = other;
            }
            None => return Ok(None),
        }
    }
    Ok(Some(val))
}

fn m_remove_const(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("remove_const called on non-class")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
    }
    let name = const_name(interp, &arg(&args, 0))?;
    let removed = class.borrow_mut().constants.remove(&name);
    class.borrow_mut().private_constants.remove(&name);
    class.borrow_mut().deprecated_constants.remove(&name);
    match removed {
        Some(v) => Ok(v),
        None => Err(interp.raise_exc("NameError", format!("constant {name} not defined"))),
    }
}

fn const_vis_name(interp: &mut Interp, v: &Value) -> Result<String, Flow> {
    match v {
        Value::Symbol(s) => Ok(s.to_string()),
        Value::Str(s) => Ok(s.borrow().s.clone()),
        _ => Err(interp.type_error("constant name must be a Symbol or String")),
    }
}

fn m_private_constant(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("private_constant called on non-module")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
    }
    for a in &args {
        let name = const_vis_name(interp, a)?;
        if !class.borrow().constants.contains_key(&name) {
            return Err(interp.raise_exc("NameError", format!("constant {name} not defined")));
        }
        class.borrow_mut().private_constants.insert(name);
    }
    Ok(recv)
}

fn m_public_constant(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("public_constant called on non-module")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
    }
    for a in &args {
        let name = const_vis_name(interp, a)?;
        if !class.borrow().constants.contains_key(&name) {
            return Err(interp.raise_exc("NameError", format!("constant {name} not defined")));
        }
        class.borrow_mut().private_constants.remove(&name);
    }
    Ok(recv)
}

fn m_deprecate_constant(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("deprecate_constant called on non-module")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
    }
    for a in &args {
        let name = const_vis_name(interp, a)?;
        if !class.borrow().constants.contains_key(&name) {
            return Err(interp.raise_exc("NameError", format!("constant {name} not defined")));
        }
        class.borrow_mut().deprecated_constants.insert(name);
    }
    Ok(recv)
}

fn m_module_function(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("module_function called on non-class")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
    }
    if args.is_empty() {
        // Toggle mode: later `def`s also become module (singleton) methods.
        class.borrow_mut().module_function_mode = true;
        return Ok(Value::Nil);
    }
    let mut out = Vec::with_capacity(args.len());
    for a in &args {
        let name = match a {
            Value::Symbol(s) => s.to_string(),
            Value::Str(s) => s.borrow().s.clone(),
            _ => return Err(interp.type_error("method name must be a Symbol or String")),
        };
        let m = class.borrow().methods.get(&name).cloned();
        match m {
            Some(m) => {
                let mut c = class.borrow_mut();
                c.singleton_methods.insert(name.clone(), m);
                c.private_methods.insert(name.clone());
                c.protected_methods.remove(&name);
                out.push(a.clone());
            }
            None => return Err(interp.raise_exc("NameError", format!("undefined method `{name}'"))),
        }
    }
    Ok(if out.len() == 1 {
        out.pop().unwrap()
    } else {
        Value::array(out)
    })
}

fn m_const_defined(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = const_name(interp, &arg(&args, 0))?;
    let inherit = args.get(1).map(Value::truthy).unwrap_or(true);
    match &recv {
        Value::Class(c) => Ok(Value::Bool(
            resolve_const_path(interp, c, &name, inherit)?.is_some(),
        )),
        _ => Ok(Value::Bool(false)),
    }
}

fn m_const_get(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let arg0 = arg(&args, 0);
    let name = const_name(interp, &arg0)?;
    let inherit = args.get(1).map(Value::truthy).unwrap_or(true);
    let base = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("const_get called on non-class")),
    };
    if let Some(v) = resolve_const_path(interp, &base, &name, inherit)? {
        return Ok(v);
    }
    let first = name
        .trim_start_matches("::")
        .split("::")
        .next()
        .unwrap_or(name.as_str())
        .to_string();
    let base_val = Value::Class(base);
    if interp.respond_to(&base_val, "const_missing") {
        let v = interp.send(base_val, "const_missing", vec![Value::symbol(first)], None)?;
        // `const_missing` may mutate the path string it was given; re-read it
        // so the remaining segments reflect the current contents.
        let current = match &arg0 {
            Value::Str(s) => s.borrow().s.clone(),
            _ => name.clone(),
        };
        let rest: Vec<String> = current
            .trim_start_matches("::")
            .split("::")
            .skip(1)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        if rest.is_empty() {
            return Ok(v);
        }
        let mut cur = match v {
            Value::Class(c) => c,
            _ => return Err(interp.type_error("not a class/module")),
        };
        let mut val = Value::Class(cur.clone());
        for (i, seg) in rest.iter().enumerate() {
            let found = { cur.borrow().constants.get(seg).cloned() };
            match found {
                Some(Value::Class(c)) => {
                    cur = c.clone();
                    val = Value::Class(c);
                }
                Some(other) => {
                    if i + 1 < rest.len() {
                        return Err(interp.type_error("not a class/module"));
                    }
                    val = other;
                }
                None => {
                    return Err(
                        interp.raise_exc("NameError", format!("uninitialized constant {name}"))
                    );
                }
            }
        }
        return Ok(val);
    }
    Err(interp.raise_exc("NameError", format!("uninitialized constant {name}")))
}

fn m_const_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = const_name(interp, &arg(&args, 0))?;
    let val = arg(&args, 1);
    match &recv {
        Value::Class(c) => {
            if c.borrow().frozen {
                return Err(interp.raise_exc("FrozenError", "can't modify frozen module"));
            }
            if let Value::Class(v) = &val {
                let (pname, at_top) = {
                    let b = c.borrow();
                    (
                        b.name.clone(),
                        Rc::ptr_eq(c, &interp.rt.borrow().object_class),
                    )
                };
                let mut vb = v.borrow_mut();
                if vb.name.is_empty() && !pname.is_empty() {
                    vb.name = if at_top {
                        name.clone()
                    } else {
                        format!("{pname}::{name}")
                    };
                }
                if vb.lexical_parent.is_none() {
                    vb.lexical_parent = Some(c.clone());
                }
            }
            c.borrow_mut().constants.insert(name, val.clone());
            Ok(val)
        }
        _ => Err(interp.type_error("const_set called on non-class")),
    }
}

fn m_class_eval(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("class_eval called on non-class")),
    };
    let p = need_block(interp, &b)?;
    let reclassed = Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: p.lambda,
        kind: match &p.kind {
            ProcKind::Ruby {
                params,
                body,
                env,
                defining_class,
                yield_block,
                super_name,
                super_class,
                const_scope,
                ..
            } => ProcKind::Ruby {
                params: params.clone(),
                body: body.clone(),
                env: env.clone(),
                self_val: Value::Class(class.clone()),
                defining_class: class.clone(),
                yield_block: yield_block.clone(),
                super_name: super_name.clone(),
                super_class: super_class.clone(),
                singleton_for: None,
                const_scope: const_scope.clone().or_else(|| Some(defining_class.clone())),
                lexical_vis: None,
            },
            ProcKind::Native(f) => ProcKind::Native(f.clone()),
        },
    });
    interp.push_vis_scope(false);
    let r = interp.invoke_block(&reclassed, Vec::new());
    interp.pop_vis_scope();
    r
}

fn m_define_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("define_method called on non-class")),
    };
    let name = match arg(&args, 0) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    let p = if let Some(p) = b {
        p
    } else if let Some(v) = args.get(1) {
        match v {
            Value::Proc(p) => p.clone(),
            _ => return Err(interp.type_error("wrong argument type (expected Proc)")),
        }
    } else {
        return Err(interp.argument_error("no block given"));
    };
    let lex_target = interp.frames.last().and_then(|f| f.singleton_for.clone());
    let frozen = match &lex_target {
        Some(Value::Class(c)) => c.borrow().frozen,
        Some(Value::Obj(o)) => o.borrow().frozen,
        _ => class.borrow().frozen,
    };
    if frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    if let Some(Value::Class(target)) = &lex_target {
        target
            .borrow_mut()
            .singleton_methods
            .insert(name.clone(), Method::Proc(p));
        let vis = interp.current_vis(true);
        let mut c = target.borrow_mut();
        apply_vis(&mut c, true, &name, vis);
    } else if let Some(Value::Obj(target)) = &lex_target {
        target
            .borrow_mut()
            .singleton_methods
            .insert(name.clone(), Method::Proc(p));
    } else {
        let in_body = interp
            .frames
            .last()
            .map(|f| !f.is_method && Rc::ptr_eq(&f.defining_class, &class))
            .unwrap_or(false);
        let module_function = in_body && class.borrow().module_function_mode;
        if module_function {
            let mut c = class.borrow_mut();
            c.methods.insert(name.clone(), Method::Proc(p.clone()));
            c.singleton_methods.insert(name.clone(), Method::Proc(p));
            c.private_methods.insert(name.clone());
        } else {
            class
                .borrow_mut()
                .methods
                .insert(name.clone(), Method::Proc(p));
            let vis = if in_body {
                interp.current_vis(false)
            } else {
                Vis::Public
            };
            let mut c = class.borrow_mut();
            apply_vis(&mut c, false, &name, vis);
        }
    }
    let target = Value::Class(class);
    if name != "method_added" && interp.respond_to(&target, "method_added") {
        interp.send(target, "method_added", vec![Value::symbol(name)], None)?;
    }
    Ok(Value::symbol(""))
}

fn m_instance_methods(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match &recv {
        Value::Class(c) => {
            let mut names = Vec::new();
            for a in interp.rt.borrow().ancestors(c) {
                for n in a.borrow().methods.keys() {
                    if !names.contains(n) {
                        names.push(n.clone());
                    }
                }
            }
            Ok(Value::array(names.into_iter().map(Value::symbol).collect()))
        }
        _ => Err(interp.type_error("instance_methods called on non-class")),
    }
}

fn m_method_defined(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.is_empty() || args.len() > 2 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 1..2)",
            args.len()
        )));
    }
    let name = match arg(&args, 0) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    let inherit = args.get(1).map(Value::truthy).unwrap_or(true);
    match &recv {
        Value::Class(c) => {
            let (has, private) = {
                let rt = interp.rt.borrow();
                if inherit {
                    let has = rt.lookup_method(c, &name).is_some()
                        || rt.find_singleton_method(c, &name).is_some();
                    let private = rt.method_visibility(&recv, &name) == Vis::Private;
                    (has, private)
                } else {
                    let b = c.borrow();
                    (
                        b.methods.contains_key(&name) && !b.undef_methods.contains(&name),
                        b.private_methods.contains(&name),
                    )
                }
            };
            Ok(Value::Bool(has && !private))
        }
        _ => Ok(Value::Bool(false)),
    }
}

fn m_alias_method(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("alias_method called on non-class")),
    };
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    let new = match arg(&args, 0) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    let old = match arg(&args, 1) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("method name must be a Symbol or String")),
    };
    let singleton_target = interp.frames.last().and_then(|f| f.singleton_for.clone());
    let (found, target_class) = match &singleton_target {
        Some(Value::Class(c)) => (interp.rt.borrow().find_singleton_method(c, &old), c.clone()),
        _ => (
            interp.rt.borrow().lookup_method(&class, &old),
            class.clone(),
        ),
    };
    let m = match found {
        Some(m) => m,
        None => return Err(interp.raise_exc("NameError", format!("undefined method `{old}'"))),
    };
    if matches!(&singleton_target, Some(Value::Class(_))) {
        target_class
            .borrow_mut()
            .singleton_methods
            .insert(new.clone(), m);
    } else {
        let mut c = target_class.borrow_mut();
        c.methods.insert(new.clone(), m);
        // An alias carries the visibility of the method it copies.
        if c.private_methods.contains(&old) {
            c.private_methods.insert(new.clone());
        }
        if c.protected_methods.contains(&old) {
            c.protected_methods.insert(new.clone());
        }
    }
    Ok(Value::symbol(new))
}

fn m_private(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    set_visibility(interp, recv, args, Vis::Private)
}

fn m_public(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    set_visibility(interp, recv, args, Vis::Public)
}

fn m_protected(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    set_visibility(interp, recv, args, Vis::Protected)
}

fn set_visibility(interp: &mut Interp, recv: Value, args: Vec<Value>, vis: Vis) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("visibility called on non-class")),
    };
    let singleton = interp
        .frames
        .last()
        .map(|f| f.singleton_for.is_some())
        .unwrap_or(false);
    if class.borrow().frozen {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen class/module"));
    }
    if args.is_empty() {
        class.borrow_mut().module_function_mode = false;
        interp.set_default_vis(singleton, vis);
        return Ok(Value::Nil);
    }
    for a in &args {
        let names: Vec<String> = match a {
            Value::Array(arr) => arr
                .borrow()
                .elems
                .iter()
                .filter_map(|v| match v {
                    Value::Symbol(s) => Some(s.to_string()),
                    Value::Str(s) => Some(s.borrow().s.clone()),
                    _ => None,
                })
                .collect(),
            Value::Symbol(s) => vec![s.to_string()],
            Value::Str(s) => vec![s.borrow().s.clone()],
            _ => {
                return Err(interp.type_error("method name must be a Symbol or String"));
            }
        };
        for name in names {
            if !singleton {
                // Changing the visibility of an inherited method makes it the
                // receiver's own, so copy it down first.
                let needs_copy = {
                    let b = class.borrow();
                    !b.methods.contains_key(&name) && !b.undef_methods.contains(&name)
                };
                if needs_copy {
                    let inherited = {
                        let rt = interp.rt.borrow();
                        rt.find_method(&class, &name)
                    };
                    if let Some((m, owner)) = inherited
                        && !Rc::ptr_eq(&owner, &class)
                    {
                        class.borrow_mut().methods.insert(name.clone(), m);
                    }
                }
            }
            let mut c = class.borrow_mut();
            apply_vis(&mut c, singleton, &name, vis);
        }
    }
    // The visibility call answers the names it was given.
    Ok(if args.len() == 1 {
        args[0].clone()
    } else {
        Value::array(args)
    })
}

fn m_include_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match (&recv, arg(&args, 0)) {
        (Value::Class(c), Value::Class(m)) => Ok(Value::Bool(
            interp
                .rt
                .borrow()
                .ancestors(c)
                .iter()
                .any(|x| !Rc::ptr_eq(x, c) && Rc::ptr_eq(x, &m)),
        )),
        _ => Ok(Value::Bool(false)),
    }
}

fn m_case_eq(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match (&recv, arg(&args, 0)) {
        (Value::Class(c), v) => Ok(Value::Bool(interp.rt.borrow().is_a(&v, c))),
        _ => Err(interp.type_error("=== called on non-class")),
    }
}

pub(crate) fn c_new(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("new called on non-class")),
    };
    let rt = interp.rt.clone();
    if Rc::ptr_eq(&class, &rt.borrow().class_class) {
        // Class.new(superclass) { ... }
        let sup = match args.first() {
            Some(Value::Class(c)) if !c.borrow().is_module => c.clone(),
            None | Some(Value::Nil) => rt.borrow().object_class.clone(),
            _ => return Err(interp.type_error("superclass must be a Class")),
        };
        let c = new_class("", Some(sup.clone()), false);
        {
            let sup_val = Value::Class(sup);
            if interp.respond_to(&sup_val, "inherited") {
                interp.send(sup_val, "inherited", vec![Value::Class(c.clone())], None)?;
            }
        }
        if let Some(p) = b {
            let reclassed = reclass_proc(&p, Value::Class(c.clone()), c.clone());
            interp.push_vis_scope(false);
            let r = interp.invoke_block(&reclassed, vec![Value::Class(c.clone())]);
            interp.pop_vis_scope();
            r?;
        }
        return Ok(Value::Class(c));
    }
    if Rc::ptr_eq(&class, &rt.borrow().module_class) {
        let c = new_class("", None, true);
        if let Some(p) = b {
            let reclassed = reclass_proc(&p, Value::Class(c.clone()), c.clone());
            interp.push_vis_scope(false);
            let r = interp.invoke_block(&reclassed, vec![Value::Class(c.clone())]);
            interp.pop_vis_scope();
            r?;
        }
        return Ok(Value::Class(c));
    }

    // A class made by `dup`/`clone` keeps an empty name but remembers the class
    // it copies; use that to pick the right value shape for `new`.
    let name = {
        let mut cur = class.clone();
        loop {
            let (n, d) = {
                let b = cur.borrow();
                (b.name.clone(), b.dup_of.clone())
            };
            if !n.is_empty() {
                break n;
            }
            match d {
                Some(src) => cur = src,
                None => break String::new(),
            }
        }
    };
    match name.as_str() {
        "Array" => {
            let val = Value::array(Vec::new());
            interp.send(val.clone(), "initialize", args, b)?;
            Ok(val)
        }
        "Hash" => {
            if args.len() > 1 {
                return Err(interp.argument_error(format!(
                    "wrong number of arguments (given {}, expected 0..1)",
                    args.len()
                )));
            }
            if !args.is_empty() && b.is_some() {
                return Err(
                    interp.argument_error("wrong number of arguments (given 1, expected 0)")
                );
            }
            let h = Rc::new(RefCell::new(crate::value::HashObj {
                keywords: false,
                entries: Vec::new(),
                default: args.first().cloned(),
                frozen: false,
                class: None,
                ivars: std::collections::HashMap::new(),
                default_proc: b,
                compare_by_identity: false,
                singleton_methods: std::collections::HashMap::new(),
            }));
            Ok(Value::Hash(h))
        }
        "String" => {
            let s = match args.first() {
                None | Some(Value::Nil) => String::new(),
                Some(v) => interp.to_s_value(v)?,
            };
            Ok(Value::string(s))
        }
        "Range" => {
            let begin = arg(&args, 0);
            let end = arg(&args, 1);
            let is_nan = |v: &Value| matches!(v, Value::Float(f) if f.is_nan());
            if !begin.is_nil() && !end.is_nil() && (is_nan(&begin) || is_nan(&end)) {
                return Err(interp.argument_error("bad value for range"));
            }
            let exclude_end = args.get(2).map(Value::truthy).unwrap_or(false);
            Ok(Value::Range(Rc::new(RangeObj {
                begin,
                end,
                exclude_end,
                class: None,
            })))
        }
        "Proc" => match b {
            Some(p) => Ok(Value::Proc(p)),
            None => Err(interp.argument_error("tried to create Proc object without a block")),
        },
        "Exception"
        | "StandardError"
        | "RuntimeError"
        | "ArgumentError"
        | "TypeError"
        | "NameError"
        | "NoMethodError"
        | "ZeroDivisionError"
        | "IndexError"
        | "KeyError"
        | "RangeError"
        | "StopIteration"
        | "FrozenError"
        | "NotImplementedError"
        | "LocalJumpError"
        | "IOError"
        | "SystemCallError"
        | "ScriptError"
        | "SyntaxError"
        | "EncodingError"
        | "FloatDomainError"
        | "RegexpError"
        | "NoMemoryError"
        | "SystemExit"
        | "SystemStackError" => {
            let msg = match args.first() {
                None | Some(Value::Nil) => String::new(),
                Some(v) => interp.to_s_value(v)?,
            };
            let ex = ExObj::new(class.clone(), msg);
            if class.borrow().name == "NameError"
                && let Some(n) = args.get(1)
            {
                ex.borrow_mut().ivars.insert("@name".to_string(), n.clone());
            }
            if let Some(p) = b {
                let _ = p;
            }
            Ok(Value::Ex(ex))
        }
        _ => {
            // Instances of user subclasses of Range keep the Range value shape;
            // they are frozen, so setting an ivar on one is refused.
            if interp.rt.borrow().inherits_from_named(&class, "Range") {
                let begin = arg(&args, 0);
                let end = arg(&args, 1);
                let exclude_end = args.get(2).map(Value::truthy).unwrap_or(false);
                return Ok(Value::Range(Rc::new(RangeObj {
                    begin,
                    end,
                    exclude_end,
                    class: Some(class.clone()),
                })));
            }
            // Instances of user subclasses of String keep the String value
            // representation and just remember their class.
            if interp.rt.borrow().inherits_from_named(&class, "String") {
                let val = Value::string_of_class("", class.clone());
                interp.send(val.clone(), "initialize", args, b)?;
                return Ok(val);
            }
            // Instances of user subclasses of Hash keep the Hash value
            // representation and just remember their class.
            if interp.rt.borrow().inherits_from_named(&class, "Hash") {
                let val = Value::hash_of_class(class.clone(), args.first().cloned());
                if interp.respond_to(&val, "initialize") {
                    interp.send(val.clone(), "initialize", args, b)?;
                }
                return Ok(val);
            }
            // Instances of user subclasses of Array keep the Array value
            // representation and just remember their class.
            if interp.rt.borrow().inherits_from_named(&class, "Array") {
                let val = Value::array_of_class(Vec::new(), class.clone());
                if interp.respond_to(&val, "initialize") {
                    interp.send(val.clone(), "initialize", args, b)?;
                }
                return Ok(val);
            }
            let obj = Rc::new(RefCell::new(ObjObj {
                frozen: false,
                class: class.clone(),
                ivars: HashMap::new(),
                singleton_methods: HashMap::new(),
            }));
            let val = Value::Obj(obj);
            if interp.respond_to(&val, "initialize") {
                interp.send(val.clone(), "initialize", args, b)?;
            }
            Ok(val)
        }
    }
}

fn reclass_proc(p: &Rc<ProcObj>, self_val: Value, class: Class) -> Rc<ProcObj> {
    Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: p.lambda,
        kind: match &p.kind {
            ProcKind::Ruby {
                params,
                body,
                env,
                defining_class,
                yield_block,
                super_name,
                super_class,
                const_scope,
                ..
            } => ProcKind::Ruby {
                params: params.clone(),
                body: body.clone(),
                env: env.clone(),
                self_val,
                defining_class: class,
                yield_block: yield_block.clone(),
                super_name: super_name.clone(),
                super_class: super_class.clone(),
                singleton_for: None,
                const_scope: const_scope.clone().or_else(|| Some(defining_class.clone())),
                lexical_vis: None,
            },
            ProcKind::Native(f) => ProcKind::Native(f.clone()),
        },
    })
}

fn c_allocate(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match &recv {
        Value::Class(c) => {
            let name = c.borrow().name.clone();
            if matches!(name.as_str(), "Array") {
                return Ok(Value::array(Vec::new()));
            }
            if matches!(name.as_str(), "Hash") {
                return Ok(Value::hash(Vec::new()));
            }
            if matches!(name.as_str(), "String") {
                return Ok(Value::string(""));
            }
            Ok(Value::Obj(Rc::new(RefCell::new(ObjObj {
                frozen: false,
                class: c.clone(),
                ivars: HashMap::new(),
                singleton_methods: HashMap::new(),
            }))))
        }
        _ => Err(interp.type_error("allocate called on non-class")),
    }
}

fn c_superclass(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match &recv {
        Value::Class(c) => Ok(match c.borrow().superclass.clone() {
            Some(s) => Value::Class(s),
            None => Value::Nil,
        }),
        _ => Ok(Value::Nil),
    }
}

fn c_eq(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(same_value(&recv, &arg(&args, 0))))
}

// ----- Comparable --------------------------------------------------------

fn cmp_result(interp: &mut Interp, recv: &Value, other: &Value) -> Result<Ordering, Flow> {
    let r = interp.send(recv.clone(), "<=>", vec![other.clone()], None)?;
    match r {
        Value::Nil => Err(interp.argument_error("comparison of values failed")),
        v => ordering_of(interp, &v),
    }
}

fn cmp_lt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        cmp_result(interp, &recv, &arg(&args, 0))? == Ordering::Less,
    ))
}
fn cmp_le(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        cmp_result(interp, &recv, &arg(&args, 0))? != Ordering::Greater,
    ))
}
fn cmp_gt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        cmp_result(interp, &recv, &arg(&args, 0))? == Ordering::Greater,
    ))
}
fn cmp_ge(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        cmp_result(interp, &recv, &arg(&args, 0))? != Ordering::Less,
    ))
}
fn cmp_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    let r = interp.send(recv, "<=>", vec![other], None)?;
    if r.is_nil() {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(ordering_of(interp, &r)? == Ordering::Equal))
}
fn cmp_between(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let min = arg(&args, 0);
    let max = arg(&args, 1);
    let lo = cmp_result(interp, &recv, &min)? != Ordering::Less;
    let hi = if !lo {
        false
    } else {
        cmp_result(interp, &recv, &max)? != Ordering::Greater
    };
    Ok(Value::Bool(lo && hi))
}
fn cmp_clamp(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Range(r) = arg(&args, 0) {
        let lo = cmp_result(interp, &recv, &r.begin)?;
        if lo == Ordering::Less {
            return Ok(r.begin.clone());
        }
        let hi_ok = if r.exclude_end {
            cmp_result(interp, &recv, &r.end)? == Ordering::Less
        } else {
            cmp_result(interp, &recv, &r.end)? != Ordering::Greater
        };
        if !hi_ok {
            return Ok(r.end.clone());
        }
        return Ok(recv);
    }
    let min = arg(&args, 0);
    let max = arg(&args, 1);
    if cmp_result(interp, &recv, &min)? == Ordering::Less {
        Ok(min)
    } else if cmp_result(interp, &recv, &max)? == Ordering::Greater {
        Ok(max)
    } else {
        Ok(recv)
    }
}

// ----- Enumerable --------------------------------------------------------

fn e_to_a(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(each_entries(interp, &recv)?))
}

fn e_map(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    enum_map(interp, &recv, &b)
}

fn e_flat_map(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mapped = enum_map(interp, &recv, &b)?;
    match mapped {
        Value::Array(a) => {
            let mut out = Vec::new();
            for v in a.borrow().elems.clone() {
                match v {
                    Value::Array(inner) => out.extend(inner.borrow().elems.clone()),
                    other => out.push(other),
                }
            }
            Ok(Value::array(out))
        }
        other => Ok(other),
    }
}

fn e_select(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    enum_select(interp, &recv, &b, true)
}
fn e_reject(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    enum_select(interp, &recv, &b, false)
}
fn e_find(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let found = enum_find(interp, &recv, &b)?;
    if found.is_nil()
        && let Some(ifnone) = args.first()
    {
        return interp.send(ifnone.clone(), "call", Vec::new(), None);
    }
    Ok(found)
}

fn e_grep(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let pattern = arg(&args, 0);
    let mut out = Vec::new();
    for e in each_entries(interp, &recv)? {
        if interp
            .send(pattern.clone(), "===", vec![e.clone()], None)?
            .truthy()
        {
            let v = match &b {
                Some(p) => interp.invoke_block(p, vec![e])?,
                None => e,
            };
            out.push(v);
        }
    }
    Ok(Value::array(out))
}

fn e_grep_v(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let pattern = arg(&args, 0);
    let mut out = Vec::new();
    for e in each_entries(interp, &recv)? {
        if !interp
            .send(pattern.clone(), "===", vec![e.clone()], None)?
            .truthy()
        {
            let v = match &b {
                Some(p) => interp.invoke_block(p, vec![e])?,
                None => e,
            };
            out.push(v);
        }
    }
    Ok(Value::array(out))
}

fn e_find_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    if let Some(p) = b {
        for (i, e) in entries.iter().enumerate() {
            match interp.invoke_block(&p, vec![e.clone()]) {
                Ok(v) if v.truthy() => return Ok(Value::Int(i as i64)),
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Nil)
    } else {
        let needle = arg(&args, 0);
        for (i, e) in entries.iter().enumerate() {
            if interp.eq(e, &needle)? {
                return Ok(Value::Int(i as i64));
            }
        }
        Ok(Value::Nil)
    }
}

fn e_include(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let needle = arg(&args, 0);
    for e in each_entries(interp, &recv)? {
        if interp.eq(&e, &needle)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn e_each_with_index(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    let p = match &b {
        Some(p) => p.clone(),
        None => {
            return Ok(Value::array(
                entries
                    .into_iter()
                    .enumerate()
                    .map(|(i, e)| Value::array(vec![e, Value::Int(i as i64)]))
                    .collect(),
            ));
        }
    };
    for (i, e) in entries.into_iter().enumerate() {
        match interp.invoke_block(&p, vec![e, Value::Int(i as i64)]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}

fn e_each_with_object(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let obj = arg(&args, 0);
    for e in each_entries(interp, &recv)? {
        match interp.invoke_block(&p, vec![e, obj.clone()]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(obj)
}

fn e_inject(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    let mut iter = entries.into_iter();
    let (mut memo, op) = match args.len() {
        0 => match iter.next() {
            Some(v) => (v, None),
            None => return Ok(Value::Nil),
        },
        1 => match &args[0] {
            Value::Symbol(_) | Value::Str(_) => match iter.next() {
                Some(v) => (v, Some(args[0].clone())),
                None => return Ok(Value::Nil),
            },
            init => (init.clone(), None),
        },
        _ => (args[0].clone(), Some(args[1].clone())),
    };
    for e in iter {
        memo = match &op {
            Some(opv) => {
                let name = match opv {
                    Value::Symbol(s) => s.to_string(),
                    Value::Str(s) => s.borrow().s.clone(),
                    _ => return Err(interp.type_error("wrong operator")),
                };
                interp.send(memo, &name, vec![e], None)?
            }
            None => {
                let p = need_block(interp, &b)?;
                interp.invoke_block(&p, vec![memo, e])?
            }
        };
    }
    if op.is_none() && args.is_empty() && b.is_none() {
        return Err(interp.raise_exc("LocalJumpError", "no block given"));
    }
    Ok(memo)
}

fn e_min(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    let mut best: Option<Value> = None;
    for e in entries {
        best = Some(match best {
            None => e,
            Some(cur) => {
                if compare(interp, &e, &cur, &b)? == Ordering::Less {
                    e
                } else {
                    cur
                }
            }
        });
    }
    Ok(best.unwrap_or(Value::Nil))
}

fn e_max(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    let mut best: Option<Value> = None;
    for e in entries {
        best = Some(match best {
            None => e,
            Some(cur) => {
                if compare(interp, &e, &cur, &b)? == Ordering::Greater {
                    e
                } else {
                    cur
                }
            }
        });
    }
    Ok(best.unwrap_or(Value::Nil))
}

fn e_min_by(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut best: Option<(Value, Value)> = None;
    for e in each_entries(interp, &recv)? {
        let k = interp.invoke_block(&p, vec![e.clone()])?;
        best = Some(match best {
            None => (e, k),
            Some((be, bk)) => {
                if compare(interp, &k, &bk, &None)? == Ordering::Less {
                    (e, k)
                } else {
                    (be, bk)
                }
            }
        });
    }
    Ok(best.map(|(e, _)| e).unwrap_or(Value::Nil))
}

fn e_max_by(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut best: Option<(Value, Value)> = None;
    for e in each_entries(interp, &recv)? {
        let k = interp.invoke_block(&p, vec![e.clone()])?;
        best = Some(match best {
            None => (e, k),
            Some((be, bk)) => {
                if compare(interp, &k, &bk, &None)? == Ordering::Greater {
                    (e, k)
                } else {
                    (be, bk)
                }
            }
        });
    }
    Ok(best.map(|(e, _)| e).unwrap_or(Value::Nil))
}

fn e_minmax(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let min = e_min(interp, recv.clone(), Vec::new(), b.clone())?;
    let max = e_max(interp, recv, Vec::new(), b)?;
    Ok(Value::array(vec![min, max]))
}

fn e_sort(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    Ok(Value::array(sort_values(interp, entries, b)?))
}

fn e_sort_by(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let entries = each_entries(interp, &recv)?;
    let mut decorated = Vec::with_capacity(entries.len());
    for e in entries {
        let k = interp.invoke_block(&p, vec![e.clone()])?;
        decorated.push((k, e));
    }
    let keys: Vec<Value> = decorated.iter().map(|(k, _)| k.clone()).collect();
    let sorted = sort_values(interp, keys, None)?;
    let mut used = vec![false; decorated.len()];
    let mut out = Vec::with_capacity(decorated.len());
    for key in sorted {
        for (i, (k, e)) in decorated.iter().enumerate() {
            if !used[i] && interp.eq(k, &key)? {
                used[i] = true;
                out.push(e.clone());
                break;
            }
        }
    }
    Ok(Value::array(out))
}

fn e_count(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    if let Some(p) = b {
        let mut n = 0;
        for e in entries {
            match interp.invoke_block(&p, vec![e]) {
                Ok(v) if v.truthy() => n += 1,
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(_)) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Int(n))
    } else if !args.is_empty() {
        let needle = args[0].clone();
        let mut n = 0;
        for e in entries {
            if interp.eq(&e, &needle)? {
                n += 1;
            }
        }
        Ok(Value::Int(n))
    } else {
        Ok(Value::Int(entries.len() as i64))
    }
}

fn e_any(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    for e in each_entries(interp, &recv)? {
        let t = match &b {
            Some(p) => interp.invoke_block(p, vec![e])?.truthy(),
            None => e.truthy(),
        };
        if t {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}
fn e_all(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    for e in each_entries(interp, &recv)? {
        let t = match &b {
            Some(p) => interp.invoke_block(p, vec![e])?.truthy(),
            None => e.truthy(),
        };
        if !t {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}
fn e_none(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let any = e_any(interp, recv, Vec::new(), b)?;
    Ok(Value::Bool(!any.truthy()))
}
fn e_one(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let mut found = 0;
    for e in each_entries(interp, &recv)? {
        let t = match &b {
            Some(p) => interp.invoke_block(p, vec![e])?.truthy(),
            None => e.truthy(),
        };
        if t {
            found += 1;
            if found > 1 {
                return Ok(Value::Bool(false));
            }
        }
    }
    Ok(Value::Bool(found == 1))
}

fn e_first(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let entries = each_entries(interp, &recv)?;
    if args.is_empty() {
        Ok(entries.into_iter().next().unwrap_or(Value::Nil))
    } else {
        let n = int(interp, &args, 0)?;
        if n < 0 {
            return Err(interp.argument_error("negative array size"));
        }
        Ok(Value::array(entries.into_iter().take(n as usize).collect()))
    }
}

fn e_take(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("attempt to take negative size"));
    }
    Ok(Value::array(
        each_entries(interp, &recv)?
            .into_iter()
            .take(n as usize)
            .collect(),
    ))
}

fn e_drop(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("attempt to drop negative size"));
    }
    Ok(Value::array(
        each_entries(interp, &recv)?
            .into_iter()
            .skip(n as usize)
            .collect(),
    ))
}

fn e_take_while(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut out = Vec::new();
    for e in each_entries(interp, &recv)? {
        if !interp.invoke_block(&p, vec![e.clone()])?.truthy() {
            break;
        }
        out.push(e);
    }
    Ok(Value::array(out))
}

fn e_drop_while(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut out = Vec::new();
    let mut dropping = true;
    for e in each_entries(interp, &recv)? {
        if dropping {
            dropping = interp.invoke_block(&p, vec![e.clone()])?.truthy();
            if dropping {
                continue;
            }
        }
        out.push(e);
    }
    Ok(Value::array(out))
}

fn e_group_by(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let h = Rc::new(RefCell::new(crate::value::HashObj {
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
    for e in each_entries(interp, &recv)? {
        let k = interp.invoke_block(&p, vec![e.clone()])?;
        let existing = interp.hash_get(&h, &k)?;
        match existing {
            Some(Value::Array(a)) => a.borrow_mut().elems.push(e),
            _ => {
                interp.hash_set(&h, k, Value::array(vec![e]))?;
            }
        }
    }
    Ok(Value::Hash(h))
}

fn e_partition(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut yes = Vec::new();
    let mut no = Vec::new();
    for e in each_entries(interp, &recv)? {
        if interp.invoke_block(&p, vec![e.clone()])?.truthy() {
            yes.push(e);
        } else {
            no.push(e);
        }
    }
    Ok(Value::array(vec![Value::array(yes), Value::array(no)]))
}

fn e_zip(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let own = each_entries(interp, &recv)?;
    let mut others: Vec<Vec<Value>> = Vec::new();
    for a in &args {
        others.push(each_entries(interp, a)?);
    }
    let mut out = Vec::new();
    for (i, e) in own.into_iter().enumerate() {
        let mut row = vec![e];
        for o in &others {
            row.push(o.get(i).cloned().unwrap_or(Value::Nil));
        }
        let row = Value::array(row);
        if let Some(p) = &b {
            interp.invoke_block(p, vec![row.clone()])?;
        }
        out.push(row);
    }
    Ok(Value::array(out))
}

fn e_sum(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let mut total = arg(&args, 0);
    if args.is_empty() {
        total = Value::Int(0);
    }
    for e in each_entries(interp, &recv)? {
        let v = match &b {
            Some(p) => interp.invoke_block(p, vec![e])?,
            None => e,
        };
        total = interp.send(total, "+", vec![v], None)?;
    }
    Ok(total)
}

fn e_uniq(interp: &mut Interp, recv: Value, _args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let mut out: Vec<Value> = Vec::new();
    let mut keys: Vec<Value> = Vec::new();
    for e in each_entries(interp, &recv)? {
        let key = match &b {
            Some(p) => interp.invoke_block(p, vec![e.clone()])?,
            None => e.clone(),
        };
        let mut seen = false;
        for k in &keys {
            if interp.eql(k, &key)? {
                seen = true;
                break;
            }
        }
        if !seen {
            keys.push(key);
            out.push(e);
        }
    }
    Ok(Value::array(out))
}

fn e_reverse_each(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let mut entries = each_entries(interp, &recv)?;
    entries.reverse();
    for e in entries {
        match interp.invoke_block(&p, vec![e]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}

fn e_each_slice(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = int(interp, &args, 0)?;
    if n <= 0 {
        return Err(interp.argument_error("invalid slice size"));
    }
    let entries = each_entries(interp, &recv)?;
    let mut groups = Vec::new();
    for chunk in entries.chunks(n as usize) {
        groups.push(Value::array(chunk.to_vec()));
    }
    if let Some(p) = &b {
        for g in groups {
            match interp.invoke_block(p, vec![g]) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Nil)
    } else {
        Ok(Value::array(groups))
    }
}

fn e_each_cons(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = int(interp, &args, 0)?;
    if n <= 0 {
        return Err(interp.argument_error("invalid size"));
    }
    let entries = each_entries(interp, &recv)?;
    let mut groups = Vec::new();
    if entries.len() >= n as usize {
        for i in 0..=(entries.len() - n as usize) {
            groups.push(Value::array(entries[i..i + n as usize].to_vec()));
        }
    }
    if let Some(p) = &b {
        for g in groups {
            match interp.invoke_block(p, vec![g]) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Nil)
    } else {
        Ok(Value::array(groups))
    }
}

fn e_tally(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = Rc::new(RefCell::new(crate::value::HashObj {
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
    for e in each_entries(interp, &recv)? {
        let old = interp
            .hash_get(&h, &e)?
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        interp.hash_set(&h, e, Value::Int(old + 1))?;
    }
    Ok(Value::Hash(h))
}

fn e_cycle(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    let n = match args.first() {
        None | Some(Value::Nil) => None,
        Some(_) => Some(int(interp, &args, 0)?),
    };
    let entries = each_entries(interp, &recv)?;
    if entries.is_empty() {
        return Ok(Value::Nil);
    }
    let mut count = 0i64;
    loop {
        for e in &entries {
            match interp.invoke_block(&p, vec![e.clone()]) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        count += 1;
        if let Some(n) = n
            && count >= n
        {
            break;
        }
        if entries.is_empty() {
            break;
        }
    }
    Ok(Value::Nil)
}
