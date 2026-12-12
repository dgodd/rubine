//! Hash methods.

use std::cell::RefCell;
use std::rc::Rc;

use super::{arg, check_writable, defs, need_block, opt_int};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{HashObj, Method, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Hash",
        &[
            ("[]", h_index),
            ("[]=", h_index_set),
            ("store", h_index_set),
            ("fetch", h_fetch),
            ("fetch_values", h_fetch_values),
            ("default", h_default),
            ("default=", h_default_set),
            ("default_proc", h_default_proc),
            ("compare_by_identity", h_compare_by_identity),
            ("compare_by_identity?", h_compare_by_identity_p),
            ("replace", h_replace),
            ("delete", h_delete),
            ("delete_if", h_delete_if),
            ("reject!", h_reject_bang),
            ("select!", h_select_bang),
            ("keep_if", h_keep_if),
            ("clear", h_clear),
            ("key?", h_key_p),
            ("has_key?", h_key_p),
            ("include?", h_key_p),
            ("member?", h_key_p),
            ("value?", h_value_p),
            ("has_value?", h_value_p),
            ("keys", h_keys),
            ("values", h_values),
            ("values_at", h_values_at),
            ("length", h_length),
            ("size", h_length),
            ("empty?", h_empty),
            ("each", h_each),
            ("each_pair", h_each),
            ("each_key", h_each_key),
            ("each_value", h_each_value),
            ("select", h_select),
            ("filter", h_select),
            ("reject", h_reject),
            ("merge", h_merge),
            ("merge!", h_merge_bang),
            ("update", h_merge_bang),
            ("to_a", h_to_a),
            ("to_h", h_self),
            ("invert", h_invert),
            ("dig", h_dig),
            ("transform_values", h_transform_values),
            ("transform_values!", h_transform_values_bang),
            ("transform_keys", h_transform_keys),
            ("transform_keys!", h_transform_keys_bang),
            ("assoc", h_assoc),
            ("rassoc", h_rassoc),
            ("flatten", h_flatten),
            ("compact", h_compact),
            ("compact!", h_compact_bang),
            ("shift", h_shift),
            ("inspect", h_inspect),
            ("to_s", h_inspect),
            ("rehash", h_rehash),
            ("==", h_eq),
            ("eql?", h_eql),
            ("hash", h_hash),
            ("freeze", h_freeze),
            ("frozen?", h_frozen),
            ("dup", h_dup),
            ("clone", h_dup),
        ],
    );
    rt.class("Hash")
        .borrow_mut()
        .singleton_methods
        .insert("[]".to_string(), Method::Native(h_s_create));
}

fn h_s_create(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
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
    if args.len() == 1 {
        if let Value::Hash(src) = &args[0] {
            h.borrow_mut().entries = src.borrow().entries.clone();
            return Ok(Value::Hash(h));
        }
        if let Value::Array(a) = &args[0] {
            for pair in a.borrow().elems.clone() {
                if let Value::Array(p) = pair {
                    let p = p.borrow().elems.clone();
                    if p.len() >= 2 {
                        interp.hash_set(&h, p[0].clone(), p[1].clone())?;
                    }
                }
            }
            return Ok(Value::Hash(h));
        }
    }
    let mut i = 0;
    while i + 1 < args.len() {
        interp.hash_set(&h, args[i].clone(), args[i + 1].clone())?;
        i += 2;
    }
    Ok(Value::Hash(h))
}

fn hash(interp: &mut Interp, v: &Value) -> Result<Rc<RefCell<HashObj>>, Flow> {
    match v {
        Value::Hash(h) => Ok(h.clone()),
        _ => Err(interp.type_error("expected Hash")),
    }
}
fn entries(interp: &mut Interp, v: &Value) -> Result<Vec<(Value, Value)>, Flow> {
    Ok(hash(interp, v)?.borrow().entries.clone())
}

fn h_self(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(recv)
}
fn h_dup(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let h = hash(interp, &recv)?;
    let h2 = h.borrow();
    Ok(Value::Hash(Rc::new(RefCell::new(HashObj {
        keywords: false,
        entries: h2.entries.clone(),
        default: h2.default.clone(),
        frozen: false,
        class: h2.class.clone(),
        ivars: h2.ivars.clone(),
        default_proc: h2.default_proc.clone(),
        compare_by_identity: h2.compare_by_identity,
        singleton_methods: std::collections::HashMap::new(),
    }))))
}

