//! Who looks at whom in a conversation: CGuiInGame's ( section
//! 16, "Head turns", "In conversations").
//!
//! Not modelled: the / lists (filled by SetLockOrientationInDialog and
//! SetLockHeadFollowInDialog; taken as empty), a reply row's own Listener (taken as none), the
//! client's turn to the new orientation over frames (redemption sets it at once, as the server's
//! SetOrientation does).

use crate::pick::normalize;

/// No object.
pub const INVALID: u32 = 0x7f00_0000;
pub const DISTANCE: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Talkers {
    pub speaker: u32,
    pub listener: u32,
    pub speaker_before: u32,
    pub listener_before: u32,
    pub first_player: u32,
}

impl Default for Talkers {
    fn default() -> Talkers {
        Talkers { speaker: INVALID, listener: INVALID, speaker_before: INVALID, listener_before: INVALID, first_player: INVALID }
    }
}

impl Talkers {
    /// (0x7cbfxx-0x7cc0xx): an entry's speaker and listener (`listener` INVALID for
    /// none), `player` its sixth argument (the conversation's player creature).
    pub fn entry(&mut self, speaker: u32, listener: u32, player: u32) {
        let listener = if self.first_player == INVALID {
            self.first_player = player;
            if listener == INVALID { player } else { listener }
        } else if listener == INVALID {
            if speaker == self.speaker { player } else { self.speaker }
        } else {
            listener
        };
        self.listener_before = self.listener;
        self.listener = listener;
        self.speaker_before = self.speaker;
        self.speaker = speaker;
    }

    /// : the reply list (not the lone "continue" row): `player` speaks to the speaker
    /// before (the party's leader, CSWParty::GetCharacter(0), else the player creature).
    pub fn replies(&mut self, player: u32) {
        self.listener_before = self.listener;
        self.listener = self.speaker;
        self.speaker_before = self.speaker;
        self.speaker = player;
    }

    /// HandleDialogSelection: a reply chosen whose row listener is `listener` (INVALID: none).
    pub fn chosen(&mut self, listener: u32) {
        self.listener_before = self.listener;
        self.listener = if listener == INVALID { self.speaker } else { listener };
        self.speaker_before = self.speaker;
        self.speaker = self.first_player;
    }

    /// start for camera angle 5: the pair before, when there is one, is the pair.
    pub fn angle_five(&mut self) {
        if self.speaker_before != INVALID {
            self.speaker = self.speaker_before;
            self.listener = self.listener_before;
        }
    }
}

/// The dot product as x87 code sums it: `z*z'; y*y'; x*x'`, then
/// (x + y) + z, stored as a float.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [ax, ay, az] = a.map(f64::from);
    let [bx, by, bz] = b.map(f64::from);
    ((ax * bx + ay * by) + az * bz) as f32
}

