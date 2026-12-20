//! What it calls that isn't here: SetPrecalculatedPosition (the walkmesh step: the
//! cli-app-creature-motion package's), ResetCameraToFollow, SetSWAnimationSpeed (two stores)
//! SetLean (the anim base's), the reputation and the drive-animation test: `ControlHost`'s methods.

use crate::head_turn::{fixed_order_mul, quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
use crate::motion::State6;
use crate::rk4::{Rk4Acceleration, add3, rk4_step, scale3, sub3};
use tsl_world::object::{normalize, quaternion, yaw};

/// The id no object has (OBJECT_INVALID).
pub const NO_OBJECT: u32 = 0x7f00_0000;
pub const BASE_VTABLE: u32 = 0x009a_47e4;
pub const VTABLE: u32 = 0x009a_4818;
/// The size the engine allocates (AttachPlayerGameObjectToArea: 0xcc).
pub const SIZE: usize = 0xcc;

/// The degrees-to-radians double Roll multiplies by.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// Yaw's radians-to-degrees double.
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;
const PI: f32 = std::f32::consts::PI;
/// The combat camera's turn toward the target, degrees a second.
pub const TARGET_TURN_RATE: f32 = 900.0;
pub const OVERRIDE_MAX_SPEED: f32 = 15.0;
pub const FIELD_34: f32 = 480.0;

/// CSWPlayerControl and CSWPlayerControlCamRelative, at the game's offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CamRelative {
    /// : the driven creature's client id (NO_OBJECT: none).
    pub object: u32,
    /// : the module's camera (a CAurCamera; 0: none). Control asks its virtual method.
    pub camera: u32,
    /// : enabled (SetEnabled): only an enabled control turns the creature.
    pub enabled: u32,
    pub up_down: f32,
    pub left_right: f32,
    pub walking: u32,
    /// : the facing the turn last gave (cleared when SetPrecalculatedPosition refuses).
    pub facing: [f32; 3],
    /// : zeroed by the constructor, read by nothing here.
    pub field_28: [f32; 3],
    /// : Init's 480.
    pub field_34: f32,
    pub min_turn: f32,
    pub max_turn: f32,
    /// : the turn's sign (1 or −1), written before each use.
    pub turn_sign: f32,
    /// : the state the step ends at, the state (velocity, then position)
    /// the input the last step took.
    pub next: State6,
    pub state: State6,
    pub last_input: [f32; 3],
    pub keys: Rk4Acceleration,
}

impl Default for CamRelative {
    /// Everything zero, no creature, no camera, the split acceleration as its constructor makes it.
    fn default() -> CamRelative {
        CamRelative {
            object: NO_OBJECT,
            camera: 0,
            enabled: 0,
            up_down: 0.0,
            left_right: 0.0,
            walking: 0,
            facing: [0.0; 3],
            field_28: [0.0; 3],
            field_34: 0.0,
            min_turn: 0.0,
            max_turn: 0.0,
            turn_sign: 0.0,
            next: [0.0; 6],
            state: [0.0; 6],
            last_input: [0.0; 3],
            keys: Rk4Acceleration::split(),
        }
    }
}

impl CamRelative {
    /// redemption control: the player's creature (any id) and a camera, enabled, Init's numbers.
    pub fn for_viewer(init: &InitNumbers) -> CamRelative {
        let mut c = CamRelative { object: 1, camera: 1, enabled: 1, ..CamRelative::default() };
        c.init(init);
        c
    }
}

/// What CSWPlayerControlCamRelative::Init reads: MaxTurnRate and MinTurnRate of the area's camera
/// style row of camerastyle.2da, as C2DA::GetFLOATEntry writes them
/// (it always writes: the cell, 0 for an empty one, the table's default for a missing row or
/// column), and the client options' keyboard camera numbers (GetCameraKeyboardDPS
/// Acceleration, Deceleration: the ini's, unless a global overrides each).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InitNumbers {
    pub max_turn: f32,
    pub min_turn: f32,
    pub dps: f32,
    pub acceleration: f32,
    pub deceleration: f32,
}

