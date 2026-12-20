//! The game's scene state at a capture's frame, put into a redemption scene (redemption --state
//! X.json; tsl-diff passes a capture's sidecar when it has the state). The DLL's clientlog writes
//! it: every client
//! creature with its server id and tag, the position and orientation its body Gob is drawn with and
//! the channels its body and head Gobs play; every client placeable with its channels; every room
//! Gob's animloop channels.
//!
//! What it does to the scene, as the game holds it:
//! - **Creatures** are found by their server id (the client's id without the top bit, as
//! CServerExoAppInternal::ClientToServerObjectId maps it; tsl-world gives the save's
//! objects the game's ids), else by a tag no other unmatched creature has. A match is moved to its
//! body Gob's position and turned to its Gob orientation's yaw (Gob, the
//! quaternion CSWCAnimBase::SetOrientation makes with YawPitchRoll of Yaw of the facing), and
//! its body and head play the channels the game's Gobs play, at their times, speeds and weights:
//! the newest base channel over the one it is still blending from (Gob::Animate blends
//! `node = (1 - w) node + w key`), the first overlay (flag 8) over both. Creatures the game has
//! and the view hasn't (spawned since the save), and the other way round, are reported, never
//! guessed.
//! - **Rooms** (matched by model name) get the clock their animloops run on: LoadArea plays
//! animloop1..3 at once with speed 1 (PlayAnimation(name, 1.0, 8, 0.0)), so their times are one
//! clock T wrapped by each length; T is solved from the recorded times and the room instance's
//! clock set to it.
//! - **Placeables** (by id, else a unique tag) play their channels at their times.
//!
//! Not set: particles (their emitters draw from rand and their own state), dangly meshes and the
//! wind, doors.

use glam::Vec3;

use crate::anim;
use crate::area::ObjectKind;
use crate::diff::Json;
use crate::gob_material::GobMaterial;
use crate::scene::{Overlay, Scene};

/// The `scene_version` this reader knows.
pub const SCENE_VERSION: u32 = 1;
/// The longest room clock searched (seconds since the area loaded).
const MAX_CLOCK: f32 = 4.0 * 3600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub name: String,
    pub time: f32,
    pub length: f32,
    pub speed: f32,
    pub flags: u32,
    pub weight: f32,
    pub transition: f32,
}

