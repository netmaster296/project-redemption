//! Melee Weapon PBR Overhaul Loader & Isolation Rules (`pack/weapon_models.toml`).
//!
//! Strictly scoped to KOTOR II **melee** weapons (`ObjectKind::Item` + standalone `--model`
//! preview) and NEVER touches lightsabers (`w_lghtsbr*`, `w_dblsbr*`, `w_shortsbr*`),
//! blasters, grenades, rockets, creature claws, characters, doors, or placeables.
//!
//! Reserves **Bit 4 (`16`)** of `hemi_flags` (`hemi_sky.w` in `redeemed_pbr.wgsl`) for
//! directional honed-steel blade sheen, ground-contact AO exemption on held weapons, and
//! lore-accurate 3951 BBY ultrasonic vibro-resonance (zero overlap with Bit 0 fog, Bit 1
//! furnace pulse, or Bits 2–3 fountain-water).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::area::ObjectKind;
use crate::planetary_lighting::vanilla_lighting_override_disabled;

/// `hemi_flags` (`hemi_sky.w`) Bit 4 reserved exclusively for melee weapon PBR materials
/// (directional anisotropic honed-steel sheen + ultrasonic vibro-resonance when `pulse_hz > 4.0`).
pub const VIBRO_RESONANCE_FLAG: u32 = 16;

/// Exhaustive allowlist of retail KOTOR II melee weapon `.mdl` prefixes (`baseitems.2da`
/// rows `0..=7`, `78..=80`, `93` — excluding lightsabers `8..=10` and creature claws `81..=84`).
pub const ALLOWED_MELEE_WEAPON_PREFIXES: &[&str] = &[
    "w_vbroshort_", // Row 5:  Vibro_Blade (incl. Vibrocutter `002`, Zabrak `003`)
    "w_vbroswrd_",  // Row 3:  Vibro_Sword (incl. Echani `002`, Sith Tremor `003`, Ancient `006`)
    "w_vbrdblswd_", // Row 7:  Vibro_Double_Blade (incl. Sith War `002`, Zhaboka `003`, Trandoshan `004`)
    "w_shortswrd_", // Row 4:  Short_Sword (incl. Rodian `002`, Ryyk `003`, Death Blade `004`)
    "w_lngswrd_",   // Row 2:  Long_Sword (incl. Shyarn `003`, Trandoshan `005`)
    "w_dblswrd_",   // Row 6:  Double_Bladed_Sword
    "w_stunbaton_", // Row 1:  Stun_Baton (incl. Peragus Plasma Torch `005`!)
    "w_qtrstaff_",  // Row 0:  Quarter_Staff (telescoping `001..003`)
    "w_forcepike_", // Row 93: Force_Pike / Gand Shockstaff
    "w_gaffi_",     // Row 78: Ghaffi_Stick
    "w_waraxe_",    // Row 80: Gammorean_Battleaxe (incl. Arg'garok `002`, Cleaver `003`)
    "w_warblade_",  // Row 79: Wookie_Warblade (Freyyr's Warblade)
];

/// Defense-in-depth explicit denylist guaranteeing lightsabers, blasters, throwables, and
/// non-melee items can NEVER be overridden by `weapon_models.toml`.
const DENIED_WEAPON_PREFIXES: &[&str] = &[
    "w_lghtsbr",
    "w_dblsbr",
    "w_shortsbr",
    "w_sbr",
    "w_blstr",
    "w_hvyblstr",
    "w_hldoblst",
    "w_ionblstr",
    "w_dsrpt",
    "w_sonic",
    "w_ionrfl",
    "w_bowcstr",
    "w_rptnblstr",
    "w_hvrptbltr",
    "w_laser",
    "w_lfire",
    "w_gren",
    "w_fraggren",
    "w_stungren",
    "w_thermdet",
    "w_poisngren",
    "w_flashgren",
    "w_adhsvgren",
    "w_cryobgren",
    "w_firegren",
    "w_iongren",
    "w_rok",
    "w_rock",
    "w_mine",
    "w_cr",
    "w_null",
    "w_notready",
];

