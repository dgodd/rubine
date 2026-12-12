//! Array methods.

use std::cell::RefCell;
use std::rc::Rc;

use super::{arg, check_writable, defs, int, need_block, opt_int, sort_values};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ArrayObj, Method, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Array",
        &[
            ("[]", a_index),
            ("[]=", a_index_set),
            ("at", a_at),
            ("fetch", a_fetch),
            ("fetch_values", a_fetch_values),
            ("values_at", a_values_at),
            ("first", a_first),
            ("last", a_last),
            ("push", a_push),
            ("append", a_push),
            ("<<", a_push_one),
            ("pop", a_pop),
            ("shift", a_shift),
            ("unshift", a_unshift),
            ("prepend", a_unshift),
            ("insert", a_insert),
            ("length", a_length),
            ("size", a_length),
            ("initialize", a_initialize),
            ("initialize_copy", a_initialize_copy),
            ("<=>", a_cmp),
            ("empty?", a_empty),
            ("clear", a_clear),
            ("index", a_index_of),
            ("rindex", a_rindex),
            ("join", a_join),
            ("reverse", a_reverse),
            ("reverse!", a_reverse_bang),
            ("replace", a_replace),
            ("sort", a_sort),
            ("sort!", a_sort_bang),
            ("sort_by!", a_sort_by_bang),
            ("concat", a_concat),
            ("+", a_plus),
            ("-", a_minus),
            ("*", a_times),
            ("&", a_intersection),
            ("|", a_union),
            ("flatten", a_flatten),
            ("flatten!", a_flatten_bang),
            ("compact", a_compact),
            ("compact!", a_compact_bang),
            ("uniq", a_uniq),
            ("uniq!", a_uniq_bang),
            ("include?", a_include),
            ("member?", a_include),
            ("delete", a_delete),
            ("delete_at", a_delete_at),
            ("delete_if", a_delete_if),
            ("reject!", a_reject_bang),
            ("select!", a_select_bang),
            ("keep_if", a_keep_if),
            ("each", a_each),
            ("each_index", a_each_index),
            ("map!", a_map_bang),
            ("collect!", a_map_bang),
            ("slice", a_index),
            ("slice!", a_slice_bang),
            ("rotate", a_rotate),
            ("rotate!", a_rotate_bang),
            ("assoc", a_assoc),
            ("rassoc", a_rassoc),
            ("to_h", a_to_h),
            ("to_a", a_self),
            ("to_ary", a_self),
            ("dig", a_dig),
            ("inspect", a_inspect),
            ("to_s", a_inspect),
            ("==", a_eq),
            ("eql?", a_eql),
            ("hash", a_hash),
            ("fill", a_fill),
            ("product", a_product),
            ("transpose", a_transpose),
            ("combination", a_combination),
            ("permutation", a_permutation),
            ("repeated_permutation", a_repeated_permutation),
            ("repeated_combination", a_repeated_combination),
            ("bsearch", a_bsearch),
            ("cycle", a_cycle),
            ("freeze", a_freeze),
            ("frozen?", a_frozen),
            ("dup", a_dup),
            ("clone", a_dup),
        ],
    );
    // Class method `Array[...]`, inherited by Array subclasses. Like CRuby it
    // allocates an instance of the receiver class without calling initialize.
    rt.class("Array")
        .borrow_mut()
        .singleton_methods
        .insert("[]".to_string(), Method::Native(a_s_create));
}

fn a_s_create(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => c.clone(),
        _ => return Err(interp.type_error("Array.[] called on non-class")),
    };
    let base = interp.rt.borrow().class("Array");
    if Rc::ptr_eq(&class, &base) {
        Ok(Value::array(args))
    } else {
        Ok(Value::array_of_class(args, class))
    }
}

fn arr(interp: &mut Interp, v: &Value) -> Result<Rc<RefCell<ArrayObj>>, Flow> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        _ => Err(interp.type_error("expected Array")),
    }
}
fn elems(interp: &mut Interp, v: &Value) -> Result<Vec<Value>, Flow> {
    Ok(arr(interp, v)?.borrow().elems.clone())
}
fn norm_index(len: usize, i: i64) -> Option<usize> {
    let idx = if i < 0 { len as i64 + i } else { i };
    if idx >= 0 && idx < len as i64 {
        Some(idx as usize)
    } else {
        None
    }
}

/// Convert a Float to the index it stands for, truncating toward zero.
///
/// mruby reads a Float index through `mrb_int`, so a value with no Integer
/// counterpart (NaN, an infinity, or one too large) is out of range rather
/// than being silently cast to a platform-dependent number.
fn float_to_index(interp: &mut Interp, f: f64) -> Result<i64, Flow> {
    if !f.is_finite() || f >= i64::MAX as f64 || f < i64::MIN as f64 {
        return Err(interp.raise_exc("RangeError", "float out of range of integer"));
    }
    Ok(f.trunc() as i64)
}

/// Coerce an index argument to an Integer, accepting a Float for its
/// truncated value (mruby converts Float indices this way).
fn coerce_index(interp: &mut Interp, v: &Value) -> Result<i64, Flow> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Float(f) => float_to_index(interp, *f),
        _ => Err(interp.type_error(format!(
            "no implicit conversion of {} into Integer",
            interp.describe(v)
        ))),
    }
}

fn a_self(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(recv)
}
fn a_dup(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    match &recv {
        Value::Array(a) => {
            let b = a.borrow();
            Ok(Value::Array(Rc::new(RefCell::new(ArrayObj {
                elems: b.elems.clone(),
                frozen: false,
                class: b.class.clone(),
                ivars: b.ivars.clone(),
            }))))
        }
        _ => Ok(recv),
    }
}
fn a_freeze(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Array(a) = &recv {
        a.borrow_mut().frozen = true;
    }
    Ok(recv)
}
fn a_frozen(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(match &recv {
        Value::Array(a) => a.borrow().frozen,
        _ => false,
    }))
}

