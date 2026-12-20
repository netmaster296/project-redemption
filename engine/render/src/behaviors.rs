//! The Aurora behaviours as the engine runs them on
//! a Gob each frame: the attachments (CAurBehaviorAttach: the Gob placed on a hook part's world
//! frame; AttachNoOrientation: its position only; AttachTranslate and AttachRotate: an offset and a
//! turn on top), their messages ("diewithoutparent", "m_vTranslation", "m_vRotation"), and the
//! Aurora-level follow camera (CAurBehaviorCameraFollow: turn, tilt, zoom and spring with their
//! clamps, and its message commands). "The Aurora behaviours".

use crate::aur_math::{Q4, V3, add, rotate, scale};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// The Gob a behaviour moves.
pub trait Owner {
    /// virtual method.
    fn position(&self) -> V3;
    /// virtual method (w first).
    fn orientation(&self) -> Q4;
    /// virtual method.
    fn set_position(&mut self, p: V3);
    /// virtual method.
    fn set_orientation(&mut self, q: Q4);
}

/// CAurBehaviorAttach::Control's placement once the dependency upkeep lets it run and
/// the owner's behaviour is this one: with the parent alive the hook part's world frame (its
/// Part::GetWorld) becomes the Gob's; without it the Gob is detached, or deleted
/// when "diewithoutparent" was set. Answers what happens to the Gob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    Placed,
    Detached,
    Deleted,
}

pub fn attach<O: Owner + ?Sized>(owner: &mut O, hook_world: Option<(V3, Q4)>, die_without_parent: bool) -> Placement {
    match hook_world {
        Some((p, q)) => {
            owner.set_position(p);
            owner.set_orientation(q);
            Placement::Placed
        }
        None if die_without_parent => Placement::Deleted,
        None => Placement::Detached,
    }
}

/// CAurBehaviorAttachNoOrientation::Control: the Gob's orientation kept across the
/// attachment (read before, set back after when it ran).
pub fn attach_no_orientation<O: Owner + ?Sized>(owner: &mut O, hook_world: Option<(V3, Q4)>, die_without_parent: bool) -> Placement {
    let kept = owner.orientation();
    let placed = attach(owner, hook_world, die_without_parent);
    owner.set_orientation(kept);
    placed
}

pub fn attach_translate<O: Owner + ?Sized>(owner: &mut O, translation: V3, unturned: bool, snap: bool) {
    let offset = if unturned { translation } else { rotate(owner.orientation(), translation, snap) };
    let p = add(owner.position(), offset);
    owner.set_position(p);
}

/// CAurBehaviorAttachRotate::Control after the attachment: the Gob turned by its
/// m_vRotation as YawPitchRoll(z, x, y), the
/// product with its orientation as the engine writes it (head_turn's `exe_mul`).
pub fn attach_rotate<O: Owner + ?Sized>(owner: &mut O, rotation: V3) {
    let turn = crate::head_turn::yaw_pitch_roll(rotation[2], rotation[0], rotation[1]);
    let q = crate::head_turn::fixed_order_mul(turn, owner.orientation());
    owner.set_orientation(q);
}

/// `firstword`: the text up to the first space, tab, newline or return.
pub fn first_word(text: &str) -> &str {
    let end = text.find([' ', '\t', '\n', '\r']).unwrap_or(text.len());
    &text[..end]
}

pub fn scan_float(text: &str) -> Option<(f32, &str)> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    let mut n = digits(&mut i);
    if i < b.len() && b[i] == b'.' {
        i += 1;
        n += digits(&mut i);
    }
    if n == 0 {
        return None;
    }
    let mantissa = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return t[..mantissa].parse::<f32>().ok().map(|v| (v, &t[i..]));
        }
    }
    t[..i].parse::<f32>().ok().map(|v| (v, &t[i..]))
}

/// `sscanf(text, "%f %f %f")`: as many as read, the rest kept.
pub fn scan_vector(text: &str, v: &mut V3) {
    let mut rest = text;
    for c in v.iter_mut() {
        match scan_float(rest) {
            Some((x, after)) => {
                *c = x;
                rest = after;
            }
            None => return,
        }
    }
}

