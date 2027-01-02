//! Environment Overhaul Loader (`pack/env_models.toml` + `pack/redeemed_anim.toml`),
//! Universal Pack Auto-Mount, and Planetary Sky Dome Injection (M4).
//!
//! - Parses `pack/env_models.toml` (`[models]` + `[nar_models]`) and merges `pack/redeemed_anim.toml`
//!   (`[models]`, taking priority for custom `pr_*` Phase A–D assets like `pr_dist_rift`) via
//!   `crate::discover_pack_dir()`.
//! - Enforces R4 asset filters so character, creature, door, item, swoop, or space models are
//!   never swapped by environment overrides, and `use_tweak_color != 0` placeables stay vanilla.
//! - Replaces vanilla `*sb` / `301narn` / `601dane` / `*_sky*` / `*_stars*` skyboxes with
//!   dedicated high-resolution per-planet panoramic sky domes (`pack/textures/pr_sky_*.png`)
//!   driven by `Area::lighting.sky_dome`.
//! - Respects `PR_VANILLA_LIGHTING=1` for pure 1:1 vanilla comparisons.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glam::Vec3;
use tsl_formats::texture::{PixelFormat, Texture};
use tsl_formats::txi::Txi;

use crate::area::{Area, ObjectKind, Placed};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::{LoadedTexture, Resources};
use crate::scene::{Blend, Geometry, Material, Scene};
use crate::texture_upgrade::{build_rgba_mip_chain, is_character_model};

const BLOCKED_ENV_PREFIXES: &[&str] = &[
    "dor_",
    "swp_",
    "pr_swp",
    "sc_",
    "g_i_",
    "i_",
];

/// Returns `true` if `key` is permitted as an environment/Nar Shaddaa prop override in
/// `pack/env_models.toml` (never characters, heads, weapons, doors, items, or vehicles).
pub fn is_allowed_env_override_key(key: &str) -> bool {
    let low = key.trim().to_ascii_lowercase();
    if low.is_empty() || is_character_model(&low) {
        return false;
    }
    if BLOCKED_ENV_PREFIXES.iter().any(|p| low.starts_with(p)) {
        return false;
    }
    low.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_table_section(
    doc: &toml_edit::DocumentMut,
    section: &str,
    pack_dir: &Path,
    out: &mut HashMap<String, PathBuf>,
) {
    let Some(table) = doc.get(section).and_then(|item| item.as_table()) else {
        return;
    };
    for (k, v) in table.iter() {
        let Some(rel) = v.as_str() else { continue };
        let key = k.trim().to_ascii_lowercase();
        if !is_allowed_env_override_key(&key) {
            continue;
        }
        let rel_trimmed = rel.trim().replace('\\', "/");
        if rel_trimmed.is_empty() || rel_trimmed.starts_with('/') || rel_trimmed.contains("..") {
            continue;
        }
        let full = pack_dir.join(&rel_trimmed);
        if full.is_file() {
            out.insert(key, full);
        }
    }
}

/// Declarative `[[room_replacements]]` entry in `pack/env_models.toml` that hides named baked
/// submeshes inside matching room models (e.g. *Ebon Hawk* seats/hull/security console or
/// planetary landed ships) and spawns a clean-room PBR `.glb` anchor at exact room coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomReplacement {
    pub resref: String,
    pub file: PathBuf,
    pub room: Option<String>,
    pub room_suffix: Option<String>,
    pub modules: Vec<String>,
    pub hide_nodes: Vec<String>,
    pub offset: [f32; 3],
    pub yaw_deg: f32,
    /// Optional solid GLB-local oriented obstacle boxes `[cx, cy, hx, hy, local_yaw_deg, z_min, z_max]`
    /// registered as non-saved synthetic walkmesh colliders in `SimArea::extra_colliders`.
    pub colliders: Vec<[f32; 7]>,
}

fn toml_f32(item: &toml_edit::Item) -> Option<f32> {
    item.as_float()
        .map(|v| v as f32)
        .or_else(|| item.as_integer().map(|v| v as f32))
}

fn toml_str_list(table: &toml_edit::Table, key: &str) -> Vec<String> {
    let Some(arr) = table.get(key).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Parses `[[room_replacements]]` array-of-tables from `env_models.toml`, validating keys and
/// checking that each referenced `.glb` exists under `pack_dir`.
pub fn parse_room_replacements_toml(toml_text: &str, pack_dir: &Path) -> Vec<RoomReplacement> {
    let mut out = Vec::new();
    let Ok(doc) = toml_text.parse::<toml_edit::DocumentMut>() else {
        return out;
    };
    let Some(tables) = doc
        .get("room_replacements")
        .and_then(|item| item.as_array_of_tables())
    else {
        return out;
    };
    for table in tables.iter() {
        let Some(resref_raw) = table.get("resref").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(file_raw) = table.get("file").and_then(|v| v.as_str()) else {
            continue;
        };
        let resref = resref_raw.trim().to_ascii_lowercase();
        if !is_allowed_env_override_key(&resref) {
            continue;
        }
        let rel = file_raw.trim().replace('\\', "/");
        if rel.is_empty() || rel.starts_with('/') || rel.contains("..") {
            continue;
        }
        let full = pack_dir.join(&rel);
        if !full.is_file() {
            continue;
        }
        let room = table
            .get("room")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let room_suffix = table
            .get("room_suffix")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let modules = toml_str_list(table, "modules");
        if room.is_none() && room_suffix.is_none() && modules.is_empty() {
            continue;
        }
        let hide_nodes = toml_str_list(table, "hide_nodes");
        let offset = table
            .get("offset")
            .and_then(|v| v.as_array())
            .filter(|a| a.len() == 3)
            .and_then(|a| {
                let x = a.get(0).and_then(|v| v.as_float().map(|f| f as f32).or_else(|| v.as_integer().map(|i| i as f32)))?;
                let y = a.get(1).and_then(|v| v.as_float().map(|f| f as f32).or_else(|| v.as_integer().map(|i| i as f32)))?;
                let z = a.get(2).and_then(|v| v.as_float().map(|f| f as f32).or_else(|| v.as_integer().map(|i| i as f32)))?;
                Some([x, y, z])
            })
            .unwrap_or([0.0, 0.0, 0.0]);
        let yaw_deg = table.get("yaw_deg").and_then(toml_f32).unwrap_or(0.0);
        let mut colliders = Vec::new();
        if let Some(arr) = table.get("colliders").and_then(|v| v.as_array()) {
            for item in arr.iter() {
                if let Some(b) = item.as_array()
                    && b.len() == 7
                {
                    let vals: Option<Vec<f32>> = (0..7)
                        .map(|k| b.get(k).and_then(|v| v.as_float().map(|f| f as f32).or_else(|| v.as_integer().map(|i| i as f32))))
                        .collect();
                    if let Some(v) = vals {
                        colliders.push([v[0], v[1], v[2], v[3], v[4], v[5], v[6]]);
                    }
                }
            }
        }
        out.push(RoomReplacement {
            resref,
            file: full,
            room,
            room_suffix,
            modules,
            hide_nodes,
            offset,
            yaw_deg,
            colliders,
        });
    }
    out
}

/// Discovers `pack/env_models.toml` and returns all valid `[[room_replacements]]` entries
/// (empty when `PR_VANILLA_LIGHTING=1` or absent).
pub fn load_room_replacements() -> Vec<RoomReplacement> {
    if vanilla_lighting_override_disabled() {
        return Vec::new();
    }
    let Some(pack_dir) = crate::discover_pack_dir() else {
        return Vec::new();
    };
    let mut out = if let Ok(text) = std::fs::read_to_string(pack_dir.join("env_models.toml")) {
        parse_room_replacements_toml(text.trim_start_matches('\u{feff}'), &pack_dir)
    } else {
        Vec::new()
    };
    let mut seen: std::collections::HashSet<(String, Option<String>, i32, i32, i32)> = out
        .iter()
        .map(|r| {
            (
                r.resref.clone(),
                r.room.clone(),
                (r.offset[0] * 100.0).round() as i32,
                (r.offset[1] * 100.0).round() as i32,
                (r.offset[2] * 100.0).round() as i32,
            )
        })
        .collect();
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = pack_dir.parent() {
        search_dirs.push(parent.join("tools").join("assets"));
    }
    search_dirs.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tools")
            .join("assets"),
    );
    for frag in [
        "telos_overhaul_env_models_fragment.toml",
        "telos_polar_academy_262tel.toml",
        "peragus_harbinger_overhaul_fragment.toml",
        "nar_shaddaa_overhaul_fragment.toml",
        "telos_ascent_skybox_fragment.toml",
        "dxun_onderon_overhaul_fragment.toml",
        "dantooine_korriban_overhaul_fragment.toml",
        "malachor_emperor_fragment.toml",
    ] {
        for dir in &search_dirs {
            let p = dir.join(frag);
            if let Ok(text) = std::fs::read_to_string(&p) {
                for r in parse_room_replacements_toml(text.trim_start_matches('\u{feff}'), &pack_dir) {
                    let key = (
                        r.resref.clone(),
                        r.room.clone(),
                        (r.offset[0] * 100.0).round() as i32,
                        (r.offset[1] * 100.0).round() as i32,
                        (r.offset[2] * 100.0).round() as i32,
                    );
                    if seen.insert(key) {
                        out.push(r);
                    }
                }
                break;
            }
        }
    }
    out
}

/// Applies explicit `[[room_replacements]]` entries onto `scene`: clears matching baked room
/// submeshes (`hide_nodes`) and spawns synthetic `Placeable` anchors resolved by `RedeemedPbrGpu`.
pub fn apply_room_replacements_list(scene: &mut Scene, entries: &[RoomReplacement]) {
    if entries.is_empty()
        || vanilla_lighting_override_disabled()
        || crate::texture_upgrade::is_r4_excluded_module(&scene.area_module)
    {
        return;
    }
    let scene_mod = scene.area_module.trim().to_ascii_lowercase();
    let room_snapshot: Vec<(usize, String, [f32; 3], f32)> = scene
        .instances
        .iter()
        .enumerate()
        .filter(|(_, inst)| {
            inst.placed.kind == ObjectKind::Room
                && !inst.hidden
                && !inst.model.name.starts_with("__pr_")
        })
        .map(|(idx, inst)| {
            (
                idx,
                inst.model.name.trim().to_ascii_lowercase(),
                inst.placed.position,
                inst.placed.facing,
            )
        })
        .collect();
    if room_snapshot.is_empty() {
        return;
    }

    for entry in entries {
        if !entry.modules.is_empty() && !entry.modules.iter().any(|m| m == &scene_mod) {
            continue;
        }
        for &(inst_idx, ref room_low, room_pos, room_facing) in &room_snapshot {
            if let Some(ref exact) = entry.room
                && room_low != exact
            {
                continue;
            }
            if let Some(ref suffix) = entry.room_suffix
                && !room_low.ends_with(suffix)
            {
                continue;
            }

            if !entry.hide_nodes.is_empty() {
                let model = &scene.instances[inst_idx].model;
                for item in &mut scene.items {
                    if item.instance != inst_idx || item.is_object {
                        continue;
                    }
                    let item_low = item.name.trim().to_ascii_lowercase();
                    let node_low = model
                        .nodes
                        .get(item.node)
                        .map(|n| n.name.trim().to_ascii_lowercase())
                        .unwrap_or_default();
                    if entry
                        .hide_nodes
                        .iter()
                        .any(|h| h == &item_low || (!node_low.is_empty() && h == &node_low))
                    {
                        item.geometry = Rc::new(Geometry::default());
                        item.material.receive_sun_shadow = false;
                    }
                }
            }

            let rot_offset = glam::Quat::from_rotation_z(room_facing) * Vec3::from(entry.offset);
            let world_pos = Vec3::from(room_pos) + rot_offset;
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: entry.resref.clone(),
                position: world_pos.to_array(),
                facing: room_facing + entry.yaw_deg.to_radians(),
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: entry.resref.clone(),
            };
            let resref_low = entry.resref.trim().to_ascii_lowercase();
            let affected_by_fog =
                !(resref_low.contains("asteroid_drift") || resref_low.contains("_sky"));
            scene.add_synthetic_item(
                &entry.resref,
                placed,
                Geometry::default(),
                Material::default(),
                false,
                true,
                affected_by_fog,
            );
        }
    }
}

