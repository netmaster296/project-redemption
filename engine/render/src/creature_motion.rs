//! The client creature's movement and idling, offset for offset with the game CSWCCreature
//!
//! - : the facing.
//! - : the animation showing; the anim base.

use crate::combat_fx::{dot, vector_yaw};
use crate::head_turn::yaw_pitch_roll;
use tsl_world::object::normalize;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The degrees a millisecond the hostile facing may turn (900.0 in the image and
/// never written; it is read here and by CSWPlayerControlCamRelative::Control).
pub const HOSTILE_TURN_PER_MS: f32 = 900.0;

/// The animations a creature turns in place from (RotateCreatureToOrientation's list): the
/// pause, ready, the head turns and the talking and listening loops.
fn turns_in_place_from(id: u16) -> bool {
    matches!(id, 10000 | 0x2711 | 0x2746 | 0x2745 | 0x2736..=0x273a | 0x27aa | 0x27ab | 0x272e)
}

/// ... and those of them a turn starts from only for a humanoid anim base (the pauses).
fn pause_for_turn(id: u16) -> bool {
    matches!(id, 10000 | 0x2736..=0x273a | 0x27aa | 0x27ab | 0x272e)
}

/// animations.2da's turnleft and turnright (rows played directly).
pub const TURN_LEFT: u16 = 0x16f;
pub const TURN_RIGHT: u16 = 0x170;

/// What the client's motion code reads of its server creature (CSWCCreature::GetServerCreature
/// : the server object's AsSWSCreature).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerCreature {
    /// CSWSCreature::IsDebilitated(0).
    pub debilitated: bool,
    /// virtual method (GetDead).
    pub dead: bool,
    /// : a member of the party.
    pub party_member: bool,
    /// virtual method(0): the current hit points, the short it returns.
    pub hit_points: i16,
    /// : in combat.
    pub in_combat: bool,
    /// : the last attack target (INVALID: none).
    pub attack_target: u32,
    /// : the spell target.
    pub spell_target: u32,
    /// : the server creature's orientation.
    pub orientation: [f32; 3],
    pub flags_1114: u16,
}

impl Default for ServerCreature {
    fn default() -> ServerCreature {
        ServerCreature {
            debilitated: false,
            dead: false,
            party_member: false,
            hit_points: 1,
            in_combat: false,
            attack_target: INVALID,
            spell_target: INVALID,
            orientation: [0.0, 1.0, 0.0],
            flags_1114: 2,
        }
    }
}

impl ServerCreature {
    /// The test these functions make after GetDead: a party member at 0 hit points or
    /// below.
    pub fn down(&self) -> bool {
        self.party_member && self.hit_points < 1
    }
}

/// What CSWCCreature::RotateCreatureToOrientation reads and calls.
pub trait Facing {
    /// GetServerCreature (None: no server creature).
    fn server(&mut self) -> Option<ServerCreature>;
    /// CSWSCreature::HasAction(1): an action of type 1 (move to point) in the
    /// server creature's queue.
    fn has_move_action(&mut self) -> bool;
    /// CSWSObject::GetReputation(target, 0) of the server creature for `target`.
    fn reputation(&mut self, target: u32) -> i32;
    /// CSWSObject::SetOrientation on the server creature.
    fn server_set_orientation(&mut self, v: [f32; 3]);
    /// : the facing.
    fn facing(&self) -> [f32; 3];
    /// : the frame's milliseconds.
    fn frame_ms(&self) -> u32;
    /// : the animation showing.
    fn current(&self) -> u16;
    fn humanoid_byte(&self) -> Option<u8>;
    /// CSWCObject::AbortFireForgetAnimation(0): the playing one's time up, the looping
    /// animation set again.
    fn abort_fire_forget(&mut self);
    /// AddFireForgetAnimation(id, null).
    fn add_fire_forget(&mut self, id: u16);
    /// CSWCObject::SetOrientation: the vector normalized, the Gob turned.
    fn set_orientation(&mut self, v: [f32; 3]);
}

/// The x87 products the engine stores as floats.
fn p(a: f32, b: f32) -> f32 {
    (f64::from(a) * f64::from(b)) as f32
}

fn rotate_vector(q: [f32; 4], o: [f32; 3]) -> [f32; 3] {
    let [w, x, y, z] = q;
    let f = f64::from;
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, w));
    let (yz, yw, zw) = (p(y, z), p(y, w), p(z, w));
    let nx = f(o[2]) * ((f(yw) + f(xz)) * 2.0) + (f(o[1]) * ((f(xy) - f(zw)) * 2.0) + f(o[0]) * (1.0 - (f(zz) + f(yy)) * 2.0));
    let ny = f(o[2]) * ((f(yz) - f(xw)) * 2.0) + (f(o[1]) * (1.0 - (f(zz) + f(xx)) * 2.0) + f(o[0]) * ((f(zw) + f(xy)) * 2.0));
    let nz = f(o[2]) * (1.0 - (f(yy) + f(xx)) * 2.0) + (f(o[1]) * ((f(xw) + f(yz)) * 2.0) + f(o[0]) * ((f(xz) - f(yw)) * 2.0));
    [nx as f32, ny as f32, nz as f32]
}

/// The hostile facing: the server creature's orientation turned by the yaw between it
/// and `wanted` (wrapped into -180..180, held within the frame's milliseconds times 900 degrees
/// which in practice never holds), through YawPitchRoll and the quaternion's rotation (a yaw
/// whose quaternion has w = +-1 leaves it as it is: = 1); the result goes to the
/// server creature's SetOrientation and the client creature's.
fn face_hostile<F: Facing>(c: &mut F, orientation: [f32; 3], wanted: [f32; 3]) {
    let toward = vector_yaw(wanted);
    let from = vector_yaw(orientation);
    let mut turn = (f64::from(toward) - f64::from(from)) as f32;
    if turn > 180.0 {
        turn = (f64::from(turn) - 360.0) as f32;
    }
    if turn < -180.0 {
        turn = (f64::from(turn) + 360.0) as f32;
    }
    let ms = f64::from(c.frame_ms());
    let rate = f64::from(HOSTILE_TURN_PER_MS);
    if turn < 0.0 {
        let limit = -rate * ms;
        if f64::from(turn) < limit {
            turn = limit as f32;
        }
    } else {
        let limit = ms * rate;
        if f64::from(turn) > limit {
            turn = limit as f32;
        }
    }
    let q = yaw_pitch_roll(turn, 0.0, 0.0);
    let facing = if q[0] == 1.0 || q[0] == -1.0 { orientation } else { rotate_vector(q, orientation) };
    c.server_set_orientation(facing);
    c.set_orientation(facing);
}

