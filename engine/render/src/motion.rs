//! Creatures in motion as the client moves and animates them.
//!
//! The player under the keys is "driven":
//! the camera-relative input (halved when walking) is the target of a velocity that an RK4
//! step (CSWRK4Acceleration's arithmetic, force `a·u − (a / max)·v`, a =
//! appearance.2da DRIVEACCL, max = DRIVEMAXSPEED) eases toward it; the creature moves along
//! its *facing* by the step's length, and its facing turns toward the input's direction at
//! camerastyle.2da's MinTurnRate..MaxTurnRate (degrees a second, faster the slower it goes)
//! while it moves. Under 1 m/s it stands. then picks the animation by that
//! speed: above 0.6 × DRIVEMAXSPEED "run" played at `speed × length / DRIVEANIMRUN_PC`
//! else "walk" at `speed × length / DRIVEANIMWALK`, standing "pause1".
//!
//! A creature the server moves (an action's walk or run, a follower) plays the walk or run
//! the action chose at `speed × length / WALKDIST` (or RUNDIST)
//! (CSWCCreature::ClientServerSyncHandler_Position), and turns toward the way it goes by
//! CSWCCreature::RotateCreatureToOrientation: at clamp((1 − cos θ) × 3, 0.55, 1)
//! × 4 radians a second (the clamp's input doubled while running), snapping once within a
//! step.

use glam::{Vec2, Vec3};
use tsl_formats::twoda::TwoDA;

use crate::client_anim::ids;

/// The appearance's and camera style's movement numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gait {
    /// appearance.2da WALKDIST and RUNDIST: metres a walk or run cycle covers.
    pub walk_dist: f32,
    pub run_dist: f32,
    /// DRIVEANIMWALK and DRIVEANIMRUN_PC: the driven walk's and run's natural speeds.
    pub drive_walk: f32,
    pub drive_run: f32,
    /// DRIVEMAXSPEED (m/s) and DRIVEACCL.
    pub drive_max: f32,
    pub drive_accel: f32,
    /// camerastyle.2da MinTurnRate and MaxTurnRate (degrees a second).
    pub min_turn: f32,
    pub max_turn: f32,
}

impl Default for Gait {
    /// appearance.2da's row 0 and camerastyle.2da's DEFAULT.
    fn default() -> Gait {
        Gait { walk_dist: 1.7, run_dist: 5.4, drive_walk: 1.7, drive_run: 5.4, drive_max: 5.4, drive_accel: 50.0, min_turn: 150.0, max_turn: 1500.0 }
    }
}

impl Gait {
    /// The numbers from the appearance row and the area's camera style.
    pub fn from_tables(appearance: Option<&TwoDA>, row: usize, camerastyle: Option<&TwoDA>, style: usize) -> Gait {
        let d = Gait::default();
        let get = |t: Option<&TwoDA>, row: usize, column: &str, default: f32| {
            t.and_then(|t| t.get(row, column)).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(default)
        };
        Gait {
            walk_dist: get(appearance, row, "walkdist", d.walk_dist),
            run_dist: get(appearance, row, "rundist", d.run_dist),
            drive_walk: get(appearance, row, "driveanimwalk", d.drive_walk),
            drive_run: get(appearance, row, "driveanimrun_pc", d.drive_run),
            drive_max: get(appearance, row, "drivemaxspeed", d.drive_max),
            drive_accel: get(appearance, row, "driveaccl", d.drive_accel),
            min_turn: get(camerastyle, style, "minturnrate", d.min_turn),
            max_turn: get(camerastyle, style, "maxturnrate", d.max_turn),
        }
    }
}

/// What a creature plays this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    /// The server animation number (client_anim::ids: the pause, walk or run), which the
    /// client maps to a name by the creature's set (client_anim.rs).
    pub id: u16,
    /// The playback rate; the caller scales a looping walk or run by its length (`by_length`).
    pub rate: f32,
    pub by_length: bool,
}

impl Animation {
    pub const STAND: Animation = Animation { id: ids::PAUSE, rate: 1.0, by_length: false };
    pub const fn walk(rate: f32) -> Animation {
        Animation { id: ids::WALK, rate, by_length: true }
    }
    pub const fn run(rate: f32) -> Animation {
        Animation { id: ids::RUN, rate, by_length: true }
    }

