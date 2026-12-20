//! The scene's wind, as dangly meshes, wind-affected
//! emitters and swaying grass feel it.

use glam::Vec3;

use crate::grass::MsvcRand;
use crate::particles::x87::{frndint, ftol, normalize, scale, sub, w};

type Table = [[f32; 16]; 16];

/// 32-entry trig lookup step (pi / 16).
const LUT_STEP: f64 = std::f64::consts::PI / 16.0;

fn lut_index(a: f32) -> usize {
    let t = ((w(a) * 1.0) / LUT_STEP) as f32;
    (frndint(w(t)) & 0x1f) as usize
}

pub fn cos_lut(a: f32) -> f32 {
    let k = lut_index(a);
    if k == 8 || k == 24 { 0.0 } else { ((k as f64) * LUT_STEP).cos() as f32 }
}

pub fn sin_lut(a: f32) -> f32 {
    let k = lut_index(a);
    if k == 0 || k == 16 { 0.0 } else { ((k as f64) * LUT_STEP).sin() as f32 }
}

/// What AurSetGlobalWind reaches: the scenes by name and their wind managers.
pub trait WindScenes {
    fn find_scene(&mut self, name: &str) -> u32;
    fn set_global_wind(&mut self, scene: u32, v: [f32; 3]);
}