impl InitNumbers {
    /// The style row's numbers from camerastyle.2da read as the game's C2DA reads it.
    pub fn from_camerastyle(table: &tsl_world::c2da::C2da, row: i32, dps: f32, acceleration: f32, deceleration: f32) -> InitNumbers {
        InitNumbers { max_turn: table.float_entry(row, b"MaxTurnRate").0, min_turn: table.float_entry(row, b"MinTurnRate").0, dps, acceleration, deceleration }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DriveCreature {
    pub stealth: bool,
    pub stealth_run: bool,
    pub accel: f32,
    pub max_speed: f32,
    pub walk_speed: f32,
}

/// GetMaxSpeed's inputs: and the client options' (either gives 15), and the
/// creature (None: GetCreatureByGameObjectID found none).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DriveNumbers {
    pub override_a7ffe8: bool,
    pub option_90: bool,
    pub creature: Option<DriveCreature>,
}

/// CSWPlayerControlCamRelative::GetMaxSpeed: 15 with either override; 6 without the
/// creature; DriveAnimWalk while it sneaks without Stealth Run; else DriveMaxSpeed.
pub fn get_max_speed(n: &DriveNumbers) -> f32 {
    if n.override_a7ffe8 || n.option_90 {
        return OVERRIDE_MAX_SPEED;
    }
    match n.creature {
        None => 6.0,
        Some(c) if c.stealth && !c.stealth_run => c.walk_speed,
        Some(c) => c.max_speed,
    }
}

/// : the drive's acceleration: 25 without the creature
/// 15 while it sneaks without Stealth Run, else DRIVEACCL.
pub fn drive_accel(n: &DriveNumbers) -> f32 {
    match n.creature {
        None => 25.0,
        Some(c) if c.stealth && !c.stealth_run => 15.0,
        Some(c) => c.accel,
    }
}

pub fn drive_force(n: &DriveNumbers, velocity: [f32; 3], input: [f32; 3]) -> [f32; 3] {
    let mut a = drive_accel(n);
    let max = get_max_speed(n);
    if f64::from(max) <= f64::from(1.8f32) {
        a = (f64::from(max) / f64::from(1.8f32) * f64::from(a)) as f32;
    }
    let s = a / max;
    sub3(scale3(input, a), scale3(velocity, s))
}

pub fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [w, x, y, z] = q;
    if w == 1.0 || w == -1.0 {
        return v;
    }
    let p = |a: f32, b: f32| f64::from(a * b);
    let (xx, yy, zz, xy, xz, xw, yz, yw, zw) = (p(x, x), p(y, y), p(z, z), p(x, y), p(x, z), p(x, w), p(y, z), p(y, w), p(z, w));
    let [vx, vy, vz] = v.map(f64::from);
    let rx = (vx * (1.0 - (zz + yy) * 2.0) + vy * ((xy - zw) * 2.0)) + vz * ((yw + xz) * 2.0);
    let ry = (vx * ((zw + xy) * 2.0) + vy * (1.0 - (zz + xx) * 2.0)) + vz * ((yz - xw) * 2.0);
    let rz = (vx * ((xz - yw) * 2.0) + vy * ((xw + yz) * 2.0)) + vz * (1.0 - (yy + xx) * 2.0);
    [rx as f32, ry as f32, rz as f32]
}

/// Quaternion::zdir: where (w, x, y, z) turns the Z axis, each component a float.
pub fn zdir(q: [f32; 4]) -> [f32; 3] {
    let [w, x, y, z] = q.map(f64::from);
    [((y * w + z * x) * 2.0) as f32, ((z * y - x * w) * 2.0) as f32, (1.0 - (y * y + x * x) * 2.0) as f32]
}

/// : where (w, x, y, z) turns the X axis, each component a float.
fn xdir(q: [f32; 4]) -> [f32; 3] {
    let [w, x, y, z] = q.map(f64::from);
    [(1.0 - (z * z + y * y) * 2.0) as f32, ((z * w + y * x) * 2.0) as f32, ((z * x - y * w) * 2.0) as f32]
}

/// vector_magnitude: the squares summed on the stack as a float, its root a float.
pub fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    let sum = (z * z + (y * y + x * x)) as f32;
    f64::from(sum).sqrt() as f32
}

/// dotProd: `(a.x b.x + a.y b.y) + a.z b.z` on the stack, a float.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    ((a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]) as f32
}

/// : the quaternion turning +Z onto the normalized
/// direction `d`: the axis Z × d (each component `a × b − c × d` against the float (0, 0, 1)
/// a float), its magnitude held to −1..1, asin of it (a float; pi less it when d's z, as
/// `dz·1 + (dy·0 + dx·0)`, is negative); a zero axis is the turn about X by 0 (d's z above 0)
/// or pi. (Its two static vectors hold the last d and axis; nothing else reads them.)
pub fn quaternion_of_direction(v: [f32; 3]) -> [f32; 4] {
    let d = normalize(v);
    let (up_x, up_y, up_z) = (0.0f32, 0.0f32, 1.0f32);
    let m = |a: f32, b: f32| f64::from(a) * f64::from(b);
    let axis = [(m(d[2], up_y) - m(d[1], up_z)) as f32, (m(d[0], up_z) - m(d[2], up_x)) as f32, (m(d[1], up_x) - m(d[0], up_y)) as f32];
    // Held to -1..1.
    let s = magnitude(axis).clamp(-1.0, 1.0);
    if s == 0.0 {
        let angle = if d[2] > 0.0 { 0.0 } else { PI };
        return quaternion([1.0, 0.0, 0.0], angle);
    }
    let mut angle = f64::from(s).asin() as f32;
    let along = (m(d[2], up_z) + (m(d[1], up_y) + m(d[0], up_x))) as f32;
    if along < 0.0 {
        angle = (f64::from(PI) - f64::from(angle)) as f32;
    }
    quaternion(normalize(axis), angle)
}

