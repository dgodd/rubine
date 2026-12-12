//! `Regexp` and `MatchData`, plus the String methods that take a pattern.
//!
//! This module is only compiled with the `regexp` feature. Patterns are
//! compiled with the `regex` crate; Ruby's option bits map to its inline
//! flags (`i` -> `i`, `x` -> `x`, `m` (dot matches newline) -> `s`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use regex::{Captures, Regex};

use super::{arg, check_writable, defs};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ObjObj, ProcObj, RtResult, Value};

const IGNORECASE: i64 = 1;
const EXTENDED: i64 = 2;
const MULTILINE: i64 = 4;

pub fn install(rt: &mut Runtime) {
    let re = rt.add_class("Regexp", Some("Object"));
    let md = rt.add_class("MatchData", Some("Object"));
    {
        let mut obj = rt.object_class.borrow_mut();
        obj.constants
            .insert("Regexp".to_string(), Value::Class(re.clone()));
        obj.constants
            .insert("MatchData".to_string(), Value::Class(md.clone()));
    }
    {
        let mut r = re.borrow_mut();
        r.constants
            .insert("IGNORECASE".to_string(), Value::Int(IGNORECASE));
        r.constants
            .insert("EXTENDED".to_string(), Value::Int(EXTENDED));
        r.constants
            .insert("MULTILINE".to_string(), Value::Int(MULTILINE));
    }

    defs(
        rt,
        "Regexp",
        &[
            ("match", re_match),
            ("match?", re_match_p),
            ("=~", re_match_index),
            ("source", re_source),
            ("options", re_options),
            ("to_s", re_to_s),
            ("inspect", re_to_s),
            ("==", re_eq),
            ("eql?", re_eq),
            ("hash", re_hash),
            ("casefold?", re_casefold),
            ("names", re_names),
        ],
    );
    for (name, f) in [
        ("new", re_s_new as crate::value::NativeFn),
        ("compile", re_s_new),
        ("escape", re_s_escape),
        ("quote", re_s_escape),
        ("last_match", re_s_last_match),
    ] {
        rt.define_singleton_native("Regexp", name, f);
    }

    defs(
        rt,
        "MatchData",
        &[
            ("[]", md_index),
            ("captures", md_captures),
            ("to_a", md_to_a),
            ("size", md_size),
            ("length", md_size),
            ("begin", md_begin),
            ("end", md_end),
            ("pre_match", md_pre_match),
            ("post_match", md_post_match),
            ("string", md_string),
            ("regexp", md_regexp),
            ("names", md_names),
            ("named_captures", md_named_captures),
        ],
    );

    // String methods that accept a Regexp. Non-Regexp patterns are delegated
    // to the builtin String implementations.
    defs(
        rt,
        "String",
        &[
            ("match", str_match),
            ("match?", str_match_p),
            ("=~", str_match_index),
            ("scan", str_scan),
            ("gsub", str_gsub),
            ("gsub!", str_gsub_bang),
            ("sub", str_sub),
            ("sub!", str_sub_bang),
            ("split", str_split),
        ],
    );
}

// ----- representation -----------------------------------------------------

fn is_regexp(interp: &Interp, v: &Value) -> bool {
    match v {
        Value::Obj(_) => interp.rt.borrow().class_of(v).borrow().name == "Regexp",
        _ => false,
    }
}

fn parts(interp: &mut Interp, v: &Value) -> Result<(String, i64), Flow> {
    if let Value::Obj(o) = v {
        let o = o.borrow();
        let source = match o.ivars.get("@source") {
            Some(Value::Str(s)) => s.borrow().s.clone(),
            _ => String::new(),
        };
        let options = match o.ivars.get("@options") {
            Some(Value::Int(n)) => *n,
            _ => 0,
        };
        return Ok((source, options));
    }
    Err(interp.type_error("expected Regexp"))
}

fn make(
    interp: &mut Interp,
    source: String,
    options: i64,
    class: Option<crate::value::Class>,
) -> RtResult {
    let class = class.unwrap_or_else(|| interp.rt.borrow().class("Regexp"));
    let mut ivars = HashMap::new();
    ivars.insert("@source".to_string(), Value::string(source));
    ivars.insert("@options".to_string(), Value::Int(options));
    Ok(Value::Obj(Rc::new(RefCell::new(ObjObj {
        frozen: false,
        class,
        ivars,
        singleton_methods: HashMap::new(),
    }))))
}

