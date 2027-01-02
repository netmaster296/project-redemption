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

#[test]
fn all_redeemed_lightsaber_clips_maintain_strict_blade_clearance() {
    use glam::Vec3;
    use tsl_anim::{
        AnimPose, ClipBinding,
        ik::{HandGripMode, HandGripPoseSolver, HandSide, TwoHandHiltLockIK},
    };

    let Some(pack) = load_pack_mdl("s_redeemed_combat.mdl") else {
        return;
    };

    // Prefer native `pmbim.mdl` (live gameplay player rig at anim_scale 1.06) when available,
    // falling back to `s_redeemed_combat.mdl` (`s_female02` skeleton) so this test ALWAYS runs in CI.
    let body_path = Path::new(r"C:\Users\Jack\reports\combat-engine\work\anim-v2\ref_models\pmbim.mdl");
    let body: Model = if body_path.is_file() {
        let mdl = fs::read(body_path).unwrap();
        let mdx = fs::read(body_path.with_extension("mdx")).unwrap_or_default();
        Model::load(&mdl, &mdx).unwrap()
    } else {
        (*pack).clone()
    };
    let rest = AnimPose::rest(&body);
    let anim_scale = if body.animation_scale > 0.0 { body.animation_scale } else { 1.0 };

    let rhand = body.find("rhand").expect("rhand");
    let lhand = body.find("lhand").expect("lhand");
    let rhand_g = body.find("Rhand_g").expect("Rhand_g");
    let lhand_g = body.find("Lhand_g").expect("Lhand_g");
    let lfore = body.find("Lforearm_g").expect("Lforearm_g");
    let rfore = body.find("Rforearm_g").expect("Rforearm_g");
    let lthumb = body.find("LthumbT_g");
    let rthumb = body.find("RthumbT_g");
    let lidx = body.find("LAfngrT_g");
    let ridx = body.find("RAfngrT_g");

    let seg_dist = |p: Vec3, a: Vec3, b: Vec3| -> f32 {
        let ab = b - a;
        let l2 = ab.length_squared();
        let t = if l2 > 1e-8 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        p.distance(a + ab * t)
    };
    let seg_seg_dist = |p0: Vec3, p1: Vec3, q0: Vec3, q1: Vec3| -> f32 {
        let mut best = f32::INFINITY;
        for i in 0..=8 {
            let p = p0.lerp(p1, i as f32 / 8.0);
            best = best.min(seg_dist(p, q0, q1));
        }
        best
    };

    let mut violations = Vec::new();
    let mut checked_clips = 0usize;

    for anim in &pack.animations {
        let low = anim.name.to_ascii_lowercase();
        let mode = if low.starts_with("rk_st_") {
            "DOUBLE"
        } else if low.starts_with("rk_dw_") {
            "DUAL"
        } else if low.starts_with("g2r")
            || low.starts_with("rk_ls_")
            || low.starts_with("rk_mak_")
            || low.starts_with("rk_sor_")
            || low.starts_with("rk_ata_")
            || low.starts_with("rk_djm_")
            || low.starts_with("rk_nim_")
            || low.starts_with("rk_juyo_")
            || low == "rk_run_saber"
        {
            "SINGLE"
        } else {
            continue;
        };
        checked_clips += 1;

        let binding = ClipBinding::compile(&body, anim, anim_scale);
        let steps = ((anim.length * 30.0).round() as usize).max(1);
        let mut pose = rest.clone();

        let mut worst_lhand_d = f32::INFINITY;
        let mut worst_lhand_f = 0usize;
        let mut worst_lhand_z = 0.0f32;
        let mut worst_fore_d = f32::INFINITY;
        let mut worst_fore_f = 0usize;
        let mut min_along = f32::INFINITY;
        let mut max_along = f32::NEG_INFINITY;

        for f in 0..=steps {
            let t = (f as f32 / steps as f32) * anim.length;
            binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
            let w = pose.world(&body);
            let rp = w[rhand].w_axis.truncate();
            let rq = w[rhand].to_scale_rotation_translation().1.normalize();
            let bdir = (rq * Vec3::Z).normalize();
            let lp = w[lhand].w_axis.truncate();
            let lq = w[lhand].to_scale_rotation_translation().1.normalize();
            let lbdir = (lq * Vec3::Z).normalize();
            let lhg = w[lhand_g].w_axis.truncate();
            let lf = w[lfore].w_axis.truncate();
            let rhg = w[rhand_g].w_axis.truncate();
            let rf = w[rfore].w_axis.truncate();

            let along = (lp - rp).dot(bdir);
            min_along = min_along.min(along);
            max_along = max_along.max(along);

            // Exact measured KOTOR II MDL blade bounds in `rhand` local space:
            //   SINGLE (`w_lghtsbr_001..007`): blade [+0.070, +1.102] (metal hilt [-0.204, +0.132])
            //   SHORT  (`w_shortsbr_001..005`): blade [+0.060, +0.913] (metal hilt [-0.156, +0.176])
            //   DOUBLE (`w_dblsbr_001..010`): lower blade [-1.031, -0.007] & upper blade [+0.362, +1.387]
            //                                 (metal hilt [-0.119, +0.475], emitters -0.050 / +0.406)
            let r_blades: Vec<(Vec3, Vec3)> = match mode {
                "DOUBLE" => vec![
                    (rp - bdir * 0.007, rp - bdir * 1.031),
                    (rp + bdir * 0.362, rp + bdir * 1.387),
                ],
                _ => vec![(rp + bdir * 0.060, rp + bdir * 1.102)],
            };

            for &(ba, bb) in &r_blades {
                for pt in [
                    Some(lp),
                    Some(lhg),
                    lthumb.map(|i| w[i].w_axis.truncate()),
                    lidx.map(|i| w[i].w_axis.truncate()),
                ]
                .into_iter()
                .flatten()
                {
                    let d = seg_dist(pt, ba, bb);
                    if d < worst_lhand_d {
                        worst_lhand_d = d;
                        worst_lhand_f = f;
                        worst_lhand_z = (pt - rp).dot(bdir);
                    }
                }
                let fd = seg_seg_dist(lf, lhg, ba, bb);
                if fd < worst_fore_d {
                    worst_fore_d = fd;
                    worst_fore_f = f;
                }
            }

            if mode == "DUAL" {
                let (la, lb) = (lp + lbdir * 0.060, lp + lbdir * 1.102);
                for pt in [
                    Some(rp),
                    Some(rhg),
                    rthumb.map(|i| w[i].w_axis.truncate()),
                    ridx.map(|i| w[i].w_axis.truncate()),
                ]
                .into_iter()
                .flatten()
                {
                    let d = seg_dist(pt, la, lb);
                    if d < 0.045 {
                        violations.push(format!(
                            "DUAL {} f{:02}: right hand within {:.1} cm of left blade",
                            anim.name,
                            f,
                            d * 100.0
                        ));
                    }
                }
                let rfd = seg_seg_dist(rf, rhg, la, lb);
                if rfd < 0.045 {
                    violations.push(format!(
                        "DUAL {} f{:02}: right forearm within {:.1} cm of left blade",
                        anim.name,
                        f,
                        rfd * 100.0
                    ));
                }
            }
        }

        if worst_lhand_d < 0.045 || worst_fore_d < 0.045 {
            violations.push(format!(
                "{mode:6} {:22} lhand_to_blade={:5.1}cm@f{:02} (z={:+.2}m) lfore={:5.1}cm@f{:02} lhand_Z=[{:+.2},{:+.2}]",
                anim.name,
                worst_lhand_d * 100.0,
                worst_lhand_f,
                worst_lhand_z,
                worst_fore_d * 100.0,
                worst_fore_f,
                min_along,
                max_along,
            ));
        }

        // For every double-bladed saberstaff clip, lhand MUST stay strictly on the +Z metal shaft
        // (`[+0.18, +0.30]` m, well clear of BOTH emitters at `-0.050` and `+0.406` m)!
        if mode == "DOUBLE" {
            assert!(
                min_along >= 0.18 && max_along <= 0.30,
                "DOUBLE clip '{}' left hand drifted outside safe metal hilt [+0.18..+0.30] m: [{:+.3}, {:+.3}] m",
                anim.name,
                min_along,
                max_along
            );
        }
    }

    assert!(checked_clips >= 55, "expected >= 55 saber clips checked, got {checked_clips}");
    assert!(
        violations.is_empty(),
        "Found {} lightsaber blade-contact violations:\n{}",
        violations.len(),
        violations.join("\n")
    );

    // Also verify runtime `TwoHandHiltLockIK` + `HandGripPoseSolver` keep both hands strictly clear
    // of blades on single/short (`OneHand`) and double-bladed (`TwoHand`) lightsabers!
    let mut ik = TwoHandHiltLockIK::from_model(&body).expect("TwoHandHiltLockIK");
    let grip = HandGripPoseSolver::from_model(&body);
    for (clip_name, wield, expect_z_range) in [
        ("g2r1", WeaponWield::OneHand, -0.15_f32..=-0.08_f32),
        ("rk_ls_l2", WeaponWield::OneHand, -0.15_f32..=-0.08_f32),
        ("rk_st_stance", WeaponWield::TwoHand, 0.20_f32..=0.29_f32),
        ("rk_st_l1", WeaponWield::TwoHand, 0.20_f32..=0.29_f32),
    ] {
        let anim = pack.animations.iter().find(|a| a.name == clip_name).expect(clip_name);
        let binding = ClipBinding::compile(&body, anim, anim_scale);
        let mut pose = rest.clone();
        for f in [0usize, 4, 8] {
            let t = ((f as f32) / 30.0).min(anim.length);
            binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
            let w0 = pose.world(&body);
            let lp_pre = w0[lhand].w_axis.truncate();
            let lhg_pre = w0[lhand_g].w_axis.truncate();
            let rp_pre = w0[rhand].w_axis.truncate();
            let bdir_pre = (w0[rhand].to_scale_rotation_translation().1.normalize() * Vec3::Z).normalize();
            let pre_along = (lp_pre - rp_pre).dot(bdir_pre);
            ik.solve_left_hand_local_for_wield(&body, &mut pose.local, &pose.scale, 1.0, wield);
            grip.apply_hand(HandSide::Right, HandGripMode::SaberGrip, 1.0, &mut pose);
            grip.apply_hand(HandSide::Left, HandGripMode::SaberGrip, 1.0, &mut pose);

            let w = pose.world(&body);
            let rp = w[rhand].w_axis.truncate();
            let rq = w[rhand].to_scale_rotation_translation().1.normalize();
            let bdir = (rq * Vec3::Z).normalize();
            let lp = w[lhand].w_axis.truncate();
            let lhg_p = w[lhand_g].w_axis.truncate();
            let exp_lp = rp + bdir * TwoHandHiltLockIK::signed_hilt_offset_for_wield(wield);
            let along = (lp - rp).dot(bdir);
            let perp = ((lp - rp) - bdir * along).length();
            assert!(
                expect_z_range.contains(&along),
                "runtime IK {clip_name}@f{f} ({wield:?}): pre_Z={pre_along:+.4}m -> post_Z={along:+.4}m (perp={perp:.4}m) | bdir={bdir:?} exp={exp_lp:?} lp_pre={lp_pre:?} lp_post={lp:?} lhg_pre={lhg_pre:?} lhg_post={lhg_p:?} lp_err={:.4}m outside {expect_z_range:?}",
                lp.distance(exp_lp),
            );
        }
    }
}