/// Nothing for a creature without a server creature, or one that is debilitated, dead or a party
/// member at 0 hit points or below. A server creature in combat without a move-to-point
/// action whose last attack target or spell target it holds hostile (reputation
/// 10 or less) faces `wanted` at once, server creature and client creature (`face_hostile`).
///
/// Otherwise: with the direction more than 15 degrees from the facing (the two Yaws subtracted
/// without wrapping, the dot product below 1) while a pause, ready or a head turn shows (a head
/// turn is aborted first, and what shows after that is what the rest reads), turnleft (0x16f) is
/// queued when the direction is on its left (the cross product's z is not negative), else
/// turnright (0x170): from a pause only for a humanoid anim base, from ready for any. Then the
/// facing turns by `frame_ms × clamp((1 − dot) × 3, 0.55, 1) × 4000 / 1e6` radians (the clamp's
/// input doubled while running, 0x2714), or reaches the direction when it is within that.
pub fn rotate_to_orientation<F: Facing>(c: &mut F, wanted: [f32; 3]) {
    if let Some(s) = c.server()
        && (s.debilitated || s.dead || s.down())
    {
        return;
    }
    let Some(server) = c.server() else { return };
    if server.in_combat && !c.has_move_action() {
        let hostile = |c: &mut F, target: u32| target != INVALID && c.reputation(target) <= 10;
        if hostile(c, server.attack_target) || hostile(c, server.spell_target) {
            face_hostile(c, server.orientation, wanted);
            return;
        }
    }
    let toward = normalize([wanted[0], wanted[1], 0.0]);
    let facing = c.facing();
    let f = f64::from;
    // (facing x toward).z: the direction on the facing's left. (A NaN is the right.)
    let cross_z = (f(toward[1]) * f(facing[0]) - f(toward[0]) * f(facing[1])) as f32;
    let side: f32 = if cross_z >= 0.0 { 1.0 } else { -1.0 };
    let cos_apart = dot(facing, toward);
    let toward_yaw = vector_yaw(toward);
    let facing_yaw = vector_yaw(facing);
    let apart = ((f(facing_yaw) - f(toward_yaw)) as f32).abs();
    if cos_apart < 1.0 && apart > 15.0 && turns_in_place_from(c.current()) {
        if matches!(c.current(), 0x2746 | 0x2745) {
            c.abort_fire_forget();
        }
        let row = if side < 0.0 { TURN_RIGHT } else { TURN_LEFT };
        let current = c.current();
        if pause_for_turn(current) {
            if c.humanoid_byte() == Some(1) && current != TURN_LEFT && current != TURN_RIGHT {
                c.add_fire_forget(row);
            }
        } else if current == 0x2711 {
            c.add_fire_forget(row);
        }
    }
    let mut rate = (1.0 - f(cos_apart)) as f32;
    rate = (f(rate) * 3.0) as f32;
    if c.current() == 0x2714 {
        rate = (f(rate) + f(rate)) as f32;
    }
    // `<= 0.55` gives 0.55, `>= 1` gives 1, a NaN stays.
    rate = rate.clamp(0.55, 1.0);
    let step = (f64::from(c.frame_ms()) * f(rate) * 4000.0 / 1e6) as f32;
    let reach = f(step).cos() as f32;
    let turned = if cos_apart >= reach {
        [wanted[0], wanted[1], 0.0]
    } else {
        let angle = (f(step) * f(side)) as f32;
        let (cos, sin) = (f(angle).cos() as f32, f(angle).sin() as f32);
        let x = (f(facing[0]) * f(cos) - f(facing[1]) * f(sin)) as f32;
        let y = (f(facing[1]) * f(cos) + f(facing[0]) * f(sin)) as f32;
        [x, y, 0.0]
    };
    c.set_orientation(normalize(turned));
}

/// Vector::operator-=: each part rounded to a float.
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f64::from(a[0]) - f64::from(b[0])) as f32, (f64::from(a[1]) - f64::from(b[1])) as f32, (f64::from(a[2]) - f64::from(b[2])) as f32]
}

/// vector_magnitude: the squares summed (z² + (y² + x²)) as a float, its root as a
/// float.
fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    let sum = (z * z + (y * y + x * x)) as f32;
    f64::from(sum).sqrt() as f32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distance {
    Walk,
    Run,
}

/// What MoveCreatureToPosition, the position and orientation handlers and read and
/// call, besides the facing.
pub trait Positioning: Facing {
    /// : where the client creature stands.
    fn position(&self) -> [f32; 3];
    /// : where the server put it.
    fn server_position(&self) -> [f32; 3];
    fn set_server_position(&mut self, p: [f32; 3]);
    /// : the milliseconds left of the slide toward it.
    fn slide_left(&self) -> u32;
    fn set_slide_left(&mut self, ms: u32);
    /// SetPosition.
    fn set_position(&mut self, p: [f32; 3]);
    /// SetGroundNormal.
    fn set_ground_normal(&mut self, v: [f32; 3]);
    fn path(&self) -> Option<Vec<[f32; 3]>>;
    /// : 1 lets the slowing ease off twice as fast.
    fn path_flag(&self) -> u32;
    /// : the last frame's share of the speed.
    fn path_share(&self) -> f32;
    fn set_path_share(&mut self, share: f32);
    /// CSWCObject::AnimationStationary.
    fn stationary(&self, id: u16) -> bool;
    /// and : animations.2da's Walking and Running for the row the anim
    /// base plays the number as.
    fn walking(&self, id: u16) -> bool;
    fn running(&self, id: u16) -> bool;
    fn walk_speed(&self) -> f32;
    fn run_speed(&self) -> f32;
    /// C2DA::GetFLOATEntry of appearance.2da: what it stores (0 for an empty cell).
    fn distance(&self, which: Distance) -> f32;
    fn walk_only(&self) -> u32;
    fn set_walk_only(&mut self, on: u32);
    /// : what a slowed run shows (SetAnimation keeps it: the walk for the run, else the pause).
    fn slowed(&self) -> u16;
    /// CSWCObject::GetAnimationLength: the anim base's, 1 without one.
    fn animation_length(&self, id: u16) -> f32;
    /// The anim base's GetAnimationLength, GetAnimationTime (0x3c) and
    /// SetAnimation.
    fn base_length(&self, id: u16) -> f32;
    fn base_time(&self, id: u16) -> f32;
    fn base_set_animation(&mut self, id: u16, speed: f32, flags: u32, start: f32);
    /// The sounds that follow the creature: CExoSoundSource::SetPosition(p, 1.5) and
    /// streaming source, each when there.
    fn sounds_follow(&mut self, _p: [f32; 3]) {}
    fn moving_facing(&self) -> [f32; 3];
    fn standing_facing(&self) -> [f32; 3];
    fn set_moving_facing(&mut self, v: [f32; 3]);
    fn set_standing_facing(&mut self, v: [f32; 3]);
}

