//! The `Math` module.
//!
//! Functions are available both as module functions (`Math.sqrt(2)`) and as
//! instance methods for `include Math`.

use std::rc::Rc;

use super::arg;
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{Method, NativeFn, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    let methods: &[(&str, NativeFn)] = &[
        ("sqrt", m_sqrt),
        ("cbrt", m_cbrt),
        ("exp", m_exp),
        ("log", m_log),
        ("log2", m_log2),
        ("log10", m_log10),
        ("sin", m_sin),
        ("cos", m_cos),
        ("tan", m_tan),
        ("asin", m_asin),
        ("acos", m_acos),
        ("atan", m_atan),
        ("atan2", m_atan2),
        ("sinh", m_sinh),
        ("cosh", m_cosh),
        ("tanh", m_tanh),
        ("asinh", m_asinh),
        ("acosh", m_acosh),
        ("atanh", m_atanh),
        ("hypot", m_hypot),
    ];
    for (name, f) in methods {
        super::def(rt, "Math", name, *f);
    }

    let math = rt.class("Math");
    let mut m = math.borrow_mut();
    for (name, f) in methods {
        m.singleton_methods
            .insert(name.to_string(), Method::Native(*f));
    }
}

fn float_arg(interp: &mut Interp, v: Value) -> Result<f64, Flow> {
    match v {
        Value::Int(n) => Ok(n as f64),
        Value::Float(f) => Ok(f),
        other => match interp.send(other, "to_f", Vec::new(), None)? {
            Value::Float(f) => Ok(f),
            Value::Int(n) => Ok(n as f64),
            _ => Err(interp.type_error("can't convert into Float")),
        },
    }
}

fn unary(
    interp: &mut Interp,
    args: &[Value],
    f: impl Fn(f64) -> f64,
) -> RtResult {
    let x = float_arg(interp, arg(args, 0))?;
    Ok(Value::Float(f(x)))
}

fn domain_error(interp: &mut Interp) -> Flow {
    interp.argument_error("Numerical argument out of domain")
}

fn m_sqrt(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x < 0.0 {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.sqrt()))
}

fn m_cbrt(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.cbrt())
}

fn m_exp(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.exp())
}

fn m_log(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x < 0.0 {
        return Err(domain_error(interp));
    }
    if args.len() >= 2 {
        let base = float_arg(interp, args[1].clone())?;
        if base <= 0.0 || base == 1.0 {
            return Err(domain_error(interp));
        }
        return Ok(Value::Float(x.log(base)));
    }
    Ok(Value::Float(x.ln()))
}

fn m_log2(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x < 0.0 {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.log2()))
}

fn m_log10(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x < 0.0 {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.log10()))
}

fn m_sin(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.sin())
}
fn m_cos(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.cos())
}
fn m_tan(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.tan())
}
fn m_sinh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.sinh())
}
fn m_cosh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.cosh())
}
fn m_tanh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.tanh())
}
fn m_asinh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.asinh())
}

fn m_asin(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if !(-1.0..=1.0).contains(&x) {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.asin()))
}

fn m_acos(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if !(-1.0..=1.0).contains(&x) {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.acos()))
}

fn m_atan(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    unary(interp, &args, |x| x.atan())
}

fn m_atan2(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let y = float_arg(interp, arg(&args, 0))?;
    let x = float_arg(interp, arg(&args, 1))?;
    Ok(Value::Float(y.atan2(x)))
}

fn m_acosh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x < 1.0 {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.acosh()))
}

fn m_atanh(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    if x.abs() >= 1.0 {
        return Err(domain_error(interp));
    }
    Ok(Value::Float(x.atanh()))
}

fn m_hypot(interp: &mut Interp, _r: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let x = float_arg(interp, arg(&args, 0))?;
    let y = float_arg(interp, arg(&args, 1))?;
    Ok(Value::Float(x.hypot(y)))
}
