//! What is under the mouse, as the game's client picks it.
//!
//! CClientExoAppInternal::ProcessInput, once a frame with the mouse over the scene
//! and no GUI control under it:
//!
//! The answer goes to HandleMouseOver (input.rs) and to CSWGuiMainInterface, which
//! UpdateStickyTarget draws as the friendly or hostile reticle.

use glam::{Mat4, Vec2, Vec3};

use crate::area::ObjectKind;
use crate::scene::Scene;

/// OBJECT_INVALID as the client holds it.
pub const INVALID: u32 = 0x7f00_0000;
pub const NEAR: f32 = 0.1;
pub const FAR: f32 = 10000.0;
/// The degrees-to-radians double at.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// The screen size globals the mouse is clamped to ( and; 800 and 600 in the
/// image, the window's size once the game runs).
pub const SCREEN_DEFAULT: (i32, i32) = (800, 600);

/// Vector::Normalize: the squares' sum `z² + (y² + x²)` stored as a float, its
/// square root as a float, and unless that is under 1e-9 (a NaN isn't) each part times
/// `1 / magnitude` (a float); else (1, 0, 0).
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = v.map(f64::from);
    let squares = (z * z + (y * y + x * x)) as f32;
    let magnitude = (squares as f64).sqrt() as f32;
    if (magnitude as f64) >= 1e-9 || magnitude.is_nan() {
        let scale = (1.0 / magnitude as f64) as f32;
        v.map(|c| (c as f64 * scale as f64) as f32)
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// As the x87 code rounds it: `fov / 2 · 0.0174532923847` stored as a float, its tangent (the
/// CRT's tan of the double) stored as a float, each of the pixel's two offsets ((p − size/2) ·
/// t) / (height/2) (both halves of the height: the field of view is vertical) stored as a
/// float, the quaternion's nine products as floats, each rotated part `(C + B) + A` in doubles
/// stored as a float, then Vector::Normalize.
pub fn ray_direction(fov: f32, q: [f32; 4], snap: bool, viewport: [i32; 4], x: i32, y: i32) -> [f32; 3] {
    let [vx, vy, w, h] = viewport;
    let (x, y) = (x.wrapping_sub(vx), y.wrapping_sub(vy));
    let half = ((fov as f64 / 2.0) * DEG_TO_RAD) as f32;
    let t = (half as f64).tan() as f32;
    let (w2, h2) = (w as f64 / 2.0, h as f64 / 2.0);
    let fx = (((x as f64 - w2) * t as f64) / h2) as f32;
    let fy = (((y as f64 - h2) * t as f64) / h2) as f32;
    let fz = -1.0f32;
    let [qw, qx, qy, qz] = q;
    let v = if snap && (qw == 1.0 || qw == -1.0) {
        [fx, fy, fz]
    } else {
        let (xx, yy, zz) = ((qx * qx) as f64, (qy * qy) as f64, (qz * qz) as f64);
        let (xy, xz, xw) = ((qx * qy) as f64, (qx * qz) as f64, (qx * qw) as f64);
        let (yz, yw, zw) = ((qy * qz) as f64, (qy * qw) as f64, (qz * qw) as f64);
        let (fx, fy, fz) = (fx as f64, fy as f64, fz as f64);
        let rx = (fx * (1.0 - (zz + yy) * 2.0) + fy * ((xy - zw) * 2.0)) + fz * ((yw + xz) * 2.0);
        let ry = (fx * ((zw + xy) * 2.0) + fy * (1.0 - (zz + xx) * 2.0)) + fz * ((yz - xw) * 2.0);
        let rz = (fx * ((xz - yw) * 2.0) + fy * ((xw + yz) * 2.0)) + fz * (1.0 - (yy + xx) * 2.0);
        [rx as f32, ry as f32, rz as f32]
    };
    normalize(v)
}

/// Camera::virtual method's segment for the direction `dir`: from the camera's position
/// plus the direction times the near plane to the position plus it times the far plane (each a
/// float: vectorComponentMult, then operator*, a sum).
pub fn segment(position: [f32; 3], dir: [f32; 3], near: f32, far: f32) -> ([f32; 3], [f32; 3]) {
    let at = |d: f32| [position[0] + dir[0] * d, position[1] + dir[1] * d, position[2] + dir[2] * d];
    (at(near), at(far))
}

/// The game's camera as tsl-render's: (position, orientation w x y z, vertical fov).
pub fn game_camera(camera: &crate::camera::Camera) -> ([f32; 3], [f32; 4], f32) {
    let q = camera.orientation();
    (camera.position.to_array(), [q.w, q.x, q.y, q.z], camera.fov)
}

/// The pick segment through GUI pixel (`mx`, `my`) (y down, as the GUI manager keeps the
/// mouse) of a `size` window: ProcessInput passes (x, GUI height − y) and the viewport is the
/// whole window.
pub fn mouse_segment(camera: &crate::camera::Camera, size: (u32, u32), mx: i32, my: i32) -> (Vec3, Vec3) {
    let (position, q, fov) = game_camera(camera);
    let viewport = [0, 0, size.0 as i32, size.1 as i32];
    let dir = ray_direction(fov, q, true, viewport, mx, size.1 as i32 - my);
    let (a, b) = segment(position, dir, NEAR, FAR);
    (Vec3::from(a), Vec3::from(b))
}

/// CSWCObject::GetStickyMouseThreshhold: `(height/10)² + (width/10)²` of the screen
/// the squared distance in pixels within which the mouse sticks to an
/// object: 10000 at 800 x 600, a tenth of the diagonal.
/// Each tenth, each square and the sum are stored as floats.
pub fn sticky_threshold(width: i32, height: i32) -> f32 {
    let h = (height as f64 / 10.0) as f32;
    let w = (width as f64 / 10.0) as f32;
    let (hh, ww) = (h * h, w * w);
    hh + ww
}

pub fn mouse_tests(class: u16, hidden: bool) -> bool {
    let mut info = crate::hit_check::HitInfo::new(0, crate::scene_hits::MATERIALS, 0);
    info.effects = 1;
    crate::hit_check::gob_tested(Some(class), hidden, &info)
}

/// What the scene's ray test met first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// A room's walkmesh: nothing to pick.
    Room(Vec3),
    /// An object's Gob: the scene instance (the root of an attached one: a head or a weapon
    /// counts as its creature, as the Gob hierarchy has it) and the point.
    Gob(usize, Vec3),
}

