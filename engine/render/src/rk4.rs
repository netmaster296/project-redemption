//! The object (0x48 bytes, the split's 0x4c), as its constructors leave it:
//! - the input the last step ended with
//! - the state the last step ended at, the same two
//! - (the split only) the deceleration used while the input is zero (100).

use crate::motion::{State6, state6, state6_over};

/// `operator*`, which despite its name adds: `b + a`, each a float.
pub fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [b[0] + a[0], b[1] + a[1], b[2] + a[2]]
}

pub fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale3(v: [f32; 3], s: f32) -> [f32; 3] {
    [s * v[0], s * v[1], s * v[2]]
}

/// The two halves of a 6-float state: the velocity and the position.
fn halves(s: State6) -> ([f32; 3], [f32; 3]) {
    ([s[0], s[1], s[2]], [s[3], s[4], s[5]])
}

/// `a + b` for two 6-float states (the minigame's helper calls; its
/// own lift is the minigame package's): each half through `operator*`.
fn add6(a: State6, b: State6) -> State6 {
    let ((av, ap), (bv, bp)) = (halves(a), halves(b));
    state6(add3(av, bv), add3(ap, bp))
}

/// The RK4 step both and CSWPlayerControlCamRelative::Control write out, over a
/// state (velocity, position), the input the last step ended with and this one's, and `dt`
/// (each caller clamps its own). `force(velocity, input)` is called four times, in this order:
/// at the start with the last input, twice at the middle with the inputs' mean, at the end with
/// this input. Each stage `k = (dt × force, dt × velocity)`; the middle states take half of it
/// the last one all of it; the answer is `((((s + k1/6) + k2/3) + k3/3) + k4/6)`, each quotient
/// a product with the float `1 / n`.
pub fn rk4_step(state: State6, last: [f32; 3], input: [f32; 3], dt: f32, mut force: impl FnMut([f32; 3], [f32; 3]) -> [f32; 3]) -> State6 {
    let mid = scale3(add3(input, last), 0.5);
    let (v, p) = halves(state);
    let stage = |a: [f32; 3], v: [f32; 3]| state6(scale3(a, dt), scale3(v, dt));
    let half = |k: State6| {
        let (kv, kp) = halves(k);
        state6(scale3(kv, 0.5), scale3(kp, 0.5))
    };
    let from = |k: State6| {
        let (kv, kp) = halves(k);
        (add3(v, kv), add3(p, kp))
    };
    let a1 = force(v, last);
    let k1 = stage(a1, v);
    let (v2, _) = from(half(k1));
    let a2 = force(v2, mid);
    let k2 = stage(a2, v2);
    let (v3, _) = from(half(k2));
    let a3 = force(v3, mid);
    let k3 = stage(a3, v3);
    let (v4, _) = from(k3);
    let a4 = force(v4, input);
    let k4 = stage(a4, v4);
    let s1 = add6(state, state6_over(k1, 6.0));
    let s2 = add6(s1, state6_over(k2, 3.0));
    let s3 = add6(s2, state6_over(k3, 3.0));
    add6(s3, state6_over(k4, 6.0))
}

/// : a 6-float state times the float `1 / s`, or zero for `s` = 0 (the same as
/// motion.rs `state6_over`).
pub fn state_over(s: State6, by: f32) -> State6 {
    state6_over(s, by)
}

/// CSWRK4Acceleration, or CSWRK4SplitAcceleration with `decel`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rk4Acceleration {
    /// : the input the last step ended with.
    pub last_input: [f32; 3],
    /// : the state a step starts from (velocity, position).
    pub start: State6,
    /// : the state the last step ended at.
    pub state: State6,
    pub max: f32,
    pub accel: f32,
    /// CSWRK4SplitAcceleration's (None: the base class).
    pub decel: Option<f32>,
}

/// The constructors' 100.
const HUNDRED: f32 = 100.0;

impl Rk4Acceleration {
    pub fn new() -> Rk4Acceleration {
        Rk4Acceleration { last_input: [0.0; 3], start: [0.0; 6], state: [0.0; 6], max: HUNDRED, accel: HUNDRED, decel: None }
    }

    pub fn split() -> Rk4Acceleration {
        Rk4Acceleration { decel: Some(HUNDRED), ..Rk4Acceleration::new() }
    }

    /// virtual method: `accel × input − (accel / max) × velocity`, the quotient a float
    /// the split's uses `decel` in place of `accel` when the input is exactly zero.
    pub fn force(&self, velocity: [f32; 3], input: [f32; 3]) -> [f32; 3] {
        let a = match self.decel {
            Some(decel) if input[0] == 0.0 && input[1] == 0.0 && input[2] == 0.0 => decel,
            _ => self.accel,
        };
        let s = a / self.max;
        sub3(scale3(input, a), scale3(velocity, s))
    }

    pub fn step(&mut self, input: [f32; 3], dt: f32) {
        let dt = if dt < 0.2 { dt } else { 0.2 };
        let this = *self;
        self.state = rk4_step(self.start, self.last_input, input, dt, |v, u| this.force(v, u));
        self.last_input = input;
    }

