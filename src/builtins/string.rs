//! String and Symbol.

use std::cell::RefCell;
use std::rc::Rc;

use super::{arg, check_writable, defs, int, need_block, opt_int};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ProcObj, RtResult, StrObj, Value, inspect_string, utf8_char_len};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "String",
        &[
            ("+", s_add),
            ("*", s_mul),
            ("%", s_format),
            ("<<", s_concat_mut),
            ("concat", s_concat),
            ("==", s_eq),
            ("===", s_eq),
            ("eql?", s_eql),
            ("<=>", s_cmp),
            ("hash", s_hash),
            ("[]", s_index),
            ("[]=", s_index_set),
            ("slice", s_index),
            ("slice!", s_slice_bang),
            ("length", s_length),
            ("size", s_length),
            ("bytesize", s_bytesize),
            ("empty?", s_empty),
            ("to_s", s_self),
            ("to_str", s_self),
            ("inspect", s_inspect),
            ("upcase", s_upcase),
            ("upcase!", s_upcase_bang),
            ("downcase", s_downcase),
            ("downcase!", s_downcase_bang),
            ("capitalize", s_capitalize),
            ("capitalize!", s_capitalize_bang),
            ("swapcase", s_swapcase),
            ("swapcase!", s_swapcase_bang),
            ("strip", s_strip),
            ("strip!", s_strip_bang),
            ("lstrip", s_lstrip),
            ("lstrip!", s_lstrip_bang),
            ("rstrip", s_rstrip),
            ("rstrip!", s_rstrip_bang),
            ("chomp", s_chomp),
            ("chomp!", s_chomp_bang),
            ("chop", s_chop),
            ("chop!", s_chop_bang),
            ("include?", s_include),
            ("start_with?", s_start_with),
            ("end_with?", s_end_with),
            ("index", s_index_of),
            ("rindex", s_rindex),
            ("split", s_split),
            ("chars", s_chars),
            ("bytes", s_bytes),
            ("lines", s_lines),
            ("each_char", s_each_char),
            ("each_byte", s_each_byte),
            ("each_line", s_each_line),
            ("each_line!", s_each_line),
            ("to_i", s_to_i),
            ("to_f", s_to_f),
            ("to_sym", s_to_sym),
            ("intern", s_to_sym),
            ("hex", s_hex),
            ("oct", s_oct),
            ("reverse", s_reverse),
            ("reverse!", s_reverse_bang),
            ("sub", s_sub),
            ("sub!", s_sub_bang),
            ("gsub", s_gsub),
            ("gsub!", s_gsub_bang),
            ("replace", s_replace),
            ("clear", s_clear),
            ("initialize", s_initialize),
            ("initialize_copy", s_initialize_copy),
            ("insert", s_insert),
            ("prepend", s_prepend),
            ("tr", s_tr),
            ("delete", s_delete),
            ("squeeze", s_squeeze),
            ("count", s_count),
            ("ord", s_ord),
            ("chr", s_chr),
            ("succ", s_succ),
            ("next", s_succ),
            ("center", s_center),
            ("ljust", s_ljust),
            ("rjust", s_rjust),
            ("casecmp", s_casecmp),
            ("casecmp?", s_casecmp_p),
            ("=~", s_match),
            ("ascii_only?", s_ascii_only),
            ("valid_encoding?", s_valid_encoding),
            ("encoding", s_encoding),
            ("force_encoding", s_self),
            ("b", s_self),
            ("byteslice", s_byteslice),
            ("bytesplice", s_bytesplice),
            ("byteindex", s_byteindex),
            ("byterindex", s_byterindex),
            ("getbyte", s_getbyte),
            ("setbyte", s_setbyte),
            ("delete_prefix", s_delete_prefix),
            ("delete_suffix", s_delete_suffix),
            ("partition", s_partition),
            ("rpartition", s_rpartition),
            ("freeze", s_freeze),
            ("frozen?", s_frozen),
            ("dup", s_dup),
        ],
    );
    defs(
        rt,
        "Symbol",
        &[
            ("to_s", y_to_s),
            ("id2name", y_to_s),
            ("name", y_to_s),
            ("to_sym", y_self),
            ("inspect", y_inspect),
            ("length", y_length),
            ("size", y_length),
            ("==", y_eq),
            ("eql?", y_eq),
            ("<=>", y_cmp),
            ("upcase", y_upcase),
            ("downcase", y_downcase),
            ("capitalize", y_capitalize),
            ("swapcase", y_swapcase),
            ("succ", y_succ),
            ("next", y_succ),
            ("to_proc", y_to_proc),
            ("=~", s_match),
            ("[]", y_index),
            ("casecmp", y_casecmp),
            ("casecmp?", y_casecmp_p),
            ("empty?", y_empty),
        ],
    );
}

// ----- helpers -----------------------------------------------------------

fn s_of(v: &Value) -> String {
    match v {
        Value::Str(s) => s.borrow().s.clone(),
        Value::Symbol(s) => s.to_string(),
        _ => String::new(),
    }
}

fn new_str(s: String) -> Value {
    Value::string(s)
}

fn as_string(v: Value) -> String {
    s_of(&v)
}

fn mutate(interp: &mut Interp, recv: &Value, new: String) -> RtResult {
    check_writable(interp, recv)?;
    if let Value::Str(s) = recv {
        s.borrow_mut().s = new;
        Ok(recv.clone())
    } else {
        Err(interp.type_error("expected String"))
    }
}

fn replace_result(interp: &mut Interp, recv: &Value, new: String, changed: bool) -> RtResult {
    if changed {
        mutate(interp, recv, new)
    } else {
        Ok(Value::Nil)
    }
}

// ----- basic methods -----------------------------------------------------

fn check_str_arg(interp: &mut Interp, v: &Value) -> Result<String, Flow> {
    match v {
        Value::Str(s) => Ok(s.borrow().s.clone()),
        _ => Err(interp.type_error(format!(
            "no implicit conversion of {} into String",
            interp.describe(v)
        ))),
    }
}

fn s_add(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = check_str_arg(interp, &recv)?;
    let b = check_str_arg(interp, &arg(&args, 0))?;
    interp.check_string_size(a.len().saturating_add(b.len()))?;
    Ok(new_str(a + &b))
}
fn s_mul(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = check_str_arg(interp, &recv)?;
    let n = match args.first() {
        Some(v) => str_int(interp, v)?,
        None => return Err(interp.type_error("no implicit conversion of nil into Integer")),
    };
    if n < 0 {
        return Err(interp.argument_error("negative argument"));
    }
    if (n as usize).saturating_mul(a.len()) > 100_000_000 {
        return Err(interp.raise_exc("RangeError", "argument too big"));
    }
    interp.check_string_size((n as usize).saturating_mul(a.len()))?;
    Ok(new_str(a.repeat(n as usize)))
}
fn s_format(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let fmt = check_str_arg(interp, &recv)?;
    let list: Vec<Value> = if args.len() == 1 {
        match &args[0] {
            Value::Array(a) => a.borrow().elems.clone(),
            other => vec![other.clone()],
        }
    } else {
        args
    };
    Ok(new_str(sprintf(interp, &fmt, &list)?))
}
fn s_concat_mut(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let mut s = check_str_arg(interp, &recv)?;
    let mut total = s.len();
    for a in &args {
        match a {
            Value::Int(i) => {
                total += 1;
                interp.check_string_size(total)?;
                if let Some(c) = char::from_u32((*i & 0xff) as u32) {
                    s.push(c);
                }
            }
            _ => {
                let part = check_str_arg(interp, a)?;
                total = total.saturating_add(part.len());
                interp.check_string_size(total)?;
                s.push_str(&part);
            }
        }
    }
    mutate(interp, &recv, s)
}
fn s_concat(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    s_concat_mut(interp, recv, args, b)
}
fn s_self(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(recv)
}
fn s_dup(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    // `dup` keeps the value's class and instance variables but drops singleton
    // methods.
    match &recv {
        Value::Str(s) => {
            let b = s.borrow();
            Ok(Value::Str(Rc::new(RefCell::new(StrObj {
                s: b.s.clone(),
                frozen: false,
                class: b.class.clone(),
                singleton_methods: std::collections::HashMap::new(),
                ivars: b.ivars.clone(),
                bytes: b.bytes.clone(),
            }))))
        }
        _ => Ok(recv),
    }
}
fn s_freeze(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Str(s) = &recv {
        s.borrow_mut().frozen = true;
    }
    Ok(recv)
}

