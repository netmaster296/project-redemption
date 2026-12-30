//! Round-10 Missable Telos Polar Plateau Force Disturbance: **"The White Silence"** (`261tel`).
//!
//! 100% clean-room original writing and Rust implementation; zero retail KOTOR II files modified.
//!
//! ## Design & Canon Flow
//! - **Missable HK-50 Gate (`261tel`):** Nothing spawns while any of the 3 HK-50 hunter-killer
//!   droids (`HK501`, `HK502`, `HK503`, `appearance == 538`) still lives on the Polar Plateau.
//!   Once all 3 HK-50s are defeated (live via `on_creature_defeated` OR on reload), a quiet
//!   Force Disturbance Rift (`pr_261_rift`, template `pr_dist_rift`) materializes on a secluded,
//!   off-path eastern snow ridge at `[42.0, 24.0, 17.5330]` (97–115 m east of the Crash /
//!   Bao-Dur / Academy line, verified walkable `material 9` snow on `261teld`).
//! - **Meditation & Solo Snowscape Vision (`POLAR_VISION_CENTER = [400.0, 400.0, 120.0]`):**
//!   - Avellone-toned meditation dialogue (`pr_261_rift`): the Exile senses only something cold
//!     and fractured ahead in breathless white silence.
//!   - Accepting stashes the Exile's equipped mainhand/offhand weapons safely into party inventory
//!     (100% restored on victory, knockout, or reload — never lost!), preserves ALL Force powers
//!     and FP, teleports the Exile solo to `[400.0, 391.0, 120.0]` on a circular `r = 20 m`
//!     all-white snow plain (`pr_261_snow`), and manifests an unarmed pitch-blackened **Shadowed
//!     Figure** (`pr_261_shadow`, exact Atris `Appearance_Type = 629` = `P_AtrisBB`) wielding
//!     **Insanity (`31`)**, **Death Field (`11`)**, **Force Scream (`160`)**, and **Plague (`38`)**.
//! - **Resolution & Realization:**
//!   - Defeating `pr_261_shadow` restores the Exile's weapons, removes the shadow and rift,
//!     returns the Exile to `[40.0, 22.0, 17.6290]` on the plateau, grants **`+500 XP`** and
//!     permanent **`+5 Max FP`** (`PR_261_FP_GRANT`, idempotent), increments `PR_DISTURB_COUNT`
//!     (updating `PR_DISTURB_ALL` when `>= TOTAL_DISTURBANCES`), applies **ZERO alignment shift**,
//!     and plays a brief chilling realization monologue (`pr_261_after`, no LS/DS choices).
//!   - If the Exile falls inside the vision (`abort_polar_vision_on_ko`), the vision collapses
//!     safely: Exile wakes back on the plateau with weapons restored, `pr_261_shadow` is removed,
//!     and `PR_DISTURB_261TEL` resets to `1` so the player may retry or walk away.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Mutex;

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::disturbances::{
    GLOBAL_DISTURB_ALL, GLOBAL_DISTURB_COUNT, TOTAL_DISTURBANCES, exile_pc,
};
use crate::script::Runner;

// --- Persistent Globals (`<= 21` ASCII bytes for `GLOBALVARS.res`) ----------------------------------

/// Telos Polar Plateau (`261tel`) Disturbance state:
/// - `0`: untouched / HK-50s still alive
/// - `1`: all 3 HK-50s defeated -> rift & snowscape materialized
/// - `2`: Exile currently solo inside the endless white snowscape vision
/// - `3`: Shadowed Figure defeated, reward & realization completed
pub const GLOBAL_DISTURB_261TEL: &str = "PR_DISTURB_261TEL";
/// One-time guard global (`0`/`1`) tracking the Exile's permanent `+5 Max FP` reward.
pub const GLOBAL_261_FP_GRANT: &str = "PR_261_FP_GRANT";

pub const STATE_UNTOUCHED: u8 = 0;
pub const STATE_RIFT_SPAWNED: u8 = 1;
pub const STATE_IN_VISION: u8 = 2;
pub const STATE_RESOLVED: u8 = 3;

pub const XP_POLAR_RESOLVE: i32 = 500;
pub const POLAR_EXILE_BONUS_FP: u16 = 5;

// --- Coordinates, Tags, Templates, Dialogues & Scripts (`<= 16` ASCII bytes) ------------------------

/// Secluded eastern snow ridge on `261tel` (`room 261teld`, face 99, `material 9`, verified
/// walkable `Z = 17.5330`, 97–115 m off the Crash -> Bao-Dur -> Academy direct path).
pub const POLAR_RIFT_POS: [f32; 3] = [42.0, 24.0, 17.5330];
pub const POLAR_RIFT_BEARING: f32 = -FRAC_PI_2;
/// Safe return point beside the eastern snow ridge (`room 261teld`, face 99, verified walkable
/// `Z = 17.6290`, direct walkable line to `POLAR_RIFT_POS`).
pub const POLAR_RETURN_POS: [f32; 3] = [40.0, 22.0, 17.6290];
pub const POLAR_RETURN_YAW: f32 = 0.785;

/// Isolated endless all-white snowscape arena (`> 500 m` away & `> 100 m` above `261teld`).
pub const POLAR_VISION_CENTER: [f32; 3] = [400.0, 400.0, 120.0];
pub const POLAR_VISION_RADIUS: f32 = 20.0;
pub const POLAR_VISION_EXILE_POS: [f32; 3] = [400.0, 391.0, 120.0];
pub const POLAR_VISION_SHADOW_POS: [f32; 3] = [400.0, 407.0, 120.0];

pub const TAG_POLAR_RIFT: &[u8] = b"pr_261_rift";
pub const TAG_POLAR_SNOW: &[u8] = b"pr_261_snow";
pub const TAG_POLAR_SHADOW: &[u8] = b"pr_261_shadow";

pub const TPL_DIST_RIFT: &str = "pr_dist_rift";
pub const TPL_POLAR_SNOW: &str = "pr_261_snow";

pub const DLG_POLAR_RIFT: &str = "pr_261_rift";
pub const DLG_POLAR_AFTER: &str = "pr_261_after";

const S_OBJ_RIFT_USE: &str = "pr_261_ruse";
const S_ACT_MEDITATE: &str = "pr_261_med";
const S_ACT_AFTER_DONE: &str = "pr_261_done";

/// `placeables.2da` row `23` (`PLC_CompPnl`, matching `phase_c.rs` Disturbance Rift carrier).
const PLC_APP_COMP_PANEL: u32 = 23;
/// `appearance.2da` row `538` (`Droid_NPC_hk50`).
pub const APP_HK50: u16 = 538;
/// `appearance.2da` row `629` (`Party_NPC_Atris`, `P_AtrisBB`, full-body `modeltype = F`).
pub const APP_ATRIS_SHADOW: u16 = 629;