impl Channel {
    pub fn overlay(&self) -> bool {
        self.flags & 8 != 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gob {
    pub position: [f32; 3],
    /// w, x, y, z.
    pub orientation: [f32; 4],
    pub channels: Vec<Channel>,
    /// The Gob's head turn, when the sidecar recorded one.
    pub look: Option<Look>,
    pub material: Option<GobMaterial>,
}

/// A Gob's LookAtAnimation as the runtime read it (clientlog/scene_live.rs).
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// +4 and : going (or gone) back to rest, and the return set up.
    pub deactivated: bool,
    pub returned: bool,
    /// The bone's own orientation: the turn as drawn.
    pub bone: [f32; 4],
    /// Key B (x y z w), the arcs, the distance.
    pub key_b: [f32; 4],
    pub arcs: [f32; 2],
    pub distance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Creature {
    pub id: u32,
    pub server_id: u32,
    pub tag: Option<String>,
    pub player: bool,
    pub position: [f32; 3],
    /// The facing as tsl-render turns models (radians), from the client's.
    pub facing: f32,
    pub anim: u16,
    pub look_at: u32,
    pub body: Option<Gob>,
    pub head: Option<Gob>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placeable {
    pub id: u32,
    pub server_id: u32,
    pub tag: Option<String>,
    pub position: [f32; 3],
    pub body: Option<Gob>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub index: u32,
    pub name: String,
    pub gob: Option<Gob>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub module: String,
    pub ms: u64,
    pub creatures: Vec<Creature>,
    pub placeables: Vec<Placeable>,
    pub rooms: Vec<Room>,
}

fn id_of(j: Option<&Json>) -> Option<u32> {
    let text = j?.str()?;
    u32::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

fn f32_of(j: Option<&Json>) -> Option<f32> {
    j?.f64().map(|v| v as f32)
}

fn floats<const N: usize>(j: Option<&Json>) -> Option<[f32; N]> {
    match j? {
        Json::Arr(a) if a.len() == N => {
            let mut out = [0.0; N];
            for (o, v) in out.iter_mut().zip(a) {
                *o = v.f64()? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

fn list(j: Option<&Json>) -> &[Json] {
    match j {
        Some(Json::Arr(a)) => a,
        _ => &[],
    }
}

fn tag_of(j: Option<&Json>) -> Option<String> {
    j.and_then(Json::str).map(str::to_string)
}

fn gob(j: Option<&Json>) -> Result<Option<Gob>, String> {
    let Some(g) = j.filter(|g| !matches!(g, Json::Null)) else { return Ok(None) };
    let mut channels = Vec::new();
    for c in list(g.get("channels")) {
        let name = c.get("name").and_then(Json::str).ok_or("a channel without a name")?.to_string();
        // A NaN the runtime wrote as null: no time to pose by.
        let Some(time) = f32_of(c.get("time")) else { continue };
        channels.push(Channel {
            name,
            time,
            length: f32_of(c.get("length")).unwrap_or(0.0),
            speed: f32_of(c.get("speed")).unwrap_or(1.0),
            flags: c.get("flags").and_then(Json::f64).unwrap_or(0.0) as u32,
            weight: f32_of(c.get("weight")).unwrap_or(1.0),
            transition: f32_of(c.get("transition")).unwrap_or(0.0),
        });
    }
    let look = g.get("look").filter(|l| !matches!(l, Json::Null)).and_then(|l| {
        Some(Look {
            deactivated: matches!(l.get("deactivated"), Some(Json::Bool(true))),
            returned: matches!(l.get("returned"), Some(Json::Bool(true))),
            bone: floats(l.get("bone"))?,
            key_b: floats(l.get("key_b"))?,
            arcs: floats(l.get("arcs"))?,
            distance: f32_of(l.get("distance"))?,
        })
    });
    let material = g.get("material").filter(|m| !matches!(m, Json::Null)).and_then(|m| {
        Some(GobMaterial {
            shift: m.get("shift").and_then(Json::f64)? as u16,
            illuminate: m.get("illuminate").and_then(Json::f64)? as u16,
            colour: floats(m.get("colour"))?,
            alpha: f32_of(m.get("alpha"))?,
            fade: f32_of(m.get("fade"))?,
            illumination: floats(m.get("illumination"))?,
        })
    });
    Ok(Some(Gob {
        position: floats(g.get("position")).ok_or("a Gob without a position")?,
        orientation: floats(g.get("orientation")).ok_or("a Gob without an orientation")?,
        channels,
        look,
        material,
    }))
}

impl State {
    /// The state in a sidecar, None when it has none (a sidecar from before the state).
    pub fn parse(text: &str) -> Result<Option<State>, String> {
        let j = Json::parse(text)?;
        let Some(version) = j.get("scene_version").and_then(Json::f64) else { return Ok(None) };
        if version as u32 != SCENE_VERSION {
            return Err(format!("state: scene_version {version} (this redemption reads {SCENE_VERSION})"));
        }
        let mut creatures = Vec::new();
        for c in list(j.get("creatures")) {
            let id = id_of(c.get("id")).ok_or("state: a creature without an id")?;
            creatures.push(Creature {
                id,
                server_id: id_of(c.get("server_id")).unwrap_or(id & 0x7fff_ffff),
                tag: tag_of(c.get("tag")),
                player: matches!(c.get("player"), Some(Json::Bool(true))),
                position: floats(c.get("position")).ok_or("state: a creature without a position")?,
                facing: f32_of(c.get("facing")).unwrap_or(0.0),
                anim: c.get("anim").and_then(Json::f64).unwrap_or(0.0) as u16,
                look_at: id_of(c.get("look_at")).unwrap_or(0x7f00_0000),
                body: gob(c.get("body"))?,
                head: gob(c.get("head"))?,
            });
        }
        let mut placeables = Vec::new();
        for p in list(j.get("placeables")) {
            let id = id_of(p.get("id")).ok_or("state: a placeable without an id")?;
            placeables.push(Placeable {
                id,
                server_id: id_of(p.get("server_id")).unwrap_or(id & 0x7fff_ffff),
                tag: tag_of(p.get("tag")),
                position: floats(p.get("position")).unwrap_or([0.0; 3]),
                body: gob(p.get("body"))?,
            });
        }
        let mut rooms = Vec::new();
        for r in list(j.get("rooms")) {
            rooms.push(Room {
                index: r.get("index").and_then(Json::f64).unwrap_or(0.0) as u32,
                name: r.get("name").and_then(Json::str).unwrap_or_default().to_string(),
                gob: gob(r.get("gob"))?,
            });
        }
        Ok(Some(State {
            module: j.get("module").and_then(Json::str).unwrap_or_default().to_string(),
            ms: j.get("ms").and_then(Json::f64).unwrap_or(0.0) as u64,
            creatures,
            placeables,
            rooms,
        }))
    }
}

/// The yaw a Gob orientation (w, x, y, z) is drawn with, as tsl-render turns models (radians
/// about +Z, models facing +Y): Yaw of Quaternion::ydir, in radians. The
/// game makes creature orientations as YawPitchRoll(Yaw(facing)), so this is the whole turn.
pub fn gob_yaw(q: [f32; 4]) -> f32 {
    tsl_world::object::yaw(tsl_world::object::ydir(q)).to_radians()
}

/// Whether a Gob orientation turns about more than +Z (a lean or a tilt this reader drops).
pub fn tilted(q: [f32; 4]) -> bool {
    let [_, x, y, _] = q;
    x.abs() > 1e-3 || y.abs() > 1e-3
}

/// The clock T (seconds) whose wrap by each channel's length gives its time, and the worst
/// mismatch: the channels all started at T = 0 and ran at speed 1 (LoadArea's animloops). The
/// longest channel's time plus whole lengths of it are tried up to MAX_CLOCK.
pub fn solve_clock(channels: &[(f32, f32)]) -> (f32, f32) {
    let usable: Vec<(f32, f32)> = channels.iter().copied().filter(|&(t, l)| l > 0.0 && t.is_finite()).collect();
    let Some(&(t0, l0)) = usable.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else { return (0.0, 0.0) };
    let miss = |t: f32| -> f32 {
        usable
            .iter()
            .map(|&(ti, li)| {
                let d = (t.rem_euclid(li) - ti).abs();
                d.min(li - d)
            })
            .fold(0.0, f32::max)
    };
    let (mut best, mut best_miss) = (t0, miss(t0));
    let mut k = 1.0f32;
    while best_miss > 1e-3 && t0 + k * l0 <= MAX_CLOCK {
        let t = t0 + k * l0;
        let m = miss(t);
        if m < best_miss {
            (best, best_miss) = (t, m);
        }
        k += 1.0;
    }
    (best, best_miss)
}

/// A scene object as the matcher sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub instance: usize,
    pub id: Option<u32>,
    pub tag: Option<String>,
}

/// How a recorded object found its instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    /// The ids agree (and the tags, where both are known).
    Id,
    /// No instance has its id; one unmatched instance has its tag.
    Tag,
}

/// Pairs recorded objects (server id, tag) with candidates: by id first (refused when both tags
/// are known and differ), then by a tag exactly one unmatched candidate has. Returns, for each
/// recorded object, its candidate's index and how, and the candidates left over.
pub fn pair(recorded: &[(u32, Option<String>)], candidates: &[Candidate]) -> (Vec<Option<(usize, Found)>>, Vec<usize>) {
    let same_tag = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    };
    let mut taken = vec![false; candidates.len()];
    let mut out: Vec<Option<(usize, Found)>> = vec![None; recorded.len()];
    for (r, (id, tag)) in recorded.iter().enumerate() {
        if let Some(c) = candidates.iter().position(|c| c.id == Some(*id)) {
            let conflict = tag.is_some() && candidates[c].tag.is_some() && !same_tag(tag, &candidates[c].tag);
            if !conflict && !taken[c] {
                taken[c] = true;
                out[r] = Some((c, Found::Id));
            }
        }
    }
    for (r, (_, tag)) in recorded.iter().enumerate() {
        if out[r].is_some() || tag.is_none() {
            continue;
        }
        let with: Vec<usize> = (0..candidates.len()).filter(|&c| !taken[c] && same_tag(tag, &candidates[c].tag)).collect();
        let others = recorded.iter().enumerate().filter(|&(o, (_, t))| o != r && out[o].is_none() && same_tag(t, tag)).count();
        if let [c] = with[..]
            && others == 0
        {
            taken[c] = true;
            out[r] = Some((c, Found::Tag));
        }
    }
    let left = (0..candidates.len()).filter(|&c| !taken[c]).collect();
    (out, left)
}

/// A tsl-world object's tag in the area's simulation (its placeables, doors and creatures; the
/// save's player and party members aren't there, and creatures fall back on the tag redemption keeps
/// as their template).
pub fn area_tag(area: &crate::area::Area, id: u32) -> Option<String> {
    use tsl_sim::Thing;
    let tag = match area.sim.as_ref()?.get(tsl_world::ObjectId(id))? {
        Thing::Creature(c) => &c.data.object.tag,
        Thing::Placeable(p) => &p.object.tag,
        Thing::Door(d) => &d.object.tag,
        _ => return None,
    };
    Some(String::from_utf8_lossy(tag).into_owned())
}

/// What --state did, line by line (redemption prints them with a "state: " prefix).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub lines: Vec<String>,
    pub creatures_placed: usize,
    pub creatures_game_only: usize,
    pub creatures_view_only: usize,
    pub rooms_clocked: usize,
    pub placeables_posed: usize,
    /// Creatures whose head turn was drawn (as recorded, or settled toward the target).
    pub heads_turned: usize,
    /// Creature Gobs given a recorded colour shift, alpha or illumination other than Gob::Gob's.
    pub gobs_shifted: usize,
}

/// Plays a Gob's channels on an instance: the base channel at its time over the one it blends
/// from, the first overlay over both. Returns what it couldn't play.
fn pose(scene: &mut Scene, instance: usize, channels: &[Channel]) -> Vec<String> {
    let mut missing = Vec::new();
    let Some(inst) = scene.instances.get(instance) else { return missing };
    let chain = inst.chain.clone();
    let known = |c: &&Channel| anim::find_animation(&chain, &c.name).is_some();
    let bases: Vec<&Channel> = channels.iter().filter(|c| !c.overlay()).collect();
    // The head turn's channel is no model's
    // animation: head_turn.rs draws it from `look_at`.
    for c in channels.iter().filter(|c| c.name != "LookAtAnimation" && anim::find_animation(&chain, &c.name).is_none()) {
        missing.push(c.name.clone());
    }
    let bases: Vec<&Channel> = bases.into_iter().filter(known).collect();
    let overlay = channels.iter().filter(|c| c.overlay()).find(known);
    let time = scene.time;
    let set = |scene: &mut Scene, c: &Channel, weight: f32| {
        let inst = &mut scene.instances[instance];
        let name = anim::find_animation(&inst.chain, &c.name).map(|a| a.name.clone()).unwrap_or_else(|| c.name.clone());
        inst.animations = vec![name];
        inst.clock = c.time;
        inst.rate = c.speed;
        inst.once = c.flags & 1 != 0;
        inst.then = None;
        inst.started = time;
        inst.transition = c.transition;
        inst.weight = weight;
    };
    if let Some(newest) = bases.first() {
        scene.instances[instance].pose = None;
        scene.instances[instance].overlay = None;
        // The older channel's pose first, at full weight from rest, kept as the pose the last
        // frame left; then the newest at its weight, which apply's one closing Scene::update
        // blends over it once (with nothing older to blend from, the newest alone at full
        // weight). The older pose is made on this instance alone: a whole-scene update here
        // would blend every earlier creature's newest channel over its pose once more.
        let mut weight = 1.0;
        if newest.weight < 1.0
            && let Some(older) = bases.get(1)
        {
            let inst = &mut scene.instances[instance];
            let mut pose = inst.rest.clone();
            if let Some((k, animation)) = anim::find_animation_indexed(&inst.chain, &older.name) {
                let scale = inst.chain_scales.get(k).copied().unwrap_or(1.0);
                pose.animate_at(&inst.rest, &inst.model, animation, crate::scene::channel_time(older.time, animation.length, older.flags & 1 != 0), scale);
            }
            inst.pose = Some(pose);
            weight = newest.weight.clamp(0.0, 1.0);
        }
        set(scene, newest, weight);
    }
    if let Some(o) = overlay {
        let inst = &mut scene.instances[instance];
        let length = anim::find_animation(&inst.chain, &o.name).map_or(o.length, |a| a.length);
        let name = anim::find_animation(&inst.chain, &o.name).map(|a| a.name.clone()).unwrap_or_else(|| o.name.clone());
        inst.overlay = Some(Overlay { name, clock: o.time, rate: o.speed, flags: o.flags, weight: o.weight.clamp(0.0, 1.0), transition: o.transition, length });
    }
    missing
}

/// Gives an instance the recorded Gob fields: DynamicPartCalculateMaterial's for its parts and
/// for the Gob sort. True when they differ from Gob::Gob's (what the report counts).
fn set_material(scene: &mut Scene, instance: usize, m: GobMaterial) -> bool {
    let Some(inst) = scene.instances.get_mut(instance) else { return false };
    inst.gob.material = m;
    inst.gob.alpha = m.alpha;
    m != GobMaterial::NEW
}

/// Every instance attached to `instance`, directly or through another (its head, the items in
/// its hands and what hangs on those).
fn attached_to(scene: &Scene, instance: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut frontier = vec![instance];
    while let Some(parent) = frontier.pop() {
        for (i, inst) in scene.instances.iter().enumerate() {
            if inst.attach.is_some_and(|(p, _)| p == parent) && i != instance && !out.contains(&i) {
                out.push(i);
                frontier.push(i);
            }
        }
    }
    out
}

fn material_text(m: &GobMaterial) -> String {
    format!(
        "colour shift {} ({:.3},{:.3},{:.3}) alpha {:.3}, illumination {} ({:.3},{:.3},{:.3}), fade {:.3}",
        if m.shift != 0 { "on" } else { "off" },
        m.colour[0],
        m.colour[1],
        m.colour[2],
        m.alpha,
        if m.illuminate != 0 { "on" } else { "off" },
        m.illumination[0],
        m.illumination[1],
        m.illumination[2],
        m.fade
    )
}

/// Poses the scene at its own time again (dt 0: the clocks and weights stay as set).
fn pose_now(scene: &mut Scene) {
    let t = scene.time;
    scene.update(t);
}

fn tag_text(tag: &Option<String>) -> &str {
    match tag.as_deref() {
        None => "(no tag)",
        Some("") => "(empty tag)",
        Some(t) => t,
    }
}

/// Puts the state into the scene. `tag_of` gives a scene object's tag by its tsl-world id.
pub fn apply(scene: &mut Scene, state: &State, tag_of: &dyn Fn(u32) -> Option<String>) -> Report {
    let mut report = Report::default();
    let body_of = |scene: &Scene, kind: ObjectKind| -> Vec<Candidate> {
        (0..scene.instances.len())
            .filter(|&i| scene.instances[i].attach.is_none() && scene.instances[i].placed.kind == kind && scene.instances[i].chunk_of.is_none())
            .map(|i| {
                let id = scene.instances[i].placed.object.map(|o| o.0);
                let tag = id.and_then(tag_of).or_else(|| (kind == ObjectKind::Creature).then(|| scene.instances[i].placed.template.clone()));
                Candidate { instance: i, id, tag }
            })
            .collect()
    };
    // Creatures.
    let candidates = body_of(scene, ObjectKind::Creature);
    let recorded: Vec<(u32, Option<String>)> = state.creatures.iter().map(|c| (c.server_id, c.tag.clone())).collect();
    let (pairs, left) = pair(&recorded, &candidates);
    // Each recorded creature's instance and report line, for the head turns below.
    let mut placed: Vec<(usize, usize, usize)> = Vec::new();
    for (index, (c, found)) in state.creatures.iter().zip(&pairs).enumerate() {
        let Some((k, how)) = found else {
            report.creatures_game_only += 1;
            report.lines.push(format!(
                "creature {:#x} {} at {:.2},{:.2},{:.2}: in the game, not in the view (spawned or loaded since the save?)",
                c.server_id,
                tag_text(&c.tag),
                c.position[0],
                c.position[1],
                c.position[2]
            ));
            continue;
        };
        let instance = candidates[*k].instance;
        let (position, facing, tilt) = match &c.body {
            Some(g) => (Vec3::from(g.position), gob_yaw(g.orientation), tilted(g.orientation)),
            None => (Vec3::from(c.position), c.facing, false),
        };
        let before = Vec3::from(scene.instances[instance].placed.position);
        scene.set_transform(instance, position, facing);
        let mut line = format!(
            "creature {:#x} {} ({}): moved {:.2} m to {:.2},{:.2},{:.2} facing {:.1} deg",
            c.server_id,
            tag_text(&c.tag),
            match how {
                Found::Id => "by id",
                Found::Tag => "by tag",
            },
            before.distance(position),
            position.x,
            position.y,
            position.z,
            facing.to_degrees()
        );
        if tilt {
            line.push_str("; its Gob is tilted, only the yaw is drawn");
        }
        if let Some(g) = &c.body {
            let shown: Vec<String> = g.channels.iter().map(|ch| format!("{} {:.3}/{:.3} s x{} w{:.2}{}", ch.name, ch.time, ch.length, ch.speed, ch.weight, if ch.overlay() { " overlay" } else { "" })).collect();
            line.push_str(&format!("; body {}", shown.join(", ")));
            let missing = pose(scene, instance, &g.channels);
            if !missing.is_empty() {
                line.push_str(&format!(" (not in the model: {})", missing.join(", ")));
            }
        }
        if let Some(head) = scene.head_of(instance) {
            let channels = match &c.head {
                Some(h) => h.channels.clone(),
                // No head Gob read: the head plays the body's (CSWCAnimBaseTW::SetAnimationInternal
                // plays the same name on each sub-model, else "default").
                None => c.body.as_ref().map(|g| g.channels.clone()).unwrap_or_default(),
            };
            let missing = pose(scene, head, &channels);
            if c.head.is_some() && !missing.is_empty() {
                line.push_str(&format!("; head lacks {}", missing.join(", ")));
            }
        }
        // The body's and the head's colour shift, alpha and illumination (gob_material.rs). The
        // body's goes first to everything attached to it (SetColorShifting and SetIllumination
        // pass themselves on with "propagatecolorshift" / "propagateillumination" to the attached
        // Gobs: PropagateColorShifting, PropagateIllumination ), the wielded
        // items among them; the head then takes its own recorded values.
        if let Some(m) = c.body.as_ref().and_then(|g| g.material) {
            for i in attached_to(scene, instance) {
                set_material(scene, i, m);
            }
        }
        for (gob, inst) in [(c.body.as_ref(), Some(instance)), (c.head.as_ref(), scene.head_of(instance))] {
            if let (Some(m), Some(i)) = (gob.and_then(|g| g.material), inst) {
                let what = if Some(i) == Some(instance) { "body" } else { "head" };
                if set_material(scene, i, m) {
                    report.gobs_shifted += 1;
                    line.push_str(&format!("; {what} {}", material_text(&m)));
                }
            }
        }
        report.creatures_placed += 1;
        placed.push((index, instance, report.lines.len()));
        report.lines.push(line);
    }
    for k in left {
        let i = candidates[k].instance;
        let p = scene.instances[i].placed.position;
        report.creatures_view_only += 1;
        report.lines.push(format!(
            "creature {} {} at {:.2},{:.2},{:.2}: in the view, not in the game (left where the save has it)",
            candidates[k].id.map_or("(no id)".to_string(), |id| format!("{id:#x}")),
            tag_text(&candidates[k].tag),
            p[0],
            p[1],
            p[2]
        ));
    }
    // Placeables.
    let candidates = body_of(scene, ObjectKind::Placeable);
    let recorded: Vec<(u32, Option<String>)> = state.placeables.iter().map(|p| (p.server_id, p.tag.clone())).collect();
    let (pairs, _) = pair(&recorded, &candidates);
    let placeable_of: Vec<(u32, usize)> = state.placeables.iter().zip(&pairs).filter_map(|(p, f)| f.map(|(k, _)| (p.server_id, candidates[k].instance))).collect();
    let mut unmatched = 0;
    for (p, found) in state.placeables.iter().zip(&pairs) {
        let (Some((k, _)), Some(g)) = (found, &p.body) else {
            unmatched += usize::from(found.is_none());
            continue;
        };
        if let Some(m) = g.material
            && set_material(scene, candidates[*k].instance, m)
        {
            report.lines.push(format!("placeable {:#x} {}: {}", p.server_id, tag_text(&p.tag), material_text(&m)));
        }
        if g.channels.is_empty() {
            continue;
        }
        let missing = pose(scene, candidates[*k].instance, &g.channels);
        report.placeables_posed += 1;
        if !missing.is_empty() {
            report.lines.push(format!("placeable {:#x} {}: not in the model: {}", p.server_id, tag_text(&p.tag), missing.join(", ")));
        }
    }
    if unmatched > 0 {
        report.lines.push(format!("{unmatched} of the game's {} placeables have no placeable in the view", state.placeables.len()));
    }
    // Head turns: what each creature looks at, by the target's server id.
    let creature_of: Vec<(u32, usize)> = placed.iter().map(|&(index, instance, _)| (state.creatures[index].server_id, instance)).collect();
    for &(index, instance, line) in &placed {
        let c = &state.creatures[index];
        if c.look_at == crate::head_turn::NO_TARGET {
            continue;
        }
        let target_id = c.look_at & 0x7fff_ffff;
        let target = creature_of.iter().chain(&placeable_of).find(|(id, _)| *id == target_id).map(|&(_, i)| i);
        let note = match target {
            None => format!("; its head turns to {:#x} (not drawn: that object isn't in the view)", c.look_at),
            Some(target) => {
                let head = scene.head_of(instance);
                let looks: Vec<(usize, Option<&Look>)> = [(Some(instance), c.body.as_ref()), (head, c.head.as_ref())]
                    .into_iter()
                    .filter_map(|(i, g)| Some((i?, g.and_then(|g| g.look.as_ref()))))
                    .collect();
                let distance = looks.iter().find_map(|(_, l)| l.map(|l| l.distance)).unwrap_or(if c.player { crate::head_turn::SELECTION_DISTANCE } else { crate::head_turn::FOLLOW_DISTANCE });
                let recorded: Vec<(usize, Option<glam::Quat>)> = looks.iter().map(|&(i, l)| (i, l.map(|l| crate::head_turn::to_quat(l.bone)))).collect();
                let returning: Vec<usize> = looks.iter().filter(|(_, l)| l.is_some_and(|l| l.deactivated)).map(|&(i, _)| i).collect();
                // A recorded Gob without the "LookAtAnimation" channel had no turn (Animate drops
                // the channel with the LookAtAnimation): the game put none on it (no bone in the
                // model it drew) or it had ended.
                let unturned: Vec<usize> = [(Some(instance), c.body.as_ref()), (head, c.head.as_ref())]
                    .into_iter()
                    .filter_map(|(i, g)| Some((i?, g?)))
                    .filter(|(_, g)| g.look.is_none() && !g.channels.iter().any(|ch| ch.name == "LookAtAnimation"))
                    .map(|(i, _)| i)
                    .collect();
                if scene.look_at_as_captured(instance, target, distance, &recorded, &returning) {
                    scene.head_turns.turns.retain(|t| !unturned.contains(&t.instance));
                    report.heads_turned += 1;
                    let how = if recorded.iter().any(|(_, q)| q.is_some()) { "as recorded" } else { "settled toward it (the sidecar has no recorded turn)" };
                    let skipped = if unturned.is_empty() { String::new() } else { format!("; {} of its Gobs had no LookAtAnimation channel and stay unturned", unturned.len()) };
                    format!("; its head turns to {:#x} ({how}, within {distance} m{skipped})", c.look_at)
                } else {
                    format!("; its head turns to {:#x} (not drawn: no head tracking for its appearance, or no bone)", c.look_at)
                }
            }
        };
        report.lines[line].push_str(&note);
    }
    // Rooms.
    for room in &state.rooms {
        let Some(g) = &room.gob else {
            // SpawnRoom made no Gob, so LoadArea played nothing on it; redemption still animates the
            // animloops of every room that has them (the room Gobs are the next wave's subject).
            if let Some(i) = (0..scene.instances.len()).find(|&i| scene.instances[i].placed.kind == ObjectKind::Room && scene.instances[i].placed.model.eq_ignore_ascii_case(&room.name))
                && !scene.instances[i].animations.is_empty()
            {
                report.lines.push(format!("room {}: no Gob in the game (nothing plays on it), but redemption plays {} (left as it is)", room.name, scene.instances[i].animations.join("+")));
            }
            continue;
        };
        let Some(instance) = (0..scene.instances.len()).find(|&i| scene.instances[i].placed.kind == ObjectKind::Room && scene.instances[i].placed.model.eq_ignore_ascii_case(&room.name)) else {
            report.lines.push(format!("room {} ({}): not in the view", room.name, room.index));
            continue;
        };
        let chain = scene.instances[instance].chain.clone();
        // The channels in the order the game applies them (Animate runs the array from its end).
        let names: Vec<String> = g.channels.iter().rev().filter_map(|c| anim::find_animation(&chain, &c.name).map(|a| a.name.clone())).collect();
        if names.is_empty() {
            continue;
        }
        let (clock, miss) = solve_clock(&g.channels.iter().map(|c| (c.time, c.length)).collect::<Vec<_>>());
        let inst = &mut scene.instances[instance];
        inst.animations = names.clone();
        inst.clock = clock;
        inst.rate = 1.0;
        inst.weight = 1.0;
        inst.once = false;
        inst.pose = None;
        report.rooms_clocked += 1;
        let mut line = format!("room {}: {} at {clock:.3} s", room.name, names.join("+"));
        if miss > 0.01 {
            line.push_str(&format!(" (no single clock fits: off by up to {miss:.3} s)"));
        }
        report.lines.push(line);
    }
    pose_now(scene);
    report.lines.insert(
        0,
        format!(
            "{} ms after placement in {}: {} creatures placed, {} only in the game, {} only in the view; {} placeables posed; {} room clocks set; {} heads turned; {} creature Gobs colour-shifted",
            state.ms, state.module, report.creatures_placed, report.creatures_game_only, report.creatures_view_only, report.placeables_posed, report.rooms_clocked, report.heads_turned, report.gobs_shifted
        ),
    );
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    /// A sidecar as the runtime writes it (clientlog/scene.rs's sample, the shared fields first).
    pub const SIDECAR: &str = r#"{"module": "151HAR", "area": "151har", "ms": 3000, "frame": 4321, "width": 1280, "height": 720,
 "game_camera": "1,2,3,1,0,0,0",
 "fov_y_degrees": 55, "near": 0.1, "far": 10000, "pre_brightness": true,
 "player": {"id": "0xffffffff", "position": [1.25, -2.5, 0.0625], "facing": 1.2345679},
 "scene_version": 1,
 "creatures": [
  {"id": "0xfffffffe", "server_id": "0x7ffffffe", "tag": "Mira", "player": false, "position": [26.74, -10.51, 79.62], "orientation": [0.83, 0.56, 0], "facing": -0.5940, "anim": 10000, "anim_speed": 1, "anim_loop": 10000, "anim_left_ms": 0, "anim_queued": false, "look_at": "0x7f000000", "body": {"position": [26.74, -10.51, 79.62], "orientation": [0.9238795, 0, 0, 0.38268343], "channels": [{"name": "tlknorm", "time": 0.5, "length": 3.0333333, "speed": 1, "flags": 8, "weight": 1, "transition": 0.25}, {"name": "pause1", "time": 1.2345678, "length": 3.0333333, "speed": 1, "flags": 0, "weight": 1, "transition": 0.25}]}, "head": null}],
 "placeables": [
  {"id": "0xffffff00", "server_id": "0x7fffff00", "tag": null, "position": [1, 2, 3], "orientation": [0, 1, 0], "facing": 0, "body": null}],
 "rooms": [
  {"index": 0, "name": "151har01", "gob": null},
  {"index": 1, "name": "151har02", "gob": {"position": [0, 0, 0], "orientation": [1, 0, 0, 0], "channels": [{"name": "animloop2", "time": 0.25, "length": 2, "speed": 1, "flags": 8, "weight": 1, "transition": 0}, {"name": "animloop1", "time": 2.75, "length": 3, "speed": 1, "flags": 8, "weight": 1, "transition": 0}]}}],
 "scene_skipped": {}}"#;

    #[test]
    fn a_sidecar_with_the_state_parses() {
        let s = State::parse(SIDECAR).unwrap().expect("the state");
        assert_eq!((s.module.as_str(), s.ms), ("151HAR", 3000));
        let c = &s.creatures[0];
        assert_eq!((c.id, c.server_id, c.tag.as_deref(), c.player, c.look_at), (0xffff_fffe, 0x7fff_fffe, Some("Mira"), false, 0x7f00_0000));
        let body = c.body.as_ref().unwrap();
        assert_eq!(body.channels[1].name, "pause1");
        assert_eq!(body.channels[1].time.to_bits(), 1.2345678f32.to_bits());
        assert!(body.channels[0].overlay() && !body.channels[1].overlay());
        assert_eq!(c.head, None);
        assert_eq!(s.placeables[0].body, None);
        assert_eq!((s.rooms[0].gob.as_ref(), s.rooms[1].gob.as_ref().map(|g| g.channels.len())), (None, Some(2)));
    }

    #[test]
    fn a_gob_s_colour_shift_parses() {
        let with = SIDECAR.replacen(
            "\"transition\": 0.25}]}, \"head\": null}",
            "\"transition\": 0.25}], \"material\": {\"shift\": 1, \"illuminate\": 1, \"colour\": [1, 0.3, 0.1], \"alpha\": 0.4, \"fade\": 1, \"illumination\": [0.7, 0, 0.05]}}, \"head\": null}",
            1,
        );
        assert_ne!(with, SIDECAR);
        let s = State::parse(&with).unwrap().unwrap();
        let m = s.creatures[0].body.as_ref().unwrap().material.expect("the material");
        assert_eq!(m, GobMaterial { shift: 1, illuminate: 1, colour: [1.0, 0.3, 0.1], alpha: 0.4, fade: 1.0, illumination: [0.7, 0.0, 0.05] });
        assert_eq!(m.alpha.to_bits(), 0.4f32.to_bits());
        let old = State::parse(SIDECAR).unwrap().unwrap();
        assert_eq!(old.creatures[0].body.as_ref().unwrap().material, None);
        assert_eq!(old.rooms[1].gob.as_ref().unwrap().material, None);
    }

    #[test]
    fn an_old_sidecar_has_no_state_and_a_newer_version_is_refused() {
        let old = r#"{"module": "201TEL", "area": "", "ms": 3000, "frame": 0, "width": 1280, "height": 720, "game_camera": "1,2,3,1,0,0,0", "fov_y_degrees": 55, "near": 0.1, "far": 10000, "pre_brightness": true, "player": {"id": "0x0", "position": [0, 0, 0], "facing": 0}}"#;
        assert_eq!(State::parse(old).unwrap(), None);
        assert!(State::parse(&SIDECAR.replace("\"scene_version\": 1", "\"scene_version\": 2")).is_err());
    }

    /// Yaw of the Gob's quaternion: YawPitchRoll(45 degrees) is (cos 22.5, 0, 0, sin 22.5) and draws
    /// a model turned 45 degrees (models facing +Y turned toward -X); the identity is 0.
    #[test]
    fn gob_yaw_is_the_games_yaw_of_ydir() {
        let q = [0.9238795f32, 0.0, 0.0, 0.38268343];
        assert!((gob_yaw(q) - std::f32::consts::FRAC_PI_4).abs() < 1e-5, "{}", gob_yaw(q));
        assert_eq!(gob_yaw([1.0, 0.0, 0.0, 0.0]), 0.0);
        // 180 degrees: (0, 0, 0, 1).
        assert!((gob_yaw([0.0, 0.0, 0.0, 1.0]).abs() - std::f32::consts::PI).abs() < 1e-5);
        // tsl-render's turn of the same angle carries +Y to the same direction the game's ydir gives.
        let d = Quat::from_rotation_z(gob_yaw(q)) * Vec3::Y;
        let g = tsl_world::object::ydir(q);
        assert!((d - Vec3::from(g)).length() < 1e-5, "{d} vs {g:?}");
        assert!(!tilted(q));
        assert!(tilted([0.99, 0.1, 0.0, 0.0]));
    }

    #[test]
    fn the_room_clock_is_the_one_time_every_animloop_fits() {
        // One channel: its time.
        assert_eq!(solve_clock(&[(2.75, 3.0)]), (2.75, 0.0));
        // T = 14.75: 14.75 mod 3 = 2.75, mod 2 = 0.75, mod 1.25 = 1.0.
        let (t, miss) = solve_clock(&[(2.75, 3.0), (0.75, 2.0), (1.0, 1.25)]);
        assert!((t - 14.75).abs() < 1e-3 && miss < 1e-3, "{t} {miss}");
        // Times no clock gives report how far off the best is.
        let (_, miss) = solve_clock(&[(1.0, 2.0), (0.5, 2.0)]);
        assert!((miss - 0.5).abs() < 1e-4, "{miss}");
        assert_eq!(solve_clock(&[]), (0.0, 0.0));
        assert_eq!(solve_clock(&[(f32::NAN, 2.0)]), (0.0, 0.0));
    }

    fn cand(instance: usize, id: Option<u32>, tag: Option<&str>) -> Candidate {
        Candidate { instance, id, tag: tag.map(str::to_string) }
    }

    #[test]
    fn creatures_pair_by_id_then_a_unique_tag_and_never_by_guess() {
        let candidates = vec![
            cand(10, Some(0x7fff_ffff), Some("player")),
            cand(11, Some(5), Some("sithcommandocs")),
            cand(12, Some(6), Some("sithcommandocs")),
            cand(13, Some(7), Some("atton")),
            cand(14, Some(8), Some("Mira")),
        ];
        let recorded = vec![
            (0x7fff_ffff, Some("player".to_string())),
            // The id is another creature's (tags differ): refused, then its tag finds Atton.
            (5, Some("ATTON".to_string())),
            // A commando whose id the view hasn't: two commandos share the tag, so no match.
            (99, Some("sithcommandocs".to_string())),
            // Spawned: nothing has its id or tag.
            (100, Some("newguy".to_string())),
            // No tag on the game's side: the id alone.
            (8, None),
        ];
        let (pairs, left) = pair(&recorded, &candidates);
        assert_eq!(pairs, vec![Some((0, Found::Id)), Some((3, Found::Tag)), None, None, Some((4, Found::Id))]);
        assert_eq!(left, vec![1, 2], "the commandos are reported as the view's only");
        // Two recorded creatures with one tag and one candidate with it: neither takes it.
        let (pairs, _) = pair(&[(1, Some("a".into())), (2, Some("a".into()))], &[cand(0, Some(9), Some("a"))]);
        assert_eq!(pairs, vec![None, None]);
    }

    /// The whole of --state on a real scene (201TEL from the install; skipped without one): the
    /// first creature moves to the recorded Gob position and yaw and plays the recorded channel
    /// at its time; a room with animloops gets the solved clock; a recorded creature the view
    /// hasn't is reported, as is every creature of the view the state doesn't name.
    #[test]
    fn a_state_moves_poses_and_clocks_a_real_scene() {
        let Some(game) = crate::steam_install() else {
            eprintln!("skipped: no install");
            return;
        };
        let mut res = crate::resources::Resources::new(&game, Some("201tel"), crate::resources::DEFAULT_TEXTURE_PACK).expect("201tel's resources");
        let area = crate::area::Area::load(&mut res, "201tel", true).expect("201tel");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let body = (0..scene.instances.len()).find(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none()).expect("201tel has creatures");
        let id = scene.instances[body].placed.object.expect("an id").0;
        let chain = scene.instances[body].chain.clone();
        let walk = anim::find_animation(&chain, "walk").map(|a| (a.name.clone(), a.length)).expect("a walk");
        let room = (0..scene.instances.len()).find(|&i| scene.instances[i].placed.kind == ObjectKind::Room && anim::find_animation(&scene.instances[i].chain, "animloop1").is_some());
        let creature = |server_id: u32, tag: &str, at: [f32; 3], channels: Vec<Channel>| Creature {
            id: server_id | 0x8000_0000,
            server_id,
            tag: Some(tag.into()),
            player: false,
            position: at,
            facing: 0.0,
            anim: 0,
            look_at: 0x7f00_0000,
            body: Some(Gob { position: at, orientation: [0.70710677, 0.0, 0.0, 0.70710677], channels, look: None, material: None }),
            head: None,
        };
        let at = [1.5, -2.25, 0.5];
        let walk_at = Channel { name: walk.0.clone(), time: walk.1 * 0.5, length: walk.1, speed: 1.5, flags: 0, weight: 1.0, transition: 0.0 };
        let mut rooms = Vec::new();
        if let Some(r) = room {
            let len = anim::find_animation(&scene.instances[r].chain, "animloop1").unwrap().length;
            rooms.push(Room { index: 0, name: scene.instances[r].placed.model.clone(), gob: Some(Gob { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0], channels: vec![Channel { name: "animloop1".into(), time: len * 0.25, length: len, speed: 1.0, flags: 8, weight: 1.0, transition: 0.0 }], look: None, material: None }) });
        }
        let state = State {
            module: "201TEL".into(),
            ms: 3000,
            creatures: vec![creature(id, &scene.instances[body].placed.template.clone(), at, vec![walk_at.clone()]), creature(0x7abc_0000, "spawned_one", [0.0; 3], vec![])],
            placeables: vec![],
            rooms,
        };
        let creatures_in_view = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none()).count();
        let report = apply(&mut scene, &state, &|_| None);
        let inst = &scene.instances[body];
        assert_eq!(inst.placed.position, at);
        assert!((inst.placed.facing - std::f32::consts::FRAC_PI_2).abs() < 1e-5, "{}", inst.placed.facing);
        assert_eq!(inst.world[0].w_axis.truncate(), Vec3::from(at), "the root is drawn there");
        assert_eq!((inst.animations.clone(), inst.clock, inst.rate, inst.weight), (vec![walk.0.clone()], walk.1 * 0.5, 1.5, 1.0));
        assert_eq!((report.creatures_placed, report.creatures_game_only, report.creatures_view_only), (1, 1, creatures_in_view - 1), "{:#?}", report.lines);
        assert!(report.lines.iter().any(|l| l.contains("spawned_one") && l.contains("in the game, not in the view")), "{:#?}", report.lines);
        if let Some(r) = room {
            let len = anim::find_animation(&scene.instances[r].chain, "animloop1").unwrap().length;
            assert_eq!(report.rooms_clocked, 1);
            assert!((scene.instances[r].clock - len * 0.25).abs() < 1e-6);
        }
        assert_eq!(report.gobs_shifted, 0, "no material recorded, nothing shifted");
        assert_eq!(scene.instances[body].gob.material, GobMaterial::NEW);
        // The pose is the walk's at that time: the same as playing it from the start for that long.
        let mut other = Scene::build(&mut res, &area, 0.0);
        let o = &mut other.instances[body];
        o.animations = vec![walk.0.clone()];
        o.clock = walk.1 * 0.5;
        o.weight = 1.0;
        o.pose = None;
        other.set_transform(body, Vec3::from(at), std::f32::consts::FRAC_PI_2);
        other.update(0.0);
        for (a, b) in scene.instances[body].world.iter().zip(&other.instances[body].world) {
            assert!(a.abs_diff_eq(*b, 1e-4), "{a} vs {b}");
        }
    }

    /// A recorded colour shift goes to the creature's body instance (its parts' material and the
    /// Gob sort's ) and is reported; Gob::Gob's values are set but not counted.
    #[test]
    fn a_recorded_colour_shift_reaches_the_gob() {
        let Some(game) = crate::steam_install() else {
            eprintln!("skipped: no install");
            return;
        };
        let mut res = crate::resources::Resources::new(&game, Some("201tel"), crate::resources::DEFAULT_TEXTURE_PACK).expect("201tel's resources");
        let area = crate::area::Area::load(&mut res, "201tel", true).expect("201tel");
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let bodies: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none()).take(2).collect();
        assert_eq!(bodies.len(), 2);
        let faded = GobMaterial { shift: 1, illuminate: 1, colour: [1.0; 3], alpha: 0.5, fade: 1.0, illumination: [0.0; 3] };
        let creature = |i: usize, material: GobMaterial| {
            let p = scene.instances[i].placed.position;
            let id = scene.instances[i].placed.object.expect("an id").0;
            Creature {
                id: id | 0x8000_0000,
                server_id: id,
                tag: None,
                player: false,
                position: p,
                facing: scene.instances[i].placed.facing,
                anim: 0,
                look_at: crate::head_turn::NO_TARGET,
                body: Some(Gob { position: p, orientation: crate::head_turn::from_quat(glam::Quat::from_rotation_z(scene.instances[i].placed.facing)), channels: vec![], look: None, material: Some(material) }),
                head: None,
            }
        };
        let state = State { module: "201TEL".into(), ms: 3000, creatures: vec![creature(bodies[0], faded), creature(bodies[1], GobMaterial::NEW)], placeables: vec![], rooms: vec![] };
        let report = apply(&mut scene, &state, &|_| None);
        assert_eq!(report.gobs_shifted, 1, "{:#?}", report.lines);
        assert!(report.lines.iter().any(|l| l.contains("body colour shift on (1.000,1.000,1.000) alpha 0.500")), "{:#?}", report.lines);
        assert_eq!((scene.instances[bodies[0]].gob.material, scene.instances[bodies[0]].gob.alpha), (faded, 0.5));
        // What hangs on the body (its head, a wielded item) took the body's values with it.
        for i in attached_to(&scene, bodies[0]) {
            assert_eq!(scene.instances[i].gob.material, faded, "attached instance {i}");
        }
        assert_eq!((scene.instances[bodies[1]].gob.material, scene.instances[bodies[1]].gob.alpha), (GobMaterial::NEW, 1.0));
    }

