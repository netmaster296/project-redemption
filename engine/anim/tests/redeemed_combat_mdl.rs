//! Headless integration tests against the shipped `pack/s_redeemed_combat.mdl` and
//! `pack/s_pr_furnace_boss.mdl`: verifies `tsl-formats::mdl::Model::load` + `tsl-anim`
//! (`ClipMetadataCatalog`, `AnimEventToken::parse_strict`, `BoneMask`, `ClipBinding`, 5-layer
//! `PoseGraph`, `form_stance_clip`, and `CombatAnimMode::Vanilla` safety).

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glam::Quat;
use tsl_anim::{
    AnimEventToken, BoneMask, ClipMetadataCatalog, ClipPlayback, CombatAnimMode, DEFAULT_BUFFER_CROSSFADE_S,
    LayerSlot, LightsaberForm, MaskPreset, PoseGraph, RootMotionSpec, WeaponWield, form_stance_clip_for_mode,
    form_stance_clip_in_chain,
};
use tsl_formats::mdl::Model;

fn pack_mdl_path(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pack").join(file)
}

fn load_pack_mdl(file: &str) -> Option<Rc<Model>> {
    let path = pack_mdl_path(file);
    if !path.is_file() {
        eprintln!("skipped: authored MDL not present at {}", path.display());
        return None;
    }
    let mdl = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
    let model = Model::load(&mdl, &mdx).unwrap_or_else(|e| panic!("Model::load {}: {e}", path.display()));
    Some(Rc::new(model))
}