    pub fn update(&mut self, input: [f32; 3], dt: f32, zero_position: bool, zero_velocity: bool, clear_position: bool, clear_velocity: bool) -> State6 {
        if clear_position {
            self.state[3..6].fill(0.0);
        }
        if clear_velocity {
            self.state[0..3].fill(0.0);
        }
        self.start = self.state;
        if zero_position {
            self.start[3..6].fill(0.0);
        }
        if zero_velocity {
            self.start[0..3].fill(0.0);
        }
        self.step(input, dt);
        self.state
    }

    pub fn set_velocity(&mut self, y: f32) {
        self.start = self.state;
        self.state = [0.0, y, 0.0, 0.0, 0.0, 0.0];
    }
}

impl Default for Rk4Acceleration {
    fn default() -> Rk4Acceleration {
        Rk4Acceleration::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructors_leave_a_hundred() {
        let a = Rk4Acceleration::new();
        assert_eq!((a.max, a.accel, a.decel), (100.0, 100.0, None));
        assert_eq!(a.state, [0.0; 6]);
        assert_eq!(Rk4Acceleration::split().decel, Some(100.0));
    }

    /// The split's force switches to the deceleration only for an input of exactly zero
    /// the base one never.
    #[test]
    fn the_split_decelerates_on_a_zero_input() {
        let mut a = Rk4Acceleration::split();
        a.max = 200.0;
        a.accel = 500.0;
        a.decel = Some(2000.0);
        // Zero input: -(2000 / 200) v = -10 v.
        assert_eq!(a.force([0.0, 3.0, 0.0], [0.0; 3]), [0.0 - 0.0, 0.0 - 30.0, 0.0]);
        // Any input: 500 u - 2.5 v.
        assert_eq!(a.force([0.0, 3.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 500.0 - 7.5, 0.0]);
        a.decel = None;
        assert_eq!(a.force([0.0, 3.0, 0.0], [0.0; 3]), [0.0, -7.5, 0.0]);
    }

    /// Update with the free-look turn's flags (Control : the position zeroed at the
    /// start, so the answer's position is the step's displacement): a held input runs the
    /// velocity up toward max, and dt is held at 0.2.
    #[test]
    fn update_steps_from_a_zeroed_position() {
        let mut a = Rk4Acceleration::split();
        a.max = 200.0;
        a.accel = 500.0;
        a.decel = Some(2000.0);
        let mut moved = 0.0;
        for _ in 0..60 {
            moved += a.update([0.0, 1.0, 0.0], 1.0 / 30.0, true, false, false, false)[4];
        }
        // max / accel = 0.4 s: after 2 s within 1 - e^-5 of the top speed.
        assert!((a.state[1] - 200.0).abs() < 2.0, "{:?}", a.state);
        assert!(moved > 200.0 && moved < 400.0, "{moved}");
        // A frame of 1 s steps as 0.2 s.
        let mut b = Rk4Acceleration::split();
        let mut c = b;
        b.update([0.0, 1.0, 0.0], 1.0, true, false, false, false);
        c.update([0.0, 1.0, 0.0], 0.2, true, false, false, false);
        assert_eq!(b, c);
        // SetVelocity: the y axis only, the position cleared.
        b.set_velocity(7.0);
        assert_eq!(b.state, [0.0, 7.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(b.start, c.state);
    }

    /// The step against the arithmetic written out by hand for one axis: the stages' velocities
    /// and the weighted sum (k1/6 + k2/3 + k3/3 + k4/6 with the float reciprocals).
    #[test]
    fn the_step_is_the_weighted_sum_of_four_stages() {
        let a = Rk4Acceleration { accel: 50.0, max: 5.0, ..Rk4Acceleration::new() };
        let (v0, u0, u1, dt) = (1.0f32, 0.0f32, 1.0f32, 0.05f32);
        let f = |v: f32, u: f32| 50.0 * u - (50.0f32 / 5.0) * v;
        let mid = (u1 + u0) * 0.5;
        let k1 = (dt * f(v0, u0), dt * v0);
        let v2 = v0 + k1.0 * 0.5;
        let k2 = (dt * f(v2, mid), dt * v2);
        let v3 = v0 + k2.0 * 0.5;
        let k3 = (dt * f(v3, mid), dt * v3);
        let v4 = v0 + k3.0;
        let k4 = (dt * f(v4, u1), dt * v4);
        let (six, three) = (1.0f32 / 6.0, 1.0f32 / 3.0);
        let v = (((v0 + k1.0 * six) + k2.0 * three) + k3.0 * three) + k4.0 * six;
        let p = (((0.0 + k1.1 * six) + k2.1 * three) + k3.1 * three) + k4.1 * six;
        let s = rk4_step([0.0, v0, 0.0, 0.0, 0.0, 0.0], [0.0, u0, 0.0], [0.0, u1, 0.0], dt, |v, u| a.force(v, u));
        assert_eq!((s[1].to_bits(), s[4].to_bits()), (v.to_bits(), p.to_bits()));
    }
}