/// Loads `[[room_replacements]]` from `pack/env_models.toml` and applies them to `scene`.
pub fn apply_room_replacements(scene: &mut Scene) {
    let entries = load_room_replacements();
    apply_room_replacements_list(scene, &entries);
}

/// Computes world-space oriented obstacle boxes `(center_xyz, half_extents_xyz, yaw_rad)` for all
/// active `[[room_replacements]]` entries matching `scene` that declare `colliders = [...]`.
pub fn room_replacement_world_colliders(
    scene: &Scene,
    entries: &[RoomReplacement],
) -> Vec<([f32; 3], [f32; 3], f32)> {
    if entries.is_empty()
        || vanilla_lighting_override_disabled()
        || crate::texture_upgrade::is_r4_excluded_module(&scene.area_module)
    {
        return Vec::new();
    }
    let scene_mod = scene.area_module.trim().to_ascii_lowercase();
    let rooms: Vec<(String, [f32; 3], f32)> = scene
        .instances
        .iter()
        .filter(|inst| {
            inst.placed.kind == ObjectKind::Room
                && !inst.hidden
                && !inst.model.name.starts_with("__pr_")
        })
        .map(|inst| {
            (
                inst.model.name.trim().to_ascii_lowercase(),
                inst.placed.position,
                inst.placed.facing,
            )
        })
        .collect();
    let mut out = Vec::new();
    for entry in entries {
        if entry.colliders.is_empty() {
            continue;
        }
        if !entry.modules.is_empty() && !entry.modules.iter().any(|m| m == &scene_mod) {
            continue;
        }
        for (room_low, room_pos, room_facing) in &rooms {
            if let Some(ref exact) = entry.room
                && room_low != exact
            {
                continue;
            }
            if let Some(ref suffix) = entry.room_suffix
                && !room_low.ends_with(suffix)
            {
                continue;
            }
            let room_q = glam::Quat::from_rotation_z(*room_facing);
            let anchor_pos = Vec3::from(*room_pos) + room_q * Vec3::from(entry.offset);
            let anchor_yaw = *room_facing + entry.yaw_deg.to_radians();
            let anchor_q = glam::Quat::from_rotation_z(anchor_yaw);
            for &[cx, cy, hx, hy, local_yaw_deg, z_min, z_max] in &entry.colliders {
                let z_lo = z_min.min(z_max);
                let z_hi = z_min.max(z_max);
                let hz = ((z_hi - z_lo) * 0.5).max(0.05);
                let local_c = Vec3::new(cx, cy, (z_lo + z_hi) * 0.5);
                let world_c = anchor_pos + anchor_q * local_c;
                let world_yaw = anchor_yaw + local_yaw_deg.to_radians();
                out.push((
                    world_c.to_array(),
                    [hx.abs().max(0.05), hy.abs().max(0.05), hz],
                    world_yaw,
                ));
            }
        }
    }
    out
}

/// Loads `pack/env_models.toml` `[[room_replacements]]` and returns all world-space colliders for `scene`.
pub fn load_room_replacement_colliders_for_scene(scene: &Scene) -> Vec<([f32; 3], [f32; 3], f32)> {
    let entries = load_room_replacements();
    room_replacement_world_colliders(scene, &entries)
}

/// Parses `env_models.toml` (`[models]` and `[nar_models]`) relative to `pack_dir`, filtering out
/// any forbidden keys and missing `.glb` files. (`[[room_replacements]]` entries are parsed via
/// `parse_room_replacements_toml` and merged automatically by `merged_env_models`.)
pub fn parse_env_models_toml(toml_text: &str, pack_dir: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    let Ok(doc) = toml_text.parse::<toml_edit::DocumentMut>() else {
        return out;
    };
    parse_table_section(&doc, "models", pack_dir, &mut out);
    parse_table_section(&doc, "nar_models", pack_dir, &mut out);
    out
}

/// Loads declarative clean-room `[models]` fragment manifests for Citadel Station's TSF Back
/// Offices (`pr_tsf_wing_glb`, `pr_tsf_arch_glb`) and 5 Personal Orbital Vehicles
/// (`pr_cit_{ts40,cx9,aegis4,viperk,verdant7}` + `pr_orb_*` aliases) relative to `pack_dir`,
/// with direct `pack/models/*.glb` fallback so all 7 assets mount cleanly even when `pack/env_models.toml`
/// has not yet concatenated the fragments.
pub fn load_citadel_expansion_models(pack_dir: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    let fragment_names = [
        "tsf_back_offices_env_models_fragment.toml",
        "citadel_vehicles_env_models_fragment.toml",
        "citadel_yard_env_models_fragment.toml",
        "citadel_offgrid_modules.toml",
        "telos_overhaul_env_models_fragment.toml",
        "telos_polar_academy_262tel.toml",
        "peragus_harbinger_overhaul_fragment.toml",
        "nar_shaddaa_overhaul_fragment.toml",
        "wave5_companions_pbr.toml",
        "telos_ascent_skybox_fragment.toml",
        "dxun_onderon_overhaul_fragment.toml",
        "dantooine_korriban_overhaul_fragment.toml",
        "malachor_emperor_fragment.toml",
    ];
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = pack_dir.parent() {
        search_dirs.push(parent.join("tools").join("assets"));
    }
    search_dirs.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tools")
            .join("assets"),
    );
    for frag in fragment_names {
        for dir in &search_dirs {
            let p = dir.join(frag);
            if let Ok(text) = std::fs::read_to_string(&p) {
                let clean = text.trim_start_matches('\u{feff}');
                let parsed = if frag == "wave5_companions_pbr.toml" {
                    parse_redeemed_pack_models_toml(clean, pack_dir)
                } else {
                    parse_env_models_toml(clean, pack_dir)
                };
                for (k, v) in parsed {
                    out.insert(k, v);
                }
                break;
            }
        }
    }
    // Direct `pack/models/*.glb` fallback when running from a deployed pack without `tools/assets/`.
    for &(key, rel) in &[
        ("pr_tsf_wing_glb", "models/pr_tsf_wing_glb.glb"),
        ("pr_tsf_arch_glb", "models/pr_tsf_arch_glb.glb"),
        ("pr_cit_yard", "models/pr_cit_yard.glb"),
        ("pr_cit_ts40", "models/pr_cit_ts40.glb"),
        ("pr_orb_ts40", "models/pr_cit_ts40.glb"),
        ("pr_cit_cx9", "models/pr_cit_cx9.glb"),
        ("pr_orb_cx9", "models/pr_cit_cx9.glb"),
        ("pr_cit_aegis4", "models/pr_cit_aegis4.glb"),
        ("pr_orb_aegis4", "models/pr_cit_aegis4.glb"),
        ("pr_cit_viperk", "models/pr_cit_viperk.glb"),
        ("pr_orb_viperk", "models/pr_cit_viperk.glb"),
        ("pr_cit_verdant7", "models/pr_cit_verdant7.glb"),
        ("pr_orb_verd7", "models/pr_cit_verdant7.glb"),
        ("pr_cit_mod099", "models/pr_cit_mod099.glb"),
        ("pr_cit_mod118", "models/pr_cit_mod118.glb"),
        ("pr_cit_mod132", "models/pr_cit_mod132.glb"),
        ("pr_cit_mod063", "models/pr_cit_mod063.glb"),
        ("pr_tel_surf_swoop", "models/pr_tel_surf_swoop.glb"),
        ("pr_tel_surf_chaos_waste", "models/pr_tel_surf_chaos_waste.glb"),
        ("pr_tel_acad_ice_column", "models/pr_tel_acad_ice_column.glb"),
        ("pr_tel_acad_court_rib", "models/pr_tel_acad_court_rib.glb"),
        ("pr_tel_acad_marble_rib", "models/pr_tel_acad_marble_rib.glb"),
        ("pr_tel_acad_holocron_jedi", "models/pr_tel_acad_holocron_jedi.glb"),
        ("pr_tel_acad_holocron_sith", "models/pr_tel_acad_holocron_sith.glb"),
        ("pr_npc_meilin_korr", "models/pr_npc_meilin_korr.glb"),
        ("pr_tsf_korr", "models/pr_npc_meilin_korr.glb"),
        ("pr_tsf_holo", "models/pr_npc_meilin_korr.glb"),
        ("pr_npc_brianna", "models/pr_npc_brianna.glb"),
        ("p_handmaiden", "models/pr_npc_brianna.glb"),
        ("handmaiden", "models/pr_npc_brianna.glb"),
        ("pr_npc_mikal", "models/pr_npc_mikal.glb"),
        ("p_disciple", "models/pr_npc_mikal.glb"),
        ("disciple", "models/pr_npc_mikal.glb"),
        ("pr_per_asteroid_drift", "models/pr_per_asteroid_drift.glb"),
        ("pr_per_kolto_stasis", "models/pr_per_kolto_stasis.glb"),
        ("pr_per_fuel_manifold", "models/pr_per_fuel_manifold.glb"),
        ("pr_har_hull_rib", "models/pr_har_hull_rib.glb"),
        ("pr_nar_sky_megatower", "models/pr_nar_sky_megatower.glb"),
        ("pr_nar_cargo_gantry", "models/pr_nar_cargo_gantry.glb"),
        ("pr_nar_dock_crane", "models/pr_nar_dock_crane.glb"),
        ("pr_nar_hutt_holopylon", "models/pr_nar_hutt_holopylon.glb"),
        ("pr_nar_refugee_barricade", "models/pr_nar_refugee_barricade.glb"),
        ("pr_nar_refugee_canopy", "models/pr_nar_refugee_canopy.glb"),
        ("pr_tel_ascent_sky", "models/pr_tel_ascent_sky.glb"),
        ("pr_ebo_holo_proj", "models/pr_ebo_holo_proj.glb"),
        ("pr_dxn_mando_beacon", "models/pr_dxn_mando_beacon.glb"),
        ("pr_dxn_sith_obelisk", "models/pr_dxn_sith_obelisk.glb"),
        ("pr_dxn_supply_cache", "models/pr_dxn_supply_cache.glb"),
        ("pr_ond_iziz_barricade", "models/pr_ond_iziz_barricade.glb"),
        ("pr_ond_bazaar_canopy", "models/pr_ond_bazaar_canopy.glb"),
        ("pr_ond_plaza_lantern", "models/pr_ond_plaza_lantern.glb"),
        ("pr_dan_enclave_colonnade", "models/pr_dan_enclave_colonnade.glb"),
        ("pr_dan_khoonda_relay", "models/pr_dan_khoonda_relay.glb"),
        ("pr_dan_field_shrine", "models/pr_dan_field_shrine.glb"),
        ("pr_kor_sith_obelisk", "models/pr_kor_sith_obelisk.glb"),
        ("pr_kor_tomb_brazier", "models/pr_kor_tomb_brazier.glb"),
        ("pr_kor_salvage_rig", "models/pr_kor_salvage_rig.glb"),
        ("pr_mal_trayus_spire", "models/pr_mal_trayus_spire.glb"),
        ("pr_mal_shadow_pylon", "models/pr_mal_shadow_pylon.glb"),
        ("pr_emp_threshold_arch", "models/pr_emp_threshold_arch.glb"),
        ("pr_emp_sovereign_dais", "models/pr_emp_sovereign_dais.glb"),
        ("pr_mal_storm_brazier", "models/pr_mal_storm_brazier.glb"),
    ] {
        if !out.contains_key(key) {
            let full = pack_dir.join(rel);
            if full.is_file() {
                out.insert(key.to_string(), full);
            }
        }
    }
    out
}

