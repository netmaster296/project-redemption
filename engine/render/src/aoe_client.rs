//! CSWCAreaOfEffectObject, the client's area of effect: the instances of a
//! visual effect (a cloud, a flame) that fill the area and come and go, without a window. The
//! pure core over a host trait; the server half is tsl-sim's `aoe.rs` / `aoe_lifted.rs`
//! ( says the install makes no area of effect; this is the client for the ones a
//! mod or a script of a modded game makes).
//!
//! - SetAnimation: the state is kept; states 1 (appear) and 3 (end) take the length
//! the instance reports for them (cut to whole milliseconds, at least 1 ms) as the time left and play once
//! the others take no time and play looping
//! - UpdateInstancePosition: the per-instance life and respawn delays
//! - AIUpdate's per-instance step: the time left of the animation; when it runs out
//! an appearing instance (1) goes on to looping (2), an ending one (3) is spawned again after 1 ms.

/// The three groups of instances (one per VFX row of the effect).
pub const RINGS: usize = 3;
/// SetAnimation's states.
pub const APPEAR: u16 = 1;
pub const LOOP: u16 = 2;
pub const END: u16 = 3;

/// The effect's shape and numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// : b'C' a circle, b'R' a rectangle.
    pub kind: u8,
    pub radius: f32,
    /// (a rectangle's x extent).
    pub width: f32,
    /// (its y extent).
    pub length: f32,
}

/// The rings' tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rings {
    /// : instances per ring.
    pub counts: [i32; RINGS],
    /// : the life an instance of the ring gets (ms).
    pub lives: [i32; RINGS],
    /// : the chance (percent) of an edge position.
    pub chances: [u8; RINGS],
}

/// The ring instance `k` belongs to (the running total of the counts must pass `k`): None for 3
/// (an instance beyond all the counts).
pub fn ring_of(counts: &[i32; RINGS], k: i32) -> Option<usize> {
    let mut total: i32 = 0;
    for (i, c) in counts.iter().enumerate() {
        total = total.wrapping_add(*c);
        if total > k {
            return Some(i);
        }
    }
    None
}

/// The C runtime's rand.
pub trait Rand {
    fn rand(&mut self) -> i32;
}

impl Rand for crate::grass::MsvcRand {
    fn rand(&mut self) -> i32 {
        crate::grass::MsvcRand::rand(self)
    }
}

/// `(uint)(longlong)ROUND(x * scale)`: the float times the double constant, stored by FISTP with the control word cut toward zero.
fn modulus(x: f32, scale: f64) -> u32 {
    crate::object_anim::fist_chop(f64::from(x) * scale) as u32
}

/// `(float10)(rand % n) / (float10)100.0`; None where `n` is 0.
fn fraction(rand: &mut impl Rand, n: u32) -> Option<f64> {
    let r = rand.rand() as u32;
    if n == 0 {
        return None;
    }
    Some(f64::from(r % n) / 100.0)
}

/// `rand & 0x80000001`'s test for 0: an even number (rand is never negative).
fn even(rand: &mut impl Rand) -> bool {
    rand.rand() & 1 == 0
}

/// `sqrt(r * r - v * v)`: the engine stores the difference as an f32 before
/// the square root, and the root as an f32 again.
fn root(r: f32, other: f32) -> f32 {
    let r = f64::from(r);
    let o = f64::from(other);
    f64::from((r * r - o * o) as f32).sqrt() as f32
}


/// A signed draw: the coin (even: negative), then the value `rand % n / 100`.
fn signed(rand: &mut impl Rand, n: u32) -> Option<f64> {
    let negative = even(rand);
    let v = fraction(rand, n)?;
    Some(if negative { -v } else { v })
}

/// The same pulled in by half a metre towards the middle: `-v + 0.5` or `v - 0.5`.
fn signed_in(rand: &mut impl Rand, n: u32) -> Option<f32> {
    let negative = even(rand);
    let v = fraction(rand, n)?;
    Some(if negative { -v + 0.5 } else { v - 0.5 } as f32)
}