    /// The rate for an animation `length` seconds long.
    pub fn rate_for(&self, length: f32) -> f32 {
        if self.by_length { self.rate * length } else { self.rate }
    }
}

/// The driven player's state (the control's velocity, position, last
/// input), in the input's camera-relative frame: only its length moves the creature.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    pub velocity: Vec2,
    pub position: Vec2,
    pub input: Vec2,
    /// The speed it ended the last step with (SetSWAnimationSpeed: 0 under 1 m/s).
    pub speed: f32,
}

/// One driven step: how far to move along `facing` (radians counterclockwise from +X).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveStep {
    pub distance: f32,
    pub facing: f32,
    pub speed: f32,
}

impl Drive {
    /// : the drive's force on velocity `v` toward input `u`.
    fn force(g: &Gait, v: Vec2, u: Vec2) -> Vec2 {
        let max = g.drive_max;
        let mut a = g.drive_accel;
        if max < 1.8 {
            a *= max / 1.8;
        }
        u * a - v * (a / max)
    }

    /// One frame of `dt` seconds. `input` is camera-relative (x right, y forward, each −1..1)
    /// `camera_yaw` the camera's yaw (degrees), `walking` halves the input. The first cut
    /// --play now drives the player with the game's own Control (control.rs, PlayMotion `control`).
    pub fn step(&mut self, g: &Gait, input: Vec2, camera_yaw: f32, walking: bool, facing: f32, dt: f32) -> DriveStep {
        let dt = dt.min(1.0);
        let mut u = input;
        if u.x != 0.0 && u.y != 0.0 {
            u = u.normalize();
        }
        if walking {
            u *= 0.5;
        }
        let still = u == Vec2::ZERO;
        let mut facing = facing;
        // The facing turns toward the input's world direction while it moves.
        if !still {
            let (s, c) = camera_yaw.to_radians().sin_cos();
            let (forward, right) = (Vec2::new(c, s), Vec2::new(s, -c));
            let world = forward * u.y + right * u.x;
            let wanted = world.y.atan2(world.x).to_degrees();
            let current = facing.to_degrees();
            let mut turn = (wanted - current).rem_euclid(360.0);
            if turn > 180.0 {
                turn -= 360.0;
            }
            if turn.abs() > 0.1 && self.speed.abs() > 0.1 {
                let slowness = 1.0 - self.velocity.length() / g.drive_max;
                let rate = (g.max_turn - g.min_turn) * slowness + g.min_turn;
                let step = (dt * rate * turn.signum()).clamp(-turn.abs(), turn.abs());
                facing = (current + step).to_radians();
            }
        }
        // Standing input with a crawl of velocity left: stop.
        if still && self.velocity != Vec2::ZERO && self.velocity.x.abs() < 0.25 && self.velocity.y.abs() < 0.25 {
            self.velocity = Vec2::ZERO;
            self.input = u;
            self.speed = 0.0;
            return DriveStep { distance: 0.0, facing, speed: 0.0 };
        }
        // An axis the input lets go of stops at once.
        if u.x == 0.0 && u.y != 0.0 {
            self.velocity.x = 0.0;
        }
        if u.y == 0.0 && u.x != 0.0 {
            self.velocity.y = 0.0;
        }
        // RK4 over position and velocity, the input eased from last frame's to this one's.
        // (The position's derivative is the velocity, so only the velocities are staged.)
        let (p, v) = (self.position, self.velocity);
        let mid = (u + self.input) * 0.5;
        let a1 = Drive::force(g, v, self.input);
        let v2 = v + a1 * (dt * 0.5);
        let a2 = Drive::force(g, v2, mid);
        let v3 = v + a2 * (dt * 0.5);
        let a3 = Drive::force(g, v3, mid);
        let v4 = v + a3 * dt;
        let a4 = Drive::force(g, v4, u);
        let new_p = p + (v + v2 * 2.0 + v3 * 2.0 + v4) * (dt / 6.0);
        let new_v = v + (a1 + a2 * 2.0 + a3 * 2.0 + a4) * (dt / 6.0);
        let distance = (new_p - p).length();
        self.position = new_p;
        self.velocity = new_v;
        self.input = u;
        let speed = new_v.length();
        self.speed = if speed.is_finite() && speed > 1.0 { speed } else { 0.0 };
        DriveStep { distance: if self.speed > 0.0 || distance > 0.0 { distance } else { 0.0 }, facing, speed: self.speed }
    }

