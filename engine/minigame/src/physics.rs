#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply, clippy::manual_clamp, clippy::collapsible_else_if, clippy::needless_range_loop)]

use crate::game::{Globals, MiniGame};
use crate::math::{V3, add, r, rk4_step, scale, sub, w};
use crate::objects::{Follower, Player};
use crate::{Host, flags};

/// The doubles the engine compares and multiplies with: each is a float widened.
const GRAVITY: f64 = 9.800_000_190_734_863;
const SINK: f64 = 45.799_999_237_060_55;
const DRIFT: f64 = 0.009_999_999_776_482_582;

impl MiniGame {
    pub fn force(&self, velocity: V3, input: V3) -> V3 {
        let s = r(w(self.lateral) / w(self.movement));
        let drag = scale(s, velocity);
        let push = scale(self.lateral, input);
        sub(push, drag)
    }

    pub fn rk4_input(&mut self, input: V3, dt: f32) {
        let this = &*self;
        self.next = rk4_step(self.state, self.last_input, input, dt, |v, u| this.force(v, u));
        if self.kind == 1 {
            self.next[2] = r(w(self.state[2]) - w(dt) * GRAVITY);
            // `test ah, 0x41; jp`: zeroed below or at 0, not for a NaN.
            if self.next[5] <= 0.0 {
                self.next[2] = 0.0;
            }
        }
        self.last_input = input;
    }

    pub fn steer(&mut self, input: &mut V3, dt: f32) {
        if self.kind == 1 {
            input[1] = r(w(input[1]) * -1.0);
            input[2] = r(w(input[2]) * 0.0);
        } else if self.kind == 2 {
            let x = r(-w(input[0]));
            input[0] = r(-w(input[2]));
            input[2] = x;
            input[1] = r(w(input[1]) * -1.0);
        } else {
            return;
        }
        if self.inertia == 0 {
            let step = scale(dt, scale(self.movement, *input));
            let p = add([self.state[3], self.state[4], self.state[5]], step);
            self.next[3] = p[0];
            self.next[4] = p[1];
            self.next[5] = p[2];
        } else if self.inertia == 1 {
            self.rk4_input(*input, dt);
        }
    }

    pub fn steer_xz(&mut self, x: f32, z: f32, dt: f32) {
        let mut input = [x, 0.0, z];
        self.steer(&mut input, dt);
    }

    pub fn mouse(&mut self, a: f32, b: f32, dt: f32) {
        let k = r(w(self.movement) * w(dt));
        let mut a = r(w(a) * w(k));
        let mut b = r(w(b) * w(k));
        if self.axis_x < 0 {
            a = r(-w(a));
        }
        if let Some(i) = axis_slot(self.axis_x) {
            self.next[i] = r(w(self.next[i]) - w(a));
        }
        if self.axis_y < 0 {
            b = r(-w(b));
        }
        if let Some(i) = axis_slot(self.axis_y) {
            self.next[i] = r(w(self.next[i]) - w(b));
        }
    }