/// The root instance an instance hangs from (a head on its body, a weapon in a hand).
pub fn root_instance(scene: &Scene, mut i: usize) -> usize {
    for _ in 0..8 {
        match scene.instances.get(i).and_then(|inst| inst.attach) {
            Some((parent, _)) => i = parent,
            None => break,
        }
    }
    i
}

/// Returns `true` for Project Redemption's non-useable architectural room-shell placeables
/// (`pr_tel_ring_room`, `pr_261_snow`/`pr_261_snowscape`, `pr_swoop_paddock`, `pr_exc_cargo_bay`).
/// These custom arenas/rooms are spawned as static `ObjectKind::Placeable` shells rather than
/// `ObjectKind::Room` entries, so LOS (`gobs_hit`) and mouse raycasts (`scene_ray`) MUST treat
/// them as transparent room geometry rather than solid occluders blocking interior doors/NPCs!
pub fn is_room_shell_placeable(inst: &crate::scene::Instance) -> bool {
    if inst.placed.kind != ObjectKind::Placeable {
        return false;
    }
    let matches_shell = |s: &str| {
        s.eq_ignore_ascii_case("pr_tel_ring_room")
            || s.eq_ignore_ascii_case("pr_261_snow")
            || s.eq_ignore_ascii_case("pr_261_snowscape")
            || s.eq_ignore_ascii_case("pr_swoop_paddock")
            || s.eq_ignore_ascii_case("pr_exc_cargo_bay")
    };
    matches_shell(&inst.placed.template) || matches_shell(&inst.model.name)
}

/// Scene::virtual method for the mouse: the rooms' walkmeshes (`rooms`, every face)
/// shorten the segment, then the nearest Gob before that end, passing over the instances
/// `ignore` holds (their roots: the player, a placeable seen through).
pub fn scene_ray(scene: &Scene, rooms: &tsl_walkmesh::Area, from: Vec3, to: Vec3, ignore: &[usize]) -> Option<Hit> {
    let mut end = to;
    let mut hit = None;
    for room in 0..rooms.rooms.len() {
        let Some(mesh) = rooms.room_mesh(room) else { continue };
        if let Ok(Some(h)) = mesh.any_hit(from.to_array(), end.to_array()) {
            let p = Vec3::from(h.point);
            if p.distance_squared(from) < end.distance_squared(from) {
                end = p;
                hit = Some(Hit::Room(p));
            }
        }
    }
    let mut best: Option<(f32, usize, Vec3)> = None;
    for (i, inst) in scene.instances.iter().enumerate() {
        if inst.chunk_of.is_some()
            || inst.placed.kind == ObjectKind::Room
            || is_room_shell_placeable(inst)
        {
            continue;
        }
        let root = root_instance(scene, i);
        if ignore.contains(&root) || !mouse_tests(crate::gobhits::class_word(&inst.model), inst.hidden) {
            continue;
        }
        if let Some(p) = scene.instance_ray(i, from, end) {
            let d = p.distance_squared(from);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, root, p));
            }
        }
    }
    match best {
        Some((_, i, p)) => Some(Hit::Gob(i, p)),
        None => hit,
    }
}

/// What the client knows of an object the mouse can meet, for the pick's rules (step 3), the
/// sticky mouse and the default actions (input.rs).
#[derive(Clone, Debug, PartialEq)]
pub enum PickKind {
    Creature {
        /// GetDead, or a creature whose hit points are under 1.
        dead: bool,
        /// CSWCArea::GetIsObjectCorpse.
        corpse: bool,
        /// The client creature's IsHostile (virtual method:, GetAIStateReputation 2
        /// the reputation toward the player 10 or less).
        hostile: bool,
        /// The server creature's (Confused): no Talk.
        confused: bool,
        /// In the player's perception list as seen (GetVisibleListElement's bit 1).
        seen: bool,
    },
    Door {
        /// The client door's (the door's Static).
        is_static: bool,
        /// Showing opened1/opened2 (0x2742/0x2743).
        open: bool,
        plot: bool,
        locked: bool,
        /// The client door's and (the update's 0x10 block: its
        /// second and first BOOLs): its trap shows to the player, and the door is an enemy's
        /// ([`trap_bools`]).
        trap_shown: bool,
        trap_hostile: bool,
    },
    Placeable {
        useable: bool,
        /// The server placeable's.
        is_static: bool,
        /// placeables.2da IgnoreStaticHitcheck for its appearance.
        see_through: bool,
        /// HasInventory.
        has_inventory: bool,
        plot: bool,
        locked: bool,
        corpse: bool,
        body_bag: bool,
        /// placeables.2da UseSearch for its appearance (None: no such cell).
        use_search: Option<bool>,
        /// The server object's (the save table's unnamed f244): GetDefaultActions'
        /// down-player entry disable only fires with it 0.
        f244_zero: bool,
        /// CSWCPlaceable::IsHostile: the server placeable's
        /// placeables.2da `Hostile` = 1 for its appearance (CSWSPlaceable::AddToArea).
        hostile: bool,
        /// CSWSObject::GetReputation of the placeable toward the player 10 or less (
        /// `<= 10`, UpdateStickyTarget `< 0xb`).
        disliked: bool,
        /// The client copy's and (the 0x10 block's second and first
        /// BOOLs): its trap shows, and it is an enemy's ([`trap_bools`]).
        trap_shown: bool,
        trap_hostile: bool,
    },
    Trigger {
        /// A trap the party can see (detected, friendly or its own).
        trap: bool,
        /// virtual method: an enemy's mine.
        hostile: bool,
    },
    Item,
}