/// Verified retail `spells.2da` rows wielded by `pr_261_shadow`.
pub const SPELL_DEATH_FIELD: i32 = 11;
pub const SPELL_INSANITY: i32 = 31;
pub const SPELL_PLAGUE: i32 = 38;
pub const SPELL_FORCE_SCREAM: i32 = 160;

const SLOT_RIGHTWEAPON: u32 = 0x10;
const SLOT_LEFTWEAPON: u32 = 0x20;
const FACTION_HOSTILE_1: u32 = 1;
const FACTION_STANDARD_NEUTRAL: u32 = 5;

const SHADOW_MAX_HP: u32 = 260;
const SHADOW_MAX_FP: i16 = 260;

/// Session-side record of `(equipment_slot, item_object_id)` moved from Exile's hands into
/// `server.party.items` for the unarmed vision, so `restore_exile_weapons` re-equips the exact
/// original weapons cleanly (while the items themselves persist safely in party inventory even
/// across save/reload!).
static STASHED_WEAPONS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

// --- Globals & Utility Helpers ----------------------------------------------------------------------

fn ensure_number_global(runner: &mut Runner, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(runner: &mut Runner) {
    ensure_number_global(runner, GLOBAL_DISTURB_261TEL);
    ensure_number_global(runner, GLOBAL_261_FP_GRANT);
    ensure_number_global(runner, GLOBAL_DISTURB_COUNT);
    ensure_number_global(runner, GLOBAL_DISTURB_ALL);
}

pub fn get_global(runner: &Runner, name: &str) -> u8 {
    globals::get_value_number(&runner.server.globals, name.as_bytes()).1
}

pub fn set_global(runner: &mut Runner, name: &str, value: u8) {
    ensure_number_global(runner, name);
    globals::set_value_number(&mut runner.server.globals, name.as_bytes(), value);
}

/// True while the Exile is currently inside the solo Polar Plateau snowscape vision
/// (`PR_DISTURB_261TEL == 2`) — polled by `phase_a::active_solo_ring_bout_in_server` and
/// `redeemed_playtest.rs`.
pub fn is_polar_vision_active_in_server(server: &crate::server::Server) -> bool {
    globals::get_value_number(&server.globals, GLOBAL_DISTURB_261TEL.as_bytes()).1 == STATE_IN_VISION
}

pub fn is_polar_vision_active(runner: &Runner) -> bool {
    is_polar_vision_active_in_server(&runner.server)
}

fn active_module_lower(runner: &Runner) -> String {
    let m = if !runner.server.module.name.is_empty() {
        &runner.server.module.name
    } else {
        &runner.server.module.entry_area
    };
    m.trim().to_ascii_lowercase()
}

fn resref16(s: &str) -> [u8; 16] {
    let mut buf = [0u8; 16];
    let bytes = s.as_bytes();
    let n = bytes.len().min(16);
    for (dst, &b) in buf[..n].iter_mut().zip(&bytes[..n]) {
        *dst = b.to_ascii_lowercase();
    }
    buf
}

fn res(name: &str) -> Res {
    if name.is_empty() { [0; 16] } else { res_from_text(name.as_bytes()) }
}

fn loc_text(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn default_camera() -> Camera {
    Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    }
}

fn rlink(index: u32) -> Link {
    Link {
        active: [0; 16],
        index,
        params: [0; 5],
        active2: [0; 16],
        params2: [0; 5],
        not: 0,
        not2: 0,
        logic: 0,
        param_str: Vec::new(),
        param_str2: Vec::new(),
        display_inactive: Some(false),
    }
}

fn entry_node(text: &str, script: &str, replies: Vec<Link>) -> Node {
    let link_count = replies.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
        no_vo: 1,
        sound: [0; 16],
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: 0,
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: default_camera(),
        links: replies,
        link_count,
        source: 0,
    }
}

fn reply_node(text: &str, script: &str, entries: Vec<Link>) -> Node {
    let link_count = entries.len() as u32;
    Node {
        speaker: Vec::new(),
        text: loc_text(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
        no_vo: 1,
        sound: [0; 16],
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: 0,
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: default_camera(),
        links: entries,
        link_count,
        source: 0,
    }
}

fn wrap_dlg(starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let cycle = angle_cycle(&[0; 16]);
    Dlg {
        ok: true,
        stage: Stage::Done,
        links_loaded: true,
        camera_model: [0; 16],
        end_conversation: [0; 16],
        end_abort: [0; 16],
        skippable: 1,
        conversation_type: 0,
        computer_type: 0,
        ambient_track: [0; 16],
        unequip_items: 0,
        unequip_head_item: 0,
        animated_cut: 0,
        old_hit_check: 0,
        alien_race_owner: 0,
        delay_entry: 0,
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: starting.len() as u32,
        starting,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

fn find_creature_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn find_placeable_by_tag(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.list.iter().find_map(|&oid| match area.get(oid) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid.0),
        _ => None,
    })
}

fn remove_object(runner: &mut Runner, id: u32) {
    let oid = ObjectId(id);
    if let Some(area) = runner.server.area.as_mut() {
        area.objects.remove(&oid);
        area.list.retain(|&x| x != oid);
        area.statics.retain(|s| s.id != id);
    }
    runner.server.ai.remove(id);
    runner.server.states.remove(&id);
}

fn teleport_creature(runner: &mut Runner, id: u32, pos: [f32; 3], facing_rad: f32) {
    let orient = [facing_rad.cos(), facing_rad.sin(), 0.0];
    if let Some(area) = runner.server.area.as_mut() {
        area.set_position(ObjectId(id), pos.map(f32::to_bits), true);
        if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
            c.data.object.set_orientation(orient.map(f32::to_bits));
        }
    }
    runner.clear_all_actions(id, false);
}

// --- HK-50 Missable Gate ----------------------------------------------------------------------------

/// True when `c` is one of the 3 Telos Polar Plateau HK-50 assassin droids (`HK501`/`HK502`/`HK503`
/// or `appearance_type == 538`).
pub fn is_hk50_creature(c: &tsl_world::Creature) -> bool {
    if c.stats.appearance_type == APP_HK50 || c.appearance.appearance_type == APP_HK50 {
        return true;
    }
    let tag = String::from_utf8_lossy(&c.object.tag).to_ascii_lowercase();
    tag.starts_with("hk50") || tag.starts_with("n_hk50")
}

/// True while ANY HK-50 in `261tel` is still alive (`ignore_id` treats a just-slain HK-50 as dead).
fn any_hk50_alive_except(runner: &Runner, ignore_id: Option<u32>) -> bool {
    let Some(area) = runner.server.area.as_ref() else {
        return true;
    };
    area.objects.iter().any(|(&oid, thing)| {
        if ignore_id == Some(oid.0) {
            return false;
        }
        matches!(
            thing,
            Thing::Creature(c)
                if is_hk50_creature(&c.data) && (c.data.object.current_hit_points() as i32) > 0
        )
    })
}

pub fn any_hk50_alive(runner: &Runner) -> bool {
    any_hk50_alive_except(runner, None)
}