fn pattern_with_flags(source: &str, options: i64) -> String {
    let mut flags = String::new();
    if options & IGNORECASE != 0 {
        flags.push('i');
    }
    if options & EXTENDED != 0 {
        flags.push('x');
    }
    if options & MULTILINE != 0 {
        // Ruby's /m makes `.` match a newline; that is Rust regex's `s`.
        flags.push('s');
    }
    if flags.is_empty() {
        source.to_string()
    } else {
        format!("(?{flags}){source}")
    }
}

fn compiled(interp: &mut Interp, v: &Value) -> Result<Rc<Regex>, Flow> {
    let (source, options) = parts(interp, v)?;
    let key = (source.clone(), options);
    if let Some(r) = interp.rt.borrow().regex_cache.get(&key).cloned() {
        return Ok(r);
    }
    let pat = pattern_with_flags(&source, options);
    match Regex::new(&pat) {
        Ok(r) => {
            let r = Rc::new(r);
            interp.rt.borrow_mut().regex_cache.insert(key, r.clone());
            Ok(r)
        }
        Err(e) => Err(interp.raise_exc("RegexpError", e.to_string())),
    }
}

fn match_data_class(interp: &Interp) -> crate::value::Class {
    interp.rt.borrow().class("MatchData")
}

fn build_match_data(
    interp: &mut Interp,
    re_value: &Value,
    re: &Regex,
    text: &str,
    caps: &Captures,
) -> RtResult {
    let mut values = Vec::new();
    let mut begins = Vec::new();
    let mut ends = Vec::new();
    for i in 0..caps.len() {
        match caps.get(i) {
            Some(m) => {
                values.push(Value::string(m.as_str()));
                begins.push(Value::Int(m.start() as i64));
                ends.push(Value::Int(m.end() as i64));
            }
            None => {
                values.push(Value::Nil);
                begins.push(Value::Int(-1));
                ends.push(Value::Int(-1));
            }
        }
    }
    let mut names = vec![Value::Nil];
    let mut named = Vec::new();
    let raw_names: Vec<Option<&str>> = re.capture_names().collect();
    // `capture_names` includes the implicit whole-match group on some regex
    // versions and not others; align it with the `captures` indices either way.
    let offset = if raw_names.len() == caps.len() { 0 } else { 1 };
    for (i, name) in raw_names.iter().enumerate() {
        let group = i + offset;
        if group == 0 {
            continue;
        }
        match name {
            Some(n) => {
                names.push(Value::string(*n));
                named.push((
                    Value::string(*n),
                    values.get(group).cloned().unwrap_or(Value::Nil),
                ));
            }
            None => names.push(Value::Nil),
        }
    }
    let mut ivars = HashMap::new();
    ivars.insert("@regexp".to_string(), re_value.clone());
    ivars.insert("@string".to_string(), Value::string(text));
    ivars.insert("@captures".to_string(), Value::array(values));
    ivars.insert("@begin".to_string(), Value::array(begins));
    ivars.insert("@end".to_string(), Value::array(ends));
    ivars.insert("@names".to_string(), Value::array(names));
    ivars.insert("@named".to_string(), Value::hash(named));
    Ok(Value::Obj(Rc::new(RefCell::new(ObjObj {
        frozen: false,
        class: match_data_class(interp),
        ivars,
        singleton_methods: HashMap::new(),
    }))))
}

/// Publish a match into `$~`, `$1`.., `$&`, `` $` `` and `$'`.
fn publish(interp: &mut Interp, md: &Value) {
    let Ok(o) = (if let Value::Obj(o) = md {
        Ok(o.clone())
    } else {
        Err(())
    }) else {
        return;
    };
    let (caps, begins, ends, text) = {
        let b = o.borrow();
        let arr = |k: &str| match b.ivars.get(k) {
            Some(Value::Array(a)) => a.borrow().elems.clone(),
            _ => Vec::new(),
        };
        let text = match b.ivars.get("@string") {
            Some(Value::Str(s)) => s.borrow().s.clone(),
            _ => String::new(),
        };
        (arr("@captures"), arr("@begin"), arr("@end"), text)
    };
    let mut g = interp.rt.borrow_mut();
    g.globals.insert("$~".to_string(), md.clone());
    for (i, v) in caps.iter().enumerate().skip(1) {
        g.globals.insert(format!("${i}"), v.clone());
    }
    if let Some(full) = caps.first() {
        g.globals.insert("$&".to_string(), full.clone());
    }
    let start = match begins.first() {
        Some(Value::Int(n)) if *n >= 0 => *n as usize,
        _ => 0,
    };
    let end = match ends.first() {
        Some(Value::Int(n)) if *n >= 0 => *n as usize,
        _ => text.len(),
    };
    g.globals.insert(
        "$`".to_string(),
        Value::string(text.get(..start).unwrap_or("").to_string()),
    );
    g.globals.insert(
        "$'".to_string(),
        Value::string(text.get(end..).unwrap_or("").to_string()),
    );
}

