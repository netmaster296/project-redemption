//! Engine functions rewritten in Rust, following the game's handlers (CSWVirtualMachineCommands
//! the routine table is filled in InitializeCommands). So far the pure ones: math
//! strings, conversions, vectors and units, which read no game state.
//!
//! Each takes its arguments in parameter order (a vector as its three floats) and returns the
//! values it pushes, or None for arguments it can't be sure to handle as the game does (the
//! caller then leaves the call to the game).
//!
//! The game computes on the x87 in double precision (MSVC's default precision control), so
//! the float functions widen to f64, compute, and round to f32 once, as the game does. Its
//! constants are float values widened to double (0.3048 is 0.30480000376701355).

use crate::nss::Param;
use crate::vm::Value;

pub type Builtin = fn(&[Value]) -> Option<Vec<Value>>;

/// The arguments of a call in parameter order, from its stack slots (bottom to top). The
/// first parameter is on top; a vector's three slots stay x, y, z.
pub fn args_from_slots(params: &[Param], slots: &[Value]) -> Option<Vec<Value>> {
    let mut args = Vec::with_capacity(slots.len());
    let mut top = slots.len();
    for param in params {
        let n = param.ty.slots();
        let start = top.checked_sub(n)?;
        args.extend_from_slice(&slots[start..top]);
        top = start;
    }
    (top == 0).then_some(args)
}

/// pi/180 and 180/pi as the game has them.
pub const DEGREES_TO_RADIANS: f64 = 0.017_453_292_384_743_69;
pub const RADIANS_TO_DEGREES: f64 = 57.295_776_367_187_5;
const FEET_TO_METERS: f64 = 0.304_800_003_767_013_55;
const YARDS_TO_METERS: f64 = 0.914_399_981_498_718_3;
/// Seconds in a combat round (3 in KOTOR) and rounds in a turn.
const ROUND_SECONDS: f64 = 3.0;
const TURN_ROUNDS: f64 = 10.0;

