//! The game's C runtime (Visual C++ 2008, linked into the game) as far as its table code
//! uses it to read numbers: sscanf's %i, %x and %f, atol and atof. All in the C locale, which
//! the game never leaves (game::CRT_LOCALE_CHANGED stays 0).

/// isspace in the C locale.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The byte at `i`, or NUL past the end (the C string's terminator).
fn at(text: &[u8], i: usize) -> u8 {
    text.get(i).copied().unwrap_or(0)
}

/// What `sscanf(text, "%i")` (or with `hex`, `"%x"`) stores, or None when it stores nothing
/// : white space, a sign, then for %i hex after "0x", octal after "0"
/// else decimal; for %x an optional "0x". Digits accumulate in 32 bits without overflow checks.
pub fn scan_int(text: &[u8], hex: bool) -> Option<i32> {
    let mut i = 0;
    while is_space(at(text, i)) {
        i += 1;
    }
    let mut negative = false;
    match at(text, i) {
        b'-' => {
            negative = true;
            i += 1;
        }
        b'+' => i += 1,
        _ => {}
    }
    let mut radix = if hex { 16 } else { 10 };
    let mut started = false;
    if at(text, i) == b'0' {
        if matches!(at(text, i + 1), b'x' | b'X') {
            i += 2;
            radix = 16;
        } else if hex {
            // A hex number starting with 0: the 0 is read again as a digit.
            started = true;
        } else {
            i += 1;
            started = true;
            radix = 8;
        }
    }
    let mut number: u32 = 0;
    loop {
        let c = at(text, i);
        let digit = match radix {
            16 if c.is_ascii_hexdigit() => (c as char).to_digit(16),
            8 if (b'0'..b'8').contains(&c) => Some((c - b'0') as u32),
            10 if c.is_ascii_digit() => Some((c - b'0') as u32),
            _ => None,
        };
        let Some(digit) = digit else { break };
        number = number.wrapping_mul(radix).wrapping_add(digit);
        started = true;
        i += 1;
    }
    if negative {
        number = number.wrapping_neg();
    }
    started.then_some(number as i32)
}

