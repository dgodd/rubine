//! A mruby-compatible assertion harness implemented natively.
//!
//! Spec files use `assert("description") { ... }` with assertion helpers such
//! as `assert_equal`. `assert` records a result instead of aborting the file,
//! so a single spec file reports all failures.

use std::rc::Rc;

use super::{arg, defs, int, need_block};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::Method;
use crate::value::{ProcObj, RtResult, Value};

pub fn install(rt: &mut Runtime) {
    if !rt.classes.contains_key("AssertionError") {
        let c = rt.add_class("AssertionError", Some("Exception"));
        rt.object_class
            .borrow_mut()
            .constants
            .insert("AssertionError".into(), Value::Class(c));
    }
    if !rt.classes.contains_key("SkipError") {
        let c = rt.add_class("SkipError", Some("Exception"));
        rt.object_class
            .borrow_mut()
            .constants
            .insert("SkipError".into(), Value::Class(c));
    }
    if !rt.classes.contains_key("Mrbtest") {
        let m = rt.add_module("Mrbtest");
        m.borrow_mut()
            .singleton_methods
            .insert("nofree_cstr?".into(), Method::Native(mrbtest_nofree));
        rt.object_class
            .borrow_mut()
            .constants
            .insert("Mrbtest".into(), Value::Class(m));
    }
    defs(
        rt,
        "Kernel",
        &[
            ("assert", t_assert),
            ("assert_equal", t_assert_equal),
            ("assert_not_equal", t_assert_not_equal),
            ("assert_nil", t_assert_nil),
            ("assert_not_nil", t_assert_not_nil),
            ("assert_true", t_assert_true),
            ("assert_false", t_assert_false),
            ("assert_same", t_assert_same),
            ("assert_not_same", t_assert_not_same),
            ("assert_raise", t_assert_raise),
            ("assert_raises", t_assert_raise),
            ("assert_raise_with_message", t_assert_raise_with_message),
            (
                "assert_raise_with_message_pattern",
                t_assert_raise_with_message_pattern,
            ),
            ("assert_kind_of", t_assert_kind_of),
            ("assert_instance_of", t_assert_instance_of),
            ("assert_includes", t_assert_includes),
            ("assert_include", t_assert_includes),
            ("assert_not_includes", t_assert_not_includes),
            ("assert_not_include", t_assert_not_includes),
            ("assert_operator", t_assert_operator),
            ("assert_not_operator", t_assert_not_operator),
            ("assert_predicate", t_assert_predicate),
            ("assert_not_predicate", t_assert_not_predicate),
            ("assert_empty", t_assert_empty),
            ("assert_match", t_assert_match),
            ("assert_not_match", t_assert_not_match),
            ("assert_float", t_assert_float),
            ("assert_nothing_crashed", t_assert_nothing_crashed),
            ("assert_nothing_raised", t_assert_nothing_crashed),
            ("flunk", t_flunk),
            ("skip", t_skip),
            ("omit", t_skip),
            ("pass", t_pass),
        ],
    );
}

fn assertion_error(interp: &mut Interp, msg: impl Into<String>) -> Flow {
    interp.raise_exc("AssertionError", msg)
}

fn as_name(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.borrow().s.clone()),
        Value::Symbol(s) => Some(s.to_string()),
        _ => None,
    }
}

fn is_skip_error(_interp: &Interp, v: &Value) -> bool {
    let name = match v {
        Value::Ex(e) => e.borrow().class.borrow().name.clone(),
        _ => return false,
    };
    name == "SkipError"
}

fn mrbtest_nofree(
    _interp: &mut Interp,
    _recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // Strings own their bytes here, so a non-terminated "static" string needs
    // no special freeing path. mruby's test asks the same question.
    Ok(Value::Bool(true))
}

fn t_assert(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = args
        .first()
        .and_then(as_name)
        .unwrap_or_else(|| "assert".to_string());
    let p = match b {
        Some(p) => p,
        None => {
            return Err(interp.argument_error("assert requires a block"));
        }
    };
    if std::env::var_os("RUBINE_TRACE").is_some() {
        eprintln!("ASSERT: {name}");
    }
    match interp.invoke_block(&p, Vec::new()) {
        Ok(_) => {
            interp.test_pass(&name);
            Ok(Value::Nil)
        }
        Err(Flow::Error(e)) => {
            if is_skip_error(interp, &e) {
                interp.test_skip(&name);
            } else {
                let msg = interp
                    .to_s_value(&e)
                    .unwrap_or_else(|_| "assertion failed".into());
                interp.test_fail(&name, msg);
            }
            Ok(Value::Nil)
        }
        Err(Flow::Break(_)) | Err(Flow::Return(_)) | Err(Flow::Next(_)) => {
            interp.test_fail(&name, "unexpected control flow in test".into());
            Ok(Value::Nil)
        }
        Err(_) => {
            interp.test_fail(&name, "unexpected control flow in test".into());
            Ok(Value::Nil)
        }
    }
}