fn a_index(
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
    let e = elems(interp, &recv)?;
    match &args[0] {
        Value::Range(r) => {
            let b = match &r.begin {
                Value::Nil => 0,
                v => interp.expect_int(v)?,
            };
            let start = if b < 0 { e.len() as i64 + b } else { b };
            if start < 0 || start > e.len() as i64 {
                return Ok(Value::Nil);
            }
            let (s, en) = range_bounds(interp, e.len(), r)?;
            Ok(Value::array(e[s..en].to_vec()))
        }
        Value::Int(_) | Value::Float(_) => {
            let i = coerce_index(interp, &args[0])?;
            let len = e.len() as i64;
            let start = if i < 0 { len + i } else { i };
            if start < 0 || start > len {
                return Ok(Value::Nil);
            }
            if args.len() == 2 {
                let n = coerce_index(interp, &args[1])?;
                if n < 0 {
                    return Ok(Value::Nil);
                }
                // An index equal to the length answers an empty slice here; an
                // index past it has already returned nil above.
                let start = start as usize;
                let end = (start + n as usize).min(e.len());
                Ok(Value::array(e[start..end].to_vec()))
            } else if start == len {
                Ok(Value::Nil)
            } else {
                Ok(e[start as usize].clone())
            }
        }
        _ => Err(interp.type_error(format!(
            "no implicit conversion of {} into Integer",
            interp.describe(&args[0])
        ))),
    }
}

fn range_bounds(
    interp: &mut Interp,
    len: usize,
    r: &crate::value::RangeObj,
) -> Result<(usize, usize), Flow> {
    let b = match &r.begin {
        Value::Nil => 0,
        v => interp.expect_int(v)?,
    };
    let start = if b < 0 {
        (len as i64).saturating_add(b)
    } else {
        b
    };
    let endv = match &r.end {
        Value::Nil => len as i64,
        v => interp.expect_int(v)?,
    };
    let mut end = if endv < 0 {
        (len as i64).saturating_add(endv)
    } else {
        endv
    };
    if !r.exclude_end {
        end = end.saturating_add(1);
    }
    // Clamp both ends so callers can slice safely; an out-of-range begin is
    // reported separately by callers that need `nil` rather than a prefix.
    let start = start.clamp(0, len as i64);
    let end = end.clamp(0, len as i64);
    let end = end.max(start);
    Ok((start as usize, end as usize))
}

fn a_at(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
    let i = coerce_index(interp, &arg(&args, 0))?;
    Ok(match norm_index(e.len(), i) {
        Some(x) => e[x].clone(),
        None => Value::Nil,
    })
}

fn a_fetch(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
    let i = int(interp, &args, 0)?;
    if let Some(x) = norm_index(e.len(), i) {
        return Ok(e[x].clone());
    }
    if let Some(p) = b {
        return interp.invoke_block(&p, vec![Value::Int(i)]);
    }
    if args.len() > 1 {
        return Ok(args[1].clone());
    }
    Err(interp.raise_exc(
        "IndexError",
        format!(
            "index {i} outside of array bounds: {}...{}",
            -(e.len() as i64),
            e.len()
        ),
    ))
}

fn a_fetch_values(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let mut out = Vec::new();
    for a in &args {
        let i = interp.expect_int(a)?;
        if let Some(x) = norm_index(e.len(), i) {
            out.push(e[x].clone());
        } else if let Some(p) = &b {
            out.push(interp.invoke_block(p, vec![Value::Int(i)])?);
        } else {
            return Err(
                interp.raise_exc("IndexError", format!("index {i} outside of array bounds"))
            );
        }
    }
    Ok(Value::array(out))
}

fn a_values_at(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let mut out = Vec::new();
    for a in &args {
        match a {
            Value::Int(_) => {
                let i = interp.expect_int(a)?;
                out.push(match norm_index(e.len(), i) {
                    Some(x) => e[x].clone(),
                    None => Value::Nil,
                });
            }
            Value::Range(r) => {
                let (s, en) = range_bounds(interp, e.len(), r)?;
                out.extend(e[s..en].to_vec());
            }
            _ => return Err(interp.type_error("no implicit conversion into Integer")),
        }
    }
    Ok(Value::array(out))
}

fn a_first(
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
    let e = elems(interp, &recv)?;
    if args.is_empty() {
        return Ok(e.first().cloned().unwrap_or(Value::Nil));
    }
    let n = coerce_index(interp, &args[0])?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    Ok(Value::array(e.into_iter().take(n as usize).collect()))
}
fn a_last(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    if args.len() > 1 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 0..1)",
            args.len()
        )));
    }
    let e = elems(interp, &recv)?;
    if args.is_empty() {
        return Ok(e.last().cloned().unwrap_or(Value::Nil));
    }
    let n = coerce_index(interp, &args[0])?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    let start = e.len().saturating_sub(n as usize);
    Ok(Value::array(e[start..].to_vec()))
}
fn a_initialize(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let elems: Vec<Value> = if args.is_empty() {
        Vec::new()
    } else if let Value::Array(other) = &args[0] {
        if args.len() > 1 {
            return Err(interp.argument_error("wrong number of arguments"));
        }
        other.borrow().elems.clone()
    } else {
        let n = int(interp, &args, 0)?;
        if n < 0 {
            return Err(interp.argument_error("negative array size"));
        }
        if args.len() > 2 {
            return Err(interp.argument_error("wrong number of arguments"));
        }
        let n = n as usize;
        interp.check_collection_size(n)?;
        if let Some(p) = &b {
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                out.push(interp.invoke_block(p, vec![Value::Int(i as i64)])?);
            }
            out
        } else {
            let default = arg(&args, 1);
            vec![default; n]
        }
    };
    a.borrow_mut().elems = elems;
    Ok(recv)
}