/// Roll: the yaw undone (a turn about Z by
/// −Yaw ×, a float, multiplied on: the game's product), then the pitch (about X by
/// −Pitch), and atan2(−x, x') of where the result turns the X axis (a float) in degrees (a float).
pub fn roll(q: [f32; 4]) -> f32 {
    let undo = |angle: f32| (-f64::from(angle) * DEG_TO_RAD) as f32;
    let a = fixed_order_mul(q, quaternion([0.0, 0.0, 1.0], undo(quaternion_yaw(q))));
    let b = fixed_order_mul(a, quaternion([1.0, 0.0, 0.0], undo(quaternion_pitch(a))));
    let x = xdir(b);
    let up = -x[2];
    let radians = f64::from(up).atan2(f64::from(x[0])) as f32;
    (f64::from(radians) * RAD_TO_DEG) as f32
}

/// The engine's Yaw of a vector, as a float.
pub fn vector_yaw(v: [f32; 3]) -> f32 {
    yaw(v)
}

/// The target creature the combat camera's turn looks at (mode 6): the server's object for the
/// client's last target, its id (+4) and position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatTarget {
    pub id: u32,
    pub position: [f32; 3],
}

/// What Control reaches outside the object, in the order it does. The creature is the client
/// creature (CSWCCreature) of `object`; "server" is its server creature (CSWSCreature).
pub trait ControlHost {
    /// +8: the server app.
    fn server_app(&mut self) -> bool;
    /// CClientExoApp::GetCreatureByGameObjectID(id), then CSWCCreature::GetServerCreature on it:
    /// whether each was found.
    fn creature(&mut self, id: u32) -> bool;
    fn server_creature(&mut self) -> bool;
    /// CSWSCreature::GetDead.
    fn dead(&mut self) -> bool;
    /// CSWSCreature, and GetCurrentHitPoints(0) as a short.
    fn server_11ac(&mut self) -> bool;
    fn current_hit_points(&mut self) -> i16;
    /// CClientOptions (the camera mode: 3 follow, 5 free look, 6 combat).
    fn camera_mode(&mut self) -> u8;
    /// The creature's (the free look's yaw input) and its clearing.
    fn free_look_turn(&mut self) -> f32;
    fn clear_free_look_turn(&mut self);
    /// The creature's facing and CSWCObject::SetOrientation (virtual method:
    /// becomes the normalized vector, the anim base turned).
    fn orientation(&mut self) -> [f32; 3];
    fn set_orientation(&mut self, v: [f32; 3]);
    /// CSWSObject::SetOrientation on the server creature.
    fn set_server_orientation(&mut self, v: [f32; 3]);
    /// The camera's virtual method.
    fn camera_orientation(&mut self) -> [f32; 4];
    /// The creature's (the turn this frame, degrees, signed).
    fn set_turn(&mut self, turn: f32);
    /// The creature's (SetSWAnimationSpeed's speed, last frame's).
    fn animation_speed(&mut self) -> f32;
    /// The server creature's.
    fn server_flags(&mut self) -> u16;
    /// The creature's.
    fn set_orientation_1cc(&mut self, v: [f32; 3]);
    /// GetMaxSpeed's and numbers.
    fn drive_numbers(&mut self) -> DriveNumbers;
    /// The creature's position.
    fn position(&mut self) -> [f32; 3];
    /// CSWCCreature::SetPrecalculatedPosition: the step to `target` on the walkmesh
    /// whether it took it.
    fn set_precalculated_position(&mut self, target: [f32; 3]) -> bool;
    /// CSWCCreature::ResetCameraToFollow.
    fn reset_camera_to_follow(&mut self);
    /// The combat camera's turn: CClientExoApp::GetLastTarget, ClientToServerObjectId and
    /// CServerExoApp::GetCreatureByGameObjectID (None: no creature), the server creature's
    /// GetReputation(id, 0), CSWCCreature::IsDriveAnimationBlocked, and the server creature's
    /// position and orientation.
    fn combat_target(&mut self) -> Option<CombatTarget>;
    fn reputation(&mut self, id: u32) -> i32;
    fn drive_animation_blocked(&mut self) -> bool;
    fn server_position(&mut self) -> [f32; 3];
    fn server_orientation(&mut self) -> [f32; 3];
    fn set_animation_speed(&mut self, speed: f32, rate: f32);
    /// GetProperty0x68 (the anim base) and its virtual method, CSWCAnimBase::SetLean.
    fn set_lean(&mut self, lean: f32);
}