/// SetInstanceRandomPosition's offset (x, y) in the effect's own frame, before the rotation, for
/// instance `k`. The rand calls come in the game's order: the chance, then the shape's coin and
/// value draws. None where the instance has no ring or a modulus is 0 (the
/// exe ends on the integer division); a shape that is neither circle nor rectangle keeps the zero
/// offset after the chance draw.
pub fn random_offset(rand: &mut impl Rand, shape: &Shape, rings: &Rings, k: i32) -> Option<[f32; 2]> {
    let ring = ring_of(&rings.counts, k)?;
    let edge = rand.rand() % 100 < i32::from(rings.chances[ring]);
    let (r, w, l) = (shape.radius, shape.width, shape.length);
    let (mut x, mut y) = (0.0f32, 0.0f32);
    match (edge, shape.kind) {
        (true, b'C') => {
            if even(rand) {
                y = signed(rand, modulus(r, 100.0))? as f32;
                let root = root(r, y);
                x = if even(rand) { -root } else { root };
            } else {
                x = signed(rand, modulus(r, 100.0))? as f32;
                let root = root(r, x);
                y = if even(rand) { -root } else { root };
            }
        }
        (true, b'R') => {
            if even(rand) {
                y = signed(rand, modulus(l, 50.0))? as f32;
                x = (if even(rand) { -w } else { w }) / 2.0;
            } else {
                x = signed(rand, modulus(w, 50.0))? as f32;
                y = (if even(rand) { -l } else { l }) / 2.0;
            }
        }
        (false, b'C') => {
            if even(rand) {
                y = signed_in(rand, modulus(r, 100.0))?;
                let bound = root(r, y);
                x = signed_in(rand, modulus(bound, 100.0))?;
            } else {
                x = signed_in(rand, modulus(r, 100.0))?;
                let bound = root(r, x);
                y = signed_in(rand, modulus(bound, 100.0))?;
            }
        }
        (false, b'R') => {
            x = signed_in(rand, modulus(w, 50.0))?;
            y = signed_in(rand, modulus(l, 50.0))?;
        }
        _ => {}
    }
    Some([x, y])
}

/// The rotation the offset gets: a quaternion (w, x, y, z) as RotationArc returns it, applied
/// the way the engine writes it out. With `identity_shortcut` and w of exactly 1
/// or -1 the offset is left alone.
pub fn rotate(q: [f32; 4], v: [f32; 3], identity_shortcut: bool) -> [f32; 3] {
    if identity_shortcut && (q[0] == 1.0 || q[0] == -1.0) {
        return v;
    }
    let (w, qx, qy, qz) = (f64::from(q[0]), f64::from(q[1]), f64::from(q[2]), f64::from(q[3]));
    let (x, y, z) = (f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
    [
        ((1.0 - (qz * qz + qy * qy) * 2.0) * x + (qx * qy - qz * w) * 2.0 * y + (qy * w + qx * qz) * 2.0 * z) as f32,
        ((qz * w + qx * qy) * 2.0 * x + (1.0 - (qz * qz + qx * qx) * 2.0) * y + (qy * qz - qx * w) * 2.0 * z) as f32,
        ((qx * qz - qy * w) * 2.0 * x + (qx * w + qy * qz) * 2.0 * y + (1.0 - (qy * qy + qx * qx) * 2.0) * z) as f32,
    ]
}

/// SetInstanceRandomPosition's world point before the drop: the object's position plus the
/// rotated offset; the rotation is the arc from (0, 1, 0) to the object's orientation.
pub fn world_point(offset: [f32; 2], orientation: [f32; 3], position: [f32; 3], identity_shortcut: bool) -> [f32; 3] {
    let q = crate::head_turn::rotation_arc([0.0, 1.0, 0.0], orientation);
    let r = rotate(q, [offset[0], offset[1], 0.0], identity_shortcut);
    [position[0] + r[0], position[1] + r[1], position[2] + r[2]]
}

/// The ray SetInstanceRandomPosition drops the point by: from 10 above to 10 below.
pub fn drop_ray(point: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    ([point[0], point[1], point[2] + 10.0], [point[0], point[1], point[2] - 10.0])
}

/// What the instance machine needs of the scene (the instances' Gobs and the walkmesh).
pub trait Host {
    fn rand(&mut self) -> i32;
    /// The length (ms) instance `k` reports for the animation `state`.
    fn animation_length(&mut self, k: usize, state: u16) -> f32;
    /// The animation `state` on instance `k`.
    fn play(&mut self, k: usize, state: u16, speed: f32, flags: u32);
    /// SetInstanceRandomPosition for instance `k` with `random_offset`, `world_point` and the
    /// ray; true when it was placed.
    fn place(&mut self, k: usize) -> bool;
    /// The instance's model is loaded the first time it is placed.
    fn load_model(&mut self, k: usize);
    /// The one-shot sound at the instance (Play3DOneShotSound, group 0xc, height 1.5).
    fn spawn_sound(&mut self, k: usize);
}

/// What AIUpdate asks of its caller after the instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ai {
    Continue,
    /// The duration is out: the object is deleted.
    Delete,
}