/// Returns `true` iff `key` is a valid retail KOTOR II **melee** weapon model name
/// (never a lightsaber, blaster, grenade, rocket, creature claw, character, door, or placeable).
pub fn is_allowed_melee_weapon_key(key: &str) -> bool {
    let low = key.trim().to_ascii_lowercase();
    if low.is_empty() || !low.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    if DENIED_WEAPON_PREFIXES.iter().any(|p| low.starts_with(p)) {
        return false;
    }
    ALLOWED_MELEE_WEAPON_PREFIXES.iter().any(|p| low.starts_with(p))
}

/// Returns `true` when `PR_VANILLA_WEAPONS=1` or `PR_VANILLA_LIGHTING=1` disables melee weapon overrides.
pub fn weapon_overhaul_disabled() -> bool {
    if vanilla_lighting_override_disabled() {
        return true;
    }
    std::env::var("PR_VANILLA_WEAPONS")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

/// Returns `true` if melee weapon override key `key` is permitted to override `inst`:
/// - Any equipped/held `ObjectKind::Item` weapon (PC, companions, or NPCs in `rhand`/`lhand`), OR
/// - Standalone `--model <weapon>` viewer root (`object.is_none() && attach.is_none()` with exact model match).
/// Never applies to placeables, doors, or gameplay creatures.
pub fn is_valid_weapon_override_for_instance(key: &str, inst: &crate::scene::Instance) -> bool {
    if !is_allowed_melee_weapon_key(key) {
        return false;
    }
    if inst.placed.kind == ObjectKind::Item {
        return true;
    }
    // Standalone `redemption.exe --model w_vbroswrd_001` creates a single synthetic root with
    // `object == None, attach == None, placed.model == name, placed.template == name`.
    inst.placed.object.is_none()
        && inst.attach.is_none()
        && inst.placed.model.trim().eq_ignore_ascii_case(key)
        && inst.placed.template.trim().eq_ignore_ascii_case(key)
}

/// Returns [`VIBRO_RESONANCE_FLAG`] (`16`, Bit 4 of `hemi_flags`) for melee weapon PBR materials
/// (`pr_wpn_*`), zero for all non-weapon materials.
#[inline]
pub fn weapon_material_pulse_bit(mat_name: &str) -> u32 {
    let low = mat_name.trim().to_ascii_lowercase();
    if low.starts_with("pr_wpn_") {
        VIBRO_RESONANCE_FLAG
    } else {
        0
    }
}

/// Parses `pack/weapon_models.toml` (`[models]` table) relative to `pack_dir`, keeping ONLY
/// strictly allowlisted melee weapon keys whose `.glb` files exist on disk under `pack_dir`.
pub fn parse_weapon_models_toml(toml_text: &str, pack_dir: &Path) -> HashMap<String, PathBuf> {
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
        if !is_allowed_melee_weapon_key(&key) {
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

/// Discovers the `pack/` directory containing `weapon_models.toml` across `tsl_resman::overlays()`,
/// `crate::discover_pack_dir()`, executable ancestors, working directory, cargo manifest root,
/// and `%LOCALAPPDATA%/ProjectRedemption/pack`.
pub fn discover_weapon_pack_dir() -> Option<PathBuf> {
    let has_manifest = |dir: &Path| dir.join("weapon_models.toml").is_file();

    for overlay in tsl_resman::overlays() {
        let sub = overlay.join("pack");
        if has_manifest(&sub) {
            return Some(sub);
        }
        if has_manifest(&overlay) {
            return Some(overlay);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let cand = cwd.join("pack");
        if has_manifest(&cand) {
            return Some(cand);
        }
    }
    let manifest_pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("pack");
    if has_manifest(&manifest_pack) {
        return Some(manifest_pack);
    }
    if let Some(pack_dir) = crate::discover_pack_dir()
        && has_manifest(&pack_dir)
    {
        return Some(pack_dir);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for rel in ["pack", "../pack", "../../pack", "../../../pack"] {
            let cand = exe_dir.join(rel);
            if has_manifest(&cand) {
                return Some(cand);
            }
        }
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        let cand = PathBuf::from(local).join("ProjectRedemption").join("pack");
        if has_manifest(&cand) {
            return Some(cand);
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.is_empty()
        {
            let cand = PathBuf::from(xdg).join("ProjectRedemption").join("pack");
            if has_manifest(&cand) {
                return Some(cand);
            }
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
        {
            let cand = PathBuf::from(home).join(".local").join("share").join("ProjectRedemption").join("pack");
            if has_manifest(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

/// Discovers `pack/weapon_models.toml` and returns all valid melee weapon `.glb` overrides
/// (empty when `PR_VANILLA_LIGHTING=1`, `PR_VANILLA_WEAPONS=1`, or manifest absent).
pub fn load_weapon_redeemed_models() -> HashMap<String, PathBuf> {
    if weapon_overhaul_disabled() {
        return HashMap::new();
    }
    let Some(pack_dir) = discover_weapon_pack_dir() else {
        return HashMap::new();
    };
    let manifest_path = pack_dir.join("weapon_models.toml");
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return HashMap::new();
    };
    parse_weapon_models_toml(&text, &pack_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use crate::area::Placed;
    use tsl_world::ObjectId;
    use crate::scene::Scene;

    fn dummy_model(name: &str) -> Rc<tsl_formats::mdl::Model> {
        Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: name.to_string(),
            classification: 0x20,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-0.2; 3], [0.2, 0.2, 1.0]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec![name.to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: name.to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: tsl_formats::mdl::Part::None,
            }],
            animations: Vec::new(),
        })
    }

    #[test]
    fn melee_weapon_allowlist_covers_all_melee_and_blocks_all_sabers_and_blasters() {
        let allowed = [
            "w_vbroshort_001", "w_vbroshort_002", "w_vbroshort_003", "w_vbroshort_004",
            "w_vbroswrd_001", "w_vbroswrd_002", "w_vbroswrd_003", "w_vbroswrd_004",
            "w_vbroswrd_005", "w_vbroswrd_006",
            "w_vbrdblswd_001", "w_vbrdblswd_002", "w_vbrdblswd_003", "w_vbrdblswd_004",
            "w_shortswrd_001", "w_shortswrd_004",
            "w_lngswrd_001", "w_lngswrd_005",
            "w_dblswrd_001", "w_dblswrd_004",
            "w_stunbaton_001", "w_stunbaton_005",
            "w_qtrstaff_001", "w_qtrstaff_003",
            "w_forcepike_001",
            "w_gaffi_001",
            "w_waraxe_001", "w_waraxe_002", "w_waraxe_003",
            "w_warblade_001",
        ];
        for key in allowed {
            assert!(is_allowed_melee_weapon_key(key), "expected melee key `{key}` to be allowed");
        }

        // Exhaustive lightsaber, blaster, throwable, creature-claw, and non-weapon denylist
        let denied = [
            // All lightsabers MUST NEVER match!
            "w_lghtsbr_001", "w_lghtsbr_002", "w_lghtsbr_005", "w_lghtsbr_010",
            "w_dblsbr_001", "w_dblsbr_005", "w_dblsbr_009",
            "w_shortsbr_001", "w_shortsbr_009",
            "w_sbrcrstl",
            // All blasters & repeaters MUST NEVER match!
            "w_blstrpstl_001", "w_blstrpstl_014",
            "w_hvyblstr_001", "w_hldoblst_001",
            "w_ionblstr_001", "w_dsrptpstl_001", "w_sonicpstl_001",
            "w_blstrrfl_001", "w_blstrcrbn_001",
            "w_ionrfl_001", "w_bowcstr_001", "w_dsrptrfl_001", "w_sonicrfl_001",
            "w_rptnblstr_001", "w_hvrptbltr_001",
            // Grenades, rockets, lasers, mines, creature natural weapons, props & characters
            "w_fraggren_001", "w_stungren_001", "w_thermdet_001",
            "w_rokconc", "w_laserfire_r", "w_minef", "w_crslash", "w_null_001",
            "plc_crate", "dor_per05", "n_kreia", "p_atton", "pmbim",
        ];
        for key in denied {
            assert!(!is_allowed_melee_weapon_key(key), "forbidden key `{key}` MUST be rejected");
        }
    }

    #[test]
    fn parse_weapon_models_toml_filters_sabers_blasters_and_path_traversal() {
        let dir = std::env::temp_dir().join("pr_weapon_models_parse_test");
        let models_dir = dir.join("models");
        std::fs::create_dir_all(&models_dir).unwrap();
        for f in ["pr_wpn_vibroblade.glb", "pr_wpn_vibrosword.glb", "pr_wpn_plasma_torch.glb", "bad.glb"] {
            std::fs::write(models_dir.join(f), b"glb").unwrap();
        }

        let toml_src = r#"
[models]
w_vbroshort_001 = "models/pr_wpn_vibroblade.glb"
w_vbroswrd_001 = "models/pr_wpn_vibrosword.glb"
w_stunbaton_005 = "models/pr_wpn_plasma_torch.glb"
# Forbidden entries that MUST be ignored even if present on disk:
w_lghtsbr_001 = "models/bad.glb"
w_dblsbr_001 = "models/bad.glb"
w_shortsbr_001 = "models/bad.glb"
w_blstrpstl_001 = "models/bad.glb"
w_blstrrfl_001 = "models/bad.glb"
plc_crate = "models/bad.glb"
# Path traversal & missing file MUST be ignored:
w_vbroshort_002 = "../models/bad.glb"
w_vbroshort_003 = "models/does_not_exist.glb"
"#;
        let parsed = parse_weapon_models_toml(toml_src, &dir);
        assert_eq!(parsed.len(), 3);
        assert!(parsed.contains_key("w_vbroshort_001"));
        assert!(parsed.contains_key("w_vbroswrd_001"));
        assert!(parsed.contains_key("w_stunbaton_005"));
        assert!(!parsed.contains_key("w_lghtsbr_001"));
        assert!(!parsed.contains_key("w_dblsbr_001"));
        assert!(!parsed.contains_key("w_shortsbr_001"));
        assert!(!parsed.contains_key("w_blstrpstl_001"));
        assert!(!parsed.contains_key("w_blstrrfl_001"));
        assert!(!parsed.contains_key("plc_crate"));
        assert!(!parsed.contains_key("w_vbroshort_002"));
        assert!(!parsed.contains_key("w_vbroshort_003"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn weapon_instance_routing_allows_items_and_model_preview_only() {
        let mut scene = Scene::blank();
        let mdl = dummy_model("w_vbroswrd_001");
        let base_placed = Placed {
            kind: ObjectKind::Item,
            object: Some(ObjectId(42)),
            model: "w_vbroswrd_001".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "p_exile".to_string(),
        };

        // 1. Equipped ObjectKind::Item attached to a hand bone -> ALLOWED for melee key, REJECTED for saber.
        let i_item = scene.add_instance_for_test(mdl.clone(), base_placed.clone(), Some((0, 0)), false);
        assert!(is_valid_weapon_override_for_instance("w_vbroswrd_001", &scene.instances[i_item]));
        assert!(!is_valid_weapon_override_for_instance("w_lghtsbr_001", &scene.instances[i_item]));
        assert!(!is_valid_weapon_override_for_instance("w_blstrpstl_001", &scene.instances[i_item]));

        // 2. Standalone `--model w_vbroswrd_001` preview (`object=None, attach=None, model==template==key`) -> ALLOWED.
        let preview_placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "w_vbroswrd_001".to_string(),
            template: "w_vbroswrd_001".to_string(),
            ..base_placed.clone()
        };
        let i_preview = scene.add_instance_for_test(mdl.clone(), preview_placed, None, false);
        assert!(is_valid_weapon_override_for_instance("w_vbroswrd_001", &scene.instances[i_preview]));

        // 3. Real world Creature / Placeable / Door -> REJECTED.
        let real_creature = Placed {
            kind: ObjectKind::Creature,
            object: Some(ObjectId(7)),
            model: "w_vbroswrd_001".to_string(),
            template: "w_vbroswrd_001".to_string(),
            ..base_placed.clone()
        };
        let i_cre = scene.add_instance_for_test(mdl.clone(), real_creature, None, false);
        assert!(!is_valid_weapon_override_for_instance("w_vbroswrd_001", &scene.instances[i_cre]));

        let real_plc = Placed {
            kind: ObjectKind::Placeable,
            object: Some(ObjectId(8)),
            model: "w_vbroswrd_001".to_string(),
            template: "w_vbroswrd_001".to_string(),
            ..base_placed
        };
        let i_plc = scene.add_instance_for_test(mdl, real_plc, None, false);
        assert!(!is_valid_weapon_override_for_instance("w_vbroswrd_001", &scene.instances[i_plc]));
    }

    #[test]
    fn vibro_resonance_flag_uses_reserved_bit4_and_targets_weapon_materials_only() {
        assert_eq!(VIBRO_RESONANCE_FLAG, 16);
        assert_eq!(VIBRO_RESONANCE_FLAG & 0b0000_1111, 0, "must not collide with fog(1), furnace(2), or water(4,8)");
        assert_eq!(weapon_material_pulse_bit("pr_wpn_vibro_blade"), VIBRO_RESONANCE_FLAG);
        assert_eq!(weapon_material_pulse_bit("PR_WPN_steel_edge"), VIBRO_RESONANCE_FLAG);
        assert_eq!(weapon_material_pulse_bit("pr_wpn_grip_leather"), VIBRO_RESONANCE_FLAG);
        assert_eq!(weapon_material_pulse_bit("pr_sw_durasteel"), 0);
        assert_eq!(weapon_material_pulse_bit("pr_skin_face"), 0);
        assert_eq!(weapon_material_pulse_bit("furnace_core"), 0);
    }

    #[test]
    fn quarterstaff_power_anims_drive_telescoping_lid_target() {
        use crate::redeemed_glb::{PlaceableLidTarget, resolve_placeable_lid_target};

        let mut scene = Scene::blank();
        let mdl = dummy_model("w_qtrstaff_001");
        let placed = Placed {
            kind: ObjectKind::Item,
            object: Some(ObjectId(99)),
            model: "w_qtrstaff_001".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "p_exile".to_string(),
        };
        let idx = scene.add_instance_for_test(mdl, placed, Some((0, 0)), false);

        assert_eq!(resolve_placeable_lid_target(&scene.instances[idx], None), PlaceableLidTarget::Closed);
        assert_eq!(resolve_placeable_lid_target(&scene.instances[idx], Some("off")), PlaceableLidTarget::Closed);
        assert_eq!(resolve_placeable_lid_target(&scene.instances[idx], Some("powered")), PlaceableLidTarget::Open);

        scene.instances[idx].clock = 0.325;
        match resolve_placeable_lid_target(&scene.instances[idx], Some("powerup")) {
            PlaceableLidTarget::Opening(p) => assert!((p - 0.5).abs() < 0.05, "expected ~0.5 opening, got {p}"),
            other => panic!("expected Opening for powerup, got {other:?}"),
        }
        match resolve_placeable_lid_target(&scene.instances[idx], Some("powerdown")) {
            PlaceableLidTarget::Closing(p) => assert!((p - 0.5).abs() < 0.05, "expected ~0.5 closing, got {p}"),
            other => panic!("expected Closing for powerdown, got {other:?}"),
        }
    }

    #[test]
    fn repo_weapon_models_toml_loads_all_41_melee_weapons_and_valid_glbs() {
        let Some(pack_dir) = discover_weapon_pack_dir() else {
            return;
        };
        let manifest_path = pack_dir.join("weapon_models.toml");
        let text = std::fs::read_to_string(&manifest_path).expect("read weapon_models.toml");
        let map = parse_weapon_models_toml(&text, &pack_dir);

        let expected_retail_melee = [
            "w_vbroshort_001", "w_vbroshort_002", "w_vbroshort_003", "w_vbroshort_004",
            "w_vbroswrd_001", "w_vbroswrd_002", "w_vbroswrd_003", "w_vbroswrd_004",
            "w_vbroswrd_005", "w_vbroswrd_006",
            "w_vbrdblswd_001", "w_vbrdblswd_002", "w_vbrdblswd_003", "w_vbrdblswd_004",
            "w_shortswrd_001", "w_shortswrd_002", "w_shortswrd_003", "w_shortswrd_004",
            "w_lngswrd_001", "w_lngswrd_002", "w_lngswrd_003", "w_lngswrd_004", "w_lngswrd_005",
            "w_dblswrd_001", "w_dblswrd_002", "w_dblswrd_003", "w_dblswrd_004",
            "w_stunbaton_001", "w_stunbaton_002", "w_stunbaton_003", "w_stunbaton_004", "w_stunbaton_005",
            "w_qtrstaff_001", "w_qtrstaff_002", "w_qtrstaff_003",
            "w_forcepike_001",
            "w_gaffi_001",
            "w_waraxe_001", "w_waraxe_002", "w_waraxe_003",
            "w_warblade_001",
        ];
        assert_eq!(expected_retail_melee.len(), 41);
        for key in expected_retail_melee {
            assert!(map.contains_key(key), "pack/weapon_models.toml missing retail melee weapon `{key}`");
        }
        assert!(map.keys().all(|k| is_allowed_melee_weapon_key(k)));

        // Validate every unique GLB file parses cleanly with odyssey_z_up=true and Bit 4 material flags.
        let mut unique_paths: Vec<PathBuf> = map.values().cloned().collect();
        unique_paths.sort();
        unique_paths.dedup();
        assert!(unique_paths.len() >= 25, "expected >= 25 distinct melee weapon GLBs, got {}", unique_paths.len());

        for path in &unique_paths {
            let asset = crate::redeemed_glb::GlbAsset::load(path)
                .unwrap_or_else(|e| panic!("failed to load {}: {e}", path.display()));
            assert!(asset.odyssey_z_up, "{} must declare extras.odyssey_z_up = true", path.display());
            assert!(!asset.primitives.is_empty(), "{} has no primitives", path.display());
            assert!(!asset.materials.is_empty(), "{} has no materials", path.display());
            for mat in &asset.materials {
                assert_eq!(
                    weapon_material_pulse_bit(&mat.name),
                    VIBRO_RESONANCE_FLAG,
                    "material `{}` in {} must start with `pr_wpn_` to activate Bit 4 sheen/resonance",
                    mat.name,
                    path.display()
                );
            }
            if path.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.starts_with("pr_wpn_qtrstaff_")) {
                let lid_nodes = asset.nodes.iter().filter(|n| n.lid.is_some()).count();
                assert!(
                    lid_nodes >= 4,
                    "telescoping quarterstaff {} must expose >= 4 articulated pr_lid nodes, got {lid_nodes}",
                    path.display()
                );
            }
        }
    }

    #[test]
    fn weapon_pbr_gpu_routes_melee_items_and_excludes_sabers_and_blasters() {
        let Some(pack_dir) = discover_weapon_pack_dir() else {
            return;
        };
        let sword_glb = pack_dir.join("models").join("pr_wpn_vibrosword.glb");
        if !sword_glb.is_file() {
            return;
        }
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else {
            return;
        };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("weapon_test_globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let mut pbr = crate::redeemed_glb::RedeemedPbrGpu::new(&device, &queue, &globals_layout, 1);
        let mut overrides = HashMap::new();
        overrides.insert("w_vbroswrd_001".to_string(), sword_glb.clone());
        // Defense-in-depth: even if a rogue caller passed saber/blaster keys into RedeemedPbrGpu,
        // `is_valid_override_for_instance` MUST still refuse them on `ObjectKind::Item`!
        overrides.insert("w_lghtsbr_001".to_string(), sword_glb.clone());
        overrides.insert("w_blstrpstl_001".to_string(), sword_glb);
        pbr.load_overrides(&device, &queue, &overrides);

        let mut scene = Scene::blank();
        let make_item = |model: &str| Placed {
            kind: ObjectKind::Item,
            object: Some(ObjectId(77)),
            model: model.to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "p_exile".to_string(),
        };
        let i_sword = scene.add_instance_for_test(dummy_model("w_vbroswrd_001"), make_item("w_vbroswrd_001"), Some((0, 0)), false);
        let i_saber = scene.add_instance_for_test(dummy_model("w_lghtsbr_001"), make_item("w_lghtsbr_001"), Some((0, 0)), false);
        let i_blaster = scene.add_instance_for_test(dummy_model("w_blstrpstl_001"), make_item("w_blstrpstl_001"), Some((0, 0)), false);
        let i_preview = scene.add_instance_for_test(
            dummy_model("w_vbroswrd_001"),
            Placed {
                kind: ObjectKind::Creature,
                object: None,
                model: "w_vbroswrd_001".to_string(),
                template: "w_vbroswrd_001".to_string(),
                ..make_item("w_vbroswrd_001")
            },
            None,
            false,
        );

        assert!(pbr.handles_instance(&scene, i_sword), "equipped melee vibrosword Item must be handled");
        assert!(pbr.handles_instance(&scene, i_preview), "standalone --model melee vibrosword must be handled");
        assert!(!pbr.handles_instance(&scene, i_saber), "lightsaber Item must NEVER be overridden");
        assert!(!pbr.handles_instance(&scene, i_blaster), "blaster Item must NEVER be overridden");
    }
}
