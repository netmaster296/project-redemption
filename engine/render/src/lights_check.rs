//! redemption light sets against the game's own (the capture sidecar's `"lights"` key, written by
//! the runtime clientlog/lights.rs; "Which lights light a Gob").
//!
//! `check` pairs each recorded Gob with redemption instance (by the server id: the client id
//! without its top bit) and prints, for each, the game's set against redemption first three at
//! redemption own position and radius (what it draws) and, when those differ from the game's, at
//! the game's too, so a wrong selection rule is told apart from a wrong place.

use glam::Vec3;

use crate::diff::Json;
use crate::gob_lights::VP_LIGHTS;
use crate::scene::{Light, Scene};

/// A light as the sidecar records it.
#[derive(Clone, Debug, PartialEq)]
pub struct GameLight {
    pub position: Vec3,
    pub colour: Vec3,
    pub radius: f32,
    pub multiplier: f32,
    pub priority: u32,
    pub dynamic_type: u32,
    pub affect_dynamic: u32,
    pub ambient_only: bool,
    pub shadow: bool,
    pub fading: bool,
    pub fade: f32,
}

/// A Gob's record.
#[derive(Clone, Debug, PartialEq)]
pub struct GameGob {
    /// The client's id (the server's with the top bit set).
    pub id: u32,
    /// "body", "head", "item" (a wielded item's Gob) or "room" (an animated room's Gob; `owner` is
    /// the room's index); "body" in sidecars before the field.
    pub part: String,
    /// For a head or an item, the creature it hangs on.
    pub owner: u32,
    pub player: bool,
    pub position: Vec3,
    pub radius: f32,
    pub lights: Vec<GameLight>,
    pub shadow: Option<GameLight>,
    pub strength: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameLights {
    pub gobs: Vec<GameGob>,
    pub focus: Option<GameGob>,
    /// The scene's current room, its index in the scene's room list (-1 none); only meaningful
    /// when `scene_read` (the recorder found the scene).
    pub current_room: i32,
    pub scene_read: bool,
    pub candidates: Option<Vec<GameLight>>,
    /// The scene's point, the leader's position.
    pub scene_point: Option<Vec3>,
    /// The game camera the capture was drawn with (the sidecar's `game_camera`, `fov_y_degrees`,
    /// `width` / `height`), for telling a Gob in view from one that was never drawn.
    pub camera: Option<View>,
}

/// The capture's camera: its position, orientation (local -Z forward, +Y up, as the game's
/// camera Gob holds it), vertical field of view and aspect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub position: Vec3,
    pub orientation: glam::Quat,
    pub fov_y_degrees: f32,
    pub aspect: f32,
}

impl View {
    /// Whether a sphere touches the view's frustum (the four side planes and the camera plane;
    /// no far plane: the module camera's 10000 reaches past every recorded Gob).
    pub fn holds(&self, centre: Vec3, radius: f32) -> bool {
        let d = centre - self.position;
        let forward = self.orientation * Vec3::NEG_Z;
        let up = self.orientation * Vec3::Y;
        let right = self.orientation * Vec3::X;
        let z = d.dot(forward);
        if z < -radius {
            return false;
        }
        let ty = (self.fov_y_degrees.to_radians() / 2.0).tan();
        let tx = ty * self.aspect;
        let outside = |c: f32, t: f32| (c.abs() - t * z) / (1.0 + t * t).sqrt() > radius;
        !outside(d.dot(right), tx) && !outside(d.dot(up), ty)
    }
}

fn view(j: &Json) -> Option<View> {
    let v: Vec<f32> = j.get("game_camera")?.str()?.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().ok()?;
    let [x, y, z, w, qx, qy, qz] = v[..] else { return None };
    let (width, height) = (num(j.get("width")) as f32, num(j.get("height")) as f32);
    Some(View {
        position: Vec3::new(x, y, z),
        orientation: glam::Quat::from_xyzw(qx, qy, qz, w).normalize(),
        fov_y_degrees: num(j.get("fov_y_degrees")) as f32,
        aspect: if height > 0.0 { width / height } else { 16.0 / 9.0 },
    })
}

