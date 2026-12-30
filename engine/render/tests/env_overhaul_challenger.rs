//! Gate 2 Empirical Challenger boundary & regression tests (`env_overhaul_challenger.rs`).
//!
//! Disjoint from `env_overhaul_gate.rs`. Tests boundary conditions, edge inputs, and
//! invariants across `nar_shaddaa`, `texture_upgrade`, `uv_anim`, and `sun_shadow`.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

use glam::Vec3;
use tsl_render::area::{ObjectKind, Placed};
use tsl_render::env_overhaul::{
    guard_tweak_and_non_placeable_overrides, is_full_sphere_sky_dome,
    is_vanilla_skybox_texture_name, sky_dome_texture_file,
};
use tsl_render::nar_shaddaa::{
    NarDistrict, classify_district, is_nar_shaddaa_module, is_reserved_301nar_floor_zone,
};
use tsl_render::scene::Scene;
use tsl_render::sun_shadow::{SHADOW_MAP_SIZE, compute_sun_view_proj};
use tsl_render::texture_upgrade::{
    R4_EXCLUDED_MODULES, is_character_model, is_r4_excluded_module, should_upgrade_material,
    upgrade_diffuse_rgba_with_district, upgrade_lightmap_rgba_with_district, upscale_diffuse_rgba,
    upscale_lightmap_rgba,
};
use tsl_render::uv_anim::UvScroll;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct EnvVarGuard {
    _lock: MutexGuard<'static, ()>,
    key: &'static str,
    prev: Option<String>,
}

impl EnvVarGuard {
    fn set(key: &'static str, val: Option<&str>) -> Self {
        let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::env::var(key).ok();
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
        unsafe {
            match &self.prev {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }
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
fn nar_shaddaa_excludes_371nar_across_case_and_whitespace() {
    for excluded in ["371nar", "371NAR", " 371nar ", "\t371NaR\n", "371nar\r"] {
        assert!(
            !is_nar_shaddaa_module(excluded),
            "swoop track `{excluded:?}` must never be treated as a Nar Shaddaa overhaul module"
        );
        assert_eq!(
            classify_district(excluded),
            None,
            "swoop track `{excluded:?}` must have no NarDistrict"
        );
    }

    for non_nar in ["", "   ", "211tel", "510ond", "601dan", "300nar", "372nar", "301nar_extra"] {
        assert!(!is_nar_shaddaa_module(non_nar), "unexpected match for `{non_nar:?}`");
        assert_eq!(classify_district(non_nar), None);
    }

    for included in ["301nar", " 301NAR ", "\t306NaR\n", "304nar", "352nar"] {
        assert!(is_nar_shaddaa_module(included), "expected `{included:?}` to be included");
        assert!(classify_district(included).is_some());
    }
}

#[test]
fn reserved_301nar_floor_zones_protect_phase_a_bazaar_holonet_ufc_and_korr() {
    // North Bazaar stalls (`pr_nar_stall_sp`, `pr_nar_stall_arm`), arches, Pikk, and HoloNet kiosk
    let north_bazaar_and_holonet = [
        (-18.5, 22.0), // pr_holonet_kiosk
        (-1.5, 27.6),  // Daro stall
        (-11.0, 27.6), // Vexxa stall
        (4.5, 25.0),   // NE arch
        (-16.5, 25.0), // NW arch
        (-6.5, 22.8),  // North rug cluster
        (-7.2, 25.2),  // Pikk spawn
    ];
    for (x, y) in north_bazaar_and_holonet {
        assert!(
            is_reserved_301nar_floor_zone(x, y),
            "North Bazaar / HoloNet point ({x}, {y}) must be reserved"
        );
    }

    // West Bazaar stalls, arches, cargo clusters, and Korr's 4 patrol waypoints
    let west_bazaar_and_korr = [
        (-25.0, 12.0),  // WN arch
        (-25.0, -14.5), // WS arch
        (-27.6, 5.5),   // West spice stall
        (-27.6, -4.5),  // West arms stall
        (-22.5, 0.5),   // West rug 1
        (-22.8, -10.0), // West rug 2
        (-24.2, 10.0),  // Korr patrol 0
        (-24.2, 3.0),   // Korr patrol 1
        (-24.2, -4.5),  // Korr patrol 2
        (-24.2, -11.5), // Korr patrol 3
    ];
    for (x, y) in west_bazaar_and_korr {
        assert!(
            is_reserved_301nar_floor_zone(x, y),
            "West Bazaar / Korr patrol point ({x}, {y}) must be reserved"
        );
    }

    // East Ring UFC center, Braxo, and north pylons
    let east_ufc = [
        (24.6, -12.5), // Vorgath / pit center
        (24.6, -6.5),  // Braxo
        (21.8, -9.0),  // NW pylon
        (27.4, -9.0),  // NE pylon
    ];
    for (x, y) in east_ufc {
        assert!(
            is_reserved_301nar_floor_zone(x, y),
            "East UFC point ({x}, {y}) must be reserved"
        );
    }

    // Unreserved outer perimeter / chasm coordinates remain available for backdrop props
    assert!(!is_reserved_301nar_floor_zone(-60.0, 50.0));
    assert!(!is_reserved_301nar_floor_zone(55.0, -45.0));
}

#[test]
fn texture_upgrade_blocks_requested_character_and_weapon_prefixes() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);

    let blocked_models = [
        "p_bastila",
        "P_BASTILA",
        " p_bastila ",
        "n_atton",
        "N_ATTON",
        "c_kathhound",
        "C_KATHHOUND",
        "pmh01",
        "PMH01",
        "pfba01",
        "PFBA01",
        "s_redeemed",
        "S_REDEEMED",
        "w_lghtsbr",
        "W_LGHTSBR",
    ];

    for model in blocked_models {
        assert!(
            is_character_model(model),
            "`{model}` must be flagged as a character/creature/weapon model"
        );
        for kind in [ObjectKind::Room, ObjectKind::Placeable, ObjectKind::Door] {
            let placed = placed_fixture(kind, model);
            assert!(
                !should_upgrade_material("301nar", &placed),
                "`{model}` ({kind:?}) must not be upgraded"
            );
        }
    }

    // Non-character placeables & rooms on eligible modules remain allowed
    assert!(should_upgrade_material(
        "601dan",
        &placed_fixture(ObjectKind::Placeable, "plc_crate")
    ));
}

#[test]
fn texture_upgrade_skips_154har_across_all_object_kinds_and_casing() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);

    for module in ["154har", "154HAR", " 154har ", "\t154HaR\n"] {
        for (kind, model) in [
            (ObjectKind::Room, "151har01"),
            (ObjectKind::Room, "151harsb"),
            (ObjectKind::Placeable, "plc_comppnl"),
            (ObjectKind::Door, "dor_har01"),
        ] {
            assert!(
                !should_upgrade_material(module, &placed_fixture(kind, model)),
                "154har (`{module}`) must skip texture_upgrade for {kind:?} `{model}` so malachor_bridge.rs is never double-lifted"
            );
        }
    }

    // Sanity check: sibling Harbinger module 151har is not skipped
    assert!(should_upgrade_material(
        "151har",
        &placed_fixture(ObjectKind::Room, "151har01")
    ));
}