#[test]
fn v15_overhaul_clips_ataru_physics_polearm_grip_twist_limits_and_2da_patches() {
    use glam::Vec3;
    use tsl_anim::{AnimPose, ClipBinding};
    use tsl_formats::mdl::Controller;

    let Some(pack) = load_pack_mdl("s_redeemed_combat.mdl") else {
        return;
    };

    // 1. All 28 V15 overhaul clips MUST exist in `s_redeemed_combat.mdl`.
    let v15_clips = [
        "rk_djm_avalanche",
        "rk_djm_counter",
        "rk_nim_l2",
        "rk_nim_hvy",
        "rk_gf_dual_stance",
        "rk_gf_pistol_sniper_stance",
        "rk_blaster_pistol_sniper",
        "rk_blaster_pistol_power",
        "rk_gf_pistol_run_shoot",
        "rk_gf_dual_run_shoot",
        "rk_gf_rifle_run_shoot",
        "rk_hvy_rep_stance",
        "rk_hvy_rep_burst",
        "rk_hvy_rep_power",
        "rk_hvy_rep_run_shoot",
        "rk_pole_stance",
        "rk_pole_l1",
        "rk_pole_l2",
        "rk_pole_l3",
        "rk_pole_hvy",
        "rk_baton_l1",
        "rk_baton_l2",
        "rk_baton_hvy",
        "rk_axe_l1",
        "rk_axe_hvy",
        "rk_throw_grenade",
        "rk_ls_throw",
        "rk_wrist_rocket",
    ];
    for name in v15_clips {
        assert!(
            pack.animations.iter().any(|a| a.name.eq_ignore_ascii_case(name)),
            "missing V15 overhaul clip '{name}' in s_redeemed_combat.mdl"
        );
    }

    let body_path = Path::new(r"C:\Users\Jack\reports\combat-engine\work\anim-v2\ref_models\pmbim.mdl");
    let body: Model = if body_path.is_file() {
        let mdl = fs::read(body_path).unwrap();
        let mdx = fs::read(body_path.with_extension("mdx")).unwrap_or_default();
        Model::load(&mdl, &mdx).unwrap()
    } else {
        (*pack).clone()
    };
    let rest = AnimPose::rest(&body);
    let anim_scale = if body.animation_scale > 0.0 { body.animation_scale } else { 1.0 };

    // 2. Form IV Ataru: `rk_ata_butterfly` and `rk_ata_somersault` have < 2 cm vertical Z end seam,
    //    and `rk_ata_butterfly` uses an athletic parabolic leap (NO horizontal 70-deg levitation!).
    let rootdummy = body.find("rootdummy").expect("rootdummy");
    let pelvis_g = body.find("pelvis_g").expect("pelvis_g");
    for clip_name in ["rk_ata_butterfly", "rk_ata_somersault"] {
        let anim = pack.animations.iter().find(|a| a.name.eq_ignore_ascii_case(clip_name)).unwrap();
        let binding = ClipBinding::compile(&body, anim, anim_scale);
        let steps = ((anim.length * 30.0).round() as usize).max(1);
        let mut pose = rest.clone();
        binding.evaluate_from_rest(&rest, anim, 0.0, false, &mut pose);
        let z0 = pose.world(&body)[rootdummy].w_axis.z;
        binding.evaluate_from_rest(&rest, anim, anim.length, false, &mut pose);
        let z1 = pose.world(&body)[rootdummy].w_axis.z;
        assert!(
            (z1 - z0).abs() < 0.02,
            "{clip_name} vertical root Z seam {:.3}m >= 0.020m (z0={z0:.3}, z1={z1:.3})",
            (z1 - z0).abs()
        );
        if clip_name == "rk_ata_butterfly" {
            let mut max_dz = 0.0f32;
            let mut max_tilt_deg = 0.0f32;
            for f in 0..=steps {
                let t = (f as f32 / steps as f32) * anim.length;
                binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
                let w = pose.world(&body);
                max_dz = max_dz.max(w[rootdummy].w_axis.z - z0);
                let pelv_up = (w[pelvis_g].to_scale_rotation_translation().1.normalize() * Vec3::Z).normalize();
                let tilt = pelv_up.z.clamp(-1.0, 1.0).acos().to_degrees();
                max_tilt_deg = max_tilt_deg.max(tilt);
            }
            assert!(
                (0.12..=0.55).contains(&max_dz),
                "rk_ata_butterfly peak jump dZ={max_dz:.3}m outside realistic athletic [0.12..0.55]m"
            );
            assert!(
                max_tilt_deg <= 42.0,
                "rk_ata_butterfly pelvis tilt {max_tilt_deg:.1} deg > 42 deg (must not levitate horizontally!)"
            );
        }
    }

    // 3. Single-Ended Polearms (`rk_pole_*`): left lead hand stays strictly on the +Z metal shaft
    //    `[+0.18..+0.30]` m, >= 85 cm behind the `w_forcepike_001` shock tip at `+1.177` m!
    let rhand = body.find("rhand").expect("rhand");
    let lhand = body.find("lhand").expect("lhand");
    for clip_name in ["rk_pole_stance", "rk_pole_l1", "rk_pole_l2", "rk_pole_l3", "rk_pole_hvy"] {
        let anim = pack.animations.iter().find(|a| a.name.eq_ignore_ascii_case(clip_name)).unwrap();
        let binding = ClipBinding::compile(&body, anim, anim_scale);
        let steps = ((anim.length * 30.0).round() as usize).max(1);
        let mut pose = rest.clone();
        let mut min_along = f32::INFINITY;
        let mut max_along = f32::NEG_INFINITY;
        for f in 0..=steps {
            let t = (f as f32 / steps as f32) * anim.length;
            binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
            let w = pose.world(&body);
            let rp = w[rhand].w_axis.truncate();
            let bdir = (w[rhand].to_scale_rotation_translation().1.normalize() * Vec3::Z).normalize();
            let lp = w[lhand].w_axis.truncate();
            let along = (lp - rp).dot(bdir);
            min_along = min_along.min(along);
            max_along = max_along.max(along);
        }
        assert!(
            min_along >= 0.16 && max_along <= 0.36,
            "POLEARM '{clip_name}' left hand drifted outside safe +Z metal shaft [+0.16..+0.36]m (shock tip @ +1.177m): [{min_along:+.3}, {max_along:+.3}]m"
        );
    }

    // 4. Anatomical forearm (<= 20 deg) & bicepL (<= 36 deg) Z-twist limits across evades, Gun-Fu & Heavy Repeater!
    for clip_name in [
        "rk_evade_l",
        "rk_evade_r",
        "rk_evade_b",
        "rk_evade_fwd",
        "rk_evade_vault",
        "rk_gf_dual_stance",
        "rk_gf_pistol_sniper_stance",
        "rk_blaster_pistol_sniper",
        "rk_blaster_pistol_power",
        "rk_gf_pistol_run_shoot",
        "rk_gf_dual_run_shoot",
        "rk_gf_rifle_run_shoot",
        "rk_hvy_rep_stance",
        "rk_hvy_rep_burst",
        "rk_hvy_rep_power",
        "rk_hvy_rep_run_shoot",
    ] {
        let anim = pack.animations.iter().find(|a| a.name.eq_ignore_ascii_case(clip_name)).unwrap();
        for node in &anim.nodes {
            let lo = node.name.to_ascii_lowercase();
            let limit_deg = if lo == "rforearm_g" || lo == "lforearm_g" {
                20.0f32
            } else if lo == "rbicepl_g" || lo == "lbicepl_g" {
                36.0f32
            } else {
                continue;
            };
            for ctrl in &node.controllers {
                if ctrl.kind == Controller::ORIENTATION {
                    for ki in 0..ctrl.keys() {
                        let v = ctrl.key(ki);
                        if v.len() >= 4 {
                            let twist_deg = 2.0 * v[2].abs().atan2(v[3].abs()).to_degrees();
                            assert!(
                                twist_deg <= limit_deg,
                                "{clip_name} node {} twistZ {twist_deg:.1} deg > {limit_deg:.1} deg",
                                node.name
                            );
                        }
                    }
                }
            }
        }
    }

    // 5. Synced 2DA patches (`animations.patch.toml` & `combatanimations.patch.toml`) cover all 28 V15 clips!
    let anim_patch_text = fs::read_to_string(pack_mdl_path("patches/animations.patch.toml"))
        .expect("read animations.patch.toml");
    let combat_patch_text = fs::read_to_string(pack_mdl_path("patches/combatanimations.patch.toml"))
        .expect("read combatanimations.patch.toml");
    assert!(
        tsl_anim::TwoDaPatch::parse(&anim_patch_text).is_ok(),
        "animations.patch.toml must parse cleanly as TwoDaPatch"
    );
    let combat_patch = tsl_anim::TwoDaPatch::parse(&combat_patch_text)
        .expect("combatanimations.patch.toml must parse cleanly as TwoDaPatch");
    assert!(
        combat_patch.upsert_rows.len() >= 95,
        "expected >= 95 combatanimations rows, got {}",
        combat_patch.upsert_rows.len()
    );
    for name in v15_clips {
        assert!(
            anim_patch_text.contains(&format!("name = \"{name}\"")),
            "animations.patch.toml missing V15 row for {name}"
        );
    }
    for atk in [
        "rk_djm_avalanche",
        "rk_djm_counter",
        "rk_nim_l2",
        "rk_nim_hvy",
        "rk_blaster_pistol_sniper",
        "rk_blaster_pistol_power",
        "rk_hvy_rep_burst",
        "rk_hvy_rep_power",
        "rk_pole_l1",
        "rk_pole_hvy",
        "rk_baton_l1",
        "rk_axe_l1",
        "rk_axe_hvy",
        "rk_throw_grenade",
        "rk_ls_throw",
        "rk_wrist_rocket",
    ] {
        assert!(
            combat_patch_text.contains(&format!(": {atk} (")),
            "combatanimations.patch.toml missing V15 attack row for {atk}"
        );
    }
}