/// What the base class's creature switch asks: CClientExoApp::GetCreatureByGameObjectID and
/// CSWCCreature::SwitchMode on it.
pub trait SwitchHost {
    fn creature(&mut self, id: u32) -> bool;
    fn switch_mode(&mut self, id: u32, mode: u32);
}

impl CamRelative {
    pub fn new(host: &mut impl SwitchHost, object: u32, camera: u32, init: &InitNumbers, dirty: CamRelative) -> CamRelative {
        let mut c = CamRelative {
            object: NO_OBJECT,
            camera: 0,
            enabled: 0,
            facing: [0.0; 3],
            field_28: [0.0; 3],
            next: [0.0; 6],
            state: [0.0; 6],
            last_input: [0.0; 3],
            keys: Rk4Acceleration::split(),
            ..dirty
        };
        c.set_creature(host, object);
        c.set_camera(camera);
        c.init(init);
        c
    }

    pub fn init(&mut self, n: &InitNumbers) {
        self.field_34 = FIELD_34;
        self.max_turn = n.max_turn;
        self.min_turn = n.min_turn;
        self.facing = [0.0; 3];
        self.keys.max = n.dps;
        self.keys.accel = n.acceleration;
        self.keys.decel = Some(n.deceleration);
    }

    /// (the creature): the old creature (when found) back to SwitchMode(0), the new
    /// id stored, and the new one (found, the control enabled) to SwitchMode(1).
    pub fn set_creature(&mut self, host: &mut impl SwitchHost, object: u32) {
        if self.object != NO_OBJECT && host.creature(self.object) {
            host.switch_mode(self.object, 0);
        }
        self.object = object;
        if self.object != NO_OBJECT && self.enabled != 0 && host.creature(self.object) {
            host.switch_mode(self.object, 1);
        }
    }

    /// : the camera.
    pub fn set_camera(&mut self, camera: u32) {
        self.camera = camera;
    }

    /// : no creature, no camera, disabled (nothing switched).
    pub fn clear(&mut self) {
        self.object = NO_OBJECT;
        self.camera = 0;
        self.enabled = 0;
    }

    pub fn set_enabled(&mut self, host: &mut impl SwitchHost, enabled: u32) {
        self.enabled = enabled;
        if self.object != NO_OBJECT && host.creature(self.object) {
            host.switch_mode(self.object, if self.enabled != 0 { 1 } else { 0 });
        }
    }

    pub fn set_up_down(&mut self, v: f32) {
        self.up_down = v;
    }
    pub fn get_up_down(&self) -> f32 {
        self.up_down
    }
    pub fn set_left_right(&mut self, v: f32) {
        self.left_right = v;
    }
    pub fn get_left_right(&self) -> f32 {
        self.left_right
    }
    pub fn set_player_walking(&mut self, v: u32) {
        self.walking = v;
    }

    /// GetCurSpeed: the larger of the velocity's |x| and |y| (each fabs a float; |y|
    /// when they tie).
    pub fn get_cur_speed(&self) -> f32 {
        let (x, y) = (self.state[0].abs(), self.state[1].abs());
        if x <= y { y } else { x }
    }

    pub fn reset_drive_acceleration(&mut self) {
        self.state = [0.0; 6];
        self.next = [0.0; 6];
        self.last_input = [0.0; 3];
        self.facing = [0.0; 3];
    }

