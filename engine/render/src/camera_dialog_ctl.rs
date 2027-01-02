//! The behaviour at the game's offsets:
//! - the object it moves (the camera's Gob: SetPosition 0x5c, SetOrientation 0x60, the
//! scene 0x104)
//! - the camera angle (1 the speaker, 2 over the listener's shoulder, 3 the pair from the
//! side, 6 a placed camera)
//! - set when the shot's ray was blocked (or the talkers stand at one point): the camera then
//! pulls in to the hit and angle 1's framing is used (without)
//! - four (listener, speaker, side) entries, side 0 for an empty one.

use crate::control::{magnitude, rotate};
use crate::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
use crate::rk4::{add3, scale3, sub3};
use tsl_world::object::{normalize, yaw};

/// GetType.
pub const TYPE: u32 = 0x106d;
/// The dispatch table.
pub const VTABLE: u32 = 0x009a_8438;
/// The placed camera's angle.
pub const PLACED: i32 = 6;
/// Minimum lens clearance (meters) from the speaker's head so tight angle-1 / blocked shots
/// (e.g. Kreia's hood and face) never place the lens inside the speaker's mesh.
pub const MIN_SPEAKER_HEAD_CLEARANCE: f32 = 0.72;
/// Minimum lens clearance (meters) from the listener's head on over-the-shoulder shots.
pub const MIN_LISTENER_HEAD_CLEARANCE: f32 = 0.48;
/// Clearance margin (meters) kept in front of any walkmesh wall hit reported by `segment_hit`.
pub const WALL_CLEARANCE_MARGIN: f32 = 0.10;

fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

fn sanitize3(v: [f32; 3]) -> [f32; 3] {
    if finite3(v) { v } else { [0.0; 3] }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// : when non-zero they replace the angle's share of the
/// way from the listener (`k`), its distance factor (`h`) and its yaw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overrides {
    pub k: f32,
    pub h: f32,
    pub yaw: f32,
}

/// CSWBehaviorCameraDialog's own fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraDialog {
    pub speaker_height: f32,
    pub listener_height: f32,
    pub camera_height: f32,
    pub target_height: f32,
    pub distance: f32,
    pub angle: i32,
    pub yaw_offset: f32,
    pub pitch_offset: f32,
    pub blocked: u32,
    pub in_conversation: u32,
    pub run_base: u32,
    pub placed_position: [f32; 3],
    pub placed_orientation: [f32; 4],
    pub speaker: u32,
    pub listener: u32,
    pub speaker_part: bool,
    pub listener_part: bool,
    /// : (listener, speaker, side) ×4.
    pub pairs: [(u32, u32, u32); 4],
}

/// The talkers' parts Control and the side choice ask about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talker {
    Speaker,
    Listener,
}

/// What the behaviour reaches outside itself.
pub trait DialogCameraHost {
    /// CAurBehavior::Control.
    fn behavior_control(&mut self, dt: f32) -> bool;
    fn part_position(&mut self, who: Talker) -> [f32; 3];
    /// The part's virtual method("CAMERAHOOK", position out, orientation out): the hook's
    /// position, None when the part has none.
    fn camera_hook(&mut self, who: Talker) -> Option<[f32; 3]>;
    /// The object's SetPosition (0x5c) and SetOrientation (0x60).
    fn set_object_position(&mut self, p: [f32; 3]);
    fn set_object_orientation(&mut self, q: [f32; 4]);
    /// The scene's segment test with a CHitInfo that
    /// skips the two parts and the talkers' heads: the hit, None for none.
    fn segment_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<[f32; 3]>;
    /// The camera's field of view.
    fn set_view_angle(&mut self, fov: f32);
}

/// What (the shot's set-up) reaches besides the behaviour's own host.
pub trait ShotHost: DialogCameraHost {
    /// then the object's virtual methods (all three asked; the
    /// first that answers is the model): whether the model's part is there, and
    /// its height offset (0xd8). None: no object; Some(None): none of the three answers.
    fn talker_model(&mut self, id: u32) -> Option<Option<(bool, f32)>>;
    fn set_part(&mut self, who: Talker, present: bool);
    fn add_dependency(&mut self, who: Talker);
}