/// The C runtime's case-blind compare of a message's first word with a keyword.
fn is(word: &str, keyword: &str) -> bool {
    word.eq_ignore_ascii_case(keyword)
}

/// What the attachment kinds keep of their messages.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttachState {
    pub die_without_parent: i32,
    /// : "m_vTranslation x y z" or "m_vRotation x y z" (zero at construction).
    pub vector: V3,
}

impl AttachState {
    /// CAurBehaviorAttach::Message: "diewithoutparent" and the number after it
    pub fn message(&mut self, text: &str) {
        if is(first_word(text), "diewithoutparent") {
            let rest = text.get("diewithoutparent".len()..).unwrap_or("");
            if let Some(v) = scan_int_or_bool(rest) {
                self.die_without_parent = v;
            }
        }
    }

    pub fn message_vector(&mut self, text: &str, keyword: &str) {
        self.message(text);
        if is(first_word(text), keyword) {
            scan_vector(text.get(keyword.len()..).unwrap_or(""), &mut self.vector);
        }
    }
}

pub fn scan_int_or_bool(text: &str) -> Option<i32> {
    if let Some(v) = scan_int(text) {
        return Some(v);
    }
    let t = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let word = t.split([' ', '\t', '\n', '\r', '\x0b', '\x0c']).next().unwrap_or("");
    if word.is_empty() {
        // sscanf's end of input (-1): no second scan.
        return None;
    }
    if word.eq_ignore_ascii_case("TRUE") {
        Some(1)
    } else if word.eq_ignore_ascii_case("FALSE") {
        Some(0)
    } else {
        None
    }
}

/// `sscanf(text, "%d")`.
pub fn scan_int(text: &str) -> Option<i32> {
    let t = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let s = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == s {
        return None;
    }
    let v: i64 = t[..i].parse().ok()?;
    Some(v as i32)
}

/// CAurBehaviorCameraFollow's fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFollow {
    /// : the followed point as last frame left it.
    pub point: V3,
    /// : the offset from the target's position ("offset", (0, 0, 1)).
    pub offset: V3,
    /// : the distance ("dist", 8), its zoom speed ("speed", a doubling per two units).
    pub distance: f32,
    pub zoom: f32,
    /// : "spring" (1): the share of the gap closed is 1 - 0.5^(spring dt).
    pub spring: f32,
    pub yaw: f32,
    pub turn: f32,
    pub pitch: f32,
    pub tilt: f32,
    pub clamp_yaw: f32,
    pub min_yaw: f32,
    pub max_yaw: f32,
    pub clamp_pitch: f32,
    pub min_pitch: f32,
    pub max_pitch: f32,
    pub clamp_dist: f32,
    pub min_dist: f32,
    pub max_dist: f32,
}

/// The camera follow's clamp: `max` when `v` is at or past it, else `v`, unless that is under
/// `min`.
fn clamp(v: f32, min: f32, max: f32) -> f32 {
    let m = if max <= v { max } else { v };
    if min <= m {
        if max <= v { max } else { v }
    } else {
        min
    }
}

impl CameraFollow {
    pub fn new(target_position: V3) -> CameraFollow {
        CameraFollow {
            point: target_position,
            offset: [0.0, 0.0, 1.0],
            distance: 8.0,
            zoom: 0.0,
            spring: 1.0,
            yaw: 0.0,
            turn: 0.0,
            pitch: 45.0,
            tilt: 0.0,
            clamp_yaw: 0.0,
            min_yaw: 0.0,
            max_yaw: 360.0,
            clamp_pitch: 0.0,
            min_pitch: 0.0,
            max_pitch: 360.0,
            clamp_dist: 0.0,
            min_dist: 0.0,
            max_dist: 10.0,
        }
    }