    pub fn lean_step<H: Host + ?Sized>(&mut self, player: Option<&mut Player>, host: &mut H, globals: &mut Globals, dt: f32) {
        let mut player = player;
        if let Some(p) = player.as_deref_mut() {
            p.move_step(self, host, globals, dt);
            self.state = self.next;
        }
        // `test ah, 5; jp`: -1 only for a lean below 0 (a NaN gives 1).
        let side: i32 = if self.lean < 0.0 { -1 } else { 1 };
        if self.kind != 1 {
            return;
        }
        let size = r(w(self.lean).abs());
        let step = r(w(self.last_input[0]) * w(dt));
        if self.last_input[0] == 0.0 {
            // `test ah, 0x44; jnp`: let go (a NaN input is steering).
            if !(self.lean == 0.0) {
                if self.lean_snapped == 0 {
                    let snap = |lo: f64, hi: f64| f64::from(size) >= lo && f64::from(size) < hi;
                    if snap(0.230_000_004_172_325_13, 0.234_999_999_403_953_55) {
                        self.lean = r(f64::from(side) * 0.234_999_999_403_953_55);
                    } else if snap(0.170_000_001_788_139_34, 0.174_999_997_019_767_76) {
                        self.lean = r(f64::from(side) * 0.174_999_997_019_767_76);
                    } else if snap(0.100_000_001_490_116_12, 0.104_999_996_721_744_54) {
                        self.lean = r(f64::from(side) * 0.104_999_996_721_744_54);
                    } else if snap(0.041_999_999_433_755_875, 0.046_999_998_390_674_59) {
                        self.lean = r(f64::from(side) * 0.041_999_999_433_755_875);
                    }
                    self.lean_snapped = 1;
                }
                let ease = r(f64::from(side) * w(dt));
                let ease_size = r(w(ease).abs());
                let lean_size = r(w(self.lean).abs());
                // `fld |lean|; fcomp |ease|; test ah, 5; jp`: 0 when the lean is smaller than a
                // step; a NaN lean steps.
                if lean_size < ease_size {
                    self.lean = 0.0;
                } else {
                    self.lean = r(w(self.lean) - w(ease));
                }
            }
        } else {
            self.lean_snapped = 0;
            let same_side = (self.last_input[0] < 0.0 && self.lean < 0.0) || (self.last_input[0] > 0.0 && self.lean > 0.0);
            if same_side {
                if size < 0.25 {
                    self.lean = r(w(self.lean) + w(step));
                    // `test ah, 1; jne`: the cap for 0.25 and above; a NaN goes on to the other side's.
                    if self.lean >= 0.25 {
                        self.lean = f32::from_bits(0x3e82_8f5c);
                    } else if self.lean <= -0.25 {
                        self.lean = f32::from_bits(0xbe82_8f5c);
                    }
                }
            } else {
                self.lean = step;
            }
        }
        let size = r(w(self.lean).abs());
        // `test ah, 1; jne` down the ladder: a NaN falls through every step to 0.
        let bank = if size >= 0.25 {
            side * 10
        } else if f64::from(size) >= 0.239_999_994_635_581_97 {
            side * 9
        } else if f64::from(size) >= 0.230_000_004_172_325_13 {
            side << 3
        } else if f64::from(size) >= 0.200_000_002_980_232_24 {
            side * 7
        } else if f64::from(size) >= 0.170_000_001_788_139_34 {
            side * 6
        } else if f64::from(size) >= 0.135_000_005_364_418_03 {
            side * 5
        } else if f64::from(size) >= 0.100_000_001_490_116_12 {
            side << 2
        } else if f64::from(size) >= 0.071_000_002_324_581_15 {
            side * 3
        } else if f64::from(size) >= 0.041_999_999_433_755_875 {
            side << 1
        } else if f64::from(size) >= 0.020_999_999_716_877_937 {
            side
        } else {
            0
        };
        if let Some(p) = player {
            p.adjust_position(self, host, bank, false);
        }
    }

    pub fn set_clip_dist(&mut self, a: f32, b: f32) -> Option<(f32, f32)> {
        // `fld a; fld b; fcompp; test ah, 5; jp`: swapped only when b is below a.
        if b < a {
            self.near_clip = b;
            self.far_clip = a;
        } else {
            self.near_clip = a;
            self.far_clip = b;
        }
        (self.camera != 0).then_some((self.near_clip, self.far_clip))
    }

    pub fn set_view_angle(&mut self, angle: f32) -> Option<f32> {
        self.view_angle = angle;
        (self.camera != 0).then_some(angle)
    }

    pub fn bump_axis(&self, q: [f32; 4]) -> V3 {
        match self.bump_plane {
            1 => crate::math::xdir(q),
            2 => crate::math::ydir(q),
            3 => crate::math::zdir(q),
            _ => [0.0; 3],
        }
    }

