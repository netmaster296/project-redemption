//! Scrolling texture coordinates ("animateuv", "uvdirection", "uvjitter", "uvjitterspeed") as the
//! engine moves them.
//!
//! - the base coordinates step by uvdirection, stored as f32
//!
//! So with a zero jitter the drawn coordinates never move (only the unused base does), and with a
//! jitter the drawn ones trail the moving base at its lower clamp (the walk's mean step is about
//! 0: `(0..n).mean * 0.001 - h = -0.0005 * speed`). The walk's rand calls share the CRT's
//! stream with the rest of the game, so only that mean path is reproduced here.

/// A mesh's scroll as its node has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvScroll {
    /// uvdirection: added to the base coordinates on every Gob::Animate call.
    pub direction: [f32; 2],
    /// uvjitter: the drawn coordinates stay within half of it of the base.
    pub jitter: f32,
}

/// Gob::Animate calls a second in the reference captures: the main loop's rate (each still
/// session's client log has 149 frames in its 5 s between the 3 s and 8 s pictures). An
/// assumption for any other machine; the engine's own rate is not fixed.
pub const STEPS_PER_SECOND: f32 = 30.0;

impl UvScroll {
    /// The node's values, or None when the mesh has no animateuv (or garbage in the direction:
    /// the files leave it uninitialised when animateuv is off).
    pub fn new(animate: bool, direction: [f32; 2], jitter: f32) -> Option<UvScroll> {
        (animate && direction.iter().all(|d| d.is_finite()) && jitter.is_finite()).then_some(UvScroll { direction, jitter })
    }

    /// truncation of `uvjitter * 1000.0`: 0 means the drawn coordinates never move.
    pub fn jitter_range(&self) -> i64 {
        (self.jitter as f64 * 1000.0) as i64
    }

    /// The drawn coordinates' offset from the model's after `steps` Animate calls, on the walk's
    /// mean path: per axis, 0 until the base has moved half the jitter away, then trailing the
    /// base by half the jitter (`max(0, |d| steps - h)` toward d). Not wrapped.
    pub fn offset(&self, steps: f32) -> [f32; 2] {
        if self.jitter_range() == 0 {
            return [0.0, 0.0];
        }
        let half = self.jitter / 2.0;
        self.direction.map(|d| ((d.abs() as f64 * steps as f64 - half as f64).max(0.0) * d.signum() as f64) as f32)
    }

    /// The offset at scene time `time` (seconds), at STEPS_PER_SECOND, wrapped to [0, 1) (the
    /// sampler repeats).
    pub fn offset_at(&self, time: f32) -> [f32; 2] {
        self.offset(time.max(0.0) * STEPS_PER_SECOND).map(|v| v.rem_euclid(1.0))
    }

