//! What the in-game HUD reads each frame (gui_hud::FrameIn), gathered from tsl-sim's server and
//! the scene for play_ui.rs: the party's creatures as reads their server creatures
//! the target as UpdateIndicator and the target menu read it (its reticle point through the
//! camera: GetReticlePoint), the combat mode, the pause, the leader's
//! position and the camera's forward for the minimap.

use glam::Vec3;
use tsl_render::action_queue;
use tsl_render::aur_camera::AurCamera;
use tsl_render::camera::Camera;
use tsl_render::hud_rules::{self, Projected, TargetKind};
use tsl_render::indicators;
use tsl_render::scene::Scene;
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

use crate::gui_dialog;
use crate::gui_hud::{FrameIn, MemberIn, TargetIn};
use crate::playsim::PlaySim;

/// The module's area's .are (its Map struct: LoadAreaHeader's map set-up).
pub fn are(sim: &PlaySim) -> Option<tsl_formats::gff::Gff> {
    let server = &sim.runner.server;
    let ext = tsl_formats::ResType::from_extension("are")?;
    let data = server.resman.read(&server.module.entry_area, ext).ok()??;
    tsl_formats::gff::Gff::parse(&data).ok()
}

/// The explored bits for the current module's map (from the server's loaded/stashed `AreaMap`,
/// falling back to the save's current module GIT if it matches the active module).
pub fn saved_map(sim: &PlaySim) -> Option<crate::gui_hud::Explored> {
    if let Some(m) = sim.runner.server.area_map.as_ref()
        && !m.data.is_empty()
    {
        return Some((m.data.clone(), m.res_x, m.res_y));
    }
    let save = tsl_formats::save::Save::open(sim.save_dir()?).ok()?;
    let module = save
        .game
        .as_ref()
        .and_then(|g| g.module(&sim.runner.server.module.name).ok().flatten())
        .or_else(|| {
            save.info
                .as_ref()
                .is_some_and(|i| i.last_module.eq_ignore_ascii_case(&sim.runner.server.module.name))
                .then(|| save.current_module().ok().flatten())
                .flatten()
        })?;
    let git = module.git().ok()??;
    tsl_render::minimap::saved_explored(&git.root)
}

/// A creature's portrait with dark/light alignment stage applied (portraits.2da LowGore/BaseResRef + Evil/Good stage).
pub fn portrait_of(runner: &Runner, id: u32) -> String {
    let Some(c) = runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) else { return String::new() };
    crate::menu_data::alignment_portrait(runner, &c.data)
}

/// effecticon.2da's rows as reads them (IconResRef, Good, Priority and NameStrRef all
/// present, else the effect isn't kept), by row, read once.
fn icon_row(runner: &Runner, row: i32) -> Option<indicators::IconRow> {
    static ROWS: std::sync::OnceLock<Vec<Option<indicators::IconRow>>> = std::sync::OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        let server = &runner.server;
        let Some(ext) = tsl_formats::ResType::from_extension("2da") else { return Vec::new() };
        let Some(data) = server.resman.read("effecticon", ext).ok().flatten() else { return Vec::new() };
        let Ok(t) = tsl_formats::twoda::TwoDA::parse(&data) else { return Vec::new() };
        let cell = |r: usize, c: &str| t.get(r, c).map(str::trim).filter(|v| !v.is_empty() && *v != "****").map(str::to_string);
        (0..t.rows())
            .map(|r| {
                cell(r, "IconResRef")?;
                let good = cell(r, "Good")?.parse::<i32>().ok()?;
                let priority = cell(r, "Priority")?.parse::<i32>().ok()?;
                cell(r, "NameStrRef")?;
                Some(indicators::IconRow { good, priority: priority as u16 })
            })
            .collect()
    });
    usize::try_from(row).ok().and_then(|r| rows.get(r).copied().flatten())
}

/// The good and bad icon counts of a server creature's icon list, which
/// builds from its type-67 effects in the effect list's order.
pub fn effect_icon_counts(sim: &PlaySim, id: u32) -> (u8, u8) {
    effect_icon_counts_of(&sim.runner, id)
}

/// The server creature's icon list as builds it from its type-67 effects in the effect list's
/// order (the messages screen's effects mode and the menu bar's counts read it).
pub fn effect_icon_list_of(runner: &Runner, id: u32) -> Vec<indicators::IconEntry> {
    let Some(c) = runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) else { return Vec::new() };
    let effects = c.data.effects.iter().filter(|e| e.kind == indicators::ICON_EFFECT_TYPE).map(|e| (e.int(0) as i16, e.subtype));
    indicators::icon_list(effects, &|row| icon_row(runner, row))
}