pub fn path_end_share(path: Option<&[[f32; 3]]>, from: [f32; 3], flag: u32, last: f32, frame_ms: u32, speed: f32) -> f32 {
    let base = 1000.0f32;
    let mut scale = 1000.0f32;
    let Some(points) = path else { return 0.0 };
    if flag == 1 {
        scale = (f64::from(scale) * 0.5) as f32;
    }
    let mut left = 0.0f32;
    let mut previous = from;
    for &point in points {
        // The difference's z is set to 0 before its length: the distance is flat.
        let [dx, dy, _] = sub(point, previous);
        left = (f64::from(magnitude([dx, dy, 0.0])) + f64::from(left)) as f32;
        previous = point;
    }
    let reach = (f64::from(speed) * f64::from(base) / 2e6) as f32;
    let mut share = 1.0f32;
    if reach >= left {
        let share_left = f64::from(left) / f64::from(reach);
        if share_left < 0.009_999_999_776_482_582 || share_left.is_nan() {
            share = 0.1;
        } else {
            let part = (f64::from(left) / f64::from(reach)) as f32;
            share = f64::from(part).sqrt() as f32;
        }
        share = (f64::from(share) - f64::from(frame_ms) / f64::from(base)) as f32;
    }
    if last <= 1.0 {
        let cap = f64::from(frame_ms) / f64::from(scale) + f64::from(last);
        if f64::from(share) >= cap {
            share = cap as f32;
        }
    }
    if share <= 0.1 {
        share = 0.1;
    }
    share
}

pub fn move_to_position<P: Positioning>(c: &mut P, target: [f32; 3]) {
    let ms = c.frame_ms();
    if ms >= c.slide_left() {
        c.set_slide_left(0);
        c.set_position(target);
        return;
    }
    let left = c.slide_left().wrapping_sub(ms);
    c.set_slide_left(left);
    let away = sub(c.server_position(), c.position());
    if f64::from(dot(away, away)) < 9.999_999_747_378_752e-6 {
        c.set_slide_left(0);
        c.set_position(target);
        return;
    }
    let flat = f64::from(away[0]) * f64::from(away[0]) + f64::from(away[1]) * f64::from(away[1]);
    if flat >= 36.0 {
        c.set_slide_left(0);
        c.set_position(target);
        return;
    }
    let t = (f64::from(left) / f64::from(left.wrapping_add(ms))) as f32;
    let back = sub(c.position(), target).map(|x| (f64::from(t) * f64::from(x)) as f32);
    let p = [0, 1, 2].map(|i| (f64::from(back[i]) + f64::from(target[i])) as f32);
    c.set_position(p);
}

/// on the creature's appearance: RUNDIST × 1000 × 0.37, each step a float; a run
/// slower than this shows as the walk.
fn slowed_run_speed(rundist: f32) -> f32 {
    let v = (f64::from(rundist) * 1000.0) as f32;
    (f64::from(v) * 0.370_000_004_768_371_6) as f32
}

/// The rate a walk or run plays at for a speed: `(speed / 1000) / (distance / length)`, 0 when the
/// distance or the length is 0.
fn stride_rate(speed: f32, distance: f32, length: f32) -> f32 {
    if distance == 0.0 || length == 0.0 { 0.0 } else { ((f64::from(speed) / 1000.0) / (f64::from(distance) / f64::from(length))) as f32 }
}

/// An animation that is neither stationary nor walking nor running (animations.2da's diveroll
/// 567) leaves the game's speed (a local it never sets) as the stack holds it; the Rust takes 0.
pub fn sync_position<P: Positioning>(c: &mut P, position: [f32; 3], animation: u32, fraction: f32) {
    c.set_server_position(position);
    move_to_position(c, position);
    c.set_ground_normal([0.0, 0.0, position[2]]);
    let id = animation as u16;
    if c.stationary(id) {
        return;
    }
    let mut distance = 0.0f32;
    let mut speed = 0.0f32;
    if c.walking(id) {
        speed = c.walk_speed();
        distance = c.distance(Distance::Walk);
    } else if c.running(id) {
        speed = c.run_speed();
        let slowed = slowed_run_speed(c.distance(Distance::Run));
        c.set_walk_only(u32::from(speed < slowed));
        distance = c.distance(Distance::Run);
    }
    distance = (f64::from(distance) * 1000.0) as f32;
    let path = c.path();
    let share = path_end_share(path.as_deref(), c.server_position(), c.path_flag(), c.path_share(), c.frame_ms(), speed);
    c.set_path_share(share);
    let length = c.animation_length(c.current());
    let mut rate = stride_rate(speed, distance, length);
    if fraction >= 0.5 || fraction.is_nan() || animation != 0x2714 {
        if c.walk_only() == 1 {
            let slowed_length = c.base_length(c.slowed());
            let walk = (f64::from(c.distance(Distance::Walk)) * 1000.0) as f32;
            rate = stride_rate(speed, walk, slowed_length);
        }
        let time = c.base_time(c.slowed());
        let play = (f64::from(share) * f64::from(rate)) as f32;
        if time <= 0.0 || time.is_nan() {
            c.base_set_animation(c.current(), play, 0, 0.0);
        } else {
            let slowed_length = c.base_length(c.slowed());
            let length = c.base_length(c.current());
            let start = ((f64::from(time) / f64::from(slowed_length)) * f64::from(length)) as f32;
            c.base_set_animation(c.current(), play, 0, (f64::from(start) / 1000.0) as f32);
        }
    } else {
        let slowed_length = c.base_length(c.slowed());
        let walk = (f64::from(c.distance(Distance::Walk)) * 1000.0) as f32;
        rate = stride_rate(speed, walk, slowed_length);
        let time = c.base_time(c.current());
        let play = (f64::from(share) * f64::from(rate)) as f32;
        if time <= 0.0 || time.is_nan() {
            c.base_set_animation(c.slowed(), play, 0, 0.0);
        } else {
            let length = c.base_length(c.current());
            let start = ((f64::from(time) / f64::from(length)) * f64::from(slowed_length)) as f32;
            c.base_set_animation(c.slowed(), play, 0, (f64::from(start) / 1000.0) as f32);
        }
    }
    c.sounds_follow(position);
    let wanted = if c.stationary(id) { c.standing_facing() } else { c.moving_facing() };
    rotate_to_orientation(c, wanted);
}