// --- Circular r=20m Snowscape Walkmesh (`POLAR_VISION_CENTER = [400.0, 400.0, 120.0]`) -------------

fn build_aabb_tree(
    faces: &[[u32; 3]],
    verts: &[[f32; 3]],
    indices: &[usize],
    z: f32,
    out: &mut Vec<tsl_formats::bwm::AabbNode>,
) -> i32 {
    let node_idx = out.len() as i32;
    if indices.len() == 1 {
        let f_idx = indices[0];
        let tri = faces[f_idx];
        let mut min = [f32::INFINITY, f32::INFINITY, z - 0.5];
        let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY, z + 0.5];
        for &vi in &tri {
            let v = verts[vi as usize];
            min[0] = min[0].min(v[0]);
            min[1] = min[1].min(v[1]);
            max[0] = max[0].max(v[0]);
            max[1] = max[1].max(v[1]);
        }
        out.push(tsl_formats::bwm::AabbNode {
            min,
            max,
            face: f_idx as i32,
            unknown: 4,
            split_axis: 0,
            children: [-1, -1],
        });
        return node_idx;
    }
    out.push(tsl_formats::bwm::AabbNode {
        min: [0.0; 3],
        max: [0.0; 3],
        face: -1,
        unknown: 4,
        split_axis: 0,
        children: [-1, -1],
    });
    let mid = indices.len() / 2;
    let left = build_aabb_tree(faces, verts, &indices[..mid], z, out);
    let right = build_aabb_tree(faces, verts, &indices[mid..], z, out);
    let lmin = out[left as usize].min;
    let lmax = out[left as usize].max;
    let rmin = out[right as usize].min;
    let rmax = out[right as usize].max;
    out[node_idx as usize] = tsl_formats::bwm::AabbNode {
        min: [lmin[0].min(rmin[0]), lmin[1].min(rmin[1]), z - 0.5],
        max: [lmax[0].max(rmax[0]), lmax[1].max(rmax[1]), z + 0.5],
        face: -1,
        unknown: 4,
        split_axis: if (lmax[0].max(rmax[0]) - lmin[0].min(rmin[0]))
            >= (lmax[1].max(rmax[1]) - lmin[1].min(rmin[1]))
        {
            1
        } else {
            2
        },
        children: [left, right],
    };
    node_idx
}

/// Appends the isolated circular `r = 20 m` snow floor (`material = 9` Snow/Carpet) centered at
/// [`POLAR_VISION_CENTER`] into a `261tel` walkmesh. Safe to call from both `tsl-sim` and
/// `tsl-render`'s `Area::load`; strictly idempotent.
pub fn append_polar_vision_walkmesh(walkmesh: &mut tsl_walkmesh::Area) {
    if walkmesh
        .rooms
        .iter()
        .any(|r| r.model.as_str().eq_ignore_ascii_case(TPL_POLAR_SNOW))
    {
        return;
    }
    let walkable_mask = walkmesh.materials.masks.walkable;
    let mat = if (walkable_mask & (1 << 9)) != 0 {
        9u32
    } else if walkable_mask != 0 {
        walkable_mask.trailing_zeros()
    } else {
        9u32
    };
    const SEGMENTS: usize = 24;
    let [cx, cy, z] = POLAR_VISION_CENTER;
    let r = POLAR_VISION_RADIUS;
    let mut vertices = Vec::with_capacity(SEGMENTS + 1);
    vertices.push([cx, cy, z]);
    for i in 0..SEGMENTS {
        let theta = (i as f32) * (TAU / SEGMENTS as f32);
        vertices.push([cx + r * theta.cos(), cy + r * theta.sin(), z]);
    }
    let mut faces = Vec::with_capacity(SEGMENTS);
    let mut adjacency = Vec::with_capacity(SEGMENTS);
    let mut edges = Vec::with_capacity(SEGMENTS);
    for i in 0..SEGMENTS {
        let vb = (i + 1) as u32;
        let vc = ((i + 1) % SEGMENTS + 1) as u32;
        faces.push([0, vb, vc]);
        let prev = (i + SEGMENTS - 1) % SEGMENTS;
        let next = (i + 1) % SEGMENTS;
        adjacency.push([(prev * 3 + 2) as i32, -1, (next * 3) as i32]);
        edges.push(tsl_formats::bwm::PerimeterEdge {
            edge: (i * 3 + 1) as u32,
            transition: -1,
        });
    }
    let materials = vec![mat; SEGMENTS];
    let normals = vec![[0.0, 0.0, 1.0]; SEGMENTS];
    let distances = vec![-z; SEGMENTS];
    let perimeters = vec![SEGMENTS as u32];
    let indices: Vec<usize> = (0..SEGMENTS).collect();
    let mut aabbs = Vec::with_capacity(SEGMENTS * 2);
    let aabb_root = build_aabb_tree(&faces, &vertices, &indices, z, &mut aabbs);

    let wm = tsl_formats::bwm::Walkmesh {
        mesh_type: tsl_formats::bwm::AREA_MESH,
        use_positions: [[0.0; 3]; 2],
        world_use_positions: [[0.0; 3]; 2],
        position: [0.0; 3],
        vertices,
        faces,
        materials,
        normals,
        distances,
        aabbs,
        aabb_root: aabb_root as u32,
        adjacency,
        edges,
        perimeters,
    };
    walkmesh.rooms.push(tsl_walkmesh::Room {
        model: tsl_formats::ResRef::new(TPL_POLAR_SNOW),
        position: [0.0; 3],
        walkmesh: Some(wm),
    });
}

fn ensure_polar_walkmesh(runner: &mut Runner) {
    if let Some(area) = runner.server.area.as_mut() {
        append_polar_vision_walkmesh(&mut area.walkmesh);
    }
}

// --- Weapon Stash & Restore (Unarmed Solo Vision, Zero Lost Gear!) ----------------------------------

/// Moves the Exile's equipped mainhand (`0x10`) and offhand (`0x20`) weapons safely into
/// `server.party.items` and remembers their `(slot, item_id)` for [`restore_exile_weapons`].
/// Keeps ALL Force powers, FP, armor, robes, gloves, belts, implants, and headgear untouched.
pub fn stash_exile_weapons(runner: &mut Runner) -> usize {
    let Some(exile) = exile_pc(runner) else {
        return 0;
    };
    let mut stowed: Vec<(u32, tsl_world::Item)> = Vec::new();
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        let mut kept = Vec::with_capacity(c.data.equipment.len());
        for (slot, item) in c.data.equipment.drain(..) {
            if slot == SLOT_RIGHTWEAPON || slot == SLOT_LEFTWEAPON {
                stowed.push((slot, item));
            } else {
                kept.push((slot, item));
            }
        }
        c.data.equipment = kept;
    }
    if stowed.is_empty() {
        return 0;
    }
    let count = stowed.len();
    if let Ok(mut rec) = STASHED_WEAPONS.lock() {
        for (slot, item) in stowed {
            let item_id = item.object.id.0;
            rec.retain(|&(s, _)| s != slot);
            rec.push((slot, item_id));
            runner.server.party.items.push(item);
        }
    }
    count
}