/// `effect_icon_counts` over a runner.
/// Reads explicit type-67 (`EffectIcon`) rows from `effecticon.2da` and ALSO recognizes active
/// temporary/spell beneficial effects (e.g. Force Speed / Knight Speed / Master Speed, Valor,
/// Aura/Shield/Armor, Energy Resistance, Stims) even if a spell script applied the stat/haste
/// effect without a separate type-67 icon entry.
pub fn effect_icon_counts_of(runner: &Runner, id: u32) -> (u8, u8) {
    let (mut good, bad) = indicators::icon_counts(&effect_icon_list_of(runner, id));
    if let Some(c) = runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))) {
        let mut spell_buffs: Vec<i32> = Vec::new();
        let mut generic_buff_kinds: Vec<u16> = Vec::new();
        for e in &c.data.effects {
            // Only temporary (`duration_type == 1`) or spell-sourced effects (ignore innate/item passives).
            let dur_type = e.subtype & 7;
            if dur_type != 1 && e.spell < 0 {
                continue;
            }
            let is_good_buff = matches!(
                e.kind,
                0x01 // EffectHaste (Burst/Knight/Master Speed)
                | 0x02 // EffectDamageResistance (Energy Resistance / Shields)
                | 0x07 // EffectRegenerate (Force Healing / Regen)
                | 0x0a // EffectAttackIncrease (Valor / Battle Meditation / Stims)
                | 0x0c // EffectDamageReduction (Force Barrier)
                | 0x0d // EffectDamageIncrease (Battle Meditation / Fury)
                | 0x0f // EffectTemporaryHitpoints
                | 0x10 // EffectDamageImmunityIncrease
                | 0x16 // EffectImmunity (Mind Immunity / Valor poison immunity)
                | 0x1a // EffectSavingThrowIncrease (Valor / Aura / Armor)
                | 0x1c // EffectMovementSpeedIncrease (Force Speed)
                | 0x21 // EffectForceResistanceIncrease (Force Resistance / Immunity)
                | 0x24 // EffectAbilityIncrease (Force Valor / Stims)
                | 0x29 // Haste internal
                | 0x2c // EffectModifyAttacks (Knight / Master Speed extra attacks)
                | 0x30 // EffectACIncrease (Force Aura / Shield / Armor / Speed AC)
                | 0x37 // EffectSkillIncrease (Valor / Battle Meditation / Skill stims)
                | 0x3d // EffectDamageShield
                | 0x41 // EffectSpellLevelAbsorption
                | 0x5b // EffectTemporaryForcePoints
                | 0x5c // EffectBlasterDeflectionIncrease
                | 0x6b // EffectForceShield
                | 0x6e // EffectForceBody
                | 0x6f // EffectFury
            );
            if !is_good_buff {
                continue;
            }
            if e.spell >= 0 {
                if !spell_buffs.contains(&e.spell) {
                    spell_buffs.push(e.spell);
                }
            } else if !generic_buff_kinds.contains(&e.kind) {
                generic_buff_kinds.push(e.kind);
            }
        }
        let inferred = (spell_buffs.len() + generic_buff_kinds.len()).min(5) as u8;
        good = good.max(inferred);
    }
    (good, bad)
}

/// reads of one server creature (the rules through tsl-rules' view of the area
/// where a rule declines, the creature's stored field).
fn member(sim: &mut PlaySim, id: u32) -> Option<MemberIn> {
    let (mut rules, portrait) = member_rules(&mut sim.runner, id)?;
    if let Some(&count) = sim.redeemed_good_buffs_by_id.get(&id)
        && count > 0
    {
        rules.good_icons = rules.good_icons.max(count.min(5));
    } else if sim.redeemed_good_buffs > 0 && sim.runner.server.party.controlled_creature() == id {
        rules.good_icons = rules.good_icons.max(sim.redeemed_good_buffs.min(5));
    }
    Some(MemberIn { portrait, rules })
}

/// reads of one server creature over a runner (the HUD's, and the menu bar's update reads the same):
/// the numbers and flags, and the portrait.
pub fn member_rules(runner: &mut Runner, id: u32) -> Option<(hud_rules::Member, String)> {
    let (stored_max, stored_force_max, current, force_current, poisoned, party_member) = {
        let c = runner.server.area.as_ref()?.creature(ObjectId(id))?;
        let o = &c.data.object;
        let s = &c.data.stats.rules;
        let force = (s.current_force_points as u16).wrapping_add(s.force_points_bonus) as i16;
        (o.max_hp as i16, c.data.stats.force_points as i16, o.current_hit_points() as i16, force, c.data.effect_fields.poisoned != 0, c.data.party_member != 0)
    };
    let rules = tsl_sim::combat::with_creature_view(runner, id, |v| {
        use tsl_rules::Creatures;
        let c = ObjectId(id);
        let max = tsl_rules::creature::max_hit_points_virtual(v, c, true).ok();
        let cur = v.current_hit_points(c).ok();
        let fmax = tsl_rules::creature::max_force_points(v, c).ok();
        let dead = v.dead(c).ok();
        let debilitated = tsl_rules::stats::debilitated(v, c, false).ok();
        (max, cur, fmax, dead, debilitated)
    });
    let (max, cur, fmax, dead, debilitated) = rules.unwrap_or((None, None, None, None, None));
    let can_level_up = tsl_sim::levelup::can_level_up(runner, id).unwrap_or(false);
    let icons = effect_icon_counts_of(runner, id);
    let rules = hud_rules::Member {
        hp: (cur.unwrap_or(current), max.unwrap_or(stored_max)),
        force: (force_current, fmax.unwrap_or(stored_force_max)),
        poisoned,
        dead: dead.unwrap_or(false),
        party_member,
        can_level_up,
        // The client option "auto level up" (+8 bit 0) isn't set in redemption.
        auto_level: false,
        debilitated: debilitated.unwrap_or(false),
        good_icons: icons.0,
        bad_icons: icons.1,
    };
    Some((rules, portrait_of(runner, id)))
}

