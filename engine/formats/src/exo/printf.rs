//! Conversions: `d i u o x X c s p %` and `e E f g G` with the flags `- + space # 0`, a width
//! and a precision (digits or `*`) and the size prefixes `h l ll I I32 I64`. `%n` (refused by
//! that CRT unless enabled) and the wide forms (`%S`, `%C`, `%ls`) return None.

/// One argument as the format reads it off the stack.
#[derive(Clone, Copy, Debug)]
pub enum Arg<'a> {
    /// A 32-bit word (int, unsigned, char, pointer).
    Int(i32),
    /// A 64-bit word (`%I64d`, `%lld`).
    Int64(i64),
    /// A double (`%f`, `%e`, `%g`).
    Double(f64),
    /// A `char *` (None: a null pointer, printed "(null)").
    Str(Option<&'a [u8]>),
}

const FL_SIGN: u32 = 1;
const FL_SIGNSP: u32 = 2;
const FL_LEFT: u32 = 4;
const FL_LEADZERO: u32 = 8;
const FL_ALTERNATE: u32 = 0x80;

struct Args<'a, 'b> {
    list: &'b [Arg<'a>],
    next: usize,
}

impl<'a> Args<'a, '_> {
    fn take(&mut self) -> Option<Arg<'a>> {
        let a = *self.list.get(self.next)?;
        self.next += 1;
        Some(a)
    }
    fn int(&mut self) -> Option<i32> {
        match self.take()? {
            Arg::Int(v) => Some(v),
            Arg::Int64(v) => Some(v as i32),
            _ => None,
        }
    }
    fn int64(&mut self) -> Option<i64> {
        match self.take()? {
            Arg::Int64(v) => Some(v),
            Arg::Int(v) => Some(v as u32 as i64),
            _ => None,
        }
    }
}