/// What `sscanf(text, "%f")` stores, or None when it stores nothing: white space, then the
/// characters scanf's float state machine accepts (sign, digits, '.', digits and, after a
/// digit, e/E with a sign and digits), converted to the nearest float.
pub fn scan_float(text: &[u8]) -> Option<f32> {
    let mut i = 0;
    while is_space(at(text, i)) {
        i += 1;
    }
    let start = i;
    if matches!(at(text, i), b'+' | b'-') {
        i += 1;
    }
    let mut digits = 0;
    while at(text, i).is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if at(text, i) == b'.' {
        i += 1;
        while at(text, i).is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mantissa_end = i;
    let mut end = mantissa_end;
    if matches!(at(text, i), b'e' | b'E') {
        i += 1;
        if matches!(at(text, i), b'+' | b'-') {
            i += 1;
        }
        // The runtime converts "1e" or "1e+" as 1: the exponent needs a digit to count.
        if at(text, i).is_ascii_digit() {
            while at(text, i).is_ascii_digit() {
                i += 1;
            }
            end = i;
        }
    }
    Some(parse_decimal::<f32>(&text[start..end]))
}

/// atol: strtol(text, NULL, 10), which clamps out-of-range values to
/// INT_MIN / INT_MAX.
pub fn atol(text: &[u8]) -> i32 {
    let mut i = 0;
    while is_space(at(text, i)) {
        i += 1;
    }
    let negative = at(text, i) == b'-';
    if matches!(at(text, i), b'+' | b'-') {
        i += 1;
    }
    let mut total: i64 = 0;
    while at(text, i).is_ascii_digit() {
        total = (total * 10 + (at(text, i) - b'0') as i64).min(1 << 32);
        i += 1;
    }
    let total = if negative { -total } else { total };
    total.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// atof: white space, then ___strgtold12_l's number - a sign, digits, '.', digits
/// and an exponent introduced by e, E, d or D - as the nearest double; 0 without digits.
pub fn atof(text: &[u8]) -> f64 {
    let mut i = 0;
    while is_space(at(text, i)) {
        i += 1;
    }
    let start = i;
    if matches!(at(text, i), b'+' | b'-') {
        i += 1;
    }
    let mut digits = 0;
    while at(text, i).is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if at(text, i) == b'.' {
        i += 1;
        while at(text, i).is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    let mut number = text[start..i].to_vec();
    if matches!(at(text, i), b'e' | b'E' | b'd' | b'D') {
        let mut j = i + 1;
        let mut exponent = vec![b'e'];
        if matches!(at(text, j), b'+' | b'-') {
            exponent.push(at(text, j));
            j += 1;
        }
        if at(text, j).is_ascii_digit() {
            while at(text, j).is_ascii_digit() {
                exponent.push(at(text, j));
                j += 1;
            }
            number.extend(exponent);
        }
    }
    parse_decimal::<f64>(&number)
}

/// Rust's correctly rounded conversion of an already-validated decimal number.
fn parse_decimal<T: std::str::FromStr + Default>(number: &[u8]) -> T {
    std::str::from_utf8(number).ok().and_then(|s| s.parse().ok()).unwrap_or_default()
}

/// `(float)value` as the game's x87 code stores it (fstp dword): round to nearest.
pub fn to_f32(value: f64) -> f32 {
    value as f32
}

/// An f32 after an x87 load and store (fld dword / fstp dword): a signalling NaN comes out
/// quiet; everything else is unchanged.
pub fn through_x87(value: f32) -> f32 {
    let bits = value.to_bits();
    if value.is_nan() && bits & 0x0040_0000 == 0 { f32::from_bits(bits | 0x0040_0000) } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_int_reads_like_percent_i() {
        assert_eq!(scan_int(b"12", false), Some(12));
        assert_eq!(scan_int(b"  -7xyz", false), Some(-7));
        assert_eq!(scan_int(b"0x1F", false), Some(31));
        assert_eq!(scan_int(b"0X1f", false), Some(31));
        assert_eq!(scan_int(b"017", false), Some(15));
        assert_eq!(scan_int(b"09", false), Some(0));
        assert_eq!(scan_int(b"0", false), Some(0));
        assert_eq!(scan_int(b"-0x10", false), Some(-16));
        assert_eq!(scan_int(b"0x", false), None);
        assert_eq!(scan_int(b"0xg", false), None);
        assert_eq!(scan_int(b"", false), None);
        assert_eq!(scan_int(b"-", false), None);
        assert_eq!(scan_int(b"****", false), None);
        assert_eq!(scan_int(b"1.5", false), Some(1));
        // No overflow checks: digits wrap in 32 bits.
        assert_eq!(scan_int(b"4294967297", false), Some(1));
        assert_eq!(scan_int(b"2147483648", false), Some(i32::MIN));
    }

    #[test]
    fn scan_int_reads_like_percent_x() {
        assert_eq!(scan_int(b"0x1F", true), Some(31));
        assert_eq!(scan_int(b"ff", true), Some(255));
        assert_eq!(scan_int(b"0", true), Some(0));
        assert_eq!(scan_int(b"010", true), Some(16));
        assert_eq!(scan_int(b"0xZZ", true), None);
        assert_eq!(scan_int(b"0xFFFFFFFF", true), Some(-1));
    }

    #[test]
    fn scan_float_reads_like_percent_f() {
        assert_eq!(scan_float(b"1.5"), Some(1.5));
        assert_eq!(scan_float(b" -0.25abc"), Some(-0.25));
        assert_eq!(scan_float(b".5"), Some(0.5));
        assert_eq!(scan_float(b"5."), Some(5.0));
        assert_eq!(scan_float(b"1e3"), Some(1000.0));
        assert_eq!(scan_float(b"1e"), Some(1.0));
        assert_eq!(scan_float(b"1e+"), Some(1.0));
        assert_eq!(scan_float(b"2E-1"), Some(0.2));
        // scanf has no d exponent, and no inf or nan.
        assert_eq!(scan_float(b"1d2"), Some(1.0));
        assert_eq!(scan_float(b"inf"), None);
        assert_eq!(scan_float(b"."), None);
        assert_eq!(scan_float(b""), None);
        assert_eq!(scan_float(b"-"), None);
        assert_eq!(scan_float(b"-0").map(f32::to_bits), Some((-0.0f32).to_bits()));
    }

    #[test]
    fn atol_clamps_like_strtol() {
        assert_eq!(atol(b" 42abc"), 42);
        assert_eq!(atol(b"-17"), -17);
        assert_eq!(atol(b"+5"), 5);
        assert_eq!(atol(b"0x10"), 0);
        assert_eq!(atol(b""), 0);
        assert_eq!(atol(b"99999999999"), i32::MAX);
        assert_eq!(atol(b"-99999999999"), i32::MIN);
    }

    #[test]
    fn atof_reads_like_strgtold12() {
        assert_eq!(atof(b"1.25"), 1.25);
        assert_eq!(atof(b"  -3"), -3.0);
        assert_eq!(atof(b"1d2"), 100.0);
        assert_eq!(atof(b"1D-1"), 0.1);
        assert_eq!(atof(b"2e"), 2.0);
        assert_eq!(atof(b"abc"), 0.0);
        assert_eq!(atof(b"-").to_bits(), 0.0f64.to_bits());
        assert_eq!(atof(b"-0").to_bits(), (-0.0f64).to_bits());
        assert_eq!(to_f32(atof(b"0.1")), 0.1f32);
    }

    #[test]
    fn x87_quiets_signalling_nans() {
        let signalling = f32::from_bits(0x7f80_0001);
        assert_eq!(through_x87(signalling).to_bits(), 0x7fc0_0001);
        assert_eq!(through_x87(1.5), 1.5);
        assert_eq!(through_x87(f32::NAN).to_bits(), f32::NAN.to_bits());
    }
}