#[test]
fn loads_authored_mdl_resolves_stances_evaluates_pose_graph_and_events() {
    let Some(pack) = load_pack_mdl("s_redeemed_combat.mdl") else {
        return;
    };

    assert_eq!(pack.name, "s_redeemed_combat");
    assert_eq!(pack.supermodel.as_deref(), Some("s_female02"));
    assert!(
        pack.animations.len() >= 100,
        "expected full Redeemed combat pack (>= 100 clips), got {}",
        pack.animations.len()
    );
    assert!(BoneMask::has_humanoid_split(&pack));

    // 0. Every event across all clips must pass strict validation (`AnimEventToken::parse_strict`).
    for anim in &pack.animations {
        for ev in &anim.events {
            assert!(
                AnimEventToken::parse_strict(&ev.name).is_ok(),
                "clip '{}' has invalid event token '{}' at {:.3}s: {:?}",
                anim.name,
                ev.name,
                ev.time,
                AnimEventToken::parse_strict(&ev.name)
            );
        }
    }

    // 1. Catalog indexes all clips, event timelines, and rootdummy lunge curves.
    let catalog = ClipMetadataCatalog::from_model(&pack);
    assert_eq!(catalog.len(), pack.animations.len());
    for expected in [
        "g2r1",
        "g2r2",
        "g2r3",
        "g2r4",
        "g2r5",
        "g2r6",
        "g2r7",
        "rk_jab",
        "rk_cross",
        "rk_elbow",
        "rk_roundhouse",
        "rk_knee",
        "rk_ls_l1",
        "rk_ls_l2",
        "rk_ls_hvy_cleave",
        "rk_sor_hvy",
        "rk_juyo_spin",
        "rk_evade_l",
        "rk_evade_r",
        "rk_evade_b",
        "rk_dw_l1",
        "rk_st_l1",
        "rk_blaster_pistol_snap",
        "rk_blaster_sniper",
        "rk_gunkata_pistol_whip",
    ] {
        assert!(catalog.get(expected).is_some(), "missing clip {expected}");
    }

    let jab = catalog.get("rk_jab").unwrap();
    assert!(!jab.hit_times_s.is_empty(), "rk_jab must author at least one hit event");
    assert!(
        jab.hit_times_s[0] > 0.0 && jab.hit_times_s[0] < jab.length_s,
        "rk_jab hit time {:.3}s outside clip length {:.3}s",
        jab.hit_times_s[0],
        jab.length_s
    );
    assert!(matches!(jab.root_motion, RootMotionSpec::RootDummy(ref c) if c.max_xy_reach > 0.05));
    assert!(
        jab.events_in_step(0.0, jab.length_s).any(|e| matches!(e.token, AnimEventToken::Hit { .. })),
        "rk_jab timeline must emit a discrete Hit token"
    );

    let sor_hvy = catalog.get("rk_sor_hvy").unwrap();
    assert!(!sor_hvy.hit_times_s.is_empty());
    assert!(!sor_hvy.events.is_empty());

    let juyo_spin = catalog.get("rk_juyo_spin").unwrap();
    assert!(!juyo_spin.hit_times_s.is_empty());
    assert!(!juyo_spin.events.is_empty());

    // 2. Form stance resolution (Redeemed vs Vanilla).
    let chain = vec![pack.clone()];
    let expected_forms = [
        (LightsaberForm::ShiiCho, "g2r1"),
        (LightsaberForm::Makashi, "g2r2"),
        (LightsaberForm::Soresu, "g2r3"),
        (LightsaberForm::Ataru, "g2r4"),
        (LightsaberForm::Shien, "g2r5"),
        (LightsaberForm::Niman, "g2r6"),
        (LightsaberForm::Juyo, "g2r7"),
    ];
    for (form, clip_name) in expected_forms {
        assert_eq!(
            form_stance_clip_in_chain(CombatAnimMode::Redeemed, form as u16, WeaponWield::OneHand, &chain),
            clip_name
        );
        // Vanilla mode MUST always return vanilla g2r1 even when custom clips are mounted!
        assert_eq!(
            form_stance_clip_in_chain(CombatAnimMode::Vanilla, form as u16, WeaponWield::OneHand, &chain),
            "g2r1"
        );
        assert_eq!(
            form_stance_clip_for_mode(CombatAnimMode::Vanilla, form as u16, WeaponWield::TwoHand, |_| true),
            "g3r1"
        );
    }

    // 3. BoneMask upper/lower split on the real s_female02/s_redeemed_combat rig.
    let upper = BoneMask::from_preset(&pack, MaskPreset::UpperBody);
    let lower = BoneMask::from_preset(&pack, MaskPreset::LowerBody);
    let rhand = pack.find("rhand").expect("rhand");
    let rfoot = pack.find("rfoot_g").expect("rfoot_g");
    let rootdummy = pack.find("rootdummy").expect("rootdummy");
    assert_eq!(upper.weight(rhand), 1.0);
    assert_eq!(upper.weight(rfoot), 0.0);
    assert_eq!(upper.weight(rootdummy), 0.0);
    assert_eq!(lower.weight(rfoot), 1.0);
    assert_eq!(lower.weight(rootdummy), 1.0);
    assert_eq!(lower.weight(rhand), 0.0);

    // 4. 5-layer PoseGraph evaluation across all 6 stances + 4 combat clips + 40 ms buffered crossfade.
    let mut graph = PoseGraph::new(&pack);
    for stance in ["g2r2", "g2r3", "g2r4", "g2r5", "g2r6", "g2r7"] {
        graph.play(LayerSlot::BaseLocomotion, stance, 0.25, true);
        graph.step(0.125);
        let pose = graph.evaluate_rc(&pack, &chain, None);
        let world = pose.world(&pack);
        assert_eq!(world.len(), pack.nodes.len());
        assert!(world.iter().all(|m| m.is_finite()), "non-finite matrix in {stance}");
    }

    // Chain rk_jab -> rk_elbow -> rk_sor_hvy -> rk_juyo_spin using Jade Empire's 40 ms buffered crossfade
    // with strip_root_xy enabled so planar root motion stays cleanly separated from visual pose.
    for atk in ["rk_jab", "rk_elbow", "rk_sor_hvy", "rk_juyo_spin"] {
        graph.play_with_options(
            LayerSlot::FullAction,
            ClipPlayback::new(atk, false).with_strip_root_xy(true),
            DEFAULT_BUFFER_CROSSFADE_S,
            None,
            None,
        );
        graph.step(0.020);
        let pose = graph.evaluate_rc(&pack, &chain, None);
        let rest_rd = graph.rest_pose().local[rootdummy].0;
        let cur_rd = pose.local[rootdummy].0;
        // Planar XY is stripped on the full-action layer when weight == 1.0.
        if graph.layer(LayerSlot::FullAction).unwrap().weight >= 1.0 {
            assert!((cur_rd.x - rest_rd.x).abs() < 1e-4, "{atk} rootdummy X not stripped");
            assert!((cur_rd.y - rest_rd.y).abs() < 1e-4, "{atk} rootdummy Y not stripped");
        }
        assert!(pose.world(&pack).iter().all(|m| m.is_finite()), "non-finite matrix in {atk}");
    }

    // Layer 2 UpperBody overlay + Layer 4 Procedural head-turn on top of BaseLocomotion.
    graph.stop(LayerSlot::FullAction, 0.0);
    graph.play(LayerSlot::BaseLocomotion, "g2r3", 0.0, true);
    graph.play(LayerSlot::UpperBody, "rk_jab", 0.0, false);
    graph.set_head_turn(Some(Quat::from_rotation_z(0.25)));
    graph.step(0.133);
    let layered = graph.evaluate_rc(&pack, &chain, None);
    let hturn = pack.find("hturn_g").expect("hturn_g");
    assert!(layered.local[hturn].1.angle_between(Quat::from_rotation_z(0.25)) < 1e-4);
    assert!(layered.world(&pack).iter().all(|m| m.is_finite()));

    // All 10 tested clips compiled and cached as ClipBindings (zero repeated string scans).
    assert_eq!(graph.cached_binding_count(), 10);
}

#[test]
fn furnace_boss_mdl_events_parse_strictly_including_fire_and_flame_cues() {
    let Some(boss) = load_pack_mdl("s_pr_furnace_boss.mdl") else {
        return;
    };

    assert!(!boss.animations.is_empty(), "s_pr_furnace_boss.mdl must contain authored animations");
    let mut saw_fire = false;
    let mut saw_flame = false;
    for anim in &boss.animations {
        for ev in &anim.events {
            let parsed = AnimEventToken::parse_strict(&ev.name).unwrap_or_else(|e| {
                panic!("furnace boss clip '{}' event '{}' failed strict parse: {e}", anim.name, ev.name)
            });
            if matches!(&parsed, AnimEventToken::VfxCue(s) if s.starts_with("fire_")) {
                saw_fire = true;
            }
            if matches!(&parsed, AnimEventToken::VfxCue(s) if s.starts_with("flame_")) {
                saw_flame = true;
            }
        }
    }
    assert!(saw_fire, "expected fire_* projectile events in s_pr_furnace_boss.mdl");
    assert!(saw_flame, "expected flame_* jet events in s_pr_furnace_boss.mdl");
}


