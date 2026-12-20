//! The anim base keeps a Gob and calls its virtuals; the
//! [`Gob`] trait is exactly those calls, in the order and with the arguments the engine makes them
//! so a test (or the scene) sees what the Gob is told. Every function that needs the Gob does
//! nothing and answers "no Gob" when there is none, as the engine does.

use crate::head_turn::{fixed_order_mul, quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
use crate::saber::slerp;
use tsl_world::object::{quaternion, yaw as vector_yaw};

/// The number of highlight slots (Hilite's `slot < 5`).
pub const HILITE_SLOTS: usize = 5;

/// SetLean's scale: the lean (-1 to 1) in degrees of roll.
pub const LEAN_SCALE: f32 = 5.0;

/// The Gob's virtual functions the anim base calls.
pub trait Gob {
    fn position(&self) -> [f32; 3];
    /// : the orientation (w, x, y, z).
    fn orientation(&self) -> [f32; 4];
    fn set_orientation(&mut self, q: [f32; 4]);
    fn bounds(&self) -> ([f32; 3], [f32; 3]);
    /// : the colour, the alpha and whether it propagates to the
    /// attached Gobs.
    fn set_colour_shift(&mut self, colour: [f32; 3], alpha: f32, propagate: bool);
    fn set_illumination(&mut self, illumination: [f32; 3], propagate: bool);
    fn set_env_map(&mut self, name: &str);
    /// and : the animation flags of the Gob's newest
    /// animation (see [`flag_add`], [`flag_remove`]).
    fn add_flags(&mut self, flags: u32);
    fn remove_flags(&mut self, flags: u32);
    fn set_motion_blur(&mut self, on: bool);
    fn set_distortion(&mut self, on: bool);
}

/// Gob::virtual method on the animation's flag word: the bits are or-ed in.
pub fn flag_add(field: u32, flags: u32) -> u32 {
    field | flags
}

/// Gob::virtual method on the animation's flag word: when the word and the argument are
/// both non-zero the argument is SUBTRACTED (`sub`, not `and not`): removing a bit that is not
/// set borrows from the others.
pub fn flag_remove(field: u32, flags: u32) -> u32 {
    if field != 0 && flags != 0 { field.wrapping_sub(flags) } else { field }
}

/// A CSWCAnimBase's own fields.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimBase {
    /// : the highlight colours.
    pub colours: [[f32; 3]; HILITE_SLOTS],
    /// : which are on.
    pub on: [bool; HILITE_SLOTS],
    /// : Hilite's third argument per slot (kept; RefreshHilite only asks whether it is set).
    pub flag: [u32; HILITE_SLOTS],
    /// : the alpha (SetAlpha's).
    pub alpha: f32,
    /// : the lean in degrees (SetLean's).
    pub lean: f32,
    pub smooth: [f32; 4],
    pub env_map: String,
    pub env_map_on: bool,
}

impl Default for AnimBase {
    /// What the constructor leaves: no highlight, alpha 1, no lean. (The smoothed
    /// quaternion is written by the constructor too; (1, 0, 0, 0) stands for it until
    /// first runs: the first slerp then turns it half way.)
    fn default() -> AnimBase {
        AnimBase { colours: [[0.0; 3]; HILITE_SLOTS], on: [false; HILITE_SLOTS], flag: [0; HILITE_SLOTS], alpha: 1.0, lean: 0.0, smooth: [1.0, 0.0, 0.0, 0.0], env_map: String::new(), env_map_on: false }
    }
}

impl AnimBase {
    pub fn add_animation_flag(&self, gob: Option<&mut dyn Gob>, flags: u32) -> bool {
        match gob {
            Some(g) => {
                g.add_flags(flags);
                true
            }
            None => false,
        }
    }

    pub fn remove_animation_flag(&self, gob: Option<&mut dyn Gob>, flags: u32) -> bool {
        match gob {
            Some(g) => {
                g.remove_flags(flags);
                true
            }
            None => false,
        }
    }

    /// Hilite: slot below 5 on a Gob: the colour, the slot on, the flag kept, then
    /// RefreshHilite; answers whether it did.
    pub fn hilite(&mut self, gob: Option<&mut dyn Gob>, colour: [f32; 3], slot: u8, flag: u32) -> bool {
        let Some(g) = gob else { return false };
        if slot >= HILITE_SLOTS as u8 {
            return false;
        }
        let s = slot as usize;
        self.colours[s] = colour;
        self.on[s] = true;
        self.flag[s] = flag;
        self.refresh_with(g);
        true
    }