/// The client area of effect's per-instance state.
#[derive(Clone, Debug)]
pub struct AoeClient {
    pub rings: Rings,
    /// : the life left of each instance (0: not alive; counts down while it loops).
    pub life: Vec<u32>,
    /// : the delay before an instance is (re)placed.
    pub delay: Vec<u32>,
    /// : the animation time left.
    pub anim_left: Vec<u32>,
    /// : the instance's model is loaded.
    pub loaded: Vec<bool>,
    /// : the animation state.
    pub state: Vec<u16>,
    /// : the effect is ending (no more respawns).
    pub ending: bool,
    /// : the ending has finished.
    pub done: bool,
    /// : the duration left once it is done.
    pub remaining: u32,
    pub has_spawn_sound: bool,
    pub spawn_sound_chance: i32,
    pub owner_active: bool,
}

impl AoeClient {
    /// `n` instances of the given rings; every array zero, as the constructor leaves them.
    pub fn new(n: usize, rings: Rings) -> AoeClient {
        AoeClient { rings, life: vec![0; n], delay: vec![0; n], anim_left: vec![0; n], loaded: vec![false; n], state: vec![0; n], ending: false, done: false, remaining: 0, has_spawn_sound: false, spawn_sound_chance: 0, owner_active: true }
    }

    /// : instance `k` gets the life of its ring.
    pub fn set_life(&mut self, k: usize) {
        if let Some(ring) = ring_of(&self.rings.counts, k as i32) {
            self.life[k] = self.rings.lives[ring] as u32;
        }
    }

    /// SetAnimation.
    pub fn set_animation(&mut self, state: u16, k: usize, host: &mut impl Host) {
        self.state[k] = state;
        if state == APPEAR || state == END {
            let length = host.animation_length(k, state);
            let ms = crate::object_anim::fist_chop(f64::from(length)) as u32;
            self.anim_left[k] = if ms == 0 { 1 } else { ms };
            host.play(k, state, 1.0, 1);
        } else {
            self.anim_left[k] = 0;
            host.play(k, state, 1.0, 0);
        }
    }

    /// AIUpdate's per-instance step: the time left of the animation runs down; when it
    /// is out an appearing instance goes on looping, an ending one is placed again after 1 ms
    pub fn step_animations(&mut self, dt_ms: u32, host: &mut impl Host) {
        for k in 0..self.state.len() {
            if self.anim_left[k] == 0 {
                continue;
            }
            if dt_ms < self.anim_left[k] {
                self.anim_left[k] -= dt_ms;
            } else {
                self.anim_left[k] = 0;
                if self.state[k] == APPEAR {
                    self.set_animation(LOOP, k, host);
                } else if self.state[k] == END {
                    self.delay[k] = 1;
                }
            }
        }
    }