/// An object the pick can answer with.
#[derive(Clone, Debug, PartialEq)]
pub struct PickObject {
    /// The simulation's (the server's) id.
    pub id: u32,
    pub kind: PickKind,
    pub position: Vec3,
}

/// What step 3 makes of a Gob hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// This object is picked.
    Pick(u32),
    /// Nothing is picked.
    Nothing,
    /// The ray runs again through it (a placeable that isn't selectable but has
    /// IgnoreStaticHitcheck).
    LookThrough,
}

/// Step 3 for one Gob hit.
pub fn pick_rule(o: &PickObject) -> Rule {
    let pick = |yes: bool| if yes { Rule::Pick(o.id) } else { Rule::Nothing };
    match &o.kind {
        PickKind::Creature { dead, corpse, .. } => pick(!(*dead && *corpse)),
        PickKind::Placeable { useable, is_static, see_through, .. } => {
            if *useable && !*is_static {
                Rule::Pick(o.id)
            } else if *see_through {
                Rule::LookThrough
            } else {
                Rule::Nothing
            }
        }
        PickKind::Door { is_static, open, .. } => pick(!*is_static && !*open),
        PickKind::Trigger { .. } | PickKind::Item => Rule::Pick(o.id),
    }
}

/// Steps 2 and 3: the object the ray from `from` to `to` picks, the point it met, given what
/// each scene instance is (`object_of`: the root instance's object, None for a Gob without one).
pub fn pick(scene: &Scene, rooms: &tsl_walkmesh::Area, from: Vec3, to: Vec3, player: Option<usize>, object_of: &dyn Fn(usize) -> Option<PickObject>) -> (Option<u32>, Option<Vec3>) {
    let (id, point, _) = pick_steps(scene, rooms, from, to, player, object_of);
    (id, point)
}

/// One of `pick`'s ray tests, as the log tells it: nothing met, a room's walkmesh, or a Gob (the scene
/// instance, the object it is and what step 3 made of it: None for a Gob without an object).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Nothing,
    Room(Vec3),
    Gob { instance: usize, point: Vec3, object: Option<u32>, rule: Option<Rule> },
}

/// `pick`, with each ray test it made (the see-through retries one each).
pub fn pick_steps(scene: &Scene, rooms: &tsl_walkmesh::Area, from: Vec3, to: Vec3, player: Option<usize>, object_of: &dyn Fn(usize) -> Option<PickObject>) -> (Option<u32>, Option<Vec3>, Vec<Step>) {
    let mut ignore: Vec<usize> = player.into_iter().collect();
    let mut steps = Vec::new();
    // The game retries while a see-through placeable was met (each retry ignores one more).
    for _ in 0..16 {
        match scene_ray(scene, rooms, from, to, &ignore) {
            None => {
                steps.push(Step::Nothing);
                return (None, None, steps);
            }
            Some(Hit::Room(p)) => {
                steps.push(Step::Room(p));
                return (None, Some(p), steps);
            }
            Some(Hit::Gob(i, p)) => {
                let o = object_of(i);
                let rule = o.as_ref().map(pick_rule);
                steps.push(Step::Gob { instance: i, point: p, object: o.map(|o| o.id), rule });
                match rule {
                    None => return (None, Some(p), steps),
                    Some(Rule::Pick(id)) => return (Some(id), Some(p), steps),
                    Some(Rule::Nothing) => return (None, Some(p), steps),
                    Some(Rule::LookThrough) => ignore.push(i),
                }
            }
        }
    }
    (None, None, steps)
}

pub fn is_hostile(kind: &PickKind) -> bool {
    match kind {
        PickKind::Creature { hostile, .. } | PickKind::Placeable { hostile, .. } | PickKind::Trigger { hostile, .. } => *hostile,
        PickKind::Door { .. } | PickKind::Item => false,
    }
}

pub fn trap_bools(reputation: i32, same_faction: bool, trap_flag: bool, flagged: bool, detected_by_player: bool) -> (bool, bool) {
    let hostile = reputation < 0x5a && !same_faction;
    let shows = flagged || reputation > 0x59 || same_faction || detected_by_player;
    (hostile, shows && trap_flag)
}

/// : whether an object goes in the in-range lists, and whether it takes the long
/// range (a hostile creature, or a useable placeable that is IsHostile with the reputation
/// toward the player 10 or less: 30 m; else 10 m).
pub fn in_range_candidate(o: &PickObject) -> Option<bool> {
    match &o.kind {
        PickKind::Creature { dead, seen, hostile, .. } => (!*dead && *seen).then_some(*hostile),
        PickKind::Trigger { trap, .. } => trap.then_some(false),
        PickKind::Placeable { useable, hostile, disliked, .. } => useable.then_some(*hostile && *disliked),
        PickKind::Door { is_static, open, .. } => (!*is_static && !*open).then_some(false),
        PickKind::Item => None,
    }
}

