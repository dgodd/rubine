//! `Enumerable#lazy` and a small `Enumerator` supporting common chain methods.
//!
//! The chain is recorded on the enumerator and evaluated when a terminal
//! method (`first`, `to_a`, `each`, ...) runs. Integer ranges are streamed, so
//! `(1..Float::INFINITY).lazy.map { ... }.first(3)` works; other sources are
//! materialised first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{defs, int, need_block};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ObjObj, ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    let e = rt.add_class("Enumerator", Some("Object"));
    rt.object_class
        .borrow_mut()
        .constants
        .insert("Enumerator".to_string(), Value::Class(e));
    defs(rt, "Enumerable", &[("lazy", e_lazy)]);
    defs(
        rt,
        "Enumerator",
        &[
            ("map", lazy_map),
            ("collect", lazy_map),
            ("select", lazy_select),
            ("filter", lazy_select),
            ("reject", lazy_reject),
            ("take", lazy_take),
            ("drop", lazy_drop),
            ("first", lazy_first),
            ("to_a", lazy_to_a),
            ("entries", lazy_to_a),
            ("force", lazy_to_a),
            ("each", lazy_each),
        ],
    );
}

fn make(interp: &mut Interp, source: Value) -> RtResult {
    let class = interp.rt.borrow().class("Enumerator");
    let mut ivars = HashMap::new();
    ivars.insert("@source".to_string(), source);
    ivars.insert("@ops".to_string(), Value::array(Vec::new()));
    Ok(Value::Obj(Rc::new(RefCell::new(ObjObj {
        frozen: false,
        class,
        ivars,
        singleton_methods: HashMap::new(),
    }))))
}

fn parts(interp: &mut Interp, v: &Value) -> Result<(Value, Vec<Value>), Flow> {
    if let Value::Obj(o) = v {
        let b = o.borrow();
        let source = b.ivars.get("@source").cloned().unwrap_or(Value::Nil);
        let ops = match b.ivars.get("@ops") {
            Some(Value::Array(a)) => a.borrow().elems.clone(),
            _ => Vec::new(),
        };
        return Ok((source, ops));
    }
    Err(interp.type_error("expected Enumerator"))
}

fn push_op(interp: &mut Interp, recv: Value, name: &str, arg: Value) -> RtResult {
    let (_, mut ops) = parts(interp, &recv)?;
    ops.push(Value::array(vec![Value::symbol(name), arg]));
    if let Value::Obj(o) = &recv {
        o.borrow_mut()
            .ivars
            .insert("@ops".to_string(), Value::array(ops));
    }
    Ok(recv)
}

fn e_lazy(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    make(interp, recv)
}

fn lazy_map(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    push_op(interp, recv, "map", Value::Proc(p))
}

fn lazy_select(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    push_op(interp, recv, "select", Value::Proc(p))
}

fn lazy_reject(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    push_op(interp, recv, "reject", Value::Proc(p))
}

fn lazy_take(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = int(interp, &args, 0)?;
    push_op(interp, recv, "take", Value::Int(n))
}

fn lazy_drop(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = int(interp, &args, 0)?;
    push_op(interp, recv, "drop", Value::Int(n))
}

fn lazy_first(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match args.first() {
        None => {
            let mut out = evaluate(interp, &recv, Some(1))?;
            Ok(out.pop().unwrap_or(Value::Nil))
        }
        Some(_) => {
            let n = int(interp, &args, 0)?.max(0) as usize;
            Ok(Value::array(evaluate(interp, &recv, Some(n))?))
        }
    }
}

fn lazy_to_a(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(evaluate(interp, &recv, None)?))
}

fn lazy_each(interp: &mut Interp, recv: Value, _a: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let p = need_block(interp, &b)?;
    for v in evaluate(interp, &recv, None)? {
        interp.invoke_block(&p, vec![v])?;
    }
    Ok(recv)
}

enum Source {
    Ints {
        cur: i64,
        end: Option<i64>,
        exclusive: bool,
    },
    List {
        elems: Vec<Value>,
        idx: usize,
    },
}

fn make_source(interp: &mut Interp, source: &Value) -> Result<Source, Flow> {
    if let Value::Range(r) = source
        && let Value::Int(begin) = &r.begin
    {
        let end = match &r.end {
            Value::Int(i) => Some(*i),
            Value::Nil => None,
            Value::Float(f) if f.is_infinite() => None,
            Value::Float(f) => Some(if r.exclude_end {
                (f.ceil() as i64) - 1
            } else {
                f.floor() as i64
            }),
            _ => None,
        };
        return Ok(Source::Ints {
            cur: *begin,
            end,
            exclusive: r.exclude_end,
        });
    }
    let elems = match source {
        Value::Array(a) => a.borrow().elems.clone(),
        other => interp.each_entries(other)?,
    };
    Ok(Source::List { elems, idx: 0 })
}

fn next_source(src: &mut Source) -> Option<Value> {
    match src {
        Source::Ints {
            cur,
            end,
            exclusive,
        } => {
            if let Some(end) = end
                && ((*exclusive && *cur >= *end) || (!*exclusive && *cur > *end))
            {
                return None;
            }
            let v = Value::Int(*cur);
            *cur = cur.checked_add(1)?;
            Some(v)
        }
        Source::List { elems, idx } => {
            if *idx < elems.len() {
                let v = elems[*idx].clone();
                *idx += 1;
                Some(v)
            } else {
                None
            }
        }
    }
}

fn evaluate(interp: &mut Interp, recv: &Value, limit: Option<usize>) -> Result<Vec<Value>, Flow> {
    let (source, raw_ops) = parts(interp, recv)?;
    let ops: Vec<(String, Value)> = raw_ops
        .iter()
        .filter_map(|op| match op {
            Value::Array(a) => {
                let e = a.borrow().elems.clone();
                match (e.first(), e.get(1)) {
                    (Some(name), Some(arg)) => Some((name.to_rust_string()?, arg.clone())),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let mut src = make_source(interp, &source)?;
    let mut out = Vec::new();
    let mut taken = 0usize;
    let mut dropped = 0usize;
    'outer: while let Some(v) = next_source(&mut src) {
        let mut cur = v;
        let mut keep = true;
        for (name, arg) in &ops {
            match name.as_str() {
                "map" => {
                    if let Value::Proc(p) = arg {
                        cur = interp.invoke_block(p, vec![cur])?;
                    }
                }
                "select" => {
                    if let Value::Proc(p) = arg
                        && !interp.invoke_block(p, vec![cur.clone()])?.truthy()
                    {
                        keep = false;
                        break;
                    }
                }
                "reject" => {
                    if let Value::Proc(p) = arg
                        && interp.invoke_block(p, vec![cur.clone()])?.truthy()
                    {
                        keep = false;
                        break;
                    }
                }
                "take" => {
                    let n = arg.as_i64().unwrap_or(0).max(0) as usize;
                    if taken >= n {
                        break 'outer;
                    }
                    taken += 1;
                }
                "drop" => {
                    let n = arg.as_i64().unwrap_or(0).max(0) as usize;
                    if dropped < n {
                        dropped += 1;
                        keep = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if keep {
            out.push(cur);
            if let Some(l) = limit
                && out.len() >= l
            {
                break;
            }
        }
    }
    Ok(out)
}