fn a_initialize_copy(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let other = arr(interp, &arg(&args, 0))?;
    let elems = other.borrow().elems.clone();
    arr(interp, &recv)?.borrow_mut().elems = elems;
    Ok(recv)
}

fn a_cmp(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = arr(interp, &recv)?;
    let b = match arg(&args, 0) {
        Value::Array(b) => b,
        _ => return Ok(Value::Nil),
    };
    let ae = a.borrow().elems.clone();
    let be = b.borrow().elems.clone();
    for i in 0..ae.len().min(be.len()) {
        let v = interp.send(ae[i].clone(), "<=>", vec![be[i].clone()], None)?;
        let sign = match v {
            Value::Nil => return Ok(Value::Nil),
            Value::Int(n) => n.signum(),
            Value::Float(f) => {
                if f < 0.0 {
                    -1
                } else if f > 0.0 {
                    1
                } else if f == 0.0 {
                    0
                } else {
                    return Ok(Value::Nil);
                }
            }
            other => interp.expect_int(&other)?.signum(),
        };
        if sign != 0 {
            return Ok(Value::Int(sign));
        }
    }
    Ok(Value::Int(match ae.len().cmp(&be.len()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }))
}

fn a_length(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(arr(interp, &recv)?.borrow().elems.len() as i64))
}
fn a_empty(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(arr(interp, &recv)?.borrow().elems.is_empty()))
}

fn a_clear(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    a.borrow_mut().elems.clear();
    Ok(recv)
}

fn a_push(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let new_len = a.borrow().elems.len().saturating_add(args.len());
    interp.check_collection_size(new_len)?;
    a.borrow_mut().elems.extend(args);
    Ok(recv)
}
fn a_push_one(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let new_len = a.borrow().elems.len().saturating_add(1);
    interp.check_collection_size(new_len)?;
    a.borrow_mut().elems.push(arg(&args, 0));
    Ok(recv)
}
fn a_pop(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    if args.is_empty() {
        return Ok(a.borrow_mut().elems.pop().unwrap_or(Value::Nil));
    }
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    let mut e = a.borrow_mut();
    let start = e.elems.len().saturating_sub(n as usize);
    let out = e.elems.split_off(start);
    Ok(Value::array(out))
}
fn a_shift(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    if args.is_empty() {
        return Ok(if a.borrow().elems.is_empty() {
            Value::Nil
        } else {
            a.borrow_mut().elems.remove(0)
        });
    }
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    let take = (n as usize).min(a.borrow().elems.len());
    let out: Vec<Value> = a.borrow_mut().elems.drain(..take).collect();
    Ok(Value::array(out))
}
fn a_unshift(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let new_len = a.borrow().elems.len().saturating_add(args.len());
    interp.check_collection_size(new_len)?;
    let mut e = a.borrow_mut();
    for (i, v) in args.into_iter().enumerate() {
        e.elems.insert(i, v);
    }
    Ok(recv)
}
fn a_insert(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let idx = int(interp, &args, 0)?;
    let mut e = a.borrow_mut();
    let len = e.elems.len() as i64;
    let pos = if idx < 0 { len + idx + 1 } else { idx };
    if pos < 0 {
        return Err(interp.raise_exc("IndexError", "index too small"));
    }
    let pos = pos as usize;
    let extra = args.len().saturating_sub(1);
    let target = pos.max(e.elems.len()).saturating_add(extra);
    interp.check_collection_size(target)?;
    if pos > e.elems.len() {
        while e.elems.len() < pos {
            e.elems.push(Value::Nil);
        }
    }
    for (i, v) in args.into_iter().skip(1).enumerate() {
        e.elems.insert(pos + i, v);
    }
    Ok(recv)
}

fn a_index_of(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    if let Some(p) = b {
        for (i, v) in e.iter().enumerate() {
            if interp.invoke_block(&p, vec![v.clone()])?.truthy() {
                return Ok(Value::Int(i as i64));
            }
        }
        return Ok(Value::Nil);
    }
    let needle = arg(&args, 0);
    for (i, v) in e.iter().enumerate() {
        if interp.eq(v, &needle)? {
            return Ok(Value::Int(i as i64));
        }
    }
    Ok(Value::Nil)
}
fn a_rindex(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    if let Some(p) = b {
        for i in (0..e.len()).rev() {
            if interp.invoke_block(&p, vec![e[i].clone()])?.truthy() {
                return Ok(Value::Int(i as i64));
            }
        }
        return Ok(Value::Nil);
    }
    let needle = arg(&args, 0);
    // Walk the receiver live rather than a snapshot: a comparison may shrink
    // the array, and the cursor has to follow the array's current end.
    let a = arr(interp, &recv)?;
    let mut i = a.borrow().elems.len() as i64;
    while i > 0 {
        i -= 1;
        let len = a.borrow().elems.len() as i64;
        if i >= len {
            i = len;
            continue;
        }
        let elem = a.borrow().elems[i as usize].clone();
        if interp.eq(&elem, &needle)? {
            return Ok(Value::Int(i));
        }
    }
    Ok(Value::Nil)
}