fn s_frozen(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(match &recv {
        Value::Str(s) => s.borrow().frozen,
        _ => false,
    }))
}
fn s_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = check_str_arg(interp, &recv)?;
    Ok(Value::Bool(match arg(&args, 0) {
        Value::Str(s) => s.borrow().s == a,
        _ => false,
    }))
}
fn s_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    s_eq(interp, recv, args, b)
}
fn s_cmp(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = check_str_arg(interp, &recv)?;
    Ok(match arg(&args, 0) {
        Value::Str(s) => {
            let b = s.borrow().s.clone();
            Value::Int(match a.cmp(&b) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }
        _ => Value::Nil,
    })
}
fn s_hash(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = check_str_arg(interp, &recv)?;
    let mut h: u64 = 1469598103934665603;
    for b in a.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    Ok(Value::Int((h & 0x3fff_ffff) as i64))
}
fn str_bytes(interp: &mut Interp, v: &Value) -> Result<Vec<u8>, Flow> {
    match v {
        Value::Str(s) => Ok(s.borrow().raw_bytes()),
        _ => Err(interp.type_error(format!(
            "no implicit conversion of {} into String",
            v.type_name()
        ))),
    }
}

fn char_slices(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let n = utf8_char_len(bytes, i);
        out.push((i, i + n));
        i += n;
    }
    out
}

fn bytes_value(bytes: &[u8]) -> Value {
    Value::string_from_bytes(bytes.to_vec())
}

fn s_length(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(Value::Int(char_slices(&raw).len() as i64))
}
fn s_bytesize(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(Value::Int(raw.len() as i64))
}
fn s_empty(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(Value::Bool(raw.is_empty()))
}
fn s_inspect(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(new_str(inspect_bytes(&raw)))
}

fn inspect_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('"');
    let mut i = 0;
    while i < bytes.len() {
        let n = utf8_char_len(bytes, i);
        if n == 1 && bytes[i] >= 0x80 {
            out.push_str(&format!("\\x{:02X}", bytes[i]));
            i += 1;
            continue;
        }
        if let Ok(ch) = std::str::from_utf8(&bytes[i..i + n])
            && let Some(c) = ch.chars().next()
        {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                '\u{0}' => out.push_str("\\x00"),
                c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                    out.push_str(&format!("\\x{:02X}", c as u32));
                }
                c => out.push(c),
            }
        }
        i += n;
    }
    out.push('"');
    out
}

fn char_index(len: usize, i: i64) -> Option<usize> {
    if i >= 0 {
        let i = i as usize;
        if i < len { Some(i) } else { None }
    } else {
        let idx = len as i64 + i;
        if idx >= 0 && idx < len as i64 {
            Some(idx as usize)
        } else {
            None
        }
    }
}

/// Coerce an index/count argument: Integers as-is, Floats truncated.
fn str_int(interp: &mut Interp, v: &Value) -> Result<i64, Flow> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Float(f) => {
            if !f.is_finite() || *f >= (i64::MAX as f64) || *f <= (i64::MIN as f64) {
                Err(interp.raise_exc("RangeError", "float value is out of range"))
            } else {
                Ok(f.trunc() as i64)
            }
        }
        other => Err(interp.type_error(format!(
            "no implicit conversion of {} into Integer",
            other.type_name()
        ))),
    }
}

/// Bounds for a character range slice. `None` means the range names no
/// position (the reader returns nil, the writer raises IndexError).
fn string_range_bounds(len: usize, r: &crate::value::RangeObj) -> Option<(usize, usize)> {
    let b = match &r.begin {
        Value::Nil => 0i64,
        Value::Int(i) => *i,
        _ => return None,
    };
    let start = if b < 0 { len as i64 + b } else { b };
    if start < 0 || start > len as i64 {
        return None;
    }
    let e = match &r.end {
        Value::Nil => len as i64 - if r.exclude_end { 0 } else { 1 },
        Value::Int(i) => *i,
        _ => return None,
    };
    let mut end = if e < 0 { len as i64 + e } else { e };
    if !r.exclude_end {
        end = end.saturating_add(1);
    }
    let end = end.max(0).min(len as i64);
    let start = start as usize;
    let end = end as usize;
    Some((start, end.max(start)))
}

fn range_bounds(
    interp: &mut Interp,
    len: usize,
    r: &crate::value::RangeObj,
) -> Result<(usize, usize), Flow> {
    let b = match &r.begin {
        Value::Nil => 0i64,
        v => interp.expect_int(v)?,
    };
    let e = match &r.end {
        Value::Nil => len as i64 - if r.exclude_end { 0 } else { 1 },
        v => interp.expect_int(v)?,
    };
    let start = if b < 0 { len as i64 + b } else { b };
    let mut end = if e < 0 { len as i64 + e } else { e };
    if !r.exclude_end {
        end += 1;
    }
    let start = start.max(0).min(len as i64) as usize;
    let end = end.max(0).min(len as i64) as usize;
    if end < start {
        Ok((start, start))
    } else {
        Ok((start, end))
    }
}

fn slice_char_range(raw: &[u8], chars: &[(usize, usize)], s: usize, e: usize) -> Vec<u8> {
    let sb = chars.get(s).map(|c| c.0).unwrap_or(raw.len());
    let eb = chars.get(e).map(|c| c.0).unwrap_or(raw.len());
    raw[sb..eb.max(sb)].to_vec()
}

fn s_index(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    let chars = char_slices(&raw);
    match args.first() {
        Some(Value::Int(_)) | Some(Value::Float(_)) => {
            let i = str_int(interp, &args[0])?;
            let idx = if i < 0 {
                let t = chars.len() as i64 + i;
                if t >= 0 { Some(t as usize) } else { None }
            } else if (i as usize) <= chars.len() {
                Some(i as usize)
            } else {
                None
            };
            if args.len() > 1 {
                let n = str_int(interp, &args[1])?;
                match idx {
                    Some(i2) if i2 <= chars.len() && n >= 0 => {
                        let end = (i2 + n as usize).min(chars.len());
                        Ok(bytes_value(&slice_char_range(&raw, &chars, i2, end)))
                    }
                    _ => Ok(Value::Nil),
                }
            } else {
                match idx {
                    Some(i2) if i2 < chars.len() => Ok(bytes_value(&raw[chars[i2].0..chars[i2].1])),
                    _ => Ok(Value::Nil),
                }
            }
        }
        Some(Value::Range(r)) => match string_range_bounds(chars.len(), r) {
            Some((s, e)) => Ok(bytes_value(&slice_char_range(&raw, &chars, s, e))),
            None => Ok(Value::Nil),
        },
        Some(Value::Str(pat)) => {
            let p = pat.borrow().raw_bytes();
            if p.is_empty() {
                return Ok(bytes_value(&[]));
            }
            Ok(if raw.windows(p.len()).any(|w| w == p.as_slice()) {
                bytes_value(&p)
            } else {
                Value::Nil
            })
        }
        Some(v) => Err(interp.type_error(format!(
            "no implicit conversion of {} into Integer",
            v.type_name()
        ))),
        None => Err(interp.argument_error("wrong number of arguments (given 0, expected 1..2)")),
    }
}

fn char_index_set(len: usize, i: i64) -> Option<usize> {
    if i < 0 {
        let t = len as i64 + i;
        if t >= 0 && t < len as i64 {
            Some(t as usize)
        } else {
            None
        }
    } else if (i as usize) <= len {
        Some(i as usize)
    } else {
        None
    }
}