    pub fn set_axis_x(&mut self, axis: i32) -> i32 {
        set_axis(&mut self.axis_x, axis)
    }

    pub fn set_axis_y(&mut self, axis: i32) -> i32 {
        set_axis(&mut self.axis_y, axis)
    }

    pub fn set_bump_plane(&mut self, plane: i32) -> i32 {
        set_axis(&mut self.bump_plane, plane)
    }

    pub fn set_dof(&mut self, dof: u32) -> u32 {
        if dof & 0xffff_fff8 == 0 {
            self.dof = dof;
        }
        self.dof
    }

    pub fn set_movement(&mut self, movement: f32) {
        self.movement = movement;
    }

    pub fn set_kind(&mut self, kind: i32) -> i32 {
        if kind == 1 || kind == 2 {
            self.kind = kind;
        }
        self.kind
    }

    /// CSWMiniGame::GetAttachType: 1 for a swoop race, 2 for a turret, else 0.
    pub fn attach_type(&self) -> u32 {
        match self.kind {
            1 => 1,
            2 => 2,
            _ => 0,
        }
    }

    pub fn clip(&self) -> (f32, f32) {
        (self.near_clip, self.far_clip)
    }
}

/// : the value kept when it is 0 to 3.
pub fn set_axis(field: &mut i32, value: i32) -> i32 {
    if (0..4).contains(&value) {
        *field = value;
    }
    *field
}

/// The next state's position part an axis names.
fn axis_slot(axis: i32) -> Option<usize> {
    match axis.wrapping_abs() {
        1 => Some(3),
        2 => Some(4),
        3 => Some(5),
        _ => None,
    }
}

impl Follower {
    pub fn set_speed<H: Host + ?Sized>(&mut self, host: &mut H, speed: f32) -> f32 {
        self.speed = speed;
        if self.track != 0 && self.flags & 1 != 0 {
            let f = if self.loops == 1 { flags::TRACK_ONCE } else { flags::TRACK_LOOPING };
            host.play_animation(self.track, Some("track"), r(w(self.speed) / 100.0), f);
        }
        self.speed
    }

    pub fn play_animation_models<H: Host + ?Sized>(&self, host: &mut H, name: Option<&str>, speed: f32, flags: u32) {
        for &(gob, _) in &self.models {
            host.play_animation(gob, name, speed, flags);
        }
    }

    pub fn set_hit_points(&mut self, hp: i32) -> i32 {
        if hp > 0 {
            self.hit_points = hp;
        }
        self.hit_points
    }

    pub fn set_max_hit_points(&mut self, hp: i32) -> i32 {
        if hp > 0 {
            self.max_hit_points = hp;
        }
        self.max_hit_points
    }

    pub fn set_radius(&mut self, radius: f32) -> f32 {
        if 0.0 <= radius {
            self.radius = radius;
        }
        self.radius
    }

    pub fn set_invincible_period(&mut self, period: f32) -> f32 {
        if 0.0 <= period {
            self.invincible_period = period;
        }
        self.invincible_period
    }
}

impl Player {
    /// CSWTrackFollower::PlayAnimation on a player: the models', then the camera hook model's.
    pub fn play_animation<H: Host + ?Sized>(&self, host: &mut H, name: Option<&str>, speed: f32, flags: u32) {
        self.follower.play_animation_models(host, name, speed, flags);
        if self.camera_hook != 0 {
            host.play_animation(self.camera_hook, name, speed, flags);
        }
    }

    pub fn clamp_offset(&self, game_kind: i32, p: &mut V3) {
        for i in 0..3 {
            if self.tunnel_infinite[i] == 0.0 {
                let top = w(self.origin[i]) + w(self.tunnel_positive[i]);
                // `test ah, 0x41; jne`: above the top only when greater; a NaN stays.
                if w(p[i]) > top {
                    p[i] = r(top);
                } else {
                    let bottom = w(self.origin[i]) + w(self.tunnel_negative[i]);
                    // `test ah, 5; jp`: raised only when below.
                    if w(p[i]) < bottom {
                        p[i] = r(bottom);
                    }
                }
            } else if game_kind == 2 {
                if p[i] < 0.0 {
                    p[i] = r(w(p[i]) + 360.0);
                } else if w(p[i]) > 359.0 {
                    p[i] = r(w(p[i]) - 360.0);
                }
            }
        }
    }