/// Discovers `pack/env_models.toml` via `crate::discover_pack_dir()` and returns all valid `.glb`
/// overrides (empty when `PR_VANILLA_LIGHTING=1` or no pack folder exists).
pub fn load_env_redeemed_models() -> HashMap<String, PathBuf> {
    if vanilla_lighting_override_disabled() {
        return HashMap::new();
    }
    let Some(pack_dir) = crate::discover_pack_dir() else {
        return HashMap::new();
    };
    let mut out = if let Ok(text) = std::fs::read_to_string(pack_dir.join("env_models.toml")) {
        parse_env_models_toml(&text, &pack_dir)
    } else {
        HashMap::new()
    };
    for (k, v) in load_citadel_expansion_models(&pack_dir) {
        out.insert(k, v);
    }
    out
}

/// Parses `redeemed_anim.toml`'s `[models]` section relative to `pack_dir`, returning all valid
/// custom Phase A–D `.glb` overrides (e.g. `pr_dist_rift`, `pr_holonet_kiosk`, `pr_106_boss`,
/// `pr_ufc_sera`) whose files exist on disk.
pub fn parse_redeemed_pack_models_toml(toml_text: &str, pack_dir: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    let Ok(doc) = toml_text.parse::<toml_edit::DocumentMut>() else {
        return out;
    };
    let Some(table) = doc.get("models").and_then(|item| item.as_table()) else {
        return out;
    };
    for (k, v) in table.iter() {
        let Some(rel) = v.as_str() else { continue };
        let key = k.trim().to_ascii_lowercase();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let rel_trimmed = rel.trim().replace('\\', "/");
        if rel_trimmed.is_empty() || rel_trimmed.starts_with('/') || rel_trimmed.contains("..") {
            continue;
        }
        let full = pack_dir.join(&rel_trimmed);
        if full.is_file() {
            out.insert(key, full);
        }
    }
    out
}

/// Discovers `pack/redeemed_anim.toml` via `crate::discover_pack_dir()` and returns all valid
/// custom `[models]` `.glb` overrides (empty when `PR_VANILLA_LIGHTING=1` or absent).
pub fn load_redeemed_pack_models() -> HashMap<String, PathBuf> {
    if vanilla_lighting_override_disabled() {
        return HashMap::new();
    }
    let Some(pack_dir) = crate::discover_pack_dir() else {
        return HashMap::new();
    };
    let manifest_path = pack_dir.join("redeemed_anim.toml");
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return HashMap::new();
    };
    parse_redeemed_pack_models_toml(&text, &pack_dir)
}

/// Merges `pack/env_models.toml` (when `include_env_manifest` is true), `pack/redeemed_anim.toml`
/// `[models]` on top (so custom Phase A–D `pr_*` templates such as `pr_dist_rift` always take
/// priority over vanilla carrier keys like `plc_comppnl`), and any explicit `--redeemed-pack`
/// `extra` map on top.
pub fn merged_env_models(extra: Option<&HashMap<String, PathBuf>>, include_env_manifest: bool) -> HashMap<String, PathBuf> {
    let mut merged = if include_env_manifest {
        let mut m = load_env_redeemed_models();
        for rr in load_room_replacements() {
            m.insert(rr.resref, rr.file);
        }
        m
    } else {
        HashMap::new()
    };
    for (k, v) in load_redeemed_pack_models() {
        merged.insert(k, v);
    }
    for (k, v) in crate::weapon_overhaul::load_weapon_redeemed_models() {
        merged.insert(k, v);
    }
    if let Some(extra) = extra {
        for (k, v) in extra {
            if v.is_file() {
                merged.insert(k.to_ascii_lowercase(), v.clone());
            }
        }
    }
    merged
}

/// Universal pack auto-mount helper: loads `pack/env_models.toml`, merges any explicit
/// `--redeemed-pack` overrides on top (`extra`), and installs them onto `gpu`.
pub fn apply_env_models_to_gpu(
    gpu: &mut crate::gpu::Gpu,
    extra: Option<&HashMap<String, PathBuf>>,
) {
    let merged = merged_env_models(extra, true);
    gpu.set_redeemed_models(&merged);
}

/// Scene-filtered fast pack auto-mount helper: parses and uploads ONLY the `env_models.toml` +
/// `--redeemed-pack` `.glb` overrides matching instances actually present in `scene` (and skips
/// `env_models.toml` entirely on the 6 R4-excluded swoop/turret modules).
pub fn apply_env_models_for_scene(
    gpu: &mut crate::gpu::Gpu,
    scene: &Scene,
    extra: Option<&HashMap<String, PathBuf>>,
) {
    let include_env = !crate::texture_upgrade::is_r4_excluded_module(&scene.area_module);
    let merged = merged_env_models(extra, include_env);
    gpu.set_redeemed_models_for_scene(&merged, scene);
}

/// Returns the set of lowercased `env_models.toml` keys currently eligible on disk.
pub fn active_env_override_keys() -> HashSet<String> {
    load_env_redeemed_models().into_keys().collect()
}

/// Returns `true` if `tweak_colour` is an achromatic / subtle room-ambient dimming tint
/// (`max(r,g,b) - min(r,g,b) <= 0.18`, e.g. Exile's dimmed apartment beds `0x6A6A6A` or subtly
/// room-shaded TSF consoles/lockers/cages) rather than a strong chromatic quest tint.
pub fn is_ambient_dimming_tweak(rgb: [f32; 3]) -> bool {
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
    (max_c - min_c) <= 0.18
}

/// Returns `true` for custom full-body character GLB override keys (e.g. Officer Mei-Lin Korr
/// `pr_npc_meilin_korr` / `pr_tsf_korr` / `pr_tsf_holo`, Brianna `pr_npc_brianna` /
/// `p_handmaiden` / `handmaiden`, Mikal `pr_npc_mikal` / `p_disciple` / `disciple`) that must
/// never be rewritten to `__vanilla_guard_*` by `guard_tweak_and_non_placeable_overrides`.
pub fn is_exempt_custom_creature_override(tmpl_low: &str) -> bool {
    tmpl_low.starts_with("pr_npc_")
        || matches!(
            tmpl_low,
            "pr_tsf_korr"
                | "pr_tsf_holo"
                | "p_handmaiden"
                | "handmaiden"
                | "p_disciple"
                | "disciple"
        )
}

/// Guards `Creature`, `Item`, `Door`, strongly chromatic `use_tweak_color != 0` placeables, and
/// ALL instances inside the 6 R4-excluded swoop/turret modules from ever matching an
/// `env_models.toml` `.glb` override in `RedeemedPbrGpu`. Neutral/subtle room-ambient dimming
/// tweaks (`is_ambient_dimming_tweak`) are exempted so identical dimmed props upgrade uniformly.
pub fn guard_tweak_and_non_placeable_overrides(scene: &mut Scene, env_keys: &HashSet<String>) {
    if env_keys.is_empty() {
        return;
    }
    let r4_excluded = crate::texture_upgrade::is_r4_excluded_module(&scene.area_module);
    for inst in &mut scene.instances {
        // Explicit Phase A-D `pr_*` custom templates (e.g. `pr_dist_rift`, `pr_106_boss`,
        // `pr_ufc_sera`, `pr_ring_door`) from `redeemed_anim.toml` and Wave 5 full-body
        // character GLB overrides must never be rewritten by the `env_models.toml` vanilla
        // guard even if their key is in `env_keys` or they carry a tint colour.
        let tmpl_low = inst.placed.template.trim().to_ascii_lowercase();
        if (!r4_excluded && is_exempt_custom_creature_override(&tmpl_low))
            || (tmpl_low.starts_with("pr_") && !env_keys.contains(&tmpl_low))
        {
            continue;
        }
        let has_chromatic_tweak = inst
            .placed
            .tweak_colour
            .is_some_and(|rgb| !is_ambient_dimming_tweak(rgb));
        let protected = r4_excluded
            || inst.placed.kind != ObjectKind::Placeable
            || has_chromatic_tweak;
        if !protected {
            continue;
        }
        let tmpl_hit = !inst.placed.template.is_empty()
            && env_keys.contains(&inst.placed.template.to_ascii_lowercase());
        let model_hit = !inst.placed.model.is_empty()
            && env_keys.contains(&inst.placed.model.to_ascii_lowercase());
        let mdl_name_hit = !inst.model.name.is_empty()
            && env_keys.contains(&inst.model.name.to_ascii_lowercase());
        if tmpl_hit || model_hit || mdl_name_hit {
            if tmpl_hit {
                inst.placed.template = format!("__vanilla_guard_{}", inst.placed.template);
            }
            if model_hit {
                inst.placed.model = format!("__vanilla_guard_{}", inst.placed.model);
            }
            if mdl_name_hit {
                let m = Rc::make_mut(&mut inst.model);
                m.name = format!("__vanilla_guard_{}", m.name);
            }
        }
    }
}