    /// CAurBehaviorCameraFollow::Message: each keyword the first word matches sets its
    /// field from the number after it (a vector for "offset").
    pub fn message(&mut self, text: &str) {
        let word = first_word(text);
        let number = |keyword: &str, field: &mut f32| {
            if is(word, keyword)
                && let Some((v, _)) = scan_float(text.get(keyword.len()..).unwrap_or(""))
            {
                *field = v;
            }
        };
        number("turn", &mut self.turn);
        number("spring", &mut self.spring);
        number("dist", &mut self.distance);
        if is(word, "offset") {
            scan_vector(text.get("offset".len()..).unwrap_or(""), &mut self.offset);
        }
        number("yaw", &mut self.yaw);
        number("pitch", &mut self.pitch);
        number("tilt", &mut self.tilt);
        number("speed", &mut self.zoom);
        number("minyaw", &mut self.min_yaw);
        number("maxyaw", &mut self.max_yaw);
        number("minpitch", &mut self.min_pitch);
        number("maxpitch", &mut self.max_pitch);
        number("mindist", &mut self.min_dist);
        number("maxdist", &mut self.max_dist);
        number("clampyaw", &mut self.clamp_yaw);
        number("clamppitch", &mut self.clamp_pitch);
        number("clampdist", &mut self.clamp_dist);
    }

    pub fn control<O: Owner + ?Sized>(&mut self, dt: f32, target_position: Option<V3>, owner: &mut O) -> bool {
        let Some(target) = target_position else {
            return false;
        };
        self.yaw = r(w(self.turn) * w(dt) + w(self.yaw));
        self.turn = 0.0;
        if self.clamp_yaw != 0.0 {
            self.yaw = clamp(self.yaw, self.min_yaw, self.max_yaw);
        }
        self.pitch = r(w(self.tilt) * w(dt) + w(self.pitch));
        self.tilt = 0.0;
        if self.clamp_pitch != 0.0 {
            self.pitch = clamp(self.pitch, self.min_pitch, self.max_pitch);
        }
        let exponent = r((w(dt) * -w(self.zoom)) / 2.0);
        let factor = r(2.0f64.powf(w(exponent)));
        self.distance = r(w(self.distance) * w(factor));
        self.zoom = 0.0;
        if self.clamp_dist != 0.0 {
            self.distance = clamp(self.distance, self.min_dist, self.max_dist);
        }
        let springing = r(w(self.spring) * w(dt));
        let share = r(1.0 - w(r(0.5f64.powf(w(springing)))));
        let goal = add(target, self.offset);
        let toward = scale(share, goal);
        let rest = r(1.0 - w(share));
        let stay = scale(rest, self.point);
        let point = add(stay, toward);
        let wanted = crate::head_turn::yaw_pitch_roll(self.yaw, self.pitch, 0.0);
        let turned = normalized(crate::saber::slerp(owner.orientation(), wanted, share));
        owner.set_orientation(turned);
        let z = zdir(owner.orientation());
        let back = scale(self.distance, z);
        owner.set_position(add(point, back));
        self.point = point;
        true
    }
}

// ---------------------------------------------------------------------------------------------
// The kinds, their constructors, the base's upkeep and the attachment's message handlers.

pub const TYPE_ATTACH: u32 = 0x3e9;
pub const TYPE_ATTACH_TRANSLATE: u32 = 0x3ea;
pub const TYPE_ATTACH_ROTATE: u32 = 0x3eb;
pub const TYPE_CAMERA_FOLLOW: u32 = 0x3ed;
pub const TYPE_ATTACH_NO_ORIENTATION: u32 = 0x3f0;

/// The attachment kinds built on CAurBehaviorAttach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachKind {
    Translate,
    Rotate,
    NoOrientation,
}

impl AttachKind {
    /// The kind's GetType.
    pub fn type_id(self) -> u32 {
        match self {
            AttachKind::Translate => TYPE_ATTACH_TRANSLATE,
            AttachKind::Rotate => TYPE_ATTACH_ROTATE,
            AttachKind::NoOrientation => TYPE_ATTACH_NO_ORIENTATION,
        }
    }

    pub fn construct(self) -> Option<V3> {
        match self {
            AttachKind::Translate | AttachKind::Rotate => Some([0.0; 3]),
            AttachKind::NoOrientation => None,
        }
    }
}