#[test]
fn echo_stagger_clip_passes_events_priority_biomechanics_and_preserves_dwm_v20() {
    use tsl_anim::{
        AnimPose, AnimPriority, CancelKind, ClipBinding, ECHO_STAGGER_CLIP, is_stagger_clip,
        resolve_echo_stagger_clip,
    };

    let Some(pack) = load_pack_mdl("s_redeemed_combat.mdl") else {
        return;
    };

    // 1. Preserve all 9 V20 Dual-Wield Melee clips alongside rk_echo_stagger (>= 142 clips total).
    assert!(
        pack.animations.len() >= 142,
        "expected >= 142 clips (141 V20 + rk_echo_stagger), got {}",
        pack.animations.len()
    );
    for dwm in [
        "rk_dwm_stance",
        "rk_dwm_run",
        "rk_dwm_guard",
        "rk_dwm_l1",
        "rk_dwm_l2",
        "rk_dwm_l3",
        "rk_dwm_l4",
        "rk_dwm_hvy",
        "rk_dwm_spin",
        ECHO_STAGGER_CLIP,
    ] {
        assert!(
            pack.animations.iter().any(|a| a.name.eq_ignore_ascii_case(dwm)),
            "missing expected clip '{dwm}' in s_redeemed_combat.mdl"
        );
    }

    assert!(ECHO_STAGGER_CLIP.len() <= 16 && ECHO_STAGGER_CLIP.is_ascii());
    assert!(is_stagger_clip(ECHO_STAGGER_CLIP));

    // 2. Catalog metadata, KNOCKBACK priority, events, and Redeemed vs Vanilla resolution.
    let mut catalog = ClipMetadataCatalog::from_model(&pack);
    let raw_meta = catalog.get(ECHO_STAGGER_CLIP).expect("rk_echo_stagger in catalog");
    assert_eq!(raw_meta.priority, AnimPriority::KNOCKBACK);
    assert!(
        (0.70..=0.85).contains(&raw_meta.length_s),
        "rk_echo_stagger duration {:.3}s outside [0.70..0.85]s",
        raw_meta.length_s
    );
    assert!(
        raw_meta
            .events
            .iter()
            .any(|e| e.time <= 0.01 && matches!(e.token, AnimEventToken::EchoStaggerOn)),
        "rk_echo_stagger must emit echo_stagger_on at 0.0s"
    );
    assert!(
        raw_meta
            .events
            .iter()
            .any(|e| e.time <= 0.01 && matches!(e.token, AnimEventToken::HitOff { .. })),
        "rk_echo_stagger must emit hit_off at 0.0s"
    );
    let evade_cancel = raw_meta
        .cancel_windows
        .iter()
        .find(|w| w.kind == CancelKind::Dodge)
        .expect("rk_echo_stagger must open cc:evade cancel window");
    assert!(
        (0.52..=0.64).contains(&evade_cancel.start_s),
        "rk_echo_stagger cc:evade start {:.3}s outside [0.52..0.64]s",
        evade_cancel.start_s
    );

    // Apply movesets/redeemed_combat.toml and verify priority + cancel stay intact.
    let moveset_text = fs::read_to_string(pack_mdl_path("movesets/redeemed_combat.toml"))
        .expect("read movesets/redeemed_combat.toml");
    catalog.apply_moveset_toml(&moveset_text).expect("apply redeemed_combat.toml");
    let merged_meta = catalog.get(ECHO_STAGGER_CLIP).unwrap();
    assert_eq!(merged_meta.priority, AnimPriority::KNOCKBACK);
    assert!(merged_meta.can_cancel(&CancelKind::Dodge, 0.62));
    assert!(!merged_meta.can_cancel(&CancelKind::Dodge, 0.35));

    assert_eq!(
        resolve_echo_stagger_clip(CombatAnimMode::Redeemed, WeaponWield::OneHand, &catalog),
        ECHO_STAGGER_CLIP
    );
    assert_eq!(
        resolve_echo_stagger_clip(CombatAnimMode::Vanilla, WeaponWield::OneHand, &catalog),
        "g2d1"
    );

    // 3. Biomechanical kinematics verification at 60 Hz on pmbim.mdl (or s_redeemed_combat fallback).
    let body_path = Path::new(r"C:\Users\Jack\reports\combat-engine\work\anim-v2\ref_models\pmbim.mdl");
    let body: Model = if body_path.is_file() {
        let mdl = fs::read(body_path).unwrap();
        let mdx = fs::read(body_path.with_extension("mdx")).unwrap_or_default();
        Model::load(&mdl, &mdx).unwrap()
    } else {
        (*pack).clone()
    };
    let rest = AnimPose::rest(&body);
    let rest_w = rest.world(&body);
    let anim_scale = if body.animation_scale > 0.0 { body.animation_scale } else { 1.0 };

    let anim = pack
        .animations
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(ECHO_STAGGER_CLIP))
        .unwrap();
    let binding = ClipBinding::compile(&body, anim, anim_scale);
    let mut pose = rest.clone();

    let pelvis = body.find("pelvis_g").expect("pelvis_g");
    let foot_nodes: Vec<usize> = ["lfoot_g", "lfootT_g", "rfoot_g", "rfootT_g"]
        .iter()
        .filter_map(|n| body.find(n))
        .collect();
    let rest_sole_offset = foot_nodes
        .iter()
        .map(|&i| rest_w[i].w_axis.z)
        .fold(f32::INFINITY, f32::min);

    let steps = ((anim.length * 60.0).round() as usize).max(2);
    let mut pelvis_y0 = 0.0f32;
    let mut min_pelvis_dy = 0.0f32;
    let mut min_sole_z = f32::INFINITY;

    for f in 0..=steps {
        let t = (f as f32 / steps as f32) * anim.length;
        binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
        let w = pose.world(&body);
        let py = w[pelvis].w_axis.y;
        if f == 0 {
            pelvis_y0 = py;
        }
        min_pelvis_dy = min_pelvis_dy.min(py - pelvis_y0);
        for &fi in &foot_nodes {
            min_sole_z = min_sole_z.min(w[fi].w_axis.z - rest_sole_offset);
        }
        assert!(w.iter().all(|m| m.is_finite()), "non-finite matrix in rk_echo_stagger @ t={t:.3}s");
    }

    assert!(
        min_sole_z >= -0.005,
        "rk_echo_stagger floor clip violation: min sole Z = {min_sole_z:+.4}m < -0.005m"
    );
    assert!(
        min_pelvis_dy <= -0.12,
        "rk_echo_stagger pelvis recoil dy = {min_pelvis_dy:+.3}m (expected <= -0.12m shockwave jolt)"
    );

    // 4. Synced animations.patch.toml includes rk_echo_stagger with damage = "1".
    let anim_patch_text = fs::read_to_string(pack_mdl_path("patches/animations.patch.toml"))
        .expect("read animations.patch.toml");
    assert!(
        anim_patch_text.contains("name = \"rk_echo_stagger\""),
        "animations.patch.toml missing rk_echo_stagger row"
    );
    assert!(
        tsl_anim::TwoDaPatch::parse(&anim_patch_text).is_ok(),
        "animations.patch.toml must parse cleanly after adding rk_echo_stagger"
    );
}