/// The Rust implementation of the engine function called `name` in nwscript.nss, if any.
pub fn find(name: &str) -> Option<Builtin> {
    Some(match name {
        "abs" => abs,
        "fabs" => |a| Some(vec![Value::Float(float(a, 0)?.abs())]),
        "cos" => |a| trig(a, f64::cos),
        "sin" => |a| trig(a, f64::sin),
        "tan" => |a| trig(a, f64::tan),
        "acos" => |a| inverse_trig(a, f64::acos),
        "asin" => |a| inverse_trig(a, f64::asin),
        "atan" => atan,
        "log" => log,
        "pow" => pow,
        "sqrt" => sqrt,
        "GetStringLength" => string_length,
        "GetStringUpperCase" => |a| Some(vec![Value::String(string(a, 0)?.to_ascii_uppercase())]),
        "GetStringLowerCase" => |a| Some(vec![Value::String(string(a, 0)?.to_ascii_lowercase())]),
        "GetStringLeft" => string_left,
        "GetStringRight" => string_right,
        "InsertString" => insert_string,
        "GetSubString" => sub_string,
        "FindSubString" => find_sub_string,
        "IntToString" => |a| Some(vec![Value::String(int(a, 0)?.to_string())]),
        "IntToHexString" => |a| Some(vec![Value::String(format!("0x{:08x}", int(a, 0)? as u32))]),
        "IntToFloat" => |a| Some(vec![Value::Float(int(a, 0)? as f32)]),
        "FloatToInt" => float_to_int,
        "FloatToString" => float_to_string,
        "StringToInt" => |a| Some(vec![Value::Int(atol(string(a, 0)?))]),
        "StringToFloat" => |a| Some(vec![Value::Float(atof(string(a, 0)?) as f32)]),
        "ObjectToString" => |a| match a.first()? {
            Value::Object(o) => Some(vec![Value::String(format!("{o:x}"))]),
            _ => None,
        },
        "Vector" => |a| Some(vector([float(a, 0)?, float(a, 1)?, float(a, 2)?])),
        "VectorMagnitude" => |a| Some(vec![Value::Float(magnitude(vector_arg(a)?))]),
        "VectorNormalize" => vector_normalize,
        "AngleToVector" => angle_to_vector,
        "VectorToAngle" => vector_to_angle,
        "FeetToMeters" => |a| Some(vec![Value::Float((float(a, 0)? as f64 * FEET_TO_METERS) as f32)]),
        "YardsToMeters" => |a| Some(vec![Value::Float((float(a, 0)? as f64 * YARDS_TO_METERS) as f32)]),
        "RoundsToSeconds" => |a| Some(vec![Value::Float((int(a, 0)? as f32 as f64 * ROUND_SECONDS) as f32)]),
        "TurnsToSeconds" => {
            |a| Some(vec![Value::Float((int(a, 0)? as f32 as f64 * ROUND_SECONDS * TURN_ROUNDS) as f32)])
        }
        _ => return None,
    })
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn float(args: &[Value], i: usize) -> Option<f32> {
    match args.get(i)? {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    match args.get(i)? {
        Value::String(v) => Some(v),
        _ => None,
    }
}

fn vector_arg(args: &[Value]) -> Option<[f32; 3]> {
    Some([float(args, 0)?, float(args, 1)?, float(args, 2)?])
}

fn vector(v: [f32; 3]) -> Vec<Value> {
    v.map(Value::Float).to_vec()
}

// --- math ----------------------------------------------------

/// abs: C's abs, so abs(INT_MIN) stays INT_MIN.
fn abs(args: &[Value]) -> Option<Vec<Value>> {
    Some(vec![Value::Int(int(args, 0)?.wrapping_abs())])
}

/// cos, sin, tan take degrees.
fn trig(args: &[Value], f: fn(f64) -> f64) -> Option<Vec<Value>> {
    Some(vec![Value::Float(f(float(args, 0)? as f64 * DEGREES_TO_RADIANS) as f32)])
}

/// acos and asin return degrees, and 0 outside -1..=1.
fn inverse_trig(args: &[Value], f: fn(f64) -> f64) -> Option<Vec<Value>> {
    let x = float(args, 0)?;
    let result = if x.abs() <= 1.0 { degrees(f(x as f64)) } else { 0.0 };
    Some(vec![Value::Float(result)])
}

/// atan returns degrees.
fn atan(args: &[Value]) -> Option<Vec<Value>> {
    Some(vec![Value::Float(degrees((float(args, 0)? as f64).atan()))])
}

/// Radians to degrees as the game does it: the radians are rounded to a float first, which is
/// why acos(0) comes out as exactly 90.
fn degrees(radians: f64) -> f32 {
    (radians as f32 as f64 * RADIANS_TO_DEGREES) as f32
}

/// Natural log; 0 for x <= 0.
fn log(args: &[Value]) -> Option<Vec<Value>> {
    let x = float(args, 0)?;
    Some(vec![Value::Float(if x > 0.0 { (x as f64).ln() as f32 } else { 0.0 })])
}

/// pow(value, exponent); 0 for 0 to a negative power.
fn pow(args: &[Value]) -> Option<Vec<Value>> {
    let (x, y) = (float(args, 0)?, float(args, 1)?);
    let result = if x != 0.0 || y >= 0.0 { (x as f64).powf(y as f64) as f32 } else { 0.0 };
    Some(vec![Value::Float(result)])
}

/// 0 for x <= 0.
fn sqrt(args: &[Value]) -> Option<Vec<Value>> {
    let x = float(args, 0)?;
    Some(vec![Value::Float(if x > 0.0 { (x as f64).sqrt() as f32 } else { 0.0 })])
}

// --- strings (CExoString's Left, Right, SubString, Find and Insert) ------------------------

/// strlen: up to any NUL.
fn string_length(args: &[Value]) -> Option<Vec<Value>> {
    Some(vec![Value::Int(string(args, 0)?.chars().take_while(|&c| c != '\0').count() as i32)])
}

/// The first n characters; "" for n < 0.
fn string_left(args: &[Value]) -> Option<Vec<Value>> {
    let (s, n) = (string(args, 0)?, int(args, 1)?);
    let n = usize::try_from(n).unwrap_or(0).min(s.chars().count());
    Some(vec![Value::String(s.chars().take(n).collect())])
}

/// The last n characters; "" for n < 0.
fn string_right(args: &[Value]) -> Option<Vec<Value>> {
    let (s, n) = (string(args, 0)?, int(args, 1)?);
    let len = s.chars().count();
    let n = usize::try_from(n).unwrap_or(0).min(len);
    Some(vec![Value::String(s.chars().skip(len - n).collect())])
}

/// InsertString(destination, string, position): only strictly inside the destination, so
/// appending (position == length) and inserting into "" leave it unchanged.
fn insert_string(args: &[Value]) -> Option<Vec<Value>> {
    let (dest, s, pos) = (string(args, 0)?, string(args, 1)?, int(args, 2)?);
    let chars: Vec<char> = dest.chars().collect();
    let result = match usize::try_from(pos) {
        Ok(pos) if !s.is_empty() && pos < chars.len() => {
            chars[..pos].iter().chain(s.chars().collect::<Vec<_>>().iter()).chain(&chars[pos..]).collect()
        }
        _ => dest.to_string(),
    };
    Some(vec![Value::String(result)])
}

/// GetSubString(string, start, count): "" for a start outside the string or a count of 0; a
/// negative count runs to the end.
fn sub_string(args: &[Value]) -> Option<Vec<Value>> {
    let (s, start, count) = (string(args, 0)?, int(args, 1)?, int(args, 2)?);
    let chars: Vec<char> = s.chars().collect();
    let result = match usize::try_from(start) {
        Ok(start) if start < chars.len() && count != 0 => {
            let end = if count < 0 { chars.len() } else { chars.len().min(start + count as usize) };
            chars[start..end].iter().collect()
        }
        _ => String::new(),
    };
    Some(vec![Value::String(result)])
}

/// The first position of the substring, or -1. Empty strings are left to the game: whether
/// one is a null CExoString (-1) or "" (found at 0) isn't visible from the value.
fn find_sub_string(args: &[Value]) -> Option<Vec<Value>> {
    let (s, sub) = (string(args, 0)?, string(args, 1)?);
    if s.is_empty() || sub.is_empty() {
        return None;
    }
    let chars: Vec<char> = s.chars().collect();
    let needle: Vec<char> = sub.chars().collect();
    let found = chars.windows(needle.len()).position(|w| w == needle.as_slice());
    Some(vec![Value::Int(found.map_or(-1, |i| i as i32))])
}

// --- conversions -------------------------------------------------------------------------

/// _ftol: truncates; NaN and out-of-range values give INT_MIN.
fn float_to_int(args: &[Value]) -> Option<Vec<Value>> {
    let x = float(args, 0)?;
    let result = if x.is_nan() || x >= 2_147_483_648.0 || x < -2_147_483_648.0 { i32::MIN } else { x.trunc() as i32 };
    Some(vec![Value::Int(result)])
}

/// FloatToString(value, width, decimals): printf("%<width>.<decimals>f\n") with width clamped
/// to 0..=18 and decimals to 0..=9 - including the newline, which the game's format string
/// really has. The game's C runtime prints at most 17 significant digits and rounds halves
/// away from zero.
fn float_to_string(args: &[Value]) -> Option<Vec<Value>> {
    let (x, width, decimals) = (float(args, 0)?, int(args, 1)?, int(args, 2)?);
    let width = width.clamp(0, 18) as usize;
    let decimals = decimals.clamp(0, 9) as usize;
    let digits = fixed(x as f64, decimals)?;
    Some(vec![Value::String(format!("{digits:>width$}\n"))])
}

/// `value` with `decimals` decimals, as the old MSVC printf does it: the 17 significant digits
/// it produces, then rounded half away from zero. None for values it would print as inf/nan.
fn fixed(value: f64, decimals: usize) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    // printf keeps the sign of -0.0 ("-0.000").
    let negative = value.is_sign_negative();
    // 17 significant digits and the decimal exponent, from Rust's correctly rounded output.
    let sci = format!("{:.16e}", value.abs());
    let (mantissa, exponent) = sci.split_once('e')?;
    let exponent: i32 = exponent.parse().ok()?;
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // Position of the decimal point within `digits`, then pad so every needed digit exists.
    let mut point = exponent + 1;
    if point < 0 {
        digits.splice(0..0, std::iter::repeat_n(0, (-point) as usize));
        point = 0;
    }
    let point = point as usize;
    let keep = point + decimals;
    if digits.len() < keep + 1 {
        digits.resize(keep + 1, 0);
    }
    let round_up = digits[keep] >= 5;
    digits.truncate(keep);
    if round_up {
        let mut i = keep;
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let int_len = digits.len() - decimals;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if int_len == 0 {
        out.push('0');
    }
    out.extend(digits[..int_len].iter().map(|d| (b'0' + d) as char));
    if decimals > 0 {
        out.push('.');
        out.extend(digits[int_len..].iter().map(|d| (b'0' + d) as char));
    }
    Some(out)
}

fn is_c_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// C's atol as the game's runtime has it: whitespace, a sign, digits; out-of-range values
/// clamp to INT_MAX / INT_MIN, as strtol does.
fn atol(s: &str) -> i32 {
    let s = s.trim_start_matches(is_c_space);
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let mut total: i64 = 0;
    for c in digits.chars().take_while(char::is_ascii_digit) {
        total = (total * 10 + (c as i64 - '0' as i64)).min(1 << 32);
    }
    let total = if negative { -total } else { total };
    total.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// C's atof: the longest prefix that reads as a decimal number, else 0.
fn atof(s: &str) -> f64 {
    let s = s.trim_start_matches(is_c_space);
    let bytes = s.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let digits_start = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
    }
    if end == digits_start || (end == digits_start + 1 && bytes[digits_start] == b'.') {
        return 0.0;
    }
    // An exponent only counts if digits follow it.
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut e = end + 1;
        if matches!(bytes.get(e), Some(b'+' | b'-')) {
            e += 1;
        }
        if bytes.get(e).is_some_and(u8::is_ascii_digit) {
            while bytes.get(e).is_some_and(u8::is_ascii_digit) {
                e += 1;
            }
            end = e;
        }
    }
    s[..end].parse().unwrap_or(0.0)
}

// --- vectors ------------------------------------------------------------------------------

/// vector_magnitude: the squares summed z + (y + x), the sum stored as a float
/// then its square root, stored as a float too. Without the first rounding, (cos 45, sin 45)
/// comes out exactly 1 instead of 0.99999994, and normalize leaves it a bit short.
pub fn magnitude([x, y, z]: [f32; 3]) -> f32 {
    let (x, y, z) = (x as f64, y as f64, z as f64);
    let squares = (z * z + (y * y + x * x)) as f32;
    (squares as f64).sqrt() as f32
}

/// normalize: (1, 0, 0) for vectors shorter than 1e-9.
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let m = magnitude(v);
    if (m as f64) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / m as f64) as f32;
    v.map(|c| (inverse as f64 * c as f64) as f32)
}