    /// A head turn from a sidecar without the recorded bone (the old goldens): the creature's
    /// Hturn_g, solved settled, points its y axis (flattened) at the target's camerahook, held
    /// within the appearance's arc, and the head instance's bone turns the same way; a recorded
    /// bone orientation is drawn as it is; a creature looking at nothing keeps its pose.
    #[test]
    fn a_head_turns_to_what_the_state_says_it_looks_at() {
        let Some(game) = crate::steam_install() else {
            eprintln!("skipped: no install");
            return;
        };
        let mut res = crate::resources::Resources::new(&game, Some("201tel"), crate::resources::DEFAULT_TEXTURE_PACK).expect("201tel's resources");
        let area = crate::area::Area::load(&mut res, "201tel", true).expect("201tel");
        let scene = Scene::build(&mut res, &area, 0.0);
        let turnable: Vec<usize> = (0..scene.instances.len())
            .filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none() && scene.head_turns.tracks.contains_key(&i))
            .collect();
        // 201TEL's two N_CommM: head tracking, the bone in the head model only (the body Gob gets
        // no turn: virtual method finds no bone there).
        assert!(turnable.len() >= 2, "201tel has two creatures with head tracking: {turnable:?}");
        let (a, b) = (turnable[0], turnable[1]);
        let track = scene.head_turns.tracks[&a].clone();
        let id = |s: &Scene, i: usize| s.instances[i].placed.object.expect("an id").0;
        let creature = |s: &Scene, i: usize, look_at: u32, look: Option<Look>| {
            let p = s.instances[i].placed.position;
            Creature {
                id: id(s, i) | 0x8000_0000,
                server_id: id(s, i),
                tag: None,
                player: false,
                position: p,
                facing: s.instances[i].placed.facing,
                anim: 0,
                look_at,
                body: Some(Gob { position: p, orientation: crate::head_turn::from_quat(glam::Quat::from_rotation_z(s.instances[i].placed.facing)), channels: vec![], look, material: None }),
                head: None,
            }
        };
        // B stands 2 m in front of A, 20 degrees to its left, so the turn is within any arc.
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let pa = Vec3::from(scene.instances[a].placed.position);
        let fa = scene.instances[a].placed.facing;
        let toward = |deg: f32| Vec3::new(-(fa + deg.to_radians()).sin(), (fa + deg.to_radians()).cos(), 0.0);
        let pb = pa + toward(20.0) * 2.0;
        let pose_b = scene.instances[b].placed.facing;
        scene.set_transform(b, pb, pose_b);
        scene.update(0.0);
        let state = State { module: "201TEL".into(), ms: 3000, creatures: vec![creature(&scene, a, id(&scene, b) | 0x8000_0000, None), creature(&scene, b, crate::head_turn::NO_TARGET, None)], placeables: vec![], rooms: vec![] };
        let report = apply(&mut scene, &state, &|_| None);
        assert_eq!(report.heads_turned, 1, "{:#?}", report.lines);
        assert!(report.lines.iter().any(|l| l.contains("settled toward it")), "{:#?}", report.lines);
        let gob_with_bone = |s: &Scene| [Some(a), s.head_of(a)].into_iter().flatten().find(|&g| s.instances[g].model.find(&track.bone).is_some()).expect("the bone in the body or the head");
        let g = gob_with_bone(&scene);
        let bone = scene.instances[g].model.find(&track.bone).unwrap();
        let world = scene.instances[g].world[bone];
        let hook = scene.instances[b].model.find("camerahook").map_or(Vec3::from(pb), |h| scene.instances[b].world[h].w_axis.truncate());
        let y = world.y_axis.truncate();
        let to = hook - world.w_axis.truncate();
        let angle = |u: Vec3, v: Vec3| glam::Vec2::new(u.x, u.y).angle_to(glam::Vec2::new(v.x, v.y)).to_degrees();
        assert!(angle(y, to).abs() < 0.5, "the bone's y axis is {:.2} degrees off the target", angle(y, to));
        // 70 degrees to the left: held at the arc.
        let mut scene = Scene::build(&mut res, &area, 0.0);
        scene.set_transform(b, pa + toward(70.0) * 2.0, pose_b);
        scene.update(0.0);
        let state = State { module: "201TEL".into(), ms: 3000, creatures: vec![creature(&scene, a, id(&scene, b) | 0x8000_0000, None), creature(&scene, b, crate::head_turn::NO_TARGET, None)], placeables: vec![], rooms: vec![] };
        apply(&mut scene, &state, &|_| None);
        let local = scene.instances[g].pose.as_ref().unwrap().local[bone].1;
        let yaw = crate::head_turn::quaternion_yaw(crate::head_turn::from_quat(local));
        assert!((yaw - track.arcs().0).abs() < 0.05, "held at the arc {}: {yaw}", track.arcs().0);
        // Recorded: the bone is drawn exactly as the game held it.
        let held = crate::head_turn::yaw_pitch_roll(12.0, -5.0, 0.0);
        let look = Look { deactivated: false, returned: false, bone: held, key_b: [0.0, 0.0, 0.0, 1.0], arcs: [30.0, 15.0], distance: 8.0 };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let state = State { module: "201TEL".into(), ms: 3000, creatures: vec![{
                let mut c = creature(&scene, a, id(&scene, b) | 0x8000_0000, Some(look.clone()));
                if gob_with_bone(&scene) != a {
                    c.body.as_mut().unwrap().look = None;
                    c.head = Some(Gob { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0], channels: vec![], look: Some(look), material: None });
                }
                c
            }, creature(&scene, b, crate::head_turn::NO_TARGET, None)], placeables: vec![], rooms: vec![] };
        let report = apply(&mut scene, &state, &|_| None);
        assert!(report.lines.iter().any(|l| l.contains("as recorded")), "{:#?}", report.lines);
        let local = scene.instances[g].pose.as_ref().unwrap().local[bone].1;
        assert!(local.angle_between(crate::head_turn::to_quat(held)) < 1e-5, "{local}");
    }

    /// A creature mid-transition (its newest base channel at weight < 1 over an older one) is
    /// drawn as the older channel's pose with the newest blended over it once, whatever else the
    /// state poses after it: two creatures both mid-transition must not blend the first twice.
    #[test]
    fn a_blend_is_applied_once_whatever_comes_after() {
        let Some(game) = crate::steam_install() else {
            eprintln!("skipped: no install");
            return;
        };
        let mut res = crate::resources::Resources::new(&game, Some("201tel"), crate::resources::DEFAULT_TEXTURE_PACK).expect("201tel's resources");
        let area = crate::area::Area::load(&mut res, "201tel", true).expect("201tel");
        let build = |res: &mut crate::resources::Resources| Scene::build(res, &area, 0.0);
        let scene = build(&mut res);
        let both = |i: usize| ["pause1", "walk"].iter().all(|n| anim::find_animation(&scene.instances[i].chain, n).is_some());
        let bodies: Vec<usize> = (0..scene.instances.len()).filter(|&i| scene.instances[i].placed.kind == ObjectKind::Creature && scene.instances[i].attach.is_none() && both(i)).take(2).collect();
        assert_eq!(bodies.len(), 2, "201tel has two creatures with pause1 and walk");
        let ids: Vec<u32> = bodies.iter().map(|&i| scene.instances[i].placed.object.expect("an id").0).collect();
        let channels = vec![
            Channel { name: "pause1".into(), time: 0.5, length: 0.0, speed: 1.0, flags: 0, weight: 0.4, transition: 0.25 },
            Channel { name: "walk".into(), time: 0.3, length: 0.0, speed: 1.0, flags: 0, weight: 1.0, transition: 0.25 },
        ];
        let creature = |id: u32, at: [f32; 3]| Creature {
            id: id | 0x8000_0000,
            server_id: id,
            tag: None,
            player: false,
            position: at,
            facing: 0.0,
            anim: 0,
            look_at: 0x7f00_0000,
            body: Some(Gob { position: at, orientation: [1.0, 0.0, 0.0, 0.0], channels: channels.clone(), look: None, material: None }),
            head: None,
        };
        let at = |i: usize| scene.instances[bodies[i]].placed.position;
        let state = |n: usize| State { module: "201TEL".into(), ms: 3000, creatures: (0..n).map(|i| creature(ids[i], at(i))).collect(), placeables: vec![], rooms: vec![] };
        let first = bodies[0];
        let mut one = build(&mut res);
        apply(&mut one, &state(1), &|_| None);
        let mut two = build(&mut res);
        apply(&mut two, &state(2), &|_| None);
        // The expected pose, by hand: walk at 0.3 s at full weight from rest, then pause1 at 0.5 s
        // blended over it at 0.4, once.
        let mut expect = build(&mut res);
        let e = &mut expect.instances[first];
        e.animations = vec!["walk".into()];
        e.clock = 0.3;
        e.weight = 1.0;
        e.pose = None;
        e.overlay = None;
        expect.set_transform(first, Vec3::from(at(0)), 0.0);
        expect.update(0.0);
        let e = &mut expect.instances[first];
        e.animations = vec!["pause1".into()];
        e.clock = 0.5;
        e.weight = 0.4;
        e.transition = 0.25;
        expect.update(0.0);
        for (name, got) in [("alone", &one), ("with a second creature after it", &two)] {
            let mut worst = 0.0f32;
            for (a, b) in got.instances[first].world.iter().zip(&expect.instances[first].world) {
                worst = worst.max((*a - *b).to_cols_array().iter().fold(0.0f32, |m, d| m.max(d.abs())));
            }
            assert!(worst < 1e-4, "{name}: the first creature's nodes are off by up to {worst}");
        }
    }
}