/// `_vsnprintf` with room enough: the text it writes (without the NUL), None for what this
/// port does not support.
pub fn sprintf(fmt: &[u8], args: &[Arg]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut a = Args { list: args, next: 0 };
    let mut i = 0;
    while i < fmt.len() && fmt[i] != 0 {
        let c = fmt[i];
        i += 1;
        if c != b'%' {
            out.push(c);
            continue;
        }
        let mut flags = 0u32;
        while let Some(&f) = fmt.get(i) {
            match f {
                b'-' => flags |= FL_LEFT,
                b'+' => flags |= FL_SIGN,
                b' ' => flags |= FL_SIGNSP,
                b'#' => flags |= FL_ALTERNATE,
                b'0' => flags |= FL_LEADZERO,
                _ => break,
            }
            i += 1;
        }
        let mut width: i32 = 0;
        if fmt.get(i) == Some(&b'*') {
            width = a.int()?;
            if width < 0 {
                flags |= FL_LEFT;
                width = width.wrapping_neg();
            }
            i += 1;
        } else {
            while let Some(&d) = fmt.get(i).filter(|d| d.is_ascii_digit()) {
                width = width.wrapping_mul(10).wrapping_add((d - b'0') as i32);
                i += 1;
            }
        }
        let mut precision: i32 = -1;
        if fmt.get(i) == Some(&b'.') {
            i += 1;
            precision = 0;
            if fmt.get(i) == Some(&b'*') {
                precision = a.int()?;
                if precision < 0 {
                    precision = -1;
                }
                i += 1;
            } else {
                while let Some(&d) = fmt.get(i).filter(|d| d.is_ascii_digit()) {
                    precision = precision.wrapping_mul(10).wrapping_add((d - b'0') as i32);
                    i += 1;
                }
            }
        }
        // Size prefixes.
        let mut wide64 = false;
        let mut short = false;
        loop {
            match fmt.get(i) {
                Some(b'h') => {
                    short = true;
                    i += 1;
                }
                Some(b'l') => {
                    if fmt.get(i + 1) == Some(&b'l') {
                        wide64 = true;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                Some(b'I') => {
                    if fmt[i + 1..].starts_with(b"64") {
                        wide64 = true;
                        i += 3;
                    } else if fmt[i + 1..].starts_with(b"32") {
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
                _ => break,
            }
        }
        let conv = *fmt.get(i)?;
        i += 1;
        let mut prefix: Vec<u8> = Vec::new();
        let text: Vec<u8> = match conv {
            b'%' => vec![b'%'],
            b'c' => vec![a.int()? as u8],
            b's' => {
                let s = match a.take()? {
                    Arg::Str(s) => s,
                    _ => return None,
                };
                let s = s.unwrap_or(b"(null)");
                let s = &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())];
                let n = if precision < 0 { s.len() } else { s.len().min(precision as usize) };
                s[..n].to_vec()
            }
            b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'p' => {
                let (radix, upper, signed) = match conv {
                    b'd' | b'i' => (10u64, false, true),
                    b'u' => (10, false, false),
                    b'o' => (8, false, false),
                    b'x' => (16, false, false),
                    _ => (16, true, false),
                };
                let mut prec = precision;
                if conv == b'p' {
                    prec = 8;
                    flags &= !FL_ALTERNATE;
                }
                let raw: i64 = if wide64 {
                    a.int64()?
                } else {
                    let v = a.int()?;
                    if short {
                        if signed { v as i16 as i64 } else { v as u16 as i64 }
                    } else if signed {
                        v as i64
                    } else {
                        v as u32 as i64
                    }
                };
                let negative = signed && raw < 0;
                let mut number: u64 = if negative { (raw as i128).unsigned_abs() as u64 } else { raw as u64 };
                if !wide64 && !signed {
                    number &= 0xffff_ffff;
                }
                if prec < 0 {
                    prec = 1;
                } else {
                    flags &= !FL_LEADZERO;
                    prec = prec.min(512);
                }
                if number == 0 && conv != b'o' {
                    flags &= !FL_ALTERNATE;
                }
                let mut digits = Vec::new();
                while prec > 0 || number != 0 {
                    prec -= 1;
                    let d = (number % radix) as u8;
                    number /= radix;
                    digits.push(match d {
                        0..=9 => b'0' + d,
                        _ if upper => b'A' + d - 10,
                        _ => b'a' + d - 10,
                    });
                }
                digits.reverse();
                if conv == b'o' && flags & FL_ALTERNATE != 0 && (digits.is_empty() || digits[0] != b'0') {
                    digits.insert(0, b'0');
                }
                if (conv == b'x' || conv == b'X') && flags & FL_ALTERNATE != 0 {
                    prefix = if conv == b'x' { b"0x".to_vec() } else { b"0X".to_vec() };
                }
                if signed {
                    if negative {
                        prefix = b"-".to_vec();
                    } else if flags & FL_SIGN != 0 {
                        prefix = b"+".to_vec();
                    } else if flags & FL_SIGNSP != 0 {
                        prefix = b" ".to_vec();
                    }
                }
                digits
            }
            b'e' | b'E' | b'f' | b'g' | b'G' => {
                let v = match a.take()? {
                    Arg::Double(v) => v,
                    _ => return None,
                };
                let prec = if precision < 0 { 6 } else { precision.min(512) };
                let mut t = float(v, conv, prec, flags & FL_ALTERNATE != 0);
                if t.first() == Some(&b'-') {
                    t.remove(0);
                    prefix = b"-".to_vec();
                } else if flags & FL_SIGN != 0 {
                    prefix = b"+".to_vec();
                } else if flags & FL_SIGNSP != 0 {
                    prefix = b" ".to_vec();
                }
                t
            }
            _ => return None,
        };
        let padding = (width - text.len() as i32 - prefix.len() as i32).max(0) as usize;
        if flags & (FL_LEFT | FL_LEADZERO) == 0 {
            out.extend(std::iter::repeat_n(b' ', padding));
        }
        out.extend_from_slice(&prefix);
        if flags & FL_LEADZERO != 0 && flags & FL_LEFT == 0 {
            out.extend(std::iter::repeat_n(b'0', padding));
        }
        out.extend_from_slice(&text);
        if flags & FL_LEFT != 0 {
            out.extend(std::iter::repeat_n(b' ', padding));
        }
    }
    Some(out)
}

/// `_fltout2`: the sign, the decimal point's position (value = 0.mantissa * 10^decpt) and the
/// mantissa digits `$I10_OUTPUT` gives at 17 significant digits.
struct Flt {
    negative: bool,
    decpt: i32,
    mantissa: Vec<u8>,
}

fn fltout(v: f64) -> Flt {
    let negative = v.is_sign_negative();
    if v.is_nan() {
        let bits = v.to_bits();
        let quiet = bits & (1 << 51) != 0;
        let mantissa: &[u8] = if negative && quiet && bits & ((1 << 51) - 1) == 0 {
            b"1#IND"
        } else if quiet {
            b"1#QNAN"
        } else {
            b"1#SNAN"
        };
        return Flt { negative, decpt: 1, mantissa: mantissa.to_vec() };
    }
    if v.is_infinite() {
        return Flt { negative, decpt: 1, mantissa: b"1#INF".to_vec() };
    }
    if v == 0.0 {
        return Flt { negative, decpt: 0, mantissa: b"0".to_vec() };
    }
    // The exact decimal expansion (a double has at most 767 significant digits), rounded to 17
    // digits to nearest with a tie going down.
    let s = format!("{:.800e}", v.abs());
    let (m, e) = s.split_once('e').unwrap();
    let mut exp: i32 = e.parse().unwrap();
    let all: Vec<u8> = m.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut mantissa = all[..17].to_vec();
    let rest = &all[17..];
    let up = rest[0] > b'5' || (rest[0] == b'5' && rest[1..].iter().any(|&d| d != b'0'));
    if up {
        let mut k = 16;
        loop {
            if mantissa[k] == b'9' {
                mantissa[k] = b'0';
                if k == 0 {
                    mantissa.insert(0, b'1');
                    mantissa.truncate(17);
                    exp += 1;
                    break;
                }
                k -= 1;
            } else {
                mantissa[k] += 1;
                break;
            }
        }
    }
    while mantissa.len() > 1 && mantissa.last() == Some(&b'0') {
        mantissa.pop();
    }
    Flt { negative, decpt: exp + 1, mantissa }
}

/// `_fptostr`: `digits` mantissa digits ('0' past its end), rounded half up on the next one
/// (only when `digits` >= 0); a carry out of the first digit adds one to `decpt`.
fn fptostr(flt: &mut Flt, digits: i32) -> Vec<u8> {
    let mut buf = vec![b'0'];
    let mut m = 0usize;
    let mut d = digits;
    while d > 0 {
        buf.push(if m < flt.mantissa.len() {
            m += 1;
            flt.mantissa[m - 1]
        } else {
            b'0'
        });
        d -= 1;
    }
    let next = flt.mantissa.get(m).copied().unwrap_or(0);
    if d >= 0 && next >= b'5' {
        let mut k = buf.len() - 1;
        while buf[k] == b'9' {
            buf[k] = b'0';
            k -= 1;
        }
        buf[k] += 1;
    }
    if buf[0] == b'1' {
        flt.decpt += 1;
        buf
    } else {
        buf.remove(0);
        buf
    }
}

/// `%f`'s layout of rounded digits: the integer part (or "0"), then `ndec` fraction digits.
fn layout_f(digits: &[u8], decpt: i32, ndec: i32, alternate: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut src = digits.iter().copied();
    if decpt <= 0 {
        out.push(b'0');
    } else {
        for _ in 0..decpt {
            out.push(src.next().unwrap_or(b'0'));
        }
    }
    if ndec > 0 || alternate {
        out.push(b'.');
    }
    if ndec > 0 {
        let zeros = (-decpt).clamp(0, ndec);
        out.extend(std::iter::repeat_n(b'0', zeros as usize));
        for _ in zeros..ndec {
            out.push(src.next().unwrap_or(b'0'));
        }
    }
    out
}

/// `%e`'s layout: d.ddd and a three-digit exponent.
fn layout_e(digits: &[u8], decpt: i32, ndec: i32, upper: bool, alternate: bool, is_zero: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut src = digits.iter().copied();
    out.push(src.next().unwrap_or(b'0'));
    if ndec > 0 || alternate {
        out.push(b'.');
    }
    for _ in 0..ndec.max(0) {
        out.push(src.next().unwrap_or(b'0'));
    }
    out.push(if upper { b'E' } else { b'e' });
    let exp = if is_zero { 0 } else { decpt - 1 };
    out.push(if exp < 0 { b'-' } else { b'+' });
    out.extend(format!("{:03}", exp.unsigned_abs()).bytes());
    out
}

/// `_cropzeros`: trailing zeros after the point go, and the point with them.
fn crop_zeros(t: &mut Vec<u8>) {
    let Some(point) = t.iter().position(|&b| b == b'.') else { return };
    let end = t[point..].iter().position(|&b| b == b'e' || b == b'E').map_or(t.len(), |e| point + e);
    let mut cut = end;
    while cut > point + 1 && t[cut - 1] == b'0' {
        cut -= 1;
    }
    if cut == point + 1 {
        cut = point;
    }
    t.drain(cut..end);
}

fn float(v: f64, conv: u8, prec: i32, alternate: bool) -> Vec<u8> {
    let mut flt = fltout(v);
    let is_zero = v == 0.0;
    let mut out = Vec::new();
    if flt.negative {
        out.push(b'-');
    }
    match conv {
        b'f' => {
            let n = flt.decpt + prec;
            let digits = fptostr(&mut flt, n);
            out.extend(layout_f(&digits, flt.decpt, prec, alternate));
        }
        b'e' | b'E' => {
            let digits = fptostr(&mut flt, prec + 1);
            out.extend(layout_e(&digits, flt.decpt, prec, conv == b'E', alternate, is_zero));
        }
        _ => {
            let p = if prec == 0 { 1 } else { prec };
            let digits = fptostr(&mut flt, p);
            let magnitude = flt.decpt - 1;
            let mut t = if !is_zero && (magnitude < -4 || magnitude >= p) {
                layout_e(&digits, flt.decpt, p - 1, conv == b'G', alternate, is_zero)
            } else {
                layout_f(&digits, flt.decpt, p - flt.decpt, alternate)
            };
            if !alternate {
                crop_zeros(&mut t);
            }
            out.extend(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(fmt: &str, args: &[Arg]) -> String {
        String::from_utf8(sprintf(fmt.as_bytes(), args).unwrap()).unwrap()
    }

    #[test]
    fn the_games_formats() {
        assert_eq!(f("%d %s", &[Arg::Int(-5), Arg::Str(Some(b"x"))]), "-5 x");
        assert_eq!(f("%02d:%06d %2d|%1d", &[Arg::Int(7), Arg::Int(42), Arg::Int(3), Arg::Int(12)]), "07:000042  3|12");
        assert_eq!(f("%.2X %08x %x %02x", &[Arg::Int(10), Arg::Int(-1), Arg::Int(255), Arg::Int(5)]), "0A ffffffff ff 05");
        assert_eq!(f("%03u %.4d %.2d %c%%", &[Arg::Int(7), Arg::Int(-3), Arg::Int(5), Arg::Int(b'A' as i32)]), "007 -0003 05 A%");
        assert_eq!(f("%.19s|%s", &[Arg::Str(Some(b"abcdefghijklmnopqrstuvwxyz")), Arg::Str(None)]), "abcdefghijklmnopqrs|(null)");
        assert_eq!(f("%f %3.2f %2.3f %.2f", &[Arg::Double(1.5), Arg::Double(3.24159), Arg::Double(0.0005), Arg::Double(-0.004)]), "1.500000 3.24 0.001 -0.00");
    }

    #[test]
    fn rounding_is_half_up_on_the_17_digits() {
        // 0.125 is exact: _fptostr rounds its '5' up.
        assert_eq!(f("%.2f", &[Arg::Double(0.125)]), "0.13");
        assert_eq!(f("%.0f", &[Arg::Double(2.5)]), "3");
        assert_eq!(f("%f", &[Arg::Double(1e20)]), "100000000000000000000.000000");
        assert_eq!(f("%.1f", &[Arg::Double(0.05)]), "0.1");
        assert_eq!(f("%.2f", &[Arg::Double(0.0004)]), "0.00");
        assert_eq!(f("%.2f", &[Arg::Double(0.006)]), "0.01");
        assert_eq!(f("%.0f", &[Arg::Double(0.6)]), "1");
    }

    #[test]
    fn exponents_specials_and_g() {
        assert_eq!(f("%e", &[Arg::Double(12345.678)]), "1.234568e+004");
        assert_eq!(f("%E", &[Arg::Double(0.0)]), "0.000000E+000");
        assert_eq!(f("%f", &[Arg::Double(f64::INFINITY)]), "1.#INF00");
        assert_eq!(f("%.2f", &[Arg::Double(f64::INFINITY)]), "1.#J");
        assert_eq!(f("%.1f", &[Arg::Double(f64::INFINITY)]), "1.$");
        assert_eq!(f("%f", &[Arg::Double(f64::NEG_INFINITY)]), "-1.#INF00");
        assert_eq!(f("%g %g %g", &[Arg::Double(0.0001), Arg::Double(123456789.0), Arg::Double(100.0)]), "0.0001 1.23457e+008 100");
        assert_eq!(f("%g", &[Arg::Double(0.00001)]), "1e-005");
    }

    #[test]
    fn flags_and_widths() {
        assert_eq!(f("[%-5d][%5s][%05s][%+d][% d][%#x][%#o]", &[Arg::Int(1), Arg::Str(Some(b"ab")), Arg::Str(Some(b"ab")), Arg::Int(3), Arg::Int(3), Arg::Int(255), Arg::Int(8)]), "[1    ][   ab][000ab][+3][ 3][0xff][010]");
        assert_eq!(f("[%*d][%.*f][%08.3f]", &[Arg::Int(-4), Arg::Int(7), Arg::Int(1), Arg::Double(2.25), Arg::Double(-1.5)]), "[7   ][2.3][-001.500]");
        assert_eq!(f("%I64d %hd %p", &[Arg::Int64(-1 << 40), Arg::Int(0x18000), Arg::Int(0xab)]), "-1099511627776 -32768 000000AB");
        assert_eq!(sprintf(b"%n", &[Arg::Int(0)]), None);
    }
}