/// The object graph a behaviour's constructor leaves: the owner (CAurBehavior's
/// constructor, with an empty dependency list at +4), the dependencies (+4/+8, each a 4-byte
/// safe pointer record registered with its object) and the object held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub owner: u32,
    pub dependencies: Vec<u32>,
    pub held: u32,
}

pub fn camera_follow_links(owner: u32, target: u32) -> Links {
    Links { owner, dependencies: vec![target], held: target }
}

/// What the base's upkeep reaches.
pub trait UpkeepHost {
    /// A live dependency's dispatch table with the frame time.
    fn dependency_step(&mut self, object: u32, dt: f32);
    /// A dead dependency's record (its object gone) unregistered and freed (operator delete),
    /// before it leaves the list.
    fn record_freed(&mut self, index: usize);
    /// The guard on the owner: the owner is still there.
    fn owner_alive(&mut self) -> bool;
    /// The owner's virtual method(-1): its behaviour is this one.
    fn owner_holds_this(&mut self) -> bool;
}

pub fn control_base(dependencies: &mut Vec<u32>, dt: f32, host: &mut impl UpkeepHost) -> bool {
    for i in (0..dependencies.len()).rev() {
        let object = dependencies[i];
        if object != 0 {
            host.dependency_step(object, dt);
        } else {
            host.record_freed(i);
            dependencies.remove(i);
        }
    }
    host.owner_alive() && host.owner_holds_this()
}

/// What an attachment's message handlers do (the event hooks CAurBehaviorAttach's constructor
/// adds to the parent, Gob::virtual method with the range 10000: each runs when the parent's
/// virtual method fires a name it answers).
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The behaviour's dispatch table +4 ("UpdateScenes").
    UpdateScenes,
    /// The owner deleted (its scalar deleting destructor with 1): it dies with its parent.
    DeleteOwner,
    /// The behaviour's dispatch table (UpdateGobPosition for the attachments).
    UpdatePosition,
    /// The owner's dispatch table with the parent's colour shift and 1.
    ColorShift(V3, f32),
    Illumination(V3),
    /// The owner's behaviour's Control with 0.
    BehaviourControl,
    /// The owner's dispatch table with 1.
    Render,
    /// The owner's dispatch table (EnableInViewVolume).
    InViewVolume,
}

pub fn update_scenes_attach(name: &str, die_without_parent: u32, owner: bool) -> Vec<Effect> {
    if crate::gob::stricmp_eq(name, "UpdateScenes") {
        vec![Effect::UpdateScenes]
    } else if die_without_parent != 0 && crate::gob::stricmp_eq(name, "Dying") && owner {
        vec![Effect::DeleteOwner]
    } else {
        Vec::new()
    }
}

pub fn update_dependent_position(name: &str) -> Vec<Effect> {
    if crate::gob::stricmp_eq(name, "UpdateDependentPosition") { vec![Effect::UpdatePosition] } else { Vec::new() }
}

/// PropagateColorShifting: "propagatecolorshift" hands
/// the parent's colour shift to the owner.
pub fn propagate_color_shift(name: &str, shift: V3, amount: f32) -> Vec<Effect> {
    if crate::gob::stricmp_eq(name, "propagatecolorshift") { vec![Effect::ColorShift(shift, amount)] } else { Vec::new() }
}

pub fn propagate_illumination(name: &str, colour: V3) -> Vec<Effect> {
    if crate::gob::stricmp_eq(name, "propagateillumination") { vec![Effect::Illumination(colour)] } else { Vec::new() }
}

/// : "propagaterender" runs the owner's behaviour's
/// Control with 0 when it has one, then the owner's dispatch table with 1.
pub fn propagate_render(name: &str, owner_has_behaviour: bool) -> Vec<Effect> {
    if !crate::gob::stricmp_eq(name, "propagaterender") {
        return Vec::new();
    }
    let mut out = Vec::new();
    if owner_has_behaviour {
        out.push(Effect::BehaviourControl);
    }
    out.push(Effect::Render);
    out
}