/// 's first list: the candidates within
/// their range of the creature at `at` facing `facing`, sorted by the
/// angle from the facing's Yaw (0 to 359, counterclockwise), an equal angle after the one met
/// first (tsl-actions' passive.rs through [`crate::passive_look::lists`]).
pub fn in_range(at: Vec3, facing: Vec3, objects: &[PickObject]) -> Vec<u32> {
    crate::passive_look::lists(at, facing, objects).1
}

/// 's second list (DoPassiveSelection's local_2c): the in-range candidates
/// in front of the creature at `at` facing `facing` whose direction from a point 4 m behind it
/// (at + normalize(facing) x -4) is within 30 degrees of the facing (the normalized direction's
/// dot product with the facing above 0.866), sorted by the squared distance from the creature
/// an equal one after the one met first. "In front" is the dot product of the offset and the
/// facing at least 0 (tsl-actions' passive.rs through [`crate::passive_look::lists`]).
pub fn cone(at: Vec3, facing: Vec3, objects: &[PickObject]) -> Vec<u32> {
    crate::passive_look::lists(at, facing, objects).0
}

/// One sticky-mouse candidate: its reticle point (GUI pixels and depth), where it stands and
/// whether it is hostile.
#[derive(Clone, Copy, Debug)]
pub struct Sticky {
    pub id: u32,
    pub reticle: Vec3,
    pub position: Vec3,
    pub hostile: bool,
}

/// Step 4 (ProcessInput 0x7ad8xx): the candidate nearest the mouse within `threshold`
/// (squared: x, y and the depth), within 10 m flat of the player (30 m hostile) and on the
/// camera's side (the flat dot product of camera→object and camera→player at least 0).
pub fn sticky(mouse: Vec2, threshold: f32, player: Vec3, camera: Vec3, candidates: &[Sticky]) -> Option<u32> {
    let mut best: Option<(f32, u32)> = None;
    for c in candidates {
        let d = Vec3::new(c.reticle.x - mouse.x, c.reticle.y - mouse.y, c.reticle.z);
        let d2 = d.x * d.x + d.y * d.y + d.z * d.z;
        if d2 <= threshold && best.is_none_or(|(b, _)| d2 < b) && near_enough(player, camera, c.position, c.hostile) {
            best = Some((d2, c.id));
        }
    }
    best.map(|(_, id)| id)
}

/// ProcessInput's range test for the object the mouse is over (the sticky mouse's candidates
/// and the object the ray picked before it becomes the reticle's ): within 10 m of the
/// player flat (30 m when it IsHostile: [`is_hostile`]) and on the camera's side (the flat dot
/// product of camera→object and camera→player at least 0). A ray-picked object that fails has
/// no reticle but is still the one under the mouse.
pub fn near_enough(player: Vec3, camera: Vec3, position: Vec3, hostile: bool) -> bool {
    let flat = |v: Vec3| Vec3::new(v.x, v.y, 0.0);
    let to_player = flat(player - camera);
    let to_object = flat(position - camera);
    let away = flat(position - player);
    let range: f32 = if hostile { 30.0 } else { 10.0 };
    let far = range * range < away.length_squared();
    let in_front = to_object.dot(to_player) >= 0.0;
    in_front && !far
}

/// The reticle node a GetReticlePoint projects: a creature's "head_g" (body, then head), else
/// "rootdummy"; another object's as [`reticle_world_of`] (not a corpse).
pub fn reticle_world(scene: &Scene, instance: usize) -> Option<Vec3> {
    reticle_world_of(scene, instance, false)
}

pub fn reticle_world_of(scene: &Scene, instance: usize, corpse: bool) -> Option<Vec3> {
    let inst = scene.instances.get(instance)?;
    let node = |i: usize, name: &str| {
        let inst = scene.instances.get(i)?;
        let n = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name))?;
        inst.world.get(n).map(|m| m.w_axis.truncate())
    };
    if inst.placed.kind == ObjectKind::Creature {
        let head = scene.instances.iter().position(|h| h.attach.is_some_and(|(p, _)| p == instance) && h.placed.kind == ObjectKind::Creature);
        node(instance, "head_g").or_else(|| head.and_then(|h| node(h, "head_g"))).or_else(|| node(instance, "rootdummy")).or(Some(Vec3::from(inst.placed.position)))
    } else {
        let rootdummy = if corpse { node(instance, "rootdummy") } else { None };
        rootdummy.or_else(|| node(instance, "lookathook")).or_else(|| Some(Vec3::from(gob_centre(scene, instance)?)))
    }
}

/// The Gob's orientation as the anim base keeps it (w, x, y, z): a set one, else the placement's facing about Z
/// (animbase.rs SceneGob::orientation).
pub fn gob_orientation(inst: &crate::scene::Instance) -> [f32; 4] {
    inst.gob_state.orientation.unwrap_or_else(|| tsl_world::object::quaternion([0.0, 0.0, 1.0], inst.placed.facing))
}

/// GetCenterPoint's world point for scene instance `instance` (animbase.rs `center_world` over its position,
/// orientation and [`gob_box`]).
pub fn gob_centre(scene: &Scene, instance: usize) -> Option<[f32; 3]> {
    let inst = scene.instances.get(instance)?;
    let project = |p: [f32; 3]| p;
    let view = crate::animbase::View {
        position: if inst.out_of_place { [0.0; 3] } else { inst.placed.position },
        orientation: if inst.out_of_place { [1.0, 0.0, 0.0, 0.0] } else { gob_orientation(inst) },
        bounds: gob_box(scene, instance)?,
        camera_position: [0.0; 3],
        camera_orientation: [1.0, 0.0, 0.0, 0.0],
        identity_shortcut: true,
        gui: (0, 0),
        project: &project,
    };
    Some(crate::animbase::center_world(&view))
}