/// AurSetGlobalWind: the scene "mainscene", else "scene"; with
/// one, its wind manager's SetGlobalWind with the three floats (each through the FPU) and true
/// (al 1); with none, false.
pub fn aur_set_global_wind(h: &mut impl WindScenes, v: [f32; 3]) -> bool {
    let mut scene = h.find_scene("mainscene");
    if scene == 0 {
        scene = h.find_scene("scene");
    }
    if scene == 0 {
        return false;
    }
    h.set_global_wind(scene, v.map(crate::key_readers::through_fpu));
    true
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointSource {
    /// +0
    pub pos: [f32; 3],
    pub radius: f32,
    /// : seconds left.
    pub life: f32,
    pub strength: f32,
}

/// WindManager.
#[derive(Clone, Debug, PartialEq)]
pub struct Wind {
    /// : the global wind.
    pub global: Vec3,
    pub stepped: Vec3,
    pub sources: Vec<PointSource>,
    pub yaw: f32,
    pub pitch: f32,
    pub old: Box<Table>,
    pub new: Box<Table>,
    pub timer: f32,
    pub period: f32,
    pub blend: f32,
}

/// : a noise table (cleared, then five octaves; each draw's share stored as a float
/// before it is added).
pub fn noise(rand: &mut MsvcRand) -> Box<Table> {
    let mut t = Box::new([[0.0f32; 16]; 16]);
    let mut c = 16i32;
    while c >= 1 {
        let mut i0 = 0;
        let mut i1 = c;
        while i1 <= 16 {
            let mut j0 = 0;
            let mut j1 = c;
            while j1 <= 16 {
                let r = rand.rand();
                let range = 500 / (16 / c);
                let add = ((r % range) as f64 / 1000.0) as f32;
                for row in &mut t[i0 as usize..i1 as usize] {
                    for v in &mut row[j0 as usize..j1 as usize] {
                        *v += add;
                    }
                }
                j0 = j1;
                j1 += c;
            }
            i0 = i1;
            i1 += c;
        }
        c /= 2;
    }
    t
}

/// The noise cell of a coordinate: `ftol(v) << 2`, the CRT's abs, then `% 16` (the compiled
/// `and 0x8000000f` with its sign fix).
pub fn cell(v: f32) -> usize {
    let i = ftol(w(v)).wrapping_shl(2).wrapping_abs();
    (i % 16).unsigned_abs() as usize
}

impl Wind {
    /// WindManager::WindManager: no wind, the two tables drawn, a 2 s period.
    pub fn new(rand: &mut MsvcRand) -> Wind {
        let old = noise(rand);
        let new = noise(rand);
        Wind { global: Vec3::ZERO, stepped: Vec3::ZERO, sources: Vec::new(), yaw: 0.0, pitch: 0.0, old, new, timer: 0.0, period: 2.0, blend: 0.0 }
    }

    /// CSWCArea's SetWind for the area's WindPower (0, 1 or
    /// 2): the global wind and the gust swings as the engine computes them ( turns the
    /// degrees to radians in a double).
    pub fn set_power(&mut self, power: u8) {
        struct Set<'a>(&'a mut Wind);
        impl crate::client_area::WindHost for Set<'_> {
            fn set_global_wind(&mut self, w: [f32; 3]) {
                self.0.set_global(Vec3::from(w));
            }
            fn set_wind_swings(&mut self, yaw: f32, pitch: f32) {
                self.0.set_swings(yaw, pitch);
            }
        }
        // Any other power leaves the wind as it was.
        crate::client_area::ClientArea::default().set_wind(&mut Set(self), power);
    }

    /// WindManager::SetGlobalWind (AurSetGlobalWind finds the scene's
    /// manager, "mainscene" then "scene"). The manager then has each emitter registered with it
    /// recompute its radius (PartEmitter::CalculateRadius): the scene does that after this
    /// (`Scene` calls [`crate::particles::Emitter::calculate_radius`] on its wind emitters).
    pub fn set_global(&mut self, v: Vec3) {
        self.global = v;
    }

    pub fn set_swings(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.set_swing_radians((w(yaw_degrees) * 0.017_453_292_384_743_69) as f32, (w(pitch_degrees) * 0.017_453_292_384_743_69) as f32);
    }

    pub fn set_swing_radians(&mut self, yaw: f32, pitch: f32) {
        self.yaw = crate::key_readers::through_fpu(yaw);
        self.pitch = crate::key_readers::through_fpu(pitch);
    }

    pub fn set_global_wind(&mut self, v: Vec3, emitters: i32, mut radius: impl FnMut(usize)) {
        self.set_global(v);
        for i in 0..emitters.max(0) {
            radius(i as usize);
        }
    }

    pub fn add_point_source(&mut self, pos: [f32; 3], radius: f32, life: f32, strength: f32) {
        self.sources.push(PointSource { pos, radius, life, strength });
    }

    /// : the period moves on by `dt` (a new table past it), = dt × the
    /// global wind, and each point source's time runs down (a negative one is removed
    /// and the next is looked at in its place).
    pub fn step(&mut self, dt: f32, rand: &mut MsvcRand) {
        self.timer += dt;
        if self.period < self.timer {
            std::mem::swap(&mut self.old, &mut self.new);
            self.new = noise(rand);
            self.timer = 0.0;
        }
        self.blend = self.timer / self.period;
        self.stepped = Vec3::from(scale(dt, self.global.to_array()));
        let mut i = 0;
        while i < self.sources.len() {
            self.sources[i].life -= dt;
            if self.sources[i].life < 0.0 {
                self.sources.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// The blended noise at a cell, on the stack: `(1 − blend) × old + blend × new`.
    fn sample(&self, i: usize, j: usize) -> f64 {
        let b = w(self.blend);
        (1.0 - b) * w(self.old[i][j]) + b * w(self.new[i][j])
    }

    pub fn point_sources(&self, pos: [f32; 3]) -> [f32; 3] {
        let mut sum = [0.0f32; 3];
        for s in &self.sources {
            let d = sub(pos, s.pos);
            let mut m = if d[0] < 0.0 { -d[0] } else { d[0] };
            let ay = if d[1] < 0.0 { -d[1] } else { d[1] };
            if m < ay {
                m = ay;
            }
            // _fabs of the double, stored.
            if m < (w(d[2]).abs() as f32) {
                m = if d[2] < 0.0 { -d[2] } else { d[2] };
            }
            // Inside only when the radius is above the distance (a NaN isn't).
            if s.radius > m {
                let n = normalize(d);
                let f = (((w(s.radius) - w(m)) * w(s.strength)) / w(s.radius)) as f32;
                let push = scale(f, n);
                sum = [sum[0] + push[0], sum[1] + push[1], sum[2] + push[2]];
            }
        }
        sum
    }

    /// The turn both wind functions apply: the noise's half-angles through the lookup tables,
    /// the quaternion's products stored, the rotation of `u` summed `C + (B + A)` on the stack.
    fn swing(&self, n: f32, i: usize, j: usize, u: [f32; 3]) -> [f32; 3] {
        let mut a = 0.0f32;
        if self.yaw != 0.0 || self.yaw.is_nan() {
            a = ((((w(n) + w(n)) * w(self.yaw)) - w(self.yaw)) * 0.5) as f32;
        }
        let mut b = 0.0f32;
        if self.pitch != 0.0 || self.pitch.is_nan() {
            let t = self.sample(j, i);
            b = ((((t + t) * w(self.pitch)) - w(self.pitch)) * 0.5) as f32;
        }
        let (ca, sa, cb, sb) = (cos_lut(a), sin_lut(a), cos_lut(b), sin_lut(b));
        let q = [ca * cb, ca * sb, sa * sb, sa * cb];
        crate::particles::x87::rotate(q, u)
    }

    /// The cell and the blended noise there.
    fn noise_at(&self, x: f32, y: f32) -> (usize, usize, f32) {
        let (i, j) = (cell(x), cell(y));
        (i, j, self.sample(i, j) as f32)
    }

    ///: the wind at `pos`, the global part scaled by `scale`
    /// (callers pass the frame time), with the point sources.
    pub fn at_point(&self, pos: [f32; 3], factor: f32) -> [f32; 3] {
        let g = self.global.to_array();
        if g == [0.0; 3] && self.point_sources(pos) == [0.0; 3] {
            return g;
        }
        let (i, j, n) = self.noise_at(pos[0], pos[1]);
        let k = factor * n;
        let v = scale(k, g);
        let p = self.point_sources(pos);
        let u = [p[0] + v[0], p[1] + v[1], p[2] + v[2]];
        self.swing(n, i, j, u)
    }

    /// : the same without the point sources (the grass's sway).
    pub fn at_global(&self, pos: [f32; 3], factor: f32) -> [f32; 3] {
        let g = self.global.to_array();
        if g == [0.0; 3] {
            return g;
        }
        let (i, j, n) = self.noise_at(pos[0], pos[1]);
        let k = factor * n;
        self.swing(n, i, j, scale(k, g))
    }

    /// for glam callers.
    pub fn at(&self, pos: Vec3, factor: f32) -> Vec3 {
        Vec3::from(self.at_point(pos.to_array(), factor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_areas_have_no_wind() {
        let mut rand = MsvcRand::seed(1);
        let mut w = Wind::new(&mut rand);
        w.set_power(0);
        assert_eq!(w.at(Vec3::new(3.0, 4.0, 0.0), 0.03), Vec3::ZERO);
        assert_eq!(w.at_global([3.0, 4.0, 0.0], 1.0), [0.0; 3]);
    }

    #[test]
    fn the_wind_blows_about_the_diagonal() {
        let mut rand = MsvcRand::seed(1);
        let mut w = Wind::new(&mut rand);
        w.set_power(2);
        for k in 0..40 {
            w.step(0.1, &mut rand);
            let v = w.at(Vec3::new(k as f32, 2.0 * k as f32, 0.0), 1.0);
            // At most 2 × the table's ~0.97, turned by up to 150° about Z and 5° about X.
            assert!(v.length() <= 2.0 && v.z.abs() < 0.2, "{v}");
        }
        // The tables hold five octaves: 0 .. 0.5 + 0.25 + 0.125 + 0.062 + 0.031.
        assert!(w.old.iter().flatten().all(|&n| (0.0..0.97).contains(&n)));
    }

    #[test]
    fn the_global_wind_and_its_swings() {
        let mut rand = MsvcRand::seed(1);
        let mut w = Wind::new(&mut rand);
        w.set_global(Vec3::new(0.5, -1.0, 0.25));
        assert_eq!(w.global, Vec3::new(0.5, -1.0, 0.25));
        w.set_swings(100.0, 3.0);
        assert_eq!(w.yaw, (100.0f64 * 0.017_453_292_384_743_69) as f32);
        assert_eq!(w.pitch, (3.0f64 * 0.017_453_292_384_743_69) as f32);
        w.set_power(2);
        assert_eq!(w.yaw, (150.0f64 * 0.017_453_292_384_743_69) as f32);
        assert!((w.global.length() - 2.0).abs() < 1e-6 && w.global.x == w.global.y && w.global.z == 0.0);
    }

    #[test]
    fn cells_wrap_every_four_metres() {
        assert_eq!(cell(0.5), 0);
        assert_eq!(cell(1.0), 4);
        assert_eq!(cell(4.2), 0);
        assert_eq!(cell(-1.0), 4);
        // ftol's integer indefinite shifted out: cell 0, where a saturating cast gave 4.
        assert_eq!(cell(3e9), 0);
    }

    /// The tables are the image's: cos and sin of k π / 16 rounded to floats, the lookups
    /// rounding the angle in steps of f32(π / 16) to the nearest even step.
    #[test]
    fn the_lookup_tables() {
        for k in 0..32 {
            let a = k as f64 * std::f64::consts::PI / 16.0;
            assert!((cos_lut(a as f32) as f64 - a.cos()).abs() < 1e-6, "{k}");
            assert!((sin_lut(a as f32) as f64 - a.sin()).abs() < 1e-6, "{k}");
        }
        assert_eq!(cos_lut(0.0), 1.0);
        assert_eq!(sin_lut(std::f32::consts::FRAC_PI_2), 1.0);
        // Half a step rounds to even: 0.5 → 0, 1.5 → 2.
        assert_eq!(lut_index((LUT_STEP * 0.5) as f32), 0);
        assert_eq!(lut_index((LUT_STEP * 1.5) as f32), 2);
        // Negative angles wrap through the low five bits: -1 → 31.
        assert_eq!(lut_index(-(LUT_STEP as f32)), 31);
    }

    /// octave arithmetic: 500 / (16 / c) per draw at c = 16, 8, 4, 2, 1, so a
    /// cell's value is five shares in 0..0.499, 0..0.249, 0..0.124, 0..0.061, 0..0.030 (each a
    /// float), 341 draws per table (1 + 4 + 16 + 64 + 256).
    #[test]
    fn a_noise_table_takes_341_draws() {
        let mut a = MsvcRand::seed(9);
        noise(&mut a);
        let mut b = MsvcRand::seed(9);
        for _ in 0..341 {
            b.rand();
        }
        assert_eq!(a.rand(), b.rand());
        // The first draw covers the whole table.
        let mut r = MsvcRand::seed(9);
        let first = ((r.clone().rand() % 500) as f64 / 1000.0) as f32;
        let t = noise(&mut r);
        assert!(t.iter().flatten().all(|&v| v >= first));
    }

    #[test]
    fn point_sources_push_away_and_run_out() {
        let mut rand = MsvcRand::seed(1);
        let mut w = Wind::new(&mut rand);
        w.add_point_source([0.0, 0.0, 0.0], 4.0, 1.0, 2.0);
        // 1 m away on x: (4 - 1) × 2 / 4 = 1.5 along +x, no global wind to turn it.
        assert_eq!(w.point_sources([1.0, 0.0, 0.0]), [1.5, 0.0, 0.0]);
        // The largest axis decides: (3, 3, 0) is 3 away, inside.
        let p = w.point_sources([3.0, 3.0, 0.0]);
        assert!(p[0] > 0.0 && p[0] == p[1]);
        assert_eq!(w.point_sources([4.0, 0.0, 0.0]), [0.0; 3]);
        // With no global wind the source alone answers, turned by the noise's swings (none set).
        assert_eq!(w.at_point([1.0, 0.0, 0.0], 0.1), [1.5, 0.0, 0.0]);
        assert_eq!(w.at_global([1.0, 0.0, 0.0], 0.1), [0.0; 3]);
        w.step(0.6, &mut rand);
        assert_eq!(w.sources.len(), 1);
        w.step(0.6, &mut rand);
        assert!(w.sources.is_empty());
    }
}