/// PropagateViewVolume: "propagateviewvolume" asks the
/// parent's virtual method and, when it is, puts the owner in
/// it too.
pub fn propagate_view_volume(name: &str, parent_in_view: impl FnOnce() -> bool) -> Vec<Effect> {
    if crate::gob::stricmp_eq(name, "propagateviewvolume") && parent_in_view() { vec![Effect::InViewVolume] } else { Vec::new() }
}

pub const UPDATE_DEPENDENT_POSITION: &str = "UpdateDependentPosition";

pub fn update_gob_position<O: Owner + ?Sized>(owner: &mut O, hook_world: (V3, Q4)) -> &'static str {
    owner.set_position(hook_world.0);
    owner.set_orientation(hook_world.1);
    UPDATE_DEPENDENT_POSITION
}

/// operator*: the Quaternion made unit: the squares (floats) summed, the root
/// (a float), (1, 0, 0, 0) for exactly 0, else each part times 1 / root (floats).
pub fn normalized(q: Q4) -> Q4 {
    let sq = q.map(|c| r(w(c) * w(c)));
    let sum = r(((w(sq[0]) + w(sq[1])) + w(sq[2])) + w(sq[3]));
    let root = r(w(sum).sqrt());
    if root == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let inverse = r(1.0 / w(root));
    q.map(|c| r(w(inverse) * w(c)))
}