fn num(j: Option<&Json>) -> f64 {
    j.and_then(Json::f64).unwrap_or(f64::NAN)
}

fn vec3(j: Option<&Json>) -> Option<Vec3> {
    match j {
        Some(Json::Arr(v)) if v.len() == 3 => Some(Vec3::new(num(v.first()) as f32, num(v.get(1)) as f32, num(v.get(2)) as f32)),
        _ => None,
    }
}

fn light(j: &Json) -> Option<GameLight> {
    Some(GameLight {
        position: vec3(j.get("position"))?,
        colour: vec3(j.get("colour"))?,
        radius: num(j.get("radius")) as f32,
        multiplier: num(j.get("multiplier")) as f32,
        priority: num(j.get("priority")) as u32,
        dynamic_type: num(j.get("dynamic_type")) as u32,
        affect_dynamic: num(j.get("affect_dynamic")) as u32,
        ambient_only: num(j.get("ambient_only")) != 0.0,
        shadow: num(j.get("shadow")) != 0.0,
        fading: num(j.get("fading")) != 0.0,
        fade: num(j.get("record_fade").or(j.get("fade"))) as f32,
    })
}

fn gob(j: &Json) -> Option<GameGob> {
    let hex = |k: &str| j.get(k).and_then(Json::str).and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
    let id = hex("id");
    let lights = match j.get("lights") {
        Some(Json::Arr(v)) => v.iter().filter_map(light).collect(),
        _ => Vec::new(),
    };
    Some(GameGob {
        id,
        part: j.get("part").and_then(Json::str).unwrap_or("body").to_string(),
        owner: hex("owner"),
        player: j.get("player") == Some(&Json::Bool(true)),
        position: vec3(j.get("position"))?,
        radius: num(j.get("radius")) as f32,
        lights,
        shadow: j.get("shadow").and_then(light),
        strength: num(j.get("strength")) as f32,
    })
}

/// The sidecar's `"lights"` key; None for a sidecar without one.
pub fn parse(text: &str) -> Result<Option<GameLights>, String> {
    let j = Json::parse(text)?;
    let Some(l) = j.get("lights") else { return Ok(None) };
    let gobs = match l.get("gobs") {
        Some(Json::Arr(v)) => v.iter().filter_map(gob).collect(),
        _ => Vec::new(),
    };
    let skipped_scene = matches!(l.get("skipped"), Some(Json::Arr(v)) if v.iter().any(|s| s.str() == Some("no readable scene")));
    Ok(Some(GameLights {
        gobs,
        focus: l.get("focus").and_then(gob),
        current_room: num(l.get("current_room")) as i32,
        scene_read: !skipped_scene,
        candidates: match l.get("candidates") {
            Some(Json::Arr(v)) => Some(v.iter().filter_map(light).collect()),
            _ => None,
        },
        scene_point: vec3(l.get("scene_point")).filter(|_| !skipped_scene),
        camera: view(&j),
    }))
}

/// The same light: the game's position is the node's world position, as redemption.
pub fn same(game: &GameLight, view: &Light) -> bool {
    (game.position - view.position).length() < 0.05 && (game.radius - view.radius).abs() <= 0.01 * game.radius.max(1.0)
}