/// VectorNormalize: the zero vector stays zero (rather than normalize's (1, 0, 0)).
fn vector_normalize(args: &[Value]) -> Option<Vec<Value>> {
    let v = vector_arg(args)?;
    Some(vector(if v == [0.0; 3] { [0.0; 3] } else { normalize(v) }))
}

/// AngleToVector: degrees to a unit vector in the ground plane. Unlike cos and sin, it rounds
/// the radians to a float first (so 90 gives x = cos(1.5707964) = -4.371139e-8).
fn angle_to_vector(args: &[Value]) -> Option<Vec<Value>> {
    let a = (float(args, 0)? as f64 * DEGREES_TO_RADIANS) as f32 as f64;
    Some(vector([a.cos() as f32, a.sin() as f32, 0.0]))
}

/// VectorToAngle, with the game's bug: acos of the normalized x, in radians, but mirrored as
/// 360 - angle for negative y as though it were degrees.
fn vector_to_angle(args: &[Value]) -> Option<Vec<Value>> {
    let [x, y, _] = normalize(vector_arg(args)?);
    let angle = (x as f64).acos() as f32;
    Some(vec![Value::Float(if y < 0.0 { (360.0 - angle as f64) as f32 } else { angle })])
}

#[cfg(test)]
mod tests {
    #[test]
    fn normalize_rounds_the_squares_like_the_game() {
        // Location(..., 45.0) in the game: (0x3f3504f4, 0x3f3504f4, 0).
        let c = 0.707_106_77_f32; // cos and sin of 45 degrees as floats: 0x3f3504f3
        assert_eq!(c.to_bits(), 0x3f35_04f3);
        let n = normalize([c, c, 0.0]);
        assert_eq!((n[0].to_bits(), n[1].to_bits()), (0x3f35_04f4, 0x3f35_04f4));
        assert_eq!(magnitude([c, c, 0.0]).to_bits(), 0x3f7f_ffff);
    }