pub fn sync_orientation<P: Positioning>(c: &mut P, v: [f32; 3]) {
    c.set_standing_facing(normalize(v));
    c.set_moving_facing(normalize(v));
    let wanted = if c.stationary(c.current()) { c.standing_facing() } else { c.moving_facing() };
    rotate_to_orientation(c, wanted);
}

/// The walk and run animations and FollowAnimationUpdate pick between.
pub mod strides {
    pub const PAUSE: u16 = 10000;
    pub const READY: u16 = 0x2711;
    pub const WALK: u16 = 0x2712;
    pub const RUN: u16 = 0x2714;
    pub const PAUSE_INJURED: u16 = 0x276c;
    pub const WALK_INJURED: u16 = 0x276d;
    pub const RUN_INJURED: u16 = 0x276e;
    /// The stealth walk.
    pub const STEALTH: u16 = 0x2795;
    /// The driven creature's strafes: forward and right (or back and left), forward and left (or
    /// back and right), left, right.
    pub const STRAFE_A: u16 = 0x2776;
    pub const STRAFE_B: u16 = 0x2777;
    pub const STRAFE_RIGHT: u16 = 0x2778;
    pub const STRAFE_LEFT: u16 = 0x2779;
    /// holding this, the next walk or run is set without its "keep" flag.
    pub const NO_KEEP: u32 = 0x276f;
}

/// What, FollowAnimationUpdate and GetPauseReadyAnimation read and call, besides
/// the position's.
pub trait Striding: Positioning {
    /// CSWCObject::AnimationDialog: the in-game GUI plays it as a conversation's
    /// (IsFireForgetDialogAnimation / IsLoopingDialogAnimation).
    fn dialog_animation(&self, id: u16) -> bool;
    /// The app manager's +8: a server is running (single player).
    fn server_app(&self) -> bool;
    /// CSWCCreature::IsDriveAnimationBlocked.
    fn drive_blocked(&mut self) -> bool;
    /// The anim base's SetLean.
    fn base_set_lean(&mut self, lean: f32);
    fn appearance_speeds(&self) -> [f32; 3];
    /// CClientExoApp::GetSWParty, whose answer drops.
    fn party(&mut self) {}
    /// : bit 0 the stealth walk.
    fn stealth_flags(&self) -> u16;
    fn has_feat(&self, feat: u16) -> bool;
    fn forward_speed(&self) -> f32;
    fn set_forward_speed(&mut self, speed: f32);
    fn lateral_speed(&self) -> f32;
    /// : the speed the animation plays at.
    fn set_speed(&mut self, speed: f32);
    /// : the walk or run picked.
    fn picked(&self) -> u32;
    fn set_picked(&mut self, id: u32);
    /// : the pick is a run.
    fn set_running(&mut self, running: u8);
    /// CSWCObject::SetAnimation.
    fn set_animation(&mut self, id: u16, keep: u32, flag: u32);
    /// : a member of the party (SetInParty).
    fn in_party(&self) -> u32;
    /// CSWCCreature::IsInjured: CSWSCreature::IsInjured of the server creature.
    fn creature_injured(&mut self) -> bool;
    /// CServerExoApp::IsInjured(+4), GetPauseReadyAnimation's.
    fn app_injured(&mut self) -> bool;
    /// The client options' (the camera mode).
    fn camera_mode(&self) -> u8;
    /// CSWParty::GetCharacter(0) is this creature.
    fn party_leader(&mut self) -> bool;
    /// : combat mode.
    fn combat_mode(&self) -> u32;
    /// : animations.2da's Pause for the row.
    fn pause_animation(&self, id: u16) -> bool;
    /// CSWParty::GetIndex(+4): the creature's place in the party (-1 none).
    fn party_index(&mut self) -> i32;
    /// The party's follow record for that place: the speed
    /// the way (FollowAnimationUpdate's).
    fn follow_record(&mut self, index: i32) -> (f32, [f32; 3]);
    /// The in-game GUI's : a conversation is up.
    fn dialog_up(&self) -> bool;
}

/// CSWCCreature::GetPauseReadyAnimation: ready (0x2711) in combat mode; else the
/// pause, but the injured pause (0x276c) for an injured creature while a server runs, unless the
/// camera mode is 5 and the creature is the party's first character.
pub fn pause_ready_animation<S: Striding>(c: &mut S) -> u16 {
    if c.combat_mode() != 0 {
        return strides::READY;
    }
    if !c.server_app() || !c.app_injured() {
        return strides::PAUSE;
    }
    if c.camera_mode() == 5 && c.party_leader() {
        return strides::PAUSE;
    }
    strides::PAUSE_INJURED
}

/// The walk or run and FollowAnimationUpdate give: the injured one for an injured
/// party member (but the party's first character with the camera mode 5), else the stealth walk
/// with bit 0 and without feat 0xc5, else the plain one.
fn stride_pick<S: Striding>(c: &mut S, plain: u16, injured: u16) -> u16 {
    if c.in_party() != 0 && c.creature_injured() && (c.camera_mode() != 5 || !c.party_leader()) {
        return injured;
    }
    if c.stealth_flags() & 1 != 0 && !c.has_feat(0xc5) {
        return strides::STEALTH;
    }
    plain
}

/// The rate a stride plays at for `speed`: `speed / (stride / (length × 0.001))`, the x87's
/// order (the length the animation's, in milliseconds).
fn stride_play_rate(speed: f32, stride: f32, length: f32) -> f32 {
    (f64::from(speed) / (f64::from(stride) / (f64::from(length) * f64::from(0.001f32)))) as f32
}