/// Restores any weapons previously stashed by [`stash_exile_weapons`] from `server.party.items`
/// directly back into the Exile's original mainhand/offhand equipment slots.
pub fn restore_exile_weapons(runner: &mut Runner) -> usize {
    let Some(exile) = exile_pc(runner) else {
        return 0;
    };
    let saved: Vec<(u32, u32)> = match STASHED_WEAPONS.lock() {
        Ok(mut rec) => rec.drain(..).collect(),
        Err(_) => return 0,
    };
    if saved.is_empty() {
        return 0;
    }
    let mut restored = 0usize;
    for (slot, item_id) in saved {
        let already_filled = runner
            .creature_of(exile)
            .is_some_and(|c| c.data.equipment.iter().any(|(s, _)| *s == slot));
        if already_filled {
            continue;
        }
        let Some(pos) = runner
            .server
            .party
            .items
            .iter()
            .position(|it| it.object.id.0 == item_id)
        else {
            continue;
        };
        let item = runner.server.party.items.remove(pos);
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.equipment.push((slot, item));
            restored += 1;
        } else {
            runner.server.party.items.push(item);
        }
    }
    restored
}

// --- Rewards (`+500 XP`, Permanent `+5 Max FP`, `PR_DISTURB_COUNT` / `PR_DISTURB_ALL`, 0 LS/DS) -----

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    if xp <= 0 {
        return;
    }
    let Some(exile) = exile_pc(runner) else {
        return;
    };
    let saved = runner.server.party.controlled;
    if saved.is_some_and(|c| c != exile) {
        runner.server.party.controlled = Some(exile);
    }
    let had_table = runner.server.party.table.is_some();
    let _ = runner.engine_call(
        "GiveXPToCreature",
        &[Value::Object(exile), Value::Int(xp)],
        owner,
    );
    runner.server.party.controlled = saved;
    if !had_table
        && let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.stats.experience = c.data.stats.experience.saturating_add(xp as u32);
    }
}

/// Grants the Exile permanent `+5 Max Force Points` strictly once (`PR_261_FP_GRANT == 0 -> 1`).
pub fn grant_polar_exile_max_fp_once(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_261_FP_GRANT) != 0 {
        return false;
    }
    let Some(exile) = exile_pc(runner) else {
        return false;
    };
    let granted = if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
    {
        c.data.bonus_force_points = c
            .data
            .bonus_force_points
            .saturating_add(u32::from(POLAR_EXILE_BONUS_FP));
        c.data.stats.rules.current_force_points = c
            .data
            .stats
            .rules
            .current_force_points
            .saturating_add(POLAR_EXILE_BONUS_FP as i16);
        true
    } else {
        false
    };
    if granted {
        set_global(runner, GLOBAL_261_FP_GRANT, 1);
    }
    granted
}

// --- Entity Spawners (`pr_261_snow`, `pr_261_rift`, `pr_261_shadow`) --------------------------------

fn spawn_placeable_internal(
    runner: &mut Runner,
    tag: &[u8],
    template: &str,
    display_name: &str,
    pos: [f32; 3],
    bearing_rad: f32,
    useable: bool,
    on_used_script: &str,
    conversation: &str,
    skip_collision: bool,
) -> bool {
    if find_placeable_by_tag(runner, tag).is_some() {
        return false;
    }
    let id = runner.server.ids.allocate(false);
    let mut p = tsl_world::Placeable::new(id);
    p.object.tag = tag.to_vec();
    p.template = resref16(template);
    p.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    p.appearance = PLC_APP_COMP_PANEL;
    p.object.set_position(pos.map(f32::to_bits), false);
    p.object
        .set_orientation([-bearing_rad.sin(), bearing_rad.cos(), 0.0].map(f32::to_bits));
    p.bearing = bearing_rad.to_bits();
    let angle = (tsl_world::object::yaw(p.object.orientation()) as f64 * crate::place::DEGREES) as f32;
    p.set_orientation(tsl_world::object::quaternion([0.0, 0.0, 1.0], angle));
    p.faction = FACTION_STANDARD_NEUTRAL;
    p.useable = u32::from(useable);
    p.has_inventory = 0;
    p.is_static = u32::from(!useable);
    p.object.plot = 1;
    p.object.max_hp = 500;
    p.object.current_hp = 500;
    if !conversation.is_empty() {
        p.conversation = resref16(conversation);
    }
    for slot in &mut p.scripts {
        slot.clear();
    }
    if !on_used_script.is_empty() {
        p.scripts[12] = on_used_script.as_bytes().to_vec();
    }
    runner.server.module.tags.add(&p.object.tag, id.0);
    let s = &mut runner.server;
    if let Some(area) = s.area.as_mut() {
        p.object.area = area.header.id;
        if skip_collision {
            area.objects.insert(id, Thing::Placeable(Box::new(p)));
            area.add_to_list(id);
        } else {
            let files = |n: &str, t: tsl_formats::ResType| s.resman.read(n, t).ok().flatten();
            area.place_placeable(p, &s.rules, &files);
        }
    }
    true
}

/// Spawns the snowscape backdrop (`pr_261_snow`) + circular snow walkmesh + eastern snow ridge
/// Force Disturbance Rift (`pr_261_rift`). Returns count of newly spawned entities.
fn spawn_polar_rift_and_snowscape(runner: &mut Runner) -> usize {
    ensure_polar_walkmesh(runner);
    let mut added = 0usize;
    if spawn_placeable_internal(
        runner,
        TAG_POLAR_SNOW,
        TPL_POLAR_SNOW,
        "The White Silence",
        POLAR_VISION_CENTER,
        0.0,
        false,
        "",
        "",
        true,
    ) {
        added += 1;
    }
    if get_global(runner, GLOBAL_DISTURB_261TEL) < STATE_RESOLVED
        && spawn_placeable_internal(
            runner,
            TAG_POLAR_RIFT,
            TPL_DIST_RIFT,
            "Disturbance in the Force",
            POLAR_RIFT_POS,
            POLAR_RIFT_BEARING,
            true,
            S_OBJ_RIFT_USE,
            DLG_POLAR_RIFT,
            false,
        )
    {
        added += 1;
    }
    added
}