fn s_index_set(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    if args.len() < 2 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 2..3)",
            args.len()
        )));
    }
    let value_v = arg(&args, args.len() - 1);
    let value = match &value_v {
        Value::Str(s) => s.borrow().s.clone(),
        other => {
            return Err(interp.type_error(format!(
                "no implicit conversion of {} into String",
                other.type_name()
            )));
        }
    };
    let a = check_str_arg(interp, &recv)?;
    let mut chars: Vec<char> = a.chars().collect();
    match args.first() {
        Some(Value::Int(_)) | Some(Value::Float(_)) => {
            let i = str_int(interp, &args[0])?;
            let idx = match char_index_set(chars.len(), i) {
                Some(i) => i,
                None => return Err(interp.raise_exc("IndexError", "index out of string")),
            };
            let n = if args.len() > 2 {
                let n = str_int(interp, &args[1])?;
                if n < 0 {
                    return Err(interp.raise_exc("IndexError", "negative length"));
                }
                (idx + n as usize).min(chars.len()) - idx
            } else if idx == chars.len() {
                0
            } else {
                1
            };
            chars.splice(idx..idx + n, value.chars());
        }
        Some(Value::Range(r)) => {
            let (s, e) = match string_range_bounds(chars.len(), r) {
                Some(b) => b,
                None => return Err(interp.raise_exc("IndexError", "index out of string")),
            };
            chars.splice(s..e, value.chars());
        }
        Some(Value::Str(pat)) => {
            let p = pat.borrow().s.clone();
            if let Some(pos) = a.find(&p) {
                let s = a[..pos].to_string() + &value + &a[pos + p.len()..];
                mutate(interp, &recv, s)?;
                return Ok(value_v);
            } else {
                return Err(interp.raise_exc("IndexError", "string not matched"));
            }
        }
        Some(_) => return Err(interp.type_error("bad index")),
        None => return Err(interp.argument_error("wrong number of arguments")),
    }
    mutate(interp, &recv, chars.into_iter().collect())?;
    Ok(value_v)
}

fn s_slice_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let got = s_index(interp, recv.clone(), args.clone(), None)?;
    if got.is_nil() {
        return Ok(Value::Nil);
    }
    let a = check_str_arg(interp, &recv)?;
    let chars: Vec<char> = a.chars().collect();
    let (s, e) = match args.first() {
        Some(Value::Int(_)) => {
            let i = int(interp, &args, 0)?;
            let idx = match char_index(chars.len(), i) {
                Some(i) => i,
                None => return Ok(Value::Nil),
            };
            if args.len() > 1 {
                let n = int(interp, &args, 1)?;
                (idx, (idx + n.max(0) as usize).min(chars.len()))
            } else {
                (idx, idx + 1)
            }
        }
        Some(Value::Range(r)) => range_bounds(interp, chars.len(), r)?,
        _ => (0, 0),
    };
    let mut c2 = chars;
    c2.drain(s..e);
    mutate(interp, &recv, c2.into_iter().collect())?;
    Ok(got)
}

fn titlecase_char(c: char) -> String {
    match c {
        'ǆ' => "ǅ".into(),
        'ǉ' => "ǈ".into(),
        'ǌ' => "ǋ".into(),
        'ǳ' => "ǲ".into(),
        'ﬀ' => "Ff".into(),
        'ﬁ' => "Fi".into(),
        'ﬂ' => "Fl".into(),
        'ﬃ' => "Ffi".into(),
        'ﬄ' => "Ffl".into(),
        'ﬅ' | 'ﬆ' => "St".into(),
        c if (0x10D0..=0x10FF).contains(&(c as u32)) => c.to_string(),
        _ => c.to_uppercase().collect(),
    }
}

fn lower_string(s: &str) -> String {
    // mruby maps capital sigma unconditionally to σ (no word-final ς).
    s.to_lowercase().replace('ς', "σ")
}

fn case_source(interp: &mut Interp, recv: &Value) -> Result<String, Flow> {
    match recv {
        Value::Str(s) => {
            let b = s.borrow();
            if b.bytes.is_some() {
                return Err(interp.argument_error("input string invalid"));
            }
            Ok(b.s.clone())
        }
        _ => Err(interp.type_error("expected String")),
    }
}

fn s_upcase(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = case_source(interp, &recv)?;
    Ok(new_str(s.to_uppercase()))
}
fn s_downcase(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = case_source(interp, &recv)?;
    Ok(new_str(lower_string(&s)))
}
fn s_capitalize(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = case_source(interp, &recv)?;
    let mut chars = s.chars();
    let out = match chars.next() {
        Some(c) => titlecase_char(c) + &lower_string(chars.as_str()),
        None => String::new(),
    };
    Ok(new_str(out))
}
fn s_swapcase(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = case_source(interp, &recv)?;
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_uppercase() {
                lower_string(&c.to_string())
            } else if c.is_lowercase() {
                c.to_uppercase().collect::<String>()
            } else {
                c.to_string()
            }
        })
        .collect();
    Ok(new_str(out))
}
fn s_upcase_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let old = case_source(interp, &recv)?;
    let new = old.to_uppercase();
    replace_result(interp, &recv, new.clone(), new != old)
}
fn s_downcase_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let old = case_source(interp, &recv)?;
    let new = lower_string(&old);
    replace_result(interp, &recv, new.clone(), new != old)
}
fn s_capitalize_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let old = case_source(interp, &recv)?;
    let new = as_string(s_capitalize(interp, recv.clone(), Vec::new(), None)?);
    replace_result(interp, &recv, new.clone(), new != old)
}
fn s_swapcase_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let old = case_source(interp, &recv)?;
    let new = as_string(s_swapcase(interp, recv.clone(), Vec::new(), None)?);
    replace_result(interp, &recv, new.clone(), new != old)
}

fn strip_chars() -> &'static [char] {
    &['\0', '\t', '\n', '\u{b}', '\u{c}', '\r', ' ']
}

fn s_strip(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(s.trim_matches(strip_chars()).to_string()))
}
fn s_lstrip(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(s.trim_start_matches(strip_chars()).to_string()))
}
fn s_rstrip(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(s.trim_end_matches(strip_chars()).to_string()))
}
fn s_strip_bang(
    interp: &mut Interp,
    recv: Value,
    a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let old = check_str_arg(interp, &recv)?;
    let new = as_string(s_strip(interp, recv.clone(), a, b)?);
    replace_result(interp, &recv, new.clone(), new != old)
}
fn s_lstrip_bang(
    interp: &mut Interp,
    recv: Value,
    a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let old = check_str_arg(interp, &recv)?;
    let new = as_string(s_lstrip(interp, recv.clone(), a, b)?);
    replace_result(interp, &recv, new.clone(), new != old)
}
fn s_rstrip_bang(
    interp: &mut Interp,
    recv: Value,
    a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let old = check_str_arg(interp, &recv)?;
    let new = as_string(s_rstrip(interp, recv.clone(), a, b)?);
    replace_result(interp, &recv, new.clone(), new != old)
}

fn chomp_string(s: &str, suffix: Option<&str>) -> String {
    if let Some(suf) = suffix {
        if !suf.is_empty() && s.ends_with(suf) {
            return s[..s.len() - suf.len()].to_string();
        }
        return s.to_string();
    }
    if let Some(stripped) = s.strip_suffix("\r\n") {
        stripped.to_string()
    } else if let Some(stripped) = s.strip_suffix('\n') {
        stripped.to_string()
    } else if let Some(stripped) = s.strip_suffix('\r') {
        stripped.to_string()
    } else {
        s.to_string()
    }
}
fn s_chomp(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let suf = args.first().map(s_of);
    Ok(new_str(chomp_string(&s, suf.as_deref())))
}
fn s_chomp_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let old = check_str_arg(interp, &recv)?;
    let new = as_string(s_chomp(interp, recv.clone(), args, None)?);
    replace_result(interp, &recv, new.clone(), new != old)
}
fn chop_bytes(raw: &[u8]) -> Vec<u8> {
    if raw.ends_with(b"\r\n") {
        raw[..raw.len() - 2].to_vec()
    } else {
        let chars = char_slices(raw);
        match chars.last() {
            Some(&(start, _)) => raw[..start].to_vec(),
            None => Vec::new(),
        }
    }
}
fn s_chop(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(bytes_value(&chop_bytes(&raw)))
}
fn s_chop_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let old = str_bytes(interp, &recv)?;
    let new = chop_bytes(&old);
    let changed = new != old;
    if changed {
        mutate_bytes(interp, &recv, new)
    } else {
        Ok(Value::Nil)
    }
}