    use super::*;

    fn call(name: &str, args: &[Value]) -> Vec<Value> {
        find(name).unwrap()(args).unwrap()
    }

    fn s(v: &str) -> Value {
        Value::String(v.into())
    }

    fn f(v: f32) -> Value {
        Value::Float(v)
    }

    fn approx(values: Vec<Value>, expected: f32) -> bool {
        matches!(values[..], [Value::Float(v)] if (v - expected).abs() < 1e-4)
    }

    #[test]
    fn trig_is_in_degrees() {
        assert!(approx(call("cos", &[f(60.0)]), 0.5));
        assert!(approx(call("acos", &[f(0.5)]), 60.0));
        assert!(approx(call("atan", &[f(1.0)]), 45.0));
        assert_eq!(call("acos", &[f(2.0)]), [f(0.0)]);
        assert_eq!(call("sqrt", &[f(-4.0)]), [f(0.0)]);
        assert_eq!(call("pow", &[f(0.0), f(-1.0)]), [f(0.0)]);
        assert_eq!(call("abs", &[Value::Int(i32::MIN)]), [Value::Int(i32::MIN)]);
    }

    #[test]
    fn string_edge_cases_follow_cexostring() {
        assert_eq!(call("GetStringLeft", &[s("abc"), Value::Int(-1)]), [s("")]);
        assert_eq!(call("GetStringRight", &[s("abc"), Value::Int(9)]), [s("abc")]);
        assert_eq!(call("GetSubString", &[s("abcdef"), Value::Int(2), Value::Int(-1)]), [s("cdef")]);
        assert_eq!(call("GetSubString", &[s("abc"), Value::Int(3), Value::Int(1)]), [s("")]);
        assert_eq!(call("InsertString", &[s("abc"), s("X"), Value::Int(1)]), [s("aXbc")]);
        assert_eq!(call("InsertString", &[s("abc"), s("X"), Value::Int(3)]), [s("abc")]);
        assert_eq!(call("FindSubString", &[s("hello"), s("ll")]), [Value::Int(2)]);
        assert!(find("FindSubString").unwrap()(&[s("hello"), s("")]).is_none());
    }