/// Iteratively join `v` (which may be a deeply nested array) with `sep`.
///
/// Uses an explicit stack so that deeply nested arrays cannot overflow the
/// native stack, and tracks the arrays currently being walked to detect
/// cycles (`a << a`) and raise `ArgumentError` like mruby does.
fn join_value(interp: &mut Interp, v: &Value, sep: &str, out: &mut String) -> Result<(), Flow> {
    struct Frame {
        elems: Vec<Value>,
        idx: usize,
        id: usize,
    }

    let mut active: Vec<usize> = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();

    match v {
        Value::Array(a) => {
            active.push(Rc::as_ptr(a) as usize);
            stack.push(Frame {
                elems: a.borrow().elems.clone(),
                idx: 0,
                id: Rc::as_ptr(a) as usize,
            });
        }
        other => {
            out.push_str(&interp.to_s_value(other)?);
            return Ok(());
        }
    }

    while let Some(frame) = stack.last() {
        if frame.idx >= frame.elems.len() {
            let done = stack.pop().unwrap();
            active.retain(|&id| id != done.id);
            continue;
        }
        let i = {
            let f = stack.last_mut().unwrap();
            let i = f.idx;
            f.idx += 1;
            i
        };
        if i > 0 {
            out.push_str(sep);
        }
        let e = stack.last().unwrap().elems[i].clone();
        match &e {
            Value::Array(a) => {
                let id = Rc::as_ptr(a) as usize;
                if active.contains(&id) {
                    return Err(interp.argument_error("recursive array join"));
                }
                active.push(id);
                stack.push(Frame {
                    elems: a.borrow().elems.clone(),
                    idx: 0,
                    id,
                });
            }
            other => out.push_str(&interp.to_s_value(other)?),
        }
    }
    Ok(())
}
fn a_join(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = arr(interp, &recv)?;
    let sep = match args.first() {
        None | Some(Value::Nil) => String::new(),
        Some(v) => interp.to_s_value(v)?,
    };
    let mut out = String::new();
    // Read the receiver element by element instead of snapshotting it: a
    // `to_s` called while joining may clear the array, and the walk should
    // stop where the array now ends rather than emit elements it no longer
    // holds.
    let mut i = 0;
    loop {
        let elem = {
            let b = a.borrow();
            b.elems.get(i).cloned()
        };
        let Some(v) = elem else { break };
        if i > 0 {
            out.push_str(&sep);
        }
        join_value(interp, &v, &sep, &mut out)?;
        i += 1;
    }
    Ok(Value::string(out))
}

fn a_reverse(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mut e = elems(interp, &recv)?;
    e.reverse();
    Ok(Value::array(e))
}
fn a_reverse_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    a.borrow_mut().elems.reverse();
    Ok(recv)
}
fn a_replace(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let other = arr(interp, &arg(&args, 0))?;
    let vals = other.borrow().elems.clone();
    a.borrow_mut().elems = vals;
    Ok(recv)
}
fn a_sort(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
    Ok(Value::array(sort_values(interp, e, b)?))
}
fn a_sort_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let e = elems(interp, &recv)?;
    let sorted = sort_values(interp, e, b)?;
    arr(interp, &recv)?.borrow_mut().elems = sorted;
    Ok(recv)
}
fn a_sort_by_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let e = elems(interp, &recv)?;
    let mut decorated = Vec::new();
    for v in e {
        let k = interp.invoke_block(&p, vec![v.clone()])?;
        decorated.push((k, v));
    }
    let keys: Vec<Value> = decorated.iter().map(|(k, _)| k.clone()).collect();
    let sorted = sort_values(interp, keys, None)?;
    let mut used = vec![false; decorated.len()];
    let mut out = Vec::with_capacity(decorated.len());
    for k in sorted {
        for (i, (dk, v)) in decorated.iter().enumerate() {
            if !used[i] && interp.eq(dk, &k)? {
                used[i] = true;
                out.push(v.clone());
                break;
            }
        }
    }
    arr(interp, &recv)?.borrow_mut().elems = out;
    Ok(recv)
}

fn a_concat(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    for x in args {
        let other = arr(interp, &x)?;
        let vals = other.borrow().elems.clone();
        let new_len = a.borrow().elems.len().saturating_add(vals.len());
        interp.check_collection_size(new_len)?;
        a.borrow_mut().elems.extend(vals);
    }
    Ok(recv)
}
fn a_plus(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let mut e = elems(interp, &recv)?;
    let other = arr(interp, &arg(&args, 0))?;
    let more = other.borrow().elems.clone();
    interp.check_collection_size(e.len().saturating_add(more.len()))?;
    e.extend(more);
    Ok(Value::array(e))
}
fn a_minus(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let other = arr(interp, &arg(&args, 0))?;
    let rhs = other.borrow().elems.clone();
    let mut out = Vec::new();
    for v in e {
        let mut found = false;
        for r in &rhs {
            if interp.eql(&v, r)? {
                found = true;
                break;
            }
        }
        if !found {
            out.push(v);
        }
    }
    Ok(Value::array(out))
}
fn a_times(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    match arg(&args, 0) {
        Value::Str(_) => a_join(interp, recv.clone(), vec![arg(&args, 0)], None),
        _ => {
            let n = int(interp, &args, 0)?;
            if n < 0 {
                return Err(interp.argument_error("negative argument"));
            }
            let n = n as usize;
            if n == 0 || e.is_empty() {
                return Ok(Value::array(Vec::new()));
            }
            interp.check_collection_size(e.len().saturating_mul(n))?;
            let mut out = Vec::with_capacity(e.len() * n);
            for _ in 0..n {
                out.extend_from_slice(&e);
            }
            Ok(Value::array(out))
        }
    }
}
fn a_intersection(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let other = arr(interp, &arg(&args, 0))?;
    let rhs = other.borrow().elems.clone();
    let mut out = Vec::new();
    for v in e {
        let mut in_rhs = false;
        for r in &rhs {
            if interp.eql(&v, r)? {
                in_rhs = true;
                break;
            }
        }
        if in_rhs {
            let mut dup = false;
            for o in &out {
                if interp.eql(o, &v)? {
                    dup = true;
                    break;
                }
            }
            if !dup {
                out.push(v);
            }
        }
    }
    Ok(Value::array(out))
}
fn a_union(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mut out = elems(interp, &recv)?;
    for a in &args {
        let other = arr(interp, a)?;
        let other_elems = other.borrow().elems.clone();
        for v in other_elems {
            let mut dup = false;
            for o in &out {
                if interp.eql(o, &v)? {
                    dup = true;
                    break;
                }
            }
            if !dup {
                out.push(v);
            }
        }
    }
    Ok(Value::array(out))
}