/// Spawns the unarmed, pitch-blackened **Shadowed Figure** (`pr_261_shadow`, exact Atris
/// `Appearance_Type = 629` = `P_AtrisBB`) armed with **Insanity**, **Death Field**, **Force
/// Scream**, and **Plague** inside the endless white snowscape.
fn spawn_shadowed_figure(runner: &mut Runner) -> u32 {
    if let Some(existing) = find_creature_by_tag(runner, TAG_POLAR_SHADOW) {
        return existing;
    }
    let id = runner.server.ids.allocate(false);
    let mut c = tsl_world::Creature::new(id);
    c.object.tag = TAG_POLAR_SHADOW.to_vec();
    c.object
        .set_position(POLAR_VISION_SHADOW_POS.map(f32::to_bits), false);
    // Face South (`-Y`, toward the Exile at `[400.0, 391.0, 120.0]`).
    c.object
        .set_orientation([0.0f32, -1.0, 0.0].map(f32::to_bits));
    c.object.max_hp = SHADOW_MAX_HP;
    c.object.current_hp = SHADOW_MAX_HP;
    c.current_hit_points_read = SHADOW_MAX_HP as i16;
    c.object.plot = 0;
    c.stats.first_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, b"Shadowed Figure".to_vec())],
        fetched: false,
    };
    c.stats.is_pc = 0;
    c.player_created = 0;
    c.party_member = 0;
    c.commandable = 1;
    c.stats.interruptable = 1;
    c.stats.race = 6;
    c.stats.gender = 1; // Female (Atris silhouette)
    c.stats.faction = FACTION_HOSTILE_1;
    c.stats.good_evil = 10;
    c.stats.base_alignment = 10;
    c.stats.appearance_type = APP_ATRIS_SHADOW;
    c.appearance.appearance_type = APP_ATRIS_SHADOW;
    c.stats.head = 1;
    c.stats.duplicating_head = 0xff;
    c.stats.challenge_rating = 12.0f32.to_bits();
    c.multiplier_set = 0;
    c.stats.natural_ac = 4;
    c.stats.force_points = SHADOW_MAX_FP as u16;
    c.stats.rules.current_force_points = SHADOW_MAX_FP;
    c.stats.abilities = [14, 16, 14, 14, 18, 16];
    c.stats.rules.ability_modifiers = [2, 3, 2, 2, 4, 3];
    c.stats.rules.class_count = 1;
    c.stats.rules.classes[0].class = 5; // Jedi Consular
    c.stats.rules.classes[0].level = 12;
    c.stats.rules.classes[0].known[0] = vec![
        SPELL_INSANITY,
        SPELL_DEATH_FIELD,
        SPELL_FORCE_SCREAM,
        SPELL_PLAGUE,
    ];
    // Strictly UNARMED — empty equipment list!
    c.equipment.clear();
    for slot in &mut c.scripts {
        slot.clear();
    }
    // Standard KOTOR II combat AI scripts so Classic Combat also casts her 4 dark Force powers.
    c.scripts[0] = b"k_def_heartbt01".to_vec();
    c.scripts[1] = b"k_def_percept01".to_vec();
    c.scripts[3] = b"k_def_attacked01".to_vec();
    c.scripts[4] = b"k_def_damage01".to_vec();
    c.scripts[6] = b"k_def_endround01".to_vec();

    runner.server.register_creature(c, None);
    let state = runner.server.state_mut(id.0);
    state.spawned = true;
    state.commandable = true;
    runner.server.ai.set_level(id.0, 4);
    id.0
}

// --- Vision Lifecycle Transitions -------------------------------------------------------------------

/// Enters the solo 1-on-1 white snowscape vision: stashes Exile's weapons, ensures the snowscape
/// walkmesh & backdrop, teleports Exile solo to `[400.0, 391.0, 120.0]`, spawns hostile unarmed
/// `pr_261_shadow` at `[400.0, 407.0, 120.0]`, and sets `PR_DISTURB_261TEL = 2`.
pub fn enter_polar_vision(runner: &mut Runner) -> Option<u32> {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_DISTURB_261TEL) >= STATE_RESOLVED {
        return None;
    }
    let exile = exile_pc(runner)?;
    // Ensure Exile is the actively controlled creature so party stays back on the plateau.
    runner.server.party.controlled = Some(exile);
    ensure_polar_walkmesh(runner);
    let _ = spawn_polar_rift_and_snowscape(runner);
    stash_exile_weapons(runner);
    teleport_creature(runner, exile, POLAR_VISION_EXILE_POS, FRAC_PI_2);
    let shadow_id = spawn_shadowed_figure(runner);
    set_global(runner, GLOBAL_DISTURB_261TEL, STATE_IN_VISION);
    Some(shadow_id)
}

/// Resolves the Polar Plateau Force Disturbance when `pr_261_shadow` is defeated:
/// - Restores Exile's stashed weapons,
/// - Removes `pr_261_shadow` and extinguishes `pr_261_rift`,
/// - Returns Exile to `POLAR_RETURN_POS`,
/// - Sets `PR_DISTURB_261TEL = 3`, increments `PR_DISTURB_COUNT` (and `PR_DISTURB_ALL` at `>= 5`),
/// - Grants `+500 XP` + permanent `+5 Max FP` (`PR_261_FP_GRANT`, idempotent), ZERO alignment shift,
/// - Starts the chilling realization monologue (`pr_261_after`, zero LS/DS choices!).
fn resolve_polar_vision_victory(runner: &mut Runner) {
    ensure_globals(runner);
    let already_resolved = get_global(runner, GLOBAL_DISTURB_261TEL) >= STATE_RESOLVED;

    restore_exile_weapons(runner);
    if let Some(sid) = find_creature_by_tag(runner, TAG_POLAR_SHADOW) {
        remove_object(runner, sid);
    }
    if let Some(rid) = find_placeable_by_tag(runner, TAG_POLAR_RIFT) {
        remove_object(runner, rid);
    }
    if let Some(exile) = exile_pc(runner) {
        teleport_creature(runner, exile, POLAR_RETURN_POS, POLAR_RETURN_YAW);
    }

    if !already_resolved {
        set_global(runner, GLOBAL_DISTURB_261TEL, STATE_RESOLVED);
        let prev_count = get_global(runner, GLOBAL_DISTURB_COUNT);
        let new_count = prev_count.saturating_add(1);
        set_global(runner, GLOBAL_DISTURB_COUNT, new_count);
        if new_count >= TOTAL_DISTURBANCES {
            set_global(runner, GLOBAL_DISTURB_ALL, 1);
        }
        let exile = exile_pc(runner).unwrap_or(0);
        award_xp(runner, exile, XP_POLAR_RESOLVE);
        grant_polar_exile_max_fp_once(runner);
        register_dialogues(runner);
        if exile != 0 {
            start_polar_dialogue(runner, exile, exile, DLG_POLAR_AFTER);
        }
    }
}

fn start_polar_dialogue(runner: &mut Runner, owner: u32, speaker: u32, dlg_resref: &str) {
    let args = [
        Value::Object(speaker),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(1), // bIgnoreStartRange = TRUE
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::String(String::new()),
        Value::Int(0),
        Value::Int(-1),
        Value::Int(-1),
        Value::Int(0),
    ];
    let mut quiet = crate::script::Quiet;
    let started = crate::dialogue_start::action_start_conversation(runner, &mut quiet, owner, &args);
    if !matches!(started, crate::dialogue_start::Started::Queued) {
        let _ = crate::dialogue::start(runner, &mut quiet, owner, speaker, dlg_resref, 0);
    }
}