fn clear_match(interp: &mut Interp) {
    interp
        .rt
        .borrow_mut()
        .globals
        .insert("$~".to_string(), Value::Nil);
}

// ----- Regexp -------------------------------------------------------------

fn re_s_new(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let class = match &recv {
        Value::Class(c) => Some(c.clone()),
        _ => None,
    };
    let (source, base_options) = match args.first() {
        Some(v) if is_regexp(interp, v) => parts(interp, v)?,
        Some(v) => (interp.expect_str(v)?, 0),
        None => return Err(interp.argument_error("wrong number of arguments")),
    };
    let extra = match args.get(1) {
        None | Some(Value::Nil) => 0,
        Some(v) => interp.expect_int(v)?,
    };
    let options = base_options | extra;
    // Validate eagerly so a bad pattern fails at construction, not first use.
    let pat = pattern_with_flags(&source, options);
    if let Err(e) = Regex::new(&pat) {
        return Err(interp.raise_exc("RegexpError", e.to_string()));
    }
    make(interp, source, options, class)
}

fn re_s_escape(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = interp.expect_str(&arg(&args, 0))?;
    Ok(Value::string(regex::escape(&s)))
}

fn re_s_last_match(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let md = interp
        .rt
        .borrow()
        .globals
        .get("$~")
        .cloned()
        .unwrap_or(Value::Nil);
    match args.first() {
        None | Some(Value::Nil) => Ok(md),
        Some(_) => {
            if md.is_nil() {
                return Ok(Value::Nil);
            }
            let n = interp.expect_int(&args[0])?;
            md_at(interp, &md, n)
        }
    }
}

fn re_source(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let (source, _) = parts(interp, &recv)?;
    Ok(Value::string(source))
}

fn re_options(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let (_, options) = parts(interp, &recv)?;
    Ok(Value::Int(options))
}

fn re_to_s(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let (source, options) = parts(interp, &recv)?;
    let mut flags = String::new();
    if options & IGNORECASE != 0 {
        flags.push('i');
    }
    if options & MULTILINE != 0 {
        flags.push('m');
    }
    if options & EXTENDED != 0 {
        flags.push('x');
    }
    Ok(Value::string(format!("/{source}/{flags}")))
}

fn re_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let other = arg(&args, 0);
    if !is_regexp(interp, &other) {
        return Ok(Value::Bool(false));
    }
    let (a, ao) = parts(interp, &recv)?;
    let (b, bo) = parts(interp, &other)?;
    Ok(Value::Bool(a == b && ao == bo))
}

fn re_hash(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let (source, options) = parts(interp, &recv)?;
    let mut h: u64 = 17;
    for b in source.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u64);
    }
    h = h.wrapping_mul(31).wrapping_add(options as u64);
    Ok(Value::Int((h & 0x3fff_ffff) as i64))
}

fn re_casefold(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let (_, options) = parts(interp, &recv)?;
    Ok(Value::Bool(options & IGNORECASE != 0))
}

fn re_names(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let re = compiled(interp, &recv)?;
    Ok(Value::array(
        re.capture_names()
            .filter_map(|n| n.map(Value::string))
            .collect(),
    ))
}

fn re_match(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = interp.expect_str(&arg(&args, 0))?;
    let re = compiled(interp, &recv)?;
    let pos = match args.get(1) {
        Some(v) => interp.expect_int(v)?,
        None => 0,
    } as usize;
    let found = re
        .captures_at(&text, pos.min(text.len()))
        .map(|caps| build_match_data(interp, &recv, &re, &text, &caps))
        .transpose()?;
    match found {
        Some(md) => {
            publish(interp, &md);
            Ok(md)
        }
        None => {
            clear_match(interp);
            Ok(Value::Nil)
        }
    }
}