    #[test]
    fn conversions() {
        assert_eq!(call("FloatToString", &[f(2.5), Value::Int(1), Value::Int(0)]), [s("3\n")]);
        assert_eq!(call("FloatToString", &[f(-0.125), Value::Int(8), Value::Int(2)]), [s("   -0.13\n")]);
        assert_eq!(call("FloatToString", &[f(1.5), Value::Int(18), Value::Int(9)]), [s("       1.500000000\n")]);
        assert_eq!(call("FloatToInt", &[f(-2.7)]), [Value::Int(-2)]);
        assert_eq!(call("FloatToInt", &[f(f32::NAN)]), [Value::Int(i32::MIN)]);
        assert_eq!(call("StringToInt", &[s("  -42abc")]), [Value::Int(-42)]);
        assert_eq!(call("StringToFloat", &[s("1.5e2x")]), [f(150.0)]);
        assert_eq!(call("StringToFloat", &[s("abc")]), [f(0.0)]);
        assert_eq!(call("IntToHexString", &[Value::Int(-1)]), [s("0xffffffff")]);
        assert_eq!(call("RoundsToSeconds", &[Value::Int(2)]), [f(6.0)]);
    }

    /// Results the game gave in the in-game self-test, where a first version differed.
    #[test]
    fn matches_the_game_where_it_once_differed() {
        assert_eq!(call("acos", &[f(0.0)]), [f(90.0)]);
        assert_eq!(call("acos", &[f(0.5)]), [f(60.0)]);
        assert_eq!(call("acos", &[f(-1.0)]), [f(180.0)]);
        assert_eq!(call("asin", &[f(0.125)]), [f(7.180755)]);
        assert_eq!(call("atan", &[f(1.0)]), [f(45.0)]);
        assert_eq!(call("atan", &[f(0.125)]), [f(7.125016)]);
        assert_eq!(call("AngleToVector", &[f(90.0)]), [f(-4.371139e-8), f(1.0), f(0.0)]);
        assert_eq!(call("AngleToVector", &[f(60.0)]), [f(0.49999997), f(0.86602545), f(0.0)]);
        assert_eq!(call("AngleToVector", &[f(0.1)]), [f(0.99999845), f(0.0017453283), f(0.0)]);
        assert_eq!(call("FloatToString", &[f(-0.0), Value::Int(0), Value::Int(3)]), [s("-0.000
")]);
        assert_eq!(call("StringToInt", &[s("2147483648")]), [Value::Int(i32::MAX)]);
    }

    #[test]
    fn vectors() {
        assert_eq!(call("VectorMagnitude", &[f(3.0), f(4.0), f(0.0)]), [f(5.0)]);
        assert_eq!(call("VectorNormalize", &[f(0.0), f(0.0), f(0.0)]), [f(0.0), f(0.0), f(0.0)]);
        assert_eq!(call("VectorNormalize", &[f(0.0), f(2.0), f(0.0)]), [f(0.0), f(1.0), f(0.0)]);
        // The game's VectorToAngle: radians, mirrored as if degrees.
        let [Value::Float(down)] = call("VectorToAngle", &[f(0.0), f(-1.0), f(0.0)])[..] else { panic!() };
        assert!((down - (360.0 - std::f32::consts::FRAC_PI_2)).abs() < 1e-4);
    }
}