/// the quaternion code's w = ±1 shortcut the camera's projection takes: 1 in the game.
const SNAP: bool = true;

pub fn module_camera(camera: &Camera) -> AurCamera {
    let mut c = AurCamera::new();
    let q = camera.orientation();
    c.set_position(camera.position.into());
    c.set_orientation([q.w, q.x, q.y, q.z]);
    c.set_fov(camera.fov);
    c.set_clip(camera.near, camera.far);
    c
}

/// A world point through the module camera in GUI pixels (y down): hud_rules::camera_point, the
/// three camera calls GetReticlePoint make, 1 in front and 2 behind.
/// `fb` is the live 3D framebuffer viewport (matching the rendered aspect ratio), while `gui` is
/// the GUI manager's coordinate space (`self.size`).
pub(crate) fn camera_point(camera: &AurCamera, gui: (u32, u32), fb: (u32, u32), p: Vec3) -> Projected {
    let size = (gui.0 as i16, gui.1 as i16);
    let gl = [0, 0, fb.0.max(1) as i32, fb.1.max(1) as i32];
    match hud_rules::camera_point(camera, p.into(), gl, SNAP, size) {
        (1, [x, y, _]) => Projected::Front(x, y),
        (_, [x, y, _]) => Projected::Behind(x, y),
    }
}

/// What GetReticlePoint asks of a creature's models in the scene: the body (GetModel 0xff) is the
/// creature's instance, the head (0xfe) the model attached to it that has a "head_g" (the weapons
/// are the others); a node's world position is the instance's node transform's translation.
struct SceneModels<'a> {
    scene: &'a Scene,
    body: usize,
}

impl SceneModels<'_> {
    fn node_of(&self, i: usize, name: &str) -> Option<[f32; 3]> {
        let inst = self.scene.instances.get(i)?;
        let n = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name))?;
        inst.world.get(n).map(|m| m.w_axis.truncate().into())
    }

    fn head(&self) -> Option<usize> {
        let body = self.body;
        (0..self.scene.instances.len()).find(|&i| self.scene.instances[i].attach.is_some_and(|(b, _)| b == body) && self.node_of(i, "head_g").is_some())
    }
}

impl hud_rules::ReticleModels for SceneModels<'_> {
    fn model(&mut self, part: u8) -> bool {
        match part {
            0xff => self.body < self.scene.instances.len(),
            0xfe => self.head().is_some(),
            _ => false,
        }
    }

    fn node(&mut self, part: u8, name: &str) -> Option<[f32; 3]> {
        match part {
            0xff => self.node_of(self.body, name),
            0xfe => self.head().and_then(|h| self.node_of(h, name)),
            _ => None,
        }
    }
}

/// CSWCCreature::GetReticlePoint on the creature drawn as scene
#[inline]
fn hud_trace_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_HUD_TRACE").is_some())
}

/// instance `instance`: Nothing without a node, else the node projected through the module camera.
/// `TSL_HUD_TRACE=1` prints the node and the answer.
pub(crate) fn reticle(scene: &Scene, camera: &AurCamera, gui: (u32, u32), fb: (u32, u32), instance: usize) -> Projected {
    let mut models = SceneModels { scene, body: instance };
    let size = (gui.0 as i16, gui.1 as i16);
    let gl = [0, 0, fb.0.max(1) as i32, fb.1.max(1) as i32];
    let (side, point) = hud_rules::reticle_point(&mut models, camera, gl, SNAP, size);
    let answer = match (side, point) {
        (1, Some([x, y, _])) => Projected::Front(x, y),
        (_, Some([x, y, _])) => Projected::Behind(x, y),
        // Fallback for creatures/droids lacking both `head_g` and `rootdummy` nodes.
        _ => object_reticle(scene, camera, gui, fb, instance, false),
    };
    if hud_trace_enabled() {
        let attached: Vec<String> = (0..scene.instances.len()).filter(|&i| scene.instances[i].attach.is_some_and(|(b, _)| b == instance)).map(|i| scene.instances[i].model.name.clone()).collect();
        let name = scene.instances.get(instance).map_or("", |i| i.model.name.as_str());
        eprintln!("hud: GetReticlePoint of instance {instance} ({name}): side {side}, {answer:?}; attached {attached:?}");
    }
    answer
}

pub(crate) enum ObjectPoint {
    Node([f32; 3]),
    Centre,
}