fn strafe<S: Striding>(c: &mut S, rate: f32, id: u16) {
    c.set_speed(rate);
    c.set_picked(u32::from(id));
    c.set_animation(id, 0, 0);
}

/// (AIUpdate's, for the creature the client drives: the player under the keys):
/// the walk, run, strafe or pause for the drive's speeds and the
/// rate it plays at.
///
/// Nothing while a conversation's animation shows, or for a creature whose server creature (with
/// a server running) is dead, a party member down, debilitated or without bit 1. A
/// moving animation the drive may not change (IsDriveAnimationBlocked) only straightens the lean.
/// A stealthy creature without feat 0xc5 is held to the walk's stride speed. Then:
/// forward with no lateral speed, the run past 0.6 × DRIVEMAXSPEED (the injured run, the stealth
/// walk), else the walk, each at `speed / (stride / length)`; the strafes and the
/// backward run at their speed over DRIVEMAXSPEED; standing, the speed 1 and the pause or ready
/// (GetPauseReadyAnimation) unless a plain pause would replace an animation animations.2da marks
/// as a pause (or any pause, with the camera mode 5).
pub fn drive_animation<S: Striding>(c: &mut S) {
    if c.dialog_animation(c.current()) {
        return;
    }
    if c.server_app()
        && let Some(s) = c.server()
        && (s.dead || s.down() || s.debilitated || s.flags_1114 & 2 == 0)
    {
        return;
    }
    if !c.stationary(c.current()) && c.drive_blocked() {
        c.base_set_lean(0.0);
        return;
    }
    let [max, walk, run] = c.appearance_speeds();
    c.party();
    if c.stealth_flags() & 1 != 0 && walk < c.forward_speed() && !c.has_feat(0xc5) {
        c.set_forward_speed(walk);
    }
    let (forward, lateral) = (c.forward_speed(), c.lateral_speed());
    let over_max = |v: f32| (f64::from(v) / f64::from(max)) as f32;
    if forward > 0.0 && lateral > 0.0 {
        strafe(c, over_max(lateral), strides::STRAFE_A);
    } else if forward > 0.0 && lateral < 0.0 {
        strafe(c, over_max(-lateral), strides::STRAFE_B);
    } else if forward > 0.0 && lateral == 0.0 {
        let _ = pause_ready_animation(c);
        let threshold = (f64::from(max) * f64::from(0.6f32)) as f32;
        let running = threshold < forward;
        let id = if running { stride_pick(c, strides::RUN, strides::RUN_INJURED) } else { stride_pick(c, strides::WALK, strides::WALK_INJURED) };
        c.set_running(u8::from(running));
        let stride = if running { run } else { walk };
        let rate = stride_play_rate(forward, stride, c.animation_length(id));
        let keep = u32::from(c.picked() != strides::NO_KEEP);
        c.set_speed(rate);
        c.set_picked(u32::from(id));
        c.set_animation(id, keep, 0);
    } else if forward == 0.0 && lateral < 0.0 {
        strafe(c, over_max(-lateral), strides::STRAFE_LEFT);
    } else if forward == 0.0 && lateral > 0.0 {
        strafe(c, over_max(lateral), strides::STRAFE_RIGHT);
    } else if forward < 0.0 && lateral > 0.0 {
        strafe(c, over_max(-lateral), strides::STRAFE_B);
    } else if forward < 0.0 && lateral < 0.0 {
        strafe(c, over_max(lateral), strides::STRAFE_A);
    } else if forward < 0.0 && lateral == 0.0 {
        strafe(c, over_max(forward), strides::RUN);
    } else {
        c.set_speed(1.0);
        let pause = pause_ready_animation(c);
        // Preserve script-assigned looping poses (meditate, worship, horror/insanity, dance, weld,
        // treat-injury, meditate-sit/stand) that `animations.2da` / `DialogAnimations.2da` do not
        // flag as `pause=1` or `dialog=1` when standing still out of combat (`ActionPlayAnimation(..., -1.0)`).
        let script_loop_pose = matches!(c.current(), 0x2730 | 0x2731 | 0x278a | 0x278b | 0x278c | 0x27a8 | 0x27b0 | 0x28b2 | 0x28b3);
        if pause != strides::READY && pause != strides::PAUSE_INJURED && c.camera_mode() != 5 && (pause != strides::PAUSE || c.pause_animation(c.current()) || script_loop_pose) {
            return;
        }
        c.set_picked(u32::from(pause));
        c.set_animation(c.picked() as u16, 0, 0);
    }
}

pub fn follow_animation_update<S: Striding>(c: &mut S) {
    if let Some(s) = c.server()
        && (s.down() || s.dead || s.debilitated)
    {
        return;
    }
    let index = c.party_index();
    if index != 1 && index != 2 {
        return;
    }
    let (speed, way) = c.follow_record(index);
    let threshold = (f64::from(c.run_speed()) * f64::from(0.6f32)) as f32;
    let [_, walk, run] = c.appearance_speeds();
    let walk = (f64::from(walk) * 1000.0) as f32;
    let run = (f64::from(run) * 1000.0) as f32;
    let mut play = true;
    let mut rate = 0.0f32;
    let picked: Option<u16>;
    if speed <= 0.0001 {
        if c.dialog_up() && c.dialog_animation(c.current()) {
            play = false;
            picked = None;
        } else {
            picked = Some(pause_ready_animation(c));
            rate = 1.0;
        }
    } else if threshold <= speed {
        let id = stride_pick(c, strides::RUN, strides::RUN_INJURED);
        rate = stride_play_rate(speed, run, c.animation_length(id));
        picked = Some(id);
    } else {
        let id = stride_pick(c, strides::WALK, strides::WALK_INJURED);
        rate = stride_play_rate(speed, walk, c.animation_length(id));
        picked = Some(id);
    }
    c.set_speed(rate);
    if let Some(id) = picked {
        c.set_picked(u32::from(id));
        if play {
            c.set_animation(id, 0, 0);
        }
    }
    rotate_to_orientation(c, way);
}

