//! Head turns: a creature turning its head toward an object, as the game's client does it

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use tsl_formats::mdl::Model;
use tsl_formats::twoda::TwoDA;
use tsl_world::object::{normalize, quaternion, ydir};

use crate::anim::Pose;

/// GetHeadTurnHorizontal without a HEAD_ARC_H value.
pub const DEFAULT_ARC_H: f32 = 40.0;
/// GetHeadTurnVertical without a HEAD_ARC_V value.
pub const DEFAULT_ARC_V: f32 = 30.0;
/// LookAt's bone without a HEADBONE value.
pub const DEFAULT_BONE: &str = "hturn_g";
/// The hook on a creature target.
pub const CREATURE_HOOK: &str = "camerahook";
/// The constructor's cap on either arc (degrees).
pub const ARC_CAP: f32 = 89.0;
/// The animation's length and transition, LookAt's fixed argument.
pub const TURN_TIME: f32 = 0.25;
/// The quick walk's follower looks at the leader within this.
pub const FOLLOW_DISTANCE: f32 = 8.0;
/// The passive selection's and the conversations' distance.
pub const SELECTION_DISTANCE: f32 = 10.0;
/// No target.
pub const NO_TARGET: u32 = 0x7f00_0000;

/// A creature's head tracking from its appearance.2da row (None: HEADTRACK 0).
#[derive(Clone, Debug, PartialEq)]
pub struct HeadTrack {
    pub arc_h: f32,
    pub arc_v: f32,
    pub bone: String,
}

impl HeadTrack {
    /// LookAt's reads: HEADTRACK (GetINTEntry; a failed read is 0), HEAD_ARC_H / HEAD_ARC_V
    /// (GetFLOATEntry; failed: 40 / 30), HEADBONE (GetCExoStringEntry; failed: "hturn_g").
    pub fn from_appearance(table: &TwoDA, row: usize) -> Option<HeadTrack> {
        let int = table.get(row, "headtrack").and_then(|v| leading_int(v.trim())).unwrap_or(0);
        if int == 0 {
            return None;
        }
        let float = |column: &str, default: f32| table.get(row, column).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(default);
        let bone = table.get(row, "headbone").map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| DEFAULT_BONE.to_string());
        Some(HeadTrack { arc_h: float("head_arc_h", DEFAULT_ARC_H), arc_v: float("head_arc_v", DEFAULT_ARC_V), bone })
    }

    pub fn arcs(&self) -> (f32, f32) {
        (arc_cap(self.arc_h), arc_cap(self.arc_v))
    }
}

/// atoi's reading of a cell (C2DA::GetINTEntry).
fn leading_int(text: &str) -> Option<i32> {
    let end = text.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))).map_or(text.len(), |(i, _)| i);
    text[..end].parse().ok()
}

/// LookAtAnimation::LookAtAnimation: |a| capped at 89 (`89 <= |a|` gives 89).
pub fn arc_cap(a: f32) -> f32 {
    let abs = if 0.0 <= a { a } else { -a };
    if ARC_CAP <= abs { ARC_CAP } else { abs }
}

pub fn fixed_order_mul(l: [f32; 4], a: [f32; 4]) -> [f32; 4] {
    let p = |i: usize, j: usize| f64::from(l[i]) * f64::from(a[j]);
    [
        (((p(0, 0) - p(1, 1)) - p(2, 2)) - p(3, 3)) as f32,
        (((p(0, 1) + p(1, 0)) + p(3, 2)) - p(2, 3)) as f32,
        (((p(2, 0) - p(3, 1)) + p(0, 2)) + p(1, 3)) as f32,
        (((p(2, 1) + p(3, 0)) - p(1, 2)) + p(0, 3)) as f32,
    ]
}

/// The degrees-to-radians double YawPitchRoll multiplies by.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// Pitch's radians-to-degrees double.
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;

pub fn yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> [f32; 4] {
    let rad = |d: f32| (f64::from(d) * DEG_TO_RAD) as f32;
    let (yaw, pitch, roll) = (rad(yaw), rad(pitch), rad(roll));
    let p = quaternion([1.0, 0.0, 0.0], pitch);
    let y = quaternion([0.0, 0.0, 1.0], yaw);
    let r = quaternion([0.0, 1.0, 0.0], roll);
    fixed_order_mul(r, fixed_order_mul(p, y))
}

