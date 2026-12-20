//! Headless integration test against the Blender-authored `s_redeemed_combat.mdl`:
//! verifies `tsl-formats::mdl::Model::load` + `tsl-anim` (`ClipMetadataCatalog`, `BoneMask`,
//! `ClipBinding`, 5-layer `PoseGraph`, `form_stance_clip`, and `CombatAnimMode::Vanilla` safety).

use std::fs;
use std::path::Path;
use std::rc::Rc;

use glam::Quat;
use tsl_anim::{
    AnimEventToken, BoneMask, ClipMetadataCatalog, ClipPlayback, CombatAnimMode, DEFAULT_BUFFER_CROSSFADE_S,
    LayerSlot, LightsaberForm, MaskPreset, PoseGraph, RootMotionSpec, WeaponWield, form_stance_clip_for_mode,
    form_stance_clip_in_chain,
};
use tsl_formats::mdl::Model;

const AUTHORED_MDL: &str = "";

fn load_authored_pack() -> Option<Rc<Model>> {
    let path = Path::new(AUTHORED_MDL);
    if !path.is_file() {
        eprintln!("skipped: authored MDL not present at {}", path.display());
        return None;
    }
    let mdl = fs::read(path).expect("read s_redeemed_combat.mdl");
    let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
    let model = Model::load(&mdl, &mdx).expect("Model::load s_redeemed_combat.mdl");
    Some(Rc::new(model))
}

#[test]
fn loads_authored_mdl_resolves_stances_evaluates_pose_graph_and_events() {
    let Some(pack) = load_authored_pack() else {
        return;
    };

    assert_eq!(pack.name, "s_redeemed_combat");
    assert_eq!(pack.supermodel.as_deref(), Some("s_female02"));
    assert_eq!(pack.animations.len(), 10);
    assert!(BoneMask::has_humanoid_split(&pack));

    // 1. Catalog indexes all 10 clips, event timelines, and rootdummy lunge curves.
    let catalog = ClipMetadataCatalog::from_model(&pack);
    assert_eq!(catalog.len(), 10);
    for expected in [
        "g2r2",
        "g2r3",
        "g2r4",
        "g2r5",
        "g2r6",
        "g2r7",
        "rk_jab",
        "rk_elbow",
        "rk_sor_hvy",
        "rk_juyo_spin",
    ] {
        assert!(catalog.get(expected).is_some(), "missing clip {expected}");
    }

    let jab = catalog.get("rk_jab").unwrap();
    assert_eq!(jab.hit_times_s.len(), 1);
    assert!((jab.hit_times_s[0] - 0.2667).abs() < 1e-3);
    assert!(matches!(jab.root_motion, RootMotionSpec::RootDummy(ref c) if c.max_xy_reach > 0.15));
    let jab_events: Vec<AnimEventToken> = jab.events_in_step(0.0, jab.length_s).map(|e| e.token.clone()).collect();
    assert_eq!(
        jab_events,
        vec![AnimEventToken::Sound("snd_footstep".into()), AnimEventToken::Hit { index: 1 }]
    );

    let sor_hvy = catalog.get("rk_sor_hvy").unwrap();
    assert_eq!(sor_hvy.hit_times_s.len(), 1);
    assert_eq!(sor_hvy.events.len(), 5);

    let juyo_spin = catalog.get("rk_juyo_spin").unwrap();
    assert_eq!(juyo_spin.hit_times_s.len(), 1);
    assert_eq!(juyo_spin.events.len(), 4);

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

    // 3. BoneMask upper/lower split on the real 103-node s_female02/s_redeemed_combat rig.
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
    graph.step(0.2667);
    let layered = graph.evaluate_rc(&pack, &chain, None);
    let hturn = pack.find("hturn_g").expect("hturn_g");
    assert!(layered.local[hturn].1.angle_between(Quat::from_rotation_z(0.25)) < 1e-4);
    assert!(layered.world(&pack).iter().all(|m| m.is_finite()));

    // All 10 clips compiled and cached as ClipBindings (zero repeated string scans).
    assert_eq!(graph.cached_binding_count(), 10);
}