pub(crate) fn object_point(scene: &Scene, instance: usize, corpse: bool) -> Option<ObjectPoint> {
    let models = SceneModels { scene, body: instance };
    scene.instances.get(instance)?;
    let node = if corpse { models.node_of(instance, "rootdummy") } else { None };
    Some(match node.or_else(|| models.node_of(instance, "lookathook")) {
        Some(p) => ObjectPoint::Node(p),
        None => ObjectPoint::Centre,
    })
}

/// GetReticlePoint on the door or placeable drawn as scene instance `instance`: its node
/// ([`object_point`]) through the module camera as hud_rules::camera_point (the same dotProd sides and
/// dispatch table projection, x and y times the GUI's size), else GetCenterPoint's answer (1 or 2 and the
/// centre's projection). `TSL_HUD_TRACE=1` prints which point it took.
pub(crate) fn object_reticle(scene: &Scene, camera: &AurCamera, gui: (u32, u32), fb: (u32, u32), instance: usize, corpse: bool) -> Projected {
    let answer = match object_point(scene, instance, corpse) {
        None => Projected::Nothing,
        Some(ObjectPoint::Node(p)) => camera_point(camera, gui, fb, Vec3::from(p)),
        Some(ObjectPoint::Centre) => match tsl_render::pick::gob_box(scene, instance) {
            // Gob::virtual method's box: virtual method's over the meshes' vertices (pick.rs `gob_box`).
            Some(bounds) => {
                let inst = &scene.instances[instance];
                let gl = [0, 0, fb.0.max(1) as i32, fb.1.max(1) as i32];
                let project = |p: [f32; 3]| camera.world_to_screen(p, true, gl, SNAP);
                let view = tsl_render::animbase::View {
                    position: if inst.out_of_place { [0.0; 3] } else { inst.placed.position },
                    orientation: if inst.out_of_place { [1.0, 0.0, 0.0, 0.0] } else { tsl_render::pick::gob_orientation(inst) },
                    bounds,
                    camera_position: camera.get_position(),
                    camera_orientation: camera.get_orientation(),
                    identity_shortcut: SNAP,
                    gui: (gui.0 as i16, gui.1 as i16),
                    project: &project,
                };
                match tsl_render::animbase::center_point(&view) {
                    (1, [x, y]) => Projected::Front(x, y),
                    (_, [x, y]) => Projected::Behind(x, y),
                }
            }
            None => Projected::Nothing,
        },
    };
    if hud_trace_enabled() {
        let name = scene.instances.get(instance).map_or("", |i| i.model.name.as_str());
        let how = match object_point(scene, instance, corpse) {
            Some(ObjectPoint::Node(p)) => format!("node at {:.2},{:.2},{:.2}", p[0], p[1], p[2]),
            Some(ObjectPoint::Centre) => "GetCenterPoint (no lookathook)".to_string(),
            None => "no instance".to_string(),
        };
        eprintln!("hud: GetReticlePoint of object instance {instance} ({name}): {how}, {answer:?}");
    }
    answer
}

#[allow(clippy::too_many_arguments)]
fn object_in(sim: &mut PlaySim, host: &crate::gui::ResHost, scene: &Scene, camera: &Camera, gui: (u32, u32), fb: (u32, u32), leader: Option<[f32; 3]>, id: u32) -> Option<TargetIn> {
    let o = crate::play_input::PlayInput::object(sim, id)?;
    let (corpse, placeable, is_trigger) = match &o.kind {
        tsl_render::pick::PickKind::Placeable { corpse, .. } => (*corpse, true, false),
        tsl_render::pick::PickKind::Door { .. } => (false, false, false),
        tsl_render::pick::PickKind::Trigger { trap: true, .. } => (false, false, true),
        // Creatures have target_in; loose items and non-trap triggers are not targeted.
        _ => return None,
    };
    let (hp, position, name, inventory) = {
        let thing = sim.runner.server.area.as_ref()?.get(ObjectId(id))?;
        let ob = thing.object();
        let hp = (ob.current_hit_points() as i32, ob.max_hp as i32);
        let (name, inventory, pos) = match thing {
            tsl_sim::Thing::Placeable(p) => {
                let search = tsl_world::rules::int_value(&sim.runner.server.rules, tsl_world::rules::Table::Placeables, p.appearance as i32, "UseSearch").unwrap_or(0);
                (crate::menu_data::loc_text(host, &p.loc_name), Some((p.has_inventory != 0, p.inventory.len() as u32, search)), Vec3::from(ob.position()))
            }
            tsl_sim::Thing::Door(d) => (crate::menu_data::loc_text(host, &d.loc_name), None, Vec3::from(ob.position())),
            tsl_sim::Thing::Trigger(tr) => {
                let mut name = crate::menu_data::loc_text(host, &tr.loc_name);
                if name.is_empty()
                    && let Some(strref) = tsl_world::rules::int_value(&sim.runner.server.rules, tsl_world::rules::Table::Traps, tr.trap_type as i32, "trapname")
                    && strref >= 0
                {
                    name = host.talk(strref as u32);
                }
                (name, None, o.position)
            }
            _ => return None,
        };
        (hp, pos, name, inventory)
    };
    let d2 = leader.map_or(0.0, |l| {
        let d = Vec3::from(l) - position;
        (((d.x * d.x) as f64 + (d.y * d.y) as f64) as f32 as f64 + (d.z * d.z) as f64) as f32
    });
    let module_camera = module_camera(camera);
    let reticle = if is_trigger {
        camera_point(&module_camera, gui, fb, position + Vec3::Z * 0.25)
    } else {
        match sim.instance_of_object(id) {
            Some(i) => object_reticle(scene, &module_camera, gui, fb, i, corpse),
            None => Projected::Nothing,
        }
    };
    let friendly = !tsl_render::pick::reticle_hostile(&o.kind);
    Some(TargetIn { id, name, hp, kind: TargetKind::Object, friendly, poisoned: false, d2, reticle, menu: reticle, placeable: if placeable { inventory } else { None } })
}