/// The part tree of a scene instance as Part::GetMinimumBoundingBox reads it: part `k` is model node `k`, its
/// frame the node's pose in the model (the Gob's frame: the Gob's own position and orientation are then the
/// origin and the identity), scale 1; a trimesh node answers unless it has the lightsaber flags (0x821) or no
/// vertices.
struct BoxTree<'a> {
    inst: &'a crate::scene::Instance,
}

impl crate::gob_geom::BoundsTree for BoxTree<'_> {
    fn scale(&self, part: usize) -> f32 {
        self.inst.pose.as_ref().and_then(|p| p.scale.get(part).copied()).unwrap_or(1.0)
    }
    fn children(&self, part: usize) -> Vec<usize> {
        self.inst.model.nodes.get(part).map(|n| n.children.clone()).unwrap_or_default()
    }
    fn mesh(&self, part: usize) -> Option<(([f32; 3], [f32; 4]), ([f32; 3], [f32; 4]))> {
        let node = self.inst.model.nodes.get(part)?;
        let tsl_formats::mdl::Part::Mesh(mesh) = &node.part else { return None };
        let has_verts = !mesh.vertex_data.positions.is_empty() || !mesh.vertices.is_empty();
        if node.flags & 0x821 == 0x821 || !has_verts {
            return None;
        }
        let m = self.inst.model_space.get(part).copied().unwrap_or(Mat4::IDENTITY);
        let (s, q, t) = m.to_scale_rotation_translation();
        // Skip hidden zero-scale meshes and guard against NaN decomposition on degenerate scales.
        if s.x.abs() <= 1e-6 || s.y.abs() <= 1e-6 || s.z.abs() <= 1e-6 || !q.is_finite() || !t.is_finite() {
            return None;
        }
        Some(((t.to_array(), [q.w, q.x, q.y, q.z]), ([0.0; 3], [1.0, 0.0, 0.0, 0.0])))
    }
    fn faces(&self, part: usize) -> Vec<[i16; 3]> {
        match self.inst.model.nodes.get(part).map(|n| &n.part) {
            Some(tsl_formats::mdl::Part::Mesh(mesh)) => mesh.faces.iter().map(|f| f.vertices.map(|v| v as i16)).collect(),
            _ => Vec::new(),
        }
    }
    fn vertex(&self, part: usize, index: i16) -> [f32; 3] {
        match self.inst.model.nodes.get(part).map(|n| &n.part) {
            Some(tsl_formats::mdl::Part::Mesh(mesh)) => {
                let idx = index as u16 as usize;
                let verts = if !mesh.vertex_data.positions.is_empty() { &mesh.vertex_data.positions } else { &mesh.vertices };
                verts.get(idx).map_or([0.0; 3], |v| *v)
            }
            _ => [0.0; 3],
        }
    }
}

/// Gob::virtual method over scene instance `instance`: the box of its
/// meshes' vertices as posed, in the Gob's frame, from (10000,...) and (-10000,...) inside out, at the Gob's
/// scale; the box Gob::virtual method then answers GetCenterPoint. None without the instance or a root node.
pub fn gob_box(scene: &Scene, instance: usize) -> Option<([f32; 3], [f32; 3])> {
    let inst = scene.instances.get(instance)?;
    let root = inst.model.nodes.iter().position(|n| n.parent.is_none())?;
    Some(crate::gob_geom::gob_bounding_box(&BoxTree { inst }, root, inst.scale, true))
}

/// GetReticlePoint's projection: GUI pixels (y down) and depth (0..1) of `p` for `camera` on a
/// `size` GUI, and 1 in front of the camera or 2 behind (the dot products with the view
/// direction compared).
pub fn project(camera: &crate::camera::Camera, size: (u32, u32), p: Vec3) -> (Vec3, u8) {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let view_proj: Mat4 = camera.projection(w / h) * camera.view();
    let forward = camera.forward();
    let side = if p.dot(forward) <= camera.position.dot(forward) { 2 } else { 1 };
    let clip = view_proj * p.extend(1.0);
    if clip.w.abs() < 1e-12 {
        return (Vec3::new(f32::MAX, f32::MAX, 1.0), 2);
    }
    let ndc = clip.truncate() / clip.w;
    (Vec3::new((ndc.x + 1.0) * 0.5 * w, (1.0 - ndc.y) * 0.5 * h, ndc.z), side)
}

/// UpdateStickyTarget: the reticle drawn on the object under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reticle {
    /// The reticle point in GUI pixels (its centre).
    pub at: Vec2,
    /// The border's size in pixels: 64 near, shrinking with the distance.
    pub size: i32,
    /// "hostilereticle" instead of "friendlyreticle".
    pub hostile: bool,
}

/// The reticle's size by the squared distance from the player: 64 within 5 m; then `64 −
/// ftol(√d²)` under 10 m (30 m for a creature); from there 32 (16 for a creature). (The test
/// is `(100 < d²) == (d² == 100)`: true only below 100.)
pub fn reticle_size(distance_squared: f32, creature: bool) -> i32 {
    let (limit, beyond) = if creature { (900.0, 0x10) } else { (100.0, 0x20) };
    if (limit < distance_squared) != (distance_squared == limit) {
        return beyond;
    }
    if distance_squared > 25.0 { 0x40 - (distance_squared as f64).sqrt() as i32 } else { 0x40 }
}