/// numbers for an angle: k ( of its frame: the aim's share of the way from
/// the listener), h (the camera's distance factor), the yaw, and the four height factors (the
/// speaker's, the listener's, the aim's and the camera's, times the distance between them).
fn numbers(angle: i32) -> (f32, f32, f32, [f32; 4]) {
    match angle {
        3 => (0.5, 1.5, 90.0, [0.0, 0.0, -0.2, 0.3]),
        2 => (0.3, 0.8, 30.0, [-0.1, -0.05, 0.0, 0.0]),
        _ => (1.0, 0.5, 30.0, [0.0; 4]),
    }
}

impl CameraDialog {
    pub fn new(in_conversation: u32, dirty: (i32, u32, u32)) -> CameraDialog {
        CameraDialog {
            speaker_height: 0.0,
            listener_height: 0.0,
            camera_height: 0.0,
            target_height: 0.0,
            distance: 0.0,
            angle: dirty.0,
            yaw_offset: 0.0,
            pitch_offset: 0.0,
            blocked: 0,
            in_conversation,
            run_base: 1,
            placed_position: [0.0; 3],
            placed_orientation: [1.0, 0.0, 0.0, 0.0],
            speaker: dirty.1,
            listener: dirty.2,
            speaker_part: false,
            listener_part: false,
            pairs: [(u32::MAX, u32::MAX, 0); 4],
        }
    }

    pub fn side_of(&self, speaker: u32, listener: u32) -> u32 {
        for &(l, s, side) in &self.pairs {
            if side == 0 {
                return 0;
            }
            if s == speaker && l == listener {
                return side;
            }
            if s == listener && l == speaker {
                return if side == 2 { 1 } else { 2 };
            }
        }
        0
    }

    pub fn pair_side(&mut self, speaker: u32, listener: u32, choose: impl FnOnce(&mut CameraDialog) -> u32) -> u32 {
        let mut i = 0;
        while i <= 3 && self.pairs[i].2 != 0 {
            let (l, s, side) = self.pairs[i];
            if (s == speaker && l == listener) || (s == listener && l == speaker) {
                return if self.in_conversation == 0 { self.side_of(speaker, listener) } else { side };
            }
            i += 1;
        }
        if i == 4 {
            i = 0;
        }
        let side = choose(self);
        self.pairs[i] = (listener, speaker, side);
        side
    }

    pub fn set_placed(&mut self, host: &mut impl DialogCameraHost, angle: i32, position: [f32; 3], orientation: [f32; 4], fov: Option<f32>) {
        if angle != PLACED {
            return;
        }
        self.blocked = 0;
        if let Some(fov) = fov {
            host.set_view_angle(fov);
        }
        self.angle = PLACED;
        self.placed_position = position;
        self.placed_orientation = orientation;
    }

    pub fn apply_placed(&self, host: &mut impl DialogCameraHost) {
        host.set_object_position(self.placed_position);
        host.set_object_orientation(self.placed_orientation);
    }

    pub fn control(&mut self, host: &mut impl DialogCameraHost, dt: f32, overrides: &Overrides) -> u32 {
        if self.run_base == 1 && !host.behavior_control(dt) {
            return 1;
        }
        let mut side = 0;
        if self.angle != PLACED {
            if !self.speaker_part || !self.listener_part {
                return 1;
            }
            side = self.side_of(self.speaker, self.listener);
            if side == 0 {
                return 1;
            }
        }
        let mut position = self.placed_position;
        let mut orientation = self.placed_orientation;
        if self.in_conversation != 0 {
            if self.angle != PLACED {
                let l = host.part_position(Talker::Listener);
                let s = host.part_position(Talker::Speaker);
                (position, orientation) = self.place(host, self.angle, side, s, l, position, overrides);
            }
        } else if self.angle != PLACED {
            let mut s = host.part_position(Talker::Speaker);
            let mut l = host.part_position(Talker::Listener);
            s[2] = (f64::from(s[2]) + f64::from(0.1f32)) as f32;
            l[2] = (f64::from(l[2]) + f64::from(0.1f32)) as f32;
            // (The pair's midpoint and its height are worked out here and not used.)
            s[2] += self.speaker_height;
            l[2] += self.listener_height;
            if let Some(hook) = host.camera_hook(Talker::Speaker) {
                s = hook;
            }
            if let Some(hook) = host.camera_hook(Talker::Listener) {
                l = hook;
            }
            (position, orientation) = self.place(host, self.angle, side, s, l, position, overrides);
        }
        host.set_object_position(position);
        let roll = crate::control::roll(orientation);
        let pitch = quaternion_pitch(orientation) + self.pitch_offset;
        let turned = quaternion_yaw(orientation) + self.yaw_offset;
        host.set_object_orientation(yaw_pitch_roll(turned, pitch, roll));
        1
    }