/// The new orientation gives a creature at `me` with orientation `facing`
/// that looks at `other`, with its appearance's HEAD_ARC_H `arc_h` (GetHeadTurnHorizontal):
/// `facing` itself when the head reaches (the angle to the other at most `arc_h`), else the
/// normalized facing turned about +Z by the angle less (`arc_h` + 1) toward the other.
pub fn turn(facing: [f32; 3], me: [f32; 3], other: [f32; 3], arc_h: f32) -> [f32; 3] {
    let d = normalize([other[0] - me[0], other[1] - me[1], other[2] - me[2]]);
    let n = normalize(facing);
    // The cosine, held within [-1, 1].
    let mut c = dot(n, d);
    if (c as f64) > 1.0 {
        c = 1.0;
    }
    if (c as f64) < -1.0 {
        c = -1.0;
    }
    let c = (c as f64 / 1.0) as f32;
    let mut angle = ((c as f64).acos() as f32 as f64 * 57.295_776_367_187_5) as f32;
    if !angle.is_finite() {
        angle = 0.0;
    }
    if !(arc_h < angle) {
        return facing;
    }
    let mut angle = (angle as f64 - (arc_h as f64 + 1.0)) as f32;
    // The side: n x +Z = (n.y, -n.x, 0); the other on its positive side turns the other way.
    let cross = [(n[1] as f64 * 1.0 - n[2] as f64 * 0.0) as f32, (n[2] as f64 * 0.0 - n[0] as f64 * 1.0) as f32, (n[0] as f64 * 0.0 - n[1] as f64 * 0.0) as f32];
    if dot(d, cross) > 0.0 {
        angle = (angle as f64 * -1.0) as f32;
    }
    // Quaternion::Quaternion((0, 0, 1), angle x 0.0174532923847) and the rotation of n
    // its nine products as floats, each part (C + B) + A in doubles; w = +-1 skips it.
    let q = tsl_world::object::quaternion([0.0, 0.0, 1.0], (angle as f64 * 0.017_453_292_384_743_69) as f32);
    let [w, x, y, z] = q;
    if w == 1.0 || w == -1.0 {
        return n;
    }
    let p = |a: f32, b: f32| (a as f64 * b as f64) as f32;
    let (xx, yy, zz, xy, xz, xw, yz, yw, zw) = (p(x, x), p(y, y), p(z, z), p(x, y), p(x, z), p(x, w), p(y, z), p(y, w), p(z, w));
    let f = |v: f32| v as f64;
    let [nx, ny, nz] = n.map(f64::from);
    let one = |a: f32, b: f32| 1.0 - (f(a) + f(b)) * 2.0;
    let rx = nz * ((f(yw) + f(xz)) * 2.0) + (ny * ((f(xy) - f(zw)) * 2.0) + nx * one(zz, yy));
    let ry = nz * ((f(yz) - f(xw)) * 2.0) + (ny * one(zz, xx) + nx * ((f(zw) + f(xy)) * 2.0));
    let rz = nz * one(yy, xx) + (ny * ((f(xw) + f(yz)) * 2.0) + nx * ((f(xz) - f(yw)) * 2.0));
    [rx as f32, ry as f32, rz as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The talkers through a conversation: the first entry (no listener: the player), the reply
    /// list (the player to the speaker), a reply chosen, the owner again (the player), another
    /// speaker (the one before), an entry with its own listener, angle 5.
    #[test]
    fn the_talkers_follow_the_gui_s_rules() {
        let (owner, pc, mira) = (10, 1, 20);
        let mut t = Talkers::default();
        t.entry(owner, INVALID, pc);
        assert_eq!((t.speaker, t.listener, t.speaker_before, t.listener_before, t.first_player), (owner, pc, INVALID, INVALID, pc));
        t.replies(pc);
        assert_eq!((t.speaker, t.listener, t.speaker_before, t.listener_before), (pc, owner, owner, pc));
        t.chosen(INVALID);
        assert_eq!((t.speaker, t.listener), (pc, pc), "the first entry's player to the speaker before (the player, after the reply list)");
        t.entry(owner, INVALID, pc);
        assert_eq!((t.speaker, t.listener), (owner, pc), "a new speaker without a listener speaks to the one before");
        t.entry(owner, INVALID, pc);
        assert_eq!((t.speaker, t.listener), (owner, pc), "the same speaker on: the player");
        t.entry(mira, INVALID, pc);
        assert_eq!((t.speaker, t.listener, t.speaker_before, t.listener_before), (mira, owner, owner, pc));
        t.entry(owner, mira, pc);
        assert_eq!((t.speaker, t.listener), (owner, mira));
        t.angle_five();
        assert_eq!((t.speaker, t.listener), (mira, owner), "angle 5 keeps the pair before");
    }

    /// The body turn: within the arc nothing turns (the facing as it was, not normalized); past
    /// it the body turns by the excess plus a degree, toward the other, either side.
    #[test]
    fn the_body_turns_only_past_the_head_s_arc() {
        let me = [0.0, 0.0, 0.0];
        // 30 degrees left of +Y, arc 40: the head reaches.
        let left30 = [-(30f32.to_radians().sin()), 30f32.to_radians().cos(), 0.0];
        assert_eq!(turn([0.0, 2.0, 0.0], me, left30, 40.0), [0.0, 2.0, 0.0]);
        // 90 degrees left (-X), arc 40: the body turns 49 degrees left.
        let r = turn([0.0, 1.0, 0.0], me, [-5.0, 0.0, 0.0], 40.0);
        let yaw = (-r[0]).atan2(r[1]).to_degrees();
        assert!((yaw - 49.0).abs() < 1e-3, "{yaw}");
        assert!((r[0] * r[0] + r[1] * r[1] - 1.0).abs() < 1e-5 && r[2] == 0.0);
        // 90 degrees right (+X): 49 degrees right.
        let r = turn([0.0, 1.0, 0.0], me, [5.0, 0.0, 0.0], 40.0);
        let yaw = (-r[0]).atan2(r[1]).to_degrees();
        assert!((yaw + 49.0).abs() < 1e-3, "{yaw}");
        // Behind: 180 degrees, arc 30: 149 degrees.
        let r = turn([0.0, 1.0, 0.0], me, [0.0, -3.0, 0.0], 30.0);
        let yaw = (-r[0]).atan2(r[1]).to_degrees().abs();
        assert!((yaw - 149.0).abs() < 1e-2, "{yaw}");
    }
}