fn re_match_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = interp.expect_str(&arg(&args, 0))?;
    let re = compiled(interp, &recv)?;
    Ok(Value::Bool(re.is_match(&text)))
}

fn re_match_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = interp.expect_str(&arg(&args, 0))?;
    let re = compiled(interp, &recv)?;
    let found = re
        .captures(&text)
        .map(|caps| build_match_data(interp, &recv, &re, &text, &caps))
        .transpose()?;
    match found {
        Some(md) => {
            let idx = match &md {
                Value::Obj(o) => match o.borrow().ivars.get("@begin") {
                    Some(Value::Array(a)) => match a.borrow().elems.first() {
                        Some(Value::Int(n)) => *n,
                        _ => 0,
                    },
                    _ => 0,
                },
                _ => 0,
            };
            publish(interp, &md);
            Ok(Value::Int(idx))
        }
        None => {
            clear_match(interp);
            Ok(Value::Nil)
        }
    }
}

// ----- MatchData ----------------------------------------------------------

fn md_ivars(v: &Value) -> Option<Rc<RefCell<ObjObj>>> {
    match v {
        Value::Obj(o) => Some(o.clone()),
        _ => None,
    }
}

fn md_array(v: &Value, key: &str) -> Vec<Value> {
    match md_ivars(v) {
        Some(o) => match o.borrow().ivars.get(key) {
            Some(Value::Array(a)) => a.borrow().elems.clone(),
            _ => Vec::new(),
        },
        None => Vec::new(),
    }
}

fn group_index(v: &Value, key: &Value) -> Option<usize> {
    match key {
        Value::Int(i) => {
            let n = if *i < 0 {
                // `@captures` includes the full match, so negative indices are
                // relative to its length.
                let len = md_array(v, "@captures").len() as i64;
                len + *i
            } else {
                *i
            };
            if n >= 0 { Some(n as usize) } else { None }
        }
        Value::Str(s) => name_index(v, &s.borrow().s),
        Value::Symbol(s) => name_index(v, s),
        _ => None,
    }
}

fn name_index(v: &Value, name: &str) -> Option<usize> {
    let names = md_array(v, "@names");
    names
        .iter()
        .position(|n| matches!(n, Value::Str(s) if s.borrow().s == name))
}

fn md_at(interp: &mut Interp, md: &Value, n: i64) -> RtResult {
    let key = Value::Int(n);
    Ok(match group_index(md, &key) {
        Some(i) => md_array(md, "@captures")
            .get(i)
            .cloned()
            .unwrap_or(Value::Nil),
        None => {
            let _ = interp;
            Value::Nil
        }
    })
}

fn md_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let key = arg(&args, 0);
    if let Some(i) = group_index(&recv, &key) {
        return Ok(md_array(&recv, "@captures")
            .get(i)
            .cloned()
            .unwrap_or(Value::Nil));
    }
    match &key {
        Value::Str(s) => {
            let name = s.borrow().s.clone();
            Err(interp.raise_exc("IndexError", format!("undefined group name {name}")))
        }
        Value::Symbol(s) => {
            Err(interp.raise_exc("IndexError", format!("undefined group name {s}")))
        }
        _ => Err(interp.type_error("bad MatchData index")),
    }
}

fn md_captures(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(
        md_array(&recv, "@captures").into_iter().skip(1).collect(),
    ))
}

fn md_to_a(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::array(md_array(&recv, "@captures")))
}

fn md_size(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(md_array(&recv, "@captures").len() as i64))
}

fn md_begin(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let key = arg(&args, 0);
    Ok(match group_index(&recv, &key) {
        Some(i) => md_array(&recv, "@begin")
            .get(i)
            .cloned()
            .unwrap_or(Value::Nil),
        None => return Err(interp.type_error("bad MatchData index")),
    })
}

fn md_end(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let key = arg(&args, 0);
    Ok(match group_index(&recv, &key) {
        Some(i) => md_array(&recv, "@end")
            .get(i)
            .cloned()
            .unwrap_or(Value::Nil),
        None => return Err(interp.type_error("bad MatchData index")),
    })
}

fn md_pre_match(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = md_text(&recv);
    let start = match md_array(&recv, "@begin").first() {
        Some(Value::Int(n)) if *n >= 0 => *n as usize,
        _ => 0,
    };
    Ok(Value::string(text.get(..start).unwrap_or("").to_string()))
}