fn s_include(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let needle = check_str_arg(interp, &arg(&args, 0))?;
    Ok(Value::Bool(s.contains(&needle)))
}
fn s_start_with(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    for a in &args {
        match a {
            Value::Str(p) => {
                if s.starts_with(&p.borrow().s) {
                    return Ok(Value::Bool(true));
                }
            }
            _ => return Err(interp.type_error("no implicit conversion into String")),
        }
    }
    Ok(Value::Bool(args.is_empty()))
}
fn s_end_with(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    for a in &args {
        match a {
            Value::Str(p) => {
                if s.ends_with(&p.borrow().s) {
                    return Ok(Value::Bool(true));
                }
            }
            _ => return Err(interp.type_error("no implicit conversion into String")),
        }
    }
    Ok(Value::Bool(args.is_empty()))
}
fn s_index_of(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.is_empty() {
        return Err(interp.argument_error("wrong number of arguments (given 0, expected 1..2)"));
    }
    let raw = str_bytes(interp, &recv)?;
    let needle = str_bytes(interp, &args[0])?;
    if std::str::from_utf8(&needle).is_err() {
        return Ok(Value::Nil);
    }
    let slices = char_slices(&raw);
    let off = if args.len() > 1 {
        str_int(interp, &args[1])?
    } else {
        0
    };
    let start = if off < 0 {
        slices.len() as i64 + off
    } else {
        off
    };
    if start < 0 || start > slices.len() as i64 {
        return Ok(Value::Nil);
    }
    let start = start as usize;
    let start_byte = if start == slices.len() {
        raw.len()
    } else {
        slices[start].0
    };
    let found = if needle.is_empty() {
        Some(start_byte)
    } else {
        raw[start_byte..]
            .windows(needle.len())
            .position(|w| w == needle.as_slice())
            .map(|i| start_byte + i)
    };
    match found {
        Some(byte_pos) => {
            let char_pos = start + char_slices(&raw[start_byte..byte_pos]).len();
            Ok(Value::Int(char_pos as i64))
        }
        None => Ok(Value::Nil),
    }
}
fn s_rindex(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if args.is_empty() {
        return Err(interp.argument_error("wrong number of arguments (given 0, expected 1..2)"));
    }
    let raw = str_bytes(interp, &recv)?;
    let needle = str_bytes(interp, &args[0])?;
    if std::str::from_utf8(&needle).is_err() {
        return Ok(Value::Nil);
    }
    let slices = char_slices(&raw);
    let len = slices.len();
    let pos = if args.len() > 1 {
        str_int(interp, &args[1])?
    } else {
        len as i64
    };
    let start_max = if pos < 0 {
        len as i64 + pos
    } else {
        pos.min(len as i64)
    };
    if start_max < 0 {
        return Ok(Value::Nil);
    }
    let start_max = start_max as usize;
    if needle.is_empty() {
        return Ok(Value::Int(start_max as i64));
    }
    let nlen = char_slices(&needle).len();
    let mut best = None;
    for i in 0..=start_max {
        if i + nlen > len {
            break;
        }
        let sb = slices[i].0;
        let eb = slices[i + nlen - 1].1;
        if raw[sb..eb] == needle[..] {
            best = Some(i);
        }
    }
    Ok(match best {
        Some(i) => Value::Int(i as i64),
        None => Value::Nil,
    })
}

fn split_string(s: &str, sep: Option<&str>, limit: i64) -> Vec<String> {
    let mut out = Vec::new();
    match sep {
        None => {
            for part in s.split_whitespace() {
                out.push(part.to_string());
                if limit > 0 && out.len() as i64 >= limit {
                    break;
                }
            }
        }
        Some("") => {
            for c in s.chars() {
                out.push(c.to_string());
                if limit > 0 && out.len() as i64 >= limit {
                    break;
                }
            }
        }
        Some(sep) => {
            if limit == 1 {
                return vec![s.to_string()];
            }
            let mut rest = s;
            while let Some(pos) = rest.find(sep) {
                if limit > 0 && out.len() as i64 == limit - 1 {
                    break;
                }
                out.push(rest[..pos].to_string());
                rest = &rest[pos + sep.len()..];
            }
            out.push(rest.to_string());
            if limit >= 0 {
                while out.last().map(|x| x.is_empty()).unwrap_or(false) {
                    out.pop();
                }
            }
        }
    }
    out
}
pub(crate) fn s_split(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let sep = match args.first() {
        None | Some(Value::Nil) => None,
        Some(Value::Str(p)) => Some(p.borrow().s.clone()),
        Some(_) => return Err(interp.type_error("separator must be a String")),
    };
    let limit = opt_int(interp, &args, 1, 0)?;
    Ok(Value::array(
        split_string(&s, sep.as_deref(), limit)
            .into_iter()
            .map(Value::string)
            .collect(),
    ))
}
fn s_chars(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(Value::array(
        char_slices(&raw)
            .into_iter()
            .map(|(s, e)| bytes_value(&raw[s..e]))
            .collect(),
    ))
}
fn s_bytes(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    Ok(Value::array(
        raw.into_iter().map(|b| Value::Int(b as i64)).collect(),
    ))
}
fn s_lines(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let sep = match args.first() {
        None | Some(Value::Nil) => "\n".to_string(),
        Some(Value::Str(p)) => p.borrow().s.clone(),
        Some(_) => return Err(interp.type_error("separator must be a String")),
    };
    Ok(Value::array(
        lines_of(&s, &sep).into_iter().map(Value::string).collect(),
    ))
}
fn lines_of(s: &str, sep: &str) -> Vec<String> {
    if sep.is_empty() {
        return s.chars().map(|c| c.to_string()).collect();
    }
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(pos) = rest.find(sep) {
            let end = pos + sep.len();
            out.push(rest[..end].to_string());
            rest = &rest[end..];
        } else {
            out.push(rest.to_string());
            break;
        }
    }
    out
}
fn s_each_char(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    let parts: Vec<Value> = char_slices(&raw)
        .into_iter()
        .map(|(s, e)| bytes_value(&raw[s..e]))
        .collect();
    if b.is_none() {
        return Ok(Value::array(parts));
    }
    let p = need_block(interp, &b)?;
    for c in parts {
        match interp.invoke_block(&p, vec![c]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn s_each_byte(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    if b.is_none() {
        return Ok(Value::array(
            s.bytes().map(|x| Value::Int(x as i64)).collect(),
        ));
    }
    let p = need_block(interp, &b)?;
    for byte in s.bytes() {
        match interp.invoke_block(&p, vec![Value::Int(byte as i64)]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}
fn s_each_line(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let sep = match args.first() {
        None | Some(Value::Nil) => "\n".to_string(),
        Some(Value::Str(p)) => p.borrow().s.clone(),
        Some(_) => return Err(interp.type_error("separator must be a String")),
    };
    let lines = lines_of(&s, &sep);
    let p = match b {
        Some(p) => p,
        None => return Ok(Value::array(lines.into_iter().map(Value::string).collect())),
    };
    for line in lines {
        match interp.invoke_block(&p, vec![Value::string(line)]) {
            Ok(_) | Err(Flow::Next(_)) => {}
            Err(Flow::Break(v)) => return Ok(v),
            Err(e) => return Err(e),
        }
    }
    Ok(recv)
}

fn parse_int_prefix(s: &str, base: i64) -> Option<i64> {
    let t = s.trim_start();
    let mut chars = t.chars().peekable();
    let mut sign = 1i64;
    if let Some(c) = chars.peek() {
        if *c == '-' {
            sign = -1;
            chars.next();
        } else if *c == '+' {
            chars.next();
        }
    }
    let mut radix = base;
    if radix == 0 {
        let rest: String = chars.clone().collect();
        if rest.starts_with("0x") || rest.starts_with("0X") {
            radix = 16;
            chars.next();
            chars.next();
        } else if rest.starts_with("0b") || rest.starts_with("0B") {
            radix = 2;
            chars.next();
            chars.next();
        } else if rest.starts_with("0o") || rest.starts_with("0O") {
            radix = 8;
            chars.next();
            chars.next();
        } else if rest.len() > 1 && rest.starts_with('0') {
            radix = 8;
        } else {
            radix = 10;
        }
    } else if radix == 16 {
        let rest: String = chars.clone().collect();
        if rest.starts_with("0x") || rest.starts_with("0X") {
            chars.next();
            chars.next();
        }
    }
    let mut digits = String::new();
    let mut prev_underscore = false;
    for c in chars {
        if c == '_' {
            if digits.is_empty() || prev_underscore {
                break;
            }
            prev_underscore = true;
            continue;
        }
        if c.is_digit(radix as u32) {
            digits.push(c);
            prev_underscore = false;
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return Some(0);
    }
    i64::from_str_radix(&digits, radix as u32)
        .ok()
        .map(|n| n * sign)
}
fn s_to_i(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let base = opt_int(interp, &args, 0, 0)?;
    Ok(Value::Int(parse_int_prefix(&s, base).unwrap_or(0)))
}
fn s_to_f(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    // Only an underscore between two digits is part of the number; anything
    // else ends it.
    let skip_underscore = |i: usize, seen_digit: bool| -> bool {
        seen_digit && b.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false)
    };
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        out.push(b[i] as char);
        i += 1;
    }
    let mut seen_digit = false;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            out.push(c as char);
            seen_digit = true;
            i += 1;
        } else if c == b'_' && skip_underscore(i, seen_digit) {
            i += 1;
        } else {
            break;
        }
    }
    if i < b.len() && b[i] == b'.' {
        out.push('.');
        i += 1;
        let mut frac_digit = false;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_digit() {
                out.push(c as char);
                frac_digit = true;
                seen_digit = true;
                i += 1;
            } else if c == b'_' && skip_underscore(i, frac_digit) {
                i += 1;
            } else {
                break;
            }
        }
    }
    if seen_digit && i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let mut exp = String::from("e");
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            exp.push(b[i] as char);
            i += 1;
        }
        let mut exp_digit = false;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_digit() {
                exp.push(c as char);
                exp_digit = true;
                i += 1;
            } else if c == b'_' && skip_underscore(i, exp_digit) {
                i += 1;
            } else {
                break;
            }
        }
        if exp_digit {
            out.push_str(&exp);
        }
    }
    Ok(Value::Float(out.parse::<f64>().unwrap_or(0.0)))
}
fn s_to_sym(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::symbol(check_str_arg(interp, &recv)?))
}
fn s_hex(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(Value::Int(parse_int_prefix(&s, 16).unwrap_or(0)))
}
fn s_oct(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(Value::Int(parse_int_prefix(&s, 8).unwrap_or(0)))
}