/// What differs between a recorded light and redemption (colour, radius, priority, dynamic
/// type, ambient-only, shadow, fading; the multiplier only reaches the fixed-function path).
pub fn property_differences(game: &GameLight, view: &Light) -> Vec<String> {
    let mut out = Vec::new();
    if (game.colour - view.plain).abs().max_element() > 0.004 {
        out.push(format!("colour {:.3},{:.3},{:.3} vs {:.3},{:.3},{:.3}", game.colour.x, game.colour.y, game.colour.z, view.plain.x, view.plain.y, view.plain.z));
    }
    if game.priority != view.priority {
        out.push(format!("priority {} vs {}", game.priority, view.priority));
    }
    if game.dynamic_type != view.dyn_type {
        out.push(format!("dynamic type {} vs {}", game.dynamic_type, view.dyn_type));
    }
    if (game.affect_dynamic != 0) != view.affect_dynamic {
        out.push(format!("affect dynamic {} vs {}", game.affect_dynamic, view.affect_dynamic as u32));
    }
    if game.ambient_only != view.ambient_only {
        out.push(format!("ambient-only {} vs {}", game.ambient_only, view.ambient_only));
    }
    if game.shadow != view.shadow {
        out.push(format!("shadow {} vs {}", game.shadow, view.shadow));
    }
    if game.fading != view.fading {
        out.push(format!("fading {} vs {}", game.fading, view.fading));
    }
    if game.fade.is_finite() && (game.fade - 1.0).abs() > 1e-6 {
        out.push(format!("game fade {:.3} (redemption draws 1)", game.fade));
    }
    out
}

fn describe(l: &GameLight) -> String {
    format!(
        "{:.2},{:.2},{:.2} r {} pr {} t {}{}",
        l.position.x,
        l.position.y,
        l.position.z,
        l.radius,
        l.priority,
        l.dynamic_type,
        if l.ambient_only { " amb" } else { "" }
    )
}

fn describe_view(l: &Light) -> String {
    format!(
        "{:.2},{:.2},{:.2} r {} pr {} t {}{}",
        l.position.x,
        l.position.y,
        l.position.z,
        l.radius,
        l.priority,
        l.dyn_type,
        if l.ambient_only { " amb" } else { "" }
    )
}

/// How a game set and a view set compare.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetDiff {
    pub game_only: Vec<usize>,
    pub view_only: Vec<usize>,
    /// (game index, view light index in `Scene::lights`).
    pub matched: Vec<(usize, usize)>,
}

impl SetDiff {
    pub fn agrees(&self) -> bool {
        self.game_only.is_empty() && self.view_only.is_empty()
    }
}

/// The game's set against redemption chosen lights (indices into `scene.lights`).
pub fn compare(game: &[GameLight], scene: &Scene, view: &[usize]) -> SetDiff {
    let mut d = SetDiff::default();
    let mut used = vec![false; view.len()];
    let mut paired: Vec<Option<usize>> = vec![None; game.len()];
    // Lights at one place with one radius (gidy_sun's two) pair by their colour and ambient-only
    // flag first, then by place alone.
    for strict in [true, false] {
        for (gi, g) in game.iter().enumerate() {
            if paired[gi].is_some() {
                continue;
            }
            let fits = |l: &Light| same(g, l) && (!strict || (g.ambient_only == l.ambient_only && (g.colour - l.plain).abs().max_element() <= 0.004));
            if let Some((k, &v)) = view.iter().enumerate().find(|&(k, &v)| !used[k] && fits(&scene.lights[v])) {
                used[k] = true;
                paired[gi] = Some(v);
            }
        }
    }
    for (gi, p) in paired.into_iter().enumerate() {
        match p {
            Some(v) => d.matched.push((gi, v)),
            None => d.game_only.push(gi),
        }
    }
    d.view_only = view.iter().enumerate().filter(|(k, _)| !used[*k]).map(|(_, &v)| v).collect();
    d
}

/// redemption first three for a Gob at `at` with `radius`, as indices into `scene.lights`.
pub fn view_set(scene: &Scene, at: Vec3, radius: f32) -> Vec<usize> {
    let lights: Vec<*const Light> = scene.gob_lights(at, radius).into_iter().take(VP_LIGHTS).map(|(l, _)| l as *const Light).collect();
    lights.iter().filter_map(|&p| scene.lights.iter().position(|l| std::ptr::eq(l, p))).collect()
}

