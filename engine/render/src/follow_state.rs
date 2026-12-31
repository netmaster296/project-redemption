//! Floats: the game's x87 runs at 53-bit precision and stores to floats where it stores, so each
//! step here is a double operation rounded to `f32` at the game's store; a float the engine only
//! moves through the FPU (fld/fstp) goes through [`through_x87`]. The math helpers below are
//! the game's vector functions (each address named), shared with follow_collision.rs.

use tsl_world::crt::through_x87;
use tsl_world::object::{dot, normalize, quaternion, ydir, yaw};

use crate::head_turn::{fixed_order_mul, quaternion_yaw, yaw_pitch_roll};

pub type V3 = [f32; 3];
/// A quaternion (w, x, y, z), as the engine stores it.
pub type Q = [f32; 4];

pub(crate) fn d(x: f32) -> f64 {
    f64::from(x)
}

/// The degrees-to-radians double the camera multiplies by.
pub const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
pub const Z_AXIS: V3 = [0.0, 0.0, 1.0];
/// OBJECT_INVALID, the "no combat target".
pub const NO_TARGET: u32 = 0x7f00_0000;
pub const SWING_FLOOR: f32 = 2.5;
pub const SWING_CEILING: f32 = 7.5;
/// The combat target's offset to the side and the lateral distance under which the
/// camera lets it go.
pub const TARGET_OFFSET: f32 = 15.0;
pub const TARGET_RELEASE: f64 = 0.865_999_996_662_139_9;
/// How far beside, above and below the camera the four rays end.
pub const RAY_SPREAD: f32 = 0.35;
/// Frame-rate independent distance easing that matches `DISTANCE_EASE` (0.5) exactly at 30 Hz
/// (`dt = 1/30`) while remaining smooth at 60-240 Hz instead of twitching 2x-8x faster against walls.
pub fn distance_ease_for_dt(dt: f32) -> f64 {
    if dt <= 0.0 {
        return d(DISTANCE_EASE);
    }
    (1.0 - (1.0 - d(DISTANCE_EASE)).powf(d(dt) * 30.0)).clamp(0.0, 1.0)
}

/// The share of the distance's gap left each frame.
pub const DISTANCE_EASE: f32 = 0.5;
pub const UNSET: f32 = f32::MAX;

/// Vector::operator- as the engine calls it ((out, a, b)): a − b, each a float.
pub fn sub(a: V3, b: V3) -> V3 {
    [(d(a[0]) - d(b[0])) as f32, (d(a[1]) - d(b[1])) as f32, (d(a[2]) - d(b[2])) as f32]
}

pub fn add(a: V3, b: V3) -> V3 {
    [(d(b[0]) + d(a[0])) as f32, (d(b[1]) + d(a[1])) as f32, (d(b[2]) + d(a[2])) as f32]
}

pub fn scale(v: V3, s: f32) -> V3 {
    [(d(s) * d(v[0])) as f32, (d(s) * d(v[1])) as f32, (d(s) * d(v[2])) as f32]
}

pub fn magnitude(v: V3) -> f32 {
    let [x, y, z] = v.map(d);
    let sum = ((x * x + y * y) + z * z) as f32;
    d(sum).sqrt() as f32
}

/// Quaternion::zdir: where (w, x, y, z) turns the z axis, each a float.
pub fn zdir(q: Q) -> V3 {
    let [w, x, y, z] = q.map(d);
    [((y * w + z * x) * 2.0) as f32, ((z * y - x * w) * 2.0) as f32, (1.0 - (y * y + x * x) * 2.0) as f32]
}

pub fn z_cross(v: V3) -> V3 {
    let (z, v) = (Z_AXIS.map(d), v.map(d));
    [(v[2] * z[1] - v[1] * z[2]) as f32, (v[0] * z[2] - v[2] * z[0]) as f32, (v[1] * z[0] - v[0] * z[1]) as f32]
}

pub fn rotate(q: Q, v: V3) -> V3 {
    let [w, x, y, z] = q;
    if w == 1.0 || w == -1.0 {
        return v;
    }
    let p = |a: f32, b: f32| d((d(a) * d(b)) as f32);
    let (xx, yy, zz, xy, xz, xw, yz, yw, zw) = (p(x, x), p(y, y), p(z, z), p(x, y), p(x, z), p(x, w), p(y, z), p(y, w), p(z, w));
    let [vx, vy, vz] = v.map(d);
    let ox = (vx * (1.0 - (zz + yy) * 2.0) + vy * ((xy - zw) * 2.0)) + vz * ((yw + xz) * 2.0);
    let oy = (vx * ((zw + xy) * 2.0) + vy * (1.0 - (zz + xx) * 2.0)) + vz * ((yz - xw) * 2.0);
    let oz = (vx * ((xz - yw) * 2.0) + vy * ((xw + yz) * 2.0)) + vz * (1.0 - (yy + xx) * 2.0);
    [ox as f32, oy as f32, oz as f32]
}

/// The RK4 belongs to the drive and camera controllers (CSWPlayerControlCamRelative uses it too)
/// it is here as the follow camera's turn and tilt run it, every float step as the engine takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rk4 {
    /// : the input the last step ended at.
    pub last_input: V3,
    pub velocity: V3,
    pub position: V3,
    pub next_velocity: V3,
    pub next_position: V3,
    pub max: f32,
    pub accel: f32,
    /// : CSWRK4SplitAcceleration's deceleration (None for the plain kind).
    pub decel: Option<f32>,
}

impl Rk4 {
    /// CSWRK4Acceleration::CSWRK4Acceleration: all zero, max and accel 100.
    pub fn plain() -> Rk4 {
        Rk4 { last_input: [0.0; 3], velocity: [0.0; 3], position: [0.0; 3], next_velocity: [0.0; 3], next_position: [0.0; 3], max: 100.0, accel: 100.0, decel: None }
    }

    /// CSWRK4SplitAcceleration::CSWRK4SplitAcceleration: the plain one with a
    /// deceleration of 100.
    pub fn split() -> Rk4 {
        Rk4 { decel: Some(100.0), ..Rk4::plain() }
    }