/// Fail-safe recovery if the Exile is knocked out inside the Polar Vision: wakes the Exile safely
/// back on the eastern snow ridge with all stashed weapons restored, removes `pr_261_shadow`, and
/// resets `PR_DISTURB_261TEL = 1` so the player can retry or walk away cleanly.
pub fn abort_polar_vision_on_ko(runner: &mut Runner) -> bool {
    ensure_globals(runner);
    if get_global(runner, GLOBAL_DISTURB_261TEL) != STATE_IN_VISION {
        return false;
    }
    if let Some(exile) = exile_pc(runner) {
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            let wake_hp = (c.data.object.max_hp / 2).max(1);
            c.data.object.current_hp = wake_hp;
            c.data.current_hit_points_read = wake_hp as i16;
        }
        restore_exile_weapons(runner);
        teleport_creature(runner, exile, POLAR_RETURN_POS, POLAR_RETURN_YAW);
    } else {
        restore_exile_weapons(runner);
    }
    if let Some(sid) = find_creature_by_tag(runner, TAG_POLAR_SHADOW) {
        remove_object(runner, sid);
    }
    set_global(runner, GLOBAL_DISTURB_261TEL, STATE_RIFT_SPAWNED);
    true
}

/// Intercepts Classic Combat death (`combat.rs::died`) if the Exile reaches 0 HP inside the Polar
/// Vision so they wake cleanly on the snow ridge instead of triggering Game Over.
pub fn try_abort_vision_on_exile_ko(runner: &mut Runner, dying_id: u32) -> bool {
    if !is_polar_vision_active(runner) {
        return false;
    }
    if exile_pc(runner) == Some(dying_id) {
        abort_polar_vision_on_ko(runner)
    } else {
        false
    }
}

// --- Defeat Hook (`phase_b::on_creature_defeated` + Redeemed Combat HK-50/Shadow Kills) -------------

/// Handles BOTH:
/// 1. Defeating the 3rd HK-50 on `261tel` -> immediately spawns the missable eastern ridge rift
///    (`pr_261_rift`) and snowscape (`pr_261_snow`) and sets `PR_DISTURB_261TEL = 1`!
/// 2. Defeating `pr_261_shadow` inside the snowscape -> resolves the vision cleanly!
pub fn on_creature_defeated(runner: &mut Runner, id: u32) {
    let Some((tag, is_hk50)) = runner
        .creature_of(id)
        .map(|c| (c.data.object.tag.clone(), is_hk50_creature(&c.data)))
    else {
        return;
    };
    if tag.eq_ignore_ascii_case(TAG_POLAR_SHADOW) {
        resolve_polar_vision_victory(runner);
        return;
    }
    if is_hk50 && active_module_lower(runner).eq_ignore_ascii_case("261tel") {
        ensure_globals(runner);
        if get_global(runner, GLOBAL_DISTURB_261TEL) == STATE_UNTOUCHED
            && !any_hk50_alive_except(runner, Some(id))
        {
            register_dialogues(runner);
            let _ = spawn_polar_rift_and_snowscape(runner);
            set_global(runner, GLOBAL_DISTURB_261TEL, STATE_RIFT_SPAWNED);
        }
    }
}

// --- Dialogues (`pr_261_rift` & `pr_261_after`) -----------------------------------------------------