    /// UnHilite: the slot off, then RefreshHilite.
    pub fn unhilite(&mut self, gob: Option<&mut dyn Gob>, slot: u8) -> bool {
        let Some(g) = gob else { return false };
        if slot >= HILITE_SLOTS as u8 {
            return false;
        }
        self.on[slot as usize] = false;
        self.refresh_with(g);
        true
    }

    /// SetAlpha: only for `which` 0xff (the char -1) and with a Gob. The alpha is
    /// kept, then the first slot that is on tints the Gob with its colour and the alpha
    /// else white does. (The illumination is left as it is.)
    pub fn set_alpha(&mut self, gob: Option<&mut dyn Gob>, alpha: f32, which: u8) -> bool {
        let Some(g) = gob else { return false };
        if which != 0xff {
            return false;
        }
        self.alpha = alpha;
        match self.first_on() {
            Some(s) => g.set_colour_shift(self.colours[s], alpha, true),
            None => g.set_colour_shift([1.0; 3], alpha, true),
        }
        true
    }

    pub fn refresh_hilite(&self, gob: Option<&mut dyn Gob>) {
        if let Some(g) = gob {
            self.refresh_with(g);
        }
    }

    fn refresh_with(&self, g: &mut dyn Gob) {
        match self.first_on() {
            Some(s) => {
                g.set_illumination(self.colours[s], true);
                g.set_colour_shift(self.colours[s], self.alpha, true);
            }
            None => {
                g.set_illumination([0.0; 3], true);
                g.set_colour_shift([1.0; 3], self.alpha, true);
            }
        }
    }

    fn first_on(&self) -> Option<usize> {
        self.on.iter().position(|&on| on)
    }

    pub fn set_env_map(&mut self, gob: Option<&mut dyn Gob>, on: bool, remember: bool, name: &str) -> bool {
        let Some(g) = gob else { return false };
        g.set_env_map(if on { name } else { "" });
        if remember {
            self.env_map = name.to_string();
            self.env_map_on = on;
        }
        true
    }

    pub fn set_env_map_for(&mut self, gob: Option<&mut dyn Gob>, which: u8, on: bool, remember: bool, name: &str) -> bool {
        if which != 0xff {
            return false;
        }
        self.set_env_map(gob, on, remember, name)
    }

    /// RestoreEnvMap: the remembered map back (or "" when its switch is off).
    pub fn restore_env_map(&self, gob: Option<&mut dyn Gob>) {
        if let Some(g) = gob {
            g.set_env_map(if self.env_map_on { &self.env_map } else { "" });
        }
    }

    /// SetLean: the lean clamped to -1..1 (a NaN stays one) times 5.0, a float.
    pub fn set_lean(&mut self, lean: f32) {
        let low = if lean < -1.0 { -1.0 } else { lean };
        let clamped = if low > 1.0 { 1.0 } else { low };
        self.lean = (f64::from(clamped) * f64::from(LEAN_SCALE)) as f32;
    }

    /// Lean: the Gob's orientation turned to its own yaw and pitch with the lean as
    /// the roll (YawPitchRoll, degrees).
    pub fn apply_lean(&self, gob: Option<&mut dyn Gob>) {
        if let Some(g) = gob {
            let q = g.orientation();
            g.set_orientation(yaw_pitch_roll(quaternion_yaw(q), quaternion_pitch(q), self.lean));
        }
    }

    /// SetMotionBlur: the Gob's byte, `on` being non-zero; answers whether there is a Gob.
    pub fn set_motion_blur(&self, gob: Option<&mut dyn Gob>, on: bool) -> bool {
        match gob {
            Some(g) => {
                g.set_motion_blur(on);
                true
            }
            None => false,
        }
    }

    /// SetMaxMotionBlurLength: nothing but whether there is a Gob.
    pub fn set_max_motion_blur_length(&self, gob: Option<&dyn Gob>) -> bool {
        gob.is_some()
    }

    pub fn set_distortion(&self, gob: Option<&mut dyn Gob>, on: bool) {
        if let Some(g) = gob {
            g.set_distortion(on);
        }
    }