    /// : where the camera goes for `angle` on `side` between the speaker `s` and the
    /// listener `l`, and its orientation. `out` is what the caller's position held (angles other
    /// than 1, 2 and 3 leave its x and y). Returns (position, orientation).
    #[allow(clippy::too_many_arguments)]
    pub fn place(&mut self, host: &mut impl DialogCameraHost, angle: i32, side: u32, s: [f32; 3], l: [f32; 3], out: [f32; 3], o: &Overrides) -> ([f32; 3], [f32; 4]) {
        let (mut s, mut l) = (sanitize3(s), sanitize3(l));
        let mut out = sanitize3(out);
        let dir;
        let aim;
        if s == l {
            l = [(f64::from(1.5f32) + f64::from(s[0])) as f32, (f64::from(1.5f32) + f64::from(s[1])) as f32, (f64::from(0.1f32) + f64::from(s[2])) as f32];
            self.blocked = 1;
        }
        let (mut k, mut h, mut turn, [zs, zl, za, zc]) = numbers(angle);
        if o.k != 0.0 && o.k.is_finite() {
            k = o.k;
        }
        if o.h != 0.0 && o.h.is_finite() {
            h = o.h;
        }
        if o.yaw != 0.0 && o.yaw.is_finite() {
            turn = o.yaw;
        }
        if side == 2 {
            turn = -turn;
        }
        let by = |factor: f32, dist: f32| (f64::from(factor) / 1.0 * f64::from(dist)) as f32;
        if self.in_conversation != 0 {
            let (a, b) = (self.speaker_height, self.listener_height);
            if angle != 1 {
                let dist = magnitude(sub3(l, s));
                let ds = by(zs, dist);
                let dl = by(zl, dist);
                let da = by(za, dist) + self.target_height;
                let dc = by(zc, dist) + self.camera_height;
                l[2] += b;
                l[2] += dl;
                s[2] += a;
                s[2] += ds;
                let mut p = add3(l, scale3(sub3(s, l), k));
                p[2] += da;
                aim = p;
                dir = rotate(yaw_pitch_roll(turn, 0.0, 0.0), sub3(s, l));
                out = self.angle_23(angle, aim, dir, h, out);
                out[2] += dc;
            } else {
                turn = if side == 2 { -30.0 } else { 30.0 };
                s[2] += a;
                l[2] += a;
                aim = self.angle_1_aim(s, l);
                dir = normalize(rotate(yaw_pitch_roll(turn, 0.0, 0.0), sub3(s, l)));
                let n = normalize(dir);
                out = sub3(aim, [0.5 * n[0], 0.5 * n[1], 0.5 * n[2]]);
                out[2] += 0.0;
                out[2] += self.camera_height;
            }
            if self.blocked != 0
                && let Some(hit) = host.segment_hit(aim, out)
                && finite3(hit)
            {
                let n = normalize(sub3(hit, aim));
                out = sub3(hit, [WALL_CLEARANCE_MARGIN * n[0], WALL_CLEARANCE_MARGIN * n[1], WALL_CLEARANCE_MARGIN * n[2]]);
            }
        } else if angle == 1 || self.blocked == 1 {
            turn = if side == 2 { -30.0 } else { 30.0 };
            l[2] = s[2];
            let mut p = self.angle_1_aim(s, l);
            dir = normalize(rotate(yaw_pitch_roll(turn, 0.0, 0.0), sub3(s, l)));
            let lean = if self.blocked == 0 { self.distance } else { 0.0 };
            p[2] = (-f64::from(lean) * f64::from(0.2f32) + f64::from(p[2])) as f32;
            aim = p;
            let reach = (f64::from(lean) + 0.5) as f32;
            let n = normalize(dir);
            out = sub3(aim, [reach * n[0], reach * n[1], reach * n[2]]);
            out[2] += 0.0;
            out[2] += self.camera_height;
            out[2] = (f64::from(lean) * f64::from(0.2f32) + f64::from(out[2])) as f32;
        } else {
            let dist = magnitude(sub3(l, s));
            let ds = by(zs, dist);
            let dl = by(zl, dist);
            let da = by(za, dist) + self.target_height;
            let dc = by(zc, dist) + self.camera_height;
            l[2] += dl;
            s[2] += ds;
            let mut p = add3(l, scale3(sub3(s, l), k));
            p[2] += da;
            aim = p;
            dir = rotate(yaw_pitch_roll(turn, 0.0, 0.0), sub3(s, l));
            out = self.angle_23(angle, aim, dir, h, out);
            out[2] += dc;
        }
        let (clamped_out, shifted_laterally) = self.enforce_head_clearance_and_los(host, s, l, aim, dir, out);
        out = clamped_out;
        let look = sub3(aim, out);
        let look_dir = if magnitude(look) > 1e-4 { normalize(look) } else { normalize(dir) };
        let pitch = (f64::from(tsl_items::spawn_bag::pitch(look_dir)) + 90.0) as f32;
        let heading = if shifted_laterally && (look[0] * look[0] + look[1] * look[1]) > 1e-6 {
            yaw(look_dir)
        } else {
            yaw(normalize(dir))
        };
        let safe_pitch = if pitch.is_finite() { pitch } else { 90.0 };
        let safe_heading = if heading.is_finite() { heading } else { 0.0 };
        (sanitize3(out), yaw_pitch_roll(safe_heading, safe_pitch, 0.0))
    }

