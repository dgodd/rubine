//! Integer and Float.

use std::rc::Rc;

use super::{arg, defs, need_block, opt_int};
use crate::interp::{Flow, Interp};
use crate::runtime::Runtime;
use crate::value::{ProcObj, RtResult, Value, float_to_s};

pub fn install(rt: &mut Runtime) {
    defs(
        rt,
        "Integer",
        &[
            ("+", i_add),
            ("-", i_sub),
            ("*", i_mul),
            ("/", i_div),
            ("div", i_div),
            ("%", i_mod),
            ("modulo", i_mod),
            ("remainder", i_remainder),
            ("**", i_pow),
            ("pow", i_pow),
            ("-@", i_neg),
            ("+@", i_pos),
            ("~", i_not),
            ("&", i_and),
            ("|", i_or),
            ("^", i_xor),
            ("<<", i_shl),
            (">>", i_shr),
            ("abs", i_abs),
            ("magnitude", i_abs),
            ("zero?", i_zero),
            ("even?", i_even),
            ("odd?", i_odd),
            ("positive?", i_positive),
            ("negative?", i_negative),
            ("succ", i_succ),
            ("next", i_succ),
            ("pred", i_pred),
            ("<=>", i_cmp),
            ("==", i_eq),
            ("===", i_eq),
            ("eql?", i_eql),
            ("hash", i_hash),
            ("to_i", i_self),
            ("to_int", i_self),
            ("to_f", i_to_f),
            ("to_s", i_to_s),
            ("inspect", i_to_s),
            ("chr", i_chr),
            ("ord", i_self),
            ("times", i_times),
            ("upto", i_upto),
            ("downto", i_downto),
            ("step", i_step),
            ("digits", i_digits),
            ("bit_length", i_bit_length),
            ("gcd", i_gcd),
            ("lcm", i_lcm),
            ("gcdlcm", i_gcdlcm),
            ("divmod", i_divmod),
            ("fdiv", i_fdiv),
            ("quo", i_fdiv),
            ("<", i_lt),
            ("<=", i_le),
            (">", i_gt),
            (">=", i_ge),
            ("round", i_round),
            ("floor", i_floor),
            ("ceil", i_ceil),
            ("truncate", i_truncate),
            ("integer?", i_true),
            ("finite?", i_true),
            ("infinite?", i_nil),
            ("coerce", i_coerce),
        ],
    );
    defs(
        rt,
        "Float",
        &[
            ("+", f_add),
            ("-", f_sub),
            ("*", f_mul),
            ("/", f_div),
            ("%", f_mod),
            ("modulo", f_mod),
            ("**", f_pow),
            ("pow", f_pow),
            ("-@", f_neg),
            ("+@", f_pos),
            ("abs", f_abs),
            ("magnitude", f_abs),
            ("zero?", f_zero),
            ("nan?", f_nan),
            ("infinite?", f_infinite),
            ("finite?", f_finite),
            ("positive?", f_positive),
            ("negative?", f_negative),
            ("<=>", f_cmp),
            ("==", f_eq),
            ("===", f_eq),
            ("eql?", f_eql),
            ("hash", f_hash),
            ("to_i", f_to_i),
            ("to_int", f_to_i),
            ("to_f", f_self),
            ("to_s", f_to_s),
            ("inspect", f_to_s),
            ("round", f_round),
            ("floor", f_floor),
            ("ceil", f_ceil),
            ("truncate", f_truncate),
            ("divmod", f_divmod),
            ("fdiv", f_self),
            ("quo", f_div),
            ("<", f_lt),
            ("<=", f_le),
            (">", f_gt),
            (">=", f_ge),
            ("integer?", i_false),
            ("coerce", f_coerce),
        ],
    );
    rt.define_singleton_native("Integer", "__ensure", i_ensure);
}

// ----- Integer -----------------------------------------------------------

fn int_bin(
    interp: &mut Interp,
    a: Value,
    b: &Value,
    f: impl Fn(i64, i64) -> Option<i64>,
) -> RtResult {
    let x = interp.expect_int(&a)?;
    let y = interp.expect_int(b)?;
    match f(x, y) {
        Some(v) => Ok(Value::Int(v)),
        None => Err(interp.raise_exc("RangeError", "integer overflow")),
    }
}