fn h_default_proc(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(match &recv {
        Value::Hash(h) => match &h.borrow().default_proc {
            Some(p) => Value::Proc(p.clone()),
            None => Value::Nil,
        },
        _ => Value::Nil,
    })
}

fn h_compare_by_identity(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    let (frozen, already) = {
        let hb = h.borrow();
        (hb.frozen, hb.compare_by_identity)
    };
    if frozen && !already {
        return Err(interp.raise_exc("FrozenError", "can't modify frozen Hash"));
    }
    h.borrow_mut().compare_by_identity = true;
    Ok(recv)
}

fn h_compare_by_identity_p(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(match &recv {
        Value::Hash(h) => h.borrow().compare_by_identity,
        _ => false,
    }))
}

fn h_replace(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let src = hash(interp, &arg(&args, 0))?;
    let (entries, default, default_proc, cbi) = {
        let s = src.borrow();
        (
            s.entries.clone(),
            s.default.clone(),
            s.default_proc.clone(),
            s.compare_by_identity,
        )
    };
    let dst = hash(interp, &recv)?;
    let mut d = dst.borrow_mut();
    d.entries = entries;
    d.default = default;
    d.default_proc = default_proc;
    d.compare_by_identity = cbi;
    drop(d);
    Ok(recv)
}
fn h_freeze(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    hash(interp, &recv)?.borrow_mut().frozen = true;
    Ok(recv)
}
fn h_frozen(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(hash(interp, &recv)?.borrow().frozen))
}

fn h_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    let key = arg(&args, 0);
    if let Some(v) = interp.hash_get(&h, &key)? {
        return Ok(v);
    }
    let default_proc = h.borrow().default_proc.clone();
    if let Some(p) = default_proc {
        return interp.invoke_proc(&p, vec![recv.clone(), key], None);
    }
    // `Hash#[]` reads `#default`, so a redefinition (or subclass override) is
    // honored. The builtin `default` answers the stored default value.
    interp.send(recv.clone(), "default", vec![key], None)
}
fn h_index_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let h = hash(interp, &recv)?;
    let key = arg(&args, 0);
    let value = arg(&args, 1);
    interp.hash_set(&h, key, value.clone())?;
    Ok(value)
}
fn h_fetch(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let h = hash(interp, &recv)?;
    let key = arg(&args, 0);
    if let Some(v) = interp.hash_get(&h, &key)? {
        return Ok(v);
    }
    if let Some(p) = b {
        return interp.invoke_block(&p, vec![key]);
    }
    if args.len() > 1 {
        return Ok(args[1].clone());
    }
    let desc = interp.inspect_value(&key)?;
    Err(interp.raise_exc("KeyError", format!("key not found: {desc}")))
}
fn h_fetch_values(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    let mut out = Vec::new();
    for key in args {
        match interp.hash_get(&h, &key)? {
            Some(v) => out.push(v),
            None => {
                if let Some(p) = &b {
                    out.push(interp.invoke_block(p, vec![key])?);
                } else {
                    let desc = interp.inspect_value(&key)?;
                    return Err(interp.raise_exc("KeyError", format!("key not found: {desc}")));
                }
            }
        }
    }
    Ok(Value::array(out))
}
fn h_default(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.len() > 1 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 0..1)",
            args.len()
        )));
    }
    let h = hash(interp, &recv)?;
    let (default, default_proc) = {
        let hb = h.borrow();
        (hb.default.clone(), hb.default_proc.clone())
    };
    if let Some(p) = default_proc
        && let Some(key) = args.first().cloned()
    {
        return interp.invoke_proc(&p, vec![recv.clone(), key], None);
    }
    Ok(default.unwrap_or(Value::Nil))
}
fn h_default_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let v = arg(&args, 0);
    hash(interp, &recv)?.borrow_mut().default = Some(v.clone());
    Ok(v)
}
fn h_delete(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.len() != 1 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 1)",
            args.len()
        )));
    }
    check_writable(interp, &recv)?;
    let h = hash(interp, &recv)?;
    let key = arg(&args, 0);
    match interp.hash_delete(&h, &key)? {
        Some(v) => Ok(v),
        None => match b {
            Some(p) => interp.invoke_block(&p, vec![key]),
            None => Ok(Value::Nil),
        },
    }
}
fn h_delete_if(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let mut keep = Vec::new();
    for (k, v) in old {
        if !interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            keep.push((k, v));
        }
    }
    h.borrow_mut().entries = keep;
    Ok(recv)
}
fn h_reject_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let mut keep = Vec::new();
    let mut changed = false;
    for (k, v) in old {
        if interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            changed = true;
        } else {
            keep.push((k, v));
        }
    }
    if !changed {
        return Ok(Value::Nil);
    }
    h.borrow_mut().entries = keep;
    Ok(recv)
}
fn h_select_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let mut keep = Vec::new();
    for (k, v) in old {
        if interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            keep.push((k, v));
        }
    }
    let changed = keep.len() != h.borrow().entries.len();
    h.borrow_mut().entries = keep;
    Ok(if changed { recv } else { Value::Nil })
}
fn h_keep_if(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let mut keep = Vec::new();
    for (k, v) in old {
        if interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            keep.push((k, v));
        }
    }
    h.borrow_mut().entries = keep;
    Ok(recv)
}
fn h_clear(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    hash(interp, &recv)?.borrow_mut().entries.clear();
    Ok(recv)
}
fn h_key_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    Ok(Value::Bool(interp.hash_get(&h, &arg(&args, 0))?.is_some()))
}
fn h_value_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let needle = arg(&args, 0);
    // The receiver of `==` is the value the caller specified.
    for (_, v) in entries(interp, &recv)? {
        if interp.eq(&needle, &v)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}