    /// Continuous linear UV scroll `(velocity * time).rem_euclid(1.0)` bypassing the vanilla
    /// `uvjitter == 0.0` zero-clamp (for animated marquees, holograms, and sky-traffic lanes).
    pub fn linear_offset_at(velocity: [f32; 2], time: f32) -> [f32; 2] {
        let t = time.max(0.0);
        [
            if velocity[0].is_finite() { (velocity[0] * t).rem_euclid(1.0) } else { 0.0 },
            if velocity[1].is_finite() { (velocity[1] * t).rem_euclid(1.0) } else { 0.0 },
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// ProceduralAnimateHierarchy itself.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvNode {
    pub animate: u32,
    pub direction: [f32; 2],
    pub jitter: f32,
    pub speed: f32,
    pub stride: i32,
    pub uv_offset: i32,
    pub count: i16,
    pub first: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvDynamic {
    pub pool: i32,
    pub node: UvNode,
    pub base: Vec<[f32; 2]>,
    pub model_pool: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UvPart {
    pub dynamic: Option<UvDynamic>,
    pub children: Vec<UvPart>,
}

/// What ProceduralAnimateHierarchy reaches outside the parts: the vertex pools (GLRender::LockPool
/// `(pool, 0, 0, flags)`, and UnlockPool ), the drawn coordinates of the
/// locked part pool (8 bytes a vertex), the writes into the model's locked buffer, and the CRT's
/// rand.
pub trait UvHost {
    fn lock(&mut self, pool: i32, flags: u32);
    fn unlock(&mut self, pool: i32);
    /// The drawn coordinates of vertex `i` of the locked part pool.
    fn drawn(&mut self, i: usize) -> [f32; 2];
    fn set_drawn(&mut self, i: usize, uv: [f32; 2]);
    /// The eight bytes at `offset` of the locked model buffer.
    fn put(&mut self, offset: i32, uv: [f32; 2]);
    fn rand(&mut self) -> i32;
}

/// One axis of the jittered walk: `speed * ((rand % n) * 0.001 - h)` (the step stored) added to
/// the drawn coordinate (stored), then held within `base ± h` (`fcompp; test ah, 5; jp`: past
/// `base + h` it is `base + h`, under `base - h` it is `base - h`). The 0.001 is the double at
/// which is the f32 0.001 widened (0.0010000000474974513), not the double 0.001.
fn jitter_axis(drawn: f32, base: f32, n: i32, half: f32, speed: f32, host: &mut impl UvHost) -> f32 {
    use crate::particles::x87::w;
    let r = host.rand().wrapping_rem(n);
    let step = (f64::from(r) * w(0.001) - w(half)) as f32;
    let moved = (w(speed) * w(step) + w(drawn)) as f32;
    let gap = (w(moved) - w(base)) as f32;
    if half < gap {
        (w(base) + w(half)) as f32
    } else if gap < -half {
        (w(base) - w(half)) as f32
    } else {
        moved
    }
}

/// ProceduralAnimateHierarchy: a part with
/// dynamic data on a pool, whose mesh has animateuv and a coordinates column, has its base
/// coordinates moved by uvdirection (stored); with `n = ftol(uvjitter * 1000)` not 0 each drawn
/// coordinate walks by [`jitter_axis`] (u, then v, a rand each); the drawn ones are copied
/// into the model's buffer (`first + i * stride + uv_offset`) and both pools unlocked. Then each
/// child, first to last.
pub fn procedural_animate_hierarchy(part: &mut UvPart, host: &mut impl UvHost) {
    use crate::particles::x87::{ftol, w};
    if let Some(d) = part.dynamic.as_mut().filter(|d| d.pool != -1)
        && d.node.animate != 0
        && d.node.uv_offset != -1
    {
        let node = d.node;
        let n = ftol(w(node.jitter) * 1000.0);
        let half = (w(node.jitter) / 2.0) as f32;
        host.lock(d.pool, 0x10);
        let count = usize::try_from(node.count).unwrap_or(0).min(d.base.len());
        for i in 0..count {
            let b = &mut d.base[i];
            b[0] = (w(b[0]) + w(node.direction[0])) as f32;
            b[1] = (w(b[1]) + w(node.direction[1])) as f32;
            if n != 0 {
                let [u, v] = host.drawn(i);
                let u = jitter_axis(u, b[0], n, half, node.speed, host);
                host.set_drawn(i, [u, v]);
                let v = jitter_axis(v, b[1], n, half, node.speed, host);
                host.set_drawn(i, [u, v]);
            }
        }
        host.lock(d.model_pool, 1);
        for i in 0..count {
            let uv = host.drawn(i);
            host.put(node.first.wrapping_add((i as i32).wrapping_mul(node.stride)).wrapping_add(node.uv_offset), uv);
        }
        host.unlock(d.model_pool);
        host.unlock(d.pool);
    }
    for child in &mut part.children {
        procedural_animate_hierarchy(child, host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Pools {
        drawn: Vec<[f32; 2]>,
        out: Vec<(i32, [f32; 2])>,
        calls: Vec<String>,
        seed: u32,
    }

    impl UvHost for Pools {
        fn lock(&mut self, pool: i32, flags: u32) {
            self.calls.push(format!("lock {pool} {flags}"));
        }
        fn unlock(&mut self, pool: i32) {
            self.calls.push(format!("unlock {pool}"));
        }
        fn drawn(&mut self, i: usize) -> [f32; 2] {
            self.drawn[i]
        }
        fn set_drawn(&mut self, i: usize, uv: [f32; 2]) {
            self.drawn[i] = uv;
        }
        fn put(&mut self, offset: i32, uv: [f32; 2]) {
            self.out.push((offset, uv));
        }
        fn rand(&mut self) -> i32 {
            self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
            ((self.seed >> 16) & 0x7fff) as i32
        }
    }

    #[test]
    fn the_walk_holds_the_drawn_coordinates_near_the_base() {
        let node = UvNode { animate: 1, direction: [0.25, 0.0], jitter: 0.1, speed: 1.0, stride: 32, uv_offset: 12, count: 2, first: 64 };
        let mut part = UvPart { dynamic: Some(UvDynamic { pool: 3, node, base: vec![[0.0; 2]; 2], model_pool: 9 }), children: vec![UvPart::default()] };
        let mut host = Pools { drawn: vec![[0.0; 2]; 2], out: Vec::new(), calls: Vec::new(), seed: 1 };
        procedural_animate_hierarchy(&mut part, &mut host);
        assert_eq!(part.dynamic.as_ref().unwrap().base, [[0.25, 0.0], [0.25, 0.0]]);
        // u is held at the base's lower edge, 0.25 - 0.05.
        assert_eq!(host.drawn[0][0], (0.25f64 - f64::from(0.05f32)) as f32);
        assert!(host.drawn.iter().all(|d| d[1].abs() <= 0.05));
        assert_eq!(host.out.iter().map(|o| o.0).collect::<Vec<_>>(), [76, 108]);
        assert_eq!(host.calls, ["lock 3 16", "lock 9 1", "unlock 9", "unlock 3"]);
    }

    /// 901malc's Glowbeam_c1 (uvdirection 0.0021 0, uvjitter 0.1, uvjitterspeed 0.1): n = 100,
    /// h = 0.05, so the beams stand still for the first 23 Animate calls, then move 0.0021 a call.
    #[test]
    fn the_beams_trail_the_base_by_half_the_jitter() {
        let s = UvScroll::new(true, [0.0021, 0.0], 0.1).unwrap();
        assert_eq!(s.jitter_range(), 100);
        assert_eq!(s.offset(20.0), [0.0, 0.0]);
        let o = s.offset(240.0);
        assert!((o[0] - (0.0021 * 240.0 - 0.05)).abs() < 1e-6, "{o:?}");
        assert_eq!(o[1], 0.0);
        // 8 s at 30 calls a second.
        assert!((s.offset_at(8.0)[0] - 0.454).abs() < 1e-5);
        // A negative direction trails from the other side.
        let back = UvScroll::new(true, [0.0, -0.01], 0.1).unwrap();
        assert!((back.offset(100.0)[1] + 0.95).abs() < 1e-6);
        assert!((back.offset_at(100.0 / STEPS_PER_SECOND)[1] - 0.05).abs() < 1e-5);
    }

    /// A zero (or sub-0.001) jitter leaves the drawn coordinates where the model has them: only the
    /// base moves, and the vertex pool is copied unchanged.
    #[test]
    fn no_jitter_no_scroll() {
        assert_eq!(UvScroll::new(true, [0.5, 0.25], 0.0).unwrap().offset(1000.0), [0.0, 0.0]);
        assert_eq!(UvScroll::new(true, [0.5, 0.25], 0.0009).unwrap().jitter_range(), 0);
        assert_eq!(UvScroll::new(true, [0.5, 0.25], 0.0009).unwrap().offset_at(10.0), [0.0, 0.0]);
        assert!(UvScroll::new(false, [0.5, 0.25], 0.1).is_none());
        assert!(UvScroll::new(true, [f32::NAN, 0.0], 0.1).is_none());
    }

    #[test]
    fn linear_uv_scroll_moves_without_jitter_clamp() {
        let a = UvScroll::linear_offset_at([0.25, -0.10], 1.5);
        assert!((a[0] - 0.375).abs() < 1e-6);
        assert!((a[1] - 0.850).abs() < 1e-6);
        let b = UvScroll::linear_offset_at([0.25, -0.10], 4.5);
        assert!((b[0] - 0.125).abs() < 1e-6);
        assert!((b[1] - 0.550).abs() < 1e-6);
    }
}