fn i_add(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    if let Value::Float(f) = arg(&args, 0) {
        return Ok(Value::Float(interp.expect_int(&recv)? as f64 + f));
    }
    int_bin(interp, recv, &arg(&args, 0), |a, b| a.checked_add(b))
}
fn i_sub(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    if let Value::Float(f) = arg(&args, 0) {
        return Ok(Value::Float(interp.expect_int(&recv)? as f64 - f));
    }
    int_bin(interp, recv, &arg(&args, 0), |a, b| a.checked_sub(b))
}
fn i_mul(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    if let Value::Float(f) = arg(&args, 0) {
        return Ok(Value::Float(interp.expect_int(&recv)? as f64 * f));
    }
    int_bin(interp, recv, &arg(&args, 0), |a, b| a.checked_mul(b))
}
fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}
fn i_div(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let rhs = arg(&args, 0);
    if let Value::Float(f) = rhs {
        return Ok(Value::Float(a as f64 / f));
    }
    let b = interp.expect_int(&rhs)?;
    if b == 0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    Ok(Value::Int(floor_div(a, b)))
}
fn i_mod(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let rhs = arg(&args, 0);
    if let Value::Float(f) = rhs {
        if f == 0.0 {
            return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
        }
        let af = a as f64;
        return Ok(Value::Float(af - (af / f).floor() * f));
    }
    let b = interp.expect_int(&rhs)?;
    if b == 0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    Ok(Value::Int(a - floor_div(a, b) * b))
}
fn i_remainder(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let rhs = arg(&args, 0);
    if let Value::Float(f) = rhs {
        if f == 0.0 {
            return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
        }
        let af = a as f64;
        return Ok(Value::Float(af - (af / f).trunc() * f));
    }
    let b = interp.expect_int(&rhs)?;
    if b == 0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    Ok(Value::Int(a % b))
}
fn i_pow(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let expv = arg(&args, 0);
    if let Value::Float(f) = expv {
        return Ok(Value::Float((a as f64).powf(f)));
    }
    let exp = interp.expect_int(&expv)?;
    if exp >= 0 {
        match a.checked_pow(exp as u32) {
            Some(v) => Ok(Value::Int(v)),
            None => Ok(Value::Float((a as f64).powf(exp as f64))),
        }
    } else {
        Ok(Value::Float((a as f64).powf(exp as f64)))
    }
}
fn i_neg(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    a.checked_neg()
        .map(Value::Int)
        .ok_or_else(|| interp.raise_exc("RangeError", "integer overflow"))
}
fn i_pos(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(recv)
}
fn i_not(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Int(!interp.expect_int(&recv)?))
}
fn i_and(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    Ok(Value::Int(a & b))
}
fn i_or(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    Ok(Value::Int(a | b))
}
fn i_xor(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    Ok(Value::Int(a ^ b))
}
fn i_shl(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let n = interp.expect_int(&arg(&args, 0))?;
    if n < 0 {
        let m = -n;
        if m >= 64 {
            Ok(Value::Int(if a < 0 { -1 } else { 0 }))
        } else {
            Ok(Value::Int(a >> m))
        }
    } else if n >= 64 {
        Err(interp.raise_exc("RangeError", "shift width too big"))
    } else {
        Ok(Value::Int(a << n))
    }
}
fn i_shr(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let n = interp.expect_int(&arg(&args, 0))?;
    if n < 0 {
        let m = -n;
        if m >= 64 {
            Err(interp.raise_exc("RangeError", "shift width too big"))
        } else {
            Ok(Value::Int(a << m))
        }
    } else if n >= 64 {
        Ok(Value::Int(if a < 0 { -1 } else { 0 }))
    } else {
        Ok(Value::Int(a >> n))
    }
}
fn i_abs(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    Ok(Value::Int(a.unsigned_abs() as i64))
}
fn i_zero(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(interp.expect_int(&recv)? == 0))
}
fn i_even(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(interp.expect_int(&recv)? % 2 == 0))
}
fn i_odd(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(interp.expect_int(&recv)? % 2 != 0))
}
fn i_positive(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(interp.expect_int(&recv)? > 0))
}
fn i_negative(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(interp.expect_int(&recv)? < 0))
}
fn i_succ(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    a.checked_add(1)
        .map(Value::Int)
        .ok_or_else(|| interp.raise_exc("RangeError", "integer overflow"))
}
fn i_pred(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    a.checked_sub(1)
        .map(Value::Int)
        .ok_or_else(|| interp.raise_exc("RangeError", "integer overflow"))
}
fn int_float_cmp(a: i64, f: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    if f.is_nan() {
        return None;
    }
    if f == f64::INFINITY {
        return Some(Ordering::Less);
    }
    if f == f64::NEG_INFINITY {
        return Some(Ordering::Greater);
    }
    if f < -9223372036854775808.0 {
        return Some(Ordering::Greater);
    }
    if f >= 9223372036854775808.0 {
        return Some(Ordering::Less);
    }
    let floor = f.floor();
    let fi = floor as i64;
    match a.cmp(&fi) {
        Ordering::Less => Some(Ordering::Less),
        Ordering::Greater => Some(Ordering::Greater),
        Ordering::Equal => {
            if f > floor {
                Some(Ordering::Less)
            } else {
                Some(Ordering::Equal)
            }
        }
    }
}