pub fn quaternion_yaw(q: [f32; 4]) -> f32 {
    let [w, x, y, z] = q.map(f64::from);
    let dx = ((y * x - z * w) * 2.0) as f32;
    let dy = (1.0 - (x * x + z * z) * 2.0) as f32;
    if dy == 0.0 && dx == 0.0 {
        return 0.0;
    }
    let radians = (-f64::from(dx)).atan2(f64::from(dy)) as f32;
    (f64::from(radians) * RAD_TO_DEG) as f32
}

/// Pitch, degrees: Quaternion::ydir (stored as floats), its x and y squared (floats)
/// and summed (y² + x², a float), the root (a float), atan2(z, root) (a float) times.
pub fn quaternion_pitch(q: [f32; 4]) -> f32 {
    let [x, y, z] = ydir(q);
    let xx = (f64::from(x) * f64::from(x)) as f32;
    let yy = (f64::from(y) * f64::from(y)) as f32;
    let sum = (f64::from(yy) + f64::from(xx)) as f32;
    let root = f64::from(sum).sqrt() as f32;
    let angle = f64::from(z).atan2(f64::from(root)) as f32;
    (f64::from(angle) * RAD_TO_DEG) as f32
}

/// RotationArc: both vectors through Vector::Normalize, the cross product
/// and the dot (floats), (0, 1, 0, 0) for opposite vectors (dot <= -1), else s = sqrt(2 (dot + 1))
/// (the sum doubled on the stack, stored, rooted, stored) and (s / 2, cross / s).
pub fn rotation_arc(from: [f32; 3], to: [f32; 3]) -> [f32; 4] {
    let a = normalize(from).map(f64::from);
    let b = normalize(to).map(f64::from);
    let cross = [(b[2] * a[1] - b[1] * a[2]) as f32, (b[0] * a[2] - b[2] * a[0]) as f32, (b[1] * a[0] - b[0] * a[1]) as f32];
    let dot = ((b[1] * a[1] + b[0] * a[0]) + b[2] * a[2]) as f32;
    if dot <= -1.0 {
        return [0.0, 1.0, 0.0, 0.0];
    }
    let twice = ((f64::from(dot) + 1.0) * 2.0) as f32;
    let s = f64::from(twice).sqrt() as f32;
    let over = |c: f32| (f64::from(c) / f64::from(s)) as f32;
    [(f64::from(s) / 2.0) as f32, over(cross[0]), over(cross[1]), over(cross[2])]
}

/// The bone's world y axis as Control computes it: (0, 1, 0) for w = ±1 (the
/// shortcut = 1 allows), else each product stored as a float first, then x and y.
fn bone_ydir([w, x, y, z]: [f32; 4]) -> [f32; 2] {
    if w == 1.0 || w == -1.0 {
        return [0.0, 1.0];
    }
    let p = |a: f32, b: f32| f64::from((f64::from(a) * f64::from(b)) as f32);
    let (xx, zz, xy, zw) = (p(x, x), p(z, z), p(x, y), p(z, w));
    [((xy - zw) * 2.0) as f32, (1.0 - (zz + xx) * 2.0) as f32]
}

/// `x` held at or above `-limit` (`x <= -limit`, or a NaN, gives `-limit`), then at or below
/// `limit` (anything not below it gives `limit`): Control's two compares, as at.
fn clamp_arc(x: f32, limit: f32) -> f32 {
    let low = -limit;
    let at_least = if !(x > low) { low } else { x };
    if at_least < limit { at_least } else { limit }
}