#[test]
fn teras_kasi_seven_strikes_pass_timing_events_biomechanics_and_preserve_prior_142_clips() {
    use tsl_anim::combo::UnarmedStyle;
    use tsl_anim::{
        AnimPose, AnimPriority, CancelKind, ClipBinding, CombatAnimMode, CombatComboState,
        CombatInput, ECHO_STAGGER_CLIP, LightsaberForm, TERAS_KASI_CLIPS,
        TERAS_KASI_HIGH_KICK_CLIP, TERAS_KASI_HIGH_KNEE_CLIP, TERAS_KASI_JUMP_KNEE_CLIP,
        TERAS_KASI_LEG_KICK_CLIP, TERAS_KASI_LOW_KNEE_CLIP, TERAS_KASI_SHIN_STRIKE_CLIP,
        TERAS_KASI_SUPERMAN_CLIP, WeaponWield, is_teras_kasi_clip,
    };

    let Some(pack) = load_pack_mdl("s_redeemed_combat.mdl") else {
        return;
    };

    // 1. Preserve all 142 prior clips (141 V20 + rk_echo_stagger) alongside all 7 Teras Kasi strikes (>= 149 clips).
    assert!(
        pack.animations.len() >= 149,
        "expected >= 149 clips (141 V20 + rk_echo_stagger + 7 Teras Kasi), got {}",
        pack.animations.len()
    );
    assert!(
        pack.animations.iter().any(|a| a.name.eq_ignore_ascii_case(ECHO_STAGGER_CLIP)),
        "s_redeemed_combat.mdl must preserve {ECHO_STAGGER_CLIP}"
    );
    for &tk_clip in &TERAS_KASI_CLIPS {
        assert!(tk_clip.len() <= 16 && tk_clip.is_ascii() && tk_clip == tk_clip.to_ascii_lowercase());
        assert!(is_teras_kasi_clip(tk_clip));
        assert!(
            pack.animations.iter().any(|a| a.name.eq_ignore_ascii_case(tk_clip)),
            "missing Teras Kasi clip '{tk_clip}' in s_redeemed_combat.mdl"
        );
    }

    // 2. Strict event validation, COMBAT_ACTION priority, moveset TOML registration, and
    //    strictly monotonic damage-proportional timing ladder across all 7 strikes.
    let mut catalog = ClipMetadataCatalog::from_model(&pack);
    let moveset_text = fs::read_to_string(pack_mdl_path("movesets/redeemed_combat.toml"))
        .expect("read movesets/redeemed_combat.toml");
    catalog
        .apply_moveset_toml(&moveset_text)
        .expect("apply redeemed_combat.toml");

    let expected_order: &[(&str, f32, f32, u32)] = &[
        (TERAS_KASI_SHIN_STRIKE_CLIP, 0.50, 0.57, 38),
        (TERAS_KASI_LOW_KNEE_CLIP, 0.57, 0.64, 50),
        (TERAS_KASI_LEG_KICK_CLIP, 0.63, 0.70, 58),
        (TERAS_KASI_HIGH_KNEE_CLIP, 0.70, 0.77, 68),
        (TERAS_KASI_HIGH_KICK_CLIP, 0.77, 0.84, 78),
        (TERAS_KASI_JUMP_KNEE_CLIP, 0.83, 0.90, 92),
        (TERAS_KASI_SUPERMAN_CLIP, 0.90, 0.97, 105),
    ];

    let mut prev_len = 0.0f32;
    let mut prev_hit_on = 0.0f32;
    let mut prev_hit = 0.0f32;
    let mut prev_combo_s = 0.0f32;
    for &(name, min_len, max_len, expected_hs) in expected_order {
        let meta = catalog.get(name).unwrap_or_else(|| panic!("{name} missing in catalog"));
        assert_eq!(meta.priority, AnimPriority::COMBAT_ACTION, "{name} priority mismatch");
        assert!(
            (min_len..=max_len).contains(&meta.length_s),
            "{name} length {:.3}s outside [{min_len:.2}..{max_len:.2}]s",
            meta.length_s
        );
        assert_eq!(meta.hitstop_ms, Some(expected_hs), "{name} hitstop_ms mismatch");
        assert!(
            meta.length_s > prev_len + 0.04,
            "{name} duration {:.3}s must scale monotonically above previous {:.3}s",
            meta.length_s,
            prev_len
        );
        prev_len = meta.length_s;

        assert!(
            !meta.hit_windows.is_empty(),
            "{name} must author an explicit hit_on..hit_off active hit window"
        );
        let hw = meta.hit_windows[0];
        assert!(
            hw.start_s > prev_hit_on + 0.02,
            "{name} hit_on {:.3}s must scale monotonically above previous {:.3}s",
            hw.start_s,
            prev_hit_on
        );
        assert!(hw.end_s > hw.start_s + 0.08, "{name} hit window too narrow: {hw:?}");
        prev_hit_on = hw.start_s;

        assert!(!meta.hit_times_s.is_empty(), "{name} must author a discrete hit event");
        let hit_s = meta.hit_times_s[0];
        assert!(
            hit_s >= hw.start_s && hit_s <= hw.end_s,
            "{name} hit@{hit_s:.3}s outside hit window [{:.3}..{:.3}]s",
            hw.start_s,
            hw.end_s
        );
        assert!(
            hit_s > prev_hit + 0.02,
            "{name} hit@{hit_s:.3}s must scale monotonically above previous {:.3}s",
            prev_hit
        );
        prev_hit = hit_s;

        let combo_win = meta
            .cancel_windows
            .iter()
            .find(|w| w.kind == CancelKind::Combo)
            .unwrap_or_else(|| panic!("{name} missing cc:combo cancel window"));
        assert!(
            combo_win.start_s > prev_combo_s + 0.02,
            "{name} cc:combo {:.3}s must scale monotonically above previous {:.3}s",
            combo_win.start_s,
            prev_combo_s
        );
        prev_combo_s = combo_win.start_s;

        assert!(
            matches!(meta.root_motion, RootMotionSpec::RootDummy(ref c) if c.max_xy_reach >= 0.15),
            "{name} must carry rootdummy forward lunge curve"
        );
    }

    // 3. 60 Hz biomechanical kinematics audit on pmbim.mdl (zero NaNs, zero floor clip,
    //    natural knee flexion [0..155 deg], clear airborne flight on jumpknee & superman).
    let body_path = Path::new(r"C:\Users\Jack\reports\combat-engine\work\anim-v2\ref_models\pmbim.mdl");
    let body: Model = if body_path.is_file() {
        let mdl = fs::read(body_path).unwrap();
        let mdx = fs::read(body_path.with_extension("mdx")).unwrap_or_default();
        Model::load(&mdl, &mdx).unwrap()
    } else {
        (*pack).clone()
    };
    let rest = AnimPose::rest(&body);
    let rest_w = rest.world(&body);
    let anim_scale = if body.animation_scale > 0.0 { body.animation_scale } else { 1.0 };

    let foot_nodes: Vec<usize> = ["lfoot_g", "lfootT_g", "rfoot_g", "rfootT_g"]
        .iter()
        .filter_map(|n| body.find(n))
        .collect();
    let rest_sole_offset = foot_nodes
        .iter()
        .map(|&i| rest_w[i].w_axis.z)
        .fold(f32::INFINITY, f32::min);
    let lthigh = body.find("lthigh_g").expect("lthigh_g");
    let lshin = body.find("lshin_g").expect("lshin_g");
    let lfoot = body.find("lfoot_g").expect("lfoot_g");
    let rthigh = body.find("rthigh_g").expect("rthigh_g");
    let rshin = body.find("rshin_g").expect("rshin_g");
    let rfoot = body.find("rfoot_g").expect("rfoot_g");

    let knee_flex_deg = |thigh: glam::Vec3, shin: glam::Vec3, foot: glam::Vec3| -> f32 {
        let u = (thigh - shin).normalize_or_zero();
        let v = (foot - shin).normalize_or_zero();
        180.0 - u.dot(v).clamp(-1.0, 1.0).acos().to_degrees()
    };

    for &tk_clip in &TERAS_KASI_CLIPS {
        let anim = pack
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(tk_clip))
            .unwrap();
        let binding = ClipBinding::compile(&body, anim, anim_scale);
        let mut pose = rest.clone();
        let steps = ((anim.length * 60.0).round() as usize).max(2);

        let mut min_sole_z = f32::INFINITY;
        let mut max_both_feet_z = 0.0f32;
        let mut max_knee_deg = 0.0f32;

        for f in 0..=steps {
            let t = (f as f32 / steps as f32) * anim.length;
            binding.evaluate_from_rest(&rest, anim, t, false, &mut pose);
            let w = pose.world(&body);
            assert!(w.iter().all(|m| m.is_finite()), "non-finite matrix in {tk_clip} @ t={t:.3}s");

            let mut frame_min_sole = f32::INFINITY;
            for &fi in &foot_nodes {
                let sz = w[fi].w_axis.z - rest_sole_offset;
                min_sole_z = min_sole_z.min(sz);
                frame_min_sole = frame_min_sole.min(sz);
            }
            max_both_feet_z = max_both_feet_z.max(frame_min_sole);

            let lk = knee_flex_deg(w[lthigh].w_axis.truncate(), w[lshin].w_axis.truncate(), w[lfoot].w_axis.truncate());
            let rk = knee_flex_deg(w[rthigh].w_axis.truncate(), w[rshin].w_axis.truncate(), w[rfoot].w_axis.truncate());
            max_knee_deg = max_knee_deg.max(lk).max(rk);
        }

        assert!(
            min_sole_z >= -0.005,
            "{tk_clip} floor clip violation: min sole Z = {min_sole_z:+.4}m < -0.005m"
        );
        assert!(
            max_knee_deg <= 155.0,
            "{tk_clip} knee over-flexion violation: {max_knee_deg:.1} deg > 155.0 deg"
        );
        if tk_clip == TERAS_KASI_JUMP_KNEE_CLIP || tk_clip == TERAS_KASI_SUPERMAN_CLIP {
            assert!(
                max_both_feet_z >= 0.14,
                "{tk_clip} must achieve clear two-foot airborne lift >= 0.14m, got {max_both_feet_z:.3}m"
            );
        }
    }

    // 4. Synced animations.patch.toml and redeemed_anim.toml cover all 7 Teras Kasi strikes.
    let anim_patch_text = fs::read_to_string(pack_mdl_path("patches/animations.patch.toml"))
        .expect("read animations.patch.toml");
    assert!(
        tsl_anim::TwoDaPatch::parse(&anim_patch_text).is_ok(),
        "animations.patch.toml must parse cleanly with Teras Kasi rows"
    );
    for &tk_clip in &TERAS_KASI_CLIPS {
        assert!(
            anim_patch_text.contains(&format!("name = \"{tk_clip}\"")),
            "animations.patch.toml missing row for {tk_clip}"
        );
    }

    // 5. CombatComboState TerasKasiEightLimbs routing surfaces all 7 clips live on the 149-clip pack.
    let mut fsm = CombatComboState::new(
        CombatAnimMode::Redeemed,
        LightsaberForm::ShiiCho,
        WeaponWield::UnarmedStyle,
        &catalog,
    );
    fsm.set_unarmed_style(UnarmedStyle::TerasKasiEightLimbs);

    let step_to_cancel = |fsm: &mut CombatComboState, clip: &str| {
        let cc_s = catalog
            .get(clip)
            .and_then(|m| {
                m.cancel_windows
                    .iter()
                    .find(|w| w.kind == CancelKind::Combo)
                    .map(|w| w.start_s)
            })
            .unwrap_or(0.45);
        let dt = (cc_s / fsm.playback_rate().max(0.5)) + 0.02;
        fsm.step(&catalog, dt);
    };

    for &want in &[
        TERAS_KASI_SHIN_STRIKE_CLIP,
        TERAS_KASI_LOW_KNEE_CLIP,
        TERAS_KASI_LEG_KICK_CLIP,
        TERAS_KASI_HIGH_KNEE_CLIP,
    ] {
        let tr = fsm.handle_input(CombatInput::LightAttack, &catalog);
        assert_eq!(tr.clip_name(), Some(want), "live Teras Kasi light chain mismatch");
        step_to_cancel(&mut fsm, want);
    }

    fsm.reset_to_stance(&catalog);
    for &want in &[TERAS_KASI_HIGH_KICK_CLIP, TERAS_KASI_SUPERMAN_CLIP] {
        let tr = fsm.handle_input(CombatInput::HeavyAttack, &catalog);
        assert_eq!(tr.clip_name(), Some(want), "live Teras Kasi heavy chain mismatch");
        step_to_cancel(&mut fsm, want);
    }

    fsm.reset_to_stance(&catalog);
    assert_eq!(
        fsm.handle_input(CombatInput::LightAttack, &catalog).clip_name(),
        Some(TERAS_KASI_SHIN_STRIKE_CLIP)
    );
    step_to_cancel(&mut fsm, TERAS_KASI_SHIN_STRIKE_CLIP);
    assert_eq!(
        fsm.handle_input(CombatInput::HeavyAttack, &catalog).clip_name(),
        Some(TERAS_KASI_JUMP_KNEE_CLIP)
    );
}