    /// Everything stops (ResetDriveAcceleration, also what a blocked step amounts to here).
    pub fn reset(&mut self) {
        *self = Drive::default();
    }

    /// : the driven creature's animation for its speed.
    pub fn animation(&self, g: &Gait) -> Animation {
        let speed = self.speed;
        if speed <= 0.0 {
            return Animation::STAND;
        }
        if speed > g.drive_max * 0.6 { Animation::run(speed / g.drive_run) } else { Animation::walk(speed / g.drive_walk) }
    }
}

/// What a server-moved creature shows this frame (Mover::look).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub animation: Animation,
    /// The way it turns toward (unit).
    pub target: Vec2,
    pub moving: bool,
    pub run: bool,
}

/// A creature the server moves, as the client sees it from frame to frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mover {
    /// Where it was last frame.
    pub last: Option<Vec3>,
    /// The way it faces (unit, x and y).
    pub facing: Vec2,
}

impl Mover {
    pub fn new(facing: f32) -> Mover {
        Mover { last: None, facing: Vec2::new(facing.cos(), facing.sin()) }
    }

    /// The facing as an angle (radians counterclockwise from +X).
    pub fn angle(&self) -> f32 {
        self.facing.y.atan2(self.facing.x)
    }

    /// One frame: the creature is now at `pos` and the server has it facing `wanted`
    /// (radians); `running` is the move action's run flag (None: guessed from the speed,
    /// above the middle of `speeds`, its walk and run rates). What it shows and the way it
    /// turns, the facing not yet turned (RotateCreatureToOrientation tests the turn in place
    /// against the facing before it turns it).
    pub fn look(&mut self, g: &Gait, pos: Vec3, wanted: f32, running: Option<bool>, speeds: (f32, f32), dt: f32) -> Seen {
        let (walk_speed, run_speed) = speeds;
        let moved = self.last.map_or(Vec2::ZERO, |l| (pos - l).truncate());
        self.last = Some(pos);
        // Clamp single-frame teleports (e.g. `ActionJumpToObject` / `a_pcmapjump`) and server-tick
        // quantization bursts to 1.5x natural gait speed so stride animation rates never spike.
        let dist = moved.length();
        let raw_speed = if dt > 0.0 { dist / dt } else { 0.0 };
        let max_speed = if running == Some(false) {
            walk_speed.max(1.0) * 1.5
        } else {
            run_speed.max(walk_speed).max(1.0) * 1.5
        };
        let speed = raw_speed.min(max_speed);
        let moving = speed > 0.05;
        let run = running.unwrap_or(speed > (walk_speed + run_speed) * 0.5);
        // Moving, it turns the way it goes; standing, the way the server faces it.
        let target = if moving { moved.normalize() } else { Vec2::new(wanted.cos(), wanted.sin()) };
        let walk_dist = if g.walk_dist > 0.05 { g.walk_dist } else { 1.7 };
        let animation = if !moving {
            Animation::STAND
        } else if run && g.run_dist > 0.05 {
            Animation::run(speed / g.run_dist)
        } else {
            Animation::walk(speed / walk_dist)
        };
        Seen { animation, target, moving, run }
    }

    /// `look`, then the facing turned. Returns what it plays.
    pub fn observe(&mut self, g: &Gait, pos: Vec3, wanted: f32, running: Option<bool>, speeds: (f32, f32), dt: f32) -> Animation {
        let seen = self.look(g, pos, wanted, running, speeds, dt);
        self.rotate_toward(seen.target, seen.moving && seen.run, dt);
        seen.animation
    }

    /// CSWCCreature::RotateCreatureToOrientation: a step of the facing toward `target`.
    pub fn rotate_toward(&mut self, target: Vec2, running: bool, dt: f32) {
        if target == Vec2::ZERO {
            return;
        }
        if self.facing == Vec2::ZERO {
            self.facing = target;
            return;
        }
        let d = self.facing.dot(target);
        let side = if self.facing.perp_dot(target) < 0.0 { -1.0 } else { 1.0 };
        let mut k = (1.0 - d) * 3.0;
        if running {
            k += k;
        }
        let k = k.clamp(0.55, 1.0);
        let step = dt * k * 4.0;
        if d < step.cos() {
            let (s, c) = (step * side).sin_cos();
            self.facing = Vec2::new(self.facing.x * c - self.facing.y * s, self.facing.x * s + self.facing.y * c).normalize();
        } else {
            self.facing = target;
        }
    }
}