/// The yaw: the arc (RotationArc) from the bone's world y axis to the direction of the target
/// both flattened, composed with the bone's local orientation; its Yaw, held within ±arc_h. The
/// pitch: Pitch of a turn about X by asin of the normalized direction's z (normalize
/// asin ), within ±arc_v. B = YawPitchRoll(yaw, 0, 0) ⊗ YawPitchRoll(0, pitch, 0).
pub fn control_key(bone_position: [f32; 3], bone_world: [f32; 4], bone_local: [f32; 4], target: [f32; 3], arcs: (f32, f32)) -> [f32; 4] {
    let [ydx, ydy] = bone_ydir(bone_world);
    let d = [target[0] - bone_position[0], target[1] - bone_position[1], target[2] - bone_position[2]];
    let arc = rotation_arc([ydx, ydy, 0.0], [d[0], d[1], 0.0]);
    let yaw = quaternion_yaw(fixed_order_mul(bone_local, arc));
    let dz = normalize(d)[2];
    let up = f64::from(dz).asin() as f32;
    let pitch = quaternion_pitch(quaternion([1.0, 0.0, 0.0], up));
    let (yaw, pitch) = (clamp_arc(yaw, arcs.0), clamp_arc(pitch, arcs.1));
    fixed_order_mul(yaw_pitch_roll(0.0, pitch, 0.0), yaw_pitch_roll(yaw, 0.0, 0.0))
}

/// Control's deactivation test: the Gobs' positions farther apart than
/// `distance` (vector_magnitude : z² + (y² + x²), a float, rooted, a float). A NaN
/// never deactivates.
pub fn too_far(gob: [f32; 3], target_gob: [f32; 3], distance: f32) -> bool {
    let d = [gob[0] - target_gob[0], gob[1] - target_gob[1], gob[2] - target_gob[2]].map(f64::from);
    let squares = ((d[1] * d[1] + d[0] * d[0]) + d[2] * d[2]) as f32;
    let magnitude = f64::from(squares).sqrt() as f32;
    distance < magnitude
}

/// What LookAtAnimation::Control is given: the object's fields and what its two parts'
/// GetWorld answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlIn {
    /// +4: deactivated; : the return already set up.
    pub deactivated: bool,
    pub returned: bool,
    /// != 0: the target's Gob is still there.
    pub has_target: bool,
    pub gob: [f32; 3],
    pub target_gob: [f32; 3],
    pub bone_position: [f32; 3],
    pub bone_world: [f32; 4],
    pub bone_local: [f32; 4],
    pub hook: [f32; 3],
    pub arcs: (f32, f32),
    pub distance: f32,
}

/// What Control writes: None where it writes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlOut {
    pub deactivated: bool,
    pub returned: bool,
    /// Keys B and A (w, x, y, z; the keys store x, y, z, w).
    pub key_b: Option<[f32; 4]>,
    pub key_a: Option<[f32; 4]>,
    pub channel: Option<(f32, f32, f32, u32)>,
    pub flags: Option<u32>,
    pub length: Option<f32>,
}

/// LookAtAnimation::Control, the whole of it: Deactivate (+4 = 1) without a target
/// or past the distance; active, keys A (the bone) and B (`control_key`) and the channel at time
/// 0, weight 1; deactivated and not yet returned, = 1, A = the bone, B = the identity, the
/// channel at time 0, weight 1, flags 9, the animation 0.25 s long; else nothing.
pub fn control(c: &ControlIn) -> ControlOut {
    let mut out = ControlOut { deactivated: c.deactivated, returned: c.returned, key_b: None, key_a: None, channel: None, flags: None, length: None };
    if !c.has_target || too_far(c.gob, c.target_gob, c.distance) {
        out.deactivated = true;
    }
    if !out.deactivated {
        out.key_a = Some(c.bone_local);
        out.key_b = Some(control_key(c.bone_position, c.bone_world, c.bone_local, c.hook, c.arcs));
        out.channel = Some((0.0, 0.0, 1.0, 0));
    } else if !c.returned {
        out.returned = true;
        out.key_a = Some(c.bone_local);
        out.key_b = Some([1.0, 0.0, 0.0, 0.0]);
        out.channel = Some((0.0, 0.0, 1.0, 0));
        out.flags = Some(9);
        out.length = Some(TURN_TIME);
    }
    out
}

/// LookAt's refusal: the client objects farther apart than `distance`, squared
/// sums (z² + y² + x², a float) against distance² (a float).
pub fn out_of_reach(me: [f32; 3], target: [f32; 3], distance: f32) -> bool {
    let d = [target[0] - me[0], target[1] - me[1], target[2] - me[2]].map(f64::from);
    let squares = ((d[0] * d[0] + d[1] * d[1]) + d[2] * d[2]) as f32;
    let reach = (f64::from(distance) * f64::from(distance)) as f32;
    reach < squares
}