fn flatten_into(
    interp: &mut Interp,
    v: &Value,
    depth: i64,
    seen: &mut Vec<usize>,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if depth == 0 {
        out.push(v.clone());
        return Ok(());
    }
    match v {
        Value::Array(a) => {
            let ptr = Rc::as_ptr(a) as usize;
            if seen.contains(&ptr) {
                return Err(interp.argument_error("tried to flatten recursive array"));
            }
            seen.push(ptr);
            let elems = a.borrow().elems.clone();
            for e in elems {
                flatten_into(interp, &e, depth - 1, seen, out)?;
            }
            seen.pop();
            Ok(())
        }
        other => {
            out.push(other.clone());
            Ok(())
        }
    }
}
fn flatten_all(interp: &mut Interp, e: Vec<Value>, depth: i64) -> Result<Vec<Value>, Flow> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for v in e {
        flatten_into(interp, &v, depth, &mut seen, &mut out)?;
    }
    Ok(out)
}
fn a_flatten(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let depth = opt_int(interp, &args, 0, -1)?;
    let depth = if depth < 0 { i64::MAX / 2 } else { depth };
    Ok(Value::array(flatten_all(interp, e, depth)?))
}
fn a_flatten_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let e = elems(interp, &recv)?;
    let depth = opt_int(interp, &args, 0, -1)?;
    let depth = if depth < 0 { i64::MAX / 2 } else { depth };
    let flat = flatten_all(interp, e.clone(), depth)?;
    if flat.len() == e.len() {
        let mut same = true;
        for (a, b) in e.iter().zip(flat.iter()) {
            if !interp.eq(a, b)? {
                same = false;
                break;
            }
        }
        if same {
            return Ok(Value::Nil);
        }
    }
    arr(interp, &recv)?.borrow_mut().elems = flat;
    Ok(recv)
}
fn a_compact(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    Ok(Value::array(
        e.into_iter().filter(|v| !v.is_nil()).collect(),
    ))
}
fn a_compact_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let e = elems(interp, &recv)?;
    let new: Vec<Value> = e.iter().filter(|v| !v.is_nil()).cloned().collect();
    if new.len() == e.len() {
        return Ok(Value::Nil);
    }
    arr(interp, &recv)?.borrow_mut().elems = new;
    Ok(recv)
}
fn a_uniq(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    array_uniq(interp, recv, b)
}
fn a_uniq_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let old = elems(interp, &recv)?;
    let new_val = a_uniq(interp, recv.clone(), Vec::new(), b)?;
    let new = match &new_val {
        Value::Array(a) => a.borrow().elems.clone(),
        _ => Vec::new(),
    };
    if new.len() == old.len() {
        return Ok(Value::Nil);
    }
    arr(interp, &recv)?.borrow_mut().elems = new;
    Ok(recv)
}
fn a_include(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let needle = arg(&args, 0);
    for v in e {
        if interp.eq(&v, &needle)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}
fn a_delete(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let needle = arg(&args, 0);
    let mut removed: Option<Value> = None;
    let mut keep = Vec::new();
    let snapshot = a.borrow().elems.clone();
    for v in snapshot.iter() {
        if interp.eq(v, &needle)? {
            if removed.is_none() {
                removed = Some(v.clone());
            }
        } else {
            keep.push(v.clone());
        }
    }
    // A comparison may have modified the array while it was being walked. The
    // counts no longer line up, so refuse rather than write back a stale view.
    if a.borrow().elems.len() != snapshot.len() {
        return Err(interp.raise_exc("RuntimeError", "can't modify array during iteration"));
    }
    a.borrow_mut().elems = keep;
    if let Some(v) = removed {
        Ok(v)
    } else if let Some(p) = b {
        // mruby yields the value that was looked for to the block.
        interp.invoke_block(&p, vec![needle])
    } else {
        Ok(Value::Nil)
    }
}
fn a_delete_at(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let i = coerce_index(interp, &arg(&args, 0))?;
    let len = a.borrow().elems.len();
    match norm_index(len, i) {
        Some(x) => Ok(a.borrow_mut().elems.remove(x)),
        None => Ok(Value::Nil),
    }
}
fn a_delete_if(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let a = arr(interp, &recv)?;
    let old = a.borrow().elems.clone();
    let mut keep = Vec::new();
    for v in old {
        if !interp.invoke_block(&p, vec![v.clone()])?.truthy() {
            keep.push(v);
        }
    }
    a.borrow_mut().elems = keep;
    Ok(recv)
}
fn a_reject_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let a = arr(interp, &recv)?;
    let old = a.borrow().elems.clone();
    let mut keep = Vec::new();
    let mut changed = false;
    for v in old {
        if interp.invoke_block(&p, vec![v.clone()])?.truthy() {
            changed = true;
        } else {
            keep.push(v);
        }
    }
    if !changed {
        return Ok(Value::Nil);
    }
    a.borrow_mut().elems = keep;
    Ok(recv)
}
fn a_select_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let a = arr(interp, &recv)?;
    let old = a.borrow().elems.clone();
    let mut keep = Vec::new();
    for v in old {
        if interp.invoke_block(&p, vec![v.clone()])?.truthy() {
            keep.push(v);
        }
    }
    let changed = keep.len() != a.borrow().elems.len();
    a.borrow_mut().elems = keep;
    Ok(if changed { recv } else { Value::Nil })
}
fn a_keep_if(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let a = arr(interp, &recv)?;
    let old = a.borrow().elems.clone();
    let mut keep = Vec::new();
    for v in old {
        if interp.invoke_block(&p, vec![v.clone()])?.truthy() {
            keep.push(v);
        }
    }
    a.borrow_mut().elems = keep;
    Ok(recv)
}
fn a_each(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
    let p = match b {
        Some(p) => p,
        None => return Ok(Value::array(e)),
    };
    for v in e {
        match interp.invoke_block(&p, vec![v]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn a_each_index(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let n = arr(interp, &recv)?.borrow().elems.len();
    for i in 0..n {
        match interp.invoke_block(&p, vec![Value::Int(i as i64)]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn a_map_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let p = need_block(interp, &b)?;
    let e = elems(interp, &recv)?;
    let mut out = Vec::with_capacity(e.len());
    for v in e {
        match interp.invoke_block(&p, vec![v]) {
            Ok(x) => out.push(x),
            Err(Flow::Next(x)) => out.push(x),
            Err(Flow::Break(x)) => return Ok(x),
            Err(e) => return Err(e),
        }
    }
    arr(interp, &recv)?.borrow_mut().elems = out;
    Ok(recv)
}

fn a_slice_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let got = a_index(interp, recv.clone(), args.clone(), None)?;
    if got.is_nil() {
        return Ok(Value::Nil);
    }
    let a = arr(interp, &recv)?;
    let len = a.borrow().elems.len();
    let (s, e) = match args.first() {
        Some(Value::Int(_)) => {
            let i = int(interp, &args, 0)?;
            let idx = match norm_index(len, i) {
                Some(x) => x,
                None => return Ok(Value::Nil),
            };
            if args.len() > 1 {
                let n = int(interp, &args, 1)?;
                if n < 0 {
                    return Ok(Value::Nil);
                }
                (idx, (idx + n as usize).min(len))
            } else {
                (idx, idx + 1)
            }
        }
        Some(Value::Range(r)) => range_bounds(interp, len, r)?,
        _ => return Ok(Value::Nil),
    };
    a.borrow_mut().elems.drain(s..e);
    Ok(got)
}

fn rotate_vec(e: &mut Vec<Value>, n: i64) {
    if e.is_empty() {
        return;
    }
    let len = e.len() as i64;
    let k = ((n % len) + len) % len;
    e.rotate_left(k as usize);
}
fn a_rotate(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mut e = elems(interp, &recv)?;
    let n = opt_int(interp, &args, 0, 1)?;
    rotate_vec(&mut e, n);
    Ok(Value::array(e))
}
fn a_rotate_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let n = opt_int(interp, &args, 0, 1)?;
    let a = arr(interp, &recv)?;
    rotate_vec(&mut a.borrow_mut().elems, n);
    Ok(recv)
}

fn a_assoc(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let needle = arg(&args, 0);
    for v in e {
        if let Value::Array(inner) = &v {
            let first = inner.borrow().elems.first().cloned();
            if let Some(first) = first
                && interp.eq(&first, &needle)?
            {
                return Ok(v);
            }
        }
    }
    Ok(Value::Nil)
}
fn a_rassoc(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let needle = arg(&args, 0);
    for v in e {
        if let Value::Array(inner) = &v {
            let second = inner.borrow().elems.get(1).cloned();
            if let Some(second) = second
                && interp.eq(&second, &needle)?
            {
                return Ok(v);
            }
        }
    }
    Ok(Value::Nil)
}
fn a_to_h(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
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
    for v in e {
        match v {
            Value::Array(pair) => {
                let p = pair.borrow().elems.clone();
                if p.len() != 2 {
                    return Err(interp.argument_error("wrong element type"));
                }
                interp.hash_set(&h, p[0].clone(), p[1].clone())?;
            }
            _ => return Err(interp.type_error("wrong element type")),
        }
    }
    Ok(Value::Hash(h))
}
fn a_dig(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let mut cur = recv;
    for a in args {
        match &cur {
            Value::Array(arr) => {
                let i = interp.expect_int(&a)?;
                let e = arr.borrow().elems.clone();
                cur = match norm_index(e.len(), i) {
                    Some(x) => e[x].clone(),
                    None => return Ok(Value::Nil),
                };
            }
            Value::Hash(h) => {
                cur = match interp.hash_get(h, &a)? {
                    Some(v) => v,
                    None => return Ok(Value::Nil),
                };
            }
            _ => return Err(interp.type_error("no dig method")),
        }
    }
    Ok(cur)
}
fn a_inspect(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(interp.inspect_value(&recv)?))
}
fn a_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    // Only arrays compare structurally. Dispatching `interp.eq` for other
    // types would re-enter `Array#==` and recurse forever.
    if matches!((&recv, &other), (Value::Array(_), Value::Array(_))) {
        Ok(Value::Bool(interp.eq(&recv, &other)?))
    } else {
        Ok(Value::Bool(false))
    }
}
fn a_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    match (&recv, &other) {
        (Value::Array(_), Value::Array(_)) => Ok(Value::Bool(interp.eql(&recv, &other)?)),
        _ => Ok(Value::Bool(false)),
    }
}
fn a_hash(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = interp.inspect_value(&recv)?;
    let mut h: u64 = 7;
    for b in s.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u64);
    }
    Ok(Value::Int((h & 0x3fff_ffff) as i64))
}