/// Avellone-toned meditation dialogue at the secluded eastern snow ridge rift (Exile does NOT
/// know who waits inside — only something cold, hollow, and fractured ahead in white silence).
pub fn build_polar_rift_dlg() -> Dlg {
    let entries = vec![entry_node(
        "A seam of breathless white silence hangs above the wind-scoured snow. The storm around you does not touch it. Beyond the threshold lies something cold, hollow, and fractured -- waiting ahead in the pale dark, watching before you have even taken the step.",
        "",
        vec![rlink(0), rlink(1)],
    )];
    let replies = vec![
        reply_node("[Meditate on the disturbance]", S_ACT_MEDITATE, vec![]),
        reply_node("[Step back from the rift]", "", vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

/// Brief chilling post-victory realization monologue (ZERO Light/Dark options, ZERO alignment shift).
pub fn build_polar_after_dlg() -> Dlg {
    let entries = vec![
        entry_node(
            "The white plain collapses back into stinging wind and drifting snow. The shadowed shape is gone -- yet its cold lingers beneath your ribs like an echo of something that has not yet happened.",
            "",
            vec![rlink(0)],
        ),
        entry_node(
            "Whatever waited in that white silence did not come from the past. Some darkness is gathering ahead of you on this ice, wrapped in stillness and certainty, waiting for you to walk into its reach.",
            "",
            vec![rlink(1)],
        ),
    ];
    let replies = vec![
        reply_node("[Continue]", "", vec![rlink(1)]),
        reply_node("[Rise and move on]", S_ACT_AFTER_DONE, vec![]),
    ];
    wrap_dlg(vec![rlink(0)], entries, replies)
}

pub fn register_dialogues(runner: &mut Runner) {
    ensure_globals(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_POLAR_RIFT, build_polar_rift_dlg());
    d.register_custom_dlg(DLG_POLAR_AFTER, build_polar_after_dlg());
}

// --- Custom Object & Dialogue Script Dispatchers ----------------------------------------------------

pub fn run_custom_object_script(runner: &mut Runner, name: &str, self_object: u32) -> bool {
    if name != S_OBJ_RIFT_USE {
        return false;
    }
    register_dialogues(runner);
    let Some(speaker) = exile_pc(runner) else {
        return true;
    };
    start_polar_dialogue(runner, self_object, speaker, DLG_POLAR_RIFT);
    true
}

pub fn run_custom_dialogue_script(
    runner: &mut Runner,
    name: &str,
    _owner: u32,
) -> Option<Option<i32>> {
    match name {
        S_ACT_MEDITATE => {
            let _ = enter_polar_vision(runner);
            Some(None)
        }
        S_ACT_AFTER_DONE => Some(None),
        _ => None,
    }
}

// --- Module Entry / Save-Reload Hook (`phase_a::ensure_module_spawns`) ------------------------------

/// Runs idempotently on every area/save load:
/// - Retro-grants `+5 Max FP` if a save already has `PR_DISTURB_261TEL == 3` and `PR_261_FP_GRANT == 0`.
/// - On `261tel`: registers dialogues, appends the isolated snowscape walkmesh, enforces the strict
///   HK-50 gate (spawning NOTHING while any HK-50 lives), spawns `pr_261_rift` + `pr_261_snow` once
///   all 3 HK-50s are defeated, and cleanly recovers any save made mid-vision (`STATE_IN_VISION`).
pub fn ensure_module_hooks(runner: &mut Runner) -> usize {
    ensure_globals(runner);
    let state = get_global(runner, GLOBAL_DISTURB_261TEL);
    if state >= STATE_RESOLVED {
        let _ = grant_polar_exile_max_fp_once(runner);
    }
    if !active_module_lower(runner).eq_ignore_ascii_case("261tel") {
        return 0;
    }
    register_dialogues(runner);
    ensure_polar_walkmesh(runner);
    // Strip any save-loaded carrier `StaticBox` / `.pwk` from `pr_261_snow` so reloading a save
    // never places an invisible crate blocker at the center of the snowscape `[400, 400, 120]`.
    if let Some(snow_id) = find_placeable_by_tag(runner, TAG_POLAR_SNOW)
        && let Some(area) = runner.server.area.as_mut()
    {
        area.remove_static_box(ObjectId(snow_id));
        area.walkmeshes.remove(&ObjectId(snow_id));
    }

    match state {
        STATE_UNTOUCHED => {
            // Strict missable HK-50 gate: spawn NOTHING until all 3 HK-50s are defeated!
            if any_hk50_alive(runner) {
                return 0;
            }
            let added = spawn_polar_rift_and_snowscape(runner);
            set_global(runner, GLOBAL_DISTURB_261TEL, STATE_RIFT_SPAWNED);
            added
        }
        STATE_RIFT_SPAWNED => spawn_polar_rift_and_snowscape(runner),
        STATE_IN_VISION => {
            // Reloaded mid-vision: ensure snowscape + shadow exist cleanly (or recover to ridge).
            let added = spawn_polar_rift_and_snowscape(runner);
            if find_creature_by_tag(runner, TAG_POLAR_SHADOW).is_none() {
                let _ = abort_polar_vision_on_ko(runner);
            }
            added
        }
        _ => {
            // Already resolved: ensure rift & shadow are cleaned up cleanly.
            if let Some(sid) = find_creature_by_tag(runner, TAG_POLAR_SHADOW) {
                remove_object(runner, sid);
            }
            if let Some(rid) = find_placeable_by_tag(runner, TAG_POLAR_RIFT) {
                remove_object(runner, rid);
            }
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Server;

    fn retail_game_dir() -> Option<std::path::PathBuf> {
        [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists())
    }

    fn equip_test_weapon(runner: &mut Runner, exile: u32, slot: u32, tag: &[u8]) -> u32 {
        let id = runner.server.ids.allocate(false);
        let mut item = tsl_world::Item::new(id);
        item.object.tag = tag.to_vec();
        item.base_item = 8; // Lightsaber
        if let Some(Thing::Creature(c)) = runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(exile)))
        {
            c.data.equipment.push((slot, item));
        }
        id.0
    }

    fn add_test_exile(runner: &mut Runner) -> u32 {
        if let Some(existing) = exile_pc(runner) {
            return existing;
        }
        let id = runner.server.ids.allocate(false);
        let mut pc = tsl_world::Creature::new(id);
        pc.object.tag = b"exile_pc".to_vec();
        pc.object.max_hp = 120;
        pc.object.current_hp = 120;
        pc.current_hit_points_read = 120;
        pc.stats.is_pc = 1;
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.good_evil = 50;
        pc.stats.force_points = 80;
        pc.stats.rules.current_force_points = 80;
        pc.stats.rules.class_count = 1;
        pc.stats.rules.classes[0].class = 4;
        pc.stats.rules.classes[0].level = 10;
        runner.server.register_creature(pc, None);
        runner.server.party.creatures.push(id.0);
        runner.server.party.controlled = Some(id.0);
        id.0
    }

    #[test]
    fn polar_vision_dialogues_and_identifiers_are_ascii_and_within_limits() {
        for g in [GLOBAL_DISTURB_261TEL, GLOBAL_261_FP_GRANT] {
            assert!(g.len() <= 21, "global {g} exceeds 21 bytes");
        }
        for s in [
            TPL_DIST_RIFT,
            TPL_POLAR_SNOW,
            DLG_POLAR_RIFT,
            DLG_POLAR_AFTER,
            S_OBJ_RIFT_USE,
            S_ACT_MEDITATE,
            S_ACT_AFTER_DONE,
        ] {
            assert!(s.len() <= 16, "resref {s} exceeds 16 bytes");
        }
        for (name, dlg) in [
            (DLG_POLAR_RIFT, build_polar_rift_dlg()),
            (DLG_POLAR_AFTER, build_polar_after_dlg()),
        ] {
            assert!(dlg.ok && dlg.stage == Stage::Done);
            for (i, e) in dlg.entries.iter().enumerate() {
                let txt = String::from_utf8_lossy(&e.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} E{i} non-ASCII: {txt}");
            }
            for (i, r) in dlg.replies.iter().enumerate() {
                let txt = String::from_utf8_lossy(&r.text.as_ref().unwrap().strings[0].1);
                assert!(txt.is_ascii(), "{name} R{i} non-ASCII: {txt}");
                // Realization dialogue must NEVER have Light Side / Dark Side choices!
                if name == DLG_POLAR_AFTER {
                    let lo = txt.to_ascii_lowercase();
                    assert!(!lo.contains("light side") && !lo.contains("dark side"));
                }
            }
        }
    }

    #[test]
    fn live_261tel_hk50_gate_meditation_unarmed_stash_victory_and_ko_recovery() {
        let Some(game) = retail_game_dir() else { return };
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let server = Server::load_module(&game, "261tel").expect("load 261tel");
        let mut r = Runner::new(server, defs);
        let exile = add_test_exile(&mut r);

        // 1. Fresh 261tel has all 3 living HK-50s -> ensure_module_hooks MUST spawn ZERO rift!
        let hk50s: Vec<u32> = r
            .server
            .area
            .as_ref()
            .unwrap()
            .objects
            .iter()
            .filter_map(|(&oid, t)| {
                matches!(t, Thing::Creature(c) if is_hk50_creature(&c.data)).then_some(oid.0)
            })
            .collect();
        assert_eq!(hk50s.len(), 3, "261tel must have all 3 vanilla HK-50 droids");
        assert!(any_hk50_alive(&r));
        assert_eq!(ensure_module_hooks(&mut r), 0);
        assert!(
            find_placeable_by_tag(&r, TAG_POLAR_RIFT).is_none(),
            "rift must NOT spawn while HK-50s live"
        );
        assert_eq!(get_global(&r, GLOBAL_DISTURB_261TEL), STATE_UNTOUCHED);

        // 2. Defeating HK-50 #1 and #2 still spawns NOTHING; defeating #3 spawns rift + snowscape!
        for (idx, &hk_id) in hk50s.iter().enumerate() {
            if let Some(Thing::Creature(c)) = r
                .server
                .area
                .as_mut()
                .unwrap()
                .objects
                .get_mut(&ObjectId(hk_id))
            {
                c.data.object.current_hp = 0;
                c.data.current_hit_points_read = 0;
            }
            on_creature_defeated(&mut r, hk_id);
            if idx < 2 {
                assert!(
                    find_placeable_by_tag(&r, TAG_POLAR_RIFT).is_none(),
                    "rift must stay hidden until ALL 3 HK-50s fall (after #{})",
                    idx + 1
                );
            } else {
                assert!(
                    find_placeable_by_tag(&r, TAG_POLAR_RIFT).is_some(),
                    "rift must spawn immediately when the 3rd HK-50 falls"
                );
                assert!(find_placeable_by_tag(&r, TAG_POLAR_SNOW).is_some());
                assert_eq!(get_global(&r, GLOBAL_DISTURB_261TEL), STATE_RIFT_SPAWNED);
            }
        }

        // Verify rift and snowscape sit cleanly grounded on walkable 261tel / vision walkmeshes.
        {
            let area = r.server.area.as_ref().unwrap();
            let rift_pt = [POLAR_RIFT_POS[0], POLAR_RIFT_POS[1], POLAR_RIFT_POS[2] + 0.3];
            assert!(area.walkmesh.position_walkable(rift_pt).unwrap_or(false));
            let (rz, _) = area.walkmesh.compute_height(rift_pt, true, None).unwrap();
            assert!((POLAR_RIFT_POS[2] - rz).abs() < 0.05);

            for pt in [POLAR_VISION_CENTER, POLAR_VISION_EXILE_POS, POLAR_VISION_SHADOW_POS] {
                let probe = [pt[0], pt[1], pt[2] + 0.3];
                assert!(
                    area.walkmesh.position_walkable(probe).unwrap_or(false),
                    "snowscape point {pt:?} must be walkable"
                );
                let (wz, _) = area.walkmesh.compute_height(probe, true, None).unwrap();
                assert!((wz - POLAR_VISION_CENTER[2]).abs() < 0.02);
            }
        }

        // 3. Equip mainhand + offhand weapons on Exile -> meditate into vision -> weapons stashed,
        //    solo bout flag active, unarmed Atris shadow spawned with all 4 dark Force powers!
        let main_id = equip_test_weapon(&mut r, exile, SLOT_RIGHTWEAPON, b"exile_main_saber");
        let off_id = equip_test_weapon(&mut r, exile, SLOT_LEFTWEAPON, b"exile_off_saber");
        run_custom_dialogue_script(&mut r, S_ACT_MEDITATE, 0);

        assert_eq!(get_global(&r, GLOBAL_DISTURB_261TEL), STATE_IN_VISION);
        assert!(crate::phase_a::active_solo_ring_bout_in_server(&r.server));
        assert!(
            r.creature_of(exile)
                .unwrap()
                .data
                .equipment
                .iter()
                .all(|(s, _)| *s != SLOT_RIGHTWEAPON && *s != SLOT_LEFTWEAPON),
            "Exile must enter the Polar Vision unarmed"
        );
        assert!(r.server.party.items.iter().any(|it| it.object.id.0 == main_id));
        assert!(r.server.party.items.iter().any(|it| it.object.id.0 == off_id));

        let sid = find_creature_by_tag(&r, TAG_POLAR_SHADOW).expect("Shadowed Figure spawned");
        let shadow = &r.creature_of(sid).unwrap().data;
        assert_eq!(shadow.stats.appearance_type, APP_ATRIS_SHADOW);
        assert!(shadow.equipment.is_empty(), "Shadowed Figure must be strictly unarmed");
        assert_eq!(shadow.stats.faction, FACTION_HOSTILE_1);
        for sp in [SPELL_INSANITY, SPELL_DEATH_FIELD, SPELL_FORCE_SCREAM, SPELL_PLAGUE] {
            assert!(
                shadow.stats.rules.classes[0].known[0].contains(&sp),
                "Shadowed Figure must know spell {sp}"
            );
        }

        // 4. Knockout recovery fail-safe: Classic KO intercept ignores non-Exile IDs, intercepts
        //    Exile KO, restores weapons, removes shadow, and resets state=1 for retry!
        assert!(!try_abort_vision_on_exile_ko(&mut r, sid));
        assert!(try_abort_vision_on_exile_ko(&mut r, exile));
        assert_eq!(get_global(&r, GLOBAL_DISTURB_261TEL), STATE_RIFT_SPAWNED);
        assert!(find_creature_by_tag(&r, TAG_POLAR_SHADOW).is_none());
        assert!(find_placeable_by_tag(&r, TAG_POLAR_RIFT).is_some(), "rift stays for retry");
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id.0 == main_id));
        assert!(r.creature_of(exile).unwrap().data.equipment.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id.0 == off_id));

        // 5. Re-enter vision & defeat pr_261_shadow -> +500 XP, +5 Max FP, 0 alignment change,
        //    weapons restored, PR_DISTURB_COUNT += 1 (and PR_DISTURB_ALL flips at TOTAL_DISTURBANCES),
        //    idempotent on re-call!
        set_global(&mut r, GLOBAL_DISTURB_COUNT, TOTAL_DISTURBANCES - 1);
        let align0 = r.creature_of(exile).unwrap().data.stats.good_evil;
        let xp0 = r.creature_of(exile).unwrap().data.stats.experience;
        let fp0 = r.creature_of(exile).unwrap().data.bonus_force_points;
        let count0 = get_global(&r, GLOBAL_DISTURB_COUNT);

        run_custom_dialogue_script(&mut r, S_ACT_MEDITATE, 0);
        let sid2 = find_creature_by_tag(&r, TAG_POLAR_SHADOW).expect("Shadowed Figure re-spawned");
        on_creature_defeated(&mut r, sid2);

        assert_eq!(get_global(&r, GLOBAL_DISTURB_261TEL), STATE_RESOLVED);
        assert_eq!(get_global(&r, GLOBAL_261_FP_GRANT), 1);
        assert_eq!(get_global(&r, GLOBAL_DISTURB_COUNT), count0 + 1);
        assert_eq!(get_global(&r, GLOBAL_DISTURB_ALL), 1);
        assert!(find_creature_by_tag(&r, TAG_POLAR_SHADOW).is_none());
        assert!(find_placeable_by_tag(&r, TAG_POLAR_RIFT).is_none());
        let ex_data = &r.creature_of(exile).unwrap().data;
        assert_eq!(ex_data.stats.good_evil, align0, "ZERO alignment shift allowed!");
        assert_eq!(ex_data.stats.experience, xp0 + XP_POLAR_RESOLVE as u32);
        assert_eq!(ex_data.bonus_force_points, fp0 + u32::from(POLAR_EXILE_BONUS_FP));
        assert!(ex_data.equipment.iter().any(|(s, it)| *s == SLOT_RIGHTWEAPON && it.object.id.0 == main_id));
        assert!(ex_data.equipment.iter().any(|(s, it)| *s == SLOT_LEFTWEAPON && it.object.id.0 == off_id));

        // Idempotent re-entry & retro-grant check:
        assert_eq!(ensure_module_hooks(&mut r), 0);
        assert!(!grant_polar_exile_max_fp_once(&mut r));
        assert_eq!(
            r.creature_of(exile).unwrap().data.bonus_force_points,
            fp0 + u32::from(POLAR_EXILE_BONUS_FP)
        );
    }
}