/// The look-at channel's time after Animate's step from Control's 0 (looping, flag 8): dt, less
/// one length past the end, held at the end past two.
pub fn active_time(dt: f32) -> f32 {
    let mut t = dt;
    if t > TURN_TIME && dt >= 0.0 {
        t -= TURN_TIME;
        if t > TURN_TIME {
            t = TURN_TIME;
        }
    }
    t.max(0.0)
}

/// A (w, x, y, z) quaternion as glam's.
pub fn to_quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[1], q[2], q[3], q[0])
}

pub fn from_quat(q: Quat) -> [f32; 4] {
    [q.w, q.x, q.y, q.z]
}

/// One Gob's look-at.
#[derive(Clone, Debug)]
pub struct Turn {
    /// The instance whose bone turns (a body, or the head on its headhook).
    pub instance: usize,
    pub bone: usize,
    /// The target's instance and its hook node.
    pub target: usize,
    pub hook: usize,
    pub arcs: (f32, f32),
    pub distance: f32,
    /// Where the bone stands (the last frame's value: Control's key A).
    pub local: Quat,
    /// Deactivated: the return to the identity's time so far (None while active).
    pub returning: Option<(f32, Quat)>,
    /// Solve the settled turn on the next pose instead of stepping (--state from a sidecar
    /// without the bone's recorded orientation).
    pub settle: bool,
}

/// The creatures' looks and the Gobs' turns.
#[derive(Clone, Debug, Default)]
pub struct HeadTurns {
    /// Each body instance's head tracking (appearance.2da; absent: HEADTRACK 0).
    pub tracks: HashMap<usize, HeadTrack>,
    /// : what each body instance looks at.
    pub looking: HashMap<usize, usize>,
    pub turns: Vec<Turn>,
}

/// What the scene answers about an instance for a turn.
pub struct Sight {
    /// The target hook's world position, the target's base position.
    pub hook: Vec3,
    pub target_gob: Vec3,
}

impl HeadTurns {
    /// The turns of `instance` that are still there.
    pub fn of(&self, instance: usize) -> impl Iterator<Item = &Turn> {
        self.turns.iter().filter(move |t| t.instance == instance)
    }

    /// Poses `instance`'s turned bones on `pose` for this frame (Scene::update, before world
    /// space): Control and the channel's step for each turn on it. `base` is the instance's
    /// model-to-world transform this frame, `sights` what each of its turns sees (by index into
    /// `turns`, from `sights_for`).
    pub fn pose(&mut self, instance: usize, sights: &[(usize, Option<Sight>)], pose: &mut Pose, model: &Model, base: Mat4, dt: f32) {
        let gob = base.w_axis.truncate();
        for &(k, ref sight) in sights {
            let Some(turn) = self.turns.get_mut(k) else { continue };
            if turn.instance != instance || turn.bone >= pose.local.len() {
                continue;
            }
            // Control: no target, or out of the distance: deactivate (once).
            if turn.returning.is_none() {
                let gone = match sight {
                    None => true,
                    Some(s) => too_far(gob.to_array(), s.target_gob.to_array(), turn.distance),
                };
                if gone {
                    turn.returning = Some((0.0, turn.local));
                }
            }
            if let Some((t, from)) = turn.returning.as_mut() {
                if dt > 0.0 {
                    *t = (*t + dt).min(TURN_TIME);
                }
                turn.local = from.slerp(Quat::IDENTITY, *t / TURN_TIME);
                pose.local[turn.bone].1 = turn.local;
                continue;
            }
            let Some(sight) = sight else { continue };
            // Key A: the bone where the last frame left it.
            pose.local[turn.bone].1 = turn.local;
            let rounds = if turn.settle { 8 } else { 1 };
            for _ in 0..rounds {
                let world = base * pose.world(model)[turn.bone];
                let (_, rotation, position) = world.to_scale_rotation_translation();
                let key = control_key(position.to_array(), from_quat(rotation.normalize()), from_quat(turn.local), sight.hook.to_array(), turn.arcs);
                let key = to_quat(key);
                turn.local = if turn.settle { key } else { turn.local.slerp(key, active_time(dt) / TURN_TIME) };
                pose.local[turn.bone].1 = turn.local;
            }
            turn.settle = false;
        }
        // A finished return is gone (the bone stays at the identity it reached).
        self.turns.retain(|t| !(t.instance == instance && t.returning.is_some_and(|(time, _)| time >= TURN_TIME)));
    }
}