/// Quaternion::zdir: where the quaternion turns the z axis, each part a float.
pub fn zdir(q: Q4) -> V3 {
    let [qw, x, y, z] = q.map(w);
    [r((y * qw + z * x) * 2.0), r((z * y - x * qw) * 2.0), r(1.0 - (y * y + x * x) * 2.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Gob {
        p: V3,
        q: Q4,
    }

    impl Owner for Gob {
        fn position(&self) -> V3 {
            self.p
        }
        fn orientation(&self) -> Q4 {
            self.q
        }
        fn set_position(&mut self, p: V3) {
            self.p = p;
        }
        fn set_orientation(&mut self, q: Q4) {
            self.q = q;
        }
    }

    #[test]
    fn the_attachments() {
        let mut g = Gob { p: [0.0; 3], q: [1.0, 0.0, 0.0, 0.0] };
        let hook = ([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(attach(&mut g, Some(hook), false), Placement::Placed);
        assert_eq!((g.p, g.q), hook);
        // Position only.
        let mut g = Gob { p: [0.0; 3], q: [1.0, 0.0, 0.0, 0.0] };
        attach_no_orientation(&mut g, Some(hook), false);
        assert_eq!((g.p, g.q), ([1.0, 2.0, 3.0], [1.0, 0.0, 0.0, 0.0]));
        // The parent gone.
        assert_eq!(attach(&mut g, None, false), Placement::Detached);
        assert_eq!(attach(&mut g, None, true), Placement::Deleted);
        // A translation turned by the Gob: a turn of 180 degrees about Z flips x and y.
        let mut g = Gob { p: [1.0, 1.0, 1.0], q: [0.0, 0.0, 0.0, 1.0] };
        attach_translate(&mut g, [1.0, 0.0, 0.5], false, true);
        assert_eq!(g.p, [0.0, 1.0, 1.5]);
        attach_translate(&mut g, [1.0, 0.0, 0.5], true, true);
        assert_eq!(g.p, [1.0, 1.0, 2.0]);
    }

    #[test]
    fn the_messages() {
        let mut a = AttachState::default();
        a.message("diewithoutparent 1");
        assert_eq!(a.die_without_parent, 1);
        a.message_vector("m_vTranslation 1 2.5 -3", "m_vTranslation");
        assert_eq!(a.vector, [1.0, 2.5, -3.0]);
        a.message_vector("M_VTRANSLATION 7", "m_vTranslation");
        assert_eq!(a.vector, [7.0, 2.5, -3.0]);
        let mut c = CameraFollow::new([0.0; 3]);
        c.message("dist 12");
        c.message("offset 0 0 2");
        c.message("maxpitch 80");
        c.message("pitchy 5");
        assert_eq!((c.distance, c.offset, c.max_pitch, c.pitch), (12.0, [0.0, 0.0, 2.0], 80.0, 45.0));
    }

    #[test]
    fn the_games_readers_take_true_false_and_a_bare_exponent() {
        let mut a = AttachState { die_without_parent: 7, vector: [9.0; 3] };
        a.message("diewithoutparent TRUE");
        assert_eq!(a.die_without_parent, 1);
        a.message("DieWithoutParent false x");
        assert_eq!(a.die_without_parent, 0);
        a.message("diewithoutparent maybe");
        a.message("diewithoutparent");
        assert_eq!(a.die_without_parent, 0);
        a.message_vector("m_vRotation 1e 2e+ 3", "m_vRotation");
        assert_eq!(a.vector, [1.0, 2.0, 3.0]);
        let mut c = CameraFollow::new([0.0; 3]);
        c.message("offset 1e 1");
        assert_eq!(c.offset, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn the_follow_camera_settles_behind() {
        let mut g = Gob { p: [0.0; 3], q: [1.0, 0.0, 0.0, 0.0] };
        let mut c = CameraFollow::new([0.0; 3]);
        c.message("pitch 90");
        for _ in 0..400 {
            c.control(0.05, Some([5.0, 5.0, 0.0]), &mut g);
        }
        // At pitch 90 the turned z axis is level: the camera stands 8 m out from the point 1 m up.
        assert!((c.point[0] - 5.0).abs() < 1e-3 && (c.point[2] - 1.0).abs() < 1e-3, "{:?}", c.point);
        let d = ((g.p[0] - c.point[0]).powi(2) + (g.p[1] - c.point[1]).powi(2) + (g.p[2] - c.point[2]).powi(2)).sqrt();
        assert!((d - 8.0).abs() < 1e-3, "{d}");
        assert!(!c.control(0.05, None, &mut g));
    }

    struct Upkeep(Vec<String>, bool);

    impl UpkeepHost for Upkeep {
        fn dependency_step(&mut self, object: u32, _dt: f32) {
            self.0.push(format!("step {object}"));
        }
        fn record_freed(&mut self, index: usize) {
            self.0.push(format!("free {index}"));
        }
        fn owner_alive(&mut self) -> bool {
            self.1
        }
        fn owner_holds_this(&mut self) -> bool {
            true
        }
    }

    #[test]
    fn the_upkeep_drops_dead_dependencies_from_the_last() {
        let mut deps = vec![5, 0, 7, 0];
        let mut host = Upkeep(Vec::new(), true);
        assert!(control_base(&mut deps, 0.1, &mut host));
        assert_eq!(host.0, ["free 3", "step 7", "free 1", "step 5"]);
        assert_eq!(deps, [5, 7]);
        assert!(!control_base(&mut deps, 0.1, &mut Upkeep(Vec::new(), false)));
    }

    #[test]
    fn the_kinds_and_their_messages() {
        assert_eq!(AttachKind::Translate.type_id(), 0x3ea);
        assert_eq!(AttachKind::NoOrientation.construct(), None);
        assert_eq!(update_scenes_attach("updatescenes", 0, false), [Effect::UpdateScenes]);
        assert_eq!(update_scenes_attach("Dying", 1, true), [Effect::DeleteOwner]);
        assert!(update_scenes_attach("Dying", 0, true).is_empty());
        assert_eq!(propagate_render("PropagateRender", true), [Effect::BehaviourControl, Effect::Render]);
        let mut asked = false;
        assert!(propagate_view_volume("x", || {
            asked = true;
            true
        })
        .is_empty());
        assert!(!asked);
        assert_eq!(camera_follow_links(1, 2), Links { owner: 1, dependencies: vec![2], held: 2 });
    }

    #[test]
    fn the_scanners() {
        assert_eq!(first_word("turn 5"), "turn");
        assert_eq!(scan_float("  -1.5e1x"), Some((-15.0, "x")));
        assert_eq!(scan_float("x"), None);
        assert_eq!(scan_int(" 42 "), Some(42));
        assert_eq!(normalized([0.0; 4]), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(zdir([1.0, 0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    }
}