fn s_reverse(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(s.chars().rev().collect()))
}
fn s_reverse_bang(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    mutate(interp, &recv, s.chars().rev().collect())
}

fn replacement_text(template: &str, matched: &str, pre: &str, post: &str) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('0') | Some('&') => out.push_str(matched),
                Some(d @ '1'..='9') => {
                    let _ = d;
                    // String patterns have no capture groups.
                }
                Some('`') => out.push_str(pre),
                Some('\'') => out.push_str(post),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn sub_impl(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
    global: bool,
    bang: bool,
) -> RtResult {
    if args.is_empty() || args.len() > 2 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 1..2)",
            args.len()
        )));
    }
    let s = check_str_arg(interp, &recv)?;
    let pattern = match arg(&args, 0) {
        Value::Str(p) => p.borrow().s.clone(),
        Value::Nil => return if bang { Ok(Value::Nil) } else { Ok(new_str(s)) },
        _ => return Err(interp.type_error("pattern must be a String (regexp is not implemented)")),
    };
    if b.is_none() && args.len() < 2 {
        return Err(interp.argument_error("wrong number of arguments (given 1, expected 2)"));
    }
    let template = if b.is_none() {
        s_of(&arg(&args, 1))
    } else {
        String::new()
    };
    let mut out = String::new();
    let mut changed = false;
    let mut last = 0usize;
    let push_match = |interp: &mut Interp,
                      out: &mut String,
                      matched: &str,
                      pre: &str,
                      post: &str|
     -> Result<(), Flow> {
        let rep = if let Some(p) = &b {
            let r = interp.invoke_block(p, vec![Value::string(matched)])?;
            interp.to_s_value(&r)?
        } else {
            replacement_text(&template, matched, pre, post)
        };
        out.push_str(&rep);
        Ok(())
    };
    if pattern.is_empty() {
        let mut positions: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
        positions.push(s.len());
        for (n, &pos) in positions.iter().enumerate() {
            let pre = &s[..pos];
            let post = &s[pos..];
            push_match(interp, &mut out, "", pre, post)?;
            changed = true;
            if !global {
                out.push_str(post);
                break;
            }
            if let Some(c) = s[pos..].chars().next() {
                out.push(c);
            }
            let _ = n;
        }
    } else {
        loop {
            if let Some(rel) = s[last..].find(&pattern) {
                let mstart = last + rel;
                out.push_str(&s[last..mstart]);
                let mend = mstart + pattern.len();
                push_match(interp, &mut out, &s[mstart..mend], &s[..mstart], &s[mend..])?;
                changed = true;
                last = mend;
                if !global {
                    break;
                }
            } else {
                break;
            }
        }
        out.push_str(&s[last..]);
    }
    if bang {
        replace_result(interp, &recv, out, changed)
    } else {
        Ok(new_str(out))
    }
}

pub(crate) fn s_sub(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    sub_impl(interp, recv, args, b, false, false)
}
pub(crate) fn s_sub_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    sub_impl(interp, recv, args, b, false, true)
}
pub(crate) fn s_gsub(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    sub_impl(interp, recv, args, b, true, false)
}
pub(crate) fn s_gsub_bang(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    sub_impl(interp, recv, args, b, true, true)
}

fn s_initialize(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    if let Value::Str(s) = &recv {
        let content = match args.first() {
            None | Some(Value::Nil) => String::new(),
            Some(v) => interp.to_s_value(v)?,
        };
        s.borrow_mut().s = content;
    }
    Ok(Value::Nil)
}

fn s_initialize_copy(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let src = str_bytes(interp, &arg(&args, 0))?;
    mutate_bytes(interp, &recv, src)
}

fn s_replace(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let new = check_str_arg(interp, &arg(&args, 0))?;
    mutate(interp, &recv, new)
}
fn s_clear(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    mutate(interp, &recv, String::new())
}
fn s_insert(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let mut chars: Vec<char> = s.chars().collect();
    let idx = int(interp, &args, 0)?;
    let pos = if idx < 0 {
        (chars.len() as i64 + idx + 1).max(0) as usize
    } else {
        idx as usize
    };
    if pos > chars.len() {
        return Err(interp.raise_exc("IndexError", "index out of string"));
    }
    let ins = check_str_arg(interp, &arg(&args, 1))?;
    chars.splice(pos..pos, ins.chars());
    mutate(interp, &recv, chars.into_iter().collect())
}
fn s_prepend(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let mut pre = String::new();
    for a in &args {
        pre.push_str(&check_str_arg(interp, a)?);
    }
    mutate(interp, &recv, pre + &s)
}