    pub fn track(&mut self, gob: Option<&mut dyn Gob>, direction: [f32; 3], facing: [f32; 3]) {
        let Some(g) = gob else { return };
        let angle = (90.0 - f64::from(pitch_of_direction(direction))) as f32;
        let axis = cross_z(direction);
        let radians = (f64::from(angle) * 0.017_453_292_384_743_69) as f32;
        let turn = quaternion(axis, radians);
        let blended = slerp(turn, self.smooth, 0.5);
        self.smooth = turn;
        let yaw = vector_yaw(facing);
        g.set_orientation(fixed_order_mul(yaw_pitch_roll(yaw, 0.0, 0.0), blended));
    }
}

/// `Pitch(Vector)` of the direction gets: the angle above the XY plane
/// in degrees, atan2(z, hypot(x, y)) with the squares and the sum stored as floats.
fn pitch_of_direction(v: [f32; 3]) -> f32 {
    let xx = (f64::from(v[0]) * f64::from(v[0])) as f32;
    let yy = (f64::from(v[1]) * f64::from(v[1])) as f32;
    let sum = (f64::from(yy) + f64::from(xx)) as f32;
    let root = f64::from(sum).sqrt() as f32;
    let angle = f64::from(v[2]).atan2(f64::from(root)) as f32;
    (f64::from(angle) * 57.295_776_367_187_5) as f32
}

/// axis: the static Z axis (0, 0, 1) crossed with the direction, each component
/// `a.y * p.z - a.z * p.y` (the two products exact, the difference stored as a float).
fn cross_z(p: [f32; 3]) -> [f32; 3] {
    let a = [0.0f64, 0.0, 1.0];
    let p = p.map(f64::from);
    [(p[2] * a[1] - p[1] * a[2]) as f32, (p[0] * a[2] - p[2] * a[0]) as f32, (p[1] * a[0] - p[0] * a[1]) as f32]
}

/// What GetCenterPoint and read of the world.
pub struct View<'a> {
    /// The Gob's position, orientation (w, x, y, z) and bounding box.
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub bounds: ([f32; 3], [f32; 3]),
    pub camera_position: [f32; 3],
    pub camera_orientation: [f32; 4],
    /// : the identity shortcut (a Gob orientation of w = ±1 is not rotated by).
    pub identity_shortcut: bool,
    pub gui: (i16, i16),
    /// The camera's dispatch table : a world point to its screen position (0 to 1 across and
    /// down; z is the depth).
    pub project: &'a dyn Fn([f32; 3]) -> [f32; 3],
}

/// Quaternion::zdir: where the quaternion (w, x, y, z) turns the z axis, each
/// component stored as a float.
pub fn zdir(q: [f32; 4]) -> [f32; 3] {
    let [w, x, y, z] = q.map(f64::from);
    [((y * w + z * x) * 2.0) as f32, ((z * y - x * w) * 2.0) as f32, (1.0 - (y * y + x * x) * 2.0) as f32]
}

/// dotProd: `a.x * b.x + a.y * b.y + a.z * b.z` summed in order and stored as a
/// float (the products of two floats are exact in a double).
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let p = |i: usize| f64::from(a[i]) * f64::from(b[i]);
    ((p(0) + p(1)) + p(2)) as f32
}

/// The eight corners of the bounding box in the order the engine lists them.
fn corners(min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 8] {
    [
        [min[0], min[1], min[2]],
        [max[0], max[1], max[2]],
        [min[0], min[1], max[2]],
        [min[0], max[1], min[2]],
        [max[0], min[1], min[2]],
        [min[0], max[1], max[2]],
        [max[0], min[1], max[2]],
        [max[0], max[1], min[2]],
    ]
}

/// The corner turned by the Gob's orientation and moved to its position (the loop of both
/// functions): the rotation is skipped when the shortcut is on and w is ±1; otherwise each
/// component is `z*A + (y*B + x*C)` with the products of the quaternion stored as floats first
/// and the sums in the x87's double; then `operator*` adds the position.
fn place(c: [f32; 3], q: [f32; 4], position: [f32; 3], shortcut: bool) -> [f32; 3] {
    let [w, x, y, z] = q;
    let rotated = if shortcut && (w == 1.0 || w == -1.0) {
        c
    } else {
        let sq = |a: f32, b: f32| f64::from((f64::from(a) * f64::from(b)) as f32);
        let (xx, yy, zz) = (sq(x, x), sq(y, y), sq(z, z));
        let (xy, xz, xw) = (sq(x, y), sq(x, z), sq(x, w));
        let (yz, yw, zw) = (sq(y, z), sq(y, w), sq(z, w));
        let [px, py, pz] = c.map(f64::from);
        [
            (pz * ((yw + xz) * 2.0) + (py * ((xy - zw) * 2.0) + px * (1.0 - (zz + yy) * 2.0))) as f32,
            (pz * ((yz - xw) * 2.0) + (py * (1.0 - (zz + xx) * 2.0) + px * ((zw + xy) * 2.0))) as f32,
            (pz * (1.0 - (yy + xx) * 2.0) + (py * ((xw + yz) * 2.0) + px * ((xz - yw) * 2.0))) as f32,
        ]
    };
    [0, 1, 2].map(|i| (f64::from(rotated[i]) + f64::from(position[i])) as f32)
}

