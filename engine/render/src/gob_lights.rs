//! How a Gob (a creature, placeable, door, wielded item, head, the parts of an animated room)
//! picks the lights it is drawn with, as the engine does it each frame ( section 5
//! "Which lights light a Gob").
//!
//! Scene::virtual method, for every Gob it draws:

use std::cmp::Ordering;

use glam::Vec3;
use tsl_formats::mdl::{Model, Part};

use crate::anim::Pose;

pub const VP_LIGHTS: usize = 3;
/// The Gob's sphere radius is scaled by this.
pub const GOB_RADIUS_SCALE: f32 = 1.35;
/// PrioritizeLights' value for a black light or one without a radius.
pub const UNLIT: f32 = 100000.0;
/// The dynamic type EnableLightsDynamicOnly keeps for static parts (cmp dword ptr
/// 1 at ).
pub const STATIC_DYNAMIC_TYPE: u32 = 1;
/// The radius sets the static lights up with: the drawing camera's far distance
/// which LoadModule sets to 10000 on the module's camera.
pub const STATIC_FAR: f32 = 10000.0;
/// The fade-in and fade-out rate of a "fading" light in a Gob's set, a second.
pub const FADE_RATE: f32 = 3.0;

/// A sphere in a part's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub centre: Vec3,
    pub radius: f32,
}

/// Part::GetMinimumSphere's step: the sphere so far and a child's (already in this part's space).
pub fn merge_part(cur: Sphere, child: Sphere) -> Sphere {
    let (big, small, big_centre) = if child.radius <= cur.radius { (cur.radius, child.radius, cur.centre) } else { (child.radius, cur.radius, child.centre) };
    let d = magnitude(cur.centre - child.centre);
    if small + d <= big || d == 0.0 {
        return Sphere { centre: big_centre, radius: big };
    }
    let a = -child.radius / d;
    let b = cur.radius / d;
    let t = (a + 1.0 + b) / 2.0;
    let u = (b + 1.0) - t;
    Sphere { centre: child.centre + (cur.centre - child.centre) * t, radius: u * d }
}

/// PartTriMesh::GetMinimumSphere's step: the part's sphere so far and its mesh's (the trimesh
/// header's radius and average point ). When the mesh's radius is at least the
/// sphere's, the result is the mesh's sphere alone (the centre is overwritten before the
/// distance is taken); otherwise the radius grows by `(d + 3r - r_mesh) / 2`, not the true
/// `(d + r + r_mesh) / 2`: the game's own arithmetic, kept.
pub fn merge_mesh(cur: Sphere, mesh: Sphere) -> Sphere {
    if cur.radius <= mesh.radius {
        return mesh;
    }
    let d = magnitude(mesh.centre - cur.centre);
    if mesh.radius + d <= cur.radius || d == 0.0 {
        return cur;
    }
    let t = ((d - cur.radius) + mesh.radius) * 0.5;
    Sphere { centre: cur.centre + (mesh.centre - cur.centre) * (t / d), radius: (d + cur.radius) - t }
}

/// vector_magnitude: the sum of squares (z² + (y² + x²)) rounded to a float, its root
/// rounded to a float.
pub fn magnitude(v: Vec3) -> f32 {
    let (x, y, z) = (v.x as f64, v.y as f64, v.z as f64);
    let sum = (z * z + (y * y + x * x)) as f32;
    (sum as f64).sqrt() as f32
}

/// Whether the node is drawn by a PartTriMesh or one of its kinds (skin, dangly, animmesh, AABB
/// lightsaber): their dispatch table answers the part itself.
fn is_mesh(model: &Model, index: usize) -> bool {
    matches!(model.nodes[index].part, Part::Mesh(_))
}

pub fn mesh_below(model: &Model, index: usize) -> bool {
    is_mesh(model, index) || model.nodes[index].children.iter().any(|&c| mesh_below(model, c))
}

/// GetMinimumSphere of a part (in its own space), with the parts' local transforms of `pose`.
/// Its own radius starts at 0; the children's
/// spheres join only when a mesh lies under the part.
pub fn part_sphere(model: &Model, pose: &Pose, index: usize) -> Sphere {
    let mut s = Sphere { centre: Vec3::ZERO, radius: 0.0 };
    if mesh_below(model, index) {
        for &c in &model.nodes[index].children {
            let child = part_sphere(model, pose, c);
            let (p, q) = pose.local[c];
            // (1): a w of ±1 skips the rotation.
            let rotated = if q.w == 1.0 || q.w == -1.0 { child.centre } else { q * child.centre };
            s = merge_part(s, Sphere { centre: rotated + p, radius: child.radius });
        }
    }
    if let Part::Mesh(mesh) = &model.nodes[index].part {
        s = merge_mesh(s, Sphere { centre: Vec3::from(mesh.average), radius: mesh.radius });
    }
    s
}

/// Gob : the model's sphere at rest times the Gob's scale times 1.35.
pub fn gob_radius(model: &Model, scale: f32) -> f32 {
    let Some(root) = model.nodes.iter().position(|n| n.parent.is_none()) else { return 1.0 };
    let pose = Pose::rest(model);
    part_sphere(model, &pose, root).radius * scale * GOB_RADIUS_SCALE
}

/// What compares two lights by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub priority: i32,
    /// the node's dynamic type (0, 1 or 2).
    pub dynamic_type: i32,
    /// PrioritizeLights' distance over radius.
    pub ratio: f32,
    /// The colour is black.
    pub black: bool,
    /// The light's address, the last tie-break (redemption: its index).
    pub order: usize,
}