/// CSWCCreature::IsDriveAnimationBlocked: the engaged state
/// or 1 while the server creature has actions pending (CServerExoApp::IsActionsPending of the
/// creature's server id) or a conversation's animation shows.
pub fn drive_animation_blocked(engaged: u32, actions_pending: bool, dialog_animation: bool) -> u32 {
    let mut blocked = engaged;
    if actions_pending {
        blocked = 1;
    }
    if dialog_animation {
        blocked = 1;
    }
    blocked
}

/// CSWCCreature::SwitchMode:, AIUpdate's mode (1: the keys drive the creature
/// ), takes 0, 1 or 2 and keeps what it had for anything else.
pub fn switch_mode(mode: &mut u32, to: u32) {
    if to <= 2 {
        *mode = to;
    }
}

pub fn set_sw_animation_speed(forward_lateral: &mut (f32, f32), forward: f32, lateral: f32) {
    forward_lateral.1 = lateral;
    forward_lateral.0 = forward;
}

/// : the creature's state byte is of the kind asked: 0 for 2 or 3, 1 for 0
/// or 1, 2 for 10..13, 15 or 16, 3 for 14.
pub fn creature_state_is(state: u8, kind: u32) -> bool {
    match kind {
        0 => matches!(state, 2 | 3),
        1 => matches!(state, 0 | 1),
        3 => state == 0xe,
        2 => matches!(state, 10..=13 | 15 | 16),
        _ => false,
    }
}

/// What reads and calls besides the drive's.
pub trait ServerMoved: Striding {
    /// The server creature's.
    fn server_flag_11b0(&mut self) -> u32;
    /// : the object the creature's facing is locked to (SetLockOrientationToObject).
    fn locked_object(&self) -> u32;
    fn face_locked_object(&mut self);
    /// : the looping animation.
    fn looping(&self) -> u16;
    fn creature_state(&self) -> u8;
    /// CSWCCreature::AnimateFireAndForget.
    fn animate_fire_and_forget(&mut self);
}

pub fn server_moved_frame<S: ServerMoved>(c: &mut S) {
    if !c.stationary(c.current()) && c.server().is_some() && c.server_flag_11b0() == 0 {
        return;
    }
    if c.locked_object() != INVALID {
        c.face_locked_object();
    }
    let wanted = if c.stationary(c.current()) { c.standing_facing() } else { c.moving_facing() };
    rotate_to_orientation(c, wanted);
    let target = c.server_position();
    move_to_position(c, target);
    if !c.stationary(c.current()) {
        let looping = c.looping();
        c.set_animation(looping, 0, 0);
    }
    c.animate_fire_and_forget();
    let in_state = |c: &S| creature_state_is(c.creature_state(), 0) || creature_state_is(c.creature_state(), 3);
    if c.current() == strides::READY && !in_state(c) && c.combat_mode() != 1 {
        c.set_animation(strides::PAUSE, 0, 0);
    }
    if c.pause_animation(c.current()) && in_state(c) {
        c.set_animation(strides::READY, 0, 0);
    }
    if c.pause_animation(c.current()) && c.current() != 0x27a6 && c.app_injured() && !(c.camera_mode() == 5 && c.party_leader()) {
        c.set_animation(strides::PAUSE_INJURED, 0, 0);
    }
}

/// _ftol2 as the game takes it on an SSE2 CPU (cvttsd2si): truncation, 0x80000000 for a NaN or
/// anything past an i32.
fn ftol(x: f64) -> i32 {
    if x > -2_147_483_649.0 && x < 2_147_483_648.0 { x as i32 } else { i32::MIN }
}

/// The chargen screens' model (CSWCCreature with its anim base's Gobs) as CGPauseCycle drives it.
pub trait CgModel {
    /// The anim base's (None: no anim base).
    fn humanoid_byte(&self) -> Option<u8>;
    /// and : the time since the last fidget and when the next comes (ms).
    fn elapsed(&self) -> u32;
    fn set_elapsed(&mut self, ms: u32);
    fn due(&self) -> u32;
    fn set_due(&mut self, ms: u32);
    /// The anim base's virtual method (GetModel): 0xff the body's Gob, 0xfe the head's; false
    /// without one.
    fn has_gob(&mut self, part: u8) -> bool;
    /// Gob virtual method: the named animation's channel time and length (seconds).
    fn animation_times(&mut self, part: u8, name: &str) -> (f32, f32);
    /// Gob virtual method: the last channel's flags or'ed with `flags`.
    fn mark_last(&mut self, part: u8, flags: u32);
    /// Gob::PlayAnimation.
    fn play(&mut self, part: u8, name: &str, speed: f32, flags: u32, start: f32);
    /// The CRT's rand.
    fn rand(&mut self) -> i32;
}

const CG_PAUSES: [&str; 2] = ["pause1", "pause2"];
const CG_FIDGETS: [&str; 6] = ["greeting", "hturnl", "hturnr", "pausebrd", "pausesh", "pause3"];