fn h_keys(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::array(
        entries(interp, &recv)?
            .into_iter()
            .map(|(k, _)| k)
            .collect(),
    ))
}
fn h_values(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::array(
        entries(interp, &recv)?
            .into_iter()
            .map(|(_, v)| v)
            .collect(),
    ))
}
fn h_values_at(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    let mut out = Vec::new();
    for k in args {
        out.push(interp.hash_get(&h, &k)?.unwrap_or(Value::Nil));
    }
    Ok(Value::array(out))
}
fn h_length(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(
        hash(interp, &recv)?.borrow().entries.len() as i64
    ))
}
fn h_empty(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        hash(interp, &recv)?.borrow().entries.is_empty(),
    ))
}
fn h_each(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let entries = entries(interp, &recv)?;
    let p = match b {
        Some(p) => p,
        None => {
            return Ok(Value::array(
                entries
                    .into_iter()
                    .map(|(k, v)| Value::array(vec![k, v]))
                    .collect(),
            ));
        }
    };
    for (k, v) in entries {
        match interp.invoke_block(&p, vec![Value::array(vec![k, v])]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn h_each_key(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    for (k, _) in entries(interp, &recv)? {
        match interp.invoke_block(&p, vec![k]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn h_each_value(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    for (_, v) in entries(interp, &recv)? {
        match interp.invoke_block(&p, vec![v]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn h_select(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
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
    h.borrow_mut().compare_by_identity =
        matches!(&recv, Value::Hash(src) if src.borrow().compare_by_identity);
    for (k, v) in entries(interp, &recv)? {
        if interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            interp.hash_set(&h, k, v)?;
        }
    }
    Ok(Value::Hash(h))
}
fn h_reject(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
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
    h.borrow_mut().compare_by_identity =
        matches!(&recv, Value::Hash(src) if src.borrow().compare_by_identity);
    for (k, v) in entries(interp, &recv)? {
        if !interp
            .invoke_block(&p, vec![Value::array(vec![k.clone(), v.clone()])])?
            .truthy()
        {
            interp.hash_set(&h, k, v)?;
        }
    }
    Ok(Value::Hash(h))
}
fn h_merge(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let base = entries(interp, &recv)?;
    let (class, default, ivars, default_proc, cbi) = match &recv {
        Value::Hash(src) => {
            let s = src.borrow();
            (
                s.class.clone(),
                s.default.clone(),
                s.ivars.clone(),
                s.default_proc.clone(),
                s.compare_by_identity,
            )
        }
        _ => (None, None, std::collections::HashMap::new(), None, false),
    };
    let h = Rc::new(RefCell::new(HashObj {
        keywords: false,
        entries: base,
        default,
        frozen: false,
        class,
        ivars,
        default_proc,
        compare_by_identity: cbi,
        singleton_methods: std::collections::HashMap::new(),
    }));
    merge_into(interp, &h, args, b)?;
    Ok(Value::Hash(h))
}
fn h_merge_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let h = hash(interp, &recv)?;
    merge_into(interp, &h, args, b)?;
    Ok(recv)
}
fn merge_into(
    interp: &mut Interp,
    h: &Rc<RefCell<HashObj>>,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> Result<(), Flow> {
    for a in args {
        let other = hash(interp, &a)?;
        let src = other.borrow().entries.clone();
        for (k, v) in src {
            let existing = interp.hash_get(h, &k)?;
            let newv = match (existing, &b) {
                (Some(old), Some(p)) => interp.invoke_block(p, vec![k.clone(), old, v.clone()])?,
                _ => v,
            };
            interp.hash_set(h, k, newv)?;
        }
    }
    Ok(())
}
fn h_to_a(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::array(
        entries(interp, &recv)?
            .into_iter()
            .map(|(k, v)| Value::array(vec![k, v]))
            .collect(),
    ))
}
fn h_invert(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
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
    for (k, v) in entries(interp, &recv)? {
        interp.hash_set(&h, v, k)?;
    }
    Ok(Value::Hash(h))
}
fn h_dig(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let mut cur = recv;
    for key in args {
        match &cur {
            Value::Hash(h) => {
                cur = match interp.hash_get(h, &key)? {
                    Some(v) => v,
                    None => return Ok(Value::Nil),
                };
            }
            Value::Array(a) => {
                let i = interp.expect_int(&key)?;
                let e = a.borrow().elems.clone();
                let len = e.len() as i64;
                let idx = if i < 0 { len + i } else { i };
                if idx < 0 || idx >= len {
                    return Ok(Value::Nil);
                }
                cur = e[idx as usize].clone();
            }
            _ => return Err(interp.type_error("no dig method")),
        }
    }
    Ok(cur)
}
fn h_transform_values(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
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
    for (k, v) in entries(interp, &recv)? {
        let nv = interp.invoke_block(&p, vec![v])?;
        interp.hash_set(&h, k, nv)?;
    }
    Ok(Value::Hash(h))
}
fn h_transform_values_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let mut out = Vec::new();
    for (k, v) in old {
        let nv = interp.invoke_block(&p, vec![v])?;
        out.push((k, nv));
    }
    h.borrow_mut().entries = out;
    Ok(recv)
}
fn h_transform_keys(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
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
    for (k, v) in entries(interp, &recv)? {
        let nk = interp.invoke_block(&p, vec![k])?;
        interp.hash_set(&h, nk, v)?;
    }
    Ok(Value::Hash(h))
}
fn h_transform_keys_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let old = entries(interp, &recv)?;
    let h = hash(interp, &recv)?;
    h.borrow_mut().entries.clear();
    for (k, v) in old {
        let nk = interp.invoke_block(&p, vec![k])?;
        interp.hash_set(&h, nk, v)?;
    }
    Ok(recv)
}
fn h_assoc(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let key = arg(&args, 0);
    let h = hash(interp, &recv)?;
    let snapshot = h.borrow().entries.clone();
    let len = snapshot.len();
    for (i, (k, v)) in snapshot.into_iter().enumerate() {
        let same = interp.eql(&k, &key)?;
        guard_hash_entry(interp, &h, len, i, &k)?;
        if same {
            return Ok(Value::array(vec![k, v]));
        }
    }
    Ok(Value::Nil)
}
fn h_rassoc(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let needle = arg(&args, 0);
    let h = hash(interp, &recv)?;
    let snapshot = h.borrow().entries.clone();
    let len = snapshot.len();
    for (i, (k, v)) in snapshot.into_iter().enumerate() {
        let same = interp.eql(&v, &needle)?;
        guard_hash_entry(interp, &h, len, i, &k)?;
        if same {
            return Ok(Value::array(vec![k, v]));
        }
    }
    Ok(Value::Nil)
}

/// Refuse to keep reading a hash a Ruby callback moved underneath a scan.
fn guard_hash_entry(
    interp: &mut Interp,
    h: &Rc<RefCell<HashObj>>,
    len: usize,
    i: usize,
    key: &Value,
) -> Result<(), Flow> {
    let ok = {
        let hb = h.borrow();
        hb.entries.len() == len && i < hb.entries.len() && Value::identity_eq(&hb.entries[i].0, key)
    };
    if ok {
        Ok(())
    } else {
        Err(interp.raise_exc("RuntimeError", "hash modified during iteration"))
    }
}
fn h_flatten(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let depth = opt_int(interp, &args, 0, 1)?;
    let mut out = Vec::new();
    for (k, v) in entries(interp, &recv)? {
        out.push(k);
        if depth > 1 {
            if let Value::Array(a) = &v {
                out.extend(a.borrow().elems.clone());
            } else {
                out.push(v);
            }
        } else {
            out.push(v);
        }
    }
    Ok(Value::array(out))
}
fn h_compact(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let out = entries(interp, &recv)?
        .into_iter()
        .filter(|(_, v)| !v.is_nil())
        .collect();
    Ok(Value::hash(out))
}
fn h_compact_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let h = hash(interp, &recv)?;
    let old = h.borrow().entries.clone();
    let new: Vec<(Value, Value)> = old.iter().filter(|(_, v)| !v.is_nil()).cloned().collect();
    if new.len() == old.len() {
        return Ok(Value::Nil);
    }
    h.borrow_mut().entries = new;
    Ok(recv)
}
fn h_shift(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let h = hash(interp, &recv)?;
    if h.borrow().entries.is_empty() {
        return Ok(Value::Nil);
    }
    let (k, v) = h.borrow_mut().entries.remove(0);
    Ok(Value::array(vec![k, v]))
}
fn h_inspect(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let h = hash(interp, &recv)?;
    let all = h.borrow().entries.clone();
    let mut seen = vec![Rc::as_ptr(&h) as usize];
    let mut parts = Vec::with_capacity(all.len());
    for (k, v) in all {
        let key = match &k {
            Value::Symbol(s) if plain_symbol_key(s) => format!("{s}: "),
            _ => format!("{} => ", interp.inspect_value_seen(&k, &mut seen)?),
        };
        let value = interp.inspect_value_seen(&v, &mut seen)?;
        parts.push(format!("{key}{value}"));
    }
    Ok(Value::string(format!("{{{}}}", parts.join(", "))))
}

fn plain_symbol_key(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn h_rehash(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let h = hash(interp, &recv)?;
    let (snapshot, cbi) = {
        let hb = h.borrow();
        (hb.entries.clone(), hb.compare_by_identity)
    };
    // Build into a fresh list and swap only once every key has been reached,
    // so a `hash`/`eql?` callback that raises leaves the original intact.
    let mut rebuilt: Vec<(Value, Value)> = Vec::with_capacity(snapshot.len());
    for (k, v) in snapshot {
        if !cbi {
            // Recompute the hash so an overridden `hash` runs (and may raise).
            interp.send(k.clone(), "hash", Vec::new(), None)?;
        }
        let mut placed = false;
        for slot in rebuilt.iter_mut() {
            let same = if cbi {
                Value::identity_eq(&slot.0, &k)
            } else {
                // The key being moved answers `eql?` against the ones already
                // in the rebuilt table; equal keys keep the first position and
                // take the last value.
                interp.eql(&k, &slot.0)?
            };
            if same {
                slot.1 = v.clone();
                placed = true;
                break;
            }
        }
        if !placed {
            rebuilt.push((k, v));
        }
    }
    h.borrow_mut().entries = rebuilt;
    Ok(recv)
}
fn h_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    h_eq_impl(interp, recv, args, false)
}

fn h_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    h_eq_impl(interp, recv, args, true)
}

fn h_eq_impl(interp: &mut Interp, recv: Value, args: Vec<Value>, use_eql: bool) -> RtResult {
    let other = arg(&args, 0);
    if let (Value::Hash(a), Value::Hash(b)) = (&recv, &other)
        && Rc::ptr_eq(a, b)
    {
        return Ok(Value::Bool(true));
    }
    let (a, b) = match (&recv, &other) {
        (Value::Hash(a), Value::Hash(b)) => (a.clone(), b.clone()),
        _ => return Ok(Value::Bool(false)),
    };
    let ae = a.borrow().entries.clone();
    let be = b.borrow().entries.clone();
    let a_cbi = a.borrow().compare_by_identity;
    let b_cbi = b.borrow().compare_by_identity;
    if ae.len() != be.len() {
        return Ok(Value::Bool(false));
    }
    if a_cbi != b_cbi && !ae.is_empty() {
        return Ok(Value::Bool(false));
    }
    for (i, (k, v)) in ae.into_iter().enumerate() {
        let found = interp.hash_get(&b, &k)?;
        guard_hash_entry(interp, &a, be.len(), i, &k)?;
        match found {
            Some(ov) => {
                let same = if use_eql {
                    interp.eql(&v, &ov)?
                } else {
                    interp.eq(&v, &ov)?
                };
                if !same {
                    return Ok(Value::Bool(false));
                }
            }
            None => return Ok(Value::Bool(false)),
        }
    }
    Ok(Value::Bool(true))
}
fn h_hash(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = interp.inspect_value(&recv)?;
    let mut h: u64 = 11;
    for b in s.bytes() {
        h = h.wrapping_mul(37).wrapping_add(b as u64);
    }
    Ok(Value::Int((h & 0x3fff_ffff) as i64))
}