fn t_assert_equal(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let expected = arg(&args, 0);
    let actual = if args.len() > 1 {
        arg(&args, 1)
    } else if let Some(p) = &b {
        interp.invoke_block(p, Vec::new())?
    } else {
        Value::Nil
    };
    if interp.eq(&expected, &actual)? {
        Ok(Value::Nil)
    } else {
        let e = interp.inspect_value(&expected)?;
        let a = interp.inspect_value(&actual)?;
        Err(assertion_error(
            interp,
            format!("expected\n  {e}\nbut got\n  {a}"),
        ))
    }
}

fn t_assert_not_equal(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let expected = arg(&args, 0);
    let actual = arg(&args, 1);
    if !interp.eq(&expected, &actual)? {
        Ok(Value::Nil)
    } else {
        let a = interp.inspect_value(&actual)?;
        Err(assertion_error(
            interp,
            format!("expected value to differ from\n  {a}"),
        ))
    }
}

fn t_assert_nil(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let actual = arg(&args, 0);
    if actual.is_nil() {
        Ok(Value::Nil)
    } else {
        let a = interp.inspect_value(&actual)?;
        Err(assertion_error(
            interp,
            format!("expected nil but got\n  {a}"),
        ))
    }
}

fn t_assert_not_nil(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let actual = arg(&args, 0);
    if !actual.is_nil() {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(interp, "expected non-nil value"))
    }
}

fn t_assert_true(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let actual = arg(&args, 0);
    if matches!(actual, Value::Bool(true)) {
        Ok(Value::Nil)
    } else {
        let a = interp.inspect_value(&actual)?;
        Err(assertion_error(
            interp,
            format!("expected true but got\n  {a}"),
        ))
    }
}

fn t_assert_false(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let actual = arg(&args, 0);
    if matches!(actual, Value::Bool(false)) {
        Ok(Value::Nil)
    } else {
        let a = interp.inspect_value(&actual)?;
        Err(assertion_error(
            interp,
            format!("expected false but got\n  {a}"),
        ))
    }
}

fn t_assert_same(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = arg(&args, 0);
    let b = arg(&args, 1);
    if interp.object_id(&a) == interp.object_id(&b) {
        Ok(Value::Nil)
    } else {
        let ai = interp.inspect_value(&a)?;
        let bi = interp.inspect_value(&b)?;
        Err(assertion_error(
            interp,
            format!("expected same object:\n  {ai}\n  {bi}"),
        ))
    }
}

fn t_assert_not_same(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = arg(&args, 0);
    let b = arg(&args, 1);
    if interp.object_id(&a) != interp.object_id(&b) {
        Ok(Value::Nil)
    } else {
        let ai = interp.inspect_value(&a)?;
        Err(assertion_error(
            interp,
            format!("expected different objects:\n  {ai}"),
        ))
    }
}

fn exception_matches(interp: &Interp, ex: &Value, class: &Value) -> bool {
    match class {
        Value::Class(c) => interp.rt.borrow().is_a(ex, c),
        _ => false,
    }
}

fn message_of(ex: &Value) -> String {
    match ex {
        Value::Ex(e) => {
            let e = e.borrow();
            if e.message.is_empty() {
                e.class.borrow().name.clone()
            } else {
                e.message.clone()
            }
        }
        _ => String::new(),
    }
}

fn run_raise_assert(
    interp: &mut Interp,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
    explicit_msg: Option<String>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    // A trailing String is a label for the assertion, not an expected message;
    // `assert_raise_with_message` is the API that checks the message.
    let classes: Vec<Value> = args
        .into_iter()
        .filter(|v| !matches!(v, Value::Str(_)))
        .collect();
    let expected_msg = explicit_msg;
    match interp.invoke_block(&p, Vec::new()) {
        Ok(_) => Err(assertion_error(
            interp,
            "expected an exception but nothing was raised",
        )),
        Err(Flow::Error(ex)) => {
            if classes.is_empty() {
                return Ok(ex);
            }
            let matched = classes.iter().any(|c| exception_matches(interp, &ex, c));
            if !matched {
                let got = message_of_type(&ex);
                Err(assertion_error(
                    interp,
                    format!("expected one of the given exception classes but got {got}"),
                ))
            } else if let Some(m) = expected_msg {
                let actual = message_of(&ex);
                if actual == m {
                    Ok(ex)
                } else {
                    Err(assertion_error(
                        interp,
                        format!("expected message {m:?} but got {actual:?}"),
                    ))
                }
            } else {
                Ok(ex)
            }
        }
        Err(_) => Err(assertion_error(
            interp,
            "expected an exception but block returned abnormally",
        )),
    }
}

