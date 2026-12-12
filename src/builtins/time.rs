//! A minimal `Time`: a UTC instant stored as seconds since the Unix epoch.
//!
//! This covers the operations most useful to embedded scripts (`now`, `at`,
//! arithmetic, comparison, and the calendar accessors). It is not a full
//! `Time`/`Date` implementation and has no timezone database.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{arg, defs};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{Method, ObjObj, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    let t = rt.add_class("Time", Some("Object"));
    rt.object_class
        .borrow_mut()
        .constants
        .insert("Time".to_string(), Value::Class(t.clone()));
    {
        let mut tb = t.borrow_mut();
        tb.singleton_methods
            .insert("now".to_string(), Method::Native(t_now));
        tb.singleton_methods
            .insert("at".to_string(), Method::Native(t_at));
        tb.singleton_methods
            .insert("utc".to_string(), Method::Native(t_at));
        tb.singleton_methods
            .insert("gm".to_string(), Method::Native(t_at));
    }
    defs(
        rt,
        "Time",
        &[
            ("to_f", t_to_f),
            ("to_i", t_to_i),
            ("to_s", t_to_s),
            ("inspect", t_to_s),
            ("+", t_add),
            ("-", t_sub),
            ("<=>", t_cmp),
            ("==", t_eq),
            ("<", t_lt),
            ("<=", t_le),
            (">", t_gt),
            (">=", t_ge),
            ("year", t_year),
            ("month", t_month),
            ("mon", t_month),
            ("day", t_day),
            ("mday", t_day),
            ("hour", t_hour),
            ("min", t_min),
            ("sec", t_sec),
            ("wday", t_wday),
            ("yday", t_yday),
            ("utc?", t_utc_p),
            ("gmt?", t_utc_p),
            ("utc", t_self),
            ("gmtime", t_self),
            ("localtime", t_self),
            ("getutc", t_self),
        ],
    );
}

fn make(interp: &mut Interp, secs: f64) -> RtResult {
    let class = interp.rt.borrow().class("Time");
    let mut ivars = HashMap::new();
    ivars.insert("@epoch".to_string(), Value::Float(secs));
    Ok(Value::Obj(Rc::new(RefCell::new(ObjObj {
        frozen: false,
        class,
        ivars,
        singleton_methods: HashMap::new(),
    }))))
}

fn is_time(interp: &Interp, v: &Value) -> bool {
    match v {
        Value::Obj(_) => interp.rt.borrow().class_of(v).borrow().name == "Time",
        _ => false,
    }
}

fn epoch(interp: &mut Interp, v: &Value) -> Result<f64, Flow> {
    if !is_time(interp, v) {
        return Err(interp.type_error("expected Time"));
    }
    if let Value::Obj(o) = v {
        match o.borrow().ivars.get("@epoch") {
            Some(Value::Float(f)) => return Ok(*f),
            Some(Value::Int(i)) => return Ok(*i as f64),
            _ => {}
        }
    }
    Err(interp.type_error("expected Time"))
}

fn num(interp: &mut Interp, v: &Value) -> Result<f64, Flow> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        _ => Err(interp.type_error("expected a Numeric")),
    }
}

fn t_now(_interp: &mut Interp, _recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    make(_interp, secs)
}

fn t_at(interp: &mut Interp, _recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let secs = num(interp, &arg(&args, 0))?;
    make(interp, secs)
}

fn t_self(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(recv)
}

fn t_to_f(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(epoch(interp, &recv)?))
}

fn t_to_i(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(epoch(interp, &recv)?.floor() as i64))
}

fn t_add(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = epoch(interp, &recv)?;
    let b = num(interp, &arg(&args, 0))?;
    make(interp, a + b)
}

fn t_sub(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = epoch(interp, &recv)?;
    let other = arg(&args, 0);
    if is_time(interp, &other) {
        Ok(Value::Float(a - epoch(interp, &other)?))
    } else {
        let d = num(interp, &other)?;
        make(interp, a - d)
    }
}

fn t_cmp(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    if !is_time(interp, &other) {
        return Ok(Value::Nil);
    }
    let a = epoch(interp, &recv)?;
    let b = epoch(interp, &other)?;
    Ok(Value::Int(if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }))
}

fn t_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    match t_cmp(interp, recv, args, b)? {
        Value::Int(0) => Ok(Value::Bool(true)),
        _ => Ok(Value::Bool(false)),
    }
}

fn t_lt(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(matches!(
        t_cmp(interp, recv, args, b)?,
        Value::Int(-1)
    )))
}

fn t_le(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(matches!(
        t_cmp(interp, recv, args, b)?,
        Value::Int(-1) | Value::Int(0)
    )))
}

fn t_gt(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(matches!(
        t_cmp(interp, recv, args, b)?,
        Value::Int(1)
    )))
}

fn t_ge(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(matches!(
        t_cmp(interp, recv, args, b)?,
        Value::Int(0) | Value::Int(1)
    )))
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Break an epoch instant into (year, month, day, hour, min, sec, days).
fn parts(secs: f64) -> (i64, u32, u32, u32, u32, u32, i64) {
    let secs = secs.floor() as i64;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (
        y,
        m,
        d,
        (sod / 3600) as u32,
        ((sod % 3600) / 60) as u32,
        (sod % 60) as u32,
        days,
    )
}

fn t_year(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).0))
}
fn t_month(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).1 as i64))
}
fn t_day(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).2 as i64))
}
fn t_hour(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).3 as i64))
}
fn t_min(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).4 as i64))
}
fn t_sec(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(parts(epoch(interp, &recv)?).5 as i64))
}
fn t_wday(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let days = parts(epoch(interp, &recv)?).6;
    Ok(Value::Int((days.rem_euclid(7) + 4) % 7))
}
fn t_yday(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let (y, _, _, _, _, _, days) = parts(epoch(interp, &recv)?);
    let jan1 = days_from_civil(y, 1, 1);
    Ok(Value::Int(days - jan1 + 1))
}
fn t_utc_p(
    _interp: &mut Interp,
    _recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(true))
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

fn t_to_s(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let (y, m, d, h, mi, s, _) = parts(epoch(interp, &recv)?);
    Ok(Value::string(format!(
        "{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02} UTC"
    )))
}