impl crate::scene::Scene {
    /// The area's head tracks, by the body instances of their creatures (Scene::build).
    pub fn take_head_tracks(&mut self, area: &crate::area::Area) {
        for (i, inst) in self.instances.iter().enumerate() {
            if inst.attach.is_none()
                && inst.placed.kind == crate::area::ObjectKind::Creature
                && let Some(track) = inst.placed.object.and_then(|id| area.head_tracks.get(&id.0))
            {
                self.head_turns.tracks.insert(i, track.clone());
            }
        }
    }

    /// An instance's model-to-world transform as it stands (its own, or its parent node's).
    fn base_of(&self, i: usize) -> Mat4 {
        let inst = &self.instances[i];
        match inst.attach {
            Some((parent, node)) => self.instances.get(parent).and_then(|p| p.world.get(node).copied()).unwrap_or(inst.base),
            None => inst.base,
        }
    }

    /// What each of instance `i`'s turns sees: the target hook's world position (the target's
    /// transform now and its nodes as last posed) and the target's own position.
    pub fn head_turn_sights(&self, i: usize) -> Vec<(usize, Option<Sight>)> {
        self.head_turns
            .turns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.instance == i)
            .map(|(k, t)| {
                let sight = self.instances.get(t.target).map(|target| {
                    let base = self.base_of(t.target);
                    let node = target.model_space.get(t.hook).copied().unwrap_or(Mat4::IDENTITY);
                    Sight { hook: (base * node).w_axis.truncate(), target_gob: base.w_axis.truncate() }
                });
                (k, sight)
            })
            .collect()
    }

    /// The bone's orientation as the instance's pose holds it now.
    fn bone_now(&self, i: usize, bone: usize) -> Quat {
        let inst = &self.instances[i];
        inst.pose.as_ref().and_then(|p| p.local.get(bone)).or_else(|| inst.rest.local.get(bone)).map_or(Quat::IDENTITY, |l| l.1)
    }

    /// Deactivates the turns on `instance` (LookAtAnimation::Deactivate: back to the identity).
    fn deactivate_turns(&mut self, instance: usize) {
        for t in self.head_turns.turns.iter_mut().filter(|t| t.instance == instance && t.returning.is_none()) {
            t.returning = Some((0.0, t.local));
        }
    }

    /// CSWCCreature::LookAt on the body instance `creature`: `target` (a body
    /// instance; None: 0x7f000000) within `distance`. Returns whether a turn was set (LookAt's 1).
    /// Like the engine it changes nothing for the target it already has, clears the look without
    /// HEADTRACK or without a target, and refuses (changing nothing) a target out of reach; the
    /// head instance on the body's headhook gets the same turn on its own bone.
    pub fn look_at(&mut self, creature: usize, target: Option<usize>, distance: f32) -> bool {
        // Nothing while or (a cutscene animation
        // took the creature off its place: `Animator::cutscene_lock`) is set.
        if self.instances.get(creature).and_then(|i| i.client.as_ref()).is_some_and(|c| c.look_blocked || c.anim.cutscene_lock) {
            return false;
        }
        if creature >= self.instances.len() || self.head_turns.looking.get(&creature).copied() == target {
            return false;
        }
        let gobs: Vec<usize> = std::iter::once(creature).chain(self.head_of(creature)).collect();
        let (Some(track), Some(target)) = (self.head_turns.tracks.get(&creature).cloned(), target.filter(|&t| t < self.instances.len())) else {
            self.head_turns.looking.remove(&creature);
            for g in gobs {
                self.deactivate_turns(g);
            }
            return false;
        };
        let (me, other) = (&self.instances[creature], &self.instances[target]);
        if out_of_reach(me.placed.position, other.placed.position, distance) {
            return false;
        }
        // The hook: CAMERAHOOK on a creature, else the node named like the model (its root).
        let hook = if other.placed.kind == crate::area::ObjectKind::Creature { other.model.find(CREATURE_HOOK) } else { Some(0) };
        self.head_turns.looking.insert(creature, target);
        for g in gobs {
            let bone = self.instances[g].model.find(&track.bone);
            match (hook, bone) {
                (Some(hook), Some(bone)) => {
                    let local = self.head_turns.of(g).next().map_or_else(|| self.bone_now(g, bone), |t| t.local);
                    self.head_turns.turns.retain(|t| t.instance != g);
                    self.head_turns.turns.push(Turn { instance: g, bone, target, hook, arcs: track.arcs(), distance: arc_free(distance), local, returning: None, settle: false });
                }
                // Gob::virtual method without the hook or the bone: virtual method.
                _ => self.deactivate_turns(g),
            }
        }
        true
    }

    /// --state: the turn each of the capture's Gobs held (`recorded`: the bone's Part by
    /// instance; None: not recorded, solved settled toward the target), those in `returning`
    /// going back to rest from there. LookAt's reach test is the game's to have passed (it
    /// set ); the Gobs' distance test runs as in any frame.
    pub fn look_at_as_captured(&mut self, creature: usize, target: usize, distance: f32, recorded: &[(usize, Option<Quat>)], returning: &[usize]) -> bool {
        self.head_turns.looking.remove(&creature);
        if !self.look_at(creature, Some(target), f32::MAX) {
            return false;
        }
        let head = self.head_of(creature);
        for t in self.head_turns.turns.iter_mut().filter(|t| t.returning.is_none() && (t.instance == creature || Some(t.instance) == head)) {
            t.distance = arc_free(distance);
            match recorded.iter().find(|(g, _)| *g == t.instance).and_then(|&(_, q)| q) {
                Some(q) => {
                    t.local = q;
                    t.settle = false;
                }
                None => t.settle = true,
            }
            if returning.contains(&t.instance) {
                t.returning = Some((0.0, t.local));
            }
        }
        true
    }
}