fn message_of_type(ex: &Value) -> String {
    match ex {
        Value::Ex(e) => format!(
            "#<{}: {}>",
            e.borrow().class.borrow().name,
            e.borrow().message
        ),
        _ => "non-exception".into(),
    }
}

fn t_assert_raise(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    run_raise_assert(interp, args, b, None)
}

fn t_assert_raise_with_message_pattern(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    let class = arg(&args, 0);
    let pattern = match arg(&args, 1) {
        Value::Str(s) => s.borrow().s.clone(),
        v => interp.to_s_value(&v)?,
    };
    match interp.invoke_block(&p, Vec::new()) {
        Ok(_) => Err(assertion_error(
            interp,
            "expected an exception but nothing was raised",
        )),
        Err(Flow::Error(ex)) => {
            if !exception_matches(interp, &ex, &class) {
                return Err(assertion_error(
                    interp,
                    format!(
                        "expected one of the given exception classes but got {}",
                        message_of_type(&ex)
                    ),
                ));
            }
            let actual = message_of(&ex);
            if wildcard_match(&pattern, &actual) {
                Ok(ex)
            } else {
                Err(assertion_error(
                    interp,
                    format!("expected message like {pattern:?} but got {actual:?}"),
                ))
            }
        }
        Err(_) => Err(assertion_error(
            interp,
            "expected an exception but block returned abnormally",
        )),
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut pos = 0;
    if !text[pos..].starts_with(parts[0]) {
        return false;
    }
    pos += parts[0].len();
    for (i, part) in parts.iter().enumerate().skip(1) {
        if i == parts.len() - 1 {
            return text[pos..].ends_with(part);
        }
        if part.is_empty() {
            continue;
        }
        match text[pos..].find(part) {
            Some(idx) => pos += idx + part.len(),
            None => return false,
        }
    }
    true
}

fn t_assert_raise_with_message(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let msg = match args.get(1) {
        Some(Value::Str(s)) => Some(s.borrow().s.clone()),
        Some(v) => Some(interp.to_s_value(v)?),
        None => None,
    };
    run_raise_assert(interp, vec![arg(&args, 0)], b, msg)
}

fn t_assert_kind_of(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = arg(&args, 0);
    let obj = arg(&args, 1);
    if exception_matches(interp, &obj, &class) {
        Ok(Value::Nil)
    } else {
        let name = match &class {
            Value::Class(c) => c.borrow().name.clone(),
            _ => "?".into(),
        };
        let actual = interp.rt.borrow().class_of(&obj).borrow().name.clone();
        Err(assertion_error(
            interp,
            format!("expected kind of {name} but got {actual}"),
        ))
    }
}

fn t_assert_instance_of(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = arg(&args, 0);
    let obj = arg(&args, 1);
    let actual = interp.rt.borrow().class_of(&obj);
    let ok = match &class {
        Value::Class(c) => Rc::ptr_eq(c, &actual),
        _ => false,
    };
    if ok {
        Ok(Value::Nil)
    } else {
        let name = match &class {
            Value::Class(c) => c.borrow().name.clone(),
            _ => "?".into(),
        };
        Err(assertion_error(
            interp,
            format!(
                "expected instance of {name} but got {}",
                actual.borrow().name
            ),
        ))
    }
}

fn contains(interp: &mut Interp, collection: &Value, obj: &Value) -> Result<bool, Flow> {
    match collection {
        Value::Array(a) => {
            let e = a.borrow().elems.clone();
            for v in &e {
                if interp.eq(v, obj)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Hash(h) => Ok(interp.hash_get(h, obj)?.is_some()),
        Value::Str(s) => Ok(s.borrow().s.contains(&interp.to_s_value(obj)?)),
        Value::Range(_) => {
            let r = interp.send(collection.clone(), "include?", vec![obj.clone()], None)?;
            Ok(r.truthy())
        }
        _ => {
            if interp.respond_to(collection, "include?") {
                let r = interp.send(collection.clone(), "include?", vec![obj.clone()], None)?;
                Ok(r.truthy())
            } else {
                Err(interp.type_error("collection does not respond to include?"))
            }
        }
    }
}

fn t_assert_includes(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let collection = arg(&args, 0);
    let obj = arg(&args, 1);
    if contains(interp, &collection, &obj)? {
        Ok(Value::Nil)
    } else {
        let c = interp.inspect_value(&collection)?;
        let o = interp.inspect_value(&obj)?;
        Err(assertion_error(
            interp,
            format!("expected {c} to include {o}"),
        ))
    }
}

fn t_assert_not_includes(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let collection = arg(&args, 0);
    let obj = arg(&args, 1);
    if !contains(interp, &collection, &obj)? {
        Ok(Value::Nil)
    } else {
        let c = interp.inspect_value(&collection)?;
        let o = interp.inspect_value(&obj)?;
        Err(assertion_error(
            interp,
            format!("expected {c} not to include {o}"),
        ))
    }
}

fn t_assert_operator(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = arg(&args, 0);
    let op = match arg(&args, 1) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("operator must be a Symbol")),
    };
    let b = arg(&args, 2);
    if interp.send(a, &op, vec![b], None)?.truthy() {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(
            interp,
            format!("expected operator {op} to hold"),
        ))
    }
}