fn i_cmp(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    match arg(&args, 0) {
        Value::Int(b) => Ok(Value::Int(match a.cmp(&b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })),
        Value::Float(f) => Ok(match int_float_cmp(a, f) {
            None => Value::Nil,
            Some(std::cmp::Ordering::Less) => Value::Int(-1),
            Some(std::cmp::Ordering::Equal) => Value::Int(0),
            Some(std::cmp::Ordering::Greater) => Value::Int(1),
        }),
        _ => Ok(Value::Nil),
    }
}
fn i_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    Ok(Value::Bool(match arg(&args, 0) {
        Value::Int(b) => a == b,
        Value::Float(f) => int_float_cmp(a, f) == Some(std::cmp::Ordering::Equal),
        _ => false,
    }))
}
fn i_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    Ok(Value::Bool(
        matches!(arg(&args, 0), Value::Int(b) if a == b),
    ))
}

fn i_lt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    match arg(&args, 0) {
        Value::Int(b) => Ok(Value::Bool(a < b)),
        Value::Float(f) => Ok(Value::Bool(
            int_float_cmp(a, f) == Some(std::cmp::Ordering::Less),
        )),
        other => Err(interp.argument_error(format!(
            "comparison of Integer with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn i_le(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    match arg(&args, 0) {
        Value::Int(b) => Ok(Value::Bool(a <= b)),
        Value::Float(f) => Ok(Value::Bool(matches!(
            int_float_cmp(a, f),
            Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal)
        ))),
        other => Err(interp.argument_error(format!(
            "comparison of Integer with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn i_gt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    match arg(&args, 0) {
        Value::Int(b) => Ok(Value::Bool(a > b)),
        Value::Float(f) => Ok(Value::Bool(
            int_float_cmp(a, f) == Some(std::cmp::Ordering::Greater),
        )),
        other => Err(interp.argument_error(format!(
            "comparison of Integer with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn i_ge(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    match arg(&args, 0) {
        Value::Int(b) => Ok(Value::Bool(a >= b)),
        Value::Float(f) => Ok(Value::Bool(matches!(
            int_float_cmp(a, f),
            Some(std::cmp::Ordering::Greater) | Some(std::cmp::Ordering::Equal)
        ))),
        other => Err(interp.argument_error(format!(
            "comparison of Integer with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn i_hash(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    Ok(Value::Int((a as u64 & 0x3fff_ffff) as i64))
}
fn i_self(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(recv)
}
fn i_to_f(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Float(interp.expect_int(&recv)? as f64))
}
fn i_to_s(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let base = match args.first() {
        None => 10,
        Some(Value::Int(i)) => *i,
        Some(Value::Float(f)) if f.is_finite() => f.trunc() as i64,
        Some(_) => return Err(interp.type_error("no implicit conversion into Integer")),
    };
    if !(2..=36).contains(&base) {
        return Err(interp.argument_error("invalid radix"));
    }
    let base = base as u32;
    let neg = a < 0;
    let mag = a.unsigned_abs();
    let mut digits = Vec::new();
    let mut n = mag;
    if n == 0 {
        digits.push('0');
    }
    while n > 0 {
        let d = (n % base as u64) as u32;
        digits.push(std::char::from_digit(d, base).unwrap());
        n /= base as u64;
    }
    digits.reverse();
    let mut s = digits.into_iter().collect::<String>();
    if neg {
        s.insert(0, '-');
    }
    Ok(Value::string(s))
}
fn i_chr(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let code = if (0..=255).contains(&a) {
        a as u32
    } else {
        return Err(interp.raise_exc("RangeError", format!("{a} out of char range")));
    };
    match char::from_u32(code) {
        Some(c) => Ok(Value::string(c.to_string())),
        None => Err(interp.raise_exc("RangeError", format!("{a} out of char range"))),
    }
}
fn i_times(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let n = interp.expect_int(&recv)?;
    match b {
        Some(p) => {
            let p = need_block(interp, &Some(p))?;
            for i in 0..n.max(0) {
                match interp.invoke_block(&p, vec![Value::Int(i)]) {
                    Ok(_) | Err(Flow::Next(_)) => {}
                    Err(Flow::Break(v)) => return Ok(v),
                    Err(e) => return Err(e),
                }
            }
            Ok(recv)
        }
        None => Ok(Value::array((0..n.max(0)).map(Value::Int).collect())),
    }
}
fn i_upto(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let z = interp.expect_int(&arg(&args, 0))?;
    match b {
        Some(p) => {
            let mut i = a;
            while i <= z {
                match interp.invoke_block(&p, vec![Value::Int(i)]) {
                    Ok(_) | Err(Flow::Next(_)) => {}
                    Err(Flow::Break(v)) => return Ok(v),
                    Err(e) => return Err(e),
                }
                i += 1;
            }
            Ok(recv)
        }
        None => Ok(Value::array((a..=z).map(Value::Int).collect())),
    }
}
fn i_downto(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let z = interp.expect_int(&arg(&args, 0))?;
    match b {
        Some(p) => {
            let mut i = a;
            while i >= z {
                match interp.invoke_block(&p, vec![Value::Int(i)]) {
                    Ok(_) | Err(Flow::Next(_)) => {}
                    Err(Flow::Break(v)) => return Ok(v),
                    Err(e) => return Err(e),
                }
                i -= 1;
            }
            Ok(recv)
        }
        None => Ok(Value::array((z..=a).rev().map(Value::Int).collect())),
    }
}
fn i_step(interp: &mut Interp, recv: Value, args: Vec<Value>, b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let z = interp.expect_int(&arg(&args, 0))?;
    let step = opt_int(interp, &args, 1, 1)?;
    if step == 0 {
        return Err(interp.argument_error("step can't be 0"));
    }
    match b {
        Some(p) => {
            let mut i = a;
            if step > 0 {
                while i <= z {
                    match interp.invoke_block(&p, vec![Value::Int(i)]) {
                        Ok(_) | Err(Flow::Next(_)) => {}
                        Err(Flow::Break(v)) => return Ok(v),
                        Err(e) => return Err(e),
                    }
                    i += step;
                }
            } else {
                while i >= z {
                    match interp.invoke_block(&p, vec![Value::Int(i)]) {
                        Ok(_) | Err(Flow::Next(_)) => {}
                        Err(Flow::Break(v)) => return Ok(v),
                        Err(e) => return Err(e),
                    }
                    i += step;
                }
            }
            Ok(recv)
        }
        None => {
            let mut out = Vec::new();
            let mut i = a;
            if step > 0 {
                while i <= z {
                    out.push(Value::Int(i));
                    i += step;
                }
            } else {
                while i >= z {
                    out.push(Value::Int(i));
                    i += step;
                }
            }
            Ok(Value::array(out))
        }
    }
}
fn i_digits(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let base = opt_int(interp, &args, 0, 10)?;
    if base < 2 {
        return Err(interp.argument_error("invalid radix"));
    }
    let _ = a;
    let mut n = a.unsigned_abs();
    let mut out = Vec::new();
    loop {
        out.push(Value::Int((n % base as u64) as i64));
        n /= base as u64;
        if n == 0 {
            break;
        }
    }
    Ok(Value::array(out))
}
fn i_bit_length(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    Ok(Value::Int(if a == 0 {
        0
    } else {
        64 - a.unsigned_abs().leading_zeros() as i64
    }))
}
fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a as i64
}
fn i_gcd(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    Ok(Value::Int(gcd(a, b)))
}
fn i_lcm(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    if a == 0 || b == 0 {
        return Ok(Value::Int(0));
    }
    Ok(Value::Int((a / gcd(a, b) * b).abs()))
}
fn i_gcdlcm(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    let g = gcd(a, b);
    let l = if a == 0 || b == 0 {
        0
    } else {
        (a / g * b).abs()
    };
    Ok(Value::array(vec![Value::Int(g), Value::Int(l)]))
}
fn i_divmod(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let b = interp.expect_int(&arg(&args, 0))?;
    if b == 0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    let q = floor_div(a, b);
    Ok(Value::array(vec![Value::Int(q), Value::Int(a - q * b)]))
}
fn i_fdiv(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)? as f64;
    let b = match arg(&args, 0) {
        Value::Float(f) => f,
        Value::Int(i) => i as f64,
        other => {
            return Err(interp.type_error(format!(
                "can't convert {} into Float",
                interp.describe(&other)
            )));
        }
    };
    Ok(Value::Float(a / b))
}
fn pow10(n: i64) -> Option<i64> {
    let mut p = 1i64;
    for _ in 0..n {
        p = p.checked_mul(10)?;
    }
    Some(p)
}
fn round_to(n: i64, ndigits: i64) -> i64 {
    if ndigits >= 0 {
        return n;
    }
    let p = match pow10(-ndigits) {
        Some(p) => p,
        None => return 0,
    };
    let half = p / 2;
    if n >= 0 {
        ((n + half) / p) * p
    } else {
        -(((-n + half) / p) * p)
    }
}
fn i_round(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let nd = opt_int(interp, &args, 0, 0)?;
    Ok(Value::Int(round_to(a, nd)))
}
fn i_floor(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let nd = opt_int(interp, &args, 0, 0)?;
    if nd >= 0 {
        Ok(Value::Int(a))
    } else {
        match pow10(-nd) {
            Some(p) => Ok(Value::Int(floor_div(a, p) * p)),
            None => Ok(Value::Int(0)),
        }
    }
}
fn i_ceil(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let nd = opt_int(interp, &args, 0, 0)?;
    if nd >= 0 {
        Ok(Value::Int(a))
    } else {
        match pow10(-nd) {
            Some(p) => Ok(Value::Int(-floor_div(-a, p) * p)),
            None => Ok(Value::Int(0)),
        }
    }
}
fn i_truncate(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = interp.expect_int(&recv)?;
    let nd = opt_int(interp, &args, 0, 0)?;
    if nd >= 0 {
        Ok(Value::Int(a))
    } else {
        match pow10(-nd) {
            Some(p) => Ok(Value::Int(a / p * p)),
            None => Ok(Value::Int(0)),
        }
    }
}
fn i_true(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(true))
}
fn i_false(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(false))
}
fn i_nil(
    _interp: &mut Interp,
    _recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Nil)
}
fn i_coerce(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let other = arg(&args, 0);
    match other {
        Value::Int(_) | Value::Float(_) => Ok(Value::array(vec![other, recv])),
        _ => Err(interp.type_error(format!("can't coerce {}", interp.describe(&other)))),
    }
}

fn i_ensure(
    interp: &mut Interp,
    _recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    match arg(&args, 0) {
        Value::Int(i) => Ok(Value::Int(i)),
        Value::Float(f) if f.is_finite() => Ok(Value::Int(f.trunc() as i64)),
        v => Err(interp.type_error(format!(
            "can't convert {} into Integer",
            interp.describe(&v)
        ))),
    }
}

// ----- Float -------------------------------------------------------------

fn fval(interp: &mut Interp, v: &Value) -> Result<f64, Flow> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => Ok(*i as f64),
        _ => Err(interp.type_error(format!("can't convert {} into Float", interp.describe(v)))),
    }
}

fn f_add(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(
        fval(interp, &recv)? + fval(interp, &arg(&args, 0))?,
    ))
}
fn f_sub(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(
        fval(interp, &recv)? - fval(interp, &arg(&args, 0))?,
    ))
}
fn f_mul(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(
        fval(interp, &recv)? * fval(interp, &arg(&args, 0))?,
    ))
}
fn f_div(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(
        fval(interp, &recv)? / fval(interp, &arg(&args, 0))?,
    ))
}
fn f_mod(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    let b = fval(interp, &arg(&args, 0))?;
    if b == 0.0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    Ok(Value::Float(a - (a / b).floor() * b))
}
fn f_pow(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(
        fval(interp, &recv)?.powf(fval(interp, &arg(&args, 0))?),
    ))
}
fn f_neg(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(-fval(interp, &recv)?))
}
fn f_pos(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(fval(interp, &recv)?))
}
fn f_abs(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Float(fval(interp, &recv)?.abs()))
}
fn f_zero(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(fval(interp, &recv)? == 0.0))
}
fn f_nan(interp: &mut Interp, recv: Value, _args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    Ok(Value::Bool(fval(interp, &recv)?.is_nan()))
}
fn f_infinite(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let f = fval(interp, &recv)?;
    Ok(if f.is_infinite() {
        Value::Int(if f > 0.0 { 1 } else { -1 })
    } else {
        Value::Nil
    })
}
fn f_finite(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(fval(interp, &recv)?.is_finite()))
}
fn f_positive(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(fval(interp, &recv)? > 0.0))
}
fn f_negative(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::Bool(fval(interp, &recv)? < 0.0))
}
fn f_cmp(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    let b = match arg(&args, 0) {
        Value::Float(f) => f,
        Value::Int(i) => {
            return Ok(match int_float_cmp(i, a) {
                Some(std::cmp::Ordering::Less) => Value::Int(1),
                Some(std::cmp::Ordering::Greater) => Value::Int(-1),
                Some(std::cmp::Ordering::Equal) => Value::Int(0),
                None => Value::Nil,
            });
        }
        _ => return Ok(Value::Nil),
    };
    Ok(if a < b {
        Value::Int(-1)
    } else if a > b {
        Value::Int(1)
    } else if a == b {
        Value::Int(0)
    } else {
        Value::Nil
    })
}
fn f_eq(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    Ok(Value::Bool(match arg(&args, 0) {
        Value::Float(f) => a == f,
        Value::Int(i) => int_float_cmp(i, a) == Some(std::cmp::Ordering::Equal),
        _ => false,
    }))
}
fn f_lt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    match arg(&args, 0) {
        Value::Float(f) => Ok(Value::Bool(a < f)),
        Value::Int(i) => Ok(Value::Bool(
            int_float_cmp(i, a) == Some(std::cmp::Ordering::Greater),
        )),
        other => Err(interp.argument_error(format!(
            "comparison of Float with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn f_le(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    match arg(&args, 0) {
        Value::Float(f) => Ok(Value::Bool(a <= f)),
        Value::Int(i) => Ok(Value::Bool(matches!(
            int_float_cmp(i, a),
            Some(std::cmp::Ordering::Greater) | Some(std::cmp::Ordering::Equal)
        ))),
        other => Err(interp.argument_error(format!(
            "comparison of Float with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn f_gt(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    match arg(&args, 0) {
        Value::Float(f) => Ok(Value::Bool(a > f)),
        Value::Int(i) => Ok(Value::Bool(
            int_float_cmp(i, a) == Some(std::cmp::Ordering::Less),
        )),
        other => Err(interp.argument_error(format!(
            "comparison of Float with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn f_ge(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    match arg(&args, 0) {
        Value::Float(f) => Ok(Value::Bool(a >= f)),
        Value::Int(i) => Ok(Value::Bool(matches!(
            int_float_cmp(i, a),
            Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal)
        ))),
        other => Err(interp.argument_error(format!(
            "comparison of Float with {} failed",
            interp.describe(&other)
        ))),
    }
}
fn f_eql(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let a = fval(interp, &recv)?;
    Ok(Value::Bool(
        matches!(arg(&args, 0), Value::Float(f) if a == f),
    ))
}
fn f_hash(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = fval(interp, &recv)?;
    Ok(Value::Int((a.to_bits() & 0x3fff_ffff) as i64))
}
fn f_to_i(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let f = fval(interp, &recv)?;
    if f.is_nan() || f.is_infinite() {
        return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
    }
    Ok(Value::Int(f.trunc() as i64))
}
fn f_self(
    _interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(recv)
}
fn f_to_s(
    interp: &mut Interp,
    recv: Value,
    _args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    Ok(Value::string(float_to_s(fval(interp, &recv)?)))
}
fn round_float(x: f64, nd: i64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return x;
    }
    // Beyond the precision of a Float the value is unchanged.
    if nd > 15 {
        return x;
    }
    if nd < -308 {
        return 0.0;
    }
    let p = 10f64.powi(nd as i32);
    let y = x * p;
    if !y.is_finite() {
        return x;
    }
    let r = if y >= 0.0 {
        (y + 0.5).floor()
    } else {
        (y - 0.5).ceil()
    };
    r / p
}

/// Parse an optional `ndigits` argument for Float rounding methods.
fn ndigits(interp: &mut Interp, args: &[Value]) -> Result<Option<i64>, Flow> {
    if args.is_empty() {
        return Ok(None);
    }
    if args.len() > 1 {
        return Err(interp.argument_error(format!(
            "wrong number of arguments (given {}, expected 0..1)",
            args.len()
        )));
    }
    match &args[0] {
        Value::Nil => Ok(None),
        Value::Int(i) => Ok(Some(*i)),
        _ => Err(interp.type_error("no implicit conversion into Integer")),
    }
}
fn f_round(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let f = fval(interp, &recv)?;
    match ndigits(interp, &args)? {
        None => {
            if !f.is_finite() {
                return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
            }
            Ok(Value::Int(round_float(f, 0) as i64))
        }
        Some(nd) => {
            if nd >= 0 {
                Ok(Value::Float(round_float(f, nd)))
            } else {
                if !f.is_finite() {
                    return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
                }
                Ok(Value::Int(round_float(f, nd) as i64))
            }
        }
    }
}
fn f_floor(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let f = fval(interp, &recv)?;
    match ndigits(interp, &args)? {
        None => {
            if !f.is_finite() {
                return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
            }
            Ok(Value::Int(f.floor() as i64))
        }
        Some(nd) => {
            if nd >= 0 {
                if !f.is_finite() || nd > 15 {
                    return Ok(Value::Float(f));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Float((f * p).floor() / p))
            } else {
                if !f.is_finite() {
                    return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
                }
                if nd < -308 {
                    return Ok(Value::Int(0));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Int(((f * p).floor() / p) as i64))
            }
        }
    }
}
fn f_ceil(interp: &mut Interp, recv: Value, args: Vec<Value>, _b: Option<Rc<ProcObj>>) -> RtResult {
    let f = fval(interp, &recv)?;
    match ndigits(interp, &args)? {
        None => {
            if !f.is_finite() {
                return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
            }
            Ok(Value::Int(f.ceil() as i64))
        }
        Some(nd) => {
            if nd >= 0 {
                if !f.is_finite() || nd > 15 {
                    return Ok(Value::Float(f));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Float((f * p).ceil() / p))
            } else {
                if !f.is_finite() {
                    return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
                }
                if nd < -308 {
                    return Ok(Value::Int(0));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Int(((f * p).ceil() / p) as i64))
            }
        }
    }
}
fn f_truncate(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let f = fval(interp, &recv)?;
    match ndigits(interp, &args)? {
        None => {
            if !f.is_finite() {
                return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
            }
            Ok(Value::Int(f.trunc() as i64))
        }
        Some(nd) => {
            if nd >= 0 {
                if !f.is_finite() || nd > 15 {
                    return Ok(Value::Float(f));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Float((f * p).trunc() / p))
            } else {
                if !f.is_finite() {
                    return Err(interp.raise_exc("FloatDomainError", float_to_s(f)));
                }
                if nd < -308 {
                    return Ok(Value::Int(0));
                }
                let p = 10f64.powi(nd as i32);
                Ok(Value::Int(((f * p).trunc() / p) as i64))
            }
        }
    }
}
fn f_divmod(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let a = fval(interp, &recv)?;
    let b = fval(interp, &arg(&args, 0))?;
    if b == 0.0 {
        return Err(interp.raise_exc("ZeroDivisionError", "divided by 0"));
    }
    let q = (a / b).floor();
    Ok(Value::array(vec![Value::Float(q), Value::Float(a - q * b)]))
}
fn f_coerce(
    interp: &mut Interp,
    recv: Value,
    args: Vec<Value>,
    _b: Option<Rc<ProcObj>>,
) -> RtResult {
    let other = arg(&args, 0);
    match other {
        Value::Int(_) | Value::Float(_) => Ok(Value::array(vec![other, recv])),
        _ => Err(interp.type_error(format!("can't coerce {}", interp.describe(&other)))),
    }
}