pub fn reticle_hostile(kind: &PickKind) -> bool {
    match kind {
        PickKind::Creature { hostile, .. } | PickKind::Trigger { hostile, .. } => *hostile,
        PickKind::Door { trap_shown, trap_hostile, .. } => *trap_shown && *trap_hostile,
        PickKind::Placeable { trap_shown, trap_hostile, hostile, disliked, .. } => (*trap_shown && *trap_hostile) || (*hostile && *disliked),
        PickKind::Item => false,
    }
}

/// UpdateStickyTarget's whole rule: no reticle behind the camera or within 32 pixels of the
/// GUI's edge; `hostile` is [`reticle_hostile`].
pub fn reticle(point: Vec3, side: u8, gui: (u32, u32), distance_squared: f32, creature: bool, hostile: bool) -> Option<Reticle> {
    if side == 2 {
        return None;
    }
    let (w, h) = (gui.0 as f32, gui.1 as f32);
    if point.x < 32.0 || w - 32.0 < point.x || point.y < 32.0 || h - 32.0 < point.y {
        return None;
    }
    Some(Reticle { at: Vec2::new(point.x, point.y), size: reticle_size(distance_squared, creature), hostile })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// over : a hidden Gob is passed over whatever its class; a shown one is tested unless
    /// its class has the tile bit (2) or the 0x80 bit (a creature's class word 4, a placeable's 0x20).
    #[test]
    fn the_mouse_passes_over_a_hidden_gob() {
        for class in [4u16, 0x20, 0x420, 0] {
            assert!(mouse_tests(class, false), "class {class:#x} shown");
            assert!(!mouse_tests(class, true), "class {class:#x} hidden");
        }
        assert!(!mouse_tests(2, false) && !mouse_tests(0x80, false));
    }

    /// cone: in range and in front, within 30 degrees of the facing seen from 4 m
    /// behind (dot above 0.866), nearest first. Facing +Y from the origin: (0, 3), (3, 3) and
    /// (1, 6) are in it ((3, 3) seen from (0, -4) is 23 degrees off), (6, 2) is not (45 degrees
    /// off from there), (0, -2) is behind, a hostile creature at 20 m on the axis is in it (30 m
    /// range), a friendly one at 12 m is in neither list (10 m).
    #[test]
    fn the_cone_list() {
        let c = |id: u32, x: f32, y: f32, hostile: bool| PickObject { id, kind: PickKind::Creature { dead: false, corpse: false, hostile, confused: false, seen: true }, position: Vec3::new(x, y, 0.0) };
        let objects = [c(1, 1.0, 6.0, false), c(2, 0.0, 3.0, false), c(3, 3.0, 3.0, false), c(4, 6.0, 2.0, false), c(5, 0.0, -2.0, false), c(6, 0.0, 20.0, true), c(7, 0.0, 12.0, false)];
        assert_eq!(cone(Vec3::ZERO, Vec3::Y, &objects), vec![2, 3, 1, 6]);
        // (3, 3) from (0, -4): (3, 7) normalized . Y = 7 / 7.616 = 0.919 > 0.866; (6, 2): 6 / 8.49
        // = 0.707.
        let in_range = in_range(Vec3::ZERO, Vec3::Y, &objects);
        assert!(in_range.contains(&4) && in_range.contains(&5) && !in_range.contains(&7));
    }

    /// The ray through the viewport's middle is the camera's −Z.
    #[test]
    fn the_middle_pixel_looks_down_minus_z() {
        let d = ray_direction(55.0, [1.0, 0.0, 0.0, 0.0], true, [0, 0, 800, 600], 400, 300);
        assert_eq!(d, [0.0, 0.0, -1.0]);
        // The same through the rotation: the identity rotation.
        let d = ray_direction(55.0, [1.0, 0.0, 0.0, 0.0], false, [0, 0, 800, 600], 400, 300);
        assert_eq!(d, [0.0, 0.0, -1.0]);
    }

    /// The top edge of the viewport is half the vertical field of view up: tan(27.5°) over 1,
    /// normalized (the float steps: 0.4799655 · 0.01745329… = 0.47996554 stored, tan 0.52056705).
    #[test]
    fn the_top_edge_is_half_the_field_of_view() {
        let d = ray_direction(55.0, [1.0, 0.0, 0.0, 0.0], true, [0, 0, 800, 600], 400, 600);
        let angle = (d[1] as f64).atan2(-d[2] as f64).to_degrees();
        assert!((angle - 27.5).abs() < 1e-4, "{angle}");
        // The horizontal scale is the vertical one (both offsets over half the height).
        let d = ray_direction(55.0, [1.0, 0.0, 0.0, 0.0], true, [0, 0, 800, 600], 700, 300);
        let t = (27.5f64.to_radians()).tan();
        assert!(((d[0] / -d[2]) as f64 - t).abs() < 1e-5);
    }

    /// The game's camera looking along +X (as tsl-render builds it) sends the middle ray along
    /// +X.
    #[test]
    fn a_camera_looking_along_x() {
        let c = crate::camera::Camera::new(Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0);
        let (a, b) = mouse_segment(&c, (1280, 720), 640, 360);
        let d = (b - a).normalize();
        assert!((d - Vec3::X).length() < 1e-5, "{d:?}");
        assert!((a - Vec3::new(1.1, 2.0, 3.0)).length() < 1e-5);
        // A pixel up on the GUI (y down) points up.
        let (a, b) = mouse_segment(&c, (1280, 720), 640, 100);
        assert!((b - a).z > 0.0);
    }

    /// GetStickyMouseThreshhold at the image's 800 x 600: 80² + 60².
    #[test]
    fn the_sticky_threshold() {
        assert_eq!(sticky_threshold(800, 600), 10000.0);
        assert_eq!(sticky_threshold(1280, 720), 128.0 * 128.0 + 72.0 * 72.0);
    }

    #[test]
    fn the_reticle_sizes() {
        assert_eq!(reticle_size(4.0, false), 64);
        assert_eq!(reticle_size(36.0, false), 58);
        assert_eq!(reticle_size(99.0, false), 55);
        assert_eq!(reticle_size(100.0, false), 32);
        assert_eq!(reticle_size(101.0, false), 32);
        assert_eq!(reticle_size(400.0, true), 44);
        assert_eq!(reticle_size(901.0, true), 16);
    }

    #[test]
    fn the_pick_rules() {
        let o = |kind| PickObject { id: 7, kind, position: Vec3::ZERO };
        let door = |is_static, open| o(PickKind::Door { is_static, open, plot: false, locked: false, trap_shown: false, trap_hostile: false });
        assert_eq!(pick_rule(&door(false, false)), Rule::Pick(7));
        assert_eq!(pick_rule(&door(false, true)), Rule::Nothing);
        assert_eq!(pick_rule(&door(true, false)), Rule::Nothing);
        let placeable = |useable, is_static, see_through| {
            o(PickKind::Placeable { useable, is_static, see_through, has_inventory: false, plot: false, locked: false, corpse: false, body_bag: false, use_search: None, f244_zero: true, hostile: false, disliked: false, trap_shown: false, trap_hostile: false })
        };
        assert_eq!(pick_rule(&placeable(true, false, false)), Rule::Pick(7));
        assert_eq!(pick_rule(&placeable(false, false, true)), Rule::LookThrough);
        assert_eq!(pick_rule(&placeable(true, true, false)), Rule::Nothing);
        let creature = |dead, corpse| o(PickKind::Creature { dead, corpse, hostile: false, confused: false, seen: true });
        assert_eq!(pick_rule(&creature(true, false)), Rule::Pick(7));
        assert_eq!(pick_rule(&creature(true, true)), Rule::Nothing);
    }

    #[test]
    fn the_in_range_list_is_sorted_by_angle() {
        let creature = |id, x: f32, y: f32, hostile| PickObject { id, kind: PickKind::Creature { dead: false, corpse: false, hostile, confused: false, seen: true }, position: Vec3::new(x, y, 0.0) };
        // Facing +Y (Yaw 0): +X is 270 degrees round (Yaw is counterclockwise from +Y), -X 90.
        let list = in_range(Vec3::ZERO, Vec3::Y, &[creature(1, 5.0, 0.0, false), creature(2, -5.0, 0.0, false), creature(3, 0.0, 5.0, false), creature(4, 0.0, 20.0, false), creature(5, 0.0, -20.0, true)]);
        assert_eq!(list, vec![3, 2, 5, 1]);
    }

    fn placeable(hostile: bool, disliked: bool, trap_shown: bool, trap_hostile: bool) -> PickKind {
        PickKind::Placeable { useable: true, is_static: false, see_through: false, has_inventory: false, plot: false, locked: false, corpse: false, body_bag: false, use_search: None, f244_zero: true, hostile, disliked, trap_shown, trap_hostile }
    }

    /// case 9: a useable placeable whose (placeables.2da Hostile) is set and
    /// whose reputation toward the player is 10 or less takes the 30 m range; either alone, 10 m.
    #[test]
    fn a_hostile_placeable_takes_the_long_range() {
        let at = |id, kind| PickObject { id, kind, position: Vec3::new(0.0, 20.0, 0.0) };
        let list = in_range(Vec3::ZERO, Vec3::Y, &[at(1, placeable(true, true, false, false)), at(2, placeable(true, false, false, false)), at(3, placeable(false, true, false, false))]);
        assert_eq!(list, vec![1]);
        assert_eq!(in_range_candidate(&at(4, placeable(true, true, false, false))), Some(true));
        assert_eq!(in_range_candidate(&at(5, placeable(false, true, true, true))), Some(false));
    }

    /// virtual method: the placeable's own Hostile column (no reputation), the trigger's
    /// a door's return_zero.
    #[test]
    fn is_hostile_by_kind() {
        assert!(is_hostile(&placeable(true, false, false, false)));
        assert!(!is_hostile(&placeable(false, true, true, true)));
        assert!(is_hostile(&PickKind::Trigger { trap: true, hostile: true }));
        assert!(!is_hostile(&PickKind::Door { is_static: false, open: false, plot: false, locked: false, trap_shown: true, trap_hostile: true }));
        assert!(!is_hostile(&PickKind::Item));
    }

    /// UpdateStickyTarget's hostile reticle for doors and placeables: both trap fields, or (a
    /// placeable) IsHostile with the reputation under 0xb.
    #[test]
    fn the_hostile_reticle() {
        let door = |trap_shown, trap_hostile| PickKind::Door { is_static: false, open: false, plot: false, locked: false, trap_shown, trap_hostile };
        assert!(reticle_hostile(&door(true, true)));
        assert!(!reticle_hostile(&door(true, false)));
        assert!(!reticle_hostile(&door(false, true)));
        assert!(reticle_hostile(&placeable(false, false, true, true)));
        assert!(!reticle_hostile(&placeable(false, false, true, false)));
        assert!(reticle_hostile(&placeable(true, true, false, false)));
        assert!(!reticle_hostile(&placeable(true, false, false, false)));
        assert!(reticle_hostile(&PickKind::Trigger { trap: true, hostile: true }));
    }

    /// The 0x10 block's (hostile, shown) BOOLs: reputation 0x59 is hostile, 0x5a not; a trap
    /// shows when flagged, friendly, of the player's faction or detected, and only when set.
    #[test]
    fn the_trap_bools() {
        assert_eq!(trap_bools(0x59, false, true, false, false), (true, false));
        assert_eq!(trap_bools(0x59, false, true, true, false), (true, true));
        assert_eq!(trap_bools(0x59, false, true, false, true), (true, true));
        assert_eq!(trap_bools(0x5a, false, true, false, false), (false, true));
        assert_eq!(trap_bools(0, true, true, false, false), (false, true));
        assert_eq!(trap_bools(0, false, false, true, true), (true, false));
    }

    /// The range test: 10 m flat (z ignored), 30 m when hostile, nothing behind the camera.
    #[test]
    fn near_enough_by_range_and_side() {
        let (player, camera) = (Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO);
        assert!(near_enough(player, camera, Vec3::new(0.0, 15.0, 40.0), false));
        assert!(!near_enough(player, camera, Vec3::new(0.0, 15.1, 0.0), false));
        assert!(near_enough(player, camera, Vec3::new(0.0, 35.0, 0.0), true));
        assert!(!near_enough(player, camera, Vec3::new(0.0, -0.5, 0.0), true));
    }

    #[test]
    fn the_sticky_mouse() {
        let c = |id, x: f32, pos: Vec3| Sticky { id, reticle: Vec3::new(x, 100.0, 0.5), position: pos, hostile: false };
        let player = Vec3::new(0.0, 5.0, 0.0);
        let camera = Vec3::ZERO;
        let cands = [c(1, 150.0, Vec3::new(0.0, 8.0, 0.0)), c(2, 120.0, Vec3::new(1.0, 8.0, 0.0)), c(3, 101.0, Vec3::new(0.0, -2.0, 0.0)), c(4, 102.0, Vec3::new(0.0, 30.0, 0.0))];
        // 3 is behind the camera, 4 beyond 10 m: 2 is the nearest of the rest.
        assert_eq!(sticky(Vec2::new(100.0, 100.0), 10000.0, player, camera, &cands), Some(2));
        assert_eq!(sticky(Vec2::new(500.0, 100.0), 10000.0, player, camera, &cands), None);
    }

    /// The prologue's computer (comcon, template comppnl002) is placeables.2da row 0, PLC_Invis: no lookathook, so
    /// CSWCObject::GetReticlePoint falls to GetCenterPoint, the middle of Gob::virtual method's box
    /// which virtual method grows over the meshes' vertices (Box106: about 0.83 x 0.78 x 0.6 m from the floor up), not
    /// the model header's box ((-5, -5, -1) to (5, 5, 10), whose middle is 4.5 m up and off the top of the screen).
    /// The point is 0.3 m above the placeable, turned with it; a door model's "lookathook" is its node.
    #[test]
    fn an_invisible_placeable_points_at_the_middle_of_its_mesh() {
        let Some(game) = crate::steam_install().filter(|g| g.join("chitin.key").is_file()) else { return };
        let mut res = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let area = crate::area::Area {
            sim: None,
            module: String::new(),
            name: "pick test".into(),
            layout: Default::default(),
            visibility: None,
            lighting: Default::default(),
            rooms: Vec::new(),
            objects: Vec::new(),
            entry: None,
            warnings: Vec::new(),
            head_tracks: Default::default(),
            creature_audio: Default::default(),
        };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let placed = |model: &str, kind: ObjectKind| crate::area::Placed {
            kind,
            object: None,
            model: model.into(),
            position: [56.0, 62.5342, 2.1],
            facing: -1.570_794_2,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: String::new(),
            weapons: Vec::new(),
            client: None,
        };
        let invis = scene.add(&mut res, placed("plc_invis", ObjectKind::Placeable), None).expect("PLC_Invis");
        scene.update(0.0);
        let (lo, hi) = gob_box(&scene, invis).unwrap();
        assert!((lo[2] - 0.0).abs() < 1e-4 && (hi[2] - 0.6).abs() < 1e-4, "{lo:?} {hi:?}");
        assert!(hi[0] < 0.5 && lo[0] > -0.5, "the mesh's box, not the header's: {lo:?} {hi:?}");
        let p = reticle_world(&scene, invis).unwrap();
        assert!((p.z - 2.4).abs() < 1e-3, "{p}");
        // The box's middle (-0.014, -0.004) turned by -90 degrees: (-0.004, 0.014) from the placeable.
        assert!((p.x - 56.0).abs() < 0.02 && (p.y - 62.5342).abs() < 0.02, "{p}");
        // PartTriMesh::HitCheckGeom tests a mesh with vertices whether or not it
        // is drawn: the mouse's ray straight down onto the placeable meets Box106's top, 0.6 m above it.
        let hit = scene.instance_ray(invis, Vec3::new(56.0, 62.53, 5.0), Vec3::new(56.0, 62.53, 0.0)).expect("the undrawn box is hit");
        assert!((hit.z - 2.7).abs() < 1e-3, "{hit}");
        assert!(mouse_tests(crate::gobhits::class_word(&scene.instances[invis].model), false), "a placeable's class is tested by the mouse");
        // A door's model has a lookathook: the node, not the box.
        let door = scene.add(&mut res, placed("dor_eh1", ObjectKind::Door), None).expect("DOR_EH1");
        scene.update(0.0);
        let hook = scene.instances[door].model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("lookathook")).expect("a lookathook");
        assert_eq!(reticle_world(&scene, door), Some(scene.instances[door].world[hook].w_axis.truncate()));
    }
}