    pub fn set_offset(&mut self, game_kind: i32, v: V3) -> V3 {
        let mut p = v;
        self.clamp_offset(game_kind, &mut p);
        self.offset = p;
        p
    }

    pub fn move_step<H: Host + ?Sized>(&mut self, game: &mut MiniGame, host: &mut H, globals: &mut Globals, dt: f32) {
        let next_p = [game.next[3], game.next[4], game.next[5]];
        let state_p = [game.state[3], game.state[4], game.state[5]];
        let mut d = sub(next_p, state_p);
        let speed = self.follower.speed;
        // `fucompp; test ah, 0x44; jnp`: skipped when equal; a NaN goes on.
        if !self.bumped && globals.catch_up != 0 && !(self.max_speed == speed) {
            let new = if self.acceleration < 0.0 {
                w(self.max_speed)
            } else if self.max_speed > speed {
                let up = w(self.acceleration) * w(dt) + w(speed);
                if w(self.max_speed) > up { up } else { w(self.max_speed) }
            } else {
                let down = w(speed) - w(self.acceleration) * w(dt);
                if w(self.max_speed) < down { down } else { w(self.max_speed) }
            };
            self.follower.speed = r(new);
            let s = self.follower.speed;
            self.follower.set_speed(host, s);
        }
        if game.kind == 1 {
            let v = game.vertical;
            d[2] = r(w(v) * w(dt) + w(d[2]));
            game.vertical = r(w(v) - w(dt) * SINK);
        }
        self.bumped = false;
        if !(globals.applied_speed == globals.wanted_speed) {
            self.follower.set_speed(host, globals.wanted_speed);
            globals.applied_speed = globals.wanted_speed;
        }
        self.offset = add(d, self.offset);
        let before = self.offset[0];
        let before_z = self.offset[2];
        let mut o = self.offset;
        self.clamp_offset(game.kind, &mut o);
        self.offset = o;
        if game.kind == 1 {
            if self.offset[2] > before_z && game.vertical < 0.0 {
                game.vertical = 0.0;
            }
            let moved = r(w(before) - w(self.offset[0]));
            // `test ah, 0x41; jne`: only when greater.
            if w(r(w(moved).abs())) > DRIFT {
                game.next[0] = 0.0;
                game.state[0] = 0.0;
            }
        }
        for &(gob, turns) in &self.follower.models {
            if !turns {
                continue;
            }
            if let Some(b) = host.behavior(gob, u32::MAX) {
                let t = host.behavior_type(b);
                if t == 0x3ea || t == 0x3eb {
                    host.set_behavior_translation(b, self.offset);
                }
            }
        }
        if self.camera_hook != 0
            && let Some(b) = host.behavior(self.camera_hook, u32::MAX)
                && host.behavior_type(b) == 0x3eb {
                    host.set_behavior_translation(b, self.offset);
                }
    }

    pub fn adjust_position<H: Host + ?Sized>(&mut self, game: &MiniGame, host: &mut H, bank: i32, relative: bool) {
        if game.kind == 1 && game.lateral == 0.0 {
            return;
        }
        if relative {
            self.bank = self.bank.wrapping_add(bank);
        } else {
            if self.bank == bank {
                return;
            }
            self.bank = bank;
        }
        if self.bank < -10 {
            self.bank = -10;
        } else if self.bank > 10 {
            self.bank = 10;
        }
        let name = bank_animation(self.bank);
        self.play_animation(host, Some(&name), 1.0, 0x10);
    }

    pub fn set_looping(&mut self, loops: i32) {
        if loops > -2 && loops != 0 {
            self.follower.loops = loops;
        }
    }