/// --play's movement: the keys' drive, the player's server-style walk (G's routes) and the
/// creatures the simulation moves (each taken over once it has moved).
#[derive(Clone, Debug, Default)]
pub struct PlayMotion {
    pub gait: Gait,
    pub drive: Drive,
    pub player: Mover,
    /// The simulation's creatures (scene instances) where it first had them, and those it
    /// has moved since (the client moves those: Scene::drive_creature).
    pub sim_at: std::collections::HashMap<usize, Vec3>,
    pub moved: std::collections::HashSet<usize>,
    /// appearance.2da and camerastyle.2da with the area's style, for other creatures' gaits.
    pub appearance: Option<std::rc::Rc<TwoDA>>,
    pub camerastyle: Option<std::rc::Rc<TwoDA>>,
    pub style: usize,
    /// Where the server put the player's creature this frame, its facing (radians) and the
    /// walk's run flag, when an action of its queue moved it (a click's walk to its target:
    /// play_input.rs). --play's frame shows it as any creature the server moves.
    pub server_move: Option<(Vec3, f32, bool)>,
    /// The keys' drive as the engine runs it: CSWPlayerControlCamRelative (control.rs), and the
    /// creature's facing vector Control last set (player.rs `Driven`).
    pub control: crate::control::CamRelative,
    pub orientation: Option<([f32; 3], f32)>,
}

impl PlayMotion {
    pub fn new(appearance: Option<std::rc::Rc<TwoDA>>, camerastyle: Option<std::rc::Rc<TwoDA>>, style: usize, row: Option<usize>) -> PlayMotion {
        let gait = row.map_or_else(Gait::default, |r| Gait::from_tables(appearance.as_deref(), r, camerastyle.as_deref(), style));
        // Init's numbers: the style's turn rates, the ini's keyboard camera numbers.
        let keyboard = crate::follow::CameraOptions::default();
        let init = crate::control::InitNumbers { max_turn: gait.max_turn, min_turn: gait.min_turn, dps: keyboard.dps, acceleration: keyboard.acceleration, deceleration: keyboard.deceleration };
        let control = crate::control::CamRelative::for_viewer(&init);
        PlayMotion { gait, appearance, camerastyle, style, control, ..Default::default() }
    }

    /// A creature's gait by its appearance row.
    pub fn gait_of(&self, row: usize) -> Gait {
        Gait::from_tables(self.appearance.as_deref(), row, self.camerastyle.as_deref(), self.style)
    }
}

pub type State6 = [f32; 6];

pub fn state6(first: [f32; 3], second: [f32; 3]) -> State6 {
    [first[0], first[1], first[2], second[0], second[1], second[2]]
}

