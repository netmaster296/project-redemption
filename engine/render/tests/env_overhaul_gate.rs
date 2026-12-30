//! Black-box Gate 1 acceptance tests for Project Redemption Environment Overhaul (M1–M4).
//!
//! Exercises only public `tsl_render` APIs and on-disk `pack/` manifests without modifying
//! any product code or game files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use glam::Vec3;
use toml_edit::DocumentMut;
use tsl_render::area::{Area, ObjectKind, Placed};
use tsl_render::env_overhaul::{
    decode_png_rgba, is_allowed_env_override_key, is_full_sphere_sky_dome,
    load_env_redeemed_models, parse_env_models_toml, sky_dome_texture_file,
};
use tsl_render::nar_shaddaa::{
    FlickerLight, NarDistrict, NarShaddaaState, classify_district, is_nar_shaddaa_module,
    is_reserved_301nar_floor_zone, update_nar_shaddaa,
};
use tsl_render::planetary_lighting::{
    PlanetaryLightingCatalog, vanilla_lighting_override_disabled,
};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::scene::{Light, Scene};
use tsl_render::texture_upgrade::{
    MAX_DIFFUSE_UPSCALE_SRC, MAX_LIGHTMAP_UPSCALE_SRC, R4_EXCLUDED_MODULES as UPGRADE_R4_EXCLUDED,
    is_character_model, is_r4_excluded_module, should_upgrade_material, upgrade_diffuse_rgba,
    upgrade_lightmap_rgba, upgrade_lightmap_rgba_with_district, upscale_diffuse_rgba,
    upscale_lightmap_rgba,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

const IN_SCOPE_87_MODULES: &[&str] = &[
    // Ebon Hawk (8)
    "001ebo", "002ebo", "003ebo", "004ebo", "005ebo", "006ebo", "007ebo", "012ebo",
    // Peragus (6)
    "101per", "102per", "103per", "104per", "105per", "106per",
    // Harbinger (4)
    "151har", "152har", "153har", "154har",
    // Telos (20)
    "201tel", "202tel", "203tel", "204tel", "205tel", "207tel", "208tel", "209tel",
    "220tel", "221tel", "222tel", "225tel", "231tel", "232tel", "233tel", "235tel",
    "261tel", "262tel", "298tel", "299tel",
    // Nar Shaddaa (10)
    "301nar", "302nar", "303nar", "304nar", "305nar", "306nar", "307nar", "350nar",
    "351nar", "352nar",
    // Dxun (6)
    "401dxn", "402dxn", "403dxn", "404dxn", "410dxn", "411dxn",
    // Onderon (7)
    "501ond", "502ond", "503ond", "504ond", "506ond", "511ond", "512ond",
    // Dantooine (7)
    "601dan", "602dan", "603dan", "604dan", "605dan", "610dan", "650dan",
    // Korriban (4)
    "701kor", "702kor", "710kor", "711kor",
    // Ravager (3)
    "851nih", "852nih", "853nih",
    // Malachor V (10)
    "901mal", "902mal", "903mal", "904mal", "905mal", "906mal", "907mal", "908mal",
    "909mal", "925mal",
    // Coruscant & Dev (2)
    "950cor", "devroom",
];

const R4_EXCLUDED_MODULES: &[&str] = &[
    "211tel", "371nar", "510ond", "107per", "421dxn", "505ond",
];

struct EnvVarGuard {
    _lock: MutexGuard<'static, ()>,
    key: &'static str,
    prev: Option<String>,
}

impl EnvVarGuard {
    fn set(key: &'static str, val: Option<&str>) -> Self {
        let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::env::var(key).ok();
        // SAFETY: serialized across all env-sensitive tests in this integration binary via ENV_LOCK.
        unsafe {
            match val {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
        Self { _lock: lock, key, prev }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        // SAFETY: serialized by ENV_LOCK held for the lifetime of this guard.
        unsafe {
            match &self.prev {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

fn repo_pack_dir() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .join("pack");
    assert!(pack.is_dir(), "expected pack/ at {}", pack.display());
    pack
}

fn placed_fixture(kind: ObjectKind, model: &str) -> Placed {
    Placed {
        kind,
        object: None,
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
        template: model.to_string(),
    }
}

#[test]
fn planetary_lighting_covers_87_excludes_r4_and_satisfies_exterior_invariants() {
    let pack_dir = repo_pack_dir();
    let cat = PlanetaryLightingCatalog::load_from_pack(&pack_dir)
        .expect("pack/lighting/planetary_lighting.toml must load");

    assert_eq!(IN_SCOPE_87_MODULES.len(), 87);
    assert_eq!(
        cat.modules.len(),
        87,
        "planetary_lighting.toml must contain exactly 87 modules, got {}",
        cat.modules.len()
    );

    for &m in IN_SCOPE_87_MODULES {
        assert!(
            cat.get(m).is_some(),
            "in-scope module {m} missing from planetary_lighting.toml"
        );
    }
    for &excl in R4_EXCLUDED_MODULES {
        assert!(
            cat.get(excl).is_none(),
            "R4 excluded module {excl} must not appear in planetary_lighting.toml"
        );
    }

    let mut exterior_count = 0usize;
    let mut skylit_count = 0usize;
    let mut checked_sky_files: HashSet<&'static str> = HashSet::new();
    let tex_dir = pack_dir.join("textures");

    for (name, ov) in &cat.modules {
        let len = Vec3::from(ov.sun_direction).length();
        assert!(
            (len - 1.0).abs() < 1e-4,
            "{name}: sun_direction must be normalized, got length {len}"
        );
        if matches!(ov.category.as_str(), "planetary_exterior" | "void_exterior") {
            exterior_count += 1;
            assert!(ov.sun_shadows, "{name}: exterior must enable sun_shadows");
            assert!(
                ov.sun_intensity >= 0.65,
                "{name}: exterior sun_intensity {} < 0.65",
                ov.sun_intensity
            );
            assert!(
                ov.sun_direction[2] >= 0.25,
                "{name}: exterior sun_direction.z {} < 0.25",
                ov.sun_direction[2]
            );
            assert!(ov.sky_dome.is_some(), "{name}: exterior must specify a sky_dome");
        } else if ov.sun_shadows {
            skylit_count += 1;
            assert!(
                (0.40..=0.60).contains(&ov.shadow_strength),
                "{name}: skylit interior shadow_strength {} out of [0.40, 0.60]",
                ov.shadow_strength
            );
        }

        // Verify every referenced sky_dome maps to a valid panoramic PNG on disk.
        if let Some(sky) = ov.sky_dome.as_deref() {
            if let Some(fname) = sky_dome_texture_file(sky) {
                if checked_sky_files.insert(fname) {
                    let p = tex_dir.join(fname);
                    assert!(p.is_file(), "missing sky dome panorama: {}", p.display());
                    let bytes = std::fs::read(&p).expect("read sky PNG");
                    let (w, h, rgba) =
                        decode_png_rgba(&bytes).expect("sky dome PNG must decode cleanly");
                    assert!(
                        w >= 2048 && h >= 1024,
                        "{fname}: expected panoramic >=2048x1024, got {w}x{h}"
                    );
                    assert_eq!(rgba.len(), (w * h * 4) as usize);
                    // Bloom-safe sky dome RGB ceiling (<= 212/255 < glow.rs 216/255 threshold).
                    let peak_rgb = rgba
                        .chunks_exact(4)
                        .map(|px| px[0].max(px[1]).max(px[2]))
                        .max()
                        .unwrap_or(0);
                    assert!(
                        peak_rgb <= 212,
                        "{fname}: sky dome peak RGB {peak_rgb} exceeds bloom-safe ceiling 212"
                    );
                }
            } else {
                assert_eq!(
                    sky, "nar_ecumenopolis",
                    "{name}: unexpected unmapped sky_dome `{sky}`"
                );
            }
        }

        // Lore-accurate Nar Shaddaa lighting palette guards (zero grape-purple / neon wash).
        if matches!(
            name.as_str(),
            "301nar" | "302nar" | "303nar" | "306nar" | "307nar" | "350nar"
        ) {
            let fc = ov.fog_colour.expect("Nar Shaddaa fog_colour");
            let sd = ov.sun_diffuse.expect("Nar Shaddaa sun_diffuse");
            assert!(
                fc[0] > fc[2],
                "{name}: Nar Shaddaa smog fog_colour {fc:?} must be warm amber-ochre (R > B)"
            );
            assert!(
                sd[0] > sd[2],
                "{name}: Nar Shaddaa rim sun_diffuse {sd:?} must be warm (R > B)"
            );
            assert!(
                ov.hemi_sky[0] >= ov.hemi_sky[2],
                "{name}: Nar Shaddaa hemi_sky {:?} must not wash purple (R >= B)",
                ov.hemi_sky
            );
        } else if matches!(name.as_str(), "304nar" | "305nar") {
            let fc = ov.fog_colour.expect("Jekk'Jekk Tarr fog_colour");
            assert!(
                fc[1] > fc[0] && fc[1] > fc[2],
                "{name}: Jekk'Jekk Tarr fog_colour {fc:?} must remain cyanogen-emerald"
            );
        }
    }

    assert!(
        exterior_count >= 20,
        "expected >= 20 exterior modules, found {exterior_count}"
    );
    assert_eq!(
        skylit_count, 6,
        "expected 6 skylit interiors (106per, 201tel, 306nar, 307nar, 650dan, 950cor), found {skylit_count}"
    );
    assert!(
        checked_sky_files.len() >= 11,
        "expected all 11 dedicated per-planet pr_sky_*.png panoramas verified, got {}",
        checked_sky_files.len()
    );
    assert!(is_full_sphere_sky_dome("ebon_void"));
    assert!(is_full_sphere_sky_dome("peragus_void"));
    assert!(is_full_sphere_sky_dome("telos_citadel"));
    assert!(!is_full_sphere_sky_dome("dantooine_golden"));
    assert!(!is_full_sphere_sky_dome("coruscant_golden"));
}

#[test]
fn env_models_toml_loads_forbids_r4_keys_and_all_glbs_exist_on_disk() {
    let pack_dir = repo_pack_dir();
    let manifest_path = pack_dir.join("env_models.toml");
    let toml_text = std::fs::read_to_string(&manifest_path)
        .expect("pack/env_models.toml must be readable");
    let doc = toml_text
        .parse::<DocumentMut>()
        .expect("pack/env_models.toml must parse as valid TOML");

    let forbidden_exact: HashSet<&str> = [
        "pr_sera_vane",
        "pr_furnace_boss",
        "pr_swoop_paddock",
        "pr_flight_deck",
        "plc_pazaak",
        "plc_hmnskel",
        "plc_rsldcrps",
        "plc_ssldcrps",
        "plc_bnthcrps",
        "plc_koltank2",
        "plc_bdroid",
        "plc_brokndrd",
        "plc_invis",
        "plc_inveb",
        "plc_dblk",
        "plc_blockage",
    ]
    .into_iter()
    .collect();
    let forbidden_corpse_or_invis_prefixes = [
        "l_",
        "plc_gencrps",
        "plc_chewd",
        "plc_chwd",
        "plc_robo",
        "plc_subdroid",
        "plc_invis",
        "plc_inveb",
        "plc_swp",
        "plc_jnkswp",
    ];

    let mut expected_count = 0usize;
    let mut env_count = 0usize;
    let mut nar_count = 0usize;
    for section in ["models", "nar_models"] {
        let table = doc
            .get(section)
            .and_then(|item| item.as_table())
            .unwrap_or_else(|| panic!("missing [{section}] table in env_models.toml"));
        for (raw_key, val) in table.iter() {
            let key = raw_key.trim().to_ascii_lowercase();
            assert!(
                is_allowed_env_override_key(&key),
                "[{section}] key `{raw_key}` violates R4 character/door/swoop/space filter"
            );
            assert!(
                !forbidden_exact.contains(key.as_str()),
                "[{section}] key `{raw_key}` is an R4/corpse/mis-mapped forbidden exact asset"
            );
            assert!(
                !forbidden_corpse_or_invis_prefixes
                    .iter()
                    .any(|p| key.starts_with(p)),
                "[{section}] key `{raw_key}` matches forbidden corpse/droid/seated/invisible prefix"
            );
            let rel = val
                .as_str()
                .unwrap_or_else(|| panic!("[{section}].{raw_key} must be a string path"))
                .trim();
            assert!(
                rel.ends_with(".glb"),
                "[{section}].{raw_key} must reference a .glb, got `{rel}`"
            );
            let resolved = pack_dir.join(rel);
            assert!(
                resolved.is_file(),
                "[{section}].{raw_key} references missing .glb: {}",
                resolved.display()
            );
            let hdr = std::fs::read(&resolved).expect("read glb");
            assert!(
                hdr.len() >= 20 && &hdr[0..4] == b"glTF" && u32::from_le_bytes(hdr[4..8].try_into().unwrap()) == 2,
                "[{section}].{raw_key} GLB `{rel}` is not a valid glTF v2 binary"
            );
            expected_count += 1;
            if section == "models" {
                env_count += 1;
            } else {
                nar_count += 1;
            }
        }
    }

    assert!(
        env_count >= 35,
        "expected expanded [models] catalog (>= 35 verified retail keys), got {env_count}"
    );
    assert!(
        nar_count >= 9,
        "expected expanded [nar_models] catalog (>= 9 props incl. billboard/arch/stall), got {nar_count}"
    );

    let parsed = parse_env_models_toml(&toml_text, &pack_dir);
    assert_eq!(
        parsed.len(),
        expected_count,
        "parsed env_models.toml count must match raw valid entries"
    );
    for (k, path) in &parsed {
        assert!(is_allowed_env_override_key(k));
        assert!(path.is_file(), "resolved path missing: {}", path.display());
    }

    // Negative gate checks for R4 filter
    for blocked in [
        "p_kreia",
        "n_atton",
        "c_kath",
        "pmhc01",
        "pfhb01",
        "pmbbm01",
        "pfbs01",
        "s_female01",
        "w_lsabre01",
        "dor_per05",
        "swp_bike01",
        "pr_swp_test",
        "sc_fighter01",
        "g_i_medkit01",
        "i_datapad01",
        "pr_sera_vane",
        "pr_furnace_boss",
    ] {
        assert!(
            !is_allowed_env_override_key(blocked),
            "is_allowed_env_override_key must reject `{blocked}`"
        );
    }
}

#[test]
fn texture_upgrade_skips_character_prefixes_creatures_weapons_and_154har() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);
    assert!(!vanilla_lighting_override_disabled());

    for prefix_model in [
        "p_atton",
        "N_Twilek01",
        "c_kinrath",
        "pmhc02",
        "PFHB01",
        "pmb01",
        "pfb02",
        "s_male01",
        "w_blaster01",
        "pr_sera_vane",
        "pr_furnace_boss",
    ] {
        assert!(
            is_character_model(prefix_model),
            "{prefix_model} must be classified as character/weapon"
        );
        assert!(
            !should_upgrade_material("301nar", &placed_fixture(ObjectKind::Placeable, prefix_model)),
            "{prefix_model} must be skipped by texture_upgrade"
        );
    }

    assert!(!should_upgrade_material(
        "301nar",
        &placed_fixture(ObjectKind::Creature, "plc_crate")
    ));
    assert!(!should_upgrade_material(
        "301nar",
        &placed_fixture(ObjectKind::Item, "plc_crate")
    ));
    assert!(!should_upgrade_material(
        "154har",
        &placed_fixture(ObjectKind::Room, "151har01")
    ));
    assert!(!should_upgrade_material(
        "154HAR",
        &placed_fixture(ObjectKind::Placeable, "plc_crate")
    ));
    assert!(!should_upgrade_material(
        "",
        &placed_fixture(ObjectKind::Placeable, "plc_crate")
    ));
    for &r4 in UPGRADE_R4_EXCLUDED {
        assert!(is_r4_excluded_module(r4));
        assert!(
            !should_upgrade_material(r4, &placed_fixture(ObjectKind::Room, "room01")),
            "R4 module {r4} must be excluded from texture_upgrade"
        );
    }

    assert!(should_upgrade_material(
        "301nar",
        &placed_fixture(ObjectKind::Room, "301nara")
    ));
    assert!(should_upgrade_material(
        "601dan",
        &placed_fixture(ObjectKind::Placeable, "plc_crate")
    ));
    assert!(should_upgrade_material(
        "101per",
        &placed_fixture(ObjectKind::Door, "dor_per05")
    ));

    // Verify 1× fallback alpha preservation and bloom-safe luminance caps.
    let src = [255u8, 250, 240, 77, 0, 0, 0, 211];
    let diff = upgrade_diffuse_rgba(2, 1, &src);
    assert_eq!(diff[3], 77);
    assert_eq!(diff[7], 211);
    assert!(diff[0] <= 236 && diff[1] <= 236 && diff[2] <= 236);

    let lm = upgrade_lightmap_rgba(2, 1, &src);
    assert_eq!(lm[3], 77);
    assert_eq!(lm[7], 211);
    assert!(lm[0] <= 200 && lm[1] <= 200 && lm[2] <= 200);
    assert!(lm[4] >= 8 && lm[5] >= 8 && lm[6] >= 8);

    // Verify true 2× super-resolution upscaling dimensions & alpha-cutout preservation.
    assert_eq!(MAX_DIFFUSE_UPSCALE_SRC, 512);
    assert_eq!(MAX_LIGHTMAP_UPSCALE_SRC, 256);
    let mut cutout = vec![0u8; 16 * 16 * 4];
    for y in 0..16usize {
        for x in 0..16usize {
            let off = (y * 16 + x) * 4;
            if (4..12).contains(&x) && (4..12).contains(&y) {
                cutout[off..off + 4].copy_from_slice(&[88, 142, 62, 255]); // foliage green
            } else {
                cutout[off..off + 4].copy_from_slice(&[0, 0, 0, 0]); // transparent black bg
            }
        }
    }
    let (uw, uh, up_rgba) = upscale_diffuse_rgba(16, 16, &cutout, None, false);
    assert_eq!((uw, uh), (32, 32), "16x16 diffuse must 2x upscale to 32x32");
    assert_eq!(up_rgba.len(), 32 * 32 * 4);
    // Cutout edge pixels (alpha > 0) must stay clean green with zero dark-black halo bleed.
    for px in up_rgba.chunks_exact(4) {
        assert!(px[0] <= 236 && px[1] <= 236 && px[2] <= 236);
        if px[3] >= 128 {
            assert!(
                px[1] >= 110,
                "alpha-cutout edge pixel suffered dark halo bleed: {px:?}"
            );
        }
    }
    // High-res diffuse (> 512px) stays 1x without VRAM bloat.
    let large = vec![128u8; 520 * 4 * 4];
    let (lw, lh, _) = upscale_diffuse_rgba(520, 4, &large, None, false);
    assert_eq!((lw, lh), (520, 4), ">512px diffuse must stay 1x");

    // Lightmap <= 256px 2x upscales smoothly and stays <= 0.78 bloom cap.
    let lm_src = vec![96u8; 16 * 16 * 4];
    let (lm_w, lm_h, lm_up) = upscale_lightmap_rgba(16, 16, &lm_src, None);
    assert_eq!((lm_w, lm_h), (32, 32), "16x16 lightmap must 2x upscale to 32x32");
    assert!(lm_up.chunks_exact(4).all(|px| px[0] <= 200 && px[1] <= 200 && px[2] <= 200));

    // Lore-accurate Nar Shaddaa Affluent lightmap grading: NO grape-purple/blue wash!
    let neutral_mid = [120u8, 120, 120, 255];
    let aff_lm = upgrade_lightmap_rgba_with_district(1, 1, &neutral_mid, Some(NarDistrict::Affluent));
    assert!(
        aff_lm[0] >= aff_lm[2],
        "NarDistrict::Affluent midtone must not wash purple/blue (expected R >= B, got {aff_lm:?})"
    );
}

#[test]
fn nar_shaddaa_module_scope_301_zones_and_time_step_invariants() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);

    let expected_nar = [
        ("301nar", NarDistrict::Affluent),
        ("302nar", NarDistrict::Poor),
        ("303nar", NarDistrict::Poor),
        ("304nar", NarDistrict::ToxicJekk),
        ("305nar", NarDistrict::ToxicJekk),
        ("306nar", NarDistrict::Affluent),
        ("307nar", NarDistrict::Affluent),
        ("350nar", NarDistrict::Poor),
        ("351nar", NarDistrict::Affluent),
        ("352nar", NarDistrict::Affluent),
    ];
    for (m, expected_dist) in expected_nar {
        assert!(is_nar_shaddaa_module(m), "{m} must be in Nar Shaddaa scope");
        assert_eq!(classify_district(m), Some(expected_dist));
    }

    assert!(!is_nar_shaddaa_module("371nar"));
    assert!(!is_nar_shaddaa_module("371NAR"));
    assert_eq!(classify_district("371nar"), None);

    // 301nar phase_a Bazaar/HoloNet/Korr/UFC floor zones remain reserved.
    assert!(is_reserved_301nar_floor_zone(-10.0, 24.0));
    assert!(is_reserved_301nar_floor_zone(-24.2, 3.0));
    assert!(is_reserved_301nar_floor_zone(24.6, -9.5));
    assert!(!is_reserved_301nar_floor_zone(45.0, 45.0));

    // Offline light-flicker stepping via public update_nar_shaddaa + Scene::update.
    let mut blank = Scene::blank();
    blank.lights.push(Light {
        position: Vec3::new(0.0, 0.0, 2.0),
        colour: Vec3::new(0.95, 0.25, 0.60),
        plain: Vec3::new(0.95, 0.25, 0.60),
        radius: 12.0,
        ambient_only: false,
        lights_objects: true,
        affect_dynamic: true,
        dynamic_type: true,
        shadow: false,
        dyn_type: 1,
        priority: 3,
        fading: false,
        shadow_radius: 0.0,
        vertical: 0.0,
        owner: 0,
        node: None,
        base: (Vec3::new(0.95, 0.25, 0.60), 12.0, 1.0),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    blank.nar_shaddaa = Some(NarShaddaaState {
        module: "306nar".to_string(),
        district: Some(NarDistrict::Affluent),
        speeders: Vec::new(),
        lights: vec![FlickerLight {
            light_idx: 0,
            base_color: Vec3::new(0.95, 0.25, 0.60),
            base_radius: 12.0,
            freq_hz: 1.5,
            phase: 0.0,
            flicker_depth: 0.30,
        }],
    });
    update_nar_shaddaa(&mut blank, 0.1);
    let c0 = blank.lights[0].colour;
    update_nar_shaddaa(&mut blank, 1.3);
    let c1 = blank.lights[0].colour;
    assert!(c1.is_finite() && (c1 - c0).length() > 0.01);

    // If retail KOTOR II data is present, verify live 306nar speeders and lights step cleanly across time.
    if let Some(install) = tsl_render::discover_install()
        && let Ok(mut res) = Resources::new(&install, Some("306nar"), DEFAULT_TEXTURE_PACK)
    {
        let area = Area::load(&mut res, "306nar", true).expect("306nar Area::load");
        let mut scene = Scene::build(&mut res, &area, 0.2);
        let ns = scene
            .nar_shaddaa
            .as_ref()
            .expect("306nar should attach NarShaddaaState")
            .clone();
        assert!(!ns.speeders.is_empty(), "306nar must have animated sky speeders");
        assert!(!ns.lights.is_empty(), "306nar must have flickering neon lights");

        let spd_inst = ns.speeders[0].instance;
        let light_idx = ns.lights[0].light_idx;
        let p0 = Vec3::from(scene.instances[spd_inst].placed.position);
        let lc0 = scene.lights[light_idx].colour;

        scene.update(1.7);
        let p1 = Vec3::from(scene.instances[spd_inst].placed.position);
        let lc1 = scene.lights[light_idx].colour;

        assert!(p1.is_finite() && (p1 - p0).length() > 0.5, "speeder must move across time");
        assert!(lc1.is_finite() && (lc1 - lc0).length() > 1e-4, "neon light must flicker across time");
    }
}

#[test]
fn pr_vanilla_lighting_bypasses_lighting_env_models_textures_and_nar_shaddaa() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", Some("1"));
    assert!(vanilla_lighting_override_disabled());

    assert!(
        PlanetaryLightingCatalog::load_default().modules.is_empty(),
        "PR_VANILLA_LIGHTING=1 must return an empty PlanetaryLightingCatalog"
    );
    assert!(
        load_env_redeemed_models().is_empty(),
        "PR_VANILLA_LIGHTING=1 must return empty env_models"
    );
    assert!(
        !should_upgrade_material("301nar", &placed_fixture(ObjectKind::Room, "301nara")),
        "PR_VANILLA_LIGHTING=1 must bypass texture_upgrade"
    );

    if let Some(install) = tsl_render::discover_install()
        && let Ok(mut res) = Resources::new(&install, Some("306nar"), DEFAULT_TEXTURE_PACK)
    {
        let area = Area::load(&mut res, "306nar", true).expect("306nar Area::load");
        let scene = Scene::build(&mut res, &area, 0.0);
        assert!(
            scene.nar_shaddaa.is_none(),
            "PR_VANILLA_LIGHTING=1 must bypass Nar Shaddaa overrides"
        );
    }
}

#[test]
fn nar_shaddaa_skyline_textures_decode_cleanly_with_zero_neon_skybox_wash() {
    let pack_dir = repo_pack_dir();
    let tex_dir = pack_dir.join("textures");

    for (fname, min_w, min_h) in [
        ("pr_nar_skyline.png", 2048u32, 1024u32),
        ("pr_nar_signs_atlas.png", 1024, 1024),
        ("pr_nar_vert_signs.png", 512, 512),
        ("pr_nar_traffic_lanes.png", 1024, 256),
    ] {
        let p = tex_dir.join(fname);
        assert!(p.is_file(), "missing Nar Shaddaa texture: {}", p.display());
        let bytes = std::fs::read(&p).expect("read Nar Shaddaa PNG");
        let (w, h, rgba) = decode_png_rgba(&bytes).expect("decode Nar Shaddaa PNG");
        assert!(w >= min_w && h >= min_h, "{fname}: expected >= {min_w}x{min_h}, got {w}x{h}");
        assert_eq!(rgba.len(), (w * h * 4) as usize);

        if fname == "pr_nar_skyline.png" {
            // Check anti-neon-bleed invariant on pr_nar_skyline.png:
            // lore-accurate amber-ochre smog ecumenopolis must have warm mean RGB (R >= B)
            // and < 5% oversaturated neon magenta/cyan pixels.
            let total = (w as usize) * (h as usize);
            let mut sum_r = 0u64;
            let mut sum_b = 0u64;
            let mut neon_cnt = 0usize;
            for px in rgba.chunks_exact(4) {
                let r = px[0] as f32 / 255.0;
                let g = px[1] as f32 / 255.0;
                let b = px[2] as f32 / 255.0;
                sum_r += px[0] as u64;
                sum_b += px[2] as u64;
                let maxc = r.max(g).max(b);
                let minc = r.min(g).min(b);
                let sat = if maxc > 1e-4 { (maxc - minc) / maxc } else { 0.0 };
                let is_neon_magenta = sat > 0.55 && maxc > 0.35 && r > g + 0.15 && b > g + 0.15;
                let is_neon_cyan = sat > 0.60 && maxc > 0.40 && g > r + 0.20 && b > r + 0.20;
                if is_neon_magenta || is_neon_cyan {
                    neon_cnt += 1;
                }
            }
            let mean_r = sum_r as f64 / total as f64;
            let mean_b = sum_b as f64 / total as f64;
            let neon_pct = (neon_cnt as f64 * 100.0) / total as f64;
            assert!(
                mean_r >= mean_b,
                "pr_nar_skyline.png must stay warm amber-ochre smog (mean R {mean_r:.1} < mean B {mean_b:.1})"
            );
            assert!(
                neon_pct <= 5.0,
                "pr_nar_skyline.png neon-bleed regression: {neon_pct:.2}% neon magenta/cyan pixels (> 5%)"
            );
        }
    }
}

#[test]
fn scene_build_and_2x_upscale_load_time_regression_gate() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);
    let Some(install) = tsl_render::discover_install() else {
        return;
    };

    // Measure Area::load + Scene::build (including parallel 2x texture super-res, sky dome,
    // and Nar Shaddaa assembly) on representative exterior modules.
    let budget_secs = if cfg!(debug_assertions) { 12.0f64 } else { 2.0f64 };
    for module in ["601dan", "301nar"] {
        let t0 = Instant::now();
        let Ok(mut res) = Resources::new(&install, Some(module), DEFAULT_TEXTURE_PACK) else {
            return;
        };
        let area = Area::load(&mut res, module, true)
            .unwrap_or_else(|e| panic!("{module} Area::load failed: {e}"));
        let scene = Scene::build(&mut res, &area, 0.0);
        let elapsed = t0.elapsed().as_secs_f64();
        assert!(!scene.items.is_empty(), "{module}: Scene::build produced empty scene");
        assert!(
            elapsed < budget_secs,
            "{module}: Area::load + Scene::build took {elapsed:.3}s (exceeded budget {budget_secs:.1}s)"
        );
    }
}
