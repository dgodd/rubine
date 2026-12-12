//! Proc and Method-like objects.

use std::rc::Rc;

use super::{arg, defs, int, need_block};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ProcKind, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Proc",
        &[
            ("call", p_call),
            ("()", p_call),
            ("[]", p_call),
            ("yield", p_call),
            ("===", p_call),
            ("arity", p_arity),
            ("lambda?", p_lambda),
            ("to_proc", p_self),
            ("curry", p_curry),
            ("inspect", p_inspect),
            ("to_s", p_inspect),
            ("dup", p_self),
            ("clone", p_self),
        ],
    );
}

fn proc_of(interp: &mut Interp, v: &Value) -> Result<Rc<ProcObj>, crate::interp::Flow> {
    match v {
        Value::Proc(p) => Ok(p.clone()),
        _ => Err(interp.type_error("expected Proc")),
    }
}

fn p_call(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = proc_of(interp, &recv)?;
    match interp.invoke_proc(&p, args, b) {
        Err(Flow::Break(_)) if !p.lambda => {
            Err(interp.raise_exc("LocalJumpError", "break from proc-closure"))
        }
        other => other,
    }
}
fn p_self(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(recv)
}
fn p_arity(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let p = proc_of(interp, &recv)?;
    let a = match &p.kind {
        ProcKind::Ruby { params, .. } => {
            let required = (params.required.len()
                + params.post.len()
                + params.keywords.iter().filter(|(_, d)| d.is_none()).count())
                as i64;
            let has_rest = params.rest.is_some();
            let has_optional_pos = !params.optional.is_empty();
            let has_optional_kw = params.keywords.iter().any(|(_, d)| d.is_some());
            let has_kwrest = params.kwrest.is_some();
            if p.lambda {
                if has_rest || has_optional_pos {
                    -(required + 1)
                } else if params.keywords.iter().any(|(_, d)| d.is_none()) {
                    required
                } else if has_optional_kw || has_kwrest {
                    -(required + 1)
                } else {
                    required
                }
            } else if has_rest {
                -(required + 1)
            } else {
                required
            }
        }
        ProcKind::Native(_) => -1,
    };
    Ok(Value::Int(a))
}
fn p_lambda(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(match &recv {
        Value::Proc(p) => p.lambda,
        _ => false,
    }))
}
fn p_inspect(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = proc_of(interp, &recv)?;
    let kind = if p.lambda { "lambda" } else { "proc" };
    Ok(Value::string(format!(
        "#<Proc:0x{:x} ({kind})>",
        interp.object_id(&recv)
    )))
}
fn p_curry(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    // A single-step curry: calling the returned proc forwards all arguments.
    let p = proc_of(interp, &recv)?;
    let inner = Rc::new(ProcObj {
        ivars: std::cell::RefCell::new(std::collections::HashMap::new()),
        singleton_methods: std::cell::RefCell::new(std::collections::HashMap::new()),
        lambda: true,
        kind: ProcKind::Native(Rc::new(move |i: &mut Interp, args: Vec<Value>| {
            i.invoke_block(&p, args)
        })),
    });
    Ok(Value::Proc(inner))
}

#[allow(dead_code)]
fn _unused(interp: &mut Interp, args: Vec<Value>) -> i64 {
    int(interp, &args, 0).unwrap_or(0)
}

#[allow(dead_code)]
fn _need(interp: &mut Interp, b: &Option<Rc<ProcObj>>) -> RtResult {
    let _ = need_block(interp, b)?;
    Ok(arg(&[], 0))
}