fn a_fill(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    check_writable(interp, &recv)?;
    let mut e = elems(interp, &recv)?;
    let len = e.len();

    let range_bounds_fill = |r: &crate::value::RangeObj| -> (i64, i64) {
        let b = match &r.begin {
            Value::Nil => 0,
            Value::Int(i) => *i,
            _ => 0,
        };
        let start = if b < 0 { len as i64 + b } else { b };
        let endv = match &r.end {
            Value::Nil => len as i64 - 1,
            Value::Int(i) => *i,
            _ => len as i64 - 1,
        };
        let end = if endv < 0 { len as i64 + endv } else { endv };
        let count = if r.end.is_nil() {
            0
        } else if end < start {
            0
        } else {
            end - start + if r.exclude_end { 0 } else { 1 }
        };
        (start, count)
    };

    let (value, start, count) = if b.is_some() {
        match args.first() {
            None => (None, 0i64, len as i64),
            Some(Value::Range(r)) => {
                let (s, c) = range_bounds_fill(r);
                (None, s, c)
            }
            Some(Value::Int(_)) => {
                let s = int(interp, &args, 0)?;
                let start = if s < 0 { (len as i64 + s).max(0) } else { s };
                let count = match args.get(1) {
                    Some(_) => int(interp, &args, 1)?.max(0),
                    None => len as i64 - start,
                };
                (None, start, count)
            }
            _ => return Err(interp.type_error("bad fill argument")),
        }
    } else {
        let value = arg(&args, 0);
        match args.get(1) {
            None => (Some(value), 0i64, len as i64),
            Some(Value::Range(r)) => {
                let (s, c) = range_bounds_fill(r);
                (Some(value), s, c)
            }
            Some(_) => {
                let s = int(interp, &args, 1)?;
                let start = if s < 0 { (len as i64 + s).max(0) } else { s };
                let count = match args.get(2) {
                    Some(_) => int(interp, &args, 2)?.max(0),
                    None => len as i64 - start,
                };
                (Some(value), start, count)
            }
        }
    };

    if start < 0 {
        return Err(interp.raise_exc("RangeError", "out of range"));
    }
    let start = start as usize;
    let count = count.max(0) as usize;
    let target_len = if count > 0 {
        start.saturating_add(count)
    } else if start > e.len() {
        start
    } else {
        e.len()
    };
    interp.check_collection_size(target_len)?;
    while e.len() < target_len {
        e.push(Value::Nil);
    }
    for i in start..start.saturating_add(count).min(e.len()) {
        e[i] = match &b {
            Some(p) => interp.invoke_block(p, vec![Value::Int(i as i64)])?,
            None => value.clone().unwrap_or(Value::Nil),
        };
    }
    arr(interp, &recv)?.borrow_mut().elems = e;
    Ok(recv)
}