    /// Reinforces speaker and listener head clearance with walkmesh LOS checks so tight angle-1
    /// shots (e.g. Kreia close-ups) or blocked-ray pull-ins never place the lens inside a talker's
    /// head or behind a wall. Leaves normal unobstructed framing untouched.
    fn enforce_head_clearance_and_los(
        &self,
        host: &mut impl DialogCameraHost,
        s: [f32; 3],
        l: [f32; 3],
        aim: [f32; 3],
        dir: [f32; 3],
        mut out: [f32; 3],
    ) -> ([f32; 3], bool) {
        let mut shifted_laterally = false;
        let s_diff = sub3(out, s);
        let s_dist = magnitude(s_diff);
        if s_dist < MIN_SPEAKER_HEAD_CLEARANCE {
            let pull = if s_dist > 1e-4 {
                normalize(s_diff)
            } else {
                let d_mag = magnitude(dir);
                if d_mag > 1e-4 {
                    let dn = normalize(dir);
                    [-dn[0], -dn[1], -dn[2]]
                } else {
                    [0.0, -1.0, 0.0]
                }
            };
            let desired = add3(s, scale3(pull, MIN_SPEAKER_HEAD_CLEARANCE));
            let cand = match host.segment_hit(s, desired) {
                Some(hit) if finite3(hit) => {
                    let hit_dist = magnitude(sub3(hit, s));
                    let safe_dist = (hit_dist - WALL_CLEARANCE_MARGIN)
                        .max(s_dist)
                        .min(MIN_SPEAKER_HEAD_CLEARANCE);
                    add3(s, scale3(pull, safe_dist))
                }
                _ => desired,
            };
            // Verify clear LOS from `aim` to `cand` so backing out never crosses a partition wall.
            out = match host.segment_hit(aim, cand) {
                Some(hit) if finite3(hit) => {
                    let hn = normalize(sub3(hit, aim));
                    let safe_hit = sub3(hit, scale3(hn, WALL_CLEARANCE_MARGIN));
                    if magnitude(sub3(safe_hit, s)) >= s_dist { safe_hit } else { out }
                }
                _ => cand,
            };
        }

        // Guard against clipping into the listener's head on tight over-the-shoulder shots.
        if magnitude(sub3(s, l)) > 0.05 {
            let l_diff = sub3(out, l);
            let l_dist = magnitude(l_diff);
            if l_dist < MIN_LISTENER_HEAD_CLEARANCE {
                let sl = sub3(s, l);
                let lat_raw = [-sl[1], sl[0], 0.0];
                let lat = if magnitude(lat_raw) > 1e-4 {
                    normalize(lat_raw)
                } else {
                    [1.0, 0.0, 0.0]
                };
                let preferred = if dot3(l_diff, lat) >= 0.0 {
                    lat
                } else {
                    [-lat[0], -lat[1], -lat[2]]
                };
                let target_r = MIN_LISTENER_HEAD_CLEARANCE + 0.04;
                let cur_s_dist = magnitude(sub3(out, s));
                for side in [preferred, [-preferred[0], -preferred[1], -preferred[2]]] {
                    let along = dot3(l_diff, side);
                    let perp = sub3(l_diff, scale3(side, along));
                    let perp_sq = dot3(perp, perp);
                    let need_along = (target_r * target_r - perp_sq).max(0.0).sqrt();
                    let push = (need_along - along).max(0.0);
                    let cand = add3(out, scale3(side, push));
                    if host.segment_hit(s, cand).is_none()
                        && host.segment_hit(aim, cand).is_none()
                        && magnitude(sub3(cand, s)) >= cur_s_dist.min(MIN_SPEAKER_HEAD_CLEARANCE) - 1e-3
                    {
                        out = cand;
                        shifted_laterally = true;
                        break;
                    }
                }
            }
        }
        (sanitize3(out), shifted_laterally)
    }