    /// CSWPlayerControlCamRelative::Control: one frame of `dt` seconds. Returns 1
    /// when it ran, 0 when it couldn't.
    pub fn control(&mut self, host: &mut impl ControlHost, dt: f32) -> u32 {
        let dt = if dt > 1.0 { 1.0 } else { dt };
        if self.object == NO_OBJECT || self.camera == 0 {
            return 0;
        }
        if !host.server_app() {
            return 0;
        }
        let creature = host.creature(self.object);
        let server = host.server_creature();
        if !server || !creature {
            return 0;
        }
        if host.dead() {
            return 0;
        }
        if host.server_11ac() && host.current_hit_points() <= 0 {
            return 0;
        }
        if host.camera_mode() == 5 {
            self.free_look(host, dt);
        }
        // The input, in the camera's frame.
        let mut u = [-self.left_right, self.up_down, 0.0];
        if u[0] != 0.0 && u[1] != 0.0 {
            u = normalize(u);
        }
        if self.walking != 0 {
            u = scale3(u, 0.5);
        }
        let mut look = zdir(host.camera_orientation());
        look[2] = 0.0;
        if look[0] != 0.0 && look[1] != 0.0 {
            look = normalize(look);
        }
        let camera = yaw_pitch_roll(vector_yaw(look), 0.0, 0.0);
        let still = u[0] == 0.0 && u[1] == 0.0 && u[2] == 0.0;
        host.set_turn(0.0);
        if self.enabled != 0 && !still {
            self.turn(host, camera, u, dt);
        }
        // The stop, else the step.
        let mut moved = true;
        let mut speed = 0.0f32;
        if still && (self.state[0] != 0.0 || self.state[1] != 0.0) && self.state[0].abs() < 0.25 && self.state[1].abs() < 0.25 {
            self.state[0..3].fill(0.0);
            self.next = self.state;
            moved = false;
        }
        if moved {
            if u[0] == 0.0 && u[1] != 0.0 {
                self.state[0] = 0.0;
            }
            if u[1] == 0.0 && u[0] != 0.0 {
                self.state[1] = 0.0;
            }
            let numbers = host.drive_numbers();
            self.next = rk4_step(self.state, self.last_input, u, dt, |v, input| drive_force(&numbers, v, input));
            self.last_input = u;
            let mut d = sub3([self.next[3], self.next[4], self.next[5]], [self.state[3], self.state[4], self.state[5]]);
            let mut threshold = 0.033f32 * 0.033f32;
            if get_max_speed(&numbers) < 5000.0 {
                threshold = 0.0;
            }
            if threshold < dot(d, d) {
                let facing = host.orientation();
                host.set_orientation(normalize([facing[0], facing[1], 0.0]));
                let along = magnitude(d);
                d = scale3(host.orientation(), along);
                let from = host.position();
                let target = add3(from, d);
                speed = magnitude([self.next[0], self.next[1], self.next[2]]);
                if speed.is_finite() && speed > 1.0 {
                    if !host.set_precalculated_position(target) {
                        self.facing = [0.0; 3];
                    }
                    host.reset_camera_to_follow();
                } else {
                    speed = 0.0;
                }
            } else if host.camera_mode() == 6 {
                self.face_target(host, dt);
            }
            self.state = self.next;
        }
        host.set_animation_speed(speed, 0.0);
        host.set_lean(0.0);
        1
    }

    /// Step 2: the free look's turn of the creature by the yaw keys' acceleration.
    fn free_look(&mut self, host: &mut impl ControlHost, dt: f32) {
        let input = host.free_look_turn();
        let step = self.keys.update([0.0, input, 0.0], dt, true, false, false, false);
        let delta = step[4];
        host.clear_free_look_turn();
        let q = quaternion_of_direction(host.orientation());
        let r = roll(q);
        let p = quaternion_pitch(q);
        let y = (f64::from(quaternion_yaw(q)) + f64::from(delta)) as f32;
        let turned = yaw_pitch_roll(y, p, r);
        host.set_orientation(zdir(turned));
        host.set_server_orientation(zdir(turned));
    }

    /// Step 4: the turn toward the input's way. (The negated compares are the game's: a NaN
    /// turns nothing.)
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn turn(&mut self, host: &mut impl ControlHost, camera: [f32; 4], u: [f32; 3], dt: f32) {
        let world = rotate(camera, u);
        // quaternion of `world` is computed and never read.
        let wanted = vector_yaw(world);
        let current = vector_yaw(host.orientation());
        let wrap = |a: f32| if a < 0.0 { (f64::from(a) + 360.0) as f32 } else { a };
        let (current, wanted) = (wrap(current), wrap(wanted));
        let mut gap;
        if current < wanted {
            gap = wanted - current;
            self.turn_sign = if gap <= 180.0 { 1.0 } else { -1.0 };
        } else {
            gap = current - wanted;
            self.turn_sign = if gap <= 180.0 { -1.0 } else { 1.0 };
        }
        if gap > 180.0 {
            gap = 360.0 - gap;
        }
        host.set_turn(self.turn_sign * gap);
        if !(gap.abs() > 0.1) || !(host.animation_speed().abs() > 0.1) {
            return;
        }
        let slowness = (1.0 - f64::from(magnitude([self.state[0], self.state[1], self.state[2]])) / f64::from(get_max_speed(&host.drive_numbers()))) as f32;
        let rate = ((f64::from(self.max_turn) - f64::from(self.min_turn)) * f64::from(slowness) + f64::from(self.min_turn)) as f32;
        let mut step = (f64::from(dt) * f64::from(rate) * f64::from(self.turn_sign)) as f32;
        if gap < step {
            step = gap;
        } else if step < -gap {
            step = -gap;
        }
        let turned = normalize(rotate(yaw_pitch_roll(step, 0.0, 0.0), host.orientation()));
        if host.server_flags() & 2 != 0 {
            host.set_orientation(turned);
            host.set_orientation_1cc(normalize(turned));
        }
        self.facing = turned;
    }