fn parse_tr_set(interp: &mut Interp, spec: &str) -> Result<Vec<char>, Flow> {
    let chars: Vec<char> = spec.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if i + 2 < chars.len() && chars[i + 1] == '-' {
            let a = chars[i];
            let b = chars[i + 2];
            if a <= b {
                let mut cur = a as u32;
                let end = b as u32;
                loop {
                    if let Some(c) = char::from_u32(cur) {
                        out.push(c);
                    }
                    if cur >= end {
                        break;
                    }
                    cur += 1;
                }
            } else {
                out.push(a);
                out.push('-');
                out.push(b);
            }
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    let _ = interp;
    Ok(out)
}

fn s_tr(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let from = parse_tr_set(interp, &s_of(&arg(&args, 0)))?;
    let to = parse_tr_set(interp, &s_of(&arg(&args, 1)))?;
    if to.is_empty() {
        let out: String = s.chars().filter(|c| !from.contains(c)).collect();
        return Ok(new_str(out));
    }
    let out: String = s
        .chars()
        .map(|c| match from.iter().position(|x| *x == c) {
            Some(i) => to[i.min(to.len() - 1)],
            None => c,
        })
        .collect();
    Ok(new_str(out))
}
fn s_delete(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let set = parse_tr_set(interp, &s_of(&arg(&args, 0)))?;
    Ok(new_str(s.chars().filter(|c| !set.contains(c)).collect()))
}
fn s_squeeze(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let set = if args.is_empty() {
        None
    } else {
        Some(parse_tr_set(interp, &s_of(&arg(&args, 0)))?)
    };
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in s.chars() {
        let relevant = set.as_ref().map(|s| s.contains(&c)).unwrap_or(true);
        if relevant && prev == Some(c) {
            continue;
        }
        out.push(c);
        prev = Some(c);
    }
    Ok(new_str(out))
}
fn s_count(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let set = parse_tr_set(interp, &s_of(&arg(&args, 0)))?;
    Ok(Value::Int(
        s.chars().filter(|c| set.contains(c)).count() as i64
    ))
}
fn s_ord(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    match s.chars().next() {
        Some(c) => Ok(Value::Int(c as i64)),
        None => Err(interp.raise_exc("ArgumentError", "empty string")),
    }
}
fn s_chr(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(
        s.chars().next().map(|c| c.to_string()).unwrap_or_default(),
    ))
}
fn succ_char(c: char) -> (char, bool) {
    match c {
        '0'..='8' => (((c as u8) + 1) as char, false),
        '9' => ('0', true),
        'a'..='y' => (((c as u8) + 1) as char, false),
        'z' => ('a', true),
        'A'..='Y' => (((c as u8) + 1) as char, false),
        'Z' => ('A', true),
        _ => (c, false),
    }
}
fn succ_string(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let mut chars: Vec<char> = s.chars().collect();
    let mut i = chars.len();
    let mut carry = true;
    while carry && i > 0 {
        i -= 1;
        let (c, c2) = succ_char(chars[i]);
        chars[i] = c;
        carry = c2;
    }
    if carry {
        let first = chars[0];
        let prefix = if first.is_ascii_digit() {
            '1'
        } else if first.is_ascii_lowercase() {
            'a'
        } else {
            'A'
        };
        chars.insert(0, prefix);
    }
    // Ruby's String#succ turns trailing "zz" into "aaa"; the carry above
    // already does that for the last position only. Handle the common
    // multi-position carry by continuing left, which the loop does.
    chars.into_iter().collect()
}
fn s_succ(interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    Ok(new_str(succ_string(&s)))
}

fn pad(interp: &mut Interp, recv: &Value, width: i64, pad: &str, side: &str) -> RtResult {
    let s = check_str_arg(interp, recv)?;
    let len = s.chars().count() as i64;
    if width <= len {
        return Ok(new_str(s));
    }
    let missing = (width - len) as usize;
    interp.check_string_size(width as usize)?;
    let p: Vec<char> = if pad.is_empty() {
        vec![' ']
    } else {
        pad.chars().collect()
    };
    let _ = p;
    let mut padding = String::new();
    while padding.chars().count() < missing {
        padding.push_str(pad);
    }
    let padding: String = padding.chars().take(missing).collect();
    Ok(new_str(match side {
        "left" => s + &padding,
        "right" => padding + &s,
        _ => {
            let left = missing / 2;
            let right = missing - left;
            let lp: String = padding.chars().take(left).collect();
            let rp: String = padding.chars().skip(left).take(right).collect();
            lp + &s + &rp
        }
    }))
}
fn s_center(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let w = int(interp, &args, 0)?;
    let p = args.get(1).map(s_of).unwrap_or_else(|| " ".into());
    pad(interp, &recv, w, &p, "center")
}
fn s_ljust(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let w = int(interp, &args, 0)?;
    let p = args.get(1).map(s_of).unwrap_or_else(|| " ".into());
    pad(interp, &recv, w, &p, "left")
}
fn s_rjust(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let w = int(interp, &args, 0)?;
    let p = args.get(1).map(s_of).unwrap_or_else(|| " ".into());
    pad(interp, &recv, w, &p, "right")
}
fn s_casecmp(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = check_str_arg(interp, &recv)?.to_lowercase();
    let b = check_str_arg(interp, &arg(&args, 0))?.to_lowercase();
    Ok(Value::Int(match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }))
}
fn s_casecmp_p(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let eq = s_casecmp(interp, recv, args, _b)?;
    Ok(Value::Bool(matches!(eq, Value::Int(0))))
}
pub(crate) fn s_match(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Nil)
}
fn s_ascii_only(
    interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(check_str_arg(interp, &recv)?.is_ascii()))
}
fn s_valid_encoding(
    _interp: &mut Interp,
    _recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(true))
}
fn s_encoding(
    _interp: &mut Interp,
    _recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string("UTF-8"))
}
fn mutate_bytes(interp: &mut Interp, recv: &Value, new: Vec<u8>) -> RtResult {
    check_writable(interp, recv)?;
    if let Value::Str(s) = recv {
        let mut b = s.borrow_mut();
        match String::from_utf8(new) {
            Ok(st) => {
                b.s = st;
                b.bytes = None;
            }
            Err(e) => {
                let raw = e.into_bytes();
                b.s = String::from_utf8_lossy(&raw).into_owned();
                b.bytes = Some(raw);
            }
        }
        Ok(recv.clone())
    } else {
        Err(interp.type_error("expected String"))
    }
}

fn byte_range(len: usize, r: &crate::value::RangeObj) -> Option<(usize, usize)> {
    let b = match &r.begin {
        Value::Nil => 0i64,
        Value::Int(i) => *i,
        _ => return None,
    };
    let start = if b < 0 { len as i64 + b } else { b };
    if start < 0 || start > len as i64 {
        return None;
    }
    let e = match &r.end {
        Value::Nil => len as i64 - if r.exclude_end { 0 } else { 1 },
        Value::Int(i) => *i,
        _ => return None,
    };
    let mut end = if e < 0 { len as i64 + e } else { e };
    if !r.exclude_end {
        end = end.saturating_add(1);
    }
    let end = end.max(0).min(len as i64) as usize;
    let start = start as usize;
    Some((start, end.max(start)))
}

fn s_byteslice(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    if args.is_empty() {
        return Err(interp.argument_error("wrong number of arguments (given 0, expected 1..2)"));
    }
    match args.first() {
        Some(Value::Range(r)) => {
            if args.len() > 1 {
                return Err(interp.type_error("no implicit conversion of Range into Integer"));
            }
            let (s, e) = match byte_range(raw.len(), r) {
                Some(b) => b,
                None => return Ok(Value::Nil),
            };
            Ok(bytes_value(&raw[s..e]))
        }
        Some(Value::Int(_)) | Some(Value::Float(_)) => {
            if args.len() > 2 {
                return Err(interp.argument_error(format!(
                    "wrong number of arguments (given {}, expected 1..2)",
                    args.len()
                )));
            }
            let i = str_int(interp, &args[0])?;
            let idx = if i < 0 { raw.len() as i64 + i } else { i };
            let two_arg = args.len() > 1;
            let upper = if two_arg {
                raw.len() as i64
            } else {
                raw.len() as i64 - 1
            };
            if idx < 0 || idx > upper {
                return Ok(Value::Nil);
            }
            let idx = idx as usize;
            let n = match args.get(1) {
                None | Some(Value::Nil) => 1,
                Some(v) => str_int(interp, v)?,
            };
            if n < 0 {
                return Ok(Value::Nil);
            }
            let end = (idx + n as usize).min(raw.len());
            Ok(bytes_value(&raw[idx..end]))
        }
        Some(v) => Err(interp.type_error(format!(
            "no implicit conversion of {} into Integer",
            v.type_name()
        ))),
        None => unreachable!(),
    }
}