/// The direction away from the camera's view that both functions measure depth along:
/// the negated zdir of the camera's orientation.
fn back(view: &View) -> [f32; 3] {
    zdir(view.camera_orientation).map(|c| -c)
}

/// `a <= b` as the compare-and-test sequences of the engine take it (unordered fails).
fn le(a: f32, b: f32) -> bool {
    a <= b
}

pub fn center_point(view: &View) -> (u8, [f32; 2]) {
    let centre = center_world(view);
    let d = back(view);
    // fVar4 (the centre's depth, kept as a double) against the camera's: `fcomp` then
    // `test ah, 5; jp`: 2 when the centre's is not above the camera's (equal or below).
    let ahead = dot(centre, d);
    let camera = dot(view.camera_position, d);
    let code = if camera < ahead { 1 } else { 2 };
    let p = (view.project)(centre);
    let (w, h) = (f32::from(view.gui.0), f32::from(view.gui.1));
    (code, [(f64::from(w) * f64::from(p[0])) as f32, (f64::from(h) * f64::from(p[1])) as f32])
}

/// GetCenterPoint's world point, before the camera's calls: the middle of the box of the Gob's eight
/// corners turned by its orientation and moved to its position (`view`'s camera fields are not read).
pub fn center_world(view: &View) -> [f32; 3] {
    let (min, max) = view.bounds;
    let mut lo = [f32::MAX; 3];
    let mut hi = [-f32::MAX; 3];
    for c in corners(min, max) {
        let p = place(c, view.orientation, view.position, view.identity_shortcut);
        for i in 0..3 {
            lo[i] = if p[i] <= lo[i] { p[i] } else { lo[i] };
            hi[i] = if hi[i] <= p[i] { p[i] } else { hi[i] };
        }
    }
    // Vector::operator-= is `max - min`; the constant 2.0 is not 0, so
    // vectorComponentMult scales it by 1 / 2.0 (a float); operator* adds the minimum.
    let diff = [0, 1, 2].map(|i| (f64::from(hi[i]) - f64::from(lo[i])) as f32);
    let half = (1.0 / f64::from(2.0f32)) as f32;
    let scaled = diff.map(|c| (f64::from(half) * f64::from(c)) as f32);
    [0, 1, 2].map(|i| (f64::from(scaled[i]) + f64::from(lo[i])) as f32)
}

pub fn bounding_rect(view: &View, near: f32) -> Option<[i32; 4]> {
    let (min, max) = view.bounds;
    let d = back(view);
    let (mut lx, mut ly, mut hx, mut hy) = (f32::MAX, f32::MAX, -f32::MAX, -f32::MAX);
    for c in corners(min, max) {
        let p = place(c, view.orientation, view.position, view.identity_shortcut);
        // Vector::operator-= (p - camera position), then its dot with the view direction:
        // `fld near; fcompp; test ah, 1`: not above `near` is a miss.
        let rel = [0, 1, 2].map(|i| (f64::from(p[i]) - f64::from(view.camera_position[i])) as f32);
        if le(dot(rel, d), near) {
            return None;
        }
        let s = (view.project)(p);
        lx = if s[0] <= lx { s[0] } else { lx };
        ly = if s[1] <= ly { s[1] } else { ly };
        hx = if hx <= s[0] { s[0] } else { hx };
        hy = if hy <= s[1] { s[1] } else { hy };
    }
    let (w, h) = (f64::from(view.gui.0), f64::from(view.gui.1));
    let trunc = |v: f64| v as i32;
    Some([trunc(w * f64::from(lx)), trunc(h * f64::from(ly)), trunc((f64::from(hx) - f64::from(lx)) * w), trunc((f64::from(hy) - f64::from(ly)) * h)])
}