fn product_rec(
    interp: &mut Interp,
    pools: &[Vec<Value>],
    depth: usize,
    current: &mut Vec<Value>,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if depth == pools.len() {
        out.push(Value::array(current.clone()));
        return Ok(());
    }
    for v in &pools[depth] {
        current.push(v.clone());
        product_rec(interp, pools, depth + 1, current, out)?;
        current.pop();
    }
    Ok(())
}

fn a_product(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mut pools = vec![elems(interp, &recv)?];
    for a in &args {
        pools.push(elems(interp, a)?);
    }
    if pools.iter().any(|p| p.is_empty()) {
        return Ok(Value::array(Vec::new()));
    }
    let mut out = Vec::new();
    let mut cur = Vec::new();
    product_rec(interp, &pools, 0, &mut cur, &mut out)?;
    if let Some(p) = &b {
        for row in &out {
            let vals = match row {
                Value::Array(a) => a.borrow().elems.clone(),
                _ => Vec::new(),
            };
            interp.invoke_block(p, vals)?;
        }
        Ok(recv)
    } else {
        Ok(Value::array(out))
    }
}

fn a_transpose(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let e = elems(interp, &recv)?;
    if e.is_empty() {
        return Ok(Value::array(Vec::new()));
    }
    let mut rows = Vec::new();
    let mut width = None;
    for v in &e {
        match v {
            Value::Array(a) => {
                let r = a.borrow().elems.clone();
                if let Some(w) = width {
                    if r.len() != w {
                        return Err(interp.raise_exc("IndexError", "element size differs"));
                    }
                } else {
                    width = Some(r.len());
                }
                rows.push(r);
            }
            _ => return Err(interp.type_error("no implicit conversion into Array")),
        }
    }
    let width = width.unwrap_or(0);
    let mut out = Vec::new();
    for c in 0..width {
        let mut col = Vec::new();
        for r in &rows {
            col.push(r[c].clone());
        }
        out.push(Value::array(col));
    }
    Ok(Value::array(out))
}

fn combinations(
    interp: &mut Interp,
    pool: &[Value],
    n: usize,
    start: usize,
    cur: &mut Vec<Value>,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if cur.len() == n {
        out.push(Value::array(cur.clone()));
        return Ok(());
    }
    for i in start..pool.len() {
        cur.push(pool[i].clone());
        combinations(interp, pool, n, i + 1, cur, out)?;
        cur.pop();
    }
    Ok(())
}
fn permutations(
    interp: &mut Interp,
    pool: &[Value],
    cur: &mut Vec<Value>,
    used: &mut Vec<bool>,
    n: usize,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if cur.len() == n {
        out.push(Value::array(cur.clone()));
        return Ok(());
    }
    for i in 0..pool.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        cur.push(pool[i].clone());
        permutations(interp, pool, cur, used, n, out)?;
        cur.pop();
        used[i] = false;
    }
    Ok(())
}
fn repeated_permutations(
    interp: &mut Interp,
    pool: &[Value],
    cur: &mut Vec<Value>,
    n: usize,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if cur.len() == n {
        out.push(Value::array(cur.clone()));
        return Ok(());
    }
    for v in pool {
        cur.push(v.clone());
        repeated_permutations(interp, pool, cur, n, out)?;
        cur.pop();
    }
    Ok(())
}
fn repeated_combinations(
    interp: &mut Interp,
    pool: &[Value],
    n: usize,
    start: usize,
    cur: &mut Vec<Value>,
    out: &mut Vec<Value>,
) -> Result<(), Flow> {
    if cur.len() == n {
        out.push(Value::array(cur.clone()));
        return Ok(());
    }
    for i in start..pool.len() {
        cur.push(pool[i].clone());
        repeated_combinations(interp, pool, n, i, cur, out)?;
        cur.pop();
    }
    Ok(())
}