/// redemption first three with every room's lights as candidates (CollectLightsForGivenRoom(0):
/// no current room), a diagnostic for which candidate set the game had.
pub fn view_set_every_room(scene: &Scene, at: Vec3, radius: f32) -> Vec<usize> {
    let all: Vec<crate::gob_lights::Candidate> = (0..scene.lights.len())
        .filter(|&i| scene.lights[i].plain != Vec3::ZERO)
        .map(|index| {
            let l = &scene.lights[index];
            crate::gob_lights::Candidate { index, position: l.position, colour: l.plain, radius: l.radius, affect_dynamic: l.affect_dynamic, dynamic_type: l.dyn_type, priority: l.priority }
        })
        .collect();
    crate::gob_lights::illumination(&all, at, radius).into_iter().take(VP_LIGHTS).map(|(i, _)| i).collect()
}

/// Diagnostic: redemption candidates without PrioritizeIllumination's `ratio <= 1` cut.
pub fn view_set_uncut(scene: &Scene, at: Vec3, radius: f32) -> Vec<usize> {
    use crate::gob_lights::{Key, admitted, ratio, sort_keyed};
    let mut list: Vec<(Key, usize)> = scene
        .light_candidates()
        .iter()
        .filter(|c| admitted(c, at, radius))
        .map(|c| (Key { priority: c.priority as i32, dynamic_type: c.dynamic_type as i32, ratio: ratio(c, at), black: false, order: c.index }, c.index))
        .collect();
    sort_keyed(&mut list, |e| &e.0);
    list.into_iter().take(VP_LIGHTS).map(|(_, i)| i).collect()
}

/// The scene instance of a recorded Gob: a creature (not attached, not a chunk) whose tsl-world
/// id is the client id without its top bit (CServerExoAppInternal::ClientToServerObjectId).
pub fn instance_of(scene: &Scene, id: u32) -> Option<usize> {
    let server = id & 0x7fff_ffff;
    (0..scene.instances.len()).find(|&i| {
        let inst = &scene.instances[i];
        inst.attach.is_none() && inst.chunk_of.is_none() && inst.placed.kind == crate::area::ObjectKind::Creature && inst.placed.object.map(|o| o.0) == Some(server)
    })
}

/// The redemption instance of a recorded Gob: a body by its server id (else the creature `--state`
/// put at its place), a head or a wielded item by the attached instance whose hook is at the
/// record's, a room by its layout index (`owner`).
pub fn instance_for(scene: &Scene, g: &GameGob) -> Option<usize> {
    match g.part.as_str() {
        "body" => instance_of(scene, g.id).or_else(|| {
            (0..scene.instances.len()).find(|&i| {
                let inst = &scene.instances[i];
                inst.attach.is_none() && inst.chunk_of.is_none() && inst.placed.kind == crate::area::ObjectKind::Creature && (inst.base.w_axis.truncate() - g.position).length() < 0.01
            })
        }),
        "room" => scene.light_rooms.rooms.get(g.owner as usize).copied().filter(|&i| i < scene.instances.len()),
        _ => (0..scene.instances.len())
            .filter(|&i| scene.instances[i].attach.is_some())
            .map(|i| (i, (scene.gob_place(i).0 - g.position).length()))
            .filter(|&(_, d)| d < 0.25)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i),
    }
}

/// The recorded fades (`record_fade`) of every recorded Gob's lights, paired with redemption
/// instances and lights (`Scene::light_fades`): what the still's Gob parts draw each light at.
/// Only Gobs whose record holds lights; a light with no redemption counterpart is left out.
pub fn recorded_fades(scene: &Scene, game: &GameLights) -> Vec<(usize, Vec<(usize, f32)>)> {
    let all: Vec<usize> = (0..scene.lights.len()).collect();
    let mut out: Vec<(usize, Vec<(usize, f32)>)> = Vec::new();
    for g in &game.gobs {
        if g.lights.is_empty() {
            continue;
        }
        let Some(i) = instance_for(scene, g) else { continue };
        let d = compare(&g.lights, scene, &all);
        let fades: Vec<(usize, f32)> = d.matched.iter().filter(|(gi, _)| g.lights[*gi].fade.is_finite()).map(|&(gi, v)| (v, g.lights[gi].fade)).collect();
        if !fades.is_empty() && !out.iter().any(|(k, _)| *k == i) {
            out.push((i, fades));
        }
    }
    out
}

