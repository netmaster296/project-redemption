//! (the CRT's ceil) takes its SSE2 path in the game (MXCSR and the x87 exception
//! masks at their defaults) and answers the exact ceiling of its double; here the x87 computes
//! it with `frndint` under rounding-up, which is exact for every double. (_ftol2)
//! takes its SSE2 path too:, done the same way here.

#![cfg(target_arch = "x86")]

use std::arch::asm;

use tsl_party::xp;

/// The game's x87 control word: 53-bit precision, round to nearest, exceptions masked (read
/// in the running game).
const CW_GAME: u16 = 0x027f;
const CW_UP: u16 = 0x0a7f;
const CW_TRUNC: u16 = 0x0e7f;

/// The sequences' memory, one pointer for all of them (x86 has few registers for operands).
#[repr(C)]
struct Frame {
    saved: u16, // +0
    game: u16,  // +2
    up: u16,    // +4
    trunc: u16, // +6
    f: f32,     // +8 a float argument (the share, the scale)
    i: i32,     // +12 an integer argument (xp, the product, the percent)
    p: f32,     // +16 a float store
    u: f32,     // +20 the ceil's float store
    d: f64,     // +24 a double (the ceil's argument, _ftol2's)
    q: i64,     // +32 a qword (fild / fistp)
    hundred: f64, // +40 100.0
    pen: f64,   // +48 the penalty count
    fifth: f64, // +56 0.2
    one: f64,   // +64 1.0
    v: f32,     // +72 another float store
}

impl Frame {
    fn new() -> Frame {
        Frame { saved: 0, game: CW_GAME, up: CW_UP, trunc: CW_TRUNC, f: 0.0, i: 0, p: 0.0, u: 0.0, d: 0.0, q: 0, hundred: 100.0, pen: 0.0, fifth: 0.2, one: 1.0, v: 0.0 }
    }
}