/// LookAtAnimation keeps |distance|.
fn arc_free(distance: f32) -> f32 {
    if 0.0 <= distance { distance } else { -distance }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bits of a (w, x, y, z) quaternion given as the game's key (x, y, z, w).
    fn key(x: f32, y: f32, z: f32, w: f32) -> [u32; 4] {
        [w, x, y, z].map(f32::to_bits)
    }

    #[test]
    fn control_matches_expected_numbers() {
        let b = control_key(
            [-133.96387, -12.4409485, 38.62213],
            [0.8761244, 0.07351667, -0.062019605, -0.4723929],
            [0.73323935, -0.038855918, -0.21222644, 0.64483356],
            [-138.14412, -14.608943, 36.6929],
            (12.5, 60.0),
        );
        assert_eq!(b.map(f32::to_bits), key(-0.19204503, 0.021032352, -0.106815904, 0.97532904));
        // RotationArc from a zero vector: Vector::Normalize makes it (1, 0, 0).
        assert_eq!(rotation_arc([0.0; 3], [1.0239944, -1.767453, -1.8558272]).map(f32::to_bits), [0.8279608f32, 0.0, 0.4060866, -0.3867488].map(f32::to_bits));
        assert_eq!(yaw_pitch_roll(338.8869, -275.7019, 0.0).map(f32::to_bits), [0.7288531f32, 0.6597036, -0.12294237, -0.13582908].map(f32::to_bits));
        let q = [-0.5470856, 0.7115834, -0.3584985, -0.25656456];
        assert_eq!((quaternion_pitch(q).to_bits(), quaternion_yaw(q).to_bits()), ((-36.48682f32).to_bits(), 100.343216f32.to_bits()));
    }

    /// The turn itself: a bone facing +Y with a target 30 degrees to its left and level gets
    /// key B = a yaw of 30 about Z; one 60 degrees off is held at the arc; one above pitches
    /// up (about X) and is held at the vertical arc.
    #[test]
    fn the_key_turns_toward_the_target_within_the_arcs() {
        let identity = [1.0, 0.0, 0.0, 0.0];
        let at = |deg: f32, up: f32| {
            let r = deg.to_radians();
            [-(r.sin()) * 2.0, r.cos() * 2.0, 1.6 + up]
        };
        let yaw_of = |q: [f32; 4]| quaternion_yaw(q);
        let b = control_key([0.0, 0.0, 1.6], identity, identity, at(30.0, 0.0), (40.0, 30.0));
        assert!((yaw_of(b) - 30.0).abs() < 1e-3, "{b:?}");
        assert!(quaternion_pitch(b).abs() < 1e-3);
        let b = control_key([0.0, 0.0, 1.6], identity, identity, at(-60.0, 0.0), (40.0, 30.0));
        assert!((yaw_of(b) + 40.0).abs() < 1e-4, "held at the arc: {b:?}");
        let b = control_key([0.0, 0.0, 1.6], identity, identity, at(0.0, 2.0), (40.0, 30.0));
        assert!((quaternion_pitch(b) - 30.0).abs() < 1e-3, "45 degrees up is held at 30: {b:?}");
        let b = control_key([0.0, 0.0, 1.6], identity, identity, at(0.0, 0.5), (40.0, 30.0));
        assert!((quaternion_pitch(b) - 0.5f32.atan2(2.0).to_degrees()).abs() < 1e-2, "{b:?}");
        // The bone already turned 30 degrees (world and local): the same target needs the same 30.
        let turned = yaw_pitch_roll(30.0, 0.0, 0.0);
        let b = control_key([0.0, 0.0, 1.6], turned, turned, at(30.0, 0.0), (40.0, 30.0));
        assert!((yaw_of(b) - 30.0).abs() < 1e-3, "{b:?}");
        // Arcs: the constructor's caps, and the defaults without a HEAD_ARC column.
        assert_eq!((arc_cap(100.0), arc_cap(-30.0), arc_cap(89.0)), (89.0, 30.0, 89.0));
    }

    #[test]
    fn the_channel_steps_by_the_frame_and_wraps_at_a_quarter_second() {
        assert_eq!(active_time(1.0 / 60.0), 1.0 / 60.0);
        assert!((active_time(0.3) - 0.05).abs() < 1e-6);
        assert_eq!(active_time(0.6), TURN_TIME);
        assert_eq!(active_time(0.0), 0.0);
        // Distances: the Gob test is the magnitude against the distance; LookAt's refusal is
        // squared against squared.
        assert!(!too_far([0.0; 3], [3.0, 4.0, 0.0], 5.0) && too_far([0.0; 3], [3.0, 4.0, 0.01], 5.0));
        assert!(!too_far([0.0; 3], [f32::NAN, 0.0, 0.0], 1.0), "a NaN never deactivates");
        assert!(!out_of_reach([0.0; 3], [6.0, 8.0, 0.0], 10.0) && out_of_reach([0.0; 3], [6.0, 8.0, 0.1], 10.0));
    }

    #[test]
    fn head_tracking_reads_appearance_as_lookat_does() {
        let mut t = TwoDA::new(["label", "headtrack", "head_arc_h", "head_arc_v", "headbone"].map(String::from).to_vec());
        t.push_row("0", ["a", "1", "30", "15", ""].map(String::from).to_vec());
        t.push_row("1", ["b", "0", "30", "15", ""].map(String::from).to_vec());
        t.push_row("2", ["c", "1", "", "", "Neck_g"].map(String::from).to_vec());
        t.push_row("3", ["d", "", "", "", ""].map(String::from).to_vec());
        assert_eq!(HeadTrack::from_appearance(&t, 0), Some(HeadTrack { arc_h: 30.0, arc_v: 15.0, bone: "hturn_g".into() }));
        assert_eq!(HeadTrack::from_appearance(&t, 1), None, "HEADTRACK 0");
        assert_eq!(HeadTrack::from_appearance(&t, 2), Some(HeadTrack { arc_h: 40.0, arc_v: 30.0, bone: "Neck_g".into() }), "blank arcs: 40 and 30");
        assert_eq!(HeadTrack::from_appearance(&t, 3), None, "a failed read is 0");
        assert_eq!(HeadTrack::from_appearance(&t, 9), None);
    }
}