#[test]
fn linear_uv_scroll_moves_when_vanilla_uvjitter_is_zero() {
    // Vanilla UvScroll clamps offset to [0, 0] whenever uvjitter == 0.0
    let vanilla = UvScroll::new(true, [0.35, -0.15], 0.0).expect("valid UvScroll");
    assert_eq!(vanilla.jitter_range(), 0);
    assert_eq!(vanilla.offset_at(0.5), [0.0, 0.0]);
    assert_eq!(vanilla.offset_at(2.5), [0.0, 0.0]);

    // linear_offset_at bypasses the zero-jitter clamp for marquees & traffic lanes
    let a = UvScroll::linear_offset_at([0.35, -0.15], 0.5);
    let b = UvScroll::linear_offset_at([0.35, -0.15], 2.5);
    assert!((a[0] - 0.175).abs() < 1e-5, "expected u=0.175 at t=0.5, got {}", a[0]);
    assert!((b[0] - 0.875).abs() < 1e-5, "expected u=0.875 at t=2.5, got {}", b[0]);
    assert!(
        (b[0] - a[0]).abs() > 0.5 && (b[1] - a[1]).abs() > 0.1,
        "linear_offset_at must advance across time: a={a:?}, b={b:?}"
    );
    for uv in [a, b] {
        assert!(uv[0].is_finite() && (0.0..1.0).contains(&uv[0]));
        assert!(uv[1].is_finite() && (0.0..1.0).contains(&uv[1]));
    }

    // Boundary safety: negative time clamps to 0; non-finite velocities sanitize to 0
    assert_eq!(UvScroll::linear_offset_at([0.5, 0.5], -3.0), [0.0, 0.0]);
    assert_eq!(UvScroll::linear_offset_at([f32::NAN, f32::INFINITY], 2.5), [0.0, 0.0]);
}