/// : fld dword share; fimul dword xp; fstp dword; fld dword
/// fstp qword (ceil's argument), ceil,.
fn bonus_x87(share: f32, xp: i32) -> i32 {
    let mut m = Frame::new();
    m.f = share;
    m.i = xp;
    let out: i32;
    unsafe {
        asm!(
            "fnstcw word ptr [{m}]",
            "fldcw word ptr [{m} + 2]",
            "fld dword ptr [{m} + 8]",
            "fimul dword ptr [{m} + 12]",
            "fstp dword ptr [{m} + 16]",
            "fld dword ptr [{m} + 16]",
            "fstp qword ptr [{m} + 24]",
            // ceil
            "fld qword ptr [{m} + 24]",
            "fldcw word ptr [{m} + 4]",
            "frndint",
            "fldcw word ptr [{m} + 2]",
            "fstp dword ptr [{m} + 20]",
            // _ftol2
            "fld dword ptr [{m} + 20]",
            "fstp qword ptr [{m} + 24]",
            "cvttsd2si {out}, qword ptr [{m} + 24]",
            "fldcw word ptr [{m}]",
            m = in(reg) &mut m as *mut Frame,
            out = out(reg) out,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    out
}

/// (the imul is integer, done before): fild dword; fdiv qword
/// 100.0; fstp dword; fld dword; fstp qword, ceil,.
fn plot_x87(value: i32, percent: i32) -> i32 {
    let mut m = Frame::new();
    m.i = value.wrapping_mul(percent);
    let out: i32;
    unsafe {
        asm!(
            "fnstcw word ptr [{m}]",
            "fldcw word ptr [{m} + 2]",
            "fild dword ptr [{m} + 12]",
            "fdiv qword ptr [{m} + 40]",
            "fstp dword ptr [{m} + 16]",
            "fld dword ptr [{m} + 16]",
            "fstp qword ptr [{m} + 24]",
            "fld qword ptr [{m} + 24]",
            "fldcw word ptr [{m} + 4]",
            "frndint",
            "fldcw word ptr [{m} + 2]",
            "fstp dword ptr [{m} + 20]",
            "fld dword ptr [{m} + 20]",
            "fstp qword ptr [{m} + 24]",
            "cvttsd2si {out}, qword ptr [{m} + 24]",
            "fldcw word ptr [{m}]",
            m = in(reg) &mut m as *mut Frame,
            out = out(reg) out,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    out
}

/// : fild dword percent; fdiv qword 100.0; fstp dword; fld
/// dword; fmul dword scale; fstp dword scale.
fn scale_x87(scale: f32, percent: i32) -> f32 {
    let mut m = Frame::new();
    m.f = scale;
    m.i = percent;
    unsafe {
        asm!(
            "fnstcw word ptr [{m}]",
            "fldcw word ptr [{m} + 2]",
            "fild dword ptr [{m} + 12]",
            "fdiv qword ptr [{m} + 40]",
            "fstp dword ptr [{m} + 16]",
            "fld dword ptr [{m} + 16]",
            "fmul dword ptr [{m} + 8]",
            "fstp dword ptr [{m} + 8]",
            "fldcw word ptr [{m}]",
            m = in(reg) &mut m as *mut Frame,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    m.f
}

/// : fild dword xp; fmul dword scale; fstp dword; fld dword
/// fstp qword, ceil, fistp qword truncating.
fn scaled_xp_x87(xp: i32, scale: f32) -> u32 {
    let mut m = Frame::new();
    m.f = scale;
    m.i = xp;
    unsafe {
        asm!(
            "fnstcw word ptr [{m}]",
            "fldcw word ptr [{m} + 2]",
            "fild dword ptr [{m} + 12]",
            "fmul dword ptr [{m} + 8]",
            "fstp dword ptr [{m} + 16]",
            "fld dword ptr [{m} + 16]",
            "fstp qword ptr [{m} + 24]",
            "fld qword ptr [{m} + 24]",
            "fldcw word ptr [{m} + 4]",
            "frndint",
            "fldcw word ptr [{m} + 2]",
            "fstp dword ptr [{m} + 20]",
            "fld dword ptr [{m} + 20]",
            "fstp dword ptr [{m} + 72]",
            "fld dword ptr [{m} + 72]",
            "fldcw word ptr [{m} + 6]",
            "fistp qword ptr [{m} + 32]",
            "fldcw word ptr [{m}]",
            m = in(reg) &mut m as *mut Frame,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    m.q as u32
}

/// : fild qword xp (high dword 0), fld qword 0.2; fmul qword
/// penalty, 1.0 minus it (fld1; fsubrp in the game: the memory form fsubr here computes
/// the same 1 - x), `fmulp`, `fistp qword` truncating.
fn multiclass_x87(xp: u32, penalty: f64) -> u32 {
    let mut m = Frame::new();
    m.q = xp as i64;
    m.pen = penalty;
    unsafe {
        asm!(
            "fnstcw word ptr [{m}]",
            "fldcw word ptr [{m} + 2]",
            "fild qword ptr [{m} + 32]",
            "fld qword ptr [{m} + 56]",
            "fmul qword ptr [{m} + 48]",
            "fsubr qword ptr [{m} + 64]",
            "fmulp st(1), st(0)",
            "fldcw word ptr [{m} + 6]",
            "fistp qword ptr [{m} + 32]",
            "fldcw word ptr [{m}]",
            m = in(reg) &mut m as *mut Frame,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    m.q as u32
}

/// A small LCG for samples over the whole range.
struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }
}

#[test]
fn runtime_sees_the_float_stores() {
    assert_eq!(bonus_x87(0.07, 100), 7);
    assert_eq!(bonus_x87(0.05, 100), 5);
    assert_eq!(plot_x87(1_677_721_601, 1), 16_777_216);
    assert_eq!(plot_x87(33, 50), 17);
    assert_eq!(scaled_xp_x87(1000, scale_x87(1.0, 110)), 1100);
    assert_eq!(multiclass_x87(10, 3.0), 3);
    assert_eq!(plot_x87(i32::MAX, 1), 21_474_836);
}

#[test]
fn the_party_bonus_is_the_x87s() {
    let mut rng = Lcg(1);
    for share in [xp::bonus_share(1), xp::bonus_share(7), xp::bonus_share(13)] {
        for x in (1..=200_000).chain((0..20_000).map(|_| (rng.next() >> 1) as i32)) {
            assert_eq!(xp::bonus(share, x), bonus_x87(share, x), "share {share} xp {x}");
        }
    }
}

#[test]
fn plot_experience_is_the_x87s() {
    let mut rng = Lcg(2);
    for percent in [1, 5, 10, 25, 33, 50, 66, 75, 99, 100, 101, 150, 200, 1000, -50] {
        for value in -500..=20_000 {
            assert_eq!(xp::plot_amount(value, percent), plot_x87(value, percent), "{value} at {percent}%");
        }
    }
    for _ in 0..200_000 {
        let (value, percent) = (rng.next() as i32, (rng.next() % 2001) as i32 - 1000);
        assert_eq!(xp::plot_amount(value, percent), plot_x87(value, percent), "{value} at {percent}%");
    }
}

#[test]
fn add_experiences_scales_and_amount_are_the_x87s() {
    let mut rng = Lcg(3);
    let mut scales = vec![1.0f32];
    for p in 0..=400 {
        let s = xp::scale_by(1.0, p);
        assert_eq!(s.to_bits(), scale_x87(1.0, p).to_bits(), "{p}%");
        for q in [50, 75, 90, 100, 110, 125, 150] {
            assert_eq!(xp::scale_by(s, q).to_bits(), scale_x87(s, q).to_bits(), "{p}% then {q}%");
        }
        scales.push(s);
    }
    for &s in &scales {
        for x in (1..=3000).chain((0..300).map(|_| (rng.next() >> 1) as i32)) {
            assert_eq!(xp::scaled_xp(x, s), scaled_xp_x87(x, s), "xp {x} scale {s}");
        }
    }
}

#[test]
fn the_multiclass_penalty_is_the_x87s() {
    let mut rng = Lcg(4);
    for penalty in 0..=5 {
        let penalty = penalty as f64;
        for x in (0..=200_000u32).chain((0..50_000).map(|_| rng.next())) {
            assert_eq!(xp::multiclass_xp(x, penalty), multiclass_x87(x, penalty), "xp {x} penalty {penalty}");
        }
    }
}