/// : each float times the float `1 / s` (a
/// product, not a quotient: `1 / s` is stored first), or all zero for `s` = 0; a NaN `s` isn't 0.
pub fn state6_over(state: State6, s: f32) -> State6 {
    if s == 0.0 {
        return [0.0; 6];
    }
    let r = 1.0 / s;
    state.map(|x| r * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_float_helpers_split_and_scale_by_the_float_reciprocal() {
        assert_eq!(state6([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        // 1 / 3 rounded to a float first: 5 × that is a bit above 5 / 3 as a float.
        let third = 1.0f32 / 3.0;
        assert_eq!(state6_over([5.0; 6], 3.0), [third * 5.0; 6]);
        assert_eq!((third * 5.0).to_bits(), 1.666_666_7_f32.to_bits());
        assert_ne!((third * 5.0).to_bits(), (5.0f32 / 3.0).to_bits());
        assert_eq!(state6_over([5.0; 6], 0.0), [0.0; 6]);
        assert!(state6_over([5.0; 6], f32::NAN)[0].is_nan());
    }

    #[test]
    fn the_drive_eases_up_to_full_speed() {
        let g = Gait::default();
        let mut d = Drive::default();
        let mut facing = 0.0;
        let mut travelled = 0.0;
        for _ in 0..30 {
            let s = d.step(&g, Vec2::new(0.0, 1.0), 0.0, false, facing, 1.0 / 30.0);
            facing = s.facing;
            travelled += s.distance;
        }
        // Time constant max / accel ≈ 0.11 s: full speed within a second.
        assert!((d.speed - 5.4).abs() < 0.01, "{}", d.speed);
        assert!(travelled > 4.5 && travelled < 5.4, "{travelled}");
        assert_eq!(d.animation(&g).id, ids::RUN);
        // Walking halves the target: the walk, at its natural speed's ratio.
        let mut d = Drive::default();
        for _ in 0..60 {
            d.step(&g, Vec2::new(0.0, 1.0), 0.0, true, 0.0, 1.0 / 30.0);
        }
        let a = d.animation(&g);
        assert_eq!(a.id, ids::WALK);
        assert!((a.rate - 2.7 / 1.7).abs() < 0.01);
        // Letting go stops it.
        for _ in 0..30 {
            d.step(&g, Vec2::ZERO, 0.0, true, 0.0, 1.0 / 30.0);
        }
        assert_eq!(d.speed, 0.0);
        assert_eq!(d.animation(&g), Animation::STAND);
    }

    #[test]
    fn the_driven_creature_turns_toward_the_input() {
        let g = Gait::default();
        let mut d = Drive::default();
        let mut facing = 0.0f32;
        // Camera looking along +Y (yaw 90): forward input wants +Y (90°).
        for _ in 0..3 {
            facing = d.step(&g, Vec2::new(0.0, 1.0), 90.0, false, facing, 1.0 / 30.0).facing;
        }
        let first = facing.to_degrees();
        assert!(first > 0.0 && first < 90.0, "{first}");
        for _ in 0..30 {
            facing = d.step(&g, Vec2::new(0.0, 1.0), 90.0, false, facing, 1.0 / 30.0).facing;
        }
        assert!((facing.to_degrees() - 90.0).abs() < 0.01);
    }

    #[test]
    fn a_server_moved_creature_runs_and_turns() {
        let g = Gait::default();
        let mut m = Mover::new(0.0);
        let mut pos = Vec3::ZERO;
        let mut a = Animation::STAND;
        for _ in 0..30 {
            pos += Vec3::new(0.0, 5.4 / 30.0, 0.0);
            a = m.observe(&g, pos, 0.0, Some(true), (1.7, 5.4), 1.0 / 30.0);
        }
        assert_eq!(a.id, ids::RUN);
        assert!((a.rate - 1.0).abs() < 0.01);
        assert!((m.angle().to_degrees() - 90.0).abs() < 0.01);
        // Standing still it plays the pause.
        let a = m.observe(&g, pos, 0.0, None, (1.7, 5.4), 1.0 / 30.0);
        assert_eq!(a, Animation::STAND);
    }

    #[test]
    fn mover_handles_zero_run_dist_without_nan() {
        let g = Gait { walk_dist: 1.5, run_dist: 0.0, ..Gait::default() };
        let mut m = Mover::new(0.0);
        m.observe(&g, Vec3::ZERO, 0.0, Some(true), (1.5, 3.0), 1.0 / 30.0);
        let a = m.observe(&g, Vec3::new(0.1, 0.0, 0.0), 0.0, Some(true), (1.5, 3.0), 1.0 / 30.0);
        assert_eq!(a.id, ids::WALK);
        assert!(a.rate.is_finite() && a.rate > 0.0);
    }

    #[test]
    fn mover_ignores_teleport_jumps_and_clamps_dt_bursts() {
        let g = Gait::default();
        let mut m = Mover::new(0.0);
        m.look(&g, Vec3::ZERO, 0.0, None, (1.7, 5.4), 1.0 / 30.0);
        // 3 m single-frame jump (e.g. `a_pcmapjump` to WP_PC_WALK_MAP): rate stays clamped, not 100x.
        let jumped = m.look(&g, Vec3::new(3.0, 0.0, 0.0), 0.0, Some(false), (1.7, 5.4), 1.0 / 60.0);
        assert!(jumped.animation.rate <= 1.55, "rate={}", jumped.animation.rate);
        // 1 ms render-frame burst over a 0.05 m server step: clamped to 1.5x walk speed.
        let burst = m.look(&g, Vec3::new(3.05, 0.0, 0.0), 0.0, Some(false), (1.7, 5.4), 0.001);
        assert!(burst.moving);
        assert!(burst.animation.rate <= 1.55, "rate={}", burst.animation.rate);
    }
}