/// What the anim base's calls leave on a scene instance that the renderer does not draw yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GobState {
    /// The newest animation's flag word.
    pub anim_flags: u32,
    pub motion_blur: bool,
    pub distortion: bool,
    /// The environment map's texture name ("" none).
    pub env_map: String,
    /// An orientation set by Lean or the smoothing (w, x, y, z); None: the placement's facing.
    pub orientation: Option<[f32; 4]>,
}

/// A scene instance as the anim base's Gob: the colour shift and illumination go to the
/// instance's [`crate::gob_material::GobMaterial`] (and, with `propagate`, to the instances
/// attached to it: PropagateColorShifting hands them to the Gob's attached Gobs), the
/// rest to its [`GobState`].
pub struct SceneGob<'a> {
    pub instances: &'a mut [crate::scene::Instance],
    pub index: usize,
}

impl SceneGob<'_> {
    fn targets(&self, propagate: bool) -> Vec<usize> {
        let mut targets = vec![self.index];
        if propagate {
            targets.extend((0..self.instances.len()).filter(|&i| self.instances[i].attach.is_some_and(|(parent, _)| parent == self.index)));
        }
        targets
    }
}

impl Gob for SceneGob<'_> {
    fn position(&self) -> [f32; 3] {
        self.instances[self.index].placed.position
    }
    fn orientation(&self) -> [f32; 4] {
        let i = &self.instances[self.index];
        i.gob_state.orientation.unwrap_or_else(|| quaternion([0.0, 0.0, 1.0], i.placed.facing))
    }
    fn set_orientation(&mut self, q: [f32; 4]) {
        self.instances[self.index].gob_state.orientation = Some(q);
    }
    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let [lo, hi] = self.instances[self.index].model.bounding_box;
        (lo, hi)
    }
    fn set_colour_shift(&mut self, colour: [f32; 3], alpha: f32, propagate: bool) {
        for t in self.targets(propagate) {
            let m = &mut self.instances[t].gob.material;
            m.shift = 1;
            m.colour = colour;
            m.alpha = alpha;
            self.instances[t].gob.alpha = alpha;
        }
    }
    fn set_illumination(&mut self, illumination: [f32; 3], propagate: bool) {
        for t in self.targets(propagate) {
            let m = &mut self.instances[t].gob.material;
            m.illuminate = 1;
            m.illumination = illumination;
        }
    }
    fn set_env_map(&mut self, name: &str) {
        self.instances[self.index].gob_state.env_map = name.to_string();
    }
    fn add_flags(&mut self, flags: u32) {
        let s = &mut self.instances[self.index].gob_state;
        s.anim_flags = flag_add(s.anim_flags, flags);
    }
    fn remove_flags(&mut self, flags: u32) {
        let s = &mut self.instances[self.index].gob_state;
        s.anim_flags = flag_remove(s.anim_flags, flags);
    }
    fn set_motion_blur(&mut self, on: bool) {
        self.instances[self.index].gob_state.motion_blur = on;
    }
    fn set_distortion(&mut self, on: bool) {
        self.instances[self.index].gob_state.distortion = on;
    }
}

impl crate::scene::Scene {
    /// Runs one of the anim base's calls on instance `i` (its fields and its Gob); None for an
    /// instance that is not there.
    pub fn with_anim_base<R>(&mut self, i: usize, f: impl FnOnce(&mut AnimBase, &mut dyn Gob) -> R) -> Option<R> {
        let mut base = std::mem::take(&mut self.instances.get_mut(i)?.anim_base);
        let r = f(&mut base, &mut SceneGob { instances: &mut self.instances, index: i });
        self.instances[i].anim_base = base;
        Some(r)
    }

    /// CSWCAnimBase::Hilite on instance `i` (the hover highlight, the visual effects' slot 3).
    pub fn hilite(&mut self, i: usize, colour: [f32; 3], slot: u8, flag: u32) -> bool {
        self.with_anim_base(i, |b, g| b.hilite(Some(g), colour, slot, flag)).unwrap_or(false)
    }

    /// CSWCAnimBase::UnHilite.
    pub fn unhilite(&mut self, i: usize, slot: u8) -> bool {
        self.with_anim_base(i, |b, g| b.unhilite(Some(g), slot)).unwrap_or(false)
    }

