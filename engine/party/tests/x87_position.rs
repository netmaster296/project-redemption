#![cfg(target_arch = "x86")]

use std::arch::asm;

use tsl_party::position;

#[repr(C)]
struct Frame {
    q: [f32; 4],     // +0 w x y z
    v: [f32; 3],     // +16 the offset
    pad: f32,        // +28
    t: [f32; 9],     // +32 xx yy zz xy xz xw yz yw zw
    out: [f32; 3],   // +68
    saved: u16,      // +80
    game: u16,       // +82
    pad2: u32,       // +84
    two: f64, // +88 2.0
}

fn rotate_x87(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let mut m = Frame { q, v, pad: 0.0, t: [0.0; 9], out: [0.0; 3], saved: 0, game: 0x027f, pad2: 0, two: 2.0 };
    unsafe {
        asm!(
            "fnstcw word ptr [{m} + 80]",
            "fldcw word ptr [{m} + 82]",
            "fld dword ptr [{m} + 4]", "fmul dword ptr [{m} + 4]", "fstp dword ptr [{m} + 32]",
            "fld dword ptr [{m} + 8]", "fmul dword ptr [{m} + 8]", "fstp dword ptr [{m} + 36]",
            "fld dword ptr [{m} + 12]", "fmul dword ptr [{m} + 12]", "fstp dword ptr [{m} + 40]",
            "fld dword ptr [{m} + 4]", "fmul dword ptr [{m} + 8]", "fstp dword ptr [{m} + 44]",
            "fld dword ptr [{m} + 4]", "fmul dword ptr [{m} + 12]", "fstp dword ptr [{m} + 48]",
            "fld dword ptr [{m} + 4]", "fmul dword ptr [{m}]", "fstp dword ptr [{m} + 52]",
            "fld dword ptr [{m} + 8]", "fmul dword ptr [{m} + 12]", "fstp dword ptr [{m} + 56]",
            "fld dword ptr [{m} + 8]", "fmul dword ptr [{m}]", "fstp dword ptr [{m} + 60]",
            "fld dword ptr [{m} + 12]", "fmul dword ptr [{m}]", "fstp dword ptr [{m} + 64]",
            "fld dword ptr [{m} + 24]", "fld dword ptr [{m} + 60]", "fadd dword ptr [{m} + 48]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "fld dword ptr [{m} + 20]", "fld dword ptr [{m} + 64]", "fsubr dword ptr [{m} + 44]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "fld dword ptr [{m} + 16]", "fld dword ptr [{m} + 40]", "fadd dword ptr [{m} + 36]",
            "fmul qword ptr [{m} + 88]", "fld1", "fsubrp st(1), st", "fmulp st(1), st",
            "faddp st(1), st", "faddp st(1), st", "fstp dword ptr [{m} + 68]",
            "fld dword ptr [{m} + 24]", "fld dword ptr [{m} + 52]", "fsubr dword ptr [{m} + 56]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "fld dword ptr [{m} + 20]", "fld dword ptr [{m} + 40]", "fadd dword ptr [{m} + 32]",
            "fmul qword ptr [{m} + 88]", "fld1", "fsubrp st(1), st", "fmulp st(1), st",
            "fld dword ptr [{m} + 16]", "fld dword ptr [{m} + 64]", "fadd dword ptr [{m} + 44]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "faddp st(1), st", "faddp st(1), st", "fstp dword ptr [{m} + 72]",
            "fld dword ptr [{m} + 24]", "fld dword ptr [{m} + 36]", "fadd dword ptr [{m} + 32]",
            "fmul qword ptr [{m} + 88]", "fld1", "fsubrp st(1), st", "fmulp st(1), st",
            "fld dword ptr [{m} + 20]", "fld dword ptr [{m} + 52]", "fadd dword ptr [{m} + 56]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "fld dword ptr [{m} + 16]", "fld dword ptr [{m} + 60]", "fsubr dword ptr [{m} + 48]",
            "fmul qword ptr [{m} + 88]", "fmulp st(1), st",
            "faddp st(1), st", "faddp st(1), st", "fstp dword ptr [{m} + 76]",
            "fldcw word ptr [{m} + 80]",
            m = in(reg) &mut m as *mut Frame,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _,
            out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
        );
    }
    m.out
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

#[test]
fn the_formation_rotation_is_the_x87s() {
    let mut rng = Lcg(7);
    let offsets = [[1.5f32, -0.7, 0.0], [-1.5, 0.8, 0.0], [0.0, 0.0, 0.0], [3.25, 1.125, -2.0]];
    let mut n = 0;
    for _ in 0..4000 {
        let yaw = rng.next() * 180.0;
        let q = position::z_quaternion(position::deg_to_rad(yaw));
        for v in offsets.iter().copied().chain([[rng.next() * 4.0, rng.next() * 4.0, rng.next()]]) {
            let want = rotate_x87(q, v);
            let got = position::rotate(q, v);
            if q[0] == 1.0 || q[0] == -1.0 {
                continue; // the game skips the matrix
            }
            assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits), "yaw {yaw}, offset {v:?}, q {q:?}");
            n += 1;
        }
    }
    assert!(n > 15000);
}