    /// UpdateInstancePosition.
    pub fn update_instance_positions(&mut self, dt_ms: u32, host: &mut impl Host) {
        for k in 0..self.state.len() {
            if self.life[k] == 0 {
                if !self.ending && self.delay[k] != 0 {
                    if dt_ms < self.delay[k] {
                        self.delay[k] -= dt_ms;
                    } else if host.place(k) {
                        if !self.loaded[k] {
                            host.load_model(k);
                            self.loaded[k] = true;
                        }
                        self.set_animation(APPEAR, k, host);
                        self.set_life(k);
                        self.delay[k] = 0;
                        if self.has_spawn_sound && host.rand() % 100 < self.spawn_sound_chance {
                            host.spawn_sound(k);
                        }
                    }
                }
            } else if self.state[k] == LOOP {
                if dt_ms < self.life[k] {
                    self.life[k] -= dt_ms;
                } else {
                    self.set_animation(END, k, host);
                    self.life[k] = 0;
                }
            }
        }
        if self.ending && self.owner_active {
            self.done = true;
        }
    }

    /// The instances' part of AIUpdate: the animations, then either the positions or, once the
    /// effect is done, the duration running out.
    pub fn ai_update(&mut self, dt_ms: u32, host: &mut impl Host) -> Ai {
        self.step_animations(dt_ms, host);
        if !self.done {
            self.update_instance_positions(dt_ms, host);
        } else {
            if self.remaining <= dt_ms {
                self.remaining = 0;
                return Ai::Delete;
            }
            self.remaining -= dt_ms;
        }
        Ai::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scripted rand: the values it returns in turn (then 0), counting its calls.
    struct Script {
        values: Vec<i32>,
        calls: usize,
    }
    impl Script {
        fn new(values: &[i32]) -> Script {
            Script { values: values.to_vec(), calls: 0 }
        }
    }
    impl Rand for Script {
        fn rand(&mut self) -> i32 {
            let v = self.values.get(self.calls).copied().unwrap_or(0);
            self.calls += 1;
            v
        }
    }

    fn rings() -> Rings {
        Rings { counts: [2, 3, 1], lives: [1000, 2000, 3000], chances: [100, 50, 0] }
    }

    #[test]
    fn instances_belong_to_the_first_ring_whose_total_passes_them() {
        let c = [2, 3, 1];
        assert_eq!(ring_of(&c, 0), Some(0));
        assert_eq!(ring_of(&c, 1), Some(0));
        assert_eq!(ring_of(&c, 2), Some(1));
        assert_eq!(ring_of(&c, 4), Some(1));
        assert_eq!(ring_of(&c, 5), Some(2));
        assert_eq!(ring_of(&c, 6), None);
        assert_eq!(ring_of(&[0, 0, 0], 0), None);
    }

    #[test]
    fn an_edge_point_on_a_circle_takes_the_coin_then_the_draws_then_a_coin() {
        let shape = Shape { kind: b'C', radius: 4.0, width: 0.0, length: 0.0 };
        // chance draw 7 (< 100 for ring 0: edge); coin even (y first); coin odd (positive); value 150
        // (150 % 400 = 150 -> 1.5); coin even (x negative): x = -sqrt(16 - 2.25).
        let mut rand = Script::new(&[7, 0, 1, 150, 0]);
        let p = random_offset(&mut rand, &shape, &rings(), 0).unwrap();
        assert_eq!(rand.calls, 5);
        assert_eq!(p[1], 1.5f32);
        assert_eq!(p[0], -((16.0f64 - 2.25).sqrt() as f32));
        // The other order: odd first coin, x then y: negative coin, 401 % 400 = 1 -> -0.01, then a positive root.
        let mut rand = Script::new(&[7, 1, 0, 401, 1]);
        let p = random_offset(&mut rand, &shape, &rings(), 0).unwrap();
        assert_eq!(rand.calls, 5);
        assert_eq!(p[0], -0.01f32);
        // The radicand is stored as an f32 before the root.
        assert_eq!(p[1], f64::from((16.0f64 - f64::from(-0.01f32) * f64::from(-0.01f32)) as f32).sqrt() as f32);
    }

    #[test]
    fn the_root_stores_the_radicand_as_an_f32_first() {
        // r = 2.7815487, v = 2.0069988: the root of the exact difference rounds to 1.9258684, the
        // root of the difference stored as an f32 to 1.9258685, which the engine gets.
        let (r, v) = (2.7815487f32, 2.0069988f32);
        let exact = (f64::from(r) * f64::from(r) - f64::from(v) * f64::from(v)).sqrt() as f32;
        assert_ne!(root(r, v), exact);
        assert_eq!(root(r, v), 1.9258685f32);
    }

    #[test]
    fn an_edge_point_on_a_rectangle_sits_on_a_side() {
        let shape = Shape { kind: b'R', radius: 0.0, width: 6.0, length: 4.0 };
        // a even: y drawn (length 4 * 50 = 200: 123 % 200 -> 1.23, coin odd positive), x = +/- width/2 by a coin (odd: +3).
        let mut rand = Script::new(&[0, 0, 1, 123, 1]);
        assert_eq!(random_offset(&mut rand, &shape, &rings(), 1), Some([3.0, 1.23f32]));
        assert_eq!(rand.calls, 5);
        // a odd: x drawn (width 6 * 50 = 300), y = +/- length/2 by a coin (even: -2).
        let mut rand = Script::new(&[0, 1, 0, 301, 0]);
        assert_eq!(random_offset(&mut rand, &shape, &rings(), 1), Some([-0.01f32, -2.0]));
    }

    #[test]
    fn an_inside_point_is_pulled_half_a_metre_towards_the_middle() {
        // Ring 2 has a chance of 0: always inside. A rectangle: x then y, each coin then value.
        let shape = Shape { kind: b'R', radius: 0.0, width: 6.0, length: 4.0 };
        let mut rand = Script::new(&[99, 0, 250, 1, 20]);
        let p = random_offset(&mut rand, &shape, &rings(), 5).unwrap();
        assert_eq!(rand.calls, 5);
        assert_eq!(p[0], (-(f64::from(250 % 300) / 100.0) + 0.5) as f32);
        assert_eq!(p[1], (0.2f64 - 0.5) as f32);
        // A circle: a coin for the order, then the two draws; the second bound is the chord.
        let shape = Shape { kind: b'C', radius: 2.0, width: 0.0, length: 0.0 };
        let mut rand = Script::new(&[99, 0, 1, 100, 0, 50]);
        let p = random_offset(&mut rand, &shape, &rings(), 5).unwrap();
        assert_eq!(rand.calls, 6);
        let y = (f64::from(100 % 200) / 100.0 - 0.5) as f32;
        assert_eq!(p[1], y);
        let bound = (4.0f64 - f64::from(y) * f64::from(y)).sqrt() as f32;
        let n = (f64::from(bound) * 100.0) as u32;
        assert_eq!(p[0], (-(f64::from(50 % n) / 100.0) + 0.5) as f32);
    }

    #[test]
    fn no_ring_a_zero_modulus_and_an_odd_shape() {
        let shape = Shape { kind: b'C', radius: 4.0, width: 0.0, length: 0.0 };
        let mut rand = Script::new(&[]);
        assert_eq!(random_offset(&mut rand, &shape, &rings(), 9), None);
        assert_eq!(rand.calls, 0, "no ring: nothing drawn");
        // A zero radius: the value draw is taken, then the division fails.
        let flat = Shape { kind: b'C', radius: 0.0, width: 0.0, length: 0.0 };
        let mut rand = Script::new(&[7, 0, 0, 5]);
        assert_eq!(random_offset(&mut rand, &flat, &rings(), 0), None);
        assert_eq!(rand.calls, 4, "the chance, the order coin, the sign coin and the value");
        // Neither circle nor rectangle: only the chance is drawn; the offset stays zero.
        let odd = Shape { kind: b'X', radius: 1.0, width: 1.0, length: 1.0 };
        let mut rand = Script::new(&[7]);
        assert_eq!(random_offset(&mut rand, &odd, &rings(), 0), Some([0.0, 0.0]));
        assert_eq!(rand.calls, 1);
    }

    #[test]
    fn the_rotation_turns_the_offset_by_the_arc_to_the_orientation() {
        // Facing +y (the arc's from): no turn. Facing +x: a quarter turn, y goes to +x.
        let p = world_point([1.0, 2.0], [0.0, 1.0, 0.0], [10.0, 20.0, 30.0], false);
        assert_eq!(p, [11.0, 22.0, 30.0]);
        let p = world_point([0.0, 2.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], false);
        assert!((p[0] - 2.0).abs() < 1e-5 && p[1].abs() < 1e-5, "{p:?}");
        // The identity shortcut returns the input for w of exactly 1.
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [1.0, 2.0, 3.0], true), [1.0, 2.0, 3.0]);
        assert_eq!(rotate([-1.0, 0.0, 0.0, 0.0], [1.0, 2.0, 3.0], true), [1.0, 2.0, 3.0]);
        assert_eq!(drop_ray([1.0, 2.0, 3.0]), ([1.0, 2.0, 13.0], [1.0, 2.0, -7.0]));
    }

    #[derive(Default)]
    struct Mock {
        rands: Vec<i32>,
        placed: Vec<usize>,
        refuse: bool,
        played: Vec<(usize, u16, f32, u32)>,
        loaded: Vec<usize>,
        sounds: Vec<usize>,
        length: f32,
    }
    impl Host for Mock {
        fn rand(&mut self) -> i32 {
            if self.rands.is_empty() { 0 } else { self.rands.remove(0) }
        }
        fn animation_length(&mut self, _k: usize, _state: u16) -> f32 {
            self.length
        }
        fn play(&mut self, k: usize, state: u16, speed: f32, flags: u32) {
            self.played.push((k, state, speed, flags));
        }
        fn place(&mut self, k: usize) -> bool {
            self.placed.push(k);
            !self.refuse
        }
        fn load_model(&mut self, k: usize) {
            self.loaded.push(k);
        }
        fn spawn_sound(&mut self, k: usize) {
            self.sounds.push(k);
        }
    }

    #[test]
    fn set_animation_times_the_appear_and_end_states_and_loops_the_rest() {
        let mut a = AoeClient::new(6, rings());
        let mut h = Mock { length: 1500.4, ..Default::default() };
        a.set_animation(APPEAR, 0, &mut h);
        assert_eq!((a.state[0], a.anim_left[0]), (1, 1500));
        assert_eq!(h.played, vec![(0, 1, 1.0, 1)]);
        h.length = 0.0;
        a.set_animation(END, 1, &mut h);
        assert_eq!(a.anim_left[1], 1, "a zero length is 1 ms");
        a.anim_left[2] = 77;
        a.set_animation(LOOP, 2, &mut h);
        assert_eq!((a.anim_left[2], h.played.last().copied()), (0, Some((2, 2, 1.0, 0))));
        h.length = 2.7;
        a.set_animation(APPEAR, 3, &mut h);
        assert_eq!(a.anim_left[3], 2, "the FISTP cuts toward zero (control word 0xc00)");
    }

    #[test]
    fn a_delayed_instance_is_placed_appears_and_lives_its_rings_life() {
        let mut a = AoeClient::new(6, rings());
        a.delay[0] = 30;
        a.delay[3] = 5;
        a.has_spawn_sound = true;
        a.spawn_sound_chance = 50;
        let mut h = Mock { length: 400.0, rands: vec![10], ..Default::default() };
        a.update_instance_positions(20, &mut h);
        assert_eq!(a.delay, vec![10, 0, 0, 0, 0, 0], "instance 0 waits; instance 3 (delay 5 <= 20) was placed");
        assert_eq!(h.placed, vec![3]);
        assert_eq!(h.loaded, vec![3]);
        assert_eq!((a.state[3], a.anim_left[3], a.life[3]), (APPEAR, 400, 2000), "ring 1's life");
        assert_eq!(h.sounds, vec![3], "rand 10 < 50");
        // Not placed (the walkmesh says no): the delay stays.
        let mut a = AoeClient::new(6, rings());
        a.delay[1] = 1;
        let mut h = Mock { refuse: true, ..Default::default() };
        a.update_instance_positions(5, &mut h);
        assert_eq!((a.delay[1], a.life[1], h.loaded.len()), (1, 0, 0));
        // The sound rand is not drawn without a sound.
        let mut a = AoeClient::new(1, rings());
        a.delay[0] = 1;
        let mut h = Mock { rands: vec![1], length: 10.0, ..Default::default() };
        a.update_instance_positions(5, &mut h);
        assert_eq!(h.rands, vec![1], "no draw");
        assert!(h.sounds.is_empty());
    }

    #[test]
    fn a_looping_instance_ends_when_its_life_is_up_and_returns_after_a_millisecond() {
        let mut a = AoeClient::new(6, rings());
        let mut h = Mock { length: 100.0, ..Default::default() };
        a.state[0] = LOOP;
        a.life[0] = 50;
        a.update_instance_positions(30, &mut h);
        assert_eq!(a.life[0], 20);
        a.update_instance_positions(30, &mut h);
        assert_eq!((a.state[0], a.life[0], a.anim_left[0]), (END, 0, 100));
        // The ending animation runs out: the delay is 1 ms; the next update places it again.
        a.step_animations(100, &mut h);
        assert_eq!((a.delay[0], a.anim_left[0]), (1, 0));
        h.placed.clear();
        a.update_instance_positions(1, &mut h);
        assert_eq!(h.placed, vec![0]);
        // An appearing instance goes on to the loop when its animation is out.
        let mut a = AoeClient::new(6, rings());
        a.state[2] = APPEAR;
        a.anim_left[2] = 40;
        a.step_animations(40, &mut h);
        assert_eq!(a.state[2], LOOP);
        assert_eq!(h.played.last().copied(), Some((2, 2, 1.0, 0)));
    }

    #[test]
    fn an_ending_effect_stops_respawning_and_is_deleted_when_its_duration_is_out() {
        let mut a = AoeClient::new(2, rings());
        let mut h = Mock::default();
        a.delay[0] = 1;
        a.ending = true;
        assert_eq!(a.ai_update(10, &mut h), Ai::Continue);
        assert!(h.placed.is_empty(), "no respawn while ending");
        assert!(a.done, "ending with an active owner: done");
        a.remaining = 25;
        assert_eq!(a.ai_update(10, &mut h), Ai::Continue);
        assert_eq!(a.remaining, 15);
        assert_eq!(a.ai_update(15, &mut h), Ai::Delete);
        // Ending with the owner's clear is not done.
        let mut a = AoeClient::new(2, rings());
        a.ending = true;
        a.owner_active = false;
        a.ai_update(10, &mut h);
        assert!(!a.done);
    }

    #[test]
    fn set_life_takes_the_instances_ring() {
        let mut a = AoeClient::new(6, rings());
        for k in 0..6 {
            a.set_life(k);
        }
        assert_eq!(a.life, vec![1000, 1000, 2000, 2000, 2000, 3000]);
    }
}