    /// CSWCAnimBase::SetAlpha (the stealth fade) for the whole object (the byte 0xff).
    pub fn set_alpha(&mut self, i: usize, alpha: f32) -> bool {
        self.with_anim_base(i, |b, g| b.set_alpha(Some(g), alpha, 0xff)).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spy {
        calls: Vec<String>,
        orientation: [f32; 4],
    }

    impl Gob for Spy {
        fn position(&self) -> [f32; 3] {
            [0.0; 3]
        }
        fn orientation(&self) -> [f32; 4] {
            self.orientation
        }
        fn set_orientation(&mut self, q: [f32; 4]) {
            self.orientation = q;
            self.calls.push(format!("orient {:?}", q.map(f32::to_bits)));
        }
        fn bounds(&self) -> ([f32; 3], [f32; 3]) {
            ([0.0; 3], [0.0; 3])
        }
        fn set_colour_shift(&mut self, c: [f32; 3], a: f32, p: bool) {
            self.calls.push(format!("shift {c:?} {a} {p}"));
        }
        fn set_illumination(&mut self, c: [f32; 3], p: bool) {
            self.calls.push(format!("illum {c:?} {p}"));
        }
        fn set_env_map(&mut self, name: &str) {
            self.calls.push(format!("env {name}"));
        }
        fn add_flags(&mut self, f: u32) {
            self.calls.push(format!("add {f:#x}"));
        }
        fn remove_flags(&mut self, f: u32) {
            self.calls.push(format!("remove {f:#x}"));
        }
        fn set_motion_blur(&mut self, on: bool) {
            self.calls.push(format!("blur {on}"));
        }
        fn set_distortion(&mut self, on: bool) {
            self.calls.push(format!("distortion {on}"));
        }
    }

    #[test]
    fn flags_remove_subtracts() {
        // : `*(iVar1 + 8) -= param_1` when both are non-zero.
        assert_eq!(flag_add(0x10, 0x200), 0x210);
        assert_eq!(flag_remove(0x210, 0x200), 0x10);
        assert_eq!(flag_remove(0x10, 0x200), 0x10u32.wrapping_sub(0x200));
        assert_eq!(flag_remove(0, 0x200), 0);
        assert_eq!(flag_remove(0x30, 0), 0x30);
    }

    #[test]
    fn nothing_without_a_gob() {
        let mut a = AnimBase::default();
        assert!(!a.hilite(None, [1.0, 0.0, 0.0], 0, 0));
        assert!(!a.unhilite(None, 0));
        assert!(!a.set_alpha(None, 0.5, 0xff));
        assert!(!a.set_env_map(None, true, true, "x"));
        assert!(!a.add_animation_flag(None, 0x10));
        assert!(!a.remove_animation_flag(None, 0x10));
        assert!(!a.set_motion_blur(None, true));
        assert!(!a.set_max_motion_blur_length(None));
        assert_eq!(a, AnimBase::default());
    }

    #[test]
    fn hilite_slot_five_is_refused() {
        let mut a = AnimBase::default();
        let mut g = Spy::default();
        assert!(!a.hilite(Some(&mut g), [1.0; 3], 5, 1));
        assert!(!a.unhilite(Some(&mut g), 200));
        assert!(g.calls.is_empty());
        assert!(a.on.iter().all(|&o| !o));
    }

    #[test]
    fn hilite_refreshes_with_the_first_slot_on() {
        let mut a = AnimBase::default();
        let mut g = Spy::default();
        assert!(a.hilite(Some(&mut g), [0.0, 1.0, 0.0], 3, 1));
        assert_eq!(g.calls, ["illum [0.0, 1.0, 0.0] true", "shift [0.0, 1.0, 0.0] 1 true"]);
        g.calls.clear();
        // A lower slot wins.
        assert!(a.hilite(Some(&mut g), [1.0, 0.0, 0.0], 1, 0));
        assert_eq!(g.calls, ["illum [1.0, 0.0, 0.0] true", "shift [1.0, 0.0, 0.0] 1 true"]);
        g.calls.clear();
        assert!(a.unhilite(Some(&mut g), 1));
        assert_eq!(g.calls, ["illum [0.0, 1.0, 0.0] true", "shift [0.0, 1.0, 0.0] 1 true"]);
        g.calls.clear();
        // None left: the illumination zero, white at the kept alpha.
        assert!(a.unhilite(Some(&mut g), 3));
        assert_eq!(g.calls, ["illum [0.0, 0.0, 0.0] true", "shift [1.0, 1.0, 1.0] 1 true"]);
        assert_eq!(a.flag[1], 0);
    }

    #[test]
    fn set_alpha_needs_the_byte_ff_and_leaves_the_illumination() {
        let mut a = AnimBase::default();
        let mut g = Spy::default();
        assert!(!a.set_alpha(Some(&mut g), 0.25, 0));
        assert!(!a.set_alpha(Some(&mut g), 0.25, 0xfe));
        assert_eq!(a.alpha, 1.0);
        assert!(a.set_alpha(Some(&mut g), 0.25, 0xff));
        assert_eq!(g.calls, ["shift [1.0, 1.0, 1.0] 0.25 true"]);
        g.calls.clear();
        a.hilite(Some(&mut g), [0.5, 0.5, 0.0], 2, 0);
        g.calls.clear();
        a.set_alpha(Some(&mut g), 0.75, 0xff);
        assert_eq!(g.calls, ["shift [0.5, 0.5, 0.0] 0.75 true"]);
        // The kept alpha is the next refresh's.
        g.calls.clear();
        a.refresh_hilite(Some(&mut g));
        assert_eq!(g.calls, ["illum [0.5, 0.5, 0.0] true", "shift [0.5, 0.5, 0.0] 0.75 true"]);
    }

    #[test]
    fn env_map_is_remembered_only_on_request() {
        let mut a = AnimBase::default();
        let mut g = Spy::default();
        assert!(a.set_env_map(Some(&mut g), true, false, "vdu_envmap001"));
        assert_eq!(g.calls, ["env vdu_envmap001"]);
        assert!(!a.env_map_on);
        g.calls.clear();
        a.restore_env_map(Some(&mut g));
        assert_eq!(g.calls, ["env "]);
        g.calls.clear();
        assert!(a.set_env_map(Some(&mut g), true, true, "vdu_envmap002"));
        a.set_env_map(Some(&mut g), false, false, "other");
        a.restore_env_map(Some(&mut g));
        assert_eq!(g.calls, ["env vdu_envmap002", "env ", "env vdu_envmap002"]);
        // The switch off: "" even with a name (and remembered, that is what comes back).
        g.calls.clear();
        a.set_env_map(Some(&mut g), false, true, "keep");
        a.restore_env_map(Some(&mut g));
        assert_eq!(g.calls, ["env ", "env "]);
        assert_eq!(a.env_map, "keep");
        // The second variant wants the byte 0xff.
        assert!(!a.set_env_map_for(Some(&mut g), 0, true, true, "x"));
        assert!(a.set_env_map_for(Some(&mut g), 0xff, true, true, "x"));
    }

    #[test]
    fn set_lean_clamps_and_scales() {
        let mut a = AnimBase::default();
        for (given, kept) in [(0.5f32, 2.5f32), (-0.25, -1.25), (3.0, 5.0), (-3.0, -5.0), (1.0, 5.0), (-1.0, -5.0), (0.0, 0.0)] {
            a.set_lean(given);
            assert_eq!(a.lean.to_bits(), kept.to_bits(), "{given}");
        }
        a.set_lean(f32::NAN);
        assert!(a.lean.is_nan());
        a.set_lean(f32::INFINITY);
        assert_eq!(a.lean, 5.0);
        a.set_lean(f32::NEG_INFINITY);
        assert_eq!(a.lean, -5.0);
    }

    #[test]
    fn lean_keeps_yaw_and_pitch() {
        let mut a = AnimBase::default();
        a.set_lean(1.0);
        let mut g = Spy { orientation: yaw_pitch_roll(30.0, 0.0, 0.0), ..Spy::default() };
        let (yaw, pitch) = (quaternion_yaw(g.orientation), quaternion_pitch(g.orientation));
        a.apply_lean(Some(&mut g));
        assert_eq!(g.orientation, yaw_pitch_roll(yaw, pitch, 5.0));
        assert_eq!(g.calls.len(), 1);
    }

    #[test]
    fn switches_reach_the_gob() {
        let a = AnimBase::default();
        let mut g = Spy::default();
        assert!(a.set_motion_blur(Some(&mut g), true));
        a.set_distortion(Some(&mut g), true);
        a.set_distortion(Some(&mut g), false);
        assert!(a.add_animation_flag(Some(&mut g), 0x200));
        assert!(a.remove_animation_flag(Some(&mut g), 0x10));
        assert_eq!(g.calls, ["blur true", "distortion true", "distortion false", "add 0x200", "remove 0x10"]);
        assert!(a.set_max_motion_blur_length(Some(&g)));
    }

    #[test]
    fn track_keeps_the_new_quaternion() {
        let mut a = AnimBase::default();
        let mut g = Spy::default();
        a.track(Some(&mut g), [0.0, 1.0, 0.0], [0.0; 3]);
        // A level direction: 90 degrees about the Z axis crossed with it.
        let turn = quaternion(cross_z([0.0, 1.0, 0.0]), (90.0f64 * 0.017_453_292_384_743_69) as f32);
        assert_eq!(a.smooth, turn);
        let blended = slerp(turn, [1.0, 0.0, 0.0, 0.0], 0.5);
        // Yaw of a zero facing is 0: the yaw quaternion is the identity.
        assert_eq!(g.orientation, fixed_order_mul(yaw_pitch_roll(0.0, 0.0, 0.0), blended));
        // Without a Gob nothing changes.
        let before = a.clone();
        a.track(None, [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert_eq!(a, before);
    }

    fn unit_view<'a>(project: &'a dyn Fn([f32; 3]) -> [f32; 3]) -> View<'a> {
        View {
            position: [0.0, 10.0, 0.0],
            orientation: [1.0, 0.0, 0.0, 0.0],
            bounds: ([-1.0, -1.0, 0.0], [1.0, 1.0, 2.0]),
            camera_position: [0.0, 0.0, 1.0],
            camera_orientation: [1.0, 0.0, 0.0, 0.0],
            identity_shortcut: true,
            gui: (1280, 720),
            project,
        }
    }

    #[test]
    fn zdir_of_the_identity_is_up() {
        assert_eq!(zdir([1.0, 0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn center_point_of_a_box() {
        // The camera's identity orientation looks down -z: the depth axis `back` is (0, 0, -1).
        let project = |p: [f32; 3]| [0.5 + p[0] / 100.0, 0.5 - p[2] / 100.0, 0.5];
        let v = unit_view(&project);
        assert_eq!(back(&v), [-0.0, -0.0, -1.0]);
        let (code, at) = center_point(&v);
        // The box's middle is (0, 10, 1): dot with (0, 0, -1) is -1, the camera's is -1: equal is 2.
        assert_eq!(code, 2);
        assert_eq!(at, [(1280.0f64 * 0.5) as f32, (720.0f64 * (0.5f32 - 1.0 / 100.0) as f64) as f32]);
        // A camera lower than the box's middle sees it as 1... the depth axis points down, so a
        // camera above the middle has the larger dot product and the middle is "in front".
        let mut v2 = unit_view(&project);
        v2.camera_position = [0.0, 0.0, 5.0];
        assert_eq!(center_point(&v2).0, 1);
    }

    #[test]
    fn center_point_rotates_the_box() {
        // A quarter turn about z (w = cos 45, z = sin 45) swaps the box's x and y extents.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let project = |p: [f32; 3]| p;
        let mut v = unit_view(&project);
        v.orientation = [h, 0.0, 0.0, h];
        v.bounds = ([-1.0, -4.0, 0.0], [1.0, 4.0, 2.0]);
        v.position = [0.0; 3];
        let r = bounding_rect(&View { camera_position: [0.0, 0.0, 100.0], ..v }, 0.0).unwrap();
        // x spans about -4..4 (times 1280), y about -1..1 (times 720).
        assert!((r[0] + 5120).abs() <= 2, "{r:?}");
        assert!((r[2] - 10240).abs() <= 3, "{r:?}");
        assert!((r[1] + 720).abs() <= 2, "{r:?}");
        assert!((r[3] - 1440).abs() <= 3, "{r:?}");
    }

    #[test]
    fn bounding_rect_misses_behind_the_near_distance() {
        let project = |p: [f32; 3]| [p[0], p[1], 0.0];
        let v = unit_view(&project);
        // The corners are 1 to 3 below the camera's z... along (0,0,-1) from the camera at z=1
        // the depth of a corner at z is 1 - z: positive only for z < 1; the box reaches 2.
        assert_eq!(bounding_rect(&v, 0.0), None);
        let mut high = unit_view(&project);
        high.camera_position = [0.0, 0.0, 10.0];
        assert!(bounding_rect(&high, 0.0).is_some());
        // The corner at z = 2 is 8 deep: a near distance of 8 rejects (not above), 7.9 does not.
        assert_eq!(bounding_rect(&high, 8.0), None);
        assert!(bounding_rect(&high, 7.9).is_some());
    }
}