#[test]
fn compute_sun_view_proj_stays_finite_and_texel_snapped_near_zenith() {
    let focus = Vec3::new(12.34, -56.78, 9.10);
    let half_extent = 85.0;
    let texel = (2.0 * half_extent) / (SHADOW_MAP_SIZE as f32);

    let zenith_dirs = [
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1e-4, -1e-4, 1.0),
        Vec3::new(0.0, 0.0, -1.0),
        Vec3::ZERO, // degenerate fallback
    ];

    for dir in zenith_dirs {
        let vp = compute_sun_view_proj(focus, dir, half_extent);
        assert!(
            vp.to_cols_array().iter().all(|v| v.is_finite()),
            "sun_view_proj had non-finite entry for dir={dir:?}: {vp:?}"
        );

        // Sub-texel camera jitter (< 0.1 texel) should snap identically in shadow NDC
        let sub_texel_focus = focus + Vec3::new(texel * 0.05, -texel * 0.04, 0.0);
        let vp_jitter = compute_sun_view_proj(sub_texel_focus, dir, half_extent);
        assert!(vp_jitter.to_cols_array().iter().all(|v| v.is_finite()));

        let clip_a = vp.project_point3(Vec3::ZERO);
        let clip_b = vp_jitter.project_point3(Vec3::ZERO);
        assert!(
            (clip_a.x - clip_b.x).abs() < 1e-4 && (clip_a.y - clip_b.y).abs() < 1e-4,
            "sub-texel focus jitter shifted shadow projection for dir={dir:?}: {clip_a:?} vs {clip_b:?}"
        );
    }
}

#[test]
fn upscale_2x_boundary_dimensions_alpha_cutout_and_no_purple_nar_cast() {
    // Boundary: < 4px stays 1x; 4px..=512px doubles to 2x; > 512px stays 1x without VRAM bloat.
    let tiny = vec![128u8; 3 * 3 * 4];
    assert_eq!(upscale_diffuse_rgba(3, 3, &tiny, None, false).0, 3);

    let min_ok = vec![128u8; 4 * 4 * 4];
    let (w4, h4, d4) = upscale_diffuse_rgba(4, 4, &min_ok, None, false);
    assert_eq!((w4, h4, d4.len()), (8, 8, 8 * 8 * 4));

    let max_ok = vec![128u8; 512 * 4 * 4];
    let (w512, h512, _) = upscale_diffuse_rgba(512, 4, &max_ok, None, false);
    assert_eq!((w512, h512), (1024, 8));

    let over_cap = vec![128u8; 513 * 4 * 4];
    let (w513, h513, _) = upscale_diffuse_rgba(513, 4, &over_cap, None, false);
    assert_eq!((w513, h513), (513, 4));

    // Lightmap 2x boundary: 256px -> 512px; 260px -> 260px.
    let lm_max = vec![80u8; 256 * 4 * 4];
    let (lm_w1, lm_h1, _) = upscale_lightmap_rgba(256, 4, &lm_max, None);
    assert_eq!((lm_w1, lm_h1), (512, 8));
    let lm_over = vec![80u8; 260 * 4 * 4];
    let (lm_w2, lm_h2, _) = upscale_lightmap_rgba(260, 4, &lm_over, None);
    assert_eq!((lm_w2, lm_h2), (260, 4));

    // Envmap-alpha textures (`is_envmap_alpha = true`) must NOT bleed RGB across low-alpha pixels.
    let mut env_tex = vec![0u8; 8 * 8 * 4];
    for y in 0..8usize {
        for x in 0..8usize {
            let off = (y * 8 + x) * 4;
            if x < 4 {
                env_tex[off..off + 4].copy_from_slice(&[200, 180, 160, 255]);
            } else {
                // Dark chrome panel with low envmap reflectivity alpha = 2
                env_tex[off..off + 4].copy_from_slice(&[20, 20, 20, 2]);
            }
        }
    }
    let (ew, eh, env_up) = upscale_diffuse_rgba(8, 8, &env_tex, None, true);
    assert_eq!((ew, eh), (16, 16));
    let far_right = &env_up[(4 * 16 + 14) * 4..(4 * 16 + 14) * 4 + 4];
    assert!(
        far_right[0] < 60 && far_right[3] <= 8,
        "envmap-alpha dark chrome pixel should not be overwritten by cutout dilation: {far_right:?}"
    );

    // Nar Shaddaa lore-accurate district grading: Affluent stays neutral-warm (ZERO purple wash),
    // Poor shifts warm sodium-amber, ToxicJekk shifts cyanogen-emerald.
    let gray = [128u8, 128, 128, 255];
    let aff_d = upgrade_diffuse_rgba_with_district(1, 1, &gray, Some(NarDistrict::Affluent));
    let poor_d = upgrade_diffuse_rgba_with_district(1, 1, &gray, Some(NarDistrict::Poor));
    let tox_d = upgrade_diffuse_rgba_with_district(1, 1, &gray, Some(NarDistrict::ToxicJekk));
    assert!(aff_d[0] >= aff_d[2], "Affluent diffuse must not wash blue/purple: {aff_d:?}");
    assert!(poor_d[0] > poor_d[2], "Poor diffuse must stay warm ochre/amber: {poor_d:?}");
    assert!(tox_d[1] > tox_d[0] && tox_d[1] > tox_d[2], "ToxicJekk diffuse must stay cyanogen: {tox_d:?}");

    let aff_lm = upgrade_lightmap_rgba_with_district(1, 1, &gray, Some(NarDistrict::Affluent));
    let poor_lm = upgrade_lightmap_rgba_with_district(1, 1, &gray, Some(NarDistrict::Poor));
    let tox_lm = upgrade_lightmap_rgba_with_district(1, 1, &gray, Some(NarDistrict::ToxicJekk));
    assert!(aff_lm[0] >= aff_lm[2], "Affluent lightmap must not wash purple: {aff_lm:?}");
    assert!(poor_lm[0] > poor_lm[2], "Poor lightmap must warm toward sodium-amber: {poor_lm:?}");
    assert!(tox_lm[1] > tox_lm[0] && tox_lm[1] > tox_lm[2], "ToxicJekk lightmap must stay cyanogen: {tox_lm:?}");
}