fn combos_result(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
    kind: &str,
) -> RtResult {
    let e = elems(interp, &recv)?;
    let n = match args.first() {
        Some(_) => int(interp, &args, 0)?,
        None => {
            return Err(interp.argument_error(format!("wrong number of arguments for {kind}")));
        }
    };
    if n < 0 {
        return Ok(Value::array(Vec::new()));
    }
    let n = n as usize;
    let mut out = Vec::new();
    match kind {
        "combination" => {
            let mut cur = Vec::new();
            combinations(interp, &e, n, 0, &mut cur, &mut out)?;
        }
        "permutation" => {
            if n > e.len() {
            } else {
                let mut cur = Vec::new();
                let mut used = vec![false; e.len()];
                permutations(interp, &e, &mut cur, &mut used, n, &mut out)?;
            }
        }
        "repeated_permutation" => {
            let mut cur = Vec::new();
            repeated_permutations(interp, &e, &mut cur, n, &mut out)?;
        }
        "repeated_combination" => {
            let mut cur = Vec::new();
            repeated_combinations(interp, &e, n, 0, &mut cur, &mut out)?;
        }
        _ => {}
    }
    if let Some(p) = &b {
        for row in out {
            let vals = match row {
                Value::Array(a) => a.borrow().elems.clone(),
                _ => Vec::new(),
            };
            match interp.invoke_block(p, vals) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(recv)
    } else {
        Ok(Value::array(out))
    }
}
fn a_combination(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    combos_result(interp, recv, args, b, "combination")
}
fn a_permutation(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    combos_result(interp, recv, args, b, "permutation")
}
fn a_repeated_permutation(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    combos_result(interp, recv, args, b, "repeated_permutation")
}
fn a_repeated_combination(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    combos_result(interp, recv, args, b, "repeated_combination")
}

fn a_bsearch(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    let e = elems(interp, &recv)?;
    let mut lo = 0usize;
    let mut hi = e.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let v = interp.invoke_block(&p, vec![e[mid].clone()])?;
        match v {
            Value::Bool(true) => hi = mid,
            Value::Bool(false) | Value::Nil => lo = mid + 1,
            Value::Int(n) => {
                if n == 0 {
                    return Ok(e[mid].clone());
                } else if n < 0 {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            Value::Float(f) => {
                if f == 0.0 {
                    return Ok(e[mid].clone());
                } else if f < 0.0 {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            _ => {
                return Err(
                    interp.type_error("invalid block result (must be numeric, true, false or nil)")
                );
            }
        }
    }
    Ok(Value::Nil)
}

fn a_cycle(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    let e = elems(interp, &recv)?;
    if e.is_empty() {
        return Ok(Value::Nil);
    }
    let n = match args.first() {
        None | Some(Value::Nil) => None,
        Some(_) => Some(int(interp, &args, 0)?),
    };
    let mut count = 0i64;
    loop {
        for v in &e {
            match interp.invoke_block(&p, vec![v.clone()]) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(err) => return Err(err),
            }
        }
        count += 1;
        if let Some(n) = n
            && count >= n
        {
            break;
        }
    }
    Ok(Value::Nil)
}

fn a_index_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.len() < 2 || args.len() > 3 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 2..3)",
            args.len()
        )));
    }
    check_writable(interp, &recv)?;
    let a = arr(interp, &recv)?;
    let value = arg(&args, args.len().saturating_sub(1));
    // Copy an Array value before borrowing the receiver mutably: assigning an
    // array to a slice of itself (`a[1, 0] = a`) would otherwise borrow the
    // same cell twice.
    let value_elems = match &value {
        Value::Array(v) => Some(v.borrow().elems.clone()),
        _ => None,
    };
    let mut e = a.borrow_mut();
    match args.first() {
        Some(Value::Int(_)) | Some(Value::Float(_)) => {
            let i = coerce_index(interp, &args[0])?;
            let idx = if i < 0 {
                let t = e.elems.len() as i64 + i;
                if t < 0 {
                    return Err(interp.raise_exc("IndexError", "index too small for array"));
                }
                t as usize
            } else {
                i as usize
            };
            if args.len() == 2 {
                interp.check_collection_size(idx.saturating_add(1))?;
                while e.elems.len() <= idx {
                    e.elems.push(Value::Nil);
                }
                e.elems[idx] = value.clone();
            } else {
                let n = coerce_index(interp, &args[1])?;
                if n < 0 {
                    return Err(interp.raise_exc("IndexError", "negative length"));
                }
                let vals = value_elems.clone().unwrap_or_else(|| vec![value.clone()]);
                let end = idx.saturating_add(n as usize).min(e.elems.len());
                let new_len = e.elems.len() - (end - idx) + vals.len();
                interp.check_collection_size(new_len)?;
                e.elems.splice(idx..end, vals);
            }
        }
        Some(Value::Range(r)) => {
            let len = e.elems.len();
            if let Value::Int(ev) = &r.end
                && *ev < 0
                && (len as i64).saturating_add(*ev) < 0
            {
                return Err(interp.raise_exc("IndexError", "index too small for array"));
            }
            let (s, en) = range_bounds(interp, len, r)?;
            let vals = value_elems.clone().unwrap_or_else(|| vec![value.clone()]);
            let new_len = len - (en - s) + vals.len();
            interp.check_collection_size(new_len)?;
            e.elems.splice(s..en, vals);
        }
        _ => {
            return Err(interp.type_error(format!(
                "no implicit conversion of {} into Integer",
                interp.describe(&arg(&args, 0))
            )));
        }
    }
    Ok(value)
}

// Small re-export used by Array#uniq; implemented in object.rs to keep the
// enumeration logic in one place.
pub(crate) fn array_uniq(interp: &mut Interp, recv: Value, b: Option<Rc<ProcObj>>) -> RtResult {
    let e = elems(interp, &recv)?;
    let mut out = Vec::new();
    let mut keys = Vec::new();
    for v in e {
        let key = match &b {
            Some(p) => interp.invoke_block(p, vec![v.clone()])?,
            None => v.clone(),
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
            out.push(v);
        }
    }
    Ok(Value::array(out))
}