    /// Step 6's other branch: the combat camera's turn toward the last target.
    fn face_target(&mut self, host: &mut impl ControlHost, dt: f32) {
        let Some(target) = host.combat_target() else { return };
        if host.reputation(target.id) > 10 {
            return;
        }
        if host.drive_animation_blocked() {
            return;
        }
        let to = sub3(target.position, host.server_position());
        let orientation = host.server_orientation();
        let mut gap = vector_yaw(to) - vector_yaw(orientation);
        if gap > 180.0 {
            gap = (f64::from(gap) - 360.0) as f32;
        }
        if gap < -180.0 {
            gap = (f64::from(gap) + 360.0) as f32;
        }
        let limit = f64::from(TARGET_TURN_RATE) * f64::from(dt);
        if gap < 0.0 {
            if f64::from(gap) < -limit {
                gap = (-limit) as f32;
            }
        } else if f64::from(gap) > limit {
            gap = limit as f32;
        }
        let turned = rotate(yaw_pitch_roll(gap, 0.0, 0.0), orientation);
        host.set_server_orientation(turned);
        host.set_orientation(turned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that records what Control does to a creature on flat ground.
    #[derive(Default)]
    struct Flat {
        mode: u8,
        facing: [f32; 3],
        position: [f32; 3],
        speed: f32,
        turn: f32,
        flags: u16,
        moves: Vec<[f32; 3]>,
        refuse: bool,
        numbers: DriveNumbers,
        camera: [f32; 4],
    }

    impl ControlHost for Flat {
        fn server_app(&mut self) -> bool {
            true
        }
        fn creature(&mut self, _id: u32) -> bool {
            true
        }
        fn server_creature(&mut self) -> bool {
            true
        }
        fn dead(&mut self) -> bool {
            false
        }
        fn server_11ac(&mut self) -> bool {
            false
        }
        fn current_hit_points(&mut self) -> i16 {
            1
        }
        fn camera_mode(&mut self) -> u8 {
            self.mode
        }
        fn free_look_turn(&mut self) -> f32 {
            0.0
        }
        fn clear_free_look_turn(&mut self) {}
        fn orientation(&mut self) -> [f32; 3] {
            self.facing
        }
        fn set_orientation(&mut self, v: [f32; 3]) {
            self.facing = normalize(v);
        }
        fn set_server_orientation(&mut self, _v: [f32; 3]) {}
        fn camera_orientation(&mut self) -> [f32; 4] {
            self.camera
        }
        fn set_turn(&mut self, turn: f32) {
            self.turn = turn;
        }
        fn animation_speed(&mut self) -> f32 {
            self.speed
        }
        fn server_flags(&mut self) -> u16 {
            self.flags
        }
        fn set_orientation_1cc(&mut self, _v: [f32; 3]) {}
        fn drive_numbers(&mut self) -> DriveNumbers {
            self.numbers
        }
        fn position(&mut self) -> [f32; 3] {
            self.position
        }
        fn set_precalculated_position(&mut self, target: [f32; 3]) -> bool {
            self.moves.push(target);
            if !self.refuse {
                self.position = target;
            }
            !self.refuse
        }
        fn reset_camera_to_follow(&mut self) {}
        fn combat_target(&mut self) -> Option<CombatTarget> {
            None
        }
        fn reputation(&mut self, _id: u32) -> i32 {
            0
        }
        fn drive_animation_blocked(&mut self) -> bool {
            false
        }
        fn server_position(&mut self) -> [f32; 3] {
            self.position
        }
        fn server_orientation(&mut self) -> [f32; 3] {
            self.facing
        }
        fn set_animation_speed(&mut self, speed: f32, _rate: f32) {
            self.speed = speed;
        }
        fn set_lean(&mut self, _lean: f32) {}
    }

    fn numbers() -> DriveNumbers {
        DriveNumbers { creature: Some(DriveCreature { accel: 50.0, max_speed: 5.4, walk_speed: 1.7, ..Default::default() }), ..Default::default() }
    }

    fn control() -> CamRelative {
        CamRelative {
            object: 1,
            camera: 1,
            enabled: 1,
            up_down: 0.0,
            left_right: 0.0,
            walking: 0,
            facing: [0.0; 3],
            field_28: [0.0; 3],
            field_34: FIELD_34,
            min_turn: 150.0,
            max_turn: 1500.0,
            turn_sign: 1.0,
            next: [0.0; 6],
            state: [0.0; 6],
            last_input: [0.0; 3],
            keys: Rk4Acceleration::split(),
        }
    }

    #[test]
    fn the_top_speed_and_acceleration_by_case() {
        let mut n = numbers();
        assert_eq!((get_max_speed(&n), drive_accel(&n)), (5.4, 50.0));
        n.creature.as_mut().unwrap().stealth = true;
        assert_eq!((get_max_speed(&n), drive_accel(&n)), (1.7, 15.0));
        n.creature.as_mut().unwrap().stealth_run = true;
        assert_eq!((get_max_speed(&n), drive_accel(&n)), (5.4, 50.0));
        n.option_90 = true;
        assert_eq!(get_max_speed(&n), 15.0);
        let none = DriveNumbers::default();
        assert_eq!((get_max_speed(&none), drive_accel(&none)), (6.0, 25.0));
        // Slow creatures get a proportionally smaller acceleration: at max 0.9, a = 25 × 0.9 / 1.8.
        let slow = DriveNumbers { creature: Some(DriveCreature { accel: 25.0, max_speed: 0.9, ..Default::default() }), ..Default::default() };
        let a = (0.9f64 / f64::from(1.8f32) * 25.0) as f32;
        assert_eq!(drive_force(&slow, [0.0; 3], [1.0, 0.0, 0.0]), [a * 1.0, 0.0, 0.0]);
    }

    /// The quaternion of +Z onto a direction and back, and Roll of a
    /// pure yaw (0): the free look's round trip leaves a flat facing flat.
    #[test]
    fn the_free_looks_round_trip_keeps_the_facing() {
        let d = [0.6f32, 0.8, 0.0];
        let q = quaternion_of_direction(d);
        let z = zdir(q);
        assert!((z[0] - 0.6).abs() < 1e-6 && (z[1] - 0.8).abs() < 1e-6 && z[2].abs() < 1e-6, "{z:?}");
        assert!(roll(yaw_pitch_roll(30.0, 0.0, 0.0)).abs() < 1e-4);
        // Straight up and straight down: the turn about X by 0 or pi.
        assert_eq!(quaternion_of_direction([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0, 0.0]);
        assert!(quaternion_of_direction([0.0, 0.0, -1.0])[1] > 0.99);
    }

    /// The rotation's shortcut: an identity quaternion (w = 1) leaves the vector untouched.
    #[test]
    fn rotate_keeps_the_vector_for_w_one() {
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [0.1, 0.2, 0.3]), [0.1, 0.2, 0.3]);
        let q = yaw_pitch_roll(90.0, 0.0, 0.0);
        let r = rotate(q, [0.0, 1.0, 0.0]);
        assert!((r[0] + 1.0).abs() < 1e-6 && r[1].abs() < 1e-6, "{r:?}");
    }

    /// The drive end to end on flat ground, the camera's Z axis along +Y (yaw 0): forward runs
    /// the creature up to DRIVEMAXSPEED along +Y, letting go stops it within a few frames.
    #[test]
    fn forward_drives_along_the_cameras_axis_and_stops() {
        let mut h = Flat { numbers: numbers(), facing: [0.0, 1.0, 0.0], camera: quaternion([1.0, 0.0, 0.0], -std::f32::consts::FRAC_PI_2), ..Default::default() };
        let look = zdir(h.camera);
        assert!((look[1] - 1.0).abs() < 1e-6, "{look:?}");
        let mut c = control();
        c.up_down = 1.0;
        for _ in 0..30 {
            assert_eq!(c.control(&mut h, 1.0 / 30.0), 1);
        }
        assert!((h.speed - 5.4).abs() < 0.05, "{}", h.speed);
        assert!(h.position[1] > 4.0 && h.position[0].abs() < 1e-4, "{:?}", h.position);
        // Walking halves the input.
        c.walking = 1;
        for _ in 0..60 {
            c.control(&mut h, 1.0 / 30.0);
        }
        assert!((h.speed - 2.7).abs() < 0.05, "{}", h.speed);
        c.up_down = 0.0;
        for _ in 0..30 {
            c.control(&mut h, 1.0 / 30.0);
        }
        assert_eq!(h.speed, 0.0);
        assert_eq!(c.state[0..3], [0.0; 3]);
    }

    /// A paused client: its MainLoop hands ProcessInput, and so Control, the paused world timer's snapshot difference
    /// which is 0. A held key then moves
    /// nothing and calls no SetPrecalculatedPosition, standing or at a full run (the co-op guest under a host's pause).
    #[test]
    fn no_time_moves_nothing_whatever_the_keys() {
        let mut h = Flat { numbers: numbers(), facing: [0.0, 1.0, 0.0], camera: quaternion([1.0, 0.0, 0.0], -std::f32::consts::FRAC_PI_2), flags: 2, ..Default::default() };
        let mut c = control();
        c.up_down = 1.0;
        c.left_right = -1.0;
        for _ in 0..60 {
            assert_eq!(c.control(&mut h, 0.0), 1);
        }
        assert!(h.moves.is_empty(), "{:?}", h.moves);
        assert_eq!((h.position, h.facing), ([0.0; 3], [0.0, 1.0, 0.0]));
        // At a full run, then the timer stops: not one more step.
        c.left_right = 0.0;
        for _ in 0..30 {
            c.control(&mut h, 1.0 / 30.0);
        }
        let (moves, position, facing) = (h.moves.len(), h.position, h.facing);
        assert!(moves > 0 && h.speed > 5.0, "{moves} {}", h.speed);
        c.left_right = -1.0;
        for _ in 0..60 {
            c.control(&mut h, 0.0);
        }
        assert_eq!((h.moves.len(), h.position, h.facing), (moves, position, facing));
    }

    /// The turn: strafing right with the creature facing +Y turns it toward +X at the camera
    /// style's rates, only while it moves (the animation speed above 0.1).
    #[test]
    fn the_creature_turns_toward_the_input_while_it_moves() {
        let mut h = Flat { numbers: numbers(), facing: [0.0, 1.0, 0.0], camera: quaternion([1.0, 0.0, 0.0], -std::f32::consts::FRAC_PI_2), flags: 2, ..Default::default() };
        let mut c = control();
        c.left_right = -1.0;
        // Standing (speed 0): the turn is measured but not taken.
        c.control(&mut h, 1.0 / 30.0);
        assert!((h.turn.abs() - 90.0).abs() < 1e-3, "{}", h.turn);
        assert_eq!(h.facing, [0.0, 1.0, 0.0]);
        for _ in 0..60 {
            c.control(&mut h, 1.0 / 30.0);
        }
        assert!(h.facing[0] > 0.99, "{:?}", h.facing);
        assert_eq!(c.facing, h.facing);
    }

    /// A refused step (SetPrecalculatedPosition false) clears and leaves the creature.
    #[test]
    fn a_refused_step_clears_the_facing() {
        let mut h = Flat { numbers: numbers(), facing: [0.0, 1.0, 0.0], camera: quaternion([1.0, 0.0, 0.0], -std::f32::consts::FRAC_PI_2), refuse: true, ..Default::default() };
        let mut c = control();
        c.up_down = 1.0;
        c.facing = [0.5, 0.5, 0.0];
        for _ in 0..10 {
            c.control(&mut h, 1.0 / 30.0);
        }
        assert!(!h.moves.is_empty());
        assert_eq!(h.position, [0.0; 3]);
        assert_eq!(c.facing, [0.0; 3]);
    }

    /// No creature id, or no camera: nothing at all.
    #[test]
    fn nothing_runs_without_a_creature_or_camera() {
        let mut h = Flat { numbers: numbers(), ..Default::default() };
        let mut c = control();
        c.object = NO_OBJECT;
        c.up_down = 1.0;
        assert_eq!(c.control(&mut h, 0.1), 0);
        c.object = 1;
        c.camera = 0;
        assert_eq!(c.control(&mut h, 0.1), 0);
        assert!(h.moves.is_empty());
    }

    #[test]
    fn reset_and_current_speed() {
        let mut c = control();
        c.state = [-3.0, 2.0, 9.0, 1.0, 1.0, 1.0];
        assert_eq!(c.get_cur_speed(), 3.0);
        c.state[1] = -3.0;
        assert_eq!(c.get_cur_speed(), 3.0);
        c.facing = [1.0, 0.0, 0.0];
        c.reset_drive_acceleration();
        assert_eq!((c.state, c.next, c.last_input, c.facing), ([0.0; 6], [0.0; 6], [0.0; 3], [0.0; 3]));
    }
}
