//! Range methods.

use std::rc::Rc;

use super::{arg, defs, int, opt_int};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ProcObj, RangeObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Range",
        &[
            ("begin", r_begin),
            ("first", r_first),
            ("end", r_end),
            ("last", r_last),
            ("exclude_end?", r_exclude_end),
            ("each", r_each),
            ("to_a", r_to_a),
            ("entries", r_to_a),
            ("include?", r_include),
            ("member?", r_include),
            ("cover?", r_include),
            ("===", r_include),
            ("size", r_size),
            ("count", r_size),
            ("step", r_step),
            ("inspect", r_inspect),
            ("to_s", r_to_s),
            ("==", r_eq),
            ("eql?", r_eql),
            ("hash", r_hash),
            ("min", r_min),
            ("max", r_max),
            ("initialize", r_initialize_error),
        ],
    );
}

fn r_initialize_error(
    interp: &mut Interp,
    _recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Err(interp.raise_exc("NameError", "undefined method `initialize'"))
}

fn range(interp: &mut Interp, v: &Value) -> Result<Rc<RangeObj>, Flow> {
    match v {
        Value::Range(r) => Ok(r.clone()),
        _ => Err(interp.type_error("expected Range")),
    }
}

fn r_begin(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(range(interp, &recv)?.begin.clone())
}
fn r_end(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(range(interp, &recv)?.end.clone())
}
fn r_exclude_end(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(match &recv {
        Value::Range(r) => r.exclude_end,
        _ => false,
    }))
}
fn r_first(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let r = range(interp, &recv)?;
    if args.is_empty() {
        return Ok(r.begin.clone());
    }
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    let e = interp.range_entries(&r)?;
    Ok(Value::array(e.into_iter().take(n as usize).collect()))
}
fn r_last(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    if args.is_empty() {
        return Ok(r.end.clone());
    }
    let n = int(interp, &args, 0)?;
    if n < 0 {
        return Err(interp.argument_error("negative array size"));
    }
    let e = interp.range_entries(&r)?;
    let start = e.len().saturating_sub(n as usize);
    Ok(Value::array(e[start..].to_vec()))
}
fn r_each(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    let p = match b {
        Some(p) => p,
        None => {
            return Ok(Value::array(interp.range_entries(&r)?));
        }
    };
    let call = |interp: &mut Interp, v: Value| -> Result<bool, Flow> {
        match interp.invoke_block(&p, vec![v]) {
            Ok(_) | Err(Flow::Next(_)) => Ok(true),
            Err(Flow::Break(_)) => Ok(false),
            Err(e) => Err(e),
        }
    };
    match (&r.begin, &r.end) {
        (Value::Int(a), Value::Int(_) | Value::Float(_) | Value::Nil) => {
            let mut i = *a;
            loop {
                match &r.end {
                    Value::Nil => {}
                    Value::Int(end) => {
                        if (r.exclude_end && i >= *end) || (!r.exclude_end && i > *end) {
                            break;
                        }
                    }
                    Value::Float(f) => {
                        let fi = i as f64;
                        if (r.exclude_end && fi >= *f) || (!r.exclude_end && fi > *f) {
                            break;
                        }
                    }
                    _ => return Err(interp.type_error("can't iterate range")),
                }
                if !call(interp, Value::Int(i))? {
                    return Ok(recv);
                }
                i = match i.checked_add(1) {
                    Some(x) => x,
                    None => break,
                };
            }
            Ok(recv)
        }
        (Value::Str(_), Value::Str(_) | Value::Nil) => {
            let mut cur = r.begin.clone();
            loop {
                if !r.end.is_nil() {
                    if !r.exclude_end && interp.eq(&cur, &r.end)? {
                        call(interp, cur.clone())?;
                        break;
                    }
                    if interp
                        .send(cur.clone(), ">", vec![r.end.clone()], None)?
                        .truthy()
                    {
                        break;
                    }
                    if r.exclude_end && interp.eq(&cur, &r.end)? {
                        break;
                    }
                }
                if !call(interp, cur.clone())? {
                    return Ok(recv);
                }
                cur = interp.send(cur, "succ", Vec::new(), None)?;
            }
            Ok(recv)
        }
        _ => Err(interp.type_error("can't iterate range")),
    }
}
fn r_to_a(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    Ok(Value::array(interp.range_entries(&r)?))
}
fn r_include(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let r = range(interp, &recv)?;
    let v = arg(&args, 0);
    if !r.begin.is_nil() {
        let c = interp.send(v.clone(), "<=>", vec![r.begin.clone()], None)?;
        if c.is_nil() {
            return Ok(Value::Bool(false));
        }
        let cmp = super::ordering_of(interp, &c)?;
        if cmp == std::cmp::Ordering::Less {
            return Ok(Value::Bool(false));
        }
    }
    if !r.end.is_nil() {
        let c = interp.send(v.clone(), "<=>", vec![r.end.clone()], None)?;
        if c.is_nil() {
            return Ok(Value::Bool(false));
        }
        let cmp = super::ordering_of(interp, &c)?;
        if r.exclude_end {
            if cmp != std::cmp::Ordering::Less {
                return Ok(Value::Bool(false));
            }
        } else if cmp == std::cmp::Ordering::Greater {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}
fn r_size(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    match (&r.begin, &r.end) {
        (Value::Int(a), Value::Int(b)) => {
            let n = if r.exclude_end { b - a } else { b - a + 1 };
            Ok(Value::Int(n.max(0)))
        }
        _ => Ok(Value::Nil),
    }
}
fn r_step(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    let step = opt_int(interp, &args, 0, 1)?;
    if step <= 0 {
        return Err(interp.argument_error("step can't be <= 0"));
    }
    let entries = interp.range_entries(&r)?;
    let picked: Vec<Value> = entries.into_iter().step_by(step as usize).collect();
    if let Some(p) = &b {
        for v in picked {
            match interp.invoke_block(p, vec![v]) {
                Ok(_) | Err(Flow::Next(_)) => {}
                Err(Flow::Break(v)) => return Ok(v),
                Err(e) => return Err(e),
            }
        }
        Ok(recv)
    } else {
        Ok(Value::array(picked))
    }
}
fn r_inspect(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(interp.inspect_value(&recv)?))
}
fn r_to_s(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    let begin = if r.begin.is_nil() {
        String::new()
    } else {
        interp.to_s_value(&r.begin)?
    };
    let end = if r.end.is_nil() {
        String::new()
    } else {
        interp.to_s_value(&r.end)?
    };
    Ok(Value::string(format!(
        "{begin}{}{end}",
        if r.exclude_end { "..." } else { ".." }
    )))
}
fn r_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    match (&recv, &other) {
        (Value::Range(a), Value::Range(b)) => Ok(Value::Bool(
            a.exclude_end == b.exclude_end
                && interp.eql(&a.begin, &b.begin)?
                && interp.eql(&a.end, &b.end)?,
        )),
        _ => Ok(Value::Bool(false)),
    }
}
fn r_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    if matches!((&recv, &other), (Value::Range(_), Value::Range(_))) {
        Ok(Value::Bool(interp.eq(&recv, &other)?))
    } else {
        Ok(Value::Bool(false))
    }
}
fn r_hash(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = interp.inspect_value(&recv)?;
    let mut h: u64 = 13;
    for b in s.bytes() {
        h = h.wrapping_mul(41).wrapping_add(b as u64);
    }
    Ok(Value::Int((h & 0x3fff_ffff) as i64))
}
fn r_min(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    match &r.begin {
        Value::Nil => Ok(Value::Nil),
        v => {
            let _ = v;
            Ok(r.begin.clone())
        }
    }
}
fn r_max(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let r = range(interp, &recv)?;
    match &r.end {
        Value::Nil => Ok(Value::Nil),
        Value::Int(i) if r.exclude_end => Ok(Value::Int(i - 1)),
        v => Ok(v.clone()),
    }
}
