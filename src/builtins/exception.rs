//! Exception methods.

use std::rc::Rc;

use super::{arg, defs};
use crate::interp::Interp;
use crate::runtime::Runtime;
use crate::value::{ExObj, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Exception",
        &[
            ("message", ex_message),
            ("to_s", ex_message),
            ("inspect", ex_inspect),
            ("full_message", ex_full_message),
            ("backtrace", ex_backtrace),
            ("backtrace_locations", ex_backtrace),
            ("exception", ex_exception),
            ("cause", ex_nil),
            ("==", ex_eq),
            ("result", ex_nil),
        ],
    );
}

fn ex_of(interp: &mut Interp, v: &Value) -> Result<Value, crate::interp::Flow> {
    match v {
        Value::Ex(_) => Ok(v.clone()),
        _ => Err(interp.type_error("expected Exception")),
    }
}

fn ex_message(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let v = ex_of(_interp, &recv)?;
    if let Value::Ex(e) = v {
        let e = e.borrow();
        let msg = if e.message.is_empty() {
            e.class.borrow().name.clone()
        } else {
            e.message.clone()
        };
        Ok(Value::string(msg))
    } else {
        Ok(Value::Nil)
    }
}

fn ex_inspect(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::string(interp.inspect_value(&recv)?))
}

fn ex_full_message(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let v = ex_of(_interp, &recv)?;
    if let Value::Ex(e) = v {
        let e = e.borrow();
        let name = e.class.borrow().name.clone();
        Ok(Value::string(if e.message.is_empty() {
            name
        } else {
            format!("{}: {}", name, e.message)
        }))
    } else {
        Ok(Value::Nil)
    }
}

fn ex_backtrace(_interp: &mut Interp, _recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::array(Vec::new()))
}

fn ex_exception(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let v = ex_of(interp, &recv)?;
    if args.is_empty() {
        return Ok(v);
    }
    if let Value::Ex(e) = &v {
        let class = e.borrow().class.clone();
        let msg = match arg(&args, 0) {
            Value::Str(s) => s.borrow().s.clone(),
            other => interp.to_s_value(&other)?,
        };
        Ok(Value::Ex(ExObj::new(class, msg)))
    } else {
        Ok(v)
    }
}

fn ex_nil(_interp: &mut Interp, _recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Nil)
}

fn ex_eq(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(match (&recv, arg(&args, 0)) {
        (Value::Ex(a), Value::Ex(b)) => Rc::ptr_eq(a, &b),
        _ => false,
    }))
}