/// the qsort comparator of the illumination and shadow lists: black lights last
/// then by priority, then dynamic type 1 before 2 before 0 (as the game's branches order them:
/// a 2 against a 1 falls through to the distance), then distance over radius, then address.
pub fn compare(a: &Key, b: &Key) -> Ordering {
    if a.black {
        return Ordering::Greater;
    }
    if b.black {
        return Ordering::Less;
    }
    if a.priority < b.priority {
        return Ordering::Less;
    }
    if b.priority < a.priority {
        return Ordering::Greater;
    }
    let (ta, tb) = (a.dynamic_type, b.dynamic_type);
    if ta == 0 && ta < tb {
        return Ordering::Greater;
    }
    match ta {
        1 if tb == 0 || tb == 2 => return Ordering::Less,
        2 if tb == 0 => return Ordering::Less,
        1 | 2 => {}
        _ if tb == 1 => return Ordering::Greater,
        _ => {}
    }
    // `fcompp; test ah, 0x41; jne` then `fcompp; test ah, 5; jp`: b above a is Less, b below a Greater; equal ratios
    // and a NaN go to the address.
    if b.ratio > a.ratio {
        Ordering::Less
    } else if b.ratio < a.ratio || b.order < a.order {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

/// Sorts by `compare` with an insertion sort. `compare` isn't a total order (an entry against
/// itself is Less, and a type 2 against a type 1 falls through to the distance both ways), and
/// the standard library's sorts may panic on such a comparator; this one can't, and it gives the
/// same order as any sort wherever the comparisons agree. the engine sorts with MSVC's qsort, whose
/// order on the inconsistent pairs isn't reproduced here.
pub fn sort_keyed<T>(list: &mut [T], key: impl Fn(&T) -> &Key) {
    for i in 1..list.len() {
        let mut j = i;
        while j > 0 && compare(key(&list[j - 1]), key(&list[j])) == Ordering::Greater {
            list.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// A candidate light as LightManager sees it.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub index: usize,
    pub position: Vec3,
    /// the colour the controllers set (no multiplier).
    pub colour: Vec3,
    pub radius: f32,
    pub affect_dynamic: bool,
    pub dynamic_type: u32,
    pub priority: u32,
}

/// SetupLightsForThisPositionAndRadius: whether a candidate enters the Gob's render list.
pub fn admitted(c: &Candidate, at: Vec3, radius: f32) -> bool {
    if !(c.radius > 0.0) || !(c.affect_dynamic || c.dynamic_type != 0) || c.colour == Vec3::ZERO {
        return false;
    }
    let dx = (c.position.x - at.x).abs();
    let dy = (c.position.y - at.y).abs();
    let reach = radius + radius;
    dx - c.radius < reach && dy - c.radius < reach
}

#[allow(clippy::neg_cmp_op_on_partial_ord)] // a NaN takes the game's branch
pub fn ratio(c: &Candidate, at: Vec3) -> f32 {
    // `fcomp 0; test ah, 0x41; jne`: a radius not above 0, a NaN among them, is unlit.
    if c.colour == Vec3::ZERO || !(c.radius > 0.0) {
        return UNLIT;
    }
    let d = c.position - at;
    let d = magnitude(Vec3::new(d.x, d.y, 0.0));
    (d as f64 / c.radius as f64) as f32
}

/// Zero-allocation version of [`illumination`] writing sorted `(Key, light_idx, ratio)` into
/// caller-owned `scratch` (reused across all Gobs in a frame).
pub fn illumination_into(
    candidates: &[Candidate],
    at: Vec3,
    radius: f32,
    scratch: &mut Vec<(Key, usize, f32)>,
) {
    scratch.clear();
    for c in candidates {
        if !admitted(c, at, radius) || c.radius == 0.0 || c.colour == Vec3::ZERO {
            continue;
        }
        let r = ratio(c, at);
        if r <= 1.0 {
            scratch.push((
                Key {
                    priority: c.priority as i32,
                    dynamic_type: c.dynamic_type as i32,
                    ratio: r,
                    black: false,
                    order: c.index,
                },
                c.index,
                r,
            ));
        }
    }
    sort_keyed(scratch, |e| &e.0);
}

/// The Gob's illumination list: the candidates it admits that it stands
/// inside, in order, with their ratios. The vertex program takes the first
/// `VP_LIGHTS`; the shadow light is the first with its shadow word set.
pub fn illumination(candidates: &[Candidate], at: Vec3, radius: f32) -> Vec<(usize, f32)> {
    let mut list = Vec::new();
    illumination_into(candidates, at, radius, &mut list);
    list.into_iter().map(|(_, i, r)| (i, r)).collect()
}

/// One light of a Gob's record (CAurObjectLightContainer, Gob : +4 the lights, their
/// fades).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordLight {
    /// The light (redemption: its index in `Scene::lights`).
    pub light: usize,
    pub fade: f32,
    /// The node's "fading" flag: ramps at FADE_RATE a second, else jumps.
    pub fading: bool,
}

/// redemption does not call this yet: it draws a still, and under `--state` takes each Gob's fades
/// as the game recorded them for that frame (`Scene::light_fades`); without `--state` every light
/// of a Gob's set is drawn faded in. Stepping the records over time (per Gob, from an empty record
/// when it is first set up) is what a moving `--play` scene would add.
pub fn step_record(record: &mut Vec<RecordLight>, chosen: &[(usize, bool)], dt: f32) {
    let step = dt as f64 * FADE_RATE as f64;
    let mut i = record.len();
    while i > 0 {
        i -= 1;
        let r = &mut record[i];
        if chosen.iter().any(|&(l, _)| l == r.light) {
            r.fade = if !r.fading { 1.0 } else if step + r.fade as f64 <= 1.0 { (step + r.fade as f64) as f32 } else { 1.0 };
        } else {
            r.fade = if !r.fading { 0.0 } else if 0.0 <= r.fade as f64 - step { (r.fade as f64 - step) as f32 } else { 0.0 };
            // `fade < 0 != (fade == 0)`: at or below 0 it leaves.
            if r.fade <= 0.0 {
                record.remove(i);
            }
        }
    }
    // : the appending starts only while the record holds fewer than VP_LIGHTS and fewer
    // than the temporary list; inside the loop only the
    // VP_LIGHTS bound is tested again.
    let listed = chosen.len().min(VP_LIGHTS);
    if record.len() >= listed {
        return;
    }
    for &(light, fading) in chosen.iter().take(VP_LIGHTS) {
        if record.len() >= VP_LIGHTS {
            break;
        }
        if !record.iter().any(|r| r.light == light) {
            record.push(RecordLight { light, fade: 0.0, fading });
        }
    }
}

pub const CHOSEN_CAP: i32 = 1;
/// (0.3, never written): the seconds a chosen light takes to fade in.
pub const CHOSEN_FADE_TIME: f32 = 0.3;
/// The priority the shadow-light pick of mode 2 starts under.
pub const SUN_PICK_START: i32 = 6;
/// The radius from which a light counts as the sun's in mode 2 and in.
pub const SUN_RADIUS: f64 = 1000.0;

/// What reads and writes of a light (PartLight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChoiceLight {
    /// the shadow word.
    pub shadow: u32,
    /// ambient only.
    pub ambient_only: u32,
    /// the radius (mode 2's sun test).
    pub radius: f32,
    /// the dynamic type.
    pub dynamic_type: u32,
    /// PrioritizeLights' distance over radius.
    pub ratio: f32,
    /// the light's fade in the chosen list (written).
    pub fade: f32,
    /// The node's lightpriority, read by mode 2.
    pub priority: i32,
}

/// The LightManager's lists keeps across frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChosenLights {
    pub chosen: Vec<u32>,
    /// : mode 2's pick (left as it was when nothing is picked).
    pub sun: u32,
    /// : the chosen list of the last call in a mode other than 1 and 2; : mode 1's.
    pub previous: Vec<u32>,
    pub previous_dynamic: Vec<u32>,
}

/// - Mode 2: the chosen list is emptied and gets the one light, of all of them, with the shadow
/// word, not ambient only, and either a radius of at least 1000 (or a NaN) or dynamic type 0
/// whose node priority is the lowest under 6 (the first of equals); it goes to too.
///
/// The x87 steps are f64 (the frame time and the fade time are f32), stored as f32.
#[allow(clippy::too_many_arguments)]
pub fn choose_lights(mode: i32, all: &[u32], shadow_list: &[u32], lights: &mut [ChoiceLight], out: &mut ChosenLights, cap: i32, dt: f32, fade_time: f32) {
    out.chosen.clear();
    if mode == 2 {
        let mut best: Option<u32> = None;
        let mut bound = SUN_PICK_START;
        for &l in all {
            let p = &lights[l as usize];
            if p.shadow == 0 || p.ambient_only != 0 {
                continue;
            }
            // `fcomp 1000.0; test ah, 5; jp`: at least 1000 or a NaN passes, else dynamic type 0.
            if (p.radius as f64) < SUN_RADIUS && p.dynamic_type != 0 {
                continue;
            }
            if p.priority < bound {
                bound = p.priority;
                best = Some(l);
            }
        }
        if let Some(l) = best {
            out.chosen.push(l);
            out.sun = l;
        }
        return;
    }
    let mut i = 0;
    while (out.chosen.len() as i32) < cap && i < shadow_list.len() {
        let l = shadow_list[i];
        let p = &lights[l as usize];
        i += 1;
        if mode == 1 && p.dynamic_type == 0 {
            continue;
        }
        // `fcomp 1.0; test ah, 0x41; jne`: at most 1 or a NaN is taken.
        if p.ratio > 1.0 {
            continue;
        }
        out.chosen.push(l);
        if mode == 1 {
            break;
        }
    }
    let kept = if mode == 1 { out.previous_dynamic.clone() } else { out.previous.clone() };
    let count = |list: &[u32], l: u32| list.iter().filter(|&&x| x == l).count();
    for k in 0..out.chosen.len() {
        let l = out.chosen[k];
        if count(&kept, l) == 0 {
            lights[l as usize].fade = 0.0;
        }
    }
    let mut k = 0;
    while (k as i32) < cap && k < kept.len() {
        let l = kept[k];
        if count(&out.chosen, l) == 0 {
            let p = &mut lights[l as usize];
            // fld dt; fmul 2.0 (double); fdiv fade_time; fsubr fade; `test ah, 5; jp`: below 0
            // is 0, anything else (a NaN too) stays.
            let v = p.fade as f64 - (dt as f64 * 2.0) / fade_time as f64;
            p.fade = if v < 0.0 { 0.0 } else { v } as f32;
            if p.fade > 0.0 {
                // : appended, then moved to the front.
                out.chosen.insert(0, l);
            }
        }
        k += 1;
    }
    if out.chosen.len() as i32 > cap {
        out.chosen.truncate(cap.max(0) as usize);
    }
    for k in 0..out.chosen.len() {
        let p = &mut lights[out.chosen[k] as usize];
        // fld dt; fdiv fade_time; fadd fade; `test ah, 0x41; jne`: above 1 is 1.
        let v = dt as f64 / fade_time as f64 + p.fade as f64;
        p.fade = if v > 1.0 { 1.0 } else { v } as f32;
    }
    if mode == 1 {
        out.previous_dynamic = out.chosen.clone();
    } else {
        out.previous = out.chosen.clone();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomBox {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl RoomBox {
    /// The box Scene::virtual method starts from: it holds
    /// nothing until a part grows it.
    pub const EMPTY: RoomBox = RoomBox { min: [100000.0; 2], max: [-100000.0; 2] };

    /// test: `min <= p <= max` on x and y ( `test ah, 0x41; jp`: equal
    /// passes; `test ah, 1; jne`: skipped only when max < p; a NaN fails both).
    pub fn holds(&self, x: f32, y: f32) -> bool {
        self.min[0] <= x && self.min[1] <= y && x <= self.max[0] && y <= self.max[1]
    }
}

/// : `floor(v / step + 0.5) × step`, the product rounded to a float.
pub fn snap(v: f32) -> f32 {
    let step = 0.001f32;
    let n = (v as f64 / step as f64 + 0.5).floor() as f32;
    (n as f64 * step as f64) as f32
}

pub fn room_box(model: &Model, rest_model: &[glam::Mat4], base: glam::Mat4, is_static: &dyn Fn(usize) -> bool) -> RoomBox {
    let mut b = RoomBox::EMPTY;
    for (i, node) in model.nodes.iter().enumerate() {
        let Part::Mesh(mesh) = &node.part else { continue };
        if !is_static(i) || matches!(mesh.kind, tsl_formats::mdl::MeshKind::Aabb(_)) || mesh.background_geometry {
            continue;
        }
        let Some(m) = rest_model.get(i) else { continue };
        let to_world = base * *m;
        for v in &mesh.vertices {
            let w = to_world.transform_point3(Vec3::from(*v));
            let (x, y) = (snap(w.x), snap(w.y));
            b.min = [b.min[0].min(x), b.min[1].min(y)];
            b.max = [b.max[0].max(x), b.max[1].max(y)];
        }
    }
    b
}

/// The rooms files a Gob light at (x, y) into: every room whose box holds it, or every
/// room when none does.
pub fn filed_rooms(boxes: &[RoomBox], x: f32, y: f32) -> Vec<usize> {
    let holding: Vec<usize> = (0..boxes.len()).filter(|&i| boxes[i].holds(x, y)).collect();
    if holding.is_empty() { (0..boxes.len()).collect() } else { holding }
}

/// Zero-allocation equivalent of `filed_rooms(boxes, x, y).iter().any(|&room| on[room])`.
#[inline]
pub fn any_filed_room_on(boxes: &[RoomBox], on: &[bool], x: f32, y: f32) -> bool {
    let mut any_holding = false;
    for (i, b) in boxes.iter().enumerate() {
        if b.holds(x, y) {
            any_holding = true;
            if on.get(i).copied().unwrap_or(false) {
                return true;
            }
        }
    }
    if !any_holding {
        return on.iter().take(boxes.len()).any(|&v| v);
    }
    false
}

/// CollectLightsForGivenRoom's rooms for a current room: its .vis list (both ways) and itself;
/// every room without one.
pub fn collected_rooms(visible: &[Vec<usize>], current: Option<usize>, count: usize) -> Vec<bool> {
    let mut on = vec![current.is_none(); count];
    if let Some(cur) = current.filter(|&c| c < count) {
        on[cur] = true;
        for &v in visible.get(cur).into_iter().flatten() {
            if v < count {
                on[v] = true;
            }
        }
    }
    on
}

/// The.vis as Scene::SetVisibility files it: each listed pair both ways, by layout index
pub fn visibility(rooms: &[String], vis: &[(String, Vec<String>)]) -> Vec<Vec<usize>> {
    let index = |name: &str| rooms.iter().position(|r| r.eq_ignore_ascii_case(name));
    let mut out = vec![Vec::new(); rooms.len()];
    for (room, seen) in vis {
        let Some(a) = index(room) else { continue };
        for s in seen {
            let Some(b) = index(s) else { continue };
            if !out[a].contains(&b) {
                out[a].push(b);
            }
            if !out[b].contains(&a) {
                out[b].push(a);
            }
        }
    }
    out
}

/// The scene's rooms as LightManager's candidate list sees them.
#[derive(Default)]
pub struct RoomLights {
    /// The layout's rooms (their instance indices, usize::MAX for one not loaded), in layout order.
    pub rooms: Vec<usize>,
    /// Their models' names.
    pub names: Vec<String>,
    /// Each room's box (the room model's bounding box at its layout position).
    pub boxes: Vec<RoomBox>,
    /// The rooms each room sees (the .vis, both ways).
    pub visible: Vec<Vec<usize>>,
    /// Whether the area has a.vis: without one LoadArea marks the scene as having no current
    /// room, and every room's lights are candidates.
    pub has_vis: bool,
    /// The scene's current room: room 0 after LoadArea, then the room under the player.
    pub current: Option<usize>,
    /// The last focus position looked up and the room found there ( is a trace per
    /// room: done once per position, not once per draw).
    pub looked_up: std::cell::Cell<Option<([u32; 3], Option<usize>)>>,
    pub probe: Option<[f32; 3]>,
    /// The rooms' walkmeshes, for.
    pub walkmesh: Option<tsl_walkmesh::Area>,
    /// Each room's "<model>a" node (SpawnPartsForTile makes those rooms Gobs: the lights under
    /// it are Gob lights, filed by position; the others are the room's own).
    pub gob_roots: Vec<Option<usize>>,
}

impl RoomLights {
    pub fn new(res: &mut crate::resources::Resources, area: &crate::area::Area, scene: &crate::scene::Scene) -> RoomLights {
        use crate::area::ObjectKind;
        // Layout order, as the walkmesh's rooms and the scene's are; a room
        // whose model didn't load has no instance (usize::MAX) and no lights.
        let mut free: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Room).collect();
        let rooms: Vec<usize> = area
            .layout
            .rooms
            .iter()
            .map(|r| match free.iter().position(|&i| scene.instances[i].placed.model.eq_ignore_ascii_case(r.model.as_str()) && scene.instances[i].placed.position == r.position) {
                Some(k) => free.remove(k),
                None => usize::MAX,
            })
            .collect();
        let boxes = area
            .layout
            .rooms
            .iter()
            .zip(&rooms)
            .map(|(_, &i)| match scene.instances.get(i) {
                // The static parts are the nodes flattens: all of a static room's
                // the ones outside a room Gob's tree.
                Some(inst) => room_box(&inst.model, &inst.rest_model, inst.base, &|n| !inst.gob.is_gob_part(n)),
                None => RoomBox::EMPTY,
            })
            .collect();
        let names: Vec<String> = area.layout.rooms.iter().map(|r| r.model.as_str().to_string()).collect();
        let vis: Vec<(String, Vec<String>)> = area
            .visibility
            .as_ref()
            .map(|v| v.rooms.iter().map(|(r, seen)| (r.as_str().to_string(), seen.iter().map(|s| s.as_str().to_string()).collect())).collect())
            .unwrap_or_default();
        let gob_roots = rooms
            .iter()
            .map(|&i| scene.instances.get(i).and_then(|inst| inst.model.find(&format!("{}a", inst.model.name))))
            .collect();
        let has_vis = area.visibility.is_some();
        RoomLights {
            visible: visibility(&names, &vis),
            names,
            boxes,
            rooms,
            has_vis,
            current: has_vis.then_some(0),
            looked_up: std::cell::Cell::new(None),
            probe: None,
            walkmesh: crate::walk::load(res, &area.layout).ok(),
            gob_roots,
        }
    }
}

impl crate::scene::Scene {
    pub fn gob_place(&self, instance: usize) -> (Vec3, f32) {
        let inst = &self.instances[instance];
        let at = match inst.attach {
            Some((parent, node)) => self.instances[parent].world[node].w_axis.truncate(),
            None => inst.base.w_axis.truncate(),
        };
        // A room Gob's sphere is the whole room model's: NewCAurObject computes it before
        // keeps only the "<model>a" subtree (src/room_gob.rs, GobInfo::new).
        let sphere = if inst.placed.kind == crate::area::ObjectKind::Room { inst.gob.sphere.1 } else { inst.gob_sphere };
        (at, sphere * inst.scale)
    }

    /// CClientExoAppInternal::UpdateRoom: the room finds under the player becomes
    /// the current room; none found leaves it. Each frame (Scene::update).
    pub fn locate_light_room(&mut self) {
        if let Some(room) = self.room_under_focus() {
            self.light_rooms.current = Some(room);
        }
    }

    /// The room finds under the focus creature (the player), if any.
    fn room_under_focus(&self) -> Option<usize> {
        let r = &self.light_rooms;
        let focus = self.shadow_focus?;
        if !r.has_vis {
            return None;
        }
        let at = r.probe.map_or_else(|| self.instances[focus].base.w_axis.truncate(), Vec3::from);
        let key = at.to_array().map(f32::to_bits);
        if let Some((k, room)) = r.looked_up.get()
            && k == key
        {
            return room;
        }
        let room = r
            .walkmesh
            .as_ref()
            .and_then(|w| {
                tsl_walkmesh::room_index(w, at.to_array(), false)
                    .ok()
                    .filter(|&i| i >= 0)
                    // Placed dialog/holocall cameras (e.g. `003ebo` Cam 2/14/29/32/42) can sit over
                    // non-walkable material 7; fall back to any walkmesh material before sticking
                    // to a stale room from the player's location.
                    .or_else(|| tsl_walkmesh::room_index(w, at.to_array(), true).ok().filter(|&i| i >= 0))
            })
            .filter(|&i| (i as usize) < r.rooms.len())
            .map(|i| i as usize);
        r.looked_up.set(Some((key, room)));
        room
    }

    /// The scene's current room: the room under the player, else the last one found (room 0
    /// after the load); None without a .vis (every room's lights).
    pub fn current_light_room(&self) -> Option<usize> {
        if !self.light_rooms.has_vis {
            return None;
        }
        self.room_under_focus().or(self.light_rooms.current)
    }

    /// The room a static room light belongs to (its layout index), or None for a Gob light (an
    /// object's, the sun's, the weather's, or one under an animated room's "<model>a" node).
    pub fn static_room(&self, light: &crate::scene::Light) -> Option<usize> {
        let r = &self.light_rooms;
        let room = r.rooms.iter().position(|&i| i == light.owner)?;
        match (r.gob_roots.get(room).copied().flatten(), light.node) {
            (Some(root), Some(node)) => {
                let model = &self.instances[light.owner].model;
                let mut n = Some(node);
                while let Some(i) = n {
                    if i == root {
                        return None;
                    }
                    n = model.nodes[i].parent;
                }
                Some(room)
            }
            _ => Some(room),
        }
    }

    /// LightManager's candidate list this frame, as `Candidate`s.
    pub fn light_candidates(&self) -> Vec<Candidate> {
        let r = &self.light_rooms;
        let on = collected_rooms(&r.visible, self.current_light_room(), r.rooms.len());
        self.lights
            .iter()
            .enumerate()
            .filter(|(_, l)| l.plain != Vec3::ZERO)
            .filter(|(_, l)| {
                let filed = || any_filed_room_on(&r.boxes, &on, l.position.x, l.position.y);
                match self.static_room(l) {
                    // A static light of a room Gob's model is a Gob light too: NewCAurObject
                    // registered every light of the whole model with the LightManager (its
                    // list) before moved the light into the room's own list, so it is
                    // collected with its room and filed by its position like any Gob light (the
                    // live candidate lists hold such lights twice; a set either way).
                    Some(room) => on[room] || (r.gob_roots.get(room).copied().flatten().is_some() && filed()),
                    None => filed(),
                }
            })
            .map(|(index, l)| Candidate {
                index,
                position: l.position,
                colour: l.plain,
                radius: l.radius,
                affect_dynamic: l.affect_dynamic,
                dynamic_type: l.dyn_type,
                priority: l.priority,
            })
            .collect()
    }

    /// A Gob's illumination list at `at` with `radius`: its lights in the game's order, each with
    /// its distance over radius. Its parts take the first `VP_LIGHTS`.
    pub fn gob_lights(&self, at: Vec3, radius: f32) -> Vec<(&crate::scene::Light, f32)> {
        self.gob_lights_from(&self.light_candidates(), at, radius)
    }

    /// [`gob_lights`] reusing a frame's precomputed [`light_candidates`].
    pub fn gob_lights_from(&self, candidates: &[Candidate], at: Vec3, radius: f32) -> Vec<(&crate::scene::Light, f32)> {
        illumination(candidates, at, radius).into_iter().map(|(i, r)| (&self.lights[i], r)).collect()
    }

    pub fn static_part_lights(&self, far: f32) -> Vec<&crate::scene::Light> {
        self.static_part_lights_from(&self.light_candidates(), far)
    }

    /// [`static_part_lights`] reusing a frame's precomputed [`light_candidates`].
    pub fn static_part_lights_from(&self, candidates: &[Candidate], far: f32) -> Vec<&crate::scene::Light> {
        let Some(focus) = self.shadow_focus else { return Vec::new() };
        let at = self.instances[focus].base.w_axis.truncate();
        let mut list: Vec<(Key, usize)> = candidates
            .iter()
            .filter(|c| admitted(c, at, far) && c.radius != 0.0)
            .map(|c| (Key { priority: c.priority as i32, dynamic_type: c.dynamic_type as i32, ratio: ratio(c, at), black: false, order: c.index }, c.index))
            .collect();
        sort_keyed(&mut list, |e| &e.0);
        list.into_iter().filter(|(k, _)| k.dynamic_type == STATIC_DYNAMIC_TYPE as i32).take(VP_LIGHTS).map(|(_, i)| &self.lights[i]).collect()
    }

    /// The `lights:` lines `--info` prints for the player (and tsl-diff shows next to the game's).
    pub fn light_lines(&self) -> Vec<String> {
        let Some(focus) = self.shadow_focus else { return Vec::new() };
        let (at, radius) = self.gob_place(focus);
        let room = match self.current_light_room() {
            Some(i) => self.light_rooms.names[i].clone(),
            _ => "every room".to_string(),
        };
        let mut out = vec![format!(
            "lights: {} at {:.2},{:.2},{:.2} radius {:.3}, room {room}: {} candidates",
            self.instances[focus].placed.template,
            at.x,
            at.y,
            at.z,
            radius,
            self.light_candidates().len()
        )];
        for (k, (l, ratio)) in self.gob_lights(at, radius).into_iter().enumerate() {
            let c = l.plain;
            out.push(format!(
                "lights: {}{} at {:.2},{:.2},{:.2} colour {:.3},{:.3},{:.3} radius {} ratio {:.4} priority {} type {}{}{}",
                if k < VP_LIGHTS { "*" } else { " " },
                k,
                l.position.x,
                l.position.y,
                l.position.z,
                c.x,
                c.y,
                c.z,
                l.radius,
                ratio,
                l.priority,
                l.dyn_type,
                if l.ambient_only { " ambient" } else { "" },
                if l.shadow { " shadow" } else { "" }
            ));
        }
        // Lights the Gob stands inside that the current room doesn't collect (diagnostics).
        let collected: Vec<usize> = self.light_candidates().iter().map(|c| c.index).collect();
        let all: Vec<Candidate> = (0..self.lights.len())
            .filter(|i| !collected.contains(i))
            .map(|index| {
                let l = &self.lights[index];
                Candidate { index, position: l.position, colour: l.plain, radius: l.radius, affect_dynamic: l.affect_dynamic, dynamic_type: l.dyn_type, priority: l.priority }
            })
            .collect();
        for (i, ratio) in illumination(&all, at, radius) {
            let l = &self.lights[i];
            let owner = match self.static_room(l) {
                Some(room) => self.light_rooms.names[room].clone(),
                None => "a Gob".to_string(),
            };
            out.push(format!(
                "lights: not collected ({owner}): at {:.2},{:.2},{:.2} radius {} ratio {ratio:.4} priority {} type {}{}",
                l.position.x,
                l.position.y,
                l.position.z,
                l.radius,
                l.priority,
                l.dyn_type,
                if l.shadow { " shadow" } else { "" }
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(priority: i32, dynamic_type: i32, ratio: f32, order: usize) -> Key {
        Key { priority, dynamic_type, ratio, black: false, order }
    }

    #[test]
    fn the_comparator_orders_as() {
        use Ordering::*;
        // Priority first, lower first, whatever the distance.
        assert_eq!(compare(&key(1, 2, 0.9, 0), &key(3, 1, 0.1, 1)), Less);
        assert_eq!(compare(&key(4, 1, 0.1, 0), &key(2, 2, 0.9, 1)), Greater);
        // Dynamic type: 1 before 2 and 0, 2 before 0; 0 after anything above it.
        assert_eq!(compare(&key(5, 1, 0.9, 0), &key(5, 2, 0.1, 1)), Less);
        assert_eq!(compare(&key(5, 1, 0.9, 0), &key(5, 0, 0.1, 1)), Less);
        assert_eq!(compare(&key(5, 2, 0.9, 0), &key(5, 0, 0.1, 1)), Less);
        assert_eq!(compare(&key(5, 0, 0.1, 0), &key(5, 2, 0.9, 1)), Greater);
        assert_eq!(compare(&key(5, 3, 0.1, 0), &key(5, 1, 0.9, 1)), Greater);
        // the game's gap: a 2 against a 1 is ordered by distance.
        assert_eq!(compare(&key(5, 2, 0.1, 0), &key(5, 1, 0.9, 1)), Less);
        // Then distance over radius, then the address.
        assert_eq!(compare(&key(5, 2, 0.3, 0), &key(5, 2, 0.4, 1)), Less);
        assert_eq!(compare(&key(5, 2, 0.5, 0), &key(5, 2, 0.4, 1)), Greater);
        assert_eq!(compare(&key(5, 2, 0.5, 7), &key(5, 2, 0.5, 3)), Greater);
        assert_eq!(compare(&key(5, 2, 0.5, 3), &key(5, 2, 0.5, 7)), Less);
        // Black lights last, either way round.
        let black = Key { black: true, ..key(0, 1, 0.0, 0) };
        assert_eq!(compare(&black, &key(9, 0, 1.0, 1)), Greater);
        assert_eq!(compare(&key(9, 0, 1.0, 1), &black), Less);
    }

    fn cand(index: usize, position: Vec3, radius: f32, priority: u32) -> Candidate {
        Candidate { index, position, colour: Vec3::splat(0.5), radius, affect_dynamic: false, dynamic_type: 2, priority }
    }

    #[test]
    fn the_render_list_test_is_the_box_of_0x50bf70() {
        let at = Vec3::new(10.0, 20.0, 0.0);
        // |dx| - r < 2R: 12 - 5 = 7 < 2 x 4 = 8 in, 13 - 5 = 8 not.
        assert!(admitted(&cand(0, Vec3::new(22.0, 20.0, 50.0), 5.0, 1), at, 4.0));
        assert!(!admitted(&cand(0, Vec3::new(23.0, 20.0, 0.0), 5.0, 1), at, 4.0));
        assert!(!admitted(&cand(0, Vec3::new(10.0, 33.0, 0.0), 5.0, 1), at, 4.0));
        // No radius, neither word, or black: never.
        assert!(!admitted(&cand(0, at, 0.0, 1), at, 4.0));
        assert!(!admitted(&Candidate { dynamic_type: 0, ..cand(0, at, 5.0, 1) }, at, 4.0));
        assert!(admitted(&Candidate { dynamic_type: 0, affect_dynamic: true, ..cand(0, at, 5.0, 1) }, at, 4.0));
        assert!(!admitted(&Candidate { colour: Vec3::ZERO, ..cand(0, at, 5.0, 1) }, at, 4.0));
    }

    #[test]
    fn the_illumination_list_keeps_lights_the_gob_stands_inside_in_priority_order() {
        let at = Vec3::new(0.0, 0.0, 0.0);
        let list = [
            cand(0, Vec3::new(3.0, 4.0, 0.0), 6.0, 3),     // 5 / 6 inside, priority 3
            cand(1, Vec3::new(6.6, 0.0, 0.0), 6.5, 5),     // 6.6 / 6.5 outside: dropped
            cand(2, Vec3::new(1.0, 0.0, 0.0), 10.0, 5),    // 0.1, priority 5
            cand(3, Vec3::new(4000.0, 4500.0, 7000.0), 100000.0, 1), // the sun: priority 1
            cand(4, Vec3::new(0.0, 2.0, 0.0), 4.0, 3),     // 0.5, priority 3
            cand(5, Vec3::new(0.0, 0.0, 7.0), 6.5, 4),     // straight above: 0 / 6.5, inside
        ];
        let got: Vec<usize> = illumination(&list, at, 1.0).into_iter().map(|(i, _)| i).collect();
        assert_eq!(got, [3, 4, 0, 5, 2]);
        // The sun's height doesn't count: √(4000² + 4500²) = 6020.80 over 100000.
        let (_, r) = illumination(&list, at, 1.0)[0];
        assert!((r - 0.060_208_0).abs() < 1e-6, "{r}");
    }

    #[test]
    fn a_nan_ratio_goes_to_the_address() {
        let k = |ratio: f32, order: usize| Key { priority: 1, dynamic_type: 1, ratio, black: false, order };
        assert_eq!(compare(&k(f32::NAN, 2), &k(0.5, 1)), Ordering::Greater);
        assert_eq!(compare(&k(0.5, 2), &k(f32::NAN, 1)), Ordering::Greater);
        assert_eq!(compare(&k(f32::NAN, 1), &k(0.5, 2)), Ordering::Less);
        assert_eq!(compare(&k(0.25, 2), &k(0.5, 1)), Ordering::Less);
        assert_eq!(compare(&k(0.5, 1), &k(0.25, 2)), Ordering::Greater);
    }

    #[test]
    fn a_light_whose_radius_is_not_above_0_is_unlit() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        for radius in [f32::NAN, 0.0, -0.0, -2.0] {
            assert_eq!(ratio(&cand(0, Vec3::new(4.0, 6.0, 3.0), radius, 1), p), UNLIT, "{radius}");
        }
        assert_eq!(ratio(&cand(0, Vec3::new(4.0, 6.0, 3.0), 10.0, 1), p), 0.5);
    }

    #[test]
    fn the_ratio_is_flat_as_the_live_records_show() {
        let p = Vec3::new(-109.750_79, 29.859_047, 9.665_166);
        let high = cand(0, Vec3::new(-170.085_31, 25.368_62, 172.101), 100.0, 4);
        assert!((ratio(&high, p) - 0.605_013).abs() < 2e-6, "{}", ratio(&high, p));
        assert!(magnitude(high.position - p) / 100.0 > 1.7);
        let low = cand(1, Vec3::new(-105.431_11, 31.084_57, 13.0836), 6.5, 3);
        let got: Vec<usize> = illumination(&[high, low], p, 1.966_245_5).into_iter().map(|(i, _)| i).collect();
        assert_eq!(got, [1, 0]);
        // 101PER_8000: the player at (1.6368358, 23.98002, 9.052) keeps the radius-5 light at
        // (-1.2056007, 20.1829, 11.7561) (3D 1.09, flat 0.949) and the radius-3 one above it; the
        // two other radius-3 lights near it stay out (flat 1.116 and 1.016).
        let p = Vec3::new(1.636_835_8, 23.980_02, 9.052);
        let lights = [
            cand(0, Vec3::new(1.294_698_7, 23.4738, 11.0163), 3.0, 2),
            cand(1, Vec3::new(-1.205_600_7, 20.1829, 11.7561), 5.0, 3),
            cand(2, Vec3::new(2.855_798_7, 20.8615, 11.0069), 3.0, 2),
            cand(3, Vec3::new(-1.694_801_3, 24.200_68, 10.9955), 3.0, 2),
        ];
        let got: Vec<usize> = illumination(&lights, p, 1.966_245_5).into_iter().map(|(i, _)| i).collect();
        assert_eq!(got, [0, 1]);
        // The four lights' recorded (written by whichever Gob was set up last) all fit one
        // x, y, (1.3544067, 24.2511024), to the float's precision; no 3D point fits them.
        let last = Vec3::new(1.354_406_7, 24.251_102, 0.0);
        for (l, recorded) in lights.iter().zip([0.259_863_88f32, 0.961_330_6, 1.235_744_7, 1.016_541_6]) {
            assert!((ratio(l, last) - recorded).abs() < 3e-6, "{} vs {recorded}", ratio(l, last));
        }
    }

    #[test]
    fn the_record_fades_as_0x5090b0_steps_it() {
        let rec = |light, fade, fading| RecordLight { light, fade, fading };
        // A Gob set up for the first time: its lights enter at fade 0, fading or not.
        let mut r = Vec::new();
        step_record(&mut r, &[(7, true), (3, false)], 1.0 / 30.0);
        assert_eq!(r, [rec(7, 0.0, true), rec(3, 0.0, false)]);
        // The next frame the plain light is at 1, the fading one at dt x 3.
        step_record(&mut r, &[(7, true), (3, false)], 0.0334);
        assert_eq!(r[1], rec(3, 1.0, false));
        assert_eq!(r[0].fade, (0.0334f32 as f64 * 3.0) as f32);
        // Three frames later the fading one is capped at 1.
        for _ in 0..12 {
            step_record(&mut r, &[(7, true), (3, false)], 0.0334);
        }
        assert_eq!(r[0].fade, 1.0);
        // A light that drops out of the first three: the plain one leaves at once; the fading one
        // ramps down and keeps its slot (a third chosen light can't take it while three are held).
        let mut r = vec![rec(1, 1.0, true), rec(2, 1.0, false), rec(4, 1.0, true)];
        step_record(&mut r, &[(4, true), (5, true), (6, true)], 0.1);
        assert_eq!(r.iter().map(|x| x.light).collect::<Vec<_>>(), [1, 4, 5]);
        assert!((r[0].fade - 0.7).abs() < 1e-6 && r[1].fade == 1.0 && r[2].fade == 0.0);
        // Once its fade is not above 0 it leaves, and the next chosen light it lacks comes in.
        step_record(&mut r, &[(4, true), (5, true), (6, true)], 0.3);
        assert_eq!(r.iter().map(|x| x.light).collect::<Vec<_>>(), [4, 5, 6]);
        assert_eq!(r[2].fade, 0.0);
        // The append loop runs only when the record holds fewer than the temporary list
        // : two lights fading out
        // block both new ones while the list holds two, though the record has a third slot.
        let mut r = vec![rec(1, 1.0, true), rec(2, 1.0, true)];
        step_record(&mut r, &[(5, true), (6, true)], 0.1);
        assert_eq!(r.iter().map(|x| x.light).collect::<Vec<_>>(), [1, 2]);
        assert_eq!((r[0].fade, r[1].fade), ((1.0 - 0.1f32 as f64 * 3.0) as f32, (1.0 - 0.1f32 as f64 * 3.0) as f32));
        // With three in the list, the record's third slot takes the first one it lacks.
        let mut r = vec![rec(1, 1.0, true), rec(2, 1.0, true)];
        step_record(&mut r, &[(5, true), (6, true), (7, true)], 0.1);
        assert_eq!(r.iter().map(|x| x.light).collect::<Vec<_>>(), [1, 2, 5]);
        let mut r = vec![rec(0, 1.0, false), rec(1, 0.797_124, true)];
        step_record(&mut r, &[(0, false), (1, true)], 0.033);
        assert_eq!((r[0].fade, r[1].fade), (1.0, (0.797_124f32 as f64 + 0.033f32 as f64 * 3.0) as f32));
    }

    fn choice(shadow: u32, ambient_only: u32, radius: f32, dynamic_type: u32, ratio: f32, priority: i32) -> ChoiceLight {
        ChoiceLight { shadow, ambient_only, radius, dynamic_type, ratio, fade: 0.5, priority }
    }

    #[test]
    fn mode_two_picks_the_sun_light_of_the_lowest_priority() {
        let mut lights = vec![
            choice(1, 0, 100000.0, 1, 0.0, 3), // 0: the sun, priority 3
            choice(1, 1, 100000.0, 1, 0.0, 1), // 1: ambient only
            choice(0, 0, 100000.0, 1, 0.0, 1), // 2: no shadow word
            choice(1, 0, 10.0, 1, 0.0, 1),     // 3: small and dynamic
            choice(1, 0, 10.0, 0, 0.0, 2),     // 4: small, dynamic type 0: priority 2
            choice(1, 0, 1000.0, 2, 0.0, 2),   // 5: exactly 1000, priority 2 (after 4)
            choice(1, 0, f32::NAN, 1, 0.0, 6), // 6: a NaN radius passes, but 6 is not under 6
        ];
        let mut out = ChosenLights { sun: 77, ..Default::default() };
        choose_lights(2, &[0, 1, 2, 3, 4, 5, 6], &[], &mut lights, &mut out, CHOSEN_CAP, 0.1, CHOSEN_FADE_TIME);
        assert_eq!((out.chosen.clone(), out.sun), (vec![4], 4));
        choose_lights(2, &[5, 4], &[], &mut lights, &mut out, CHOSEN_CAP, 0.1, CHOSEN_FADE_TIME);
        assert_eq!((out.chosen.clone(), out.sun), (vec![5], 5));
        choose_lights(2, &[1, 2, 3, 6], &[], &mut lights, &mut out, CHOSEN_CAP, 0.1, CHOSEN_FADE_TIME);
        assert_eq!((out.chosen.clone(), out.sun), (vec![], 5), "nothing picked: stays");
        assert!(lights.iter().all(|l| l.fade == 0.5), "mode 2 fades nothing");
    }

    /// Modes 0 and 1: the shadow list's first lights within their radius up
    /// to the cap; mode 1 skips dynamic type 0 and stops at the first; a new light starts at 0 and
    /// fades in by dt / 0.3; a light no longer chosen fades out by 2 dt / 0.3 and keeps the slot.
    #[test]
    fn the_other_modes_choose_from_the_shadow_list_and_fade() {
        let dt = 0.1f32;
        let mut lights = vec![choice(1, 0, 5.0, 0, 1.5, 1), choice(1, 0, 5.0, 0, 0.5, 1), choice(1, 0, 5.0, 1, 1.0, 1), choice(1, 0, 5.0, 2, f32::NAN, 1)];
        let mut out = ChosenLights::default();
        // mode 0: 0 is outside its radius, 1 is taken (cap 1)
        choose_lights(0, &[], &[0, 1, 2], &mut lights, &mut out, CHOSEN_CAP, dt, CHOSEN_FADE_TIME);
        assert_eq!(out.chosen, [1]);
        let first = (dt as f64 / 0.3f32 as f64 + 0.0) as f32;
        assert_eq!(lights[1].fade.to_bits(), first.to_bits(), "a new light starts at 0");
        assert_eq!(out.previous, [1]);
        // mode 1 keeps its own list: 1 has dynamic type 0, 2 (ratio exactly 1) is taken
        choose_lights(1, &[], &[0, 1, 2, 3], &mut lights, &mut out, CHOSEN_CAP, dt, CHOSEN_FADE_TIME);
        assert_eq!((out.chosen.clone(), out.previous_dynamic.clone(), out.previous.clone()), (vec![2], vec![2], vec![1]));
        // mode 0 again, 1 now outside: it fades out and keeps its slot, nothing new comes in
        lights[1].ratio = 2.0;
        lights[1].fade = 1.0;
        choose_lights(0, &[], &[1, 2], &mut lights, &mut out, CHOSEN_CAP, dt, CHOSEN_FADE_TIME);
        assert_eq!(out.chosen, [1], "the fading light is put back at the front and the cap cuts 2");
        let down = (1.0f64 - (dt as f64 * 2.0) / 0.3f32 as f64) as f32;
        assert_eq!(lights[1].fade.to_bits(), ((dt as f64 / 0.3f32 as f64 + down as f64) as f32).to_bits(), "out by 2 dt / 0.3, then in by dt / 0.3");
        assert_eq!(lights[2].fade, 0.0, "2 was new this call: set to 0 before the cut");
        // once its fade is not above 0 it is gone and the next light comes in
        lights[1].fade = 0.1;
        choose_lights(0, &[], &[1, 2], &mut lights, &mut out, CHOSEN_CAP, dt, CHOSEN_FADE_TIME);
        assert_eq!((out.chosen.clone(), lights[1].fade), (vec![2], 0.0));
        // a NaN ratio is taken (`test ah, 0x41`), a cap of 2 keeps two
        let mut out = ChosenLights::default();
        choose_lights(0, &[], &[3, 0, 2], &mut lights, &mut out, 2, dt, CHOSEN_FADE_TIME);
        assert_eq!(out.chosen, [3, 2]);
        // fades never pass 1
        lights[3].fade = 0.99;
        choose_lights(0, &[], &[3, 2], &mut lights, &mut out, 2, dt, CHOSEN_FADE_TIME);
        assert_eq!(lights[3].fade, 1.0);
    }

    #[test]
    fn magnitude_rounds_the_sum_to_a_float() {
        // 16777217 is not a float: the sum rounds to 16777216 before the root.
        let v = Vec3::new(4096.0, 0.0, 1.0);
        assert_eq!(magnitude(v), 4096.0);
        assert_eq!(magnitude(Vec3::new(3.0, 4.0, 0.0)), 5.0);
    }

    #[test]
    fn spheres_merge_as_the_two_get_minimum_sphere() {
        // Part: a unit sphere at the origin and one of radius 1 at (4, 0, 0): radius 3 about (2, 0, 0).
        let s = merge_part(Sphere { centre: Vec3::ZERO, radius: 1.0 }, Sphere { centre: Vec3::new(4.0, 0.0, 0.0), radius: 1.0 });
        assert!((s.radius - 3.0).abs() < 1e-6 && (s.centre - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-6, "{s:?}");
        // A sphere inside another: the big one.
        let s = merge_part(Sphere { centre: Vec3::ZERO, radius: 5.0 }, Sphere { centre: Vec3::new(1.0, 0.0, 0.0), radius: 1.0 });
        assert_eq!(s, Sphere { centre: Vec3::ZERO, radius: 5.0 });
        // A point (radius 0) joining a point: the midpoint, half the distance.
        let s = merge_part(Sphere { centre: Vec3::ZERO, radius: 0.0 }, Sphere { centre: Vec3::new(0.0, 2.0, 0.0), radius: 0.0 });
        assert!((s.radius - 1.0).abs() < 1e-6 && (s.centre - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-6, "{s:?}");
        // Mesh: a mesh at least as big replaces the sphere outright.
        let mesh = Sphere { centre: Vec3::new(9.0, 0.0, 0.0), radius: 2.0 };
        assert_eq!(merge_mesh(Sphere { centre: Vec3::ZERO, radius: 2.0 }, mesh), mesh);
        // A smaller mesh outside: radius (d + 3r - r_mesh) / 2 = (6 + 9 - 1) / 2 = 7, centre moved by
        // (d - r + r_mesh) / 2 = 2 toward it.
        let s = merge_mesh(Sphere { centre: Vec3::ZERO, radius: 3.0 }, Sphere { centre: Vec3::new(6.0, 0.0, 0.0), radius: 1.0 });
        assert!((s.radius - 7.0).abs() < 1e-6 && (s.centre - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-6, "{s:?}");
    }

    #[test]
    fn gob_lights_are_filed_by_their_room_boxes() {
        let boxes = [RoomBox { min: [0.0, 0.0], max: [10.0, 10.0] }, RoomBox { min: [10.0, 0.0], max: [20.0, 10.0] }];
        assert_eq!(filed_rooms(&boxes, 5.0, 5.0), [0]);
        // min <= p <= max (test ah, 0x41; jp lets min == p pass; : test ah, 1
        // jne skips only max < p): x = 10 is on both boxes' edges, so both rooms take it.
        assert_eq!(filed_rooms(&boxes, 10.0, 5.0), [0, 1]);
        // The minimum edge alone: y = 0 is inside, a hair below is not.
        let one = [boxes[1]];
        assert!(one[0].holds(10.0, 0.0) && one[0].holds(20.0, 10.0));
        assert!(!one[0].holds(10.0, -0.001) && !one[0].holds(20.001, 5.0));
        // A NaN coordinate sets C0, C2 and C3 (parity even): skipped, then every room by the fallback.
        assert!(!one[0].holds(f32::NAN, 5.0));
        // Outside every box (the sun): every room.
        assert_eq!(filed_rooms(&boxes, 4000.0, 4500.0), [0, 1]);
    }

    #[test]
    fn the_collected_rooms_are_the_current_one_and_what_it_sees() {
        let rooms: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        // "a" sees "b"; "c" sees "A" (case-insensitive) and an unknown room.
        let vis = visibility(&rooms, &[("a".into(), vec!["b".into()]), ("c".into(), vec!["A".into(), "zz".into()])]);
        assert_eq!(vis[0], [1, 2]);
        assert_eq!(vis[1], [0]);
        assert_eq!(vis[2], [0]);
        assert_eq!(collected_rooms(&vis, Some(1), 4), [true, true, false, false]);
        assert_eq!(collected_rooms(&vis, Some(3), 4), [false, false, false, true]);
        assert_eq!(collected_rooms(&vis, None, 4), [true; 4]);
    }

    #[test]
    fn zero_alloc_filed_room_and_illumination_match_reference() {
        let boxes = [
            RoomBox { min: [0.0, 0.0], max: [10.0, 10.0] },
            RoomBox { min: [10.0, 0.0], max: [20.0, 10.0] },
            RoomBox { min: [20.0, 0.0], max: [30.0, 10.0] },
        ];
        let masks = [
            [false, false, false],
            [true, false, false],
            [false, true, false],
            [false, false, true],
            [true, false, true],
        ];
        let pts = [
            (5.0, 5.0),
            (10.0, 5.0),
            (25.0, 5.0),
            (-50.0, 5.0),
            (f32::NAN, 5.0),
        ];
        for on in masks {
            for (x, y) in pts {
                let expected = filed_rooms(&boxes, x, y).iter().any(|&r| on[r]);
                assert_eq!(any_filed_room_on(&boxes, &on, x, y), expected, "on={on:?} pt=({x},{y})");
            }
        }
        let candidates = vec![
            Candidate { index: 0, position: Vec3::new(1.0, 0.0, 0.0), colour: Vec3::ONE, radius: 10.0, affect_dynamic: true, dynamic_type: 1, priority: 2 },
            Candidate { index: 1, position: Vec3::new(3.0, 0.0, 0.0), colour: Vec3::ONE, radius: 10.0, affect_dynamic: true, dynamic_type: 1, priority: 1 },
            Candidate { index: 2, position: Vec3::new(0.5, 0.0, 0.0), colour: Vec3::ZERO, radius: 10.0, affect_dynamic: true, dynamic_type: 1, priority: 0 },
            Candidate { index: 3, position: Vec3::new(2.0, 0.0, 0.0), colour: Vec3::ONE, radius: 10.0, affect_dynamic: true, dynamic_type: 2, priority: 1 },
        ];
        let at = Vec3::ZERO;
        let expected = illumination(&candidates, at, 1.0);
        let mut scratch = Vec::new();
        illumination_into(&candidates, at, 1.0, &mut scratch);
        let got: Vec<(usize, f32)> = scratch.iter().map(|&(_, i, r)| (i, r)).collect();
        assert_eq!(got, expected);
    }
}