/// Decodes a PNG file from bytes into `(width, height, rgba8)` top-row-first.
pub fn decode_png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let pixels = (w as usize).checked_mul(h as usize)?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.get(..pixels * 4)?.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(pixels * 4);
            for rgb in data.chunks_exact(3).take(pixels) {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(pixels * 4);
            for ga in data.chunks_exact(2).take(pixels) {
                out.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(pixels * 4);
            for &g in data.iter().take(pixels) {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    Some((w, h, rgba))
}

/// Builds a mipmapped `LoadedTexture` from raw RGBA8 bytes (top-row-first).
pub fn make_rgba_loaded_texture(name: &str, width: u32, height: u32, rgba: Vec<u8>) -> LoadedTexture {
    let has_alpha = rgba.chunks_exact(4).any(|px| px[3] < 255);
    let mips = build_rgba_mip_chain(width, height, rgba);
    let texture = Texture {
        width,
        height,
        format: PixelFormat::Rgba,
        layers: vec![mips],
        cube: false,
        txi: None,
        alpha_test: 0.0,
    };
    let txi = Txi::default();
    let alpha_mean = crate::room_gob::texture_alpha_mean("tga", &texture, &txi);
    LoadedTexture {
        name: name.to_string(),
        has_alpha,
        alpha_mean,
        texture,
        txi,
    }
}

/// Reads and caches a PNG asset relative to `crate::discover_pack_dir()` inside `Resources`.
pub fn load_pack_png_texture(
    res: &mut Resources,
    cache_key: &str,
    rel_path: &str,
) -> Option<Rc<LoadedTexture>> {
    let pack_dir = crate::discover_pack_dir()?;
    let path = pack_dir.join(rel_path);
    if !path.is_file() {
        return None;
    }
    res.custom_texture(cache_key, |_| {
        let bytes = std::fs::read(&path).ok()?;
        let (w, h, rgba) = decode_png_rgba(&bytes)?;
        Some(make_rgba_loaded_texture(cache_key, w, h, rgba))
    })
}

/// Returns `true` if a room model name is a vanilla dedicated skybox room (`*sb`, `*sky`, `301narn`, `601dane`).
pub fn is_vanilla_skybox_room_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.ends_with("sb") || low.ends_with("sky") || low == "301narn" || low == "601dane"
}

/// Returns `true` if an unlightmapped static room diffuse texture belongs to a vanilla KOTOR II
/// skybox cube or starfield backdrop (e.g., `TEL_sb01..05`, `DAN_sky1..5`, `OND_sky1..5`,
/// `kor_sky01..05`, `MAL_sky01..05`, `DXN_sb01..05`, `DXN_Jnsky1..2`, `PER_Stars*`, `EBO_Per`,
/// `EBO_neb`), while explicitly sparing terrain, water, force walls, pits (`TEL_skyin`), and
/// skyline geometry (`OND_skyline*`).
pub fn is_vanilla_skybox_texture_name(tex_name: &str) -> bool {
    let low = tex_name.trim().to_ascii_lowercase();
    if low.is_empty()
        || low.contains("skyline")
        || low.contains("skyin")
        || low.contains("grass")
        || low.contains("water")
        || low.contains("force_wall")
        || low.contains("ground")
        || low.contains("floor")
        || low.contains("wall")
        || low.contains("rock")
    {
        return false;
    }
    low.contains("_sky")
        || low.contains("jnsky")
        || low.contains("_stars")
        || low.contains("_sb0")
        || low.contains("nebula")
        || low.contains("ebo_per")
        || low.contains("ebo_neb")
        || low.contains("nar_skyb")
        || low.contains("ebo_sky")
        || low.starts_with("per_plnt")
        || low == "tel_plan"
}

/// Hides vanilla skybox rooms and individual skybox background draw items to prevent Z-fighting
/// or harsh cube-face lighting seams against injected panoramic sky domes or Nar Shaddaa skylines.
pub fn hide_vanilla_skyboxes(scene: &mut Scene) {
    let is_sky_item = |item: &crate::scene::DrawItem, inst: &crate::scene::Instance| -> bool {
        if inst.model.name.starts_with("__pr_") || item.is_object {
            return false;
        }
        if item.is_skybox_bg {
            return true;
        }
        if item.material.background && crate::room_gob::is_skybox_background_mesh(item, inst) {
            return true;
        }
        // Catch vanilla skybox cube walls whose node names start with `Object*` (e.g. `231telSB`
        // and `233telSB` `Object01/04/05` using `TEL_sb02/03/04`) or rooms lacking the
        // `background_geometry` flag (`261teld`, `401DXNk/l`, `501ONDh`, `701KORd`, `901MALb`).
        item.material.lightmap.is_none()
            && item
                .material
                .diffuse_texture
                .as_ref()
                .is_some_and(|t| is_vanilla_skybox_texture_name(&t.name))
    };

    for (inst_idx, inst) in scene.instances.iter_mut().enumerate() {
        if inst.placed.kind == ObjectKind::Room
            && is_vanilla_skybox_room_name(&inst.model.name)
            && !inst.model.name.starts_with("__pr_")
        {
            let low = inst.model.name.trim().to_ascii_lowercase();
            let has_non_sky = low != "301narn"
                && !low.ends_with("sky")
                && scene
                    .items
                    .iter()
                    .filter(|item| item.instance == inst_idx)
                    .any(|item| !is_sky_item(item, inst));
            if !has_non_sky {
                inst.hidden = true;
            }
        }
    }

    for item in &mut scene.items {
        let inst = &scene.instances[item.instance];
        if is_sky_item(item, inst) {
            item.is_skybox_bg = true;
            item.material.receive_sun_shadow = false;
            item.geometry = Rc::new(Geometry::default());
        }
    }
}

/// Computes the world-space `(center, radius)` of non-hidden, non-skybox geometry in `scene`.
pub fn compute_playable_bounds(scene: &Scene) -> (Vec3, f32) {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    for item in &scene.items {
        if item.is_skybox_bg || item.geometry.positions.is_empty() {
            continue;
        }
        let inst = &scene.instances[item.instance];
        if inst.hidden || inst.model.name.starts_with("__pr_") {
            continue;
        }
        let xform = scene.item_transform(item);
        for p in &item.geometry.positions {
            let wp = xform.transform_point3(Vec3::from(*p));
            if wp.is_finite() {
                min = min.min(wp);
                max = max.max(wp);
                any = true;
            }
        }
    }
    if !any {
        return (Vec3::ZERO, 120.0);
    }
    let center = (min + max) * 0.5;
    let radius = ((max - min).length() * 0.5).max(30.0);
    (center, radius)
}

/// Legacy compatibility mapper for `sky_dome` tags (`0..4`), returning `None` for `"nar_ecumenopolis"`.
pub fn sky_horizon_band_index(sky_dome: &str) -> Option<usize> {
    match sky_dome.trim().to_ascii_lowercase().as_str() {
        "dantooine_golden" | "coruscant_golden" => Some(0),
        "dxun_storm" | "onderon_dusk" => Some(1),
        "korriban_crimson" => Some(2),
        "malachor_tempest" | "telos_orbital" | "telos_polar" | "telos_citadel" | "peragus_void"
        | "ebon_void" => Some(3),
        "nar_ecumenopolis" | "" => None,
        _ => Some(3),
    }
}

/// Maps a `sky_dome` preset from `pack/lighting/planetary_lighting.toml` to its dedicated
/// high-resolution panoramic sky texture filename inside `pack/textures/`.
pub fn sky_dome_texture_file(sky_dome: &str) -> Option<&'static str> {
    match sky_dome.trim().to_ascii_lowercase().as_str() {
        "dantooine_golden" => Some("pr_sky_dantooine.png"),
        "telos_orbital" => Some("pr_sky_telos.png"),
        "telos_polar" => Some("pr_sky_telos_polar.png"),
        "telos_citadel" => Some("pr_sky_telos_citadel.png"),
        "dxun_storm" => Some("pr_sky_dxun.png"),
        "onderon_dusk" => Some("pr_sky_onderon.png"),
        "korriban_crimson" => Some("pr_sky_korriban.png"),
        "malachor_tempest" => Some("pr_sky_malachor.png"),
        "peragus_void" => Some("pr_sky_void_peragus.png"),
        "ebon_void" => Some("pr_sky_ebon_void.png"),
        "coruscant_golden" => Some("pr_sky_coruscant.png"),
        "nar_ecumenopolis" | "" => None,
        _ => Some("pr_sky_malachor.png"),
    }
}

/// Returns `true` for orbital / deep-space sky domes that cover the full 360°×180° sphere
/// (`+90°` zenith down to `-90°` nadir) with zero sub-horizon fog wash.
pub fn is_full_sphere_sky_dome(sky_dome: &str) -> bool {
    matches!(
        sky_dome.trim().to_ascii_lowercase().as_str(),
        "peragus_void" | "ebon_void" | "telos_citadel"
    )
}

fn load_planetary_sky_texture(
    res: &mut Resources,
    sky_dome: &str,
    fog_colour: [f32; 3],
) -> Option<Rc<LoadedTexture>> {
    let pack_dir = crate::discover_pack_dir()?;
    let tex_file = sky_dome_texture_file(sky_dome)?;
    let tex_path = pack_dir.join("textures").join(tex_file);
    if !tex_path.is_file() {
        return None;
    }
    let full_sphere = is_full_sphere_sky_dome(sky_dome);
    let fog_q = fog_colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let cache_key = if full_sphere {
        format!("__pr_skydome_{}", sky_dome.to_ascii_lowercase())
    } else {
        format!(
            "__pr_skydome_{}_{:02x}{:02x}{:02x}",
            sky_dome.to_ascii_lowercase(),
            fog_q[0],
            fog_q[1],
            fog_q[2]
        )
    };
    res.custom_texture(&cache_key, |_| {
        let bytes = std::fs::read(&tex_path).ok()?;
        let (w, h, mut rgba) = decode_png_rgba(&bytes)?;
        // For planetary domes (horizon 0° sits at v = 90/108 = 0.8333), only softly harmonize the
        // sub-horizon skirt below -5° (`v >= 0.88`) into the module's exact `fog_colour` so
        // distant terrain fog matches seamlessly without ever washing out mountain silhouettes,
        // Iziz battlements, or clouds above the horizon. Space/void domes remain 100% untouched.
        if !full_sphere && h > 16 {
            let row_bytes = (w as usize) * 4;
            let blend_start = ((h as f32) * 0.88) as usize;
            let span = (h as usize).saturating_sub(blend_start).max(1) as f32;
            let dst_rgb = [
                fog_colour[0].clamp(0.0, 1.0) * 255.0,
                fog_colour[1].clamp(0.0, 1.0) * 255.0,
                fog_colour[2].clamp(0.0, 1.0) * 255.0,
            ];
            for row in blend_start..h as usize {
                let t = ((row - blend_start) as f32 / span).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                let row_off = row * row_bytes;
                for x in 0..w as usize {
                    let px = row_off + x * 4;
                    for c in 0..3 {
                        let src = rgba[px + c] as f32;
                        rgba[px + c] =
                            (src * (1.0 - smooth) + dst_rgb[c] * smooth).round().clamp(0.0, 208.0) as u8;
                    }
                    rgba[px + 3] = 255;
                }
            }
        }
        // Bloom-safe cap strictly below glow.rs's 216/255 (0.847) G/B threshold so bright sun discs
        // on sky domes never bleed cyan/lime-green bloom halos over foreground roofs or cliffs.
        for px in rgba.chunks_exact_mut(4) {
            if px[0] > 208 { px[0] = 208; }
            if px[1] > 208 { px[1] = 208; }
            if px[2] > 208 { px[2] = 208; }
            px[3] = 255;
        }
        Some(make_rgba_loaded_texture(&cache_key, w, h, rgba))
    })
}

