//! Builtin methods for the core classes.
//!
//! The implementation is deliberately small but wide: it mirrors the parts of
//! Ruby exercised by mruby's core test suite, with native Rust methods for the
//! performance- and semantics-sensitive primitives.

mod array;
mod enumerator;
mod exception;
mod hash;
mod math;
mod numeric;
pub(crate) mod object;
mod proc;
mod range;
#[cfg(feature = "regexp")]
pub(crate) mod regexp;
pub(crate) mod string;
mod structs;
mod test;
mod time;

use std::cmp::Ordering;
use std::rc::Rc;

use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{NativeFn, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    object::install(rt);
    numeric::install(rt);
    string::install(rt);
    structs::install(rt);
    time::install(rt);
    array::install(rt);
    enumerator::install(rt);
    hash::install(rt);
    math::install(rt);
    range::install(rt);
    proc::install(rt);
    exception::install(rt);
    test::install(rt);
    #[cfg(feature = "regexp")]
    regexp::install(rt);
}

pub fn def(rt: &mut Runtime, class: &str, name: &str, f: NativeFn) {
    rt.define_native(class, name, f);
}

pub fn defs(rt: &mut Runtime, class: &str, methods: &[(&str, NativeFn)]) {
    for (name, f) in methods {
        rt.define_native(class, name, *f);
    }
}

pub fn def_module(rt: &mut Runtime, module: &str, methods: &[(&str, NativeFn)]) {
    defs(rt, module, methods);
}

pub fn arg(args: &[Value], i: usize) -> Value {
    args.get(i).cloned().unwrap_or(Value::Nil)
}

pub fn int(interp: &mut Interp, args: &[Value], i: usize) -> Result<i64, Flow> {
    interp.expect_int(&arg(args, i))
}

pub fn opt_int(interp: &mut Interp, args: &[Value], i: usize, default: i64) -> Result<i64, Flow> {
    match args.get(i) {
        None | Some(Value::Nil) => Ok(default),
        Some(v) => interp.expect_int(v),
    }
}

pub fn string_arg(interp: &mut Interp, args: &[Value], i: usize) -> Result<String, Flow> {
    match args.get(i) {
        Some(Value::Str(s)) => Ok(s.borrow().s.clone()),
        Some(Value::Symbol(s)) => Ok(s.to_string()),
        Some(_) => interp.expect_str(&arg(args, i)),
        None => Err(interp.argument_error("missing argument")),
    }
}

pub fn need_block(interp: &mut Interp, b: &Option<Rc<ProcObj>>) -> Result<Rc<ProcObj>, Flow> {
    match b {
        Some(p) => Ok(p.clone()),
        None => Err(interp.raise_exc("LocalJumpError", "no block given")),
    }
}

pub fn call_block(interp: &mut Interp, b: &Option<Rc<ProcObj>>, args: Vec<Value>) -> RtResult {
    let p = need_block(interp, b)?;
    interp.invoke_block(&p, args)
}

pub fn each_entries(interp: &mut Interp, recv: &Value) -> Result<Vec<Value>, Flow> {
    interp.each_entries(recv)
}

/// Map over an enumerable, handling `break`/`next` like Ruby.
pub fn enum_map(interp: &mut Interp, recv: &Value, block: &Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, block)?;
    let entries = each_entries(interp, recv)?;
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        match interp.invoke_block(&p, vec![e]) {
            Ok(v) => out.push(v),
            Err(Flow::Next(v)) => out.push(v),
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(Value::array(out))
}

pub fn enum_select(
    interp: &mut Interp,
    recv: &Value,
    block: &Option<Rc<ProcObj>>,
    keep_when: bool,
) -> RtResult {
    let p = need_block(interp, block)?;
    let entries = each_entries(interp, recv)?;
    let mut out = Vec::new();
    for e in entries {
        let matched = match interp.invoke_block(&p, vec![e.clone()]) {
            Ok(v) => v.truthy(),
            Err(Flow::Next(_)) => false,
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        };
        if matched == keep_when {
            out.push(e);
        }
    }
    Ok(Value::array(out))
}

pub fn enum_find(interp: &mut Interp, recv: &Value, block: &Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, block)?;
    let entries = each_entries(interp, recv)?;
    for e in entries {
        match interp.invoke_block(&p, vec![e.clone()]) {
            Ok(v) => {
                if v.truthy() {
                    return Ok(e);
                }
            }
            Err(Flow::Next(v)) => {
                if v.truthy() {
                    return Ok(e);
                }
            }
            Err(Flow::Break(v)) => return Ok(v),
            Err(err) => return Err(err),
        }
    }
    Ok(Value::Nil)
}

pub fn compare(
    interp: &mut Interp,
    a: &Value,
    b: &Value,
    block: &Option<Rc<ProcObj>>,
) -> Result<Ordering, Flow> {
    match block {
        Some(p) => {
            let v = interp.invoke_block(p, vec![a.clone(), b.clone()])?;
            ordering_of_block(interp, a, b, &v)
        }
        None => {
            let v = interp.send(a.clone(), "<=>", vec![b.clone()], None)?;
            ordering_of(interp, &v)
        }
    }
}