fn md_post_match(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = md_text(&recv);
    let end = match md_array(&recv, "@end").first() {
        Some(Value::Int(n)) if *n >= 0 => *n as usize,
        _ => text.len(),
    };
    Ok(Value::string(text.get(end..).unwrap_or("").to_string()))
}

fn md_text(v: &Value) -> String {
    match md_ivars(v) {
        Some(o) => match o.borrow().ivars.get("@string") {
            Some(Value::Str(s)) => s.borrow().s.clone(),
            _ => String::new(),
        },
        None => String::new(),
    }
}

fn md_string(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(md_text(&recv)))
}

fn md_regexp(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(match md_ivars(&recv) {
        Some(o) => o
            .borrow()
            .ivars
            .get("@regexp")
            .cloned()
            .unwrap_or(Value::Nil),
        None => Value::Nil,
    })
}

fn md_names(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::array(
        md_array(&recv, "@names")
            .into_iter()
            .filter(|n| !n.is_nil())
            .collect(),
    ))
}

fn md_named_captures(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(match md_ivars(&recv) {
        Some(o) => o
            .borrow()
            .ivars
            .get("@named")
            .cloned()
            .unwrap_or_else(|| Value::hash(Vec::new())),
        None => Value::hash(Vec::new()),
    })
}

// ----- String methods -----------------------------------------------------

fn regexp_arg(interp: &mut Interp, args: &[Value]) -> Result<Value, Flow> {
    let v = arg(args, 0);
    if is_regexp(interp, &v) {
        Ok(v)
    } else {
        Err(interp.type_error(format!(
            "wrong argument type {} (expected Regexp)",
            interp.describe(&v)
        )))
    }
}

fn str_match(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let pat = regexp_arg(interp, &args)?;
    re_match(interp, pat, vec![recv], None)
}

fn str_match_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let pat = regexp_arg(interp, &args)?;
    re_match_p(interp, pat, vec![recv], None)
}

fn str_match_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if !is_regexp(interp, &arg(&args, 0)) {
        // Preserve the builtin String behaviour for non-Regexp arguments.
        return super::string::s_match(interp, recv, args, None);
    }
    let pat = regexp_arg(interp, &args)?;
    re_match_index(interp, pat, vec![recv], None)
}

fn str_scan(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let text = interp.expect_str(&recv)?;
    let pat = arg(&args, 0);
    if is_regexp(interp, &pat) {
        let re = compiled(interp, &pat)?;
        let mut out = Vec::new();
        let mut last: Option<Value> = None;
        for caps in re.captures_iter(&text) {
            let md = build_match_data(interp, &pat, &re, &text, &caps)?;
            if caps.len() == 1 {
                out.push(Value::string(caps.get(0).map(|m| m.as_str()).unwrap_or("")));
            } else {
                out.push(Value::array(
                    (1..caps.len())
                        .map(|i| {
                            caps.get(i)
                                .map(|m| Value::string(m.as_str()))
                                .unwrap_or(Value::Nil)
                        })
                        .collect(),
                ));
            }
            last = Some(md);
        }
        if let Some(md) = last {
            publish(interp, &md);
        } else {
            clear_match(interp);
        }
        return Ok(Value::array(out));
    }
    let needle = interp.expect_str(&pat)?;
    let mut out = Vec::new();
    if needle.is_empty() {
        for ch in text.chars() {
            out.push(Value::string(ch.to_string()));
        }
        return Ok(Value::array(out));
    }
    let mut start = 0;
    while let Some(pos) = text[start..].find(&needle) {
        let mstart = start + pos;
        out.push(Value::string(&text[mstart..mstart + needle.len()]));
        start = mstart + needle.len();
    }
    Ok(Value::array(out))
}

fn expand_replacement(caps: &Captures, template: &str) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            None => out.push('\\'),
            Some('\\') => out.push('\\'),
            Some('0') | Some('&') => {
                if let Some(m) = caps.get(0) {
                    out.push_str(m.as_str());
                }
            }
            Some(d) if d.is_ascii_digit() => {
                let n = d.to_digit(10).unwrap() as usize;
                if let Some(m) = caps.get(n) {
                    out.push_str(m.as_str());
                }
            }
            Some('k') => {
                // \k<name>
                let mut name = String::new();
                if chars.peek() == Some(&'<') {
                    chars.next();
                    for ch in chars.by_ref() {
                        if ch == '>' {
                            break;
                        }
                        name.push(ch);
                    }
                }
                if let Some(m) = caps.name(&name) {
                    out.push_str(m.as_str());
                }
            }
            Some(other) => out.push(other),
        }
    }
    out
}