fn s_bytesplice(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    if args.len() < 2 {
        return Err(interp.argument_error("wrong number of arguments"));
    }
    let raw = str_bytes(interp, &recv)?;
    let (start, end, repl_v, repl_range) = match args.first() {
        Some(Value::Range(r)) => {
            let (s, e) = match byte_range(raw.len(), r) {
                Some(b) => b,
                None => return Err(interp.raise_exc("IndexError", "index out of string")),
            };
            let repl = arg(&args, 1);
            let rr = match args.get(2) {
                Some(Value::Range(r2)) => byte_range(raw.len(), r2),
                _ => None,
            };
            (s, e, repl, rr)
        }
        Some(Value::Int(_)) | Some(Value::Float(_)) => {
            let i = str_int(interp, &args[0])?;
            let start = if i < 0 { raw.len() as i64 + i } else { i };
            if start < 0 || start > raw.len() as i64 {
                return Err(interp.raise_exc("IndexError", "index out of string"));
            }
            let n = str_int(interp, &arg(&args, 1))?;
            if n < 0 {
                return Err(interp.raise_exc("IndexError", "negative length"));
            }
            let start = start as usize;
            let end = (start + n as usize).min(raw.len());
            let repl = arg(&args, 2);
            let rr = if args.len() > 4 {
                let rs = str_int(interp, &args[3])?;
                let rl = str_int(interp, &args[4])?;
                if rs < 0 || rl < 0 {
                    None
                } else {
                    Some((rs as usize, (rs + rl) as usize))
                }
            } else {
                None
            };
            (start, end, repl, rr)
        }
        _ => return Err(interp.type_error("bad index")),
    };
    let repl = str_bytes(interp, &repl_v)?;
    let repl = match repl_range {
        Some((s, e)) => {
            let e = e.min(repl.len());
            let s = s.min(e);
            repl[s..e].to_vec()
        }
        None => repl,
    };
    let mut out = raw;
    out.splice(start..end, repl);
    mutate_bytes(interp, &recv, out)
}

fn char_boundaries(raw: &[u8]) -> Vec<usize> {
    let mut v: Vec<usize> = char_slices(raw).into_iter().map(|(s, _)| s).collect();
    v.push(raw.len());
    v
}

fn s_byteindex(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    let needle = str_bytes(interp, &arg(&args, 0))?;
    // On a UTF-8 subject a byte sequence that spells no character names
    // nothing to look for.
    if std::str::from_utf8(&needle).is_err() {
        return Ok(Value::Nil);
    }
    let pos = if args.len() > 1 {
        str_int(interp, &args[1])?
    } else {
        0
    };
    let pos = if pos < 0 { raw.len() as i64 + pos } else { pos };
    if pos < 0 || pos > raw.len() as i64 {
        return Ok(Value::Nil);
    }
    let pos = pos as usize;
    if !char_boundaries(&raw).contains(&pos) {
        return Err(interp.raise_exc("IndexError", "offset inside a character"));
    }
    if needle.is_empty() {
        return Ok(Value::Int(pos as i64));
    }
    Ok(
        match raw[pos..]
            .windows(needle.len())
            .position(|w| w == needle.as_slice())
        {
            Some(i) => Value::Int((pos + i) as i64),
            None => Value::Nil,
        },
    )
}

fn s_byterindex(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    let needle = str_bytes(interp, &arg(&args, 0))?;
    if std::str::from_utf8(&needle).is_err() {
        return Ok(Value::Nil);
    }
    let pos = if args.len() > 1 {
        str_int(interp, &args[1])?
    } else {
        raw.len() as i64
    };
    let pos = if pos < 0 {
        raw.len() as i64 + pos
    } else {
        pos.min(raw.len() as i64)
    };
    if pos < 0 {
        return Ok(Value::Nil);
    }
    let pos = pos as usize;
    if !char_boundaries(&raw).contains(&pos) {
        return Err(interp.raise_exc("IndexError", "offset inside a character"));
    }
    if needle.is_empty() {
        return Ok(Value::Int(pos as i64));
    }
    let limit = (pos + needle.len()).min(raw.len());
    Ok(
        match raw[..limit]
            .windows(needle.len())
            .rposition(|w| w == needle.as_slice())
        {
            Some(i) if i <= pos => Value::Int(i as i64),
            _ => Value::Nil,
        },
    )
}
fn s_getbyte(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let raw = str_bytes(interp, &recv)?;
    let i = str_int(interp, &arg(&args, 0))?;
    let idx = if i < 0 { raw.len() as i64 + i } else { i };
    Ok(if idx >= 0 && idx < raw.len() as i64 {
        Value::Int(raw[idx as usize] as i64)
    } else {
        Value::Nil
    })
}

fn s_setbyte(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    check_writable(interp, &recv)?;
    let mut raw = str_bytes(interp, &recv)?;
    let i = str_int(interp, &arg(&args, 0))?;
    let idx = if i < 0 { raw.len() as i64 + i } else { i };
    if idx < 0 || idx >= raw.len() as i64 {
        return Err(interp.raise_exc("IndexError", "index out of string"));
    }
    let b = str_int(interp, &arg(&args, 1))? as u8;
    raw[idx as usize] = b;
    mutate_bytes(interp, &recv, raw)
}

fn s_delete_prefix(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let p = check_str_arg(interp, &arg(&args, 0))?;
    Ok(new_str(s.strip_prefix(&p).unwrap_or(&s).to_string()))
}
fn s_delete_suffix(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let p = check_str_arg(interp, &arg(&args, 0))?;
    Ok(new_str(s.strip_suffix(&p).unwrap_or(&s).to_string()))
}
fn partition_impl(interp: &mut Interp, recv: Value, args: Vec<Value>, right: bool) -> RtResult {
    let s = check_str_arg(interp, &recv)?;
    let sep = check_str_arg(interp, &arg(&args, 0))?;
    let pos = if right { s.rfind(&sep) } else { s.find(&sep) };
    match pos {
        Some(p) => Ok(Value::array(vec![
            new_str(s[..p].to_string()),
            new_str(sep.clone()),
            new_str(s[p + sep.len()..].to_string()),
        ])),
        None => {
            if right {
                Ok(Value::array(vec![
                    new_str(String::new()),
                    new_str(String::new()),
                    new_str(s),
                ]))
            } else {
                Ok(Value::array(vec![
                    new_str(s),
                    new_str(String::new()),
                    new_str(String::new()),
                ]))
            }
        }
    }
}
fn s_partition(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    partition_impl(interp, recv, args, false)
}
fn s_rpartition(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    partition_impl(interp, recv, args, true)
}

// ----- sprintf -----------------------------------------------------------

fn int_arg(interp: &mut Interp, args: &[Value], idx: &mut usize) -> Result<i64, Flow> {
    if *idx >= args.len() {
        return Err(interp.argument_error("too few arguments"));
    }
    let v = args[*idx].clone();
    *idx += 1;
    match v {
        Value::Int(i) => Ok(i),
        Value::Float(f) => Ok(f.trunc() as i64),
        Value::Str(s) => parse_int_prefix(&s.borrow().s, 0)
            .ok_or_else(|| interp.argument_error("invalid value for Integer")),
        _ => Err(interp.type_error("no implicit conversion into Integer")),
    }
}
fn float_arg(interp: &mut Interp, args: &[Value], idx: &mut usize) -> Result<f64, Flow> {
    if *idx >= args.len() {
        return Err(interp.argument_error("too few arguments"));
    }
    let v = args[*idx].clone();
    *idx += 1;
    match v {
        Value::Int(i) => Ok(i as f64),
        Value::Float(f) => Ok(f),
        Value::Str(s) => Ok(s.borrow().s.trim().parse().unwrap_or(0.0)),
        _ => Err(interp.type_error("no implicit conversion into Float")),
    }
}

fn pad_num(s: &str, width: usize, left: bool, zero: bool, sign_len: usize) -> String {
    if s.chars().count() >= width {
        return s.to_string();
    }
    let missing = width - s.chars().count();
    if left {
        return format!("{s}{}", " ".repeat(missing));
    }
    if zero {
        let (sign, rest) = s.split_at(sign_len);
        return format!("{sign}{}{rest}", "0".repeat(missing));
    }
    format!("{}{s}", " ".repeat(missing))
}