#[test]
fn sky_dome_mapping_full_sphere_and_vanilla_skybox_texture_filter() {
    let expected = [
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
    ];
    for (tag, file, sphere) in expected {
        assert_eq!(sky_dome_texture_file(tag), file, "sky_dome_texture_file mismatch for `{tag}`");
        assert_eq!(is_full_sphere_sky_dome(tag), sphere, "is_full_sphere_sky_dome mismatch for `{tag}`");
    }

    // Vanilla skybox cube-wall textures must be detected (eliminating 231tel vertical seam),
    // while terrain/water/skyline/pit textures remain spared.
    for sky_tex in [
        "TEL_sb02",
        "DAN_sky1",
        "OND_sky5",
        "DXN_Jnsky1",
        "PER_Stars01",
        "PER_nebula01",
        "EBO_Per",
        "EBO_neb",
        "nar_skyb",
    ] {
        assert!(is_vanilla_skybox_texture_name(sky_tex), "expected `{sky_tex}` to be caught as vanilla skybox");
    }
    for keep_tex in ["OND_skyline01", "TEL_skyin", "dan_grass07", "kor_water01", "tel_force_wall", "nar_wl07", "m36_rock"] {
        assert!(!is_vanilla_skybox_texture_name(keep_tex), "must NOT hide real world texture `{keep_tex}`");
    }
}

#[test]
fn r4_excluded_modules_block_env_override_guards_and_texture_upgrades() {
    let _guard = EnvVarGuard::set("PR_VANILLA_LIGHTING", None);
    let keys: HashSet<String> = ["plc_crate", "plc_barrel2", "plc_metalbox"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let ascii = "newmodel plc_barrel2\nbeginmodelgeom plc_barrel2\nnode dummy plc_barrel2\nparent NULL\nendnode\nendmodelgeom plc_barrel2\ndonemodel plc_barrel2\n";
    let mdl = Rc::new(tsl_formats::mdl::Model::parse_ascii(ascii.as_bytes()).expect("mdl"));

    assert_eq!(R4_EXCLUDED_MODULES.len(), 6);
    for &r4 in R4_EXCLUDED_MODULES {
        assert!(is_r4_excluded_module(r4));
        assert!(is_r4_excluded_module(&format!(" {} ", r4.to_ascii_uppercase())));
        assert!(!should_upgrade_material(r4, &placed_fixture(ObjectKind::Room, "room01")));
        assert!(!should_upgrade_material(r4, &placed_fixture(ObjectKind::Placeable, "plc_barrel2")));

        let mut scene = Scene::blank();
        scene.area_module = r4.to_string();
        let idx = scene.add_instance_for_test(
            mdl.clone(),
            placed_fixture(ObjectKind::Placeable, "plc_barrel2"),
            None,
            false,
        );
        guard_tweak_and_non_placeable_overrides(&mut scene, &keys);
        assert!(
            scene.instances[idx].placed.model.starts_with("__vanilla_guard_"),
            "R4 module `{r4}` must guard even untinted placeables from env_models.toml overrides"
        );
    }
}