    /// The force at velocity `v` under input `u` (virtual method: for the split kind, which
    /// takes the deceleration when u is exactly zero, else ): `u × a − v × (a / max)`
    /// the ratio a float, each product a float, the difference a float.
    fn force(&self, v: V3, u: V3) -> V3 {
        let a = match self.decel {
            Some(decel) if u[0] == 0.0 && u[1] == 0.0 && u[2] == 0.0 => decel,
            _ => self.accel,
        };
        let ratio = (d(a) / d(self.max)) as f32;
        sub(scale(u, a), scale(v, ratio))
    }

    pub fn update(&mut self, input: V3, dt: f32, flags: [bool; 4]) -> (V3, V3) {
        let [a, b, c, dd] = flags;
        if c {
            self.next_position = [0.0; 3];
        }
        if dd {
            self.next_velocity = [0.0; 3];
        }
        self.velocity = self.next_velocity;
        self.position = self.next_position;
        if a {
            self.position = [0.0; 3];
        }
        if b {
            self.velocity = [0.0; 3];
        }
        self.step(input, dt);
        (self.next_velocity, self.next_position)
    }

    /// ((&input, dt)): h = dt below 0.2, else 0.2 (a NaN too); the four
    /// stages with the input eased from the last one at the middle two ((u + last) × 0.5), each
    /// k = h × (force, velocity), the states s0 + k1/2, s0 + k2/2, s0 + k3; the end state
    /// (((s0 + k1/6) + k2/3) + k3/3) + k4/6 with 1/6 and 1/3 as floats, every
    /// vector operation rounding each component to a float.
    fn step(&mut self, u: V3, dt: f32) {
        let h = if d(dt) < 0.200_000_002_980_232_24 { dt } else { 0.2 };
        let mid = scale(add(u, self.last_input), 0.5);
        let (v0, p0) = (self.velocity, self.position);
        let k = |v: V3, w: V3, h: f32| (scale(self.force(v, w), h), scale(v, h));
        let k1 = k(v0, self.last_input, h);
        let s2 = (add(v0, scale(k1.0, 0.5)), add(p0, scale(k1.1, 0.5)));
        let k2 = k(s2.0, mid, h);
        let s3 = (add(v0, scale(k2.0, 0.5)), add(p0, scale(k2.1, 0.5)));
        let k3 = k(s3.0, mid, h);
        let s4 = (add(v0, k3.0), add(p0, k3.1));
        let k4 = k(s4.0, u, h);
        let over = |k: (V3, V3), s: f32| {
            let r = (1.0 / d(s)) as f32;
            (scale(k.0, r), scale(k.1, r))
        };
        let sum = |a: (V3, V3), b: (V3, V3)| (add(a.0, b.0), add(a.1, b.1));
        let end = sum(sum(sum(sum((v0, p0), over(k1, 6.0)), over(k2, 3.0)), over(k3, 3.0)), over(k4, 6.0));
        self.next_velocity = end.0;
        self.next_position = end.1;
        self.last_input = u;
    }
}

/// What the stick camera asks of the world, in the game's order. The parts are the camera's own
/// object, the followed part (the creature's camera
/// part) and the camera holder.
pub trait StickHost {
    /// CAurBehavior::Control: the dependencies' own updates (the followed part's
    /// dispatch table with dt); false once the camera object is gone or runs another behaviour.
    fn behavior_control(&mut self, dt: f32) -> bool;
    fn followed_position(&mut self) -> V3;
    fn followed_orientation(&mut self) -> Q;
    fn camera_position(&mut self) -> V3;
    fn camera_orientation(&mut self) -> Q;
    fn set_camera_position(&mut self, p: V3);
    fn set_camera_orientation(&mut self, q: Q);
    /// The camera object's dispatch table with 0: the followed part is gone.
    fn release_camera(&mut self);
    /// The camera holder's camera: its field of view and the setter.
    fn field_of_view(&mut self) -> f32;
    fn set_field_of_view(&mut self, degrees: f32);
    /// CClientOptions' GetCameraKeyboardDPS, Acceleration and Deceleration, as they return them.
    fn keyboard_camera(&mut self) -> [f32; 3];
    /// CClientOptions::GetMouseSenSetting.
    fn mouse_sensitivity(&mut self) -> f32;
    /// CClientOptions +8 (bit 1: the ini's Mouse Look, which inverts the right button's).
    fn options_flags(&mut self) -> u32;
    /// : the mouse look button held (ProcessInput sets it).
    fn mouse_look(&mut self) -> u32;
    /// CClientExoApp::GetInputClass.
    fn input_class(&mut self) -> i32;
    /// The in-game GUI's (CClientExoApp::GetInGameGui): a screen over the game.
    fn in_game_gui_busy(&mut self) -> u32;
    /// : aiming (the tilt's rate halves and mouse look holds).
    fn aiming(&mut self) -> bool;
    fn store_mouse_position(&mut self);
    fn restore_mouse_position(&mut self);
    fn hide_mouse(&mut self);
    fn show_mouse(&mut self);
    /// : the client object with this id, its position; None when there is none.
    fn object_position(&mut self, id: u32) -> Option<V3>;
    /// The server's keep-out: the camera
    /// kept out of the creatures between it and the eye; Some(where) when it answers true.
    fn keep_out(&mut self, eye: V3, camera: V3) -> Option<V3>;
    /// The scene's ray test from `from` to
    /// `to` with the CHitInfo of mask 0xbfffffff that ignores the followed part: the hit point.
    fn ray(&mut self, from: V3, to: V3) -> Option<V3>;
    fn style_rows(&mut self) -> Option<i32>;
    /// C2DA::GetFLOATEntry by column name: the float it stores (always).
    fn style_float(&mut self, row: i32, column: &str) -> f32;
}