pub fn sprintf(interp: &mut Interp, fmt: &str, args: &[Value]) -> Result<String, Flow> {
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    let mut idx = 0;
    let mut out = String::new();
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        let mut left = false;
        let mut plus = false;
        let mut space = false;
        let mut zero = false;
        let mut alt = false;
        loop {
            match chars.get(i) {
                Some('-') => {
                    left = true;
                    i += 1;
                }
                Some('+') => {
                    plus = true;
                    i += 1;
                }
                Some(' ') => {
                    space = true;
                    i += 1;
                }
                Some('0') => {
                    zero = true;
                    i += 1;
                }
                Some('#') => {
                    alt = true;
                    i += 1;
                }
                _ => break,
            }
        }
        let mut width = 0usize;
        while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
            width = width * 10 + d as usize;
            i += 1;
        }
        let mut precision: Option<usize> = None;
        if chars.get(i) == Some(&'.') {
            i += 1;
            let mut p = 0usize;
            while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                p = p * 10 + d as usize;
                i += 1;
            }
            precision = Some(p);
        }
        let conv = match chars.get(i) {
            Some(c) => *c,
            None => return Err(interp.argument_error("malformed format string")),
        };
        i += 1;
        let body = match conv {
            'd' | 'i' | 'u' => {
                let n = int_arg(interp, args, &mut idx)?;
                let neg = n < 0;
                let mag = n.unsigned_abs();
                let mut s = mag.to_string();
                if let Some(p) = precision
                    && s.len() < p
                {
                    s = format!("{}{}", "0".repeat(p - s.len()), s);
                }
                if neg {
                    format!("-{s}")
                } else if plus {
                    format!("+{s}")
                } else if space {
                    format!(" {s}")
                } else {
                    s
                }
            }
            'x' | 'X' | 'o' | 'b' | 'B' => {
                let radix = match conv {
                    'x' | 'X' => 16,
                    'o' => 8,
                    _ => 2,
                };
                let n = int_arg(interp, args, &mut idx)?;
                let neg = n < 0;
                let mut s = format_radix(n.unsigned_abs(), radix);
                if conv == 'X' {
                    s = s.to_uppercase();
                }
                if let Some(p) = precision
                    && s.len() < p
                {
                    s = format!("{}{}", "0".repeat(p - s.len()), s);
                }
                if alt {
                    let prefix = match conv {
                        'x' => "0x",
                        'X' => "0X",
                        'o' => "0",
                        'b' => "0b",
                        _ => "0B",
                    };
                    if !s.starts_with('0') || conv == 'o' {
                        s = format!("{prefix}{s}");
                    }
                }
                if neg { format!("-{s}") } else { s }
            }
            'f' | 'e' | 'E' | 'g' | 'G' => {
                let f = float_arg(interp, args, &mut idx)?;
                let p = precision.unwrap_or(6);
                let mut s = match conv {
                    'f' => format!("{f:.p$}"),
                    'e' => format_exp(f, p, false),
                    'E' => format_exp(f, p, true),
                    'g' | 'G' => {
                        let s = format!("{f:.p$}");
                        let s = if s.contains('.') {
                            s.trim_end_matches('0').trim_end_matches('.').to_string()
                        } else {
                            s
                        };
                        if conv == 'G' { s.to_uppercase() } else { s }
                    }
                    _ => unreachable!(),
                };
                if f >= 0.0 {
                    if plus {
                        s.insert(0, '+');
                    } else if space {
                        s.insert(0, ' ');
                    }
                }
                s
            }
            's' => {
                if idx >= args.len() {
                    return Err(interp.argument_error("too few arguments"));
                }
                let v = args[idx].clone();
                idx += 1;
                let mut s = interp.to_s_value(&v)?;
                if let Some(p) = precision {
                    s = s.chars().take(p).collect();
                }
                s
            }
            'p' => {
                if idx >= args.len() {
                    return Err(interp.argument_error("too few arguments"));
                }
                let v = args[idx].clone();
                idx += 1;
                let mut s = interp.inspect_value(&v)?;
                if let Some(p) = precision {
                    s = s.chars().take(p).collect();
                }
                s
            }
            'c' => {
                if idx >= args.len() {
                    return Err(interp.argument_error("too few arguments"));
                }
                let v = args[idx].clone();
                idx += 1;
                match v {
                    Value::Int(n) => char::from_u32(n as u32)
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                    Value::Str(s) => s
                        .borrow()
                        .s
                        .chars()
                        .next()
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                    _ => return Err(interp.type_error("invalid character")),
                }
            }
            other => {
                out.push('%');
                out.push(other);
                continue;
            }
        };
        let sign_len = if body.starts_with(['-', '+', ' ']) {
            1
        } else {
            0
        };
        if width > 0 {
            out.push_str(&pad_num(
                &body,
                width,
                left,
                zero && precision.is_none(),
                sign_len,
            ));
        } else {
            out.push_str(&body);
        }
    }
    Ok(out)
}

fn format_radix(mut n: u64, radix: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut digits = Vec::new();
    while n > 0 {
        digits.push(std::char::from_digit((n % radix as u64) as u32, radix).unwrap());
        n /= radix as u64;
    }
    digits.reverse();
    digits.into_iter().collect()
}

fn format_exp(f: f64, precision: usize, upper: bool) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Inf".into() } else { "-Inf".into() };
    }
    let s = format!("{:.*e}", precision, f);
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let out = format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    if upper { out.to_uppercase() } else { out }
}

// ----- Symbol ------------------------------------------------------------

fn sym(v: &Value) -> Option<String> {
    match v {
        Value::Symbol(s) => Some(s.to_string()),
        _ => None,
    }
}
fn y_to_s(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(new_str(sym(&recv).unwrap_or_default()))
}
fn y_self(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(recv)
}
fn y_inspect(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = sym(&recv).unwrap_or_default();
    Ok(new_str(
        if s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_?!=".contains(c))
        {
            format!(":{s}")
        } else {
            format!(":{}", inspect_string(&s))
        },
    ))
}
fn y_length(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Int(
        sym(&recv).map(|s| s.chars().count()).unwrap_or(0) as i64,
    ))
}
fn y_eq(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(match (&recv, arg(&args, 0)) {
        (Value::Symbol(a), Value::Symbol(b)) => a.to_string() == b.to_string(),
        _ => false,
    }))
}
fn y_cmp(_interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    match (sym(&recv), arg(&args, 0)) {
        (Some(a), Value::Symbol(b)) => Ok(Value::Int(match a.cmp(&b.to_string()) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })),
        _ => Ok(Value::Nil),
    }
}
fn y_upcase(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::symbol(sym(&recv).unwrap_or_default().to_uppercase()))
}
fn y_downcase(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::symbol(sym(&recv).unwrap_or_default().to_lowercase()))
}
fn y_capitalize(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = sym(&recv).unwrap_or_default();
    let out = s
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + &s[c.len_utf8()..].to_lowercase())
        .unwrap_or_default();
    Ok(Value::symbol(out))
}
fn y_swapcase(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = sym(&recv).unwrap_or_default();
    Ok(Value::symbol(
        s.chars()
            .map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().collect::<String>()
                } else {
                    c.to_uppercase().collect::<String>()
                }
            })
            .collect::<String>(),
    ))
}
fn y_succ(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::symbol(succ_string(&sym(&recv).unwrap_or_default())))
}
fn y_to_proc(
    _interp: &mut Interp,
    recv: Value,
    _a: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let name = sym(&recv).unwrap_or_default();
    let p = crate::value::ProcObj::native(Rc::new(move |interp: &mut Interp, args: Vec<Value>| {
        let target = args.first().cloned().unwrap_or(Value::Nil);
        interp.send(target, &name, args[1..].to_vec(), None)
    }));
    Ok(Value::Proc(p))
}
fn y_index(
    _interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let s = sym(&recv).unwrap_or_default();
    let chars: Vec<char> = s.chars().collect();
    match arg(&args, 0) {
        Value::Int(i) => {
            let idx = if i < 0 { chars.len() as i64 + i } else { i };
            Ok(if idx >= 0 && idx < chars.len() as i64 {
                new_str(chars[idx as usize].to_string())
            } else {
                Value::Nil
            })
        }
        _ => Ok(Value::Nil),
    }
}
fn y_casecmp(
    _interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = sym(&recv).unwrap_or_default().to_lowercase();
    let b = match arg(&args, 0) {
        Value::Symbol(s) => s.to_lowercase(),
        Value::Str(s) => s.borrow().s.to_lowercase(),
        _ => return Ok(Value::Nil),
    };
    Ok(Value::Int(match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }))
}
fn y_casecmp_p(
    _interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let r = y_casecmp(_interp, recv, args, _b)?;
    Ok(Value::Bool(matches!(r, Value::Int(0))))
}
fn y_empty(_interp: &mut Interp, recv: Value, _a: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(
        sym(&recv).map(|s| s.is_empty()).unwrap_or(false),
    ))
}