    /// Angle 1's aim: 0.2 from the speaker toward the listener, 0.04 down (the double
    /// -0.03999999910593033), plus TarHeightOffset.
    fn angle_1_aim(&self, s: [f32; 3], l: [f32; 3]) -> [f32; 3] {
        let s = sanitize3(s);
        let l = sanitize3(l);
        let diff = sub3(s, l);
        let n = if magnitude(diff) > 1e-5 { normalize(diff) } else { [0.0, 1.0, 0.0] };
        let off = [0.2f32 * n[0], 0.2 * n[1], 0.2 * n[2]];
        let mut aim = sub3(s, off);
        aim[2] = (f64::from(aim[2]) + f64::from(-0.04f32)) as f32;
        aim[2] += if self.target_height.is_finite() { self.target_height } else { 0.0 };
        aim
    }

    /// Angles 2 and 3's camera: `h` times the turned line back from the aim (angle 2 also 0.15 of
    /// it, normalized); other angles leave `out`.
    fn angle_23(&self, angle: i32, aim: [f32; 3], dir: [f32; 3], h: f32, out: [f32; 3]) -> [f32; 3] {
        let mut out = out;
        if angle == 2 {
            let n = normalize(dir);
            let off = [0.15f32 * n[0], 0.15 * n[1], 0.15 * n[2]];
            let back = add3(scale3(dir, h), off);
            out = sub3(aim, back);
        }
        if angle == 3 {
            out = sub3(aim, scale3(dir, h));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_up(&mut self, host: &mut impl ShotHost, speaker: u32, listener: u32, angle: i32, camera_height: f32, target_height: f32, distance: f32, overrides: &Overrides) {
        if angle == PLACED {
            return;
        }
        // Only hold an existing angle-3 two-shot when it actually succeeded unblocked AND already
        // frames the new speaker (otherwise a ray-blocked close-up fallback or a speaker cut to a
        // third participant, e.g. 003Atton E37 Kreia -> E38 Atton, would stay frozen on the old speaker).
        if self.angle == 3 && angle == 3 && self.blocked == 0 && (speaker == self.speaker || speaker == self.listener) {
            return;
        }
        self.blocked = 0;
        host.set_view_angle(55.0);
        let Some(Some((part, height))) = host.talker_model(speaker) else { return };
        host.set_part(Talker::Speaker, part);
        self.speaker_part = part;
        self.speaker_height = height;
        host.add_dependency(Talker::Speaker);
        let Some(Some((part, height))) = host.talker_model(listener) else { return };
        host.set_part(Talker::Listener, part);
        self.listener_part = part;
        self.listener_height = height;
        host.add_dependency(Talker::Listener);
        self.speaker = speaker;
        self.listener = listener;
        self.camera_height = camera_height;
        self.target_height = target_height;
        self.distance = if f64::from(distance) < f64::from(0.001f32) && f64::from(distance) > f64::from(-0.001f32) { 0.0 } else { distance };
        let side = self.pair_side(speaker, listener, |me| me.choose_side(host, overrides));
        let mut s = host.part_position(Talker::Speaker);
        let mut l = host.part_position(Talker::Listener);
        s[2] = (f64::from(s[2]) + f64::from(0.1f32)) as f32;
        l[2] = (f64::from(l[2]) + f64::from(0.1f32)) as f32;
        let mut mid = add3(scale3(sub3(l, s), 0.5), s);
        mid[2] = ((((f64::from(self.speaker_height) - f64::from(self.listener_height)) / 2.0) + f64::from(self.speaker_height)) + f64::from(mid[2])) as f32;
        let camera = if self.in_conversation != 0 {
            let l = host.part_position(Talker::Listener);
            let s = host.part_position(Talker::Speaker);
            self.place(host, angle, side, s, l, [0.0; 3], overrides).0
        } else {
            s[2] += self.speaker_height;
            l[2] += self.listener_height;
            if let Some(hook) = host.camera_hook(Talker::Speaker) {
                s = hook;
            }
            if let Some(hook) = host.camera_hook(Talker::Listener) {
                l = hook;
            }
            self.place(host, angle, side, s, l, [0.0; 3], overrides).0
        };
        let mut blocked = 0u32;
        if angle == 3 {
            blocked += host.segment_hit(mid, camera).is_some() as u32;
            if self.in_conversation == 0 {
                blocked += host.segment_hit(s, camera).is_some() as u32;
                blocked += host.segment_hit(l, camera).is_some() as u32;
            }
        } else {
            blocked += host.segment_hit(s, camera).is_some() as u32;
        }
        if blocked != 0 {
            self.blocked = 1;
        }
        self.angle = angle;
        self.run_base = 0;
        self.control(host, 0.0, overrides);
        self.run_base = 1;
    }

    pub fn choose_side(&mut self, host: &mut impl DialogCameraHost, overrides: &Overrides) -> u32 {
        let mut s = host.part_position(Talker::Speaker);
        let mut l = host.part_position(Talker::Listener);
        s[2] = (f64::from(s[2]) + f64::from(0.1f32)) as f32;
        l[2] = (f64::from(l[2]) + f64::from(0.1f32)) as f32;
        let mut mid = add3(scale3(sub3(l, s), 0.5), s);
        mid[2] = ((((f64::from(self.speaker_height) - f64::from(self.listener_height)) / 2.0) + f64::from(self.speaker_height)) + f64::from(mid[2])) as f32;
        if self.in_conversation == 0 {
            s[2] += self.speaker_height;
            l[2] += self.listener_height;
            if let Some(hook) = host.camera_hook(Talker::Speaker) {
                s = hook;
            }
            if let Some(hook) = host.camera_hook(Talker::Listener) {
                l = hook;
            }
        }
        let mut camera = [0.0f32; 3];
        let mut blocked = [0u32; 2];
        for (which, side) in [(0usize, 2u32), (1usize, 1u32)] {
            // Angle 3 from the midpoint.
            let (p, _) = self.place(host, 3, side, s, l, camera, overrides);
            camera = p;
            blocked[which] += host.segment_hit(mid, camera).is_some() as u32;
            if self.in_conversation == 0 {
                blocked[which] += host.segment_hit(s, camera).is_some() as u32;
                blocked[which] += host.segment_hit(l, camera).is_some() as u32;
            }
            // Angle 2 over each shoulder: the speaker's line, then the listener's.
            let (p, _) = self.place(host, 2, side, s, l, camera, overrides);
            camera = p;
            blocked[which] += host.segment_hit(s, camera).is_some() as u32;
            let other = if side == 2 { 1 } else { 2 };
            let (p, _) = self.place(host, 2, other, l, s, camera, overrides);
            camera = p;
            blocked[which] += host.segment_hit(l, camera).is_some() as u32;
        }
        if blocked[1] < blocked[0] { 1 } else { 2 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockDialogHost {
        speaker: [f32; 3],
        listener: [f32; 3],
        /// Optional planar wall at `y == wall_y` blocking segments crossing it.
        wall_y: Option<f32>,
    }

    impl DialogCameraHost for MockDialogHost {
        fn behavior_control(&mut self, _dt: f32) -> bool {
            true
        }
        fn part_position(&mut self, who: Talker) -> [f32; 3] {
            match who {
                Talker::Speaker => self.speaker,
                Talker::Listener => self.listener,
            }
        }
        fn camera_hook(&mut self, _who: Talker) -> Option<[f32; 3]> {
            None
        }
        fn set_object_position(&mut self, _p: [f32; 3]) {}
        fn set_object_orientation(&mut self, _q: [f32; 4]) {}
        fn segment_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<[f32; 3]> {
            let wy = self.wall_y?;
            let dy = to[1] - from[1];
            if dy.abs() < 1e-6 {
                return None;
            }
            let t = (wy - from[1]) / dy;
            if t > 0.0 && t <= 1.0 {
                Some([
                    from[0] + (to[0] - from[0]) * t,
                    wy,
                    from[2] + (to[2] - from[2]) * t,
                ])
            } else {
                None
            }
        }
        fn set_view_angle(&mut self, _fov: f32) {}
    }

    #[test]
    fn angle_1_speaker_closeup_enforces_head_clearance() {
        // Kreia close-up scenario: speaker at origin, listener 1.8m away in -Y.
        let speaker = [0.0, 0.0, 1.6];
        let listener = [0.0, -1.8, 1.6];
        let mut host = MockDialogHost { speaker, listener, wall_y: None };
        let mut dlg = CameraDialog::new(1, (1, 10, 20));
        let (pos, orient) = dlg.place(&mut host, 1, 1, speaker, listener, [0.0; 3], &Overrides::default());
        let dist = magnitude(sub3(pos, speaker));
        assert!(
            dist >= MIN_SPEAKER_HEAD_CLEARANCE - 1e-3,
            "angle-1 closeup must keep lens >= {MIN_SPEAKER_HEAD_CLEARANCE} m from speaker head, got {dist:.3}"
        );
        assert!(orient.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn speaker_head_clearance_respects_wall_los_guard() {
        let speaker = [0.0, 0.0, 1.6];
        let listener = [0.0, -1.8, 1.6];
        // Wall sits 0.58 m behind speaker along -Y (closer than MIN_SPEAKER_HEAD_CLEARANCE = 0.72).
        let mut host = MockDialogHost { speaker, listener, wall_y: Some(-0.58) };
        let mut dlg = CameraDialog::new(1, (1, 10, 20));
        dlg.blocked = 1;
        let (pos, _) = dlg.place(&mut host, 1, 1, speaker, listener, [0.0; 3], &Overrides::default());
        assert!(
            pos[1] > -0.58,
            "camera must stay in front of wall at y=-0.58, got y={:.3}",
            pos[1]
        );
        assert!(host.segment_hit(speaker, pos).is_none(), "camera must preserve clear LOS to speaker");
    }

    #[test]
    fn over_the_shoulder_shot_nudges_clear_of_listener_head() {
        let speaker = [0.0, 0.0, 1.6];
        // Very tight talker spacing where vanilla angle-2 lands right near the listener's head.
        let listener = [0.0, -0.85, 1.6];
        let mut host = MockDialogHost { speaker, listener, wall_y: None };
        let mut dlg = CameraDialog::new(1, (2, 10, 20));
        let (pos, orient) = dlg.place(&mut host, 2, 1, speaker, listener, [0.0; 3], &Overrides::default());
        let l_dist = magnitude(sub3(pos, listener));
        let s_dist = magnitude(sub3(pos, speaker));
        assert!(
            l_dist >= MIN_LISTENER_HEAD_CLEARANCE - 1e-3,
            "over-the-shoulder camera must stay >= {MIN_LISTENER_HEAD_CLEARANCE} m from listener head, got {l_dist:.3}"
        );
        assert!(s_dist >= MIN_SPEAKER_HEAD_CLEARANCE - 1e-3, "speaker clearance preserved: {s_dist:.3}");
        assert!(orient.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn nan_talker_inputs_produce_finite_camera_pose() {
        let mut host = MockDialogHost { speaker: [0.0; 3], listener: [1.0, 0.0, 0.0], wall_y: None };
        let mut dlg = CameraDialog::new(1, (1, 1, 2));
        let (pos, orient) = dlg.place(
            &mut host,
            1,
            1,
            [f32::NAN, 0.0, 1.5],
            [0.0, f32::INFINITY, 1.5],
            [f32::NEG_INFINITY, 0.0, 0.0],
            &Overrides { k: f32::NAN, h: f32::INFINITY, yaw: f32::NAN },
        );
        assert!(pos.iter().all(|v| v.is_finite()));
        assert!(orient.iter().all(|v| v.is_finite()));
    }
}