/// A Gob whose record is empty: the record exists from the Gob's constructor and only
/// a setup fills it, so an empty record is a
/// Gob not drawn since the area loaded, or one drawn with an empty illumination list. Outside the
/// capture camera's view it is not compared; in view it agrees when redemption set is empty too.
/// The line, and whether it was compared and agrees.
fn empty_record(scene: &Scene, game: &GameLights, who: &str, g: &GameGob, i: usize) -> (String, bool, bool) {
    let in_view = game.camera.map(|c| c.holds(g.position, g.radius));
    if in_view == Some(false) {
        return (format!("lights check: {who}: the game's record is empty: outside the camera's view, never drawn (not compared)"), false, false);
    }
    let (at, radius) = scene.gob_place(i);
    let here = view_set(scene, at, radius);
    let seen = if in_view.is_some() { "in view" } else { "no camera in the sidecar" };
    if here.is_empty() {
        return (format!("lights check: {who}: the game's record is empty ({seen}), and so is redemption set: same set"), true, true);
    }
    let mut line = format!("lights check: {who}: the game's record is empty ({seen}); redemption set has {}", here.len());
    for &v in &here {
        line.push_str(&format!("; view only {}", describe_view(&scene.lights[v])));
    }
    (line, true, false)
}

/// The `lights check:` lines for a sidecar's recorded Gobs, and (agreeing, compared) counts.
pub fn check(scene: &Scene, game: &GameLights) -> (Vec<String>, usize, usize) {
    let mut out = Vec::new();
    let (mut agree, mut compared) = (0, 0);
    let view_room = scene.current_light_room();
    let room_name = |i: Option<usize>| i.and_then(|i| scene.light_rooms.names.get(i).cloned()).unwrap_or_else(|| "none (every room)".to_string());
    if !game.scene_read {
        out.push(format!("lights check: the recorder read no scene (current room, scene point unknown); redemption current room is {}", room_name(view_room)));
    } else {
        let game_room = usize::try_from(game.current_room).ok();
        out.push(format!(
            "lights check: current room: game #{} {}, view #{} {}{}",
            game.current_room,
            room_name(game_room),
            view_room.map_or(-1, |i| i as i64),
            room_name(view_room),
            game.scene_point.map_or(String::new(), |p| format!("; the game's scene point {:.2},{:.2},{:.2}", p.x, p.y, p.z))
        ));
    }
    // The candidate list (CollectLightsForGivenRoom's), the room and .vis rule's whole output.
    if let Some(cands) = &game.candidates {
        let view: Vec<usize> = scene.light_candidates().iter().map(|c| c.index).collect();
        let d = compare(cands, scene, &view);
        let mut line = format!("lights check: candidates: game {}, view {}", cands.len(), view.len());
        if d.agrees() {
            line.push_str(": same lights");
        } else {
            line.push_str(&format!(": {} only in the game, {} only in the view", d.game_only.len(), d.view_only.len()));
            for &k in d.game_only.iter().take(8) {
                line.push_str(&format!("; game only {}", describe(&cands[k])));
            }
            // Where the game-only candidates come from: the room owning each (a static room
            // light), or the rooms a Gob light is filed into, and whether the current room's .vis
            // list holds that room.
            let r = &scene.light_rooms;
            let on = crate::gob_lights::collected_rooms(&r.visible, view_room, r.rooms.len());
            let mut owners: Vec<(String, usize)> = Vec::new();
            for &k in &d.game_only {
                let Some(l) = scene.lights.iter().find(|l| same(&cands[k], l)) else {
                    owners.push(("no redemption light".to_string(), 1));
                    continue;
                };
                let name = match scene.static_room(l) {
                    Some(room) if on[room] => format!("{} (collected; view colour {:.2},{:.2},{:.2}, game {:.2},{:.2},{:.2})", r.names[room], l.plain.x, l.plain.y, l.plain.z, cands[k].colour.x, cands[k].colour.y, cands[k].colour.z),
                    Some(room) => r.names[room].to_string(),
                    None => format!("a Gob light filed into {}", crate::gob_lights::filed_rooms(&r.boxes, l.position.x, l.position.y).iter().map(|&i| r.names[i].as_str()).collect::<Vec<_>>().join("/")),
                };
                match owners.iter_mut().find(|(n, _)| *n == name) {
                    Some(e) => e.1 += 1,
                    None => owners.push((name, 1)),
                }
            }
            out.push(format!("lights check: {} coloured lights in the view's scene", scene.lights.iter().filter(|l| l.plain != Vec3::ZERO).count()));
            out.push(format!("lights check: game-only candidates by room: {}", owners.iter().map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(", ")));
            for &v in d.view_only.iter().take(8) {
                line.push_str(&format!("; view only {}", describe_view(&scene.lights[v])));
            }
        }
        out.push(line);
    }
    for g in &game.gobs {
        let who = format!("{:#x}{}", g.id, if g.player { " (player)" } else { "" });
        // By id, else (a party member --state paired by tag) the creature --state put at the Gob.
        let by_place = || (0..scene.instances.len()).find(|&i| {
            let inst = &scene.instances[i];
            inst.attach.is_none() && inst.chunk_of.is_none() && inst.placed.kind == crate::area::ObjectKind::Creature && (inst.base.w_axis.truncate() - g.position).length() < 0.01
        });
        if g.part != "body" {
            // A head or a wielded item: redemption attached instance whose place (its hook) is the
            // recorded Gob's.
            let who = format!("{:#x} ({} of {:#x})", g.id, g.part, g.owner);
            // A room Gob: the layout's room of that index (the area's room array is the layout's).
            let near = if g.part == "room" {
                scene.light_rooms.rooms.get(g.owner as usize).filter(|&&i| i < scene.instances.len()).map(|&i| (i, (scene.gob_place(i).0 - g.position).length()))
            } else {
                (0..scene.instances.len())
                    .filter(|&i| scene.instances[i].attach.is_some())
                    .map(|i| (i, (scene.gob_place(i).0 - g.position).length()))
                    .filter(|&(_, d)| d < 0.25)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            };
            let Some((i, _)) = near else {
                out.push(format!("lights check: {who}: no redemption attached instance at {:.2},{:.2},{:.2}", g.position.x, g.position.y, g.position.z));
                continue;
            };
            if g.lights.is_empty() && g.strength == 0.0 && g.shadow.is_none() {
                let (line, c, a) = empty_record(scene, game, &who, g, i);
                out.push(line);
                compared += c as usize;
                agree += a as usize;
                continue;
            }
            compared += 1;
            let (at, radius) = scene.gob_place(i);
            let d = compare(&g.lights, scene, &view_set(scene, at, radius));
            let inst = &scene.instances[i];
            let drawn_scale = inst.world.iter().map(|m| m.x_axis.truncate().length()).fold(0.0f32, f32::max);
            let mut line = format!(
                "lights check: {who}: {} ({}), radius game {:.3} view {:.3}, scale {:.3} (drawn {:.3})",
                inst.placed.model,
                if d.agrees() { "same set" } else { "different" },
                g.radius,
                radius,
                inst.scale,
                drawn_scale
            );
            if d.agrees() {
                agree += 1;
            }
            for &k in &d.game_only {
                line.push_str(&format!("; game only {}", describe(&g.lights[k])));
            }
            for &v in &d.view_only {
                line.push_str(&format!("; view only {}", describe_view(&scene.lights[v])));
            }
            out.push(line);
            for &(gi, v) in &d.matched {
                let diffs = property_differences(&g.lights[gi], &scene.lights[v]);
                if !diffs.is_empty() {
                    out.push(format!("lights check: {who}:   {}: {}", describe(&g.lights[gi]), diffs.join(", ")));
                }
            }
            continue;
        }
        let Some(i) = instance_of(scene, g.id).or_else(by_place) else {
            out.push(format!("lights check: {who}: no redemption creature with server id {:#x}", g.id & 0x7fff_ffff));
            continue;
        };
        if g.lights.is_empty() && g.strength == 0.0 && g.shadow.is_none() {
            let (line, c, a) = empty_record(scene, game, &who, g, i);
            out.push(line);
            compared += c as usize;
            agree += a as usize;
            continue;
        }
        compared += 1;
        let (at, radius) = scene.gob_place(i);
        let here = view_set(scene, at, radius);
        let d = compare(&g.lights, scene, &here);
        let placed = (at - g.position).length() < 0.05 && (radius - g.radius).abs() < 0.005;
        let mut line = format!("lights check: {who}: game {} light(s), view {}", g.lights.len(), here.len());
        if !placed {
            line.push_str(&format!(" (view at {:.2},{:.2},{:.2} r {:.3}; game at {:.2},{:.2},{:.2} r {:.3})", at.x, at.y, at.z, radius, g.position.x, g.position.y, g.position.z, g.radius));
        }
        if d.agrees() {
            agree += 1;
            line.push_str(": same set");
        } else {
            for &k in &d.game_only {
                line.push_str(&format!("; game only {}", describe(&g.lights[k])));
            }
            for &v in &d.view_only {
                line.push_str(&format!("; view only {}", describe_view(&scene.lights[v])));
            }
            let uncut = compare(&g.lights, scene, &view_set_uncut(scene, g.position, g.radius));
            line.push_str(if uncut.agrees() { "; without the ratio cut: same set" } else { "; without the ratio cut: different too" });
            let every = compare(&g.lights, scene, &view_set_every_room(scene, g.position, g.radius));
            line.push_str(if every.agrees() { "; with every room's lights: same set" } else { "; with every room's lights: different too" });
            if !placed {
                let there = view_set(scene, g.position, g.radius);
                let d2 = compare(&g.lights, scene, &there);
                line.push_str(if d2.agrees() { "; at the game's place and radius: same set" } else { "; at the game's place and radius: still different" });
            }
        }
        out.push(line);
        for &(gi, v) in &d.matched {
            let diffs = property_differences(&g.lights[gi], &scene.lights[v]);
            if !diffs.is_empty() {
                out.push(format!("lights check: {who}:   {}: {}", describe(&g.lights[gi]), diffs.join(", ")));
            }
        }
    }
    out.push(format!("lights check: {agree} of {compared} recorded sets agree"));
    (out, agree, compared)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDECAR: &str = r#"{"module": "x", "lights": {"vp_count_global": 0, "bump_count": 0, "skip_bump": 0, "scene_point": [0, 0, 0], "current_room": 0, "no_room": 0, "gobs": [
  {"id": "0xfffffff9", "player": true, "hidden": 1, "position": [-11.363965, 14.463787, 13.1373005], "radius": 1.9662455, "shadow_on": 1, "has_mesh": 1, "scene_shadow": false, "strength": 1, "lights": [{"position": [-12.5485, 7.245903, 26.9381], "colour": [0.784314, 0.952941, 0.894118], "radius": 25, "multiplier": 1, "priority": 3, "dynamic_type": 2, "affect_dynamic": 0, "ambient_only": 0, "shadow": 1, "shadow_radius": -1, "fading": 1, "fade": 1, "ratio": 0.30801183, "record_fade": 1}], "shadow": null},
  {"id": "0x80000006", "player": false, "hidden": 1, "position": [60.013454, -43.87843, 12.16005], "radius": 1.9360275, "shadow_on": 1, "has_mesh": 1, "scene_shadow": false, "strength": 0, "lights": [], "shadow": null}],
  "focus": null, "skipped": ["no readable scene"]}}"#;

    #[test]
    fn the_sidecar_key_parses_as_the_dll_writes_it() {
        let g = parse(SIDECAR).unwrap().expect("a lights key");
        assert!(!g.scene_read);
        assert_eq!(g.gobs.len(), 2);
        let p = &g.gobs[0];
        assert_eq!((p.id, p.player, p.radius), (0xffff_fff9, true, 1.966_245_5));
        assert_eq!(p.lights.len(), 1);
        let l = &p.lights[0];
        assert_eq!((l.radius, l.priority, l.dynamic_type, l.shadow, l.fading, l.fade), (25.0, 3, 2, true, true, 1.0));
        assert_eq!(l.position, Vec3::new(-12.5485, 7.245903, 26.9381));
        assert!(g.gobs[1].lights.is_empty() && g.gobs[1].strength == 0.0);
        assert_eq!(parse(r#"{"module": "x"}"#).unwrap(), None);
        // Sidecars before the "part" key read as bodies.
        assert_eq!((p.part.as_str(), p.owner), ("body", 0));
        let item = SIDECAR.replace(r#""id": "0x80000006","#, r#""id": "0x80000102", "part": "item", "owner": "0xfffffff9","#);
        let g = parse(&item).unwrap().unwrap();
        assert_eq!((g.gobs[1].id, g.gobs[1].part.as_str(), g.gobs[1].owner), (0x8000_0102, "item", 0xffff_fff9));
    }

    #[test]
    fn the_new_recorders_scene_and_candidates_parse() {
        // As clientlog/lights.rs writes them since the area's scene is read (scene_source "area").
        let text = r#"{"module": "x", "lights": {"scene_source": "area", "frame_dt": 0.033333335, "vp_count_global": 0, "bump_count": 0, "skip_bump": 0, "scene_point": [-109.75, 29.86, 9.665], "current_room": 3, "no_room": 0, "gobs": [],
  "focus": null,
  "candidates": [
   {"position": [1, 2, 13.08], "colour": [0.5, 0.25, 0.125], "radius": 6.5, "multiplier": 2, "priority": 3, "dynamic_type": 2, "affect_dynamic": 0, "ambient_only": 0, "shadow": 0, "shadow_radius": 0, "fading": 1, "fade": 1, "ratio": 0.868}], "skipped": []}}"#;
        let g = parse(text).unwrap().unwrap();
        assert!(g.scene_read);
        assert_eq!((g.current_room, g.scene_point), (3, Some(Vec3::new(-109.75, 29.86, 9.665))));
        let c = g.candidates.expect("candidates");
        assert_eq!((c.len(), c[0].radius, c[0].priority, c[0].multiplier), (1, 6.5, 3, 2.0));
        // An older sidecar has none.
        assert_eq!(parse(SIDECAR).unwrap().unwrap().candidates, None);
    }

    #[test]
    fn the_capture_camera_tells_drawn_gobs_from_the_rest() {
        let text = r#"{"module": "601DAN", "game_camera": "328.3896,198.36945,10.148959,0.76172435,0.6391626,-0.06816908,-0.08124075", "fov_y_degrees": 55, "width": 1280, "height": 720, "lights": {"gobs": [], "skipped": []}}"#;
        let v = parse(text).unwrap().unwrap().camera.expect("a camera");
        assert!(v.holds(Vec3::new(329.058_07, 201.467_71, 8.117_47), 1.966));
        assert!(!v.holds(Vec3::new(325.460_45, 112.516_63, 6.783), 1.730_606));
        // A sphere straddling the camera plane counts; one wholly behind does not.
        let ahead = v.position + v.orientation * Vec3::NEG_Z;
        assert!(v.holds(v.position - (ahead - v.position) * 0.5, 1.0));
        assert!(!v.holds(v.position - (ahead - v.position) * 5.0, 1.0));
        // No camera in an older sidecar.
        assert_eq!(parse(SIDECAR).unwrap().unwrap().camera, None);
    }

    #[test]
    fn the_client_id_maps_to_the_server_id() {
        // ServerToClientObjectId sets the top bit: the player's 0xffffffff is 0x7fffffff.
        assert_eq!(0xffff_ffffu32 & 0x7fff_ffff, 0x7fff_ffff);
        assert_eq!(0x8000_0006u32 & 0x7fff_ffff, 6);
    }
}