/// Read a sort block's answer as an ordering.
///
/// The block may answer with any object that can say `> 0` or `< 0`; an
/// Integer or Float is just the common case. A `nil` answer carries no order
/// at all and raises, and a NaN compares as a tie because it is neither
/// greater nor less than anything.
pub fn ordering_of_block(
    interp: &mut Interp,
    a: &Value,
    b: &Value,
    v: &Value,
) -> Result<Ordering, Flow> {
    match v {
        Value::Int(i) => Ok(i.cmp(&0)),
        Value::Float(f) => Ok(if *f < 0.0 {
            Ordering::Less
        } else if *f > 0.0 {
            Ordering::Greater
        } else {
            Ordering::Equal
        }),
        Value::Nil => Err(interp.argument_error(format!(
            "comparison of {} with {} failed",
            a.type_name(),
            b.type_name()
        ))),
        other => {
            if interp
                .send(other.clone(), ">", vec![Value::Int(0)], None)?
                .truthy()
            {
                Ok(Ordering::Greater)
            } else if interp
                .send(other.clone(), "<", vec![Value::Int(0)], None)?
                .truthy()
            {
                Ok(Ordering::Less)
            } else {
                Ok(Ordering::Equal)
            }
        }
    }
}

pub fn ordering_of(interp: &mut Interp, v: &Value) -> Result<Ordering, Flow> {
    match v {
        Value::Int(i) => Ok(i.cmp(&0)),
        Value::Float(f) => {
            if *f < 0.0 {
                Ok(Ordering::Less)
            } else if *f > 0.0 {
                Ok(Ordering::Greater)
            } else if *f == 0.0 {
                Ok(Ordering::Equal)
            } else {
                Err(interp.argument_error("comparison of Float with NaN failed"))
            }
        }
        Value::Nil => Err(interp.argument_error("comparison failed")),
        other => {
            let n = interp.expect_int(other)?;
            Ok(n.cmp(&0))
        }
    }
}

pub fn sort_values(
    interp: &mut Interp,
    values: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> Result<Vec<Value>, Flow> {
    // Stable merge sort so comparisons can call back into Ruby.
    fn merge_sort(
        interp: &mut Interp,
        mut v: Vec<Value>,
        block: &Option<Rc<ProcObj>>,
    ) -> Result<Vec<Value>, Flow> {
        if v.len() <= 1 {
            return Ok(v);
        }
        let right = v.split_off(v.len() / 2);
        let left = merge_sort(interp, v, block)?;
        let right = merge_sort(interp, right, block)?;
        let mut out = Vec::with_capacity(left.len() + right.len());
        let mut i = 0;
        let mut j = 0;
        while i < left.len() && j < right.len() {
            if compare(interp, &left[i], &right[j], block)? == Ordering::Greater {
                out.push(right[j].clone());
                j += 1;
            } else {
                out.push(left[i].clone());
                i += 1;
            }
        }
        out.extend_from_slice(&left[i..]);
        out.extend_from_slice(&right[j..]);
        Ok(out)
    }
    merge_sort(interp, values, &block)
}

pub fn freeze_value(interp: &mut Interp, v: &Value) -> RtResult {
    match v {
        Value::Str(s) => s.borrow_mut().frozen = true,
        Value::Array(a) => a.borrow_mut().frozen = true,
        Value::Hash(h) => h.borrow_mut().frozen = true,
        Value::Obj(o) => o.borrow_mut().frozen = true,
        Value::Ex(e) => e.borrow_mut().frozen = true,
        Value::Class(_) => {}
        Value::Nil
        | Value::Bool(_)
        | Value::Int(_)
        | Value::Float(_)
        | Value::Symbol(_)
        | Value::Range(_)
        | Value::Proc(_) => {}
    }
    if let Value::Class(c) = v {
        c.borrow_mut().frozen = true;
    }
    let _ = interp;
    Ok(v.clone())
}

pub fn is_frozen(v: &Value) -> bool {
    match v {
        Value::Str(s) => s.borrow().frozen,
        Value::Array(a) => a.borrow().frozen,
        Value::Hash(h) => h.borrow().frozen,
        Value::Obj(o) => o.borrow().frozen,
        Value::Ex(e) => e.borrow().frozen,
        Value::Class(c) => c.borrow().frozen,
        Value::Nil | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Symbol(_) => true,
        _ => false,
    }
}

pub fn check_writable(interp: &mut Interp, v: &Value) -> Result<(), Flow> {
    if is_frozen(v)
        && !matches!(
            v,
            Value::Nil | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Symbol(_)
        )
    {
        return Err(interp.raise_exc(
            "FrozenError",
            format!(
                "can't modify frozen {}: {}",
                v.type_name(),
                interp.describe(v)
            ),
        ));
    }
    Ok(())
}

pub fn string_value(s: impl Into<String>) -> Value {
    Value::string(s)
}