/// What UpdateIndicator and the target menu (or UpdateStickyTarget) read of creature `id`:
/// None without a camera or when the creature isn't in the area.
#[allow(clippy::too_many_arguments)]
fn target_in(sim: &mut PlaySim, scene: &Scene, camera: Option<&Camera>, gui: (u32, u32), fb: (u32, u32), pc: Option<u32>, leader: Option<[f32; 3]>, id: u32) -> Option<TargetIn> {
    let camera = camera?;
    let (hp, position, tag) = {
        let c = sim.runner.server.area.as_ref()?.creature(ObjectId(id))?;
        let o = &c.data.object;
        ((o.current_hit_points() as i32, o.max_hp as i32), Vec3::from(o.position()), o.tag.clone())
    };
    let name = gui_dialog::bytes_of(&tsl_sim::dialogue::display_name(&mut sim.runner, id));
    let max = tsl_sim::combat::with_creature_view(&mut sim.runner, id, |v| tsl_rules::creature::max_hit_points_virtual(v, ObjectId(id), true).ok()).flatten();
    let poisoned = sim.runner.server.area.as_ref()?.creature(ObjectId(id))?.data.effect_fields.poisoned != 0;
    // CSWCCreature::IsHostile: the client creature's is 2, which the server sets from
    // the creature's reputation toward the player (below 11: hostile).
    let friendly = match pc {
        Some(pc) => sim.runner.reputation(id, pc).is_none_or(|r| r >= 11),
        None => true,
    };
    let d2 = leader.map_or(0.0, |l| {
        let d = Vec3::from(l) - position;
        (((d.x * d.x) as f64 + (d.y * d.y) as f64) as f32 as f64 + (d.z * d.z) as f64) as f32
    });
    let instance = sim.instance_of(id);
    let module_camera = module_camera(camera);
    let reticle = match instance {
        Some(i) => reticle(scene, &module_camera, gui, fb, i),
        None => Projected::Nothing,
    };
    let anchor = hud_rules::menu_anchor(position.into(), &tag);
    let menu = camera_point(&module_camera, gui, fb, Vec3::from(anchor));
    Some(TargetIn { id, name, hp: (hp.0, max.map_or(hp.1, |m| m as i32)), kind: TargetKind::Creature, friendly, poisoned, d2, reticle, menu, placeable: None })
}

/// UpdateIndicator's switch on the object's type byte: a creature (5) as `target_in`, a door or placeable
/// (9, 10) as `object_in`; None without a camera or when the area has no such object.
#[allow(clippy::too_many_arguments)]
fn any_in(sim: &mut PlaySim, host: &crate::gui::ResHost, scene: &Scene, camera: Option<&Camera>, gui: (u32, u32), fb: (u32, u32), pc: Option<u32>, leader: Option<[f32; 3]>, id: u32) -> Option<TargetIn> {
    if sim.runner.creature_of(id).is_some() {
        return target_in(sim, scene, camera, gui, fb, pc, leader, id);
    }
    object_in(sim, host, scene, camera?, gui, fb, leader, id)
}