pub fn cg_pause_cycle<M: CgModel>(m: &mut M, dt: f32, start: bool) {
    if m.humanoid_byte() != Some(1) {
        return;
    }
    if start {
        let pause = CG_PAUSES[(m.rand() & 1) as usize];
        let due = (m.rand() % 201) * 100 + 10000;
        m.set_due(due as u32);
        let point = m.rand() % 100;
        let mut length = 0.0f32;
        if m.has_gob(0xff) {
            length = m.animation_times(0xff, pause).1;
            let at = (f64::from(length) * f64::from(0.01f32) * f64::from(point)) as f32;
            m.play(0xff, pause, 1.0, 2, at);
        }
        if m.has_gob(0xfe) {
            let at = (f64::from(length) * f64::from(0.01f32) * f64::from(point)) as f32;
            m.play(0xfe, pause, 1.0, 2, at);
        }
        return;
    }
    m.set_elapsed(m.elapsed().wrapping_add(ftol(f64::from(dt) * 1000.0) as u32));
    if m.elapsed() < m.due() {
        return;
    }
    let pause = CG_PAUSES[(m.rand() & 1) as usize];
    let fidget = CG_FIDGETS[(m.rand() % 6) as usize];
    if m.has_gob(0xff) {
        let length = m.animation_times(0xff, fidget).1;
        m.mark_last(0xff, 1);
        m.play(0xff, fidget, 1.0, 0x21, 0.0);
        m.set_due(m.due().wrapping_add(ftol(f64::from(length) * 1000.0) as u32));
        m.play(0xff, pause, 1.0, 0x60, 0.0);
    }
    if m.has_gob(0xfe) {
        m.mark_last(0xfe, 1);
        m.play(0xfe, fidget, 1.0, 0x21, 0.0);
        m.play(0xfe, pause, 1.0, 0x60, 0.0);
    }
    let due = (m.rand() % 201) * 100 + 10000;
    m.set_due(due as u32);
    m.set_elapsed(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature for the tests: the answers, and the calls made in order.
    #[derive(Clone, Debug, Default)]
    struct Creature {
        server: Option<ServerCreature>,
        move_action: bool,
        reputations: Vec<(u32, i32)>,
        facing: [f32; 3],
        ms: u32,
        current: u16,
        /// What becomes when a fire-and-forget animation is aborted.
        looping: u16,
        humanoid: Option<u8>,
        calls: Vec<Call>,
    }

    #[derive(Clone, Debug, PartialEq)]
    enum Call {
        Abort,
        Queue(u16),
        Server([f32; 3]),
        Client([f32; 3]),
    }

    impl Facing for Creature {
        fn server(&mut self) -> Option<ServerCreature> {
            self.server
        }
        fn has_move_action(&mut self) -> bool {
            self.move_action
        }
        fn reputation(&mut self, target: u32) -> i32 {
            self.reputations.iter().find(|r| r.0 == target).map_or(50, |r| r.1)
        }
        fn server_set_orientation(&mut self, v: [f32; 3]) {
            self.calls.push(Call::Server(v));
        }
        fn facing(&self) -> [f32; 3] {
            self.facing
        }
        fn frame_ms(&self) -> u32 {
            self.ms
        }
        fn current(&self) -> u16 {
            self.current
        }
        fn humanoid_byte(&self) -> Option<u8> {
            self.humanoid
        }
        fn abort_fire_forget(&mut self) {
            self.calls.push(Call::Abort);
            self.current = self.looping;
        }
        fn add_fire_forget(&mut self, id: u16) {
            self.calls.push(Call::Queue(id));
        }
        fn set_orientation(&mut self, v: [f32; 3]) {
            self.calls.push(Call::Client(v));
            self.facing = normalize(v);
        }
    }

    fn creature() -> Creature {
        Creature { server: Some(ServerCreature::default()), facing: [1.0, 0.0, 0.0], ms: 16, current: 10000, looping: 10000, humanoid: Some(1), ..Creature::default() }
    }

    fn client_facing(c: &Creature) -> Option<[f32; 3]> {
        c.calls.iter().rev().find_map(|call| if let Call::Client(v) = call { Some(*v) } else { None })
    }

    #[test]
    fn the_mode_and_drive_setters() {
        // SwitchMode: 0, 1 and 2 taken, anything else kept.
        let mut mode = 7;
        for (to, now) in [(1, 1), (5, 1), (2, 2), (0, 0), (0xffff_ffff, 0)] {
            switch_mode(&mut mode, to);
            assert_eq!(mode, now, "{to}");
        }
        let mut speeds = (0.0, 0.0);
        set_sw_animation_speed(&mut speeds, 5.4, -1.0);
        assert_eq!(speeds, (5.4, -1.0));
        // IsDriveAnimationBlocked: the engaged state as it is, 1 with pending actions or a
        // conversation's animation.
        assert_eq!(drive_animation_blocked(0, false, false), 0);
        assert_eq!(drive_animation_blocked(7, false, false), 7);
        assert_eq!(drive_animation_blocked(0, true, false), 1);
        assert_eq!(drive_animation_blocked(7, false, true), 1);
    }

    #[test]
    fn the_path_end_share() {
        // No path: 0. Far from the end (8 m left against 5.4 m/s's 2.7 m): the whole speed.
        assert_eq!(path_end_share(None, [0.0; 3], 0, 1.0, 16, 5400.0), 0.0);
        let path = [[4.0, 0.0, 9.0], [8.0, 0.0, -3.0]];
        assert_eq!(path_end_share(Some(&path), [0.0; 3], 0, 1.0, 16, 5400.0), 1.0);
        // The z is left out: 1 m flat left of 2.7 m: sqrt(1 / 2.7) less 0.016.
        let near = [[1.0, 0.0, 50.0]];
        let share = path_end_share(Some(&near), [0.0; 3], 0, 1.0, 16, 5400.0);
        let reach = (5400.0f64 * 1000.0 / 2e6) as f32;
        let root = f64::from((1.0f64 / f64::from(reach)) as f32).sqrt() as f32;
        assert_eq!(share, (f64::from(root) - 0.016) as f32);
        // Easing back: no more than the last share plus the frame's seconds.
        assert_eq!(path_end_share(Some(&path), [0.0; 3], 0, 0.5, 100, 5400.0), (100.0f64 / 1000.0 + 0.5) as f32);
        assert_eq!(path_end_share(Some(&path), [0.0; 3], 1, 0.5, 100, 5400.0), (100.0f64 / 500.0 + 0.5) as f32);
        // Within 1% of the end: 0.1, held at least 0.1.
        let at_end = [[0.001, 0.0, 0.0]];
        assert_eq!(path_end_share(Some(&at_end), [0.0; 3], 0, 1.0, 16, 5400.0), 0.1);
    }

    #[test]
    fn nothing_without_a_server_creature_or_for_a_downed_one() {
        let mut c = Creature { server: None, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert!(c.calls.is_empty());
        for server in [
            ServerCreature { dead: true, ..ServerCreature::default() },
            ServerCreature { debilitated: true, ..ServerCreature::default() },
            ServerCreature { party_member: true, hit_points: 0, ..ServerCreature::default() },
        ] {
            let mut c = Creature { server: Some(server), ..creature() };
            rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
            assert!(c.calls.is_empty(), "{server:?}");
        }
        // A creature at 0 hit points that is not a party member turns.
        let mut c = Creature { server: Some(ServerCreature { hit_points: 0, ..ServerCreature::default() }), ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert!(!c.calls.is_empty());
    }

    #[test]
    fn a_turn_in_place_is_queued_from_a_pause_or_ready() {
        // North of an east-facing creature is on its left: turnleft, then the step.
        let mut c = creature();
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert_eq!(c.calls[0], Call::Queue(TURN_LEFT));
        // South: turnright.
        let mut c = creature();
        rotate_to_orientation(&mut c, [0.0, -1.0, 0.0]);
        assert_eq!(c.calls[0], Call::Queue(TURN_RIGHT));
        // From a pause, a creature model or no anim base doesn't; from
        // ready any does.
        for humanoid in [Some(0), Some(2), None] {
            let mut c = Creature { humanoid, ..creature() };
            rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
            assert!(!c.calls.iter().any(|call| matches!(call, Call::Queue(_))), "{humanoid:?}");
            let mut c = Creature { humanoid, current: 0x2711, ..creature() };
            rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
            assert_eq!(c.calls[0], Call::Queue(TURN_LEFT), "{humanoid:?}");
        }
        // Walking, or within 15 degrees: none.
        let mut c = Creature { current: 0x2712, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert_eq!(c.calls.len(), 1);
        let mut c = creature();
        rotate_to_orientation(&mut c, [1.0, 0.25, 0.0]);
        assert_eq!(c.calls.len(), 1);
    }

    #[test]
    fn a_head_turn_is_cut_short_and_the_turn_reads_what_shows_after() {
        // The head turn aborted: the pause again, so turnleft is queued.
        let mut c = Creature { current: 0x2745, looping: 10000, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert_eq!(&c.calls[..2], &[Call::Abort, Call::Queue(TURN_LEFT)]);
        // The looping one is the walk (not a pause, not ready): aborted, nothing queued.
        let mut c = Creature { current: 0x2746, looping: 0x2712, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert_eq!(c.calls.len(), 2);
        assert_eq!(c.calls[0], Call::Abort);
    }

    #[test]
    fn the_yaws_are_not_wrapped() {
        // 179 and -179 degrees are 358 apart: a turn in place, though the two are 2 degrees apart.
        let at = |deg: f32| {
            let r = (deg + 90.0).to_radians();
            [r.cos(), r.sin(), 0.0]
        };
        let mut c = Creature { facing: at(179.0), ..creature() };
        rotate_to_orientation(&mut c, at(-179.0));
        assert!(matches!(c.calls[0], Call::Queue(_)), "{:?}", c.calls);
    }

    #[test]
    fn the_turn_rate() {
        // 90 degrees off (dot 0): rate clamp((1 - 0) x 3) = 1, so 16 ms turn 0.064 rad.
        let mut c = Creature { current: 0x2712, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        let v = client_facing(&c).unwrap();
        let step = (16.0f64 * 1.0 * 4000.0 / 1e6) as f32;
        let (s, k) = (f64::from(step).sin() as f32, f64::from(step).cos() as f32);
        assert_eq!(v, normalize([k, s, 0.0]));
        // Nearly there (dot 0.9999): the clamp's floor 0.55; within the step it is reached.
        let near = normalize([1.0, 0.002, 0.0]);
        let mut c = Creature { current: 0x2712, ..creature() };
        rotate_to_orientation(&mut c, [near[0] * 3.0, near[1] * 3.0, 7.0]);
        assert_eq!(client_facing(&c), Some(normalize([near[0] * 3.0, near[1] * 3.0, 0.0])));
        // Running doubles the clamp's input: (1 - cos 10°) x 3 x 2 is still under 0.55, but at
        // 30 degrees (0.40 x 2 = 0.80) the run turns faster than the walk (0.40 -> 0.55).
        let thirty = [30f32.to_radians().cos(), 30f32.to_radians().sin(), 0.0];
        let mut walk = Creature { current: 0x2712, ms: 10, ..creature() };
        let mut run = Creature { current: 0x2714, ms: 10, ..creature() };
        rotate_to_orientation(&mut walk, thirty);
        rotate_to_orientation(&mut run, thirty);
        let (w, r) = (client_facing(&walk).unwrap(), client_facing(&run).unwrap());
        assert!(r[1] > w[1], "{w:?} {r:?}");
        // No time: the step is 0 and cos 0 = 1 > dot, so the facing is turned by 0 (normalized).
        let mut c = Creature { current: 0x2712, ms: 0, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 1.0, 0.0]);
        assert_eq!(client_facing(&c), Some([1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_hostile_target_is_faced_at_once() {
        let server = ServerCreature { in_combat: true, attack_target: 0x20, orientation: [1.0, 0.0, 0.0], ..ServerCreature::default() };
        let mut c = Creature { server: Some(server), reputations: vec![(0x20, 5)], current: 0x2711, ..creature() };
        rotate_to_orientation(&mut c, [0.0, 2.0, 0.0]);
        // Turned by YawPitchRoll(90): both the server's and the client's, no turn in place.
        assert_eq!(c.calls.len(), 2);
        let (Call::Server(s), Call::Client(v)) = (&c.calls[0], &c.calls[1]) else { panic!("{:?}", c.calls) };
        assert_eq!(s, v);
        assert!(v[0].abs() < 1e-6 && (v[1] - 1.0).abs() < 1e-6, "{v:?}");
        // Neutral (11): the plain turn. A move action: the plain turn. Out of combat: the plain turn.
        for (rep, move_action, in_combat) in [(11, false, true), (5, true, true), (5, false, false)] {
            let mut c = Creature { server: Some(ServerCreature { in_combat, ..server }), reputations: vec![(0x20, rep)], move_action, current: 0x2711, ..creature() };
            rotate_to_orientation(&mut c, [0.0, 2.0, 0.0]);
            assert_eq!(c.calls[0], Call::Queue(TURN_LEFT), "{rep} {move_action} {in_combat}");
        }
        // The spell target counts when the attack target doesn't.
        let s2 = ServerCreature { attack_target: INVALID, spell_target: 0x30, ..server };
        let mut c = Creature { server: Some(s2), reputations: vec![(0x30, 0)], ..creature() };
        rotate_to_orientation(&mut c, [0.0, 2.0, 0.0]);
        assert!(matches!(c.calls[0], Call::Server(_)));
        // No time this frame: the turn is held to 0 (a yaw of -0 or 0 is the identity: the
        // orientation as it was).
        let mut c = Creature { server: Some(server), reputations: vec![(0x20, 5)], ms: 0, ..creature() };
        rotate_to_orientation(&mut c, [0.0, -1.0, 0.0]);
        assert_eq!(c.calls, vec![Call::Server([1.0, 0.0, 0.0]), Call::Client([1.0, 0.0, 0.0])]);
    }
}
