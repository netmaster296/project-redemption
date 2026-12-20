//! The game's float steps, reproduced. Its x87 unit runs at 53-bit precision (control word
//! 0x027f), so each fadd/fsub/fmul/fdiv rounds exactly as an f64 operation does, and every
//! rounds the result to f32. Float-to-int conversions go through
//! (_ftol2 / _ftol2_sse): truncation toward zero, and the "integer indefinite" 0x80000000 for
//! NaN or anything out of range.

/// : return value truncated toward zero.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 {
        i32::MIN
    } else {
        x.trunc() as i32
    }
}

/// `fild a; fild b; fdivp` (or `fdiv` by a float) rounded to f32 by `fstp dword`.
pub fn div_f32(a: f64, b: f64) -> f32 {
    (a / b) as f32
}

/// An f32 widened as `fld dword` does.
pub fn wide(v: f32) -> f64 {
    v as f64
}

/// A dword passed on through : the bits
/// unchanged, but a signalling NaN comes out quiet (the x87 unit sets the mantissa's top bit).
pub fn x87_copy(bits: u32) -> u32 {
    let nan = bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0;
    if nan { bits | 0x0040_0000 } else { bits }
}