/// One frame's reads. `target` is the selected object (the client's, a simulation
/// id); `sticky` the sticky target (CSWGuiMainInterface, which ProcessInput's
/// mouse-over and soft-target search set: the input code's to feed). `host` names a door or placeable
/// (its LocName through the talk table).
#[allow(clippy::too_many_arguments)]
pub fn gather(sim: &mut PlaySim, host: &crate::gui::ResHost, scene: &Scene, camera: Option<&Camera>, gui: (u32, u32), fb: (u32, u32), target: Option<u32>, sticky: Option<u32>, paused: bool, combat: bool) -> FrameIn {
    let party = crate::menu_data::party(&sim.runner);
    let members = std::array::from_fn(|i| party.get(i).and_then(|&id| member(sim, id)));
    let pc = party.first().copied();
    let leader = pc.and_then(|id| sim.runner.server.area.as_ref()?.creature(ObjectId(id)).map(|c| c.data.object.position()));
    // CClientExoApp::GetCombatMode: the client's combat mode, which an attack, a
    // hostile slot and UpdateCombatMode set (play_input.rs).
    let target_id = target;
    let target = target.and_then(|id| any_in(sim, host, scene, camera, gui, fb, pc, leader, id));
    let sticky = sticky.and_then(|id| any_in(sim, host, scene, camera, gui, fb, pc, leader, id));
    let ask = match (target_id, leader) {
        (Some(t), Some(at)) => crate::hud_target::hostile_ask(sim, t, at),
        _ => None,
    };
    let leader_actions = crate::hud_actions::leader(sim, ask, host);
    let target_menu = match (target_id, pc) {
        (Some(t), Some(pc)) => crate::hud_target::menu(sim, host, pc, t, leader_actions.as_ref().map_or(&[][..], |l| &l.hostile[..])),
        _ => None,
    };
    FrameIn {
        members,
        party_count: party.len() as i32,
        paused,
        combat,
        solo_shown: party.len() > 1,
        // The party table's bit 0 (V and SetSoloMode set it in the simulation).
        solo: sim.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode),
        stealth: pc.is_some_and(|id| sim.runner.server.state(id).is_some_and(|s| s.perception.stealth_mode != 0)),
        target,
        leader,
        party_positions: {
            let mut pos: Vec<[f32; 3]> = party.iter().filter_map(|&id| sim.runner.server.area.as_ref()?.creature(ObjectId(id)).map(|c| c.data.object.position())).collect();
            if pos.is_empty()
                && let Some(p) = sim.position(sim.pc)
            {
                pos.push(p.into());
            }
            pos
        },
        camera_forward: camera.map_or([0.0, 1.0, 0.0], |c| c.forward().into()),
        // PopulateMenus' lists.
        leader_actions,
        // The sticky target: play_ui's, from `--drive sticky=TAG` or the input code's
        // hover.
        sticky,
        target_menu,
        // The labels are filled only while combat mode shows the queue (gui_hud.rs apply_queue), so nothing is worked out otherwise.
        queue: if combat { pc.map(|pc| queue_writes(sim, pc)).unwrap_or_default() } else { Vec::new() },
    }
}

/// Lightweight projection-only frame gather for `sync_hud` (post-camera-update target/sticky
/// reticle & minimap refresh): avoids recomputing member rules, action menus, or combat queue.
#[allow(clippy::too_many_arguments)]
pub fn gather_projections(sim: &mut PlaySim, host: &crate::gui::ResHost, scene: &Scene, camera: Option<&Camera>, gui: (u32, u32), fb: (u32, u32), target: Option<u32>, sticky: Option<u32>, combat: bool) -> FrameIn {
    let party = crate::menu_data::party(&sim.runner);
    let pc = party.first().copied();
    let leader = pc.and_then(|id| sim.runner.server.area.as_ref()?.creature(ObjectId(id)).map(|c| c.data.object.position()));
    let target = target.and_then(|id| any_in(sim, host, scene, camera, gui, fb, pc, leader, id));
    let sticky = sticky.and_then(|id| any_in(sim, host, scene, camera, gui, fb, pc, leader, id));
    let mut party_positions: Vec<[f32; 3]> = party.iter().filter_map(|&id| sim.runner.server.area.as_ref()?.creature(ObjectId(id)).map(|c| c.data.object.position())).collect();
    if party_positions.is_empty()
        && let Some(p) = sim.position(sim.pc)
    {
        party_positions.push(p.into());
    }
    FrameIn {
        members: [None, None, None],
        party_count: party.len() as i32,
        paused: false,
        combat,
        solo_shown: party.len() > 1,
        solo: false,
        stealth: false,
        target,
        leader,
        party_positions,
        camera_forward: camera.map_or([0.0, 1.0, 0.0], |c| c.forward().into()),
        leader_actions: None,
        sticky,
        target_menu: None,
        queue: Vec::new(),
    }
}

/// action_queue's `Rules` over the simulation: spells.2da's icon, feat.2da's
/// and the item's own (CSWSItem::GetIcon, through the player character's items).
struct SimRules<'a> {
    sim: &'a PlaySim,
    pc: u32,
}

impl action_queue::Rules for SimRules<'_> {
    fn spell_icon(&self, spell: u32) -> Option<String> {
        let s = self.sim.runner.server.rules.rule_tables.as_ref()?.level_rules.as_ref()?.spells.get(spell as usize)?;
        let end = s.icon.iter().position(|&b| b == 0).unwrap_or(s.icon.len());
        Some(String::from_utf8_lossy(&s.icon[..end]).to_ascii_lowercase())
    }

    fn feat_icon(&self, feat: u16) -> Option<String> {
        crate::hud_actions::feat_icon(self.sim, feat)
    }

    fn item_icon(&self, item: u32) -> Option<String> {
        let it = crate::menu_data::find_item(&self.sim.runner, self.pc, item)?;
        Some(crate::menu_data::item_icon(&self.sim.runner, it))
    }
}

fn round_item(a: &tsl_world::round::RoundAction) -> action_queue::RoundItem {
    action_queue::RoundItem { kind: a.kind, spell: a.cast.map_or(a.spell, |c| c.spell), feat: a.feat, item: a.raw.as_ref().map_or(0, |r| r[0x19]) }
}