fn build_sky_dome_geometry(radius: f32, full_sphere: bool) -> Geometry {
    const SLICES: usize = 64;
    const RINGS: usize = 24;
    let min_elev_deg: f32 = if full_sphere { -90.0 } else { -18.0 };
    const MAX_ELEV_DEG: f32 = 90.0;

    let mut positions = Vec::with_capacity((RINGS + 1) * (SLICES + 1));
    let mut normals = Vec::with_capacity((RINGS + 1) * (SLICES + 1));
    let mut uv0 = Vec::with_capacity((RINGS + 1) * (SLICES + 1));
    let mut indices = Vec::with_capacity(RINGS * SLICES * 6);

    for r in 0..=RINGS {
        // r = 0 -> zenith (+90°, uv.y ≈ 0.0), r = RINGS -> min_elev_deg (uv.y ≈ 1.0)
        let frac = r as f32 / RINGS as f32;
        let elev = (MAX_ELEV_DEG * (1.0 - frac) + min_elev_deg * frac).to_radians();
        let cos_e = elev.cos();
        let sin_e = elev.sin();
        let v = frac.clamp(0.002, 0.998);

        for s in 0..=SLICES {
            let u = s as f32 / SLICES as f32;
            let phi = u * std::f32::consts::TAU;
            let nx = cos_e * phi.cos();
            let ny = cos_e * phi.sin();
            let nz = sin_e;
            positions.push([nx * radius, ny * radius, nz * radius]);
            normals.push([-nx, -ny, -nz]);
            uv0.push([u, v]);
        }
    }

    let stride = SLICES + 1;
    for r in 0..RINGS {
        for s in 0..SLICES {
            let a = (r * stride + s) as u32;
            let b = a + 1;
            let c = ((r + 1) * stride + s) as u32;
            let d = c + 1;
            // Inward winding (CCW when viewed from inside the dome)
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Station & ship interior/exterior modules sharing panoramic deep-space orbital viewports:
/// Citadel Station (`202tel..222tel` -> `telos_citadel`) and Peragus + docked *Harbinger*
/// (`101per`, `104per`, `151har`, `152har`, `153har` -> `peragus_void`, unifying the fractured
/// molten Peragus II planet and starfield across Peragus and *Harbinger* while strictly excluding
/// `154har` so `malachor_bridge.rs` remains 100% untouched).
fn implicit_orbital_sky_dome(module_name: &str) -> Option<&'static str> {
    match module_name.trim().to_ascii_lowercase().as_str() {
        "101per" | "104per" | "151har" | "152har" | "153har" => Some("peragus_void"),
        "202tel" | "203tel" | "204tel" | "208tel" | "209tel" | "221tel" | "222tel" => {
            Some("telos_citadel")
        }
        _ => None,
    }
}

/// Optional Z-axis yaw (radians) aligning a sky dome's hero celestial landmark into a module's
/// primary exterior viewport sightline.
///
/// In `101per`, the Administration Console (`comppnl003` at world `(87.74, -71.76, 9.56)`) looks
/// straight out the curved South/Southeast windows (`Y = -75.65`, azimuth `-90 deg` / `270 deg`).
/// `pr_sky_void_peragus.png` places the glowing fractured Peragus II planet near `u = 0.72`
/// (`phi = 259 deg`, elev `+11 deg`) and the distant star near `u = 0.90` (`phi = 324 deg`);
/// rotating `+0.16 rad` (`+9.2 deg`) frames the molten planet dead center in the South viewport
/// with the star shining in the Southeast arc.
pub fn sky_dome_facing_rad(module_name: &str, sky_dome: &str) -> f32 {
    let m = module_name.trim().to_ascii_lowercase();
    let s = sky_dome.trim().to_ascii_lowercase();
    if m == "101per" && s == "peragus_void" {
        0.16
    } else {
        0.0
    }
}

/// In retail `204tel.git` (and its endgame mirror `221tel.git`), Obsidian placed the 4
/// East/West `plc_bench` instances around the Ithorian Compound marble fountain at
/// `(-43.61, -51.03)` with `bearing = 0` on the West side (`X ≈ -46.95`) and `bearing = PI`
/// on the East side (`X ≈ -40.15`), facing OUTWARD away from the fountain (`PLC_Bench.mdl` and
/// `pr_env_bench.glb` seat front is `-X`, backrest at `+X`), while the North (`+PI/2`) and
/// South (`-PI/2`) pairs face inward. Returns the inward-facing yaw for any outward-facing
/// bench in that ring (idempotent: returns `None` once facing inward, and `None` for all
/// wall-mounted benches and other modules/models).
pub fn corrected_telos_fountain_bench_facing(
    module: &str,
    model_name: &str,
    pos: [f32; 3],
    facing: f32,
) -> Option<f32> {
    let m = module.trim().to_ascii_lowercase();
    if m != "204tel" && m != "221tel" {
        return None;
    }
    let mdl = model_name
        .trim()
        .strip_prefix("__vanilla_guard_")
        .unwrap_or(model_name.trim());
    if !mdl.eq_ignore_ascii_case("plc_bench") {
        return None;
    }
    // Marble fountain center in 204tel/221tel Ithorian Compound: (-43.61, -51.03).
    let dx = -43.61 - pos[0];
    let dy = -51.03 - pos[1];
    let dist_sq = dx * dx + dy * dy;
    if !(2.0 * 2.0..=5.0 * 5.0).contains(&dist_sq) {
        return None;
    }
    // Local seat front is `-X`; world front is `(-cos(facing), -sin(facing))`.
    let front_x = -facing.cos();
    let front_y = -facing.sin();
    let dot = (front_x * dx + front_y * dy) / dist_sq.sqrt();
    if dot < -0.5 {
        let flipped = (facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
        let normalized = if flipped > std::f32::consts::PI {
            flipped - std::f32::consts::TAU
        } else {
            flipped
        };
        Some(normalized)
    } else {
        None
    }
}

/// Rotates the 4 outward-facing East/West benches around the `204tel`/`221tel` Ithorian Compound
/// marble fountain inward so all 8 benches face the fountain cleanly. No-op under
/// `PR_VANILLA_LIGHTING=1` and for all other benches/modules.
pub fn fix_telos_fountain_bench_facings(scene: &mut Scene) {
    if vanilla_lighting_override_disabled() {
        return;
    }
    let module = scene.area_module.clone();
    let updates: Vec<(usize, Vec3, f32)> = scene
        .instances
        .iter()
        .enumerate()
        .filter(|(_, inst)| inst.attach.is_none() && inst.placed.kind == ObjectKind::Placeable)
        .filter_map(|(idx, inst)| {
            let mdl = if !inst.model.name.is_empty() {
                inst.model.name.as_str()
            } else {
                inst.placed.model.as_str()
            };
            let new_facing = corrected_telos_fountain_bench_facing(
                &module,
                mdl,
                inst.placed.position,
                inst.placed.facing,
            )?;
            Some((idx, Vec3::from(inst.placed.position), new_facing))
        })
        .collect();
    for (idx, pos, facing) in updates {
        scene.set_transform(idx, pos, facing);
    }
}

/// Injects declarative `[[room_replacements]]` and a dedicated high-resolution panoramic planetary
/// or deep-space sky dome when `area.lighting.sky_dome` (or an orbital Citadel Station viewport
/// module) specifies a non-Nar-Shaddaa preset (`dantooine_golden`, `telos_orbital`, `telos_polar`,
/// `telos_citadel`, `dxun_storm`, `onderon_dusk`, `korriban_crimson`, `malachor_tempest`,
/// `peragus_void`, `ebon_void`, `coruscant_golden`).
pub fn apply_sky_dome(scene: &mut Scene, res: &mut Resources, area: &Area) {
    if vanilla_lighting_override_disabled() {
        return;
    }
    apply_room_replacements(scene);
    fix_telos_fountain_bench_facings(scene);
    let Some(sky_dome) = area
        .lighting
        .sky_dome
        .as_deref()
        .or(scene.lighting.sky_dome.as_deref())
        .or_else(|| implicit_orbital_sky_dome(&area.name))
        .or_else(|| implicit_orbital_sky_dome(&scene.area_module))
        .map(str::to_string)
    else {
        return;
    };
    let Some(tex) = load_planetary_sky_texture(res, &sky_dome, scene.lighting.fog_colour) else {
        return;
    };

    hide_vanilla_skyboxes(scene);
    let (center, area_radius) = compute_playable_bounds(scene);
    let radius = (area_radius.max(120.0) + 320.0).min(2600.0);
    let full_sphere = is_full_sphere_sky_dome(&sky_dome);
    let geom = build_sky_dome_geometry(radius, full_sphere);

    let sky_module = if !scene.area_module.trim().is_empty() {
        scene.area_module.as_str()
    } else {
        area.name.as_str()
    };
    let sky_facing = sky_dome_facing_rad(sky_module, &sky_dome);
    let placed = Placed {
        kind: ObjectKind::Room,
        object: None,
        model: "__pr_sky_dome".to_string(),
        position: [center.x, center.y, center.z - 4.0],
        facing: sky_facing,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: "__pr_sky_dome".to_string(),
    };

    let mat = Material {
        diffuse_texture: Some(tex),
        lightmap: None,
        envmap: None,
        blending: Blend::Normal,
        diffuse: Vec3::ZERO,
        ambient: Vec3::ZERO,
        self_illum: Vec3::ONE,
        alpha: 1.0,
        water_alpha: 1.0,
        transparency_hint: 0,
        background: true,
        uv_scroll: None,
        flipbook: None,
        two_sided: true,
        uv_pulse_hz: 0.0,
        neon_emissive_boost: 1.0,
        linear_uv_scroll: None,
        receive_sun_shadow: false,
    };

    scene.add_synthetic_item("__pr_sky_dome", placed, geom, mat, true, true, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_models_toml_parses_and_filters_blocked_keys() {
        let dir = std::env::temp_dir().join("pr_m4_env_models_test");
        let models_dir = dir.join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        let valid_glb = models_dir.join("pr_env_crate.glb");
        let nar_glb = models_dir.join("pr_nar_neon_marquee.glb");
        let char_glb = models_dir.join("n_bad.glb");
        let door_glb = models_dir.join("dor_bad.glb");
        std::fs::write(&valid_glb, b"glb").unwrap();
        std::fs::write(&nar_glb, b"glb").unwrap();
        std::fs::write(&char_glb, b"glb").unwrap();
        std::fs::write(&door_glb, b"glb").unwrap();

        let toml_src = r#"
[models]
plc_crate = "models/pr_env_crate.glb"
n_kreia = "models/n_bad.glb"
dor_per05 = "models/dor_bad.glb"
pr_swp_racer = "models/pr_env_crate.glb"

[nar_models]
pr_nar_neon_marquee = "models/pr_nar_neon_marquee.glb"
"#;
        let parsed = parse_env_models_toml(toml_src, &dir);
        assert!(parsed.contains_key("plc_crate"));
        assert!(parsed.contains_key("pr_nar_neon_marquee"));
        assert!(!parsed.contains_key("n_kreia"));
        assert!(!parsed.contains_key("dor_per05"));
        assert!(!parsed.contains_key("pr_swp_racer"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_env_models_toml_loads_when_present() {
        if vanilla_lighting_override_disabled() {
            return;
        }
        let models = load_env_redeemed_models();
        if let Some(pack_dir) = crate::discover_pack_dir()
            && pack_dir.join("env_models.toml").is_file()
        {
            assert!(!models.is_empty(), "expected env_models.toml entries to resolve");
            assert!(models.contains_key("plc_crate"));
            assert!(models.contains_key("pr_nar_neon_marquee"));
        }
    }

    #[test]
    fn guard_protects_tweak_and_door_from_env_overrides() {
        let mut scene = Scene::blank();
        let mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "plc_crate".to_string(),
            classification: 0x20,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-1.0; 3], [1.0; 3]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["plc_crate".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "plc_crate".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });

        let normal_plc = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "plc_crate".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "plc_crate".to_string(),
        };
        let tinted_plc = Placed {
            tweak_colour: Some([0.2, 0.8, 1.0]),
            ..normal_plc.clone()
        };
        let gray_dimmed_plc = Placed {
            tweak_colour: Some([0.42, 0.42, 0.42]),
            ..normal_plc.clone()
        };
        let subtle_ambient_plc = Placed {
            tweak_colour: Some([0.46, 0.50, 0.56]),
            ..normal_plc.clone()
        };
        let door = Placed {
            kind: ObjectKind::Door,
            ..normal_plc.clone()
        };

        let i_normal = scene.add_instance_for_test(mdl.clone(), normal_plc.clone(), None, false);
        let i_tinted = scene.add_instance_for_test(mdl.clone(), tinted_plc, None, false);
        let i_gray = scene.add_instance_for_test(mdl.clone(), gray_dimmed_plc, None, false);
        let i_subtle = scene.add_instance_for_test(mdl.clone(), subtle_ambient_plc, None, false);
        let i_door = scene.add_instance_for_test(mdl, door, None, false);

        let keys: HashSet<String> = ["plc_crate".to_string()].into_iter().collect();
        guard_tweak_and_non_placeable_overrides(&mut scene, &keys);

        assert_eq!(scene.instances[i_normal].placed.model, "plc_crate");
        assert_eq!(
            scene.instances[i_gray].placed.model, "plc_crate",
            "neutral-gray ambient dimming tweak must pass unguarded"
        );
        assert_eq!(
            scene.instances[i_subtle].placed.model, "plc_crate",
            "subtle room-ambient tint (max-min <= 0.18) must pass unguarded"
        );
        assert!(scene.instances[i_tinted].placed.model.starts_with("__vanilla_guard_"));
        assert!(scene.instances[i_door].placed.model.starts_with("__vanilla_guard_"));

        // R4-excluded swoop/turret modules guard ALL instances including plain placeables.
        let mut r4_scene = Scene::blank();
        r4_scene.area_module = "371nar".to_string();
        let i_r4 = r4_scene.add_instance_for_test(
            Rc::new(tsl_formats::mdl::Model {
                game: tsl_formats::mdl::Game::Kotor2,
                function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
                name: "plc_crate".to_string(),
                classification: 0x20,
                subclassification: 0,
                unknown: 0,
                affected_by_fog: true,
                node_count: 1,
                child_model_count: 0,
                bounding_box: [[-1.0; 3], [1.0; 3]],
                radius: 1.0,
                animation_scale: 1.0,
                supermodel: None,
                head_root: None,
                mdx_offset: 0,
                mdx_size: 0,
                names: vec!["root".to_string()],
                nodes: vec![tsl_formats::mdl::Node {
                    flags: tsl_formats::mdl::NODE_HEADER,
                    supernode: 0,
                    name_index: 0,
                    name: "root".to_string(),
                    parent: None,
                    children: Vec::new(),
                    position: [0.0; 3],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: tsl_formats::mdl::Part::None,
                }],
                animations: Vec::new(),
            }),
            normal_plc,
            None,
            false,
        );
        guard_tweak_and_non_placeable_overrides(&mut r4_scene, &keys);
        assert!(
            r4_scene.instances[i_r4].placed.model.starts_with("__vanilla_guard_"),
            "R4 excluded module must guard even plain placeables"
        );
    }

    #[test]
    fn hide_vanilla_skyboxes_marks_sb_rooms_and_preserves_pr_domes() {
        let mut scene = Scene::blank();
        let sb_mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "601DANe".to_string(),
            classification: 0,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: false,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-100.0; 3], [100.0; 3]],
            radius: 100.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["skybox".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "skybox".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });
        let sb_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "601DANe".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "601DANe".to_string(),
        };
        let i_sb = scene.add_instance_for_test(sb_mdl, sb_placed, None, false);

        hide_vanilla_skyboxes(&mut scene);
        assert!(scene.instances[i_sb].hidden);
    }

    #[test]
    fn sky_dome_presets_and_vanilla_skybox_texture_filter_work_cleanly() {
        for (preset, expected_file, expected_full) in [
            ("dantooine_golden", Some("pr_sky_dantooine.png"), false),
            ("telos_orbital", Some("pr_sky_telos.png"), false),
            ("telos_polar", Some("pr_sky_telos_polar.png"), false),
            ("telos_citadel", Some("pr_sky_telos_citadel.png"), true),
            ("dxun_storm", Some("pr_sky_dxun.png"), false),
            ("onderon_dusk", Some("pr_sky_onderon.png"), false),
            ("korriban_crimson", Some("pr_sky_korriban.png"), false),
            ("malachor_tempest", Some("pr_sky_malachor.png"), false),
            ("peragus_void", Some("pr_sky_void_peragus.png"), true),
            ("ebon_void", Some("pr_sky_ebon_void.png"), true),
            ("coruscant_golden", Some("pr_sky_coruscant.png"), false),
            ("nar_ecumenopolis", None, false),
        ] {
            assert_eq!(sky_dome_texture_file(preset), expected_file, "preset={preset}");
            assert_eq!(is_full_sphere_sky_dome(preset), expected_full, "full_sphere={preset}");
        }

        // Must catch all vanilla skybox textures (including 231telSB Object01/04/05 TEL_sb02..04)
        for sky_tex in [
            "TEL_sb01", "TEL_sb02", "TEL_sb03", "TEL_sb04", "TEL_sb05", "TEL_plan",
            "TEL_sky01", "DAN_sky3", "OND_sky1", "kor_sky01", "MAL_sky01",
            "DXN_sb05", "DXN_Jnsky1", "DXN_Stars", "PER_Stars", "PER_Stars02",
            "EBO_Per", "EBO_neb", "EBO_Sky02", "NAR_skyB", "LSP_stars02", "PER_nebula01",
        ] {
            assert!(is_vanilla_skybox_texture_name(sky_tex), "expected skybox tex `{sky_tex}` to match");
        }

        // Must spare terrain, water, force walls, pits, 3D Citadel Station exteriors, and skyline facades
        for keep_tex in [
            "TEL_grass", "TEL_water01", "TEL_Force_Wall_1", "TEL_skyin",
            "TEL_BDrp", "TEL_SStn01", "TEL_NShtl", "TEL_Stl1", "TEL_Rav",
            "OND_skyline01", "OND_skyline02", "DAN_grass07", "PER_wall01",
        ] {
            assert!(!is_vanilla_skybox_texture_name(keep_tex), "must spare non-sky tex `{keep_tex}`");
        }

        for citadel_mod in ["202tel", "203tel", "204tel", "208tel", "209tel", "221tel", "222tel"] {
            assert_eq!(implicit_orbital_sky_dome(citadel_mod), Some("telos_citadel"));
        }
        assert_eq!(implicit_orbital_sky_dome("211tel"), None);
        assert_eq!(implicit_orbital_sky_dome("207tel"), None);
    }

    #[test]
    fn room_replacements_parse_hide_submeshes_and_spawn_anchors() {
        let dir = std::env::temp_dir().join("pr_room_replacements_test");
        let models_dir = dir.join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        std::fs::write(models_dir.join("pr_ebon_cockpit_hull.glb"), b"glb").unwrap();
        std::fs::write(models_dir.join("pr_ebon_exterior.glb"), b"glb").unwrap();

        let toml_src = r#"
[models]
plc_crate = "models/pr_ebon_cockpit_hull.glb"

[[room_replacements]]
resref = "pr_ebon_cockpit_hull"
file = "models/pr_ebon_cockpit_hull.glb"
room_suffix = "ebop"
hide_nodes = ["Ship"]
offset = [1.0, -2.0, 0.5]
yaw_deg = 90.0

[[room_replacements]]
resref = "pr_ebon_exterior"
file = "models/pr_ebon_exterior.glb"
room = "201tel01"
modules = ["201tel"]
hide_nodes = ["EHawk", "Object11"]
"#;
        let parsed_map = parse_env_models_toml(toml_src, &dir);
        assert!(parsed_map.contains_key("plc_crate"));
        assert!(!parsed_map.contains_key("pr_ebon_cockpit_hull"));

        let entries = parse_room_replacements_toml(toml_src, &dir);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].resref, "pr_ebon_cockpit_hull");
        assert_eq!(entries[1].resref, "pr_ebon_exterior");
        assert_eq!(entries[0].hide_nodes, vec!["ship"]);
        assert_eq!(entries[0].offset, [1.0, -2.0, 0.5]);
        assert!((entries[0].yaw_deg - 90.0).abs() < 1e-4);

        let mut scene = Scene::blank();
        scene.area_module = "003ebo".to_string();
        let room_mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "003ebop".to_string(),
            classification: 0,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-10.0; 3], [10.0; 3]],
            radius: 10.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["Ship".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "Ship".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });
        let room_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "003ebop".to_string(),
            position: [10.0, 20.0, 3.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "003ebop".to_string(),
        };
        let room_idx = scene.add_instance_for_test(room_mdl, room_placed, None, false);
        scene.items.push(crate::scene::DrawItem {
            instance: room_idx,
            node: 0,
            name: "Ship".to_string(),
            geometry: Rc::new(Geometry {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uv0: vec![[0.0, 0.0]; 3],
                uv1: vec![[0.0, 0.0]; 3],
                indices: vec![0, 1, 2],
            }),
            skin: None,
            material: Material::default(),
            is_object: false,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        apply_room_replacements_list(&mut scene, &entries);
        assert!(
            scene.items[0].geometry.positions.is_empty(),
            "matching hide_nodes submesh must be cleared"
        );
        let spawned = scene
            .instances
            .iter()
            .find(|i| i.placed.template == "pr_ebon_cockpit_hull")
            .expect("room_replacement anchor must be spawned");
        assert_eq!(spawned.placed.kind, ObjectKind::Placeable);
        assert!((spawned.placed.position[0] - 11.0).abs() < 1e-4);
        assert!((spawned.placed.position[1] - 18.0).abs() < 1e-4);
        assert!((spawned.placed.position[2] - 3.5).abs() < 1e-4);
        assert!((spawned.placed.facing - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redeemed_anim_models_merge_with_priority_and_pr_dist_rift_is_never_guarded() {
        if vanilla_lighting_override_disabled() {
            return;
        }
        // 1. Live pack verification: `merged_env_models(None, true)` MUST include `pr_dist_rift`
        //    pointing to `models/pr_dist_rift.glb` even when `extra == None`!
        if let Some(pack_dir) = crate::discover_pack_dir()
            && pack_dir.join("redeemed_anim.toml").is_file()
        {
            let merged = merged_env_models(None, true);
            let rift_path = merged
                .get("pr_dist_rift")
                .expect("pr_dist_rift must resolve from pack/redeemed_anim.toml even when extra=None");
            assert!(
                rift_path.ends_with(Path::new("models").join("pr_dist_rift.glb")),
                "unexpected pr_dist_rift path: {}",
                rift_path.display()
            );
            assert!(rift_path.is_file(), "pr_dist_rift.glb must exist on disk");
        }

        // 2. Priority check on synthetic directory: `redeemed_anim.toml` overrides colliding keys.
        let dir = std::env::temp_dir().join("pr_rift_priority_test");
        let models_dir = dir.join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        std::fs::write(models_dir.join("pr_env_comp_pnl.glb"), b"glb").unwrap();
        std::fs::write(models_dir.join("pr_dist_rift.glb"), b"glb").unwrap();
        let env_map = parse_env_models_toml("[models]\nplc_comppnl = \"models/pr_env_comp_pnl.glb\"\n", &dir);
        let pack_map = parse_redeemed_pack_models_toml("[models]\npr_dist_rift = \"models/pr_dist_rift.glb\"\n", &dir);
        let mut combined = env_map;
        combined.extend(pack_map);
        assert!(combined.get("pr_dist_rift").is_some_and(|p| p.ends_with("pr_dist_rift.glb")));
        assert!(combined.get("plc_comppnl").is_some_and(|p| p.ends_with("pr_env_comp_pnl.glb")));
        let _ = std::fs::remove_dir_all(&dir);

        // 3. Guard safety: explicit `pr_dist_rift` template with carrier `plc_comppnl` and tint
        //    colour MUST NOT be rewritten with `__vanilla_guard_`.
        let mut scene = Scene::blank();
        let mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "plc_comppnl".to_string(),
            classification: 0x20,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-1.0; 3], [1.0; 3]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["plc_comppnl".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "plc_comppnl".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });
        let rift_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "plc_comppnl".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: Some([0.9, 0.1, 0.2]),
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "pr_dist_rift".to_string(),
        };
        let i_rift = scene.add_instance_for_test(mdl, rift_placed, None, false);
        let env_keys: HashSet<String> = ["plc_comppnl".to_string()].into_iter().collect();
        guard_tweak_and_non_placeable_overrides(&mut scene, &env_keys);
        assert_eq!(scene.instances[i_rift].placed.template, "pr_dist_rift");
        assert_eq!(scene.instances[i_rift].placed.model, "plc_comppnl");
    }

    #[test]
    fn telos_204_fountain_bench_facing_flips_only_outward_east_west_benches_idempotently() {
        let pi = std::f32::consts::PI;
        let half_pi = std::f32::consts::FRAC_PI_2;
        let fountain = [-43.61f32, -51.03];

        // Retail 204tel marble-fountain ring: 4 East/West benches face outward, 4 North/South face inward.
        let ring_benches = [
            ([-46.95, -50.43, 0.0], 0.0f32, true),       // West -> flips to PI (East, inward)
            ([-46.91, -52.07, 0.0], 0.0f32, true),       // West -> flips to PI (East, inward)
            ([-40.15, -50.44, 0.0], pi, true),           // East -> flips to 0 (West, inward)
            ([-40.11, -52.07, 0.0], pi, true),           // East -> flips to 0 (West, inward)
            ([-44.57, -48.20, 0.0], half_pi, false),     // North -> already faces South (inward)
            ([-42.95, -48.21, 0.0], half_pi, false),     // North -> already faces South (inward)
            ([-44.38, -54.09, 0.0], -half_pi, false),    // South -> already faces North (inward)
            ([-42.77, -54.09, 0.0], -half_pi, false),    // South -> already faces North (inward)
        ];
        for (pos, retail_bearing, should_flip) in ring_benches {
            let fixed = corrected_telos_fountain_bench_facing("204tel", "plc_bench", pos, retail_bearing);
            assert_eq!(fixed.is_some(), should_flip, "bench at {pos:?} flip mismatch");
            let final_yaw = fixed.unwrap_or(retail_bearing);
            // Local seat front is `-X` -> world front is `(-cos(yaw), -sin(yaw))`.
            let fx = -final_yaw.cos();
            let fy = -final_yaw.sin();
            let dx = fountain[0] - pos[0];
            let dy = fountain[1] - pos[1];
            let dot = (fx * dx + fy * dy) / (dx * dx + dy * dy).sqrt();
            assert!(dot > 0.90, "bench at {pos:?} must face inward toward fountain, dot={dot:.3}");
            // Idempotent: re-checking the corrected yaw must return None.
            assert_eq!(
                corrected_telos_fountain_bench_facing("204tel", "plc_bench", pos, final_yaw),
                None,
                "corrected bench at {pos:?} must be idempotent"
            );
        }

        // Wall-mounted 204tel benches, non-bench props, and other modules must remain untouched.
        assert_eq!(corrected_telos_fountain_bench_facing("204tel", "plc_bench", [-83.27, 3.07, 0.0], pi), None);
        assert_eq!(corrected_telos_fountain_bench_facing("204tel", "plc_bench", [-68.59, 3.79, 0.0], 0.0), None);
        assert_eq!(corrected_telos_fountain_bench_facing("204tel", "plc_chair2", [-46.95, -50.43, 0.0], 0.0), None);
        assert_eq!(corrected_telos_fountain_bench_facing("203tel", "plc_bench", [-46.95, -50.43, 0.0], 0.0), None);
        assert!(corrected_telos_fountain_bench_facing("221tel", "__vanilla_guard_plc_bench", [-46.95, -50.43, 0.0], 0.0).is_some());
    }

    #[test]
    fn room_replacements_colliders_parse_and_transform_into_world_space() {
        let dir = std::env::temp_dir().join(format!("pr_env_colliders_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(dir.join("models/test_planter.glb"), b"glTF").unwrap();

        let toml = r#"
[[room_replacements]]
resref = "pr_test_planter"
file = "models/test_planter.glb"
room = "204tele"
modules = ["204tel"]
offset = [10.0, -5.0, 0.0]
yaw_deg = 90.0
colliders = [
  [1.0, 0.0, 0.5, 0.25, 0.0, 0.0, 1.2]
]
"#;
        let parsed = parse_room_replacements_toml(toml, &dir);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].colliders.len(), 1);

        let mut scene = Scene::blank();
        scene.area_module = "204tel".to_string();
        let room_mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "204tele".to_string(),
            classification: 0x01,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-50.0; 3], [50.0; 3]],
            radius: 50.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["204tele".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "204tele".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });
        scene.add_instance_for_test(
            room_mdl,
            Placed {
                kind: ObjectKind::Room,
                object: None,
                model: "204tele".to_string(),
                position: [2.0, 3.0, 1.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: String::new(),
            },
            None,
            false,
        );

        let world = room_replacement_world_colliders(&scene, &parsed);
        assert_eq!(world.len(), 1);
        let (wc, wh, wyaw) = world[0];
        // Local (1, 0, 0.6) rotated by yaw_deg=90 -> (0, 1, 0.6), plus room (2, 3, 1) + offset (10, -5, 0) = (12, -1, 1.6)!
        assert!((wc[0] - 12.0).abs() < 1e-4, "world cx: {wc:?}");
        assert!((wc[1] - (-1.0)).abs() < 1e-4, "world cy: {wc:?}");
        assert!((wc[2] - 1.6).abs() < 1e-4, "world cz: {wc:?}");
        assert!((wh[0] - 0.5).abs() < 1e-4 && (wh[1] - 0.25).abs() < 1e-4 && (wh[2] - 0.6).abs() < 1e-4, "world half: {wh:?}");
        assert!((wyaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "world yaw: {wyaw}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn citadel_expansion_models_resolve_all_eight_committed_glbs() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let pack_dir = repo_root.join("pack");
        assert!(
            pack_dir.join("models").is_dir(),
            "expected pack/models directory at {}",
            pack_dir.display()
        );
        let map = load_citadel_expansion_models(&pack_dir);
        let expected_keys = [
            ("pr_tsf_wing_glb", "pr_tsf_wing_glb.glb"),
            ("pr_tsf_arch_glb", "pr_tsf_arch_glb.glb"),
            ("pr_cit_yard", "pr_cit_yard.glb"),
            ("pr_cit_ts40", "pr_cit_ts40.glb"),
            ("pr_orb_ts40", "pr_cit_ts40.glb"),
            ("pr_cit_cx9", "pr_cit_cx9.glb"),
            ("pr_orb_cx9", "pr_cit_cx9.glb"),
            ("pr_cit_aegis4", "pr_cit_aegis4.glb"),
            ("pr_orb_aegis4", "pr_cit_aegis4.glb"),
            ("pr_cit_viperk", "pr_cit_viperk.glb"),
            ("pr_orb_viperk", "pr_cit_viperk.glb"),
            ("pr_cit_verdant7", "pr_cit_verdant7.glb"),
            ("pr_orb_verd7", "pr_cit_verdant7.glb"),
        ];
        for (key, filename) in expected_keys {
            let path = map
                .get(key)
                .unwrap_or_else(|| panic!("missing Citadel expansion GLB key `{key}`"));
            assert!(
                path.ends_with(Path::new("models").join(filename)),
                "key `{key}` resolved to unexpected path {}",
                path.display()
            );
            let bytes = std::fs::read(path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
            assert!(
                bytes.len() > 1024 && &bytes[..4] == b"glTF",
                "resolved asset {} is not a valid non-empty GLB",
                path.display()
            );
        }
    }

    #[test]
    fn guard_preserves_meilin_korr_character_glb_and_includes_head() {
        let mut scene = Scene::blank();
        scene.area_module = "202tel".to_string();
        let mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "n_repsold_f".to_string(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["n_repsold_f".to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: "n_repsold_f".to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        });
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "n_repsold_f".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: Some("pfhb01".to_string()),
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "pr_npc_meilin_korr".to_string(),
        };
        let idx = scene.add_instance_for_test(mdl.clone(), placed, None, false);
        let mut placed_tag = scene.instances[idx].placed.clone();
        placed_tag.template = "pr_tsf_korr".to_string();
        let idx_tag = scene.add_instance_for_test(mdl, placed_tag, None, false);
        let env_keys: HashSet<String> = [
            "pr_npc_meilin_korr".to_string(),
            "pr_tsf_korr".to_string(),
        ]
        .into_iter()
        .collect();
        guard_tweak_and_non_placeable_overrides(&mut scene, &env_keys);
        assert_eq!(
            scene.instances[idx].placed.template, "pr_npc_meilin_korr",
            "Creature template pr_npc_meilin_korr must survive guard_tweak_and_non_placeable_overrides"
        );
        assert_eq!(
            scene.instances[idx_tag].placed.template, "pr_tsf_korr",
            "Creature template pr_tsf_korr must survive guard_tweak_and_non_placeable_overrides"
        );

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let glb_path = repo_root
            .join("pack")
            .join("models")
            .join("pr_npc_meilin_korr.glb");
        assert!(glb_path.is_file(), "missing {}", glb_path.display());
        let asset = crate::redeemed_glb::GlbAsset::load(&glb_path)
            .expect("pr_npc_meilin_korr.glb must load cleanly");
        assert!(
            asset.includes_head,
            "pr_npc_meilin_korr.glb must declare extras.includes_head == true"
        );
    }

    #[test]
    fn wave5_all_171_pack_binaries_and_7_toml_fragments_verify_cleanly() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let pack_dir = repo_root.join("pack");
        let tools_dir = repo_root.join("tools").join("assets");

        // 1. Verify all 7 Wave 5 TOML fragments parse strictly against real committed pack/.
        let comp_toml = std::fs::read_to_string(tools_dir.join("wave5_companions_pbr.toml"))
            .expect("read wave5_companions_pbr.toml");
        assert!(comp_toml.is_ascii(), "wave5_companions_pbr.toml must be pure ASCII");
        let comp_models = parse_redeemed_pack_models_toml(&comp_toml, &pack_dir);
        for key in [
            "pr_npc_brianna",
            "p_handmaiden",
            "handmaiden",
            "pr_npc_mikal",
            "p_disciple",
            "disciple",
        ] {
            assert!(
                comp_models.contains_key(key),
                "wave5_companions_pbr.toml missing resolved key `{key}`"
            );
        }

        let rr_specs: [(&str, usize); 6] = [
            ("peragus_harbinger_overhaul_fragment.toml", 34),
            ("nar_shaddaa_overhaul_fragment.toml", 33),
            ("telos_ascent_skybox_fragment.toml", 2),
            ("dxun_onderon_overhaul_fragment.toml", 34),
            ("dantooine_korriban_overhaul_fragment.toml", 38),
            ("malachor_emperor_fragment.toml", 24),
        ];
        for (frag, expected_len) in rr_specs {
            let text = std::fs::read_to_string(tools_dir.join(frag))
                .unwrap_or_else(|e| panic!("read {frag}: {e}"));
            assert!(text.is_ascii(), "{frag} must be strictly pure ASCII");
            let rr = parse_room_replacements_toml(&text, &pack_dir);
            assert_eq!(rr.len(), expected_len, "unexpected placement count in {frag}");
        }

        // Verify `load_citadel_expansion_models` resolves all Wave 5 GLBs + pr_tsf_holo alias.
        let exp = load_citadel_expansion_models(&pack_dir);
        for key in [
            "pr_tsf_holo",
            "pr_npc_brianna",
            "p_handmaiden",
            "handmaiden",
            "pr_npc_mikal",
            "p_disciple",
            "disciple",
            "pr_per_asteroid_drift",
            "pr_per_kolto_stasis",
            "pr_per_fuel_manifold",
            "pr_har_hull_rib",
            "pr_nar_sky_megatower",
            "pr_nar_cargo_gantry",
            "pr_nar_dock_crane",
            "pr_nar_hutt_holopylon",
            "pr_nar_refugee_barricade",
            "pr_nar_refugee_canopy",
            "pr_tel_ascent_sky",
            "pr_ebo_holo_proj",
            "pr_dxn_mando_beacon",
            "pr_dxn_sith_obelisk",
            "pr_dxn_supply_cache",
            "pr_ond_iziz_barricade",
            "pr_ond_bazaar_canopy",
            "pr_ond_plaza_lantern",
            "pr_dan_enclave_colonnade",
            "pr_dan_khoonda_relay",
            "pr_dan_field_shrine",
            "pr_kor_sith_obelisk",
            "pr_kor_tomb_brazier",
            "pr_kor_salvage_rig",
            "pr_mal_trayus_spire",
            "pr_mal_shadow_pylon",
            "pr_emp_threshold_arch",
            "pr_emp_sovereign_dais",
            "pr_mal_storm_brazier",
        ] {
            assert!(
                exp.contains_key(key),
                "load_citadel_expansion_models missing `{key}`"
            );
        }

        // 2. Verify all 171 Wave 5 pack binaries exist on disk and carry valid binary headers:
        //    31 GLBs + 19 PNGs + 1 TGA + 60 WAVs + 60 LIPs = 171 binaries.
        let mut verified = 0usize;

        let hero_glbs: [(&str, bool); 31] = [
            ("models/pr_npc_brianna.glb", true),
            ("models/pr_npc_mikal.glb", true),
            ("models/pr_per_asteroid_drift.glb", false),
            ("models/pr_per_kolto_stasis.glb", false),
            ("models/pr_per_fuel_manifold.glb", false),
            ("models/pr_har_hull_rib.glb", false),
            ("models/pr_nar_sky_megatower.glb", false),
            ("models/pr_nar_cargo_gantry.glb", false),
            ("models/pr_nar_dock_crane.glb", false),
            ("models/pr_nar_hutt_holopylon.glb", false),
            ("models/pr_nar_refugee_barricade.glb", false),
            ("models/pr_nar_refugee_canopy.glb", false),
            ("models/pr_tel_ascent_sky.glb", false),
            ("models/pr_ebo_holo_proj.glb", false),
            ("models/pr_dxn_mando_beacon.glb", false),
            ("models/pr_dxn_sith_obelisk.glb", false),
            ("models/pr_dxn_supply_cache.glb", false),
            ("models/pr_ond_iziz_barricade.glb", false),
            ("models/pr_ond_bazaar_canopy.glb", false),
            ("models/pr_ond_plaza_lantern.glb", false),
            ("models/pr_dan_enclave_colonnade.glb", false),
            ("models/pr_dan_khoonda_relay.glb", false),
            ("models/pr_dan_field_shrine.glb", false),
            ("models/pr_kor_sith_obelisk.glb", false),
            ("models/pr_kor_tomb_brazier.glb", false),
            ("models/pr_kor_salvage_rig.glb", false),
            ("models/pr_mal_trayus_spire.glb", false),
            ("models/pr_mal_shadow_pylon.glb", false),
            ("models/pr_emp_threshold_arch.glb", false),
            ("models/pr_emp_sovereign_dais.glb", false),
            ("models/pr_mal_storm_brazier.glb", false),
        ];
        for (rel, expect_head) in hero_glbs {
            let p = pack_dir.join(rel);
            let raw = std::fs::read(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
            assert!(raw.len() > 1024 && &raw[..4] == b"glTF", "bad GLB header: {rel}");
            let asset = crate::redeemed_glb::GlbAsset::load(&p)
                .unwrap_or_else(|e| panic!("parse {rel}: {e}"));
            assert!(asset.odyssey_z_up, "{rel} must declare extras.odyssey_z_up == true");
            assert!(!asset.primitives.is_empty(), "{rel} must contain mesh primitives");
            if expect_head {
                assert!(asset.includes_head, "{rel} must declare extras.includes_head == true");
            }
            verified += 1;
        }

        for rel in [
            "ui/pr_feat_tact_prec.png",
            "textures/pr_nar_ecumenopolis_albedo.png",
            "textures/pr_nar_ecumenopolis_normal.png",
            "textures/pr_nar_hutt_aurebesh_atlas.png",
            "textures/pr_nar_refugee_tarp_albedo.png",
            "textures/pr_nar_smog_gantry_albedo.png",
            "textures/pr_nar_smog_gantry_normal.png",
            "textures/pr_tel_ascent_sky.png",
            "textures/pr_dxn_mando_armor_albedo.png",
            "textures/pr_dxn_sith_basalt_albedo.png",
            "textures/pr_dxn_sith_basalt_normal.png",
            "textures/pr_ond_iziz_aurebesh_sign.png",
            "textures/pr_ond_sandstone_albedo.png",
            "textures/pr_ond_sandstone_normal.png",
            "textures/pr_mal_basalt_albedo.png",
            "textures/pr_mal_basalt_normal.png",
            "textures/pr_mal_sith_bronze_albedo.png",
            "textures/pr_mal_sith_bronze_normal.png",
            "textures/pr_emp_runic_stone_albedo.png",
        ] {
            let raw = std::fs::read(pack_dir.join(rel))
                .unwrap_or_else(|e| panic!("read {rel}: {e}"));
            assert!(
                raw.len() > 64 && &raw[..8] == b"\x89PNG\r\n\x1a\n",
                "bad PNG header: {rel}"
            );
            verified += 1;
        }

        let tga = std::fs::read(pack_dir.join("ui/pr_feat_tact_prec.tga"))
            .expect("read ui/pr_feat_tact_prec.tga");
        assert!(tga.len() >= 18 + 256 * 256 * 4, "tga too small");
        assert_eq!(tga[2], 2, "uncompressed true-color TGA");
        assert_eq!(u16::from_le_bytes([tga[12], tga[13]]), 256);
        assert_eq!(u16::from_le_bytes([tga[14], tga[15]]), 256);
        assert_eq!(tga[16], 32, "32-bit BGRA TGA");
        assert!(
            crate::resources::has_redemption_runtime_texture("pr_feat_tact_prec"),
            "resources.rs must resolve pr_feat_tact_prec runtime UI texture"
        );
        verified += 1;

        let mut vo_stems: Vec<String> = Vec::with_capacity(60);
        for idx in 1..=14 {
            vo_stems.push(format!("pr_ond_vo_dip{idx:02}"));
        }
        for idx in 1..=8 {
            vo_stems.push(format!("pr_ond_vo_cur{idx:02}"));
        }
        for idx in 5..=10 {
            vo_stems.push(format!("pr_pb_vo_var{idx:02}"));
        }
        vo_stems.push("pr_pb_vo_zor05".to_string());
        vo_stems.push("pr_pb_vo_bcn01".to_string());
        vo_stems.push("pr_pc_vo_hol05".to_string());
        for idx in 2..=7 {
            vo_stems.push(format!("pr_pc_vo_nar{idx:02}"));
        }
        for idx in 6..=7 {
            vo_stems.push(format!("pr_pd_vo_swp{idx:02}"));
        }
        for idx in [5u8, 6, 7, 8, 9, 10, 11, 12, 15] {
            vo_stems.push(format!("pr_pd_vo_flt{idx:02}"));
        }
        for idx in 1..=12 {
            vo_stems.push(format!("pr_emp_vo_{idx:02}"));
        }
        assert_eq!(
            vo_stems.len(),
            60,
            "expected 22 Onderon + 26 Phase B/C/D + 12 Postgame Sith Emperor VO stems"
        );
        for stem in &vo_stems {
            let wav = std::fs::read(pack_dir.join("override").join(format!("{stem}.wav")))
                .unwrap_or_else(|e| panic!("read {stem}.wav: {e}"));
            assert!(wav.len() > 44 && &wav[..4] == b"RIFF" && &wav[8..12] == b"WAVE");
            let lip = std::fs::read(pack_dir.join("override").join(format!("{stem}.lip")))
                .unwrap_or_else(|e| panic!("read {stem}.lip: {e}"));
            assert!(lip.len() > 16 && &lip[..8] == b"LIP V1.0");
            verified += 2;
        }
        assert_eq!(verified, 171, "all 171 Wave 5 pack binaries must be verified");

        // 3. Verify guard exemption for pr_tsf_holo, Brianna, and Mikal on ObjectKind::Creature.
        for key in [
            "pr_tsf_holo",
            "pr_npc_brianna",
            "p_handmaiden",
            "handmaiden",
            "pr_npc_mikal",
            "p_disciple",
            "disciple",
        ] {
            assert!(
                is_exempt_custom_creature_override(key),
                "`{key}` must be exempt in guard_tweak_and_non_placeable_overrides"
            );
        }
        assert!(!is_exempt_custom_creature_override("plc_crate"));
    }

    #[test]
    fn peragus_101per_admin_vista_sky_dome_and_unfogged_asteroids() {
        // Peragus (101per, 104per) and docked Harbinger (151har, 152har, 153har) share the
        // unified peragus_void full-sphere sky dome, while 154har (Malachor bridge flashback)
        // stays strictly excluded!
        for m in ["101per", "101PER", "104per", "151har", "152har", "153har", "151HAR"] {
            assert_eq!(
                implicit_orbital_sky_dome(m),
                Some("peragus_void"),
                "{m} must map to unified peragus_void orbital sky dome"
            );
        }
        assert_eq!(
            implicit_orbital_sky_dome("154har"),
            None,
            "154har (Malachor bridge) must stay strictly excluded from peragus_void"
        );
        assert_eq!(implicit_orbital_sky_dome("154HAR"), None);
        assert!(is_full_sphere_sky_dome("peragus_void"));
        let yaw = sky_dome_facing_rad("101per", "peragus_void");
        assert!(
            yaw > 0.05 && yaw < 0.35,
            "101per peragus_void yaw should frame fractured planet into South viewport (got {yaw})"
        );
        assert_eq!(sky_dome_facing_rad("104per", "peragus_void"), 0.0);

        // Vanilla 101perbl & 151harSB skybox textures (Space PER_Stars02 / HAR_Stars, Galaxy,
        // low-poly PeragusPlanet) hide cleanly while exterior station hull trusses, Harbinger
        // bulkheads, docked Peragus asteroid rock, and windows remain visible!
        assert!(is_vanilla_skybox_texture_name("PER_Stars02"));
        assert!(is_vanilla_skybox_texture_name("HAR_Stars"));
        assert!(is_vanilla_skybox_texture_name("PER_nebula01"));
        assert!(is_vanilla_skybox_texture_name("PER_Plnt01"));
        assert!(!is_vanilla_skybox_texture_name("PER_Wn01"));
        assert!(!is_vanilla_skybox_texture_name("PER_Wl01"));
        assert!(!is_vanilla_skybox_texture_name("PER_Tr02"));
        assert!(!is_vanilla_skybox_texture_name("HAR_Wl07"));
        assert!(!is_vanilla_skybox_texture_name("HAR_Wl09"));
        assert!(!is_vanilla_skybox_texture_name("PER_Rk01"));
        assert!(!is_vanilla_skybox_texture_name("V_Hammrhd01"));

        // Exterior asteroid drift replacements must spawn unfogged (`affected_by_fog == false`)
        let mut scene = Scene::blank();
        scene.area_module = "101per".to_string();
        let room_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "101peri".to_string(),
            position: [76.76, -56.03, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "101peri".to_string(),
        };
        scene.add_synthetic_item(
            "101peri",
            room_placed,
            Geometry::default(),
            Material::default(),
            false,
            true,
            true,
        );
        let entries = vec![RoomReplacement {
            resref: "pr_per_asteroid_drift".to_string(),
            file: PathBuf::from("models/pr_per_asteroid_drift.glb"),
            modules: vec!["101per".to_string()],
            room: Some("101peri".to_string()),
            room_suffix: None,
            hide_nodes: Vec::new(),
            offset: [10.0, -55.0, 14.0],
            yaw_deg: 25.0,
            colliders: Vec::new(),
        }];
        apply_room_replacements_list(&mut scene, &entries);
        let ast = scene
            .instances
            .iter()
            .find(|i| i.placed.model == "pr_per_asteroid_drift")
            .expect("asteroid replacement spawned");
        assert!(
            !ast.model.affected_by_fog,
            "Exterior space asteroids must NEVER be washed out by interior station fog"
        );
    }
}