fn t_assert_not_operator(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = arg(&args, 0);
    let op = match arg(&args, 1) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("operator must be a Symbol")),
    };
    let b = arg(&args, 2);
    if interp.send(a, &op, vec![b], None)?.truthy() {
        Err(assertion_error(
            interp,
            format!("expected operator {op} not to hold"),
        ))
    } else {
        Ok(Value::Nil)
    }
}

fn t_assert_predicate(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let obj = arg(&args, 0);
    let name = match arg(&args, 1) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("predicate must be a Symbol")),
    };
    if interp.send(obj, &name, Vec::new(), None)?.truthy() {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(
            interp,
            format!("expected {name} to be true"),
        ))
    }
}

fn t_assert_not_predicate(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let obj = arg(&args, 0);
    let name = match arg(&args, 1) {
        Value::Symbol(s) => s.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        _ => return Err(interp.type_error("predicate must be a Symbol")),
    };
    if interp.send(obj, &name, Vec::new(), None)?.truthy() {
        Err(assertion_error(
            interp,
            format!("expected {name} to be false"),
        ))
    } else {
        Ok(Value::Nil)
    }
}

fn t_assert_empty(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let obj = arg(&args, 0);
    let empty = interp
        .send(obj.clone(), "empty?", Vec::new(), None)?
        .truthy();
    if empty {
        Ok(Value::Nil)
    } else {
        let s = interp.inspect_value(&obj)?;
        Err(assertion_error(interp, format!("expected {s} to be empty")))
    }
}

fn t_assert_match(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let pattern = arg(&args, 0);
    let subject = arg(&args, 1);
    let text = interp.to_s_value(&subject)?;
    let pat = interp.to_s_value(&pattern)?;
    let matched = if pat.contains('*') {
        wildcard_match(&pat, &text)
    } else {
        text.contains(&pat)
    };
    if matched {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(
            interp,
            format!("expected {text:?} to match {pat:?}"),
        ))
    }
}

fn t_assert_not_match(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let pattern = arg(&args, 0);
    let subject = arg(&args, 1);
    let text = interp.to_s_value(&subject)?;
    let pat = interp.to_s_value(&pattern)?;
    let matched = if pat.contains('*') {
        wildcard_match(&pat, &text)
    } else {
        text.contains(&pat)
    };
    if !matched {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(
            interp,
            format!("expected {text:?} not to match {pat:?}"),
        ))
    }
}

fn t_assert_float(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let expected = interp.expect_int(&arg(&args, 0)).ok().map(|_| 0);
    let _ = expected;
    let e = match arg(&args, 0).as_f64() {
        Some(v) => v,
        None => return Err(interp.type_error("expected Float")),
    };
    let a = match arg(&args, 1).as_f64() {
        Some(v) => v,
        None => return Err(interp.type_error("expected Float")),
    };
    let delta = if args.len() > 2 {
        arg(&args, 2).as_f64().unwrap_or(0.0001)
    } else {
        0.0001
    };
    let ok = (e.is_nan() && a.is_nan()) || e == a || (e - a).abs() <= delta;
    if ok {
        Ok(Value::Nil)
    } else {
        Err(assertion_error(
            interp,
            format!("expected {e} but got {a} (delta {delta})"),
        ))
    }
}

fn t_assert_nothing_crashed(
    interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let p = need_block(interp, &b)?;
    match interp.invoke_block(&p, Vec::new()) {
        Ok(_) => Ok(Value::Nil),
        Err(Flow::Error(e)) => {
            let m = interp.to_s_value(&e).unwrap_or_else(|_| "error".into());
            Err(assertion_error(interp, m))
        }
        Err(_) => Ok(Value::Nil),
    }
}

fn t_flunk(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let msg = match args.first() {
        Some(v) => interp.to_s_value(v)?,
        None => "flunked".into(),
    };
    Err(assertion_error(interp, msg))
}

fn t_skip(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let msg = match args.first() {
        Some(v) => interp.to_s_value(v)?,
        None => "skipped".into(),
    };
    Err(interp.raise_exc("SkipError", msg))
}

fn t_pass(_interp: &mut Interp, _recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Nil)
}

#[allow(dead_code)]
fn _keep(interp: &mut Interp, args: Vec<Value>) -> Result<i64, Flow> {
    int(interp, &args, 0)
}