fn queue_writes(sim: &mut PlaySim, pc: u32) -> Vec<action_queue::Write> {
    let Some(state) = sim.runner.server.state(pc) else { return Vec::new() };
    let actions: Vec<(u32, u32)> = state.actions.nodes.iter().map(|n| (n.kind, n.word(0))).collect();
    let Some(c) = sim.runner.server.area.as_ref().and_then(|a| a.creature(ObjectId(pc))) else { return Vec::new() };
    let round = &c.data.combat_round;
    let taken_kind = round.taken_kind();
    let has_combat = actions.iter().any(|&(k, _)| k == action_queue::kind::COMBAT);
    let taken = round
        .taken
        .as_ref()
        .map(round_item)
        .or_else(|| matches!(taken_kind, 1 | 6 | 7).then(|| action_queue::RoundItem { kind: taken_kind, ..Default::default() }));
    let mut queue = action_queue::Queue {
        actions,
        round_on: round.get(0xa84, 4) != 0,
        taken_kind,
        round: Some(round.actions.iter().map(round_item).collect()),
        taken,
        stance: None,
    };
    // Only the combat action's icon asks the stance (action_queue.rs `action_icon`): it is not worked out without that node.
    if has_combat {
        queue.stance = tsl_sim::combat::with_creature_view(&mut sim.runner, pc, |v| tsl_rules::versus::total_defense(v, ObjectId(pc)));
    }
    action_queue::fill(&SimRules { sim, pc }, &queue)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The module camera at the origin looking along +Y (Z up), 55 degrees of vertical field of view, a
    /// 1280x720 GUI: virtual method puts a point at `size / 2 + (height / 2) p / tan(fov / 2)` on each
    /// axis of the camera's frame (y up, then 1 - y over the height), and GetReticlePoint's dot products
    /// tell the side.
    fn looking_north() -> AurCamera {
        let mut c = Camera::new(Vec3::ZERO, 90.0, 0.0);
        c.fov = 55.0;
        module_camera(&c)
    }

    fn near(p: Projected, side: u8, x: f32, y: f32) {
        let (s, px, py) = match p {
            Projected::Front(a, b) => (1, a, b),
            Projected::Behind(a, b) => (2, a, b),
            Projected::Nothing => panic!("nothing"),
        };
        assert_eq!(s, side, "{p:?}");
        assert!((px - x).abs() < 0.01 && (py - y).abs() < 0.01, "{p:?} vs {x}, {y}");
    }

    #[test]
    fn the_module_camera_projects_as_vfunction11() {
        let c = looking_north();
        let gui = (1280, 720);
        // Straight ahead: the GUI's centre, in front.
        near(camera_point(&c, gui, gui, Vec3::new(0.0, 10.0, 0.0)), 1, 640.0, 360.0);
        // Up by tan(27.5 degrees) of the distance: the top edge (y counts down on the GUI).
        let t = 27.5f32.to_radians().tan();
        near(camera_point(&c, gui, gui, Vec3::new(0.0, 10.0, 10.0 * t)), 1, 640.0, 0.0);
        // Right (+X looking north) by the same: half the height right of the centre (the field of view is
        // vertical, so x moves by height / 2 too).
        near(camera_point(&c, gui, gui, Vec3::new(10.0 * t, 10.0, 0.0)), 1, 1000.0, 360.0);
        // Behind the camera's plane: side 2.
        assert!(matches!(camera_point(&c, gui, gui, Vec3::new(0.0, -10.0, 0.0)), Projected::Behind(..)));
    }

    #[test]
    fn camera_point_uses_framebuffer_aspect_into_gui_space() {
        let c = looking_north();
        let gui = (1280, 720);
        let fb_ultrawide = (2560, 1080); // 21.3:9 framebuffer while GUI manager stays 1280x720
        let t = 27.5f32.to_radians().tan();
        // A point at +10*t in X (1 half-height right of centre) lands at nx = 0.5 + (1080/2) / 2560 = 0.7109375,
        // which maps into GUI x = 0.7109375 * 1280 = 910.0 (not 1000.0 as a mismatched 1280x720 viewport gave).
        near(camera_point(&c, gui, fb_ultrawide, Vec3::new(10.0 * t, 10.0, 0.0)), 1, 910.0, 360.0);
        // Straight ahead stays dead-centre at any framebuffer aspect ratio.
        near(camera_point(&c, gui, fb_ultrawide, Vec3::new(0.0, 10.0, 0.0)), 1, 640.0, 360.0);
    }

    fn build_three_member_party_sim() -> (PlaySim, u32, u32, u32) {
        let mut server = tsl_sim::server::Server::blank_for_test();
        if let Some(tables) = server.rules.rule_tables.as_mut() {
            tables.experience = std::array::from_fn(|lvl| (lvl as u32) * (lvl as u32 + 1) * 500);
        }
        server.module.name = "202tel".to_string();
        server.module.entry_area = "202tel".to_string();
        let area_id = server.ids.allocate(false);
        let mut area = tsl_sim::server::SimArea::new(
            tsl_world::Area::new(area_id),
            tsl_walkmesh::test_mesh::two_rooms(),
        );
        let exile_id = server.ids.allocate(false);
        let kreia_id = server.ids.allocate(false);
        let atton_id = server.ids.allocate(false);
        for (oid, tag) in [(exile_id, b"".as_slice()), (kreia_id, b"kreia".as_slice()), (atton_id, b"atton".as_slice())] {
            let mut c = tsl_world::Creature::new(oid);
            c.object.tag = tag.to_vec();
            c.object.max_hp = 100;
            c.object.current_hp = 100;
            c.current_hit_points_read = 100;
            c.party_member = 1;
            c.stats.rules.class_count = 1;
            c.stats.rules.classes[0].class = 4;
            c.stats.rules.classes[0].level = 8;
            area.objects.insert(
                oid,
                tsl_sim::Thing::Creature(Box::new(tsl_sim::area::Creature {
                    data: c,
                    pathfind: tsl_walkmesh::Walker::new(oid.0, 0.4, 0.5, 1.8),
                })),
            );
            area.add_to_list(oid);
        }
        server.area = Some(area);
        server.party.creatures = vec![exile_id.0, kreia_id.0, atton_id.0];
        server.party.controlled = Some(exile_id.0);
        server.party.client_slots = vec![exile_id.0, kreia_id.0, atton_id.0];
        let runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let sim = PlaySim::for_test_runner(runner, exile_id.0, true);
        (sim, exile_id.0, kreia_id.0, atton_id.0)
    }

    #[test]
    fn redeemed_force_chain_buffs_show_on_exile_and_kreia_portraits_but_not_atton() {
        let (mut sim, exile_id, kreia_id, atton_id) = build_three_member_party_sim();

        // Simulate Exile casting Force Speed + Force Valor with Force Chain active onto Kreia.
        sim.redeemed_good_buffs = 2;
        sim.redeemed_good_buffs_by_id.insert(exile_id, 2);
        sim.redeemed_good_buffs_by_id.insert(kreia_id, 2);

        let exile = member(&mut sim, exile_id).expect("Exile member");
        let kreia = member(&mut sim, kreia_id).expect("Kreia member");
        let atton = member(&mut sim, atton_id).expect("Atton member");

        assert!(exile.rules.good_icons >= 2, "Exile portrait must display >= 2 blue up-arrows");
        assert!(kreia.rules.good_icons >= 2, "Kreia portrait must display >= 2 blue up-arrows via Force Chain");
        assert_eq!(atton.rules.good_icons, 0, "Atton portrait must remain at 0 (not Force-Chain bonded)");

        // Verify the HUD slot icon helper exposes those blue up-arrow counts directly for drawing.
        assert_eq!(
            hud_rules::member_icons(&exile.rules, hud_rules::member_flags(&exile.rules)),
            (2, 0),
            "exile.rules={:?}",
            exile.rules
        );
        assert_eq!(
            hud_rules::member_icons(&kreia.rules, hud_rules::member_flags(&kreia.rules)),
            (2, 0),
            "kreia.rules={:?}",
            kreia.rules
        );
        assert_eq!(
            hud_rules::member_icons(&atton.rules, hud_rules::member_flags(&atton.rules)),
            (0, 0),
            "atton.rules={:?}",
            atton.rules
        );
    }

    #[test]
    fn classic_effect_icon_counts_recognizes_force_speed_valor_and_ignores_debuffs() {
        let (mut sim, _exile_id, kreia_id, atton_id) = build_three_member_party_sim();

        // Apply authentic KOTOR II CGameEffect types (Force Speed = 0x1c, Valor = 0x24, Energy Res = 0x02)
        // on Kreia, and a SkillDecrease debuff (0x38 — previously misclassified as AttackIncrease!) on Atton.
        {
            let area = sim.runner.server.area.as_mut().unwrap();
            let Some(tsl_sim::Thing::Creature(kreia)) = area.objects.get_mut(&ObjectId(kreia_id)) else {
                panic!("kreia missing");
            };
            for (idx, (spell, kind)) in [(43, 0x1c), (46, 0x24), (27, 0x02)].into_iter().enumerate() {
                let mut e = tsl_rules::game_effect::GameEffect::new(1, 0);
                e.kind = kind;
                e.subtype = 1; // DURATION_TEMPORARY
                e.spell = spell;
                kreia.data.effects.push(tsl_world::effects::Effect { key: idx as u32 + 1, data: e });
            }
            let Some(tsl_sim::Thing::Creature(atton)) = area.objects.get_mut(&ObjectId(atton_id)) else {
                panic!("atton missing");
            };
            let mut debuff = tsl_rules::game_effect::GameEffect::new(1, 0);
            debuff.kind = 0x38; // EffectSkillDecrease — must NOT count as a good buff!
            debuff.subtype = 1;
            debuff.spell = 99;
            atton.data.effects.push(tsl_world::effects::Effect { key: 99, data: debuff });
        }

        assert_eq!(effect_icon_counts_of(&sim.runner, kreia_id), (3, 0));
        assert_eq!(effect_icon_counts_of(&sim.runner, atton_id), (0, 0));
    }
}