fn regexp_sub_impl(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
    global: bool,
    bang: bool,
) -> RtResult {
    if !is_regexp(interp, &arg(&args, 0)) {
        // Delegate the String/other-pattern cases.
        return match (global, bang) {
            (true, false) => super::string::s_gsub(interp, recv, args, block),
            (true, true) => super::string::s_gsub_bang(interp, recv, args, block),
            (false, false) => super::string::s_sub(interp, recv, args, block),
            (false, true) => super::string::s_sub_bang(interp, recv, args, block),
        };
    }
    let text = interp.expect_str(&recv)?;
    let pat = args[0].clone();
    let re = compiled(interp, &pat)?;
    let replacement = args.get(1).cloned();
    let mut out = String::new();
    let mut last = 0;
    let mut changed = false;
    for caps in re.captures_iter(&text) {
        let m = caps.get(0).unwrap();
        out.push_str(&text[last..m.start()]);
        let md = build_match_data(interp, &pat, &re, &text, &caps)?;
        publish(interp, &md);
        let piece = match &block {
            Some(p) => {
                let v = interp.invoke_block(p, vec![Value::string(m.as_str())])?;
                interp.to_s_value(&v)?
            }
            None => match &replacement {
                Some(Value::Hash(h)) => {
                    let key = Value::string(m.as_str());
                    let mut found = None;
                    for (k, v) in h.borrow().entries.iter() {
                        if interp.eql(k, &key)? {
                            found = Some(v.clone());
                            break;
                        }
                    }
                    match found {
                        Some(v) => interp.to_s_value(&v)?,
                        None => String::new(),
                    }
                }
                Some(v) => {
                    let tmpl = interp.to_s_value(v)?;
                    expand_replacement(&caps, &tmpl)
                }
                None => String::new(),
            },
        };
        out.push_str(&piece);
        last = m.end();
        changed = true;
        if !global {
            break;
        }
    }
    out.push_str(&text[last..]);
    if bang {
        if changed {
            check_writable(interp, &recv)?;
            if let Value::Str(s) = &recv {
                let mut b = s.borrow_mut();
                b.s = out;
                b.bytes = None;
            }
            Ok(recv)
        } else {
            Ok(Value::Nil)
        }
    } else {
        Ok(Value::string(out))
    }
}

fn str_sub(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> RtResult {
    regexp_sub_impl(interp, recv, args, block, false, false)
}
fn str_sub_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> RtResult {
    regexp_sub_impl(interp, recv, args, block, false, true)
}
fn str_gsub(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> RtResult {
    regexp_sub_impl(interp, recv, args, block, true, false)
}
fn str_gsub_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> RtResult {
    regexp_sub_impl(interp, recv, args, block, true, true)
}

fn str_split(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    block: Option<Rc<ProcObj>>,
) -> RtResult {
    if !is_regexp(interp, &arg(&args, 0)) {
        return super::string::s_split(interp, recv, args, block);
    }
    let text = interp.expect_str(&recv)?;
    let re = compiled(interp, &args[0])?;
    let limit = match args.get(1) {
        Some(v) => interp.expect_int(v)?,
        None => 0,
    };
    let mut out: Vec<String> = Vec::new();
    let mut last = 0;
    let mut pieces = 0usize;
    for caps in re.captures_iter(&text) {
        if limit > 0 && out.len() as i64 >= limit - 1 {
            break;
        }
        let m = caps.get(0).unwrap();
        out.push(text[last..m.start()].to_string());
        for i in 1..caps.len() {
            out.push(
                caps.get(i)
                    .map(|c| c.as_str().to_string())
                    .unwrap_or_default(),
            );
        }
        last = m.end();
        pieces += 1;
        if m.start() == m.end() {
            // Avoid an infinite loop on an empty match: consume one character.
            if let Some(ch) = text[last..].chars().next() {
                last += ch.len_utf8();
            }
        }
    }
    let _ = pieces;
    out.push(text[last..].to_string());
    if limit == 0 {
        while out.last().map(|s| s.is_empty()).unwrap_or(false) {
            out.pop();
        }
    }
    if text.is_empty() {
        return Ok(Value::array(Vec::new()));
    }
    Ok(Value::array(out.into_iter().map(Value::string).collect()))
}