/// the game's globals the stick camera reads and writes. Only the first nine are ever anything
/// but their start-up values in the shipped game (the debug camera, the raw and one-way turns
/// the debug distance, the pending style and yaw are never written by any code).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickGlobals {
    /// : camerastyle.2da's TILTUP, TILTDOWN and ROTATION
    /// as the last style read left them (30, 30, 90 at start-up; ProcessInput's debug keys too).
    pub tilt_up: f32,
    pub tilt_down: f32,
    pub rotation: f32,
    pub debug_camera: u32,
    pub debug_mode: u32,
    pub debug_pitch: f32,
    pub debug_yaw: f32,
    /// : the turn applied whole whatever its sign (not under mouse look).
    pub raw_turn: u32,
    pub one_way_turn: u32,
    /// : Control measures the camera's distance (and drops it).
    pub debug_distance: u32,
    pub pending_style: i32,
    /// : a yaw the turn takes once (below 0 none).
    pub pending_yaw: f32,
}

impl Default for StickGlobals {
    /// The values the engine starts with.
    fn default() -> StickGlobals {
        StickGlobals {
            tilt_up: 30.0,
            tilt_down: 30.0,
            rotation: 90.0,
            debug_camera: 0,
            debug_mode: 0,
            debug_pitch: 0.0,
            debug_yaw: 0.0,
            raw_turn: 0,
            one_way_turn: 0,
            debug_distance: 0,
            pending_style: -1,
            pending_yaw: -1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickCamera {
    /// set: the followed part is there.
    pub followed: bool,
    /// set: the combat camera's object (ClearCombatCamera clears it).
    pub combat: bool,
    pub f20: [u32; 2],
    /// : the commanded orientation (w, x, y, z).
    pub commanded: Q,
    pub p38: V3,
    pub last: V3,
    pub p50: V3,
    /// : camerastyle.2da's row (-1: none read).
    pub style_row: i32,
    /// : the first frame (the stick takes the followed part's orientation).
    pub first_frame: u32,
    /// : the stick snaps to the commanded yaw this frame (the turn sets it; framing clears it).
    pub snap: u32,
    pub f68: u32,
    /// : the eye height above the followed part.
    pub eye_height: f32,
    /// : never written.
    pub f70: u32,
    pub framing_spot: V3,
    /// : the combat target's id (NO_TARGET none).
    pub target: u32,
    /// : the distance follows the field of view ( × tan / tan(fov / 2)).
    pub fov_lock: u32,
    pub fov_distance: f32,
    pub fov_angle: f32,
    pub shake: [f32; 2],
    /// : -1 (nothing reads it).
    pub f98: f32,
    /// : the swing's rate; its ceiling (the turn sets 0, or 7.5 while framing).
    pub swing_rate: f32,
    pub swing_max: f32,
    pub fa4: u32,
    pub fa8: u32,
    /// : a target was framed once.
    pub framed: u32,
    /// : the mouse is hidden for mouse look.
    pub mouse_hidden: u32,
    /// : the yaw's CSWRK4SplitAcceleration (its max, accel, decel the keyboard numbers).
    pub yaw_rk4: Rk4,
    pub turn: f32,
    pub tilt_input: f32,
    /// : the tilt, degrees from level.
    pub tilt: f32,
    pub axis: f32,
    pub tilt_rk4: Rk4,
    pub tilt_rk4_input: f32,
    /// : never written.
    pub f15c: u32,
    /// : the tilt's rate under mouse look (100, 50 aiming); and TILTDOWN and
    /// TILTUP as the orientation copied them.
    pub tilt_rate: f32,
    pub tilt_down: f32,
    pub tilt_up: f32,
    pub distance: f32,
    pub speed: f32,
    pub f174: f32,
    pub pitch: f32,
    pub height: f32,
    pub f180: u32,
    pub f184: V3,
    pub tilt_speed: f32,
    pub f194: f32,
    /// Smoothed collision pull-in hold distance (`> 0.0` while recovering from a wall/doorway
    /// collision) preventing frame-to-frame doorway jamb oscillation at high refresh rates.
    collide_hold_dist: f32,
    /// Countdown (seconds) before releasing `collide_hold_dist` outward after a doorway/wall hit.
    collide_hold_timer: f32,
}

/// The saved camera: what the
/// restoring constructor builds the camera again from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedCamera {
    /// +0, +4: 1 and 0.
    pub kind: u32,
    pub f4: u32,
    /// set: the followed part (a SafePointer).
    pub followed: bool,
    pub style_row: i32,
    pub f14: u32,
    pub eye_height: f32,
    pub f1c: i32,
    pub tilt: f32,
}

/// The bytes of a fresh 0x198 block, as words.
pub const WORDS: usize = 0x198 / 4;

impl StickCamera {
    /// The fields as the block's words at their offsets (the base, and the
    /// two RK4s' vtables are 0 here: the host's).
    pub fn words(&self) -> [u32; WORDS] {
        let mut w = [0u32; WORDS];
        let f = |x: f32| x.to_bits();
        let mut put = |offset: usize, value: u32| w[offset / 4] = value;
        put(0x14, self.followed as u32);
        put(0x18, self.combat as u32);
        put(0x20, self.f20[0]);
        put(0x24, self.f20[1]);
        for i in 0..4 {
            put(0x28 + 4 * i, f(self.commanded[i]));
        }
        for i in 0..3 {
            put(0x38 + 4 * i, f(self.p38[i]));
            put(0x44 + 4 * i, f(self.last[i]));
            put(0x50 + 4 * i, f(self.p50[i]));
            put(0x74 + 4 * i, f(self.framing_spot[i]));
            put(0x184 + 4 * i, f(self.f184[i]));
        }
        put(0x5c, self.style_row as u32);
        put(0x60, self.first_frame);
        put(0x64, self.snap);
        put(0x68, self.f68);
        put(0x6c, f(self.eye_height));
        put(0x70, self.f70);
        put(0x80, self.target);
        put(0x84, self.fov_lock);
        put(0x88, f(self.fov_distance));
        put(0x8c, f(self.fov_angle));
        put(0x90, f(self.shake[0]));
        put(0x94, f(self.shake[1]));
        put(0x98, f(self.f98));
        put(0x9c, f(self.swing_rate));
        put(0xa0, f(self.swing_max));
        put(0xa4, self.fa4);
        put(0xa8, self.fa8);
        put(0xac, self.framed);
        put(0xb0, self.mouse_hidden);
        put_rk4(&mut w, 0xb4, &self.yaw_rk4);
        let mut put = |offset: usize, value: u32| w[offset / 4] = value;
        put(0x100, f(self.turn));
        put(0x104, f(self.tilt_input));
        put(0x108, f(self.tilt));
        put(0x10c, f(self.axis));
        put_rk4(&mut w, 0x110, &self.tilt_rk4);
        let mut put = |offset: usize, value: u32| w[offset / 4] = value;
        put(0x158, f(self.tilt_rk4_input));
        put(0x15c, self.f15c);
        put(0x160, f(self.tilt_rate));
        put(0x164, f(self.tilt_down));
        put(0x168, f(self.tilt_up));
        put(0x16c, f(self.distance));
        put(0x170, f(self.speed));
        put(0x174, f(self.f174));
        put(0x178, f(self.pitch));
        put(0x17c, f(self.height));
        put(0x180, self.f180);
        put(0x190, f(self.tilt_speed));
        put(0x194, f(self.f194));
        w
    }

    /// The fields from a block's words (the inverse of [`StickCamera::words`]; `followed` and
    /// `combat` from and being non-zero, the split kind's deceleration kept).
    pub fn from_words(w: &[u32; WORDS]) -> StickCamera {
        let at = |offset: usize| w[offset / 4];
        let f = |offset: usize| f32::from_bits(at(offset));
        let v3 = |offset: usize| [f(offset), f(offset + 4), f(offset + 8)];
        StickCamera {
            followed: at(0x14) != 0,
            combat: at(0x18) != 0,
            f20: [at(0x20), at(0x24)],
            commanded: [f(0x28), f(0x2c), f(0x30), f(0x34)],
            p38: v3(0x38),
            last: v3(0x44),
            p50: v3(0x50),
            style_row: at(0x5c) as i32,
            first_frame: at(0x60),
            snap: at(0x64),
            f68: at(0x68),
            eye_height: f(0x6c),
            f70: at(0x70),
            framing_spot: v3(0x74),
            target: at(0x80),
            fov_lock: at(0x84),
            fov_distance: f(0x88),
            fov_angle: f(0x8c),
            shake: [f(0x90), f(0x94)],
            f98: f(0x98),
            swing_rate: f(0x9c),
            swing_max: f(0xa0),
            fa4: at(0xa4),
            fa8: at(0xa8),
            framed: at(0xac),
            mouse_hidden: at(0xb0),
            yaw_rk4: Rk4 { decel: Some(f(0xb4 + 0x48)), ..rk4_from(w, 0xb4) },
            turn: f(0x100),
            tilt_input: f(0x104),
            tilt: f(0x108),
            axis: f(0x10c),
            tilt_rk4: rk4_from(w, 0x110),
            tilt_rk4_input: f(0x158),
            f15c: at(0x15c),
            tilt_rate: f(0x160),
            tilt_down: f(0x164),
            tilt_up: f(0x168),
            distance: f(0x16c),
            speed: f(0x170),
            f174: f(0x174),
            pitch: f(0x178),
            height: f(0x17c),
            f180: at(0x180),
            f184: v3(0x184),
            tilt_speed: f(0x190),
            f194: f(0x194),
            collide_hold_dist: 0.0,
            collide_hold_timer: 0.0,
        }
    }
}

fn put_rk4(w: &mut [u32; WORDS], at: usize, r: &Rk4) {
    let mut put = |offset: usize, value: f32| w[(at + offset) / 4] = value.to_bits();
    for i in 0..3 {
        put(0x04 + 4 * i, r.last_input[i]);
        put(0x10 + 4 * i, r.velocity[i]);
        put(0x1c + 4 * i, r.position[i]);
        put(0x28 + 4 * i, r.next_velocity[i]);
        put(0x34 + 4 * i, r.next_position[i]);
    }
    put(0x40, r.max);
    put(0x44, r.accel);
    if let Some(decel) = r.decel {
        put(0x48, decel);
    }
}

fn rk4_from(w: &[u32; WORDS], at: usize) -> Rk4 {
    let f = |offset: usize| f32::from_bits(w[(at + offset) / 4]);
    let v3 = |offset: usize| [f(offset), f(offset + 4), f(offset + 8)];
    Rk4 { last_input: v3(0x04), velocity: v3(0x10), position: v3(0x1c), next_velocity: v3(0x28), next_position: v3(0x34), max: f(0x40), accel: f(0x44), decel: None }
}

pub fn swing_rate(rate: f32, floor: f32, ceiling: f32, camera: V3, full: V3, dt: f32) -> f32 {
    let mut r = rate;
    let gap = sub(full, camera);
    let squared = d(dot(gap, gap));
    if squared > 1.0 {
        r = (d(dt) * 3.0 + d(r)) as f32;
    }
    if squared < 1.0 {
        r = (d(r) - d(dt) * 5.0) as f32;
    }
    let held = if d(floor) < d(r) { r } else { floor };
    if d(ceiling) > d(held) { held } else { ceiling }
}

/// turn from the stick's yaw to the commanded one (both wrapped into 0..360):
/// across 0 one way or the other, else `to − from`; within 0.0001° of ±180 it is 180; then into
/// −180..180.
pub fn yaw_gap(from: f32, to: f32) -> f32 {
    let (f, t) = (d(from), d(to));
    let mut gap = if f >= 270.0 && t <= 90.0 {
        ((360.0 - f) + t) as f32
    } else if f <= 90.0 && t >= 270.0 {
        (-((360.0 - t) + f)) as f32
    } else {
        (t - f) as f32
    };
    let g = d(gap);
    if (g > 179.999_893_188_476_56 && g < 180.000_106_811_523_44) || (g < -179.999_893_188_476_56 && g > -180.000_106_811_523_44) {
        gap = 180.0;
    }
    if d(gap) > 180.0 {
        gap = (d(gap) - 360.0) as f32;
    } else if d(gap) < -180.0 {
        gap = (d(gap) + 360.0) as f32;
    }
    gap
}

fn wrap(a: f32) -> f32 {
    if d(a) < 0.0 { (d(a) + 360.0) as f32 } else { a }
}

impl StickCamera {
    /// The fields as the two constructors first write them ( / up to their
    /// RK4s), over `fresh`, the allocation's words.
    fn base(fresh: &[u32; WORDS]) -> StickCamera {
        let mut c = StickCamera::from_words(fresh);
        c.followed = false;
        c.combat = false;
        c.commanded = [1.0, 0.0, 0.0, 0.0];
        c.p38 = [0.0; 3];
        c.last = [0.0; 3];
        c.p50 = [0.0; 3];
        c.framing_spot = [0.0; 3];
        c.yaw_rk4 = Rk4::split();
        c.tilt_rk4 = Rk4::plain();
        c.f184 = [0.0; 3];
        c
    }

    pub fn new_follow(fresh: &[u32; WORDS], module_style: i32, mouse_look: u32, host: &mut impl StickHost, g: &mut StickGlobals) -> StickCamera {
        let mut c = StickCamera::base(fresh);
        c.followed = true;
        c.style_row = -1;
        c.load_style(module_style, host, g);
        c.f180 = 0;
        c.f184 = [0.0; 3];
        c.f174 = 100.0;
        c.tilt_input = 0.0;
        c.tilt = through_x87(c.pitch);
        c.turn = 0.0;
        c.axis = 0.0;
        c.tilt_rk4_input = 0.0;
        let o = host.followed_orientation();
        let heading = yaw(normalize(zdir(o)));
        c.commanded = yaw_pitch_roll(heading, c.pitch, 0.0);
        host.set_camera_orientation(c.commanded);
        let p = c.start_spot(o, host);
        host.set_camera_position(p);
        c.p50 = p;
        c.last = p;
        c.p38 = p;
        c.first_frame = 1;
        c.snap = 0;
        c.last[0] = UNSET;
        c.fov_lock = 0;
        c.shake = [0.0; 2];
        c.target = NO_TARGET;
        c.fa4 = 0;
        c.f98 = -1.0;
        c.framed = 0;
        c.swing_rate = 0.0;
        c.tilt_speed = 0.0;
        c.f194 = 0.0;
        c.mouse_hidden = mouse_look;
        c
    }

    pub fn restored(fresh: &[u32; WORDS], saved: &SavedCamera, mouse_look: u32, host: &mut impl StickHost, g: &mut StickGlobals) -> StickCamera {
        let mut c = StickCamera::base(fresh);
        c.followed = saved.followed;
        c.f68 = saved.f14;
        c.eye_height = through_x87(saved.eye_height);
        c.style_row = -1;
        c.load_style(saved.style_row, host, g);
        c.tilt_rk4.max = 200.0;
        c.tilt_rk4.accel = 500.0;
        c.tilt_rk4_input = 0.0;
        c.f180 = 0;
        c.f184 = [0.0; 3];
        c.f174 = 100.0;
        c.tilt_input = 0.0;
        c.tilt = through_x87(saved.tilt);
        c.turn = 0.0;
        c.axis = 0.0;
        let o = host.followed_orientation();
        let heading = yaw(normalize(zdir(o)));
        c.commanded = yaw_pitch_roll(heading, c.pitch, 0.0);
        host.set_camera_orientation(o);
        let p = c.start_spot(o, host);
        c.p50 = p;
        c.last = p;
        c.p38 = p;
        c.first_frame = 1;
        c.snap = 1;
        c.shake = [0.0; 2];
        c.target = NO_TARGET;
        c.fa4 = 0;
        c.f98 = -1.0;
        c.framed = 0;
        c.swing_rate = 0.0;
        c.mouse_hidden = mouse_look;
        c
    }

    /// The constructors' and the set-up's start: the followed part's position 1.5 up, less its
    /// orientation's ydir.
    fn start_spot(&self, o: Q, host: &mut impl StickHost) -> V3 {
        let mut p = host.followed_position();
        p[2] = (d(p[2]) + 1.5) as f32;
        let back = ydir(o);
        [(d(p[0]) - d(back[0])) as f32, (d(p[1]) - d(back[1])) as f32, (d(p[2]) - d(back[2])) as f32]
    }

    pub fn load_style(&mut self, row: i32, host: &mut impl StickHost, g: &mut StickGlobals) {
        if self.style_row == row {
            return;
        }
        let Some(rows) = host.style_rows() else {
            self.style_row = -1;
            self.distance = 6.25;
            self.speed = 20.0;
            self.pitch = 80.0;
            self.height = 3.5;
            return;
        };
        if row > rows {
            return;
        }
        self.style_row = row;
        self.distance = host.style_float(row, "DISTANCE");
        self.speed = host.style_float(row, "SPEED");
        self.pitch = host.style_float(row, "PITCH");
        g.tilt_up = host.style_float(row, "TILTUP");
        g.tilt_down = host.style_float(row, "TILTDOWN");
        self.height = host.style_float(row, "HEIGHT");
        self.tilt_speed = host.style_float(row, "TILTSPEED");
        g.rotation = host.style_float(row, "ROTATION");
        let mut view = host.style_float(row, "VIEWANGLE");
        let [dps, accel, decel] = host.keyboard_camera();
        self.yaw_rk4.max = through_x87(dps);
        self.yaw_rk4.accel = through_x87(accel);
        self.yaw_rk4.decel = Some(through_x87(decel));
        if view == 0.0 {
            view = 55.0;
        }
        host.set_field_of_view(view);
        self.fov_distance = through_x87(self.distance);
        self.fov_angle = through_x87(view);
    }

    /// : the keyboard numbers into the yaw's RK4 each frame, and a pending
    /// style once.
    fn load_keyboard(&mut self, host: &mut impl StickHost, g: &mut StickGlobals) {
        let [dps, accel, decel] = host.keyboard_camera();
        self.yaw_rk4.max = through_x87(dps);
        self.yaw_rk4.accel = through_x87(accel);
        self.yaw_rk4.decel = Some(through_x87(decel));
        if g.pending_style != -1 {
            self.load_style(g.pending_style, host, g);
            g.pending_style = -1;
        }
    }

    /// - with set, the distance keeps the subject's size as the field of view changes:
    /// ` × tan / tan(fov / 2)`
    /// - the keyboard numbers; the base behaviour (0 if the camera object is gone:
    /// then 1); the debug camera instead when is set; without the followed part
    /// the camera object is released
    pub fn control(&mut self, dt: f32, host: &mut impl StickHost, g: &mut StickGlobals) -> u32 {
        if self.fov_lock != 0 {
            let half = ((d(self.fov_angle) * DEG_TO_RAD) / 2.0) as f32;
            let size = (d(self.fov_distance) * d(d(half).tan() as f32)) as f32;
            let fov = host.field_of_view();
            let now = ((d(fov) * DEG_TO_RAD) / 2.0) as f32;
            self.distance = (d(size) / d(d(now).tan() as f32)) as f32;
        }
        self.load_keyboard(host, g);
        if !host.behavior_control(dt) {
            return 1;
        }
        if g.debug_camera != 0 {
            return self.debug_control(dt, host, g);
        }
        if !self.followed {
            host.release_camera();
            return 1;
        }
        if d(self.last[0]) >= 3.402_823_466_385_288_6e38 {
            self.set_up(host);
        }
        self.commanded = self.turn(self.commanded, dt, host, g);
        let camera = host.camera_position();
        let feet = host.followed_position();
        let target = [feet[0], feet[1], (d(feet[2]) + d(self.eye_height)) as f32];
        let full = self.full_stick(target);
        let now = host.camera_position();
        self.swing_rate = swing_rate(self.swing_rate, SWING_FLOOR, self.swing_max, now, full, dt);
        let position = self.stick_end_eased(camera, target, dt, host, distance_ease_for_dt(dt));
        let pre_eye = [feet[0], feet[1], (d(feet[2]) + d(self.eye_height)) as f32];
        let pre_dist = magnitude(sub(position, pre_eye));
        let mut position = self.collide(position, host);
        let post_dist = magnitude(sub(position, pre_eye));
        if dt > 0.0 {
            if post_dist + 0.015 < pre_dist {
                // Active wall/doorway collision pull-in: latch immediately (zero wall clipping,
                // preserves exact vanilla wall-lift Z) and hold outward release briefly (120 ms)
                // to damp grazing doorway-corner ping-pong.
                self.collide_hold_dist = post_dist;
                self.collide_hold_timer = 0.12;
            } else if self.collide_hold_dist > 0.0 {
                // No active ray hit this frame: hold briefly across grazing doorway misses, then
                // smoothly expand outward at ~2.4 m/s instead of snapping 20-30 cm in one frame.
                let max_dist = if self.collide_hold_timer > 0.0 {
                    self.collide_hold_timer = (self.collide_hold_timer - dt).max(0.0);
                    self.collide_hold_dist
                } else {
                    self.collide_hold_dist = (self.collide_hold_dist + 2.4 * dt).min(self.distance);
                    if self.collide_hold_dist >= self.distance - 0.01 {
                        self.collide_hold_dist = 0.0;
                        self.distance
                    } else {
                        self.collide_hold_dist
                    }
                };
                if self.collide_hold_dist > 0.0 && post_dist > max_dist + 0.001 && post_dist > 1e-4 {
                    let dir = normalize(sub(position, pre_eye));
                    position = add(pre_eye, scale(dir, max_dist));
                }
            }
        }
        if g.debug_distance != 0 {
            // the engine measures the camera's distance from the target and drops it.
            for _ in 0..4 {
                host.camera_position();
            }
        }
        host.set_camera_position(position);
        let q = self.orientation(dt, host, g);
        host.set_camera_orientation(q);
        if self.first_frame != 0 {
            self.first_frame = 0;
        }
        1
    }

    fn set_up(&mut self, host: &mut impl StickHost) {
        let o = host.followed_orientation();
        let pitch = (d(self.pitch) + d(self.shake[0])) as f32;
        let heading = (d(yaw(normalize(zdir(o)))) + d(self.shake[0])) as f32;
        self.commanded = yaw_pitch_roll(heading, pitch, 0.0);
        host.set_camera_orientation(self.commanded);
        let p = self.start_spot(o, host);
        host.set_camera_position(p);
        self.p50 = p;
        self.last = p;
        self.p38 = p;
    }

    /// With no turn and no axis and a combat target that exists
    /// `q` frames it: YawPitchRoll(Yaw(target − feet) ∓ 15, 0, 0), the side from Z × ydir(q)
    /// against the unnormalized feet-to-target vector (below 0 the offset is −15), the target let
    /// go once that side is under 0.866 (as a float); the swing's ceiling 7.5, no snap
    /// set. Any turn or axis lets the target go.
    ///
    /// Mouse look is the right button, inverted by the ini's Mouse Look (options
    /// bit 1); it hides the mouse (the GUI manager keeps where it was) and showing it again puts
    /// it back; input class 2 shows it; a screen over the game shows it too. Without a turn or
    /// mouse look the rotate keys' axis goes through the yaw's RK4 (the displacement is the turn
    /// its sign which of the two products below applies); otherwise the RK4 is fed the turn over
    /// the mouse sensitivity (so it coasts after) and the axis is cleared.
    fn turn(&mut self, q: Q, dt: f32, host: &mut impl StickHost, g: &mut StickGlobals) -> Q {
        self.swing_max = 0.0;
        self.snap = 1;
        let _moved = sub(host.followed_position(), self.last);
        let sensitivity = host.mouse_sensitivity();
        let mut q = q;
        if self.turn == 0.0 && self.axis == 0.0 {
            if self.target != NO_TARGET
                && let Some(at) = host.object_position(self.target)
            {
                let toward = sub(at, host.followed_position());
                let left = z_cross(ydir(q));
                let mut offset = TARGET_OFFSET;
                let side = dot(left, toward);
                if d(side) < 0.0 {
                    offset = (-d(offset)) as f32;
                }
                if d(d(side).abs() as f32) < TARGET_RELEASE {
                    self.target = NO_TARGET;
                }
                let heading = (d(yaw(toward)) - d(offset)) as f32;
                q = yaw_pitch_roll(heading, 0.0, 0.0);
                self.swing_max = SWING_CEILING;
                self.snap = 0;
                self.framed = 1;
            }
        } else {
            self.target = NO_TARGET;
        }
        let mut look = host.mouse_look();
        if host.options_flags() >> 1 & 1 != 0 {
            look = (look == 0) as u32;
        }
        if look != 0 && self.mouse_hidden == 0 {
            host.store_mouse_position();
            self.mouse_hidden = look;
            host.hide_mouse();
        }
        if look == 0 && self.mouse_hidden != 0 {
            host.restore_mouse_position();
            self.mouse_hidden = look;
            host.show_mouse();
        }
        if host.input_class() == 2 {
            self.mouse_hidden = 0;
            host.show_mouse();
        }
        let (mut negative, mut positive) = (look, look);
        if look == 0 || host.in_game_gui_busy() != 0 {
            host.show_mouse();
        } else {
            host.hide_mouse();
        }
        // pow(1.0, 2.0): the mouse's acceleration, a float 1.
        let gain = 1.0f64.powf(2.0) as f32;
        let mut t = (d(self.turn) * d(gain)) as f32;
        if self.turn == 0.0 && look == 0 {
            t = through_x87(self.axis);
            let (_, displacement) = self.yaw_rk4.update([0.0, t, 0.0], dt, [true, false, false, false]);
            t = through_x87(displacement[1]);
            positive = (d(t) > 0.0) as u32;
            negative = (d(t) < 0.0) as u32;
        } else {
            let fed = (d(t) / d(sensitivity)) as f32;
            self.yaw_rk4.update([0.0, fed, 0.0], dt, [true, false, false, false]);
            self.axis = 0.0;
        }
        let whole = g.raw_turn != 0 && look == 0;
        if negative != 0 {
            let x = if whole {
                t
            } else if g.one_way_turn != 0 {
                if d(t) < 0.0 { 0.0 } else { t }
            } else if d(t) > 0.0 {
                0.0
            } else {
                t
            };
            q = fixed_order_mul(q, yaw_pitch_roll(-x, 0.0, 0.0));
        }
        if positive != 0 {
            let x = if whole {
                t
            } else if g.one_way_turn != 0 {
                if d(t) > 0.0 { 0.0 } else { t }
            } else if d(t) < 0.0 {
                0.0
            } else {
                t
            };
            q = fixed_order_mul(q, yaw_pitch_roll(-x, 0.0, 0.0));
        }
        self.turn = 0.0;
        self.last = host.followed_position();
        if d(g.pending_yaw) >= 0.0 {
            q = yaw_pitch_roll(g.pending_yaw, 0.0, 0.0);
            g.pending_yaw = -1.0;
        }
        q
    }

    pub fn full_stick(&self, target: V3) -> V3 {
        sub(target, rotate(self.commanded, scale([0.0, 1.0, 0.0], self.distance)))
    }

    pub fn stick_end(&mut self, camera: V3, target: V3, dt: f32, host: &mut impl StickHost) -> V3 {
        self.stick_end_eased(camera, target, dt, host, d(DISTANCE_EASE))
    }

    fn stick_end_eased(&mut self, camera: V3, target: V3, dt: f32, host: &mut impl StickHost, ease: f64) -> V3 {
        let mut v = sub(camera, target);
        v[2] = 0.0;
        let away = [-v[0], -v[1], -v[2]];
        let from = wrap(quaternion_yaw(quaternion(Z_AXIS, (d(yaw(away)) * DEG_TO_RAD) as f32)));
        let to = wrap(quaternion_yaw(self.commanded));
        let gap = yaw_gap(from, to);
        // Clamp `swing_rate * dt` to 1.0 so a frame-time spike never overshoots and oscillates past `to`.
        let swing = (d(self.swing_rate) * d(dt)).min(1.0);
        let mut step = (d(gap) * swing) as f32;
        if self.first_frame != 0 {
            self.first_frame = 0;
            self.commanded = host.followed_orientation();
            step = quaternion_yaw(self.commanded);
        }
        if d(step) > 360.0 {
            step = (d(step) - 360.0) as f32;
        }
        if d(step) < 0.0 {
            step = (d(step) + 360.0) as f32;
        }
        let stick = if self.snap != 0 {
            self.snap = 0;
            to
        } else {
            (d(step) + d(from)) as f32
        };
        let turned = quaternion(Z_AXIS, (d(stick) * DEG_TO_RAD) as f32);
        let mut length = (d(magnitude(v)) - d(self.distance)) as f32;
        length = (d(length) - d(length) * ease) as f32;
        length = (d(length) + d(self.distance)) as f32;
        let mut out = sub(target, rotate(turned, scale([0.0, 1.0, 0.0], length)));
        out[2] = (d(target[2]) + d(self.height)) as f32;
        out
    }

    fn orientation(&mut self, dt: f32, host: &mut impl StickHost, g: &StickGlobals) -> Q {
        let camera = host.camera_position();
        let feet = host.followed_position();
        let mut toward = sub(feet, camera);
        toward[2] = 0.0;
        let _pitch = crate::head_turn::quaternion_pitch(host.camera_orientation());
        self.tilt_up = through_x87(g.tilt_up);
        self.tilt_down = through_x87(g.tilt_down);
        self.tilt_rate = 100.0;
        let mut look = host.mouse_look();
        if host.options_flags() >> 1 & 1 != 0 {
            look = (look == 0) as u32;
        }
        if host.aiming() {
            self.tilt_rate = 50.0;
            look = 1;
        }
        let input = through_x87(self.tilt_input);
        if input == 0.0 || look == 0 {
            let (_, displacement) = self.tilt_rk4.update([0.0, through_x87(self.tilt_rk4_input), 0.0], dt, [true, false, false, false]);
            self.tilt = (d(self.tilt) + d(displacement[1])) as f32;
            self.tilt_rk4_input = 0.0;
        } else {
            self.tilt = ((d(self.tilt_rate) * d(dt)) * d(input) + d(self.tilt)) as f32;
            self.tilt_rk4.next_position = [0.0; 3];
            self.tilt_rk4.next_velocity = [0.0; 3];
            self.tilt_rk4.position = [0.0; 3];
            self.tilt_rk4.velocity = [0.0; 3];
        }
        self.tilt = if d(self.tilt) < -d(self.tilt_up) { through_x87(-self.tilt_up) } else { through_x87(self.tilt) };
        self.tilt = if d(self.tilt_down) < d(self.tilt) { through_x87(self.tilt_down) } else { through_x87(self.tilt) };
        let pitch = ((d(self.tilt) + 90.0) + d(self.shake[1])) as f32;
        let heading = (d(yaw(normalize(toward))) + d(self.shake[0])) as f32;
        yaw_pitch_roll(heading, pitch, 0.0)
    }

    fn debug_control(&mut self, dt: f32, host: &mut impl StickHost, g: &mut StickGlobals) -> u32 {
        if g.debug_mode == 0 {
            if self.turn != 0.0 {
                let p = add(host.camera_position(), scale(scale([1.0, 0.0, 0.0], dt), self.turn));
                host.set_camera_position(p);
            }
            if d(self.tilt_input) < 0.0 {
                let p = add(host.camera_position(), scale([0.0, -1.0, 0.0], dt));
                host.set_camera_position(p);
            }
            if d(self.tilt_input) > 0.0 {
                let p = add(host.camera_position(), scale([0.0, 1.0, 0.0], dt));
                host.set_camera_position(p);
            }
        }
        if g.debug_mode == 1 {
            if self.turn != 0.0 {
                g.debug_yaw = (d(self.turn) * 1.0 + d(g.debug_yaw)) as f32;
            }
            if d(self.tilt_input) < 0.0 {
                g.debug_pitch = (d(g.debug_pitch) + 0.100_000_001_490_116_12) as f32;
            }
            if d(self.tilt_input) > 0.0 {
                g.debug_pitch = (d(g.debug_pitch) - 0.100_000_001_490_116_12) as f32;
            }
            host.set_camera_orientation(yaw_pitch_roll(g.debug_yaw, g.debug_pitch, 0.0));
        }
        if g.debug_mode == 2 {
            if d(self.tilt_input) < 0.0 {
                let p = add(host.camera_position(), scale([0.0, 0.0, 1.0], dt));
                host.set_camera_position(p);
            }
            if d(self.tilt_input) > 0.0 {
                let p = add(host.camera_position(), scale([0.0, 0.0, -1.0], dt));
                host.set_camera_position(p);
            }
        }
        self.turn = 0.0;
        self.tilt_input = 0.0;
        0
    }

    pub fn message(&mut self, text: &[u8]) {
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        let word_end = text.iter().position(|&b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')).unwrap_or(text.len());
        let word = &text[..word_end];
        for (key, field) in [(&b"m_fDist"[..], 0), (b"m_fSpeed", 1), (b"m_fPresetPitch", 2), (b"m_fHeight", 3)] {
            if !word.eq_ignore_ascii_case(key) {
                continue;
            }
            let rest = text.get(key.len()..).unwrap_or(&[]);
            if let Some(value) = tsl_world::crt::scan_float(rest) {
                match field {
                    0 => self.distance = value,
                    1 => self.speed = value,
                    2 => self.pitch = value,
                    _ => self.height = value,
                }
            }
        }
    }

    /// CSWCameraOnAStick::SetCameraForScreenShot: for the save's thumbnail the camera
    /// looks along the flattened line to the followed part (when it isn't zero) at the style's
    /// PITCH: YawPitchRoll(Yaw(that line, normalized), PITCH, 0) to the camera object.
    pub fn screenshot(&self, host: &mut impl StickHost) {
        let camera = host.camera_position();
        let mut toward = sub(host.followed_position(), camera);
        toward[2] = 0.0;
        if d(dot(toward, toward)) > 0.0 {
            let heading = yaw(normalize(toward));
            host.set_camera_orientation(yaw_pitch_roll(heading, self.pitch, 0.0));
        }
    }

    pub fn clear_combat_camera(&mut self) {
        self.combat = false;
    }

    pub fn place(&mut self, position: V3, orientation: Q, host: &mut impl StickHost) {
        self.p38 = position;
        self.p50 = position;
        self.commanded = orientation;
        host.set_camera_position(position);
        host.set_camera_orientation(orientation);
    }

    pub fn save_settings(&self) -> SavedCamera {
        SavedCamera {
            kind: 1,
            f4: 0,
            followed: self.followed,
            style_row: self.style_row,
            f14: self.f68,
            eye_height: through_x87(self.eye_height),
            f1c: -1,
            tilt: through_x87(self.tilt),
        }
    }

    pub fn frame_target(&mut self, object: Option<(u32, V3)>, host: &mut impl StickHost) {
        let Some((id, at)) = object.filter(|_| self.followed) else { return };
        self.target = id;
        let away = scale(normalize(sub(host.followed_position(), at)), self.distance);
        self.framing_spot = away;
        let feet = host.followed_position();
        for (i, f) in feet.iter().enumerate() {
            self.framing_spot[i] = (d(self.framing_spot[i]) + d(*f)) as f32;
        }
        self.framing_spot[2] = ((d(self.eye_height) + d(self.height)) + d(self.framing_spot[2])) as f32;
    }
}