    pub fn set_min_speed(&mut self, speed: f32) -> f32 {
        self.min_speed = speed;
        speed
    }

    pub fn set_max_speed(&mut self, speed: f32) -> f32 {
        if 0.0 <= speed {
            self.max_speed = speed;
        }
        self.max_speed
    }

    pub fn set_acceleration(&mut self, a: f32) -> f32 {
        self.acceleration = a;
        a
    }

    pub fn set_origin(&mut self, origin: V3) -> V3 {
        self.origin = origin;
        if self.follower.flags & 1 == 0 {
            self.offset = origin;
        }
        origin
    }
}

/// AdjustPosition's animation name: "Ready_01", or sprintf("Bank%c_%02d") with 'R' for a bank at
/// or above 0 and 'L' below (the char `((bank >= 0) − 1 & 0xfa) + 0x52`) and abs.
pub fn bank_animation(bank: i32) -> String {
    if bank == 0 {
        "Ready_01".to_string()
    } else {
        let c = if bank >= 0 { 'R' } else { 'L' };
        format!("Bank{c}_{:02}", bank.wrapping_abs())
    }
}

pub fn enemy_set_looping(follower: &mut Follower, loops: i32) {
    if loops.wrapping_abs() == 1 {
        follower.loops = loops;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bank_animations_are_adjust_positions_sprintf() {
        assert_eq!(bank_animation(0), "Ready_01");
        assert_eq!(bank_animation(3), "BankR_03");
        assert_eq!(bank_animation(-10), "BankL_10");
    }

    #[test]
    fn the_small_setters_keep_only_valid_values() {
        let mut g = MiniGame::default();
        assert_eq!(g.set_axis_x(3), 3);
        assert_eq!(g.set_axis_x(4), 3);
        assert_eq!(g.set_axis_x(-1), 3);
        assert_eq!(g.set_dof(7), 7);
        assert_eq!(g.set_dof(8), 7);
        assert_eq!(g.set_kind(2), 2);
        assert_eq!(g.set_kind(3), 2);
        assert_eq!(g.attach_type(), 2);
        g.kind = 5;
        assert_eq!(g.attach_type(), 0);
        let mut p = Player::default();
        p.set_looping(-1);
        assert_eq!(p.follower.loops, -1);
        p.set_looping(0);
        p.set_looping(-2);
        assert_eq!(p.follower.loops, -1);
        let mut f = Follower::default();
        enemy_set_looping(&mut f, -1);
        assert_eq!(f.loops, -1);
        enemy_set_looping(&mut f, 2);
        assert_eq!(f.loops, -1);
        assert_eq!(f.set_hit_points(0), 0);
        assert_eq!(f.set_radius(-1.0), 0.0);
        assert_eq!(f.set_radius(2.5), 2.5);
    }

    #[test]
    fn the_clip_planes_put_the_smaller_first() {
        let mut g = MiniGame::default();
        assert_eq!(g.set_clip_dist(100.0, 0.1), None);
        assert_eq!(g.clip(), (0.1, 100.0));
        g.camera = 1;
        assert_eq!(g.set_clip_dist(0.5, 50.0), Some((0.5, 50.0)));
        g.set_clip_dist(f32::NAN, 2.0);
        assert!(g.near_clip.is_nan());
    }

    #[test]
    fn a_turret_wraps_its_infinite_axes() {
        let p = Player { tunnel_infinite: [1.0, 0.0, 0.0], tunnel_positive: [0.0, 2.0, 2.0], tunnel_negative: [0.0, -2.0, -2.0], ..Player::default() };
        let mut v = [-10.0, 5.0, -5.0];
        p.clamp_offset(2, &mut v);
        assert_eq!(v, [350.0, 2.0, -2.0]);
        let mut v = [370.0, 0.0, 0.0];
        p.clamp_offset(1, &mut v);
        assert_eq!(v[0], 370.0);
    }
}
