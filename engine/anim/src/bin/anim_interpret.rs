//! Programmatic Animation Motion, Feel, Biomechanics & Live Cloth Interpreter (`anim_interpret`).
//!
//! Loads a character body `.mdl`/`.mdx` (default `pmbim.mdl`) and an animation supermodel
//! `.mdl`/`.mdx` (default `s_redeemed_combat.mdl`), evaluates clips at 60 Hz through the actual
//! runtime [`ClipBinding`], [`AnimPose`], [`RobeClothSim`], and [`tsl_anim::event`] parser, and
//! emits a human-readable critique table plus optional structured `--json <path>` output.
//!
//! Usage:
//! ```text
//! cargo run --release -p tsl-anim --bin anim_interpret -- [OPTIONS]
//!   --body <path>        Body .mdl path (default: $REDEMPTION_BODY_MDL or pmbim.mdl)
//!   --pack <path>        Supermodel .mdl path (default: $REDEMPTION_REDEEMED_PACK/s_redeemed_combat.mdl or pack/s_redeemed_combat.mdl)
//!   --clip <name>        Evaluate only matching clip(s) (repeatable or comma-separated)
//!   --chain <c1,c2,...>  Evaluate custom combo-handoff chain (repeatable; defaults to all 7 forms + unarmed)
//!   --json <path>        Write structured JSON report to <path>
//!   --fps <hz>           Evaluation sample rate (default: 60.0)
//!   --strict             Exit with code 1 if any evaluated clip gets REWORK or any combo seam hitches
//!   --verbose | -v       Show full per-clip breakdown even for SHIP clips
//!   --help | -h          Show help
//! ```

use std::collections::{HashMap, HashSet};
use std::env;
use std::fmt::Write as FmtWrite;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use glam::{Mat4, Quat, Vec3};
use tsl_anim::catalog::{ClipMeta, is_stagger_clip};
use tsl_anim::cloth::{ClothChainKind, RobeClothSim};
use tsl_anim::event::{AnimEventToken, CancelKind, is_stance_loop_clip};
use tsl_anim::pose::{AnimPose, ClipBinding};
use tsl_formats::mdl::{Animation, Model};

const DEFAULT_BODY_MDL: &str = "pmbim.mdl";
const DEFAULT_PACK_MDL: &str = "pack/s_redeemed_combat.mdl";

fn default_body_mdl_path() -> PathBuf {
    if let Ok(p) = env::var("REDEMPTION_BODY_MDL")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    PathBuf::from(DEFAULT_BODY_MDL)
}

fn default_pack_mdl_path() -> PathBuf {
    if let Ok(p) = env::var("REDEMPTION_REDEEMED_PACK")
        && !p.is_empty()
    {
        let path = PathBuf::from(p);
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mdl")) {
            return path;
        }
        let dir = if path.is_file() {
            path.parent().unwrap_or(Path::new(".")).to_path_buf()
        } else {
            path
        };
        return dir.join("s_redeemed_combat.mdl");
    }
    PathBuf::from(DEFAULT_PACK_MDL)
}
const SABER_LENGTH_M: f32 = 1.10;
const FPS_30: f32 = 30.0;

/// Built-in default combo chains across all 7 Lightsaber Forms (matching `redeemed_combat.toml`) + Unarmed.
const DEFAULT_CHAINS: &[(&str, &[&str])] = &[
    ("Form I Shii-Cho", &["rk_ls_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"]),
    ("Form II Makashi", &["rk_mak_l1", "rk_mak_l2", "rk_mak_l1", "rk_ls_l4"]),
    ("Form III Soresu", &["rk_ls_l1", "rk_ls_l2", "rk_sor_orbit", "rk_ls_l4"]),
    ("Form IV Ataru", &["rk_ls_l2", "rk_ata_spin", "rk_ata_butterfly", "rk_ata_somersault"]),
    ("Form V Djem So", &["rk_djm_l1", "rk_ls_l2", "rk_djm_l1", "rk_ls_l4"]),
    ("Form VI Niman", &["rk_nim_l1", "rk_ls_l2", "rk_ls_l3", "rk_ls_l4"]),
    ("Form VII Juyo", &["rk_juyo_l1", "rk_juyo_flurry", "rk_juyo_hvy", "rk_juyo_spin"]),
    ("Unarmed Martial", &["rk_jab", "rk_cross", "rk_elbow", "rk_knee"]),
    (
        "Teras Kasi Eight Limbs",
        &[
            "rk_tk_shinkick",
            "rk_tk_lowknee",
            "rk_tk_legkick",
            "rk_tk_highknee",
            "rk_tk_highkick",
            "rk_tk_jumpknee",
            "rk_tk_superman",
        ],
    ),
    ("Dual-Wield Jar'Kai", &["rk_dw_l1", "rk_dw_l2", "rk_dw_l3", "rk_dw_l4"]),
    ("Double-Bladed Saberstaff", &["rk_st_l1", "rk_st_l2", "rk_st_l3", "rk_st_l4"]),
];

#[derive(Clone, Debug)]
struct CliArgs {
    body_path: PathBuf,
    pack_path: PathBuf,
    clip_filters: Vec<String>,
    custom_chains: Vec<(String, Vec<String>)>,
    json_out: Option<PathBuf>,
    fps: f32,
    strict: bool,
    verbose: bool,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            body_path: default_body_mdl_path(),
            pack_path: default_pack_mdl_path(),
            clip_filters: Vec::new(),
            custom_chains: Vec::new(),
            json_out: None,
            fps: 60.0,
            strict: false,
            verbose: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipKind {
    Stance,
    Locomotion,
    Evade,
    HitReact,
    ForceCast,
    UnarmedAttack,
    LightsaberAttack,
}

impl ClipKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Stance => "stance",
            Self::Locomotion => "locomotion",
            Self::Evade => "evade",
            Self::HitReact => "hit_react",
            Self::ForceCast => "force",
            Self::UnarmedAttack => "unarmed",
            Self::LightsaberAttack => "lightsaber",
        }
    }

    fn is_attack(self) -> bool {
        matches!(self, Self::LightsaberAttack | Self::UnarmedAttack)
    }

    fn is_grounded_loop(self) -> bool {
        matches!(self, Self::Stance | Self::Locomotion)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Ship,
    MinorPolish,
    Rework,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ship => "SHIP",
            Self::MinorPolish => "MINOR POLISH",
            Self::Rework => "REWORK",
        }
    }
}

/// Auto-discovered skeleton node indices & rest geometry for biomechanical evaluation.
#[derive(Clone, Debug)]
struct RigNodes {
    rootdummy: Option<usize>,
    pelvis: Option<usize>,
    torso: Option<usize>,
    torso_upr: Option<usize>,
    lbicep: Option<usize>,
    lforearm: Option<usize>,
    lhand_g: Option<usize>,
    rbicep: Option<usize>,
    rforearm: Option<usize>,
    rhand_g: Option<usize>,
    rhand: Option<usize>,
    lthigh: Option<usize>,
    lshin: Option<usize>,
    lfoot: Option<usize>,
    lfoot_t: Option<usize>,
    rthigh: Option<usize>,
    rshin: Option<usize>,
    rfoot: Option<usize>,
    rfoot_t: Option<usize>,
    /// Structural parent->child bone pairs with exact rest-pose length in meters.
    structural_pairs: Vec<(String, usize, usize, f32)>,
    /// Rest relative rotation `rest_fore_w^-1 * rest_hand_w` and local forearm distal axis.
    r_wrist_rest_rel: Option<(Quat, Vec3)>,
    l_wrist_rest_rel: Option<(Quat, Vec3)>,
    /// Rest kneecap forward vector in thigh local space (`rest_thigh_w^-1 * +Y`).
    l_thigh_fwd_local: Vec3,
    r_thigh_fwd_local: Vec3,
    /// Rest elbow hinge flexion axis in upper-arm local space (for detecting backward elbow hyperextension).
    l_bicep_fwd_local: Vec3,
    r_bicep_fwd_local: Vec3,
    /// Minimum foot-bone Z in rest pose (used to estimate sole offset when mesh sole sits near Z = 0).
    rest_foot_sole_offset_m: f32,
}

impl RigNodes {
    fn from_model(model: &Model, rest: &AnimPose) -> Self {
        let rest_w = rest.world(model);
        let find = |n: &str| model.find(n);

        let rootdummy = find("rootdummy");
        let pelvis = find("pelvis_g");
        let torso = find("torso_g");
        let torso_upr = find("torsoUpr_g");
        let lbicep = find("lbicep_g");
        let lforearm = find("Lforearm_g");
        let lhand_g = find("Lhand_g");
        let rbicep = find("rbicep_g");
        let rforearm = find("Rforearm_g");
        let rhand_g = find("Rhand_g");
        let rhand = find("rhand");
        let lthigh = find("lthigh_g");
        let lshin = find("lshin_g");
        let lfoot = find("lfoot_g");
        let lfoot_t = find("lfootT_g");
        let rthigh = find("rthigh_g");
        let rshin = find("rshin_g");
        let rfoot = find("rfoot_g");
        let rfoot_t = find("rfootT_g");

        let candidate_pairs: &[(&str, Option<usize>, Option<usize>)] = &[
            ("torso->torsoUpr", torso, torso_upr),
            ("lthigh->lshin", lthigh, lshin),
            ("lshin->lfoot", lshin, lfoot),
            ("lfoot->lfootT", lfoot, lfoot_t),
            ("rthigh->rshin", rthigh, rshin),
            ("rshin->rfoot", rshin, rfoot),
            ("rfoot->rfootT", rfoot, rfoot_t),
            ("lbicep->lforearm", lbicep, lforearm),
            ("lforearm->lhand_g", lforearm, lhand_g),
            ("rbicep->rforearm", rbicep, rforearm),
            ("rforearm->rhand_g", rforearm, rhand_g),
        ];

        let mut structural_pairs = Vec::new();
        for &(label, a_opt, b_opt) in candidate_pairs {
            if let (Some(a), Some(b)) = (a_opt, b_opt) {
                let len = mat_pos(&rest_w[a]).distance(mat_pos(&rest_w[b]));
                if len > 0.02 {
                    structural_pairs.push((label.to_string(), a, b, len));
                }
            }
        }

        let wrist_rest = |fore_opt: Option<usize>, hand_opt: Option<usize>| -> Option<(Quat, Vec3)> {
            let (f, h) = (fore_opt?, hand_opt?);
            let qf = mat_rot(&rest_w[f]);
            let qh = mat_rot(&rest_w[h]);
            let rel = (qf.conjugate() * qh).normalize();
            let pf = mat_pos(&rest_w[f]);
            let ph = mat_pos(&rest_w[h]);
            let distal_w = (ph - pf).normalize_or_zero();
            let distal_local = (qf.conjugate() * distal_w).normalize_or_zero();
            let u = if distal_local.length_squared() > 1e-4 { distal_local } else { Vec3::NEG_Z };
            Some((rel, u))
        };

        let r_wrist_rest_rel = wrist_rest(rforearm, rhand_g);
        let l_wrist_rest_rel = wrist_rest(lforearm, lhand_g);

        let local_axis = |node_opt: Option<usize>, world_dir: Vec3| -> Vec3 {
            node_opt
                .map(|i| (mat_rot(&rest_w[i]).conjugate() * world_dir).normalize_or_zero())
                .filter(|v| v.length_squared() > 1e-4)
                .unwrap_or(world_dir)
        };
        let l_thigh_fwd_local = local_axis(lthigh, Vec3::Y);
        let r_thigh_fwd_local = local_axis(rthigh, Vec3::Y);
        let l_bicep_fwd_local = local_axis(lbicep, Vec3::Y);
        let r_bicep_fwd_local = local_axis(rbicep, Vec3::Y);

        // Compute rest sole offset between lowest foot bone Z and model bounding box bottom (if >= 0).
        let mut min_foot_rest_z = f32::INFINITY;
        for f in [lfoot, lfoot_t, rfoot, rfoot_t].into_iter().flatten() {
            min_foot_rest_z = min_foot_rest_z.min(mat_pos(&rest_w[f]).z);
        }
        let bbox_min_z = model.bounding_box[0][2].min(model.bounding_box[1][2]);
        let rest_foot_sole_offset_m = if min_foot_rest_z.is_finite() {
            let sole_ref = if bbox_min_z.is_finite() && bbox_min_z.abs() < 0.15 {
                bbox_min_z.max(0.0)
            } else {
                0.0
            };
            (min_foot_rest_z - sole_ref).clamp(0.0, 0.08)
        } else {
            0.0
        };

        Self {
            rootdummy,
            pelvis,
            torso,
            torso_upr,
            lbicep,
            lforearm,
            lhand_g,
            rbicep,
            rforearm,
            rhand_g,
            rhand,
            lthigh,
            lshin,
            lfoot,
            lfoot_t,
            rthigh,
            rshin,
            rfoot,
            rfoot_t,
            structural_pairs,
            r_wrist_rest_rel,
            l_wrist_rest_rel,
            l_thigh_fwd_local,
            r_thigh_fwd_local,
            l_bicep_fwd_local,
            r_bicep_fwd_local,
            rest_foot_sole_offset_m,
        }
    }
}

#[derive(Clone, Debug)]
struct TimingReport {
    length_s: f32,
    sample_count: usize,
    hit_on_times: Vec<f32>,
    hit_times: Vec<f32>,
    hit_off_times: Vec<f32>,
    cc_combo_s: Option<f32>,
    cc_dodge_s: Option<f32>,
    evade_windows: Vec<(f32, f32)>,
    unknown_events: Vec<String>,
    anticipation_pct: f32,
    active_pct: f32,
    follow_through_pct: f32,
    recovery_pct: f32,
    loop_seam_pos_mm: Option<f32>,
    loop_seam_rot_deg: Option<f32>,
}

#[derive(Clone, Debug)]
struct KineticReport {
    effector_name: String,
    peak_pelvis_time_s: f32,
    peak_torso_time_s: f32,
    peak_chest_time_s: f32,
    peak_hand_time_s: f32,
    peak_tip_ang_time_s: f32,
    peak_pelvis_omega_dps: f32,
    peak_hand_speed_mps: f32,
    peak_tip_speed_mps: f32,
    peak_tip_omega_dps: f32,
    pelvis_to_hand_lag_f30: f32,
    chest_to_hand_lag_f30: f32,
    hand_to_tip_lag_f30: f32,
    wrist_roll_range_deg: f32,
    wrist_roll_std_deg: f32,
    simultaneous_mannequin: bool,
    rigid_broomstick: bool,
}

#[derive(Clone, Debug)]
struct ContinuityReport {
    strike_min_speed_mps: f32,
    strike_peak_speed_mps: f32,
    strike_peak_jerk_mps3: f32,
    max_single_frame_drop_ratio: f32,
    mid_swing_stall_count: usize,
    first_stall_time_s: Option<f32>,
    brick_wall_jerk_spike: bool,
    swept_blade_arc_deg: f32,
    blade_chord_arc_deg: f32,
}

#[derive(Clone, Debug)]
struct BiomechReport {
    r_elbow_min_deg: f32,
    r_elbow_max_deg: f32,
    l_elbow_min_deg: f32,
    l_elbow_max_deg: f32,
    impossible_elbow_frames: usize,
    impossible_elbow_detail: Option<String>,
    r_wrist_max_bend_deg: f32,
    l_wrist_max_bend_deg: f32,
    r_wrist_max_twist_deg: f32,
    l_wrist_max_twist_deg: f32,
    l_knee_min_deg: f32,
    l_knee_max_deg: f32,
    r_knee_min_deg: f32,
    r_knee_max_deg: f32,
    root_z_bounce_cm: f32,
    root_z_peak_lift_cm: f32,
    max_stretch_mm: f32,
    max_stretch_bone: String,
    min_foot_bone_z_m: f32,
    min_foot_sole_z_m: f32,
}

#[derive(Clone, Debug)]
struct ClothReport {
    active_chains: usize,
    max_rear_shelf_deg: f32,
    max_rear_shelf_chain: String,
    max_hem_swing_m: f32,
    min_leg_clearance_m: f32,
    min_leg_clearance_chain: String,
    min_leg_clearance_time_s: f32,
    min_floor_clearance_m: f32,
    shelf_flagged: bool,
    leg_clip_flagged: bool,
    floor_clip_flagged: bool,
}

#[derive(Clone, Debug)]
struct FluidityGaitReport {
    /// Composite 0..=100 smoothness & organic-motion score (`100` = silky AAA flow).
    fluidity_score: u8,
    /// Worst full-body joint angular jerk across 11 spine/limb bones (`deg/s^3` @ 30fps stride).
    worst_joint_name: String,
    worst_joint_jerk_dps3: f32,
    worst_joint_time_s: f32,
    /// Locomotion-specific gait metrics (`None` for non-locomotion clips).
    stride_length_m: Option<f32>,
    implied_speed_mps: Option<f32>,
    foot_air_stall_frames: usize,
    l_arm_swing_m: Option<f32>,
    r_arm_swing_m: Option<f32>,
    l_elbow_range_deg: f32,
    r_elbow_range_deg: f32,
    pelvis_yaw_range_deg: f32,
    torso_yaw_range_deg: f32,
    short_stride_skate: bool,
    foot_air_stall: bool,
    frozen_run_arm: bool,
    stiff_run_torso: bool,
    robotic_joint_snap: bool,
}

#[derive(Clone, Debug)]
struct ClipReport {
    name: String,
    kind: ClipKind,
    timing: TimingReport,
    kinetic: KineticReport,
    continuity: ContinuityReport,
    biomech: BiomechReport,
    cloth: ClothReport,
    fluidity: FluidityGaitReport,
    flags: Vec<String>,
    rework_reasons: Vec<String>,
    polish_reasons: Vec<String>,
    verdict: Verdict,
}

#[derive(Clone, Debug)]
struct SeamReport {
    from_clip: String,
    to_clip: String,
    handoff_s: f32,
    hand_jump_cm: f32,
    blade_dot: f32,
    blade_angle_deg: f32,
    root_z_delta_cm: f32,
    vel_dot: f32,
    rewind_hitch: bool,
    status: &'static str,
}

#[derive(Clone, Debug)]
struct ChainReport {
    label: String,
    clips: Vec<String>,
    seams: Vec<SeamReport>,
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            print_usage();
            return ExitCode::from(2);
        }
    };

    let t0 = Instant::now();
    let body = match load_mdl(&args.body_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("failed to load body model {}: {e}", args.body_path.display());
            return ExitCode::from(2);
        }
    };
    let pack = match load_mdl(&args.pack_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("failed to load animation pack {}: {e}", args.pack_path.display());
            return ExitCode::from(2);
        }
    };

    let rest = AnimPose::rest(&body);
    let rig = RigNodes::from_model(&body, &rest);
    let anim_scale = if body.animation_scale > 0.0 { body.animation_scale } else { 1.0 };

    // Index pack clips case-insensitively.
    let mut anim_by_name: HashMap<String, &Animation> = HashMap::with_capacity(pack.animations.len());
    for anim in &pack.animations {
        anim_by_name.insert(anim.name.to_ascii_lowercase(), anim);
    }

    let filter_set: HashSet<String> = args.clip_filters.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut selected_anims: Vec<&Animation> = pack
        .animations
        .iter()
        .filter(|a| filter_set.is_empty() || filter_set.contains(&a.name.to_ascii_lowercase()))
        .collect();
    selected_anims.sort_by_key(|a| a.name.to_ascii_lowercase());

    if selected_anims.is_empty() {
        eprintln!(
            "no animations matched in {} (pack has {} clips)",
            args.pack_path.display(),
            pack.animations.len()
        );
        return ExitCode::from(2);
    }

    let mut cloth_sim = RobeClothSim::from_model(&body);
    let mut clip_reports = Vec::with_capacity(selected_anims.len());
    for anim in &selected_anims {
        clip_reports.push(evaluate_clip(&body, &rest, &rig, &mut cloth_sim, anim, anim_scale, args.fps));
    }

    // Evaluate combo chains (custom --chain if supplied, otherwise all 7 forms + unarmed if clips exist).
    let chains_to_eval: Vec<(String, Vec<String>)> = if !args.custom_chains.is_empty() {
        args.custom_chains.clone()
    } else if filter_set.is_empty() {
        DEFAULT_CHAINS
            .iter()
            .map(|(label, clips)| ((*label).to_string(), clips.iter().map(|c| (*c).to_string()).collect()))
            .collect()
    } else {
        Vec::new()
    };

    let mut chain_reports = Vec::new();
    for (label, clips) in &chains_to_eval {
        if let Some(cr) = evaluate_chain(label, clips, &anim_by_name, &body, &rest, &rig, anim_scale, args.fps) {
            chain_reports.push(cr);
        }
    }

    let elapsed_s = t0.elapsed().as_secs_f32();
    print_human_report(&args, &body, &pack, &clip_reports, &chain_reports, elapsed_s);

    if let Some(json_path) = &args.json_out {
        let json = render_json_report(&args, &body, &pack, &clip_reports, &chain_reports, elapsed_s);
        if let Some(parent) = json_path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(e) = fs::create_dir_all(parent)
        {
            eprintln!("failed to create directory {}: {e}", parent.display());
            return ExitCode::from(2);
        }
        if let Err(e) = fs::write(json_path, json) {
            eprintln!("failed to write JSON report {}: {e}", json_path.display());
            return ExitCode::from(2);
        }
        println!("\nWrote JSON report: {}", json_path.display());
    }

    let rework_count = clip_reports.iter().filter(|r| r.verdict == Verdict::Rework).count();
    let hitch_count: usize = chain_reports
        .iter()
        .flat_map(|c| c.seams.iter())
        .filter(|s| s.rewind_hitch)
        .count();

    if args.strict && (rework_count > 0 || hitch_count > 0) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut out = CliArgs::default();
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_usage();
                return Ok(None);
            }
            "--body" => {
                let v = it.next().ok_or("--body requires a path")?;
                out.body_path = PathBuf::from(v);
            }
            "--pack" => {
                let v = it.next().ok_or("--pack requires a path")?;
                out.pack_path = PathBuf::from(v);
            }
            "--clip" => {
                let v = it.next().ok_or("--clip requires a clip name or comma-separated list")?;
                for part in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    out.clip_filters.push(part.to_string());
                }
            }
            "--chain" => {
                let v = it.next().ok_or("--chain requires comma-separated clip names")?;
                let clips: Vec<String> = v
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if clips.len() < 2 {
                    return Err(format!("--chain requires at least 2 clips, got {v:?}"));
                }
                let idx = out.custom_chains.len() + 1;
                out.custom_chains.push((format!("Custom Chain #{idx}"), clips));
            }
            "--json" => {
                let v = it.next().ok_or("--json requires an output file path")?;
                out.json_out = Some(PathBuf::from(v));
            }
            "--fps" => {
                let v = it.next().ok_or("--fps requires a number")?;
                let fps: f32 = v.parse().map_err(|_| format!("invalid --fps value {v:?}"))?;
                if !fps.is_finite() || fps < 15.0 || fps > 240.0 {
                    return Err(format!("--fps must be in 15..=240, got {fps}"));
                }
                out.fps = fps;
            }
            "--strict" => out.strict = true,
            "--verbose" | "-v" => out.verbose = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Some(out))
}

fn print_usage() {
    println!(
        "anim_interpret — Project Redemption Programmatic Animation Motion, Feel & Cloth Interpreter\n\
         \n\
         USAGE:\n\
           cargo run --release -p tsl-anim --bin anim_interpret -- [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           --body <path>        Body .mdl path (default: $REDEMPTION_BODY_MDL or {DEFAULT_BODY_MDL})\n\
           --pack <path>        Supermodel .mdl path (default: $REDEMPTION_REDEEMED_PACK or {DEFAULT_PACK_MDL})\n\
           --clip <name[,...]>  Filter to specific clip(s) (repeatable)\n\
           --chain <c1,c2,...>  Evaluate custom combo-handoff seam chain (repeatable)\n\
           --json <path>        Write full JSON report to <path>\n\
           --fps <hz>           Evaluation sample rate in Hz (default: 60)\n\
           --strict             Exit non-zero if any clip is REWORK or any combo seam hitches\n\
           --verbose, -v        Print full diagnostics for every clip (including SHIP)\n\
           --help, -h           Show this message"
    );
}

fn load_mdl(path: &Path) -> Result<Model, String> {
    let mdl = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mdx_path = path.with_extension("mdx");
    let mdx = if mdx_path.exists() {
        fs::read(&mdx_path).map_err(|e| format!("read {}: {e}", mdx_path.display()))?
    } else {
        Vec::new()
    };
    Model::parse(&mdl, &mdx).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn classify_clip(name: &str, meta: &ClipMeta) -> ClipKind {
    let lower = name.to_ascii_lowercase();
    if is_stance_loop_clip(&lower)
        || lower == "g2r1"
        || lower == "g3r1"
        || lower == "g4r1"
        || lower.starts_with("rk_stance_")
        || lower.ends_with("_guard")
        || lower.starts_with("pause")
    {
        return ClipKind::Stance;
    }
    if lower.starts_with("rk_run") || lower.ends_with("_run") || lower.starts_with("run") || lower.starts_with("walk") {
        return ClipKind::Locomotion;
    }
    if lower.starts_with("rk_evade") {
        return ClipKind::Evade;
    }
    if is_stagger_clip(&lower)
        || meta
            .events
            .iter()
            .any(|e| matches!(e.token, AnimEventToken::EchoStaggerOn))
    {
        return ClipKind::HitReact;
    }
    if lower.starts_with("rk_force") {
        return ClipKind::ForceCast;
    }
    if lower.starts_with("rk_ua_")
        || lower.starts_with("rk_tk_")
        || matches!(
            lower.as_str(),
            "rk_jab"
                | "rk_cross"
                | "rk_elbow"
                | "rk_backfist"
                | "rk_low_sweep"
                | "rk_roundhouse"
                | "rk_knee"
                | "rk_spin_heel"
        )
    {
        return ClipKind::UnarmedAttack;
    }
    let has_evade = meta
        .events
        .iter()
        .any(|e| matches!(e.token, AnimEventToken::EvadeOn | AnimEventToken::EvadeOff));
    let has_hit = !meta.hit_times_s.is_empty() || !meta.hit_windows.is_empty();
    if has_evade && !has_hit {
        return ClipKind::Evade;
    }
    ClipKind::LightsaberAttack
}

fn evaluate_clip(
    body: &Model,
    rest: &AnimPose,
    rig: &RigNodes,
    cloth_sim: &mut RobeClothSim,
    anim: &Animation,
    anim_scale: f32,
    fps: f32,
) -> ClipReport {
    let meta = ClipMeta::from_animation(anim);
    let kind = classify_clip(&anim.name, &meta);
    let length_s = anim.length.max(1e-3);
    let dt = 1.0 / fps;
    let steps = ((length_s * fps).round() as usize).max(2);
    let binding = ClipBinding::compile(body, anim, anim_scale);

    // 1. Parse Timing & Event Contract.
    let mut hit_on_times = Vec::new();
    let mut hit_off_times = Vec::new();
    let mut evade_windows = Vec::new();
    let mut open_evade: Option<f32> = None;
    let mut unknown_events = Vec::new();

    for ev in &meta.events {
        if AnimEventToken::parse_strict(&ev.raw).is_err() {
            unknown_events.push(ev.raw.clone());
        }
        match &ev.token {
            AnimEventToken::HitOn { .. } => hit_on_times.push(ev.time),
            AnimEventToken::HitOff { .. } => hit_off_times.push(ev.time),
            AnimEventToken::EvadeOn => open_evade = Some(ev.time),
            AnimEventToken::EvadeOff => {
                if let Some(t0) = open_evade.take() {
                    evade_windows.push((t0, ev.time.max(t0)));
                }
            }
            _ => {}
        }
    }
    if let Some(t0) = open_evade {
        evade_windows.push((t0, length_s));
    }

    let cc_combo_s = meta
        .cancel_windows
        .iter()
        .find(|c| c.kind == CancelKind::Combo)
        .map(|c| c.start_s);
    let cc_dodge_s = meta
        .cancel_windows
        .iter()
        .find(|c| c.kind == CancelKind::Dodge)
        .map(|c| c.start_s);

    // Active window bounds for Jade Empire phase breakdown.
    let (active_start_s, active_end_s, active_sum_s) = if !meta.hit_windows.is_empty() {
        let s = meta.hit_windows.iter().map(|w| w.start_s).fold(f32::INFINITY, f32::min);
        let e = meta.hit_windows.iter().map(|w| w.end_s).fold(0.0_f32, f32::max);
        let sum: f32 = meta.hit_windows.iter().map(|w| (w.end_s - w.start_s).max(0.0)).sum();
        (s.clamp(0.0, length_s), e.clamp(0.0, length_s), sum)
    } else if !meta.hit_times_s.is_empty() {
        let first = meta.hit_times_s[0];
        let last = *meta.hit_times_s.last().unwrap_or(&first);
        let s = (first - 0.03).max(0.0);
        let e = (last + 0.05).min(length_s);
        (s, e, (e - s).max(0.0))
    } else if !evade_windows.is_empty() {
        let s = evade_windows[0].0;
        let e = evade_windows.last().map_or(s, |w| w.1);
        (s, e, (e - s).max(0.0))
    } else {
        (0.0, 0.0, 0.0)
    };

    let follow_end_s = cc_combo_s
        .or(cc_dodge_s)
        .unwrap_or((active_end_s + 0.12).min(length_s))
        .clamp(active_end_s, length_s);

    let (anticipation_pct, active_pct, follow_through_pct, recovery_pct) = if active_sum_s > 0.0 {
        let ant = (active_start_s / length_s) * 100.0;
        let act = ((active_end_s - active_start_s).max(0.0) / length_s) * 100.0;
        let ft = ((follow_end_s - active_end_s).max(0.0) / length_s) * 100.0;
        let rec = ((length_s - follow_end_s).max(0.0) / length_s) * 100.0;
        (ant, act, ft, rec)
    } else {
        (0.0, 0.0, 0.0, 100.0)
    };

    // 2. Sample every frame at 60 Hz via ClipBinding + AnimPose.
    let sample_count = steps + 1;
    let mut times = Vec::with_capacity(sample_count);
    let mut pelvis_rot = Vec::with_capacity(sample_count);
    let mut pelvis_pos = Vec::with_capacity(sample_count);
    let mut torso_rot = Vec::with_capacity(sample_count);
    let mut chest_rot = Vec::with_capacity(sample_count);
    let mut rhand_pos = Vec::with_capacity(sample_count);
    let mut lhand_pos = Vec::with_capacity(sample_count);
    let mut rfoot_pos = Vec::with_capacity(sample_count);
    let mut lfoot_pos = Vec::with_capacity(sample_count);
    let mut blade_tip_pos = Vec::with_capacity(sample_count);
    let mut blade_axes = Vec::with_capacity(sample_count);
    let mut wrist_roll_angles = Vec::with_capacity(sample_count);
    let mut lbicep_rot = Vec::with_capacity(sample_count);
    let mut lforearm_rot = Vec::with_capacity(sample_count);
    let mut rbicep_rot = Vec::with_capacity(sample_count);
    let mut rforearm_rot = Vec::with_capacity(sample_count);
    let mut lthigh_rot = Vec::with_capacity(sample_count);
    let mut rthigh_rot = Vec::with_capacity(sample_count);
    let mut lshin_rot = Vec::with_capacity(sample_count);
    let mut rshin_rot = Vec::with_capacity(sample_count);

    let mut pose = rest.clone();
    let mut pose_first: Option<AnimPose> = None;
    let mut pose_last: Option<AnimPose> = None;

    // Biomechanical accumulators.
    let mut r_elbow_min = f32::INFINITY;
    let mut r_elbow_max = 0.0_f32;
    let mut l_elbow_min = f32::INFINITY;
    let mut l_elbow_max = 0.0_f32;
    let mut impossible_elbow_frames = 0usize;
    let mut impossible_elbow_detail: Option<String> = None;

    let mut r_wrist_max_bend = 0.0_f32;
    let mut l_wrist_max_bend = 0.0_f32;
    let mut r_wrist_max_twist = 0.0_f32;
    let mut l_wrist_max_twist = 0.0_f32;

    let mut l_knee_min = f32::INFINITY;
    let mut l_knee_max = f32::NEG_INFINITY;
    let mut r_knee_min = f32::INFINITY;
    let mut r_knee_max = f32::NEG_INFINITY;

    let mut root_z_min = f32::INFINITY;
    let mut root_z_max = f32::NEG_INFINITY;
    let mut root_z_frame0 = 0.0_f32;

    let mut max_stretch_mm = 0.0_f32;
    let mut max_stretch_bone = String::from("-");
    let mut min_foot_bone_z = f32::INFINITY;

    for i in 0..sample_count {
        let t = (i as f32 * dt).min(length_s);
        times.push(t);
        binding.evaluate_from_rest(rest, anim, t, false, &mut pose);
        if i == 0 {
            pose_first = Some(pose.clone());
        }
        if i + 1 == sample_count {
            pose_last = Some(pose.clone());
        }
        let world = pose.world(body);

        let p_pelvis = rig.pelvis.map_or(Vec3::ZERO, |idx| mat_pos(&world[idx]));
        let q_pelvis = rig.pelvis.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx]));
        let q_torso = rig.torso.map_or(q_pelvis, |idx| mat_rot(&world[idx]));
        let q_chest = rig.torso_upr.map_or(q_torso, |idx| mat_rot(&world[idx]));
        let p_rh = rig.rhand_g.map_or(Vec3::ZERO, |idx| mat_pos(&world[idx]));
        let p_lh = rig.lhand_g.map_or(Vec3::ZERO, |idx| mat_pos(&world[idx]));
        let p_rf = rig.rfoot_t.or(rig.rfoot).map_or(Vec3::ZERO, |idx| mat_pos(&world[idx]));
        let p_lf = rig.lfoot_t.or(rig.lfoot).map_or(Vec3::ZERO, |idx| mat_pos(&world[idx]));

        let (hilt_pos, blade_axis) = sample_blade_hilt_and_axis(&world, rig);
        let tip_pos = hilt_pos + blade_axis * SABER_LENGTH_M;

        pelvis_pos.push(p_pelvis);
        pelvis_rot.push(q_pelvis);
        torso_rot.push(q_torso);
        chest_rot.push(q_chest);
        rhand_pos.push(p_rh);
        lhand_pos.push(p_lh);
        rfoot_pos.push(p_rf);
        lfoot_pos.push(p_lf);
        blade_tip_pos.push(tip_pos);
        blade_axes.push(blade_axis);
        lbicep_rot.push(rig.lbicep.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        lforearm_rot.push(rig.lforearm.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        rbicep_rot.push(rig.rbicep.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        rforearm_rot.push(rig.rforearm.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        lthigh_rot.push(rig.lthigh.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        rthigh_rot.push(rig.rthigh.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        lshin_rot.push(rig.lshin.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));
        rshin_rot.push(rig.rshin.map_or(Quat::IDENTITY, |idx| mat_rot(&world[idx])));

        // Track cumulative wrist/forearm axial roll angle around forearm axis (captures pronation/supination
        // + weapon-socket finger-spin flourishes without confounding with pure arm swing!).
        let roll_deg = sample_right_forearm_blade_roll_deg(&world, rig);
        wrist_roll_angles.push(roll_deg);

        // Root Z bounce tracking.
        if let Some(rd) = rig.rootdummy {
            let rz = mat_pos(&world[rd]).z;
            if i == 0 {
                root_z_frame0 = rz;
            }
            root_z_min = root_z_min.min(rz);
            root_z_max = root_z_max.max(rz);
        }

        // Chest anatomical frame for elbow pole validation.
        let chest_frame = compute_chest_frame(&world, rig);

        // Right arm elbow flexion + pole sanity.
        if let (Some(sh), Some(el), Some(wr)) = (rig.rbicep, rig.rforearm, rig.rhand_g) {
            let p_sh = mat_pos(&world[sh]);
            let p_el = mat_pos(&world[el]);
            let p_wr = mat_pos(&world[wr]);
            let interior = elbow_interior_deg(p_sh, p_el, p_wr);
            r_elbow_min = r_elbow_min.min(interior);
            r_elbow_max = r_elbow_max.max(interior);
            if let Some(reason) = check_elbow_pole_sanity(
                "R",
                1.0,
                p_sh,
                p_el,
                p_wr,
                mat_rot(&world[sh]) * rig.r_bicep_fwd_local,
                interior,
                chest_frame,
                t,
            ) {
                impossible_elbow_frames += 1;
                if impossible_elbow_detail.is_none() {
                    impossible_elbow_detail = Some(reason);
                }
            }
        }

        // Left arm elbow flexion + pole sanity.
        if let (Some(sh), Some(el), Some(wr)) = (rig.lbicep, rig.lforearm, rig.lhand_g) {
            let p_sh = mat_pos(&world[sh]);
            let p_el = mat_pos(&world[el]);
            let p_wr = mat_pos(&world[wr]);
            let interior = elbow_interior_deg(p_sh, p_el, p_wr);
            l_elbow_min = l_elbow_min.min(interior);
            l_elbow_max = l_elbow_max.max(interior);
            if let Some(reason) = check_elbow_pole_sanity(
                "L",
                -1.0,
                p_sh,
                p_el,
                p_wr,
                mat_rot(&world[sh]) * rig.l_bicep_fwd_local,
                interior,
                chest_frame,
                t,
            ) {
                impossible_elbow_frames += 1;
                if impossible_elbow_detail.is_none() {
                    impossible_elbow_detail = Some(reason);
                }
            }
        }

        // Wrist bend & twist against forearm rest.
        if let (Some(f), Some(h), Some((rest_rel, u_fore))) = (rig.rforearm, rig.rhand_g, rig.r_wrist_rest_rel) {
            let (bend, twist) = wrist_bend_and_twist_deg(mat_rot(&world[f]), mat_rot(&world[h]), rest_rel, u_fore);
            r_wrist_max_bend = r_wrist_max_bend.max(bend);
            r_wrist_max_twist = r_wrist_max_twist.max(twist);
        }
        if let (Some(f), Some(h), Some((rest_rel, u_fore))) = (rig.lforearm, rig.lhand_g, rig.l_wrist_rest_rel) {
            let (bend, twist) = wrist_bend_and_twist_deg(mat_rot(&world[f]), mat_rot(&world[h]), rest_rel, u_fore);
            l_wrist_max_bend = l_wrist_max_bend.max(bend);
            l_wrist_max_twist = l_wrist_max_twist.max(twist);
        }

        // Knee flexion (0..155 deg, negative = backward hyperextension).
        if let (Some(th), Some(sh), Some(ft)) = (rig.lthigh, rig.lshin, rig.lfoot) {
            let k_deg = signed_knee_flexion_deg(
                mat_pos(&world[th]),
                mat_pos(&world[sh]),
                mat_pos(&world[ft]),
                mat_rot(&world[th]) * rig.l_thigh_fwd_local,
            );
            l_knee_min = l_knee_min.min(k_deg);
            l_knee_max = l_knee_max.max(k_deg);
        }
        if let (Some(th), Some(sh), Some(ft)) = (rig.rthigh, rig.rshin, rig.rfoot) {
            let k_deg = signed_knee_flexion_deg(
                mat_pos(&world[th]),
                mat_pos(&world[sh]),
                mat_pos(&world[ft]),
                mat_rot(&world[th]) * rig.r_thigh_fwd_local,
            );
            r_knee_min = r_knee_min.min(k_deg);
            r_knee_max = r_knee_max.max(k_deg);
        }

        // Bone-length stretch error.
        for (label, a, b, rest_len) in &rig.structural_pairs {
            let live_len = mat_pos(&world[*a]).distance(mat_pos(&world[*b]));
            let err_mm = (live_len - *rest_len).abs() * 1000.0;
            if err_mm > max_stretch_mm {
                max_stretch_mm = err_mm;
                max_stretch_bone = label.clone();
            }
        }

        // Foot floor clearance.
        for f in [rig.lfoot, rig.lfoot_t, rig.rfoot, rig.rfoot_t].into_iter().flatten() {
            min_foot_bone_z = min_foot_bone_z.min(mat_pos(&world[f]).z);
        }
    }

    // Loop seam continuity for Stance & Locomotion clips.
    let (loop_seam_pos_mm, loop_seam_rot_deg) = if kind.is_grounded_loop()
        && let (Some(p0), Some(p1)) = (&pose_first, &pose_last)
    {
        let (pm, rd) = measure_loop_seam(p0, p1);
        (Some(pm), Some(rd))
    } else {
        (None, None)
    };

    // 3. Kinetic Chain & Wrist-Whip Lag.
    let pelvis_omega = angular_speed_curve(&pelvis_rot, dt);
    let pelvis_lin = linear_speed_curve(&pelvis_pos, dt);
    let torso_omega = angular_speed_curve(&torso_rot, dt);
    let chest_omega = angular_speed_curve(&chest_rot, dt);
    let rhand_vel = linear_velocity_curve(&rhand_pos, dt);
    let lhand_vel = linear_velocity_curve(&lhand_pos, dt);
    let rfoot_vel = linear_velocity_curve(&rfoot_pos, dt);
    let lfoot_vel = linear_velocity_curve(&lfoot_pos, dt);
    let tip_vel = linear_velocity_curve(&blade_tip_pos, dt);
    let tip_omega = axis_angular_speed_curve(&blade_axes, dt);

    let rhand_spd: Vec<f32> = rhand_vel.iter().map(|v| v.length()).collect();
    let lhand_spd: Vec<f32> = lhand_vel.iter().map(|v| v.length()).collect();
    let rfoot_spd: Vec<f32> = rfoot_vel.iter().map(|v| v.length()).collect();
    let lfoot_spd: Vec<f32> = lfoot_vel.iter().map(|v| v.length()).collect();
    let tip_spd: Vec<f32> = tip_vel.iter().map(|v| v.length()).collect();

    // Select primary striking limb for unarmed clips (so kicks/jabs aren't falsely judged on idle right hand!).
    let (effector_name, active_hand_spd, active_eff_vel, active_eff_spd): (String, &Vec<f32>, &Vec<Vec3>, &Vec<f32>) =
        if kind == ClipKind::UnarmedAttack {
            let candidates: [(&str, &Vec<Vec3>, &Vec<f32>); 4] = [
                ("Rhand_g", &rhand_vel, &rhand_spd),
                ("Lhand_g", &lhand_vel, &lhand_spd),
                ("rfootT_g", &rfoot_vel, &rfoot_spd),
                ("lfootT_g", &lfoot_vel, &lfoot_spd),
            ];
            let best = candidates
                .into_iter()
                .max_by(|a, b| {
                    peak_in_window(a.2, &times, active_start_s - 0.12, active_end_s + 0.08)
                        .1
                        .total_cmp(&peak_in_window(b.2, &times, active_start_s - 0.12, active_end_s + 0.08).1)
                })
                .unwrap();
            (best.0.to_string(), best.2, best.1, best.2)
        } else {
            ("rhand_tip".to_string(), &rhand_spd, &tip_vel, &tip_spd)
        };

    // Kinetic peak detection window: launch through active impact.
    let kin_win_start = if active_sum_s > 0.0 {
        (active_start_s - 0.22).max(0.0)
    } else {
        0.0
    };
    let kin_win_end = if active_sum_s > 0.0 {
        (active_end_s + 0.08).min(length_s)
    } else {
        length_s
    };

    // Combine pelvis angular drive with linear thrust drive if pelvis barely rotates (e.g. straight lunge/jab).
    let pelvis_drive: Vec<f32> = pelvis_omega
        .iter()
        .zip(&pelvis_lin)
        .map(|(&w, &v)| w + v * 90.0)
        .collect();

    let pelvis_s = smooth3(&pelvis_drive);
    let torso_s = smooth3(&torso_omega);
    let chest_s = smooth3(&chest_omega);
    let hand_s = smooth3(active_hand_spd);
    let tip_omega_s = smooth3(&tip_omega);

    let (t_pelvis, _) = peak_in_window(&pelvis_s, &times, kin_win_start, kin_win_end);
    let (_, peak_pelvis_omega_dps) = peak_in_window(&pelvis_omega, &times, kin_win_start, kin_win_end);
    let (t_torso, _) = peak_in_window(&torso_s, &times, kin_win_start, kin_win_end);
    let (t_chest, _) = peak_in_window(&chest_s, &times, kin_win_start, kin_win_end);
    let (t_hand, peak_hand_speed_mps) = peak_in_window(&hand_s, &times, kin_win_start, kin_win_end);
    let (t_tip_ang, peak_tip_omega_dps) = peak_in_window(&tip_omega_s, &times, kin_win_start, kin_win_end);
    let (_, peak_tip_speed_mps) = peak_in_window(&tip_spd, &times, kin_win_start, kin_win_end);

    let pelvis_to_hand_lag_f30 = (t_hand - t_pelvis) * FPS_30;
    let chest_to_hand_lag_f30 = (t_hand - t_chest) * FPS_30;
    let hand_to_tip_lag_f30 = (t_tip_ang - t_hand) * FPS_30;

    let (wrist_roll_range_deg, wrist_roll_std_deg) = angle_range_and_std_deg(&wrist_roll_angles);

    let simultaneous_mannequin = kind.is_attack() && pelvis_to_hand_lag_f30 <= 0.0;
    let rigid_broomstick = kind == ClipKind::LightsaberAttack
        && (hand_to_tip_lag_f30 <= 0.0 || wrist_roll_range_deg < 4.0 || wrist_roll_std_deg < 1.5);

    let kinetic = KineticReport {
        effector_name,
        peak_pelvis_time_s: t_pelvis,
        peak_torso_time_s: t_torso,
        peak_chest_time_s: t_chest,
        peak_hand_time_s: t_hand,
        peak_tip_ang_time_s: t_tip_ang,
        peak_pelvis_omega_dps,
        peak_hand_speed_mps,
        peak_tip_speed_mps,
        peak_tip_omega_dps,
        pelvis_to_hand_lag_f30,
        chest_to_hand_lag_f30,
        hand_to_tip_lag_f30,
        wrist_roll_range_deg,
        wrist_roll_std_deg,
        simultaneous_mannequin,
        rigid_broomstick,
    };

    // 4. Velocity Continuity & Anti-Stiff Detector.
    let continuity = analyze_continuity(
        kind,
        &times,
        active_eff_vel,
        active_eff_spd,
        &blade_axes,
        active_start_s,
        active_end_s,
        follow_end_s,
        length_s,
        dt,
    );

    // 5. Biomechanical summary.
    let root_z_bounce_cm = if root_z_min.is_finite() && root_z_max.is_finite() {
        (root_z_max - root_z_min) * 100.0
    } else {
        0.0
    };
    let root_z_peak_lift_cm = if root_z_max.is_finite() {
        (root_z_max - root_z_frame0).max(0.0) * 100.0
    } else {
        0.0
    };
    let min_foot_bone_z_m = if min_foot_bone_z.is_finite() { min_foot_bone_z } else { 0.0 };
    let min_foot_sole_z_m = min_foot_bone_z_m - rig.rest_foot_sole_offset_m;

    let biomech = BiomechReport {
        r_elbow_min_deg: if r_elbow_min.is_finite() { r_elbow_min } else { 90.0 },
        r_elbow_max_deg: r_elbow_max,
        l_elbow_min_deg: if l_elbow_min.is_finite() { l_elbow_min } else { 90.0 },
        l_elbow_max_deg: l_elbow_max,
        impossible_elbow_frames,
        impossible_elbow_detail,
        r_wrist_max_bend_deg: r_wrist_max_bend,
        l_wrist_max_bend_deg: l_wrist_max_bend,
        r_wrist_max_twist_deg: r_wrist_max_twist,
        l_wrist_max_twist_deg: l_wrist_max_twist,
        l_knee_min_deg: if l_knee_min.is_finite() { l_knee_min } else { 0.0 },
        l_knee_max_deg: if l_knee_max.is_finite() { l_knee_max } else { 0.0 },
        r_knee_min_deg: if r_knee_min.is_finite() { r_knee_min } else { 0.0 },
        r_knee_max_deg: if r_knee_max.is_finite() { r_knee_max } else { 0.0 },
        root_z_bounce_cm,
        root_z_peak_lift_cm,
        max_stretch_mm,
        max_stretch_bone,
        min_foot_bone_z_m,
        min_foot_sole_z_m,
    };

    // 6. Live RobeClothSim Envelope Audit (actual runtime Rust solver!).
    let cloth = audit_live_cloth(body, rest, rig, cloth_sim, &binding, anim, kind, length_s, fps);

    // 6b. Full-Body Smoothness & Locomotion Gait Fluidity Auditor (V2).
    let joint_tracks: [(&str, &[Quat]); 11] = [
        ("pelvis", &pelvis_rot),
        ("torso", &torso_rot),
        ("chest", &chest_rot),
        ("lbicep", &lbicep_rot),
        ("lforearm", &lforearm_rot),
        ("rbicep", &rbicep_rot),
        ("rforearm", &rforearm_rot),
        ("lthigh", &lthigh_rot),
        ("rthigh", &rthigh_rot),
        ("lshin", &lshin_rot),
        ("rshin", &rshin_rot),
    ];
    let fluidity = analyze_fluidity_and_gait(
        &anim.name,
        kind,
        length_s,
        dt,
        &times,
        &joint_tracks,
        &pelvis_pos,
        &pelvis_rot,
        &chest_rot,
        &lhand_pos,
        &rhand_pos,
        &lfoot_pos,
        &rfoot_pos,
        &lfoot_spd,
        &rfoot_spd,
        &biomech,
        &kinetic,
        &continuity,
    );

    let timing = TimingReport {
        length_s,
        sample_count,
        hit_on_times,
        hit_times: meta.hit_times_s,
        hit_off_times,
        cc_combo_s,
        cc_dodge_s,
        evade_windows,
        unknown_events,
        anticipation_pct,
        active_pct,
        follow_through_pct,
        recovery_pct,
        loop_seam_pos_mm,
        loop_seam_rot_deg,
    };

    // 7. Compute flags & verdict (SHIP | MINOR POLISH | REWORK).
    let (flags, rework_reasons, polish_reasons, verdict) =
        compute_verdict(&anim.name, kind, &timing, &kinetic, &continuity, &biomech, &cloth, &fluidity);

    ClipReport {
        name: anim.name.clone(),
        kind,
        timing,
        kinetic,
        continuity,
        biomech,
        cloth,
        fluidity,
        flags,
        rework_reasons,
        polish_reasons,
        verdict,
    }
}

#[allow(clippy::too_many_arguments)]
fn analyze_continuity(
    kind: ClipKind,
    times: &[f32],
    eff_vel: &[Vec3],
    eff_spd: &[f32],
    blade_axes: &[Vec3],
    active_start_s: f32,
    active_end_s: f32,
    follow_end_s: f32,
    length_s: f32,
    dt: f32,
) -> ContinuityReport {
    let win_start = if active_end_s > active_start_s {
        (active_start_s - 0.10).max(0.0)
    } else {
        0.0
    };
    let win_end = if active_end_s > active_start_s {
        (active_end_s + 0.08).min(length_s)
    } else {
        length_s
    };

    // Acceleration & jerk evaluated at 30fps cadence stride (matching native MDL keyframe rate)
    // so piecewise-linear SLERP between 30fps keys does not inject artificial 60Hz half-step spikes.
    let stride = ((1.0 / (dt * FPS_30)).round() as usize).max(1);
    let dt_k = dt * (stride as f32);
    let n = eff_vel.len();
    let mut acc = vec![Vec3::ZERO; n];
    for i in stride..n.saturating_sub(stride) {
        acc[i] = (eff_vel[i + stride] - eff_vel[i - stride]) / (2.0 * dt_k);
    }
    let mut jerk = vec![0.0_f32; n];
    for i in (2 * stride)..n.saturating_sub(2 * stride) {
        jerk[i] = ((acc[i + stride] - acc[i - stride]) / (2.0 * dt_k)).length();
    }

    let mut strike_min_speed = f32::INFINITY;
    let mut strike_peak_speed = 0.0_f32;
    let mut strike_peak_jerk = 0.0_f32;
    let mut max_drop_ratio = 0.0_f32;
    let mut stall_count = 0usize;
    let mut max_consec_stall = 0usize;
    let mut cur_consec_stall = 0usize;
    let mut first_stall_time_s = None;
    let mut strike_jerks = Vec::new();

    // Core stall check strictly between anticipation end (hit_on) and follow-through start (hit_off).
    let stall_start = active_start_s;
    let stall_end = active_end_s.max(stall_start);

    for (i, &t) in times.iter().enumerate() {
        if t >= win_start && t <= win_end {
            let s = eff_spd[i];
            strike_peak_speed = strike_peak_speed.max(s);
            strike_peak_jerk = strike_peak_jerk.max(jerk[i]);
            strike_jerks.push(jerk[i]);

            if i >= stride && eff_spd[i - stride] > 2.5 {
                let drop = (eff_spd[i - stride] - s) / eff_spd[i - stride];
                if drop > max_drop_ratio {
                    max_drop_ratio = drop;
                }
            }
        }
        if kind.is_attack() && stall_end > stall_start && t >= stall_start && t <= stall_end {
            let s = eff_spd[i];
            strike_min_speed = strike_min_speed.min(s);
            if s < 0.35 {
                stall_count += 1;
                cur_consec_stall += 1;
                max_consec_stall = max_consec_stall.max(cur_consec_stall);
                if first_stall_time_s.is_none() {
                    first_stall_time_s = Some(t);
                }
            } else {
                cur_consec_stall = 0;
            }
        }
    }

    // Also inspect follow-through transition up to cc:combo for brick-wall clamp01 deceleration snaps.
    let ft_end = (follow_end_s + 0.04).min(length_s);
    for (i, &t) in times.iter().enumerate() {
        if t > win_end && t <= ft_end {
            strike_peak_jerk = strike_peak_jerk.max(jerk[i]);
            if i >= stride && eff_spd[i - stride] > 2.5 {
                let drop = (eff_spd[i - stride] - eff_spd[i]) / eff_spd[i - stride];
                max_drop_ratio = max_drop_ratio.max(drop);
            }
        }
    }

    strike_jerks.sort_by(|a, b| a.total_cmp(b));
    let median_jerk = if strike_jerks.is_empty() {
        0.0
    } else {
        strike_jerks[strike_jerks.len() / 2]
    };

    // Brick-wall clamp01 signature: abrupt > 75% velocity cliff over one 30fps step
    // OR huge isolated jerk spike (> 12000 m/s^3 AND > 6x median strike jerk).
    let brick_wall_jerk_spike = (kind.is_attack() || kind == ClipKind::HitReact)
        && (max_drop_ratio > 0.75 || (strike_peak_jerk > 12000.0 && strike_peak_jerk > median_jerk.max(250.0) * 6.0));
    let _ = max_consec_stall;

    // Total swept blade arc & chord during active hit_on..hit_off.
    let mut swept_arc_deg = 0.0_f32;
    let mut first_axis: Option<Vec3> = None;
    let mut last_axis: Option<Vec3> = None;
    if active_end_s > active_start_s {
        let mut prev_axis: Option<Vec3> = None;
        for (i, &t) in times.iter().enumerate() {
            if t >= active_start_s - 1e-4 && t <= active_end_s + 1e-4 {
                let ax = blade_axes[i];
                if first_axis.is_none() {
                    first_axis = Some(ax);
                }
                last_axis = Some(ax);
                if let Some(p) = prev_axis {
                    swept_arc_deg += p.dot(ax).clamp(-1.0, 1.0).acos().to_degrees();
                }
                prev_axis = Some(ax);
            }
        }
    }
    let blade_chord_arc_deg = match (first_axis, last_axis) {
        (Some(a), Some(b)) => a.dot(b).clamp(-1.0, 1.0).acos().to_degrees(),
        _ => 0.0,
    };

    ContinuityReport {
        strike_min_speed_mps: if strike_min_speed.is_finite() { strike_min_speed } else { 0.0 },
        strike_peak_speed_mps: strike_peak_speed,
        strike_peak_jerk_mps3: strike_peak_jerk,
        max_single_frame_drop_ratio: max_drop_ratio,
        mid_swing_stall_count: stall_count,
        first_stall_time_s,
        brick_wall_jerk_spike,
        swept_blade_arc_deg: swept_arc_deg,
        blade_chord_arc_deg,
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_live_cloth(
    body: &Model,
    rest: &AnimPose,
    rig: &RigNodes,
    cloth_sim: &mut RobeClothSim,
    binding: &ClipBinding,
    anim: &Animation,
    kind: ClipKind,
    length_s: f32,
    fps: f32,
) -> ClothReport {
    let active_chains = cloth_sim.chain_count();
    if cloth_sim.is_empty() {
        return ClothReport {
            active_chains: 0,
            max_rear_shelf_deg: 0.0,
            max_rear_shelf_chain: String::from("-"),
            max_hem_swing_m: 0.0,
            min_leg_clearance_m: 0.0,
            min_leg_clearance_chain: String::from("-"),
            min_leg_clearance_time_s: 0.0,
            min_floor_clearance_m: 0.0,
            shelf_flagged: false,
            leg_clip_flagged: false,
            floor_clip_flagged: false,
        };
    }

    cloth_sim.reset();
    let dt = 1.0 / fps;
    let mut pose = rest.clone();

    // Warm-up settle: 1.0s for cyclic loops, and 12 frames on frame-0 pose for non-loops so we
    // evaluate real settled in-engine drape rather than an artificial Frame-0 teleport snap!
    let warmup_steps: usize = if kind.is_grounded_loop() { (fps * 1.0).round() as usize } else { 12 };
    let clip_steps: usize = ((length_s * fps).round() as usize).max(2);
    let total_steps = warmup_steps + clip_steps + 1;

    let mut max_rear_shelf_deg = 0.0_f32;
    let mut max_rear_shelf_chain = String::from("-");
    let mut max_hem_swing_m = 0.0_f32;
    let mut min_leg_clearance_m = f32::INFINITY;
    let mut min_leg_clearance_chain = String::from("-");
    let mut min_leg_clearance_time_s = 0.0_f32;
    let mut min_floor_clearance_m = f32::INFINITY;

    let rear_chains = [
        (ClothChainKind::BackCenter, "mRobe1"),
        (ClothChainKind::LeftSkirt, "lRobe1"),
        (ClothChainKind::RightSkirt, "rRobe1"),
    ];
    let all_skirts = [
        ClothChainKind::FrontApron,
        ClothChainKind::BackCenter,
        ClothChainKind::LeftSkirt,
        ClothChainKind::RightSkirt,
    ];
    let all_kinds = [
        ClothChainKind::FrontApron,
        ClothChainKind::BackCenter,
        ClothChainKind::LeftSkirt,
        ClothChainKind::RightSkirt,
        ClothChainKind::LeftSleeve,
        ClothChainKind::RightSleeve,
        ClothChainKind::Cape,
    ];

    for step in 0..total_steps {
        let sim_t = step as f32 * dt;
        let clip_t = if kind.is_grounded_loop() {
            sim_t.rem_euclid(length_s)
        } else {
            ((step.saturating_sub(warmup_steps)) as f32 * dt).min(length_s)
        };

        // Read root XY for authentic world_pos transport, then evaluate with strip_root_xy = true
        // (matching live runtime RootMotionExtractor + RobeClothSim).
        // Keep in-place `world_pos = 0` on locomotion clips so the upper-hip backward shelf gate
        // (`>= 16 deg`) tests pure torso-lean / leg-capsule interference without confounding with
        // 4.5 m/s aerodynamic cloak trail.
        binding.evaluate_from_rest(rest, anim, clip_t, false, &mut pose);
        let root_xy = rig.rootdummy.map_or(Vec3::ZERO, |rd| {
            let d = pose.local[rd].0 - rest.local[rd].0;
            Vec3::new(d.x, d.y, 0.0)
        });
        let world_pos = if kind.is_grounded_loop() { Vec3::ZERO } else { root_xy };

        binding.evaluate_from_rest(rest, anim, clip_t, true, &mut pose);
        cloth_sim.step(body, &mut pose, world_pos, 0.0, 0.0, dt, false);

        if step < warmup_steps {
            continue;
        }

        // Compute live world-space leg capsules matching RobeClothSim standing radii.
        let world = pose.world(body);
        let wp = |idx: usize| world_pos + mat_pos(&world[idx]);
        let mut leg_caps: Vec<(Vec3, Vec3, f32)> = Vec::with_capacity(6);
        if let (Some(a), Some(b)) = (rig.lthigh, rig.lshin) {
            leg_caps.push((wp(a), wp(b), 0.076));
        }
        if let (Some(a), Some(b)) = (rig.rthigh, rig.rshin) {
            leg_caps.push((wp(a), wp(b), 0.076));
        }
        if let (Some(a), Some(b)) = (rig.lshin, rig.lfoot) {
            leg_caps.push((wp(a), wp(b), 0.078));
        }
        if let (Some(a), Some(b)) = (rig.rshin, rig.rfoot) {
            leg_caps.push((wp(a), wp(b), 0.078));
        }
        if let (Some(a), Some(b)) = (rig.lfoot, rig.lfoot_t) {
            leg_caps.push((wp(a), wp(b), 0.072));
        }
        if let (Some(a), Some(b)) = (rig.rfoot, rig.rfoot_t) {
            leg_caps.push((wp(a), wp(b), 0.072));
        }

        // Live torso forward vector in XY to measure true backward shelf angle.
        let torso_fwd = rig
            .torso
            .or(rig.pelvis)
            .map(|idx| (mat_rot(&world[idx]) * Vec3::Y).truncate().normalize_or_zero())
            .filter(|v| v.length_squared() > 1e-4)
            .unwrap_or(glam::Vec2::Y);

        for (ckind, label) in rear_chains {
            if let Some(pts) = cloth_sim.chain_particles(ckind)
                && pts.len() >= 2
            {
                let seg = (pts[1] - pts[0]).normalize_or_zero();
                if seg.length_squared() > 1e-4 {
                    // Backward component along `-torso_fwd` relative to straight-down `-Z`.
                    let back_comp = seg.truncate().dot(-torso_fwd).max(0.0);
                    let down_comp = (-seg.z).max(1e-4);
                    let shelf_deg = back_comp.atan2(down_comp).to_degrees();
                    if shelf_deg > max_rear_shelf_deg {
                        max_rear_shelf_deg = shelf_deg;
                        max_rear_shelf_chain = label.to_string();
                    }
                }
            }
        }

        for ckind in all_skirts {
            let cname = match ckind {
                ClothChainKind::FrontApron => "fRobe",
                ClothChainKind::BackCenter => "mRobe",
                ClothChainKind::LeftSkirt => "lRobe",
                ClothChainKind::RightSkirt => "rRobe",
                _ => "skirt",
            };
            if let Some(pts) = cloth_sim.chain_particles(ckind)
                && pts.len() >= 2
            {
                let anchor = pts[0];
                let hem = *pts.last().unwrap();
                let swing_xy = (hem - anchor).truncate().length();
                max_hem_swing_m = max_hem_swing_m.max(swing_xy);

                for seg_i in 0..(pts.len() - 1) {
                    let pa = pts[seg_i];
                    let pb = pts[seg_i + 1];
                    for t_probe in [0.45_f32, 0.72_f32, 1.0_f32] {
                        let q = pa.lerp(pb, t_probe);
                        for &(ca, cb, r) in &leg_caps {
                            let d = point_to_segment_dist(q, ca, cb) - r;
                            if d < min_leg_clearance_m {
                                min_leg_clearance_m = d;
                                min_leg_clearance_chain = format!("{cname}{}", seg_i + 1);
                                min_leg_clearance_time_s = clip_t;
                            }
                        }
                    }
                }
            }
        }

        for ckind in all_kinds {
            if let Some(pts) = cloth_sim.chain_particles(ckind) {
                for &p in pts {
                    min_floor_clearance_m = min_floor_clearance_m.min(p.z);
                }
            }
        }
    }

    if !min_leg_clearance_m.is_finite() {
        min_leg_clearance_m = 0.0;
    }
    if !min_floor_clearance_m.is_finite() {
        min_floor_clearance_m = 0.0;
    }

    let shelf_flagged = (kind.is_grounded_loop() || kind == ClipKind::HitReact) && max_rear_shelf_deg >= 16.0;
    let leg_clip_flagged = min_leg_clearance_m < -0.015;
    let floor_clip_flagged = min_floor_clearance_m < 0.015;

    ClothReport {
        active_chains,
        max_rear_shelf_deg,
        max_rear_shelf_chain,
        max_hem_swing_m,
        min_leg_clearance_m,
        min_leg_clearance_chain,
        min_leg_clearance_time_s,
        min_floor_clearance_m,
        shelf_flagged,
        leg_clip_flagged,
        floor_clip_flagged,
    }
}

#[allow(clippy::too_many_arguments)]
fn analyze_fluidity_and_gait(
    clip_name: &str,
    kind: ClipKind,
    length_s: f32,
    dt: f32,
    times: &[f32],
    joint_tracks: &[(&str, &[Quat])],
    pelvis_pos: &[Vec3],
    pelvis_rot: &[Quat],
    chest_rot: &[Quat],
    lhand_pos: &[Vec3],
    rhand_pos: &[Vec3],
    lfoot_pos: &[Vec3],
    rfoot_pos: &[Vec3],
    lfoot_spd: &[f32],
    rfoot_spd: &[f32],
    biomech: &BiomechReport,
    kinetic: &KineticReport,
    continuity: &ContinuityReport,
) -> FluidityGaitReport {
    let stride = ((1.0 / (dt * FPS_30)).round() as usize).max(1);
    let dt_k = dt * (stride as f32);

    // 1. Full-body 11-joint angular jerk audit at native 30fps stride.
    let mut worst_joint_name = String::from("-");
    let mut worst_joint_jerk_dps3 = 0.0_f32;
    let mut worst_joint_time_s = 0.0_f32;
    for &(jname, rots) in joint_tracks {
        let omega = angular_speed_curve(rots, dt);
        let n = omega.len();
        let mut acc = vec![0.0_f32; n];
        for i in stride..n.saturating_sub(stride) {
            acc[i] = (omega[i + stride] - omega[i - stride]) / (2.0 * dt_k);
        }
        for i in (2 * stride)..n.saturating_sub(2 * stride) {
            let j = ((acc[i + stride] - acc[i - stride]) / (2.0 * dt_k)).abs();
            if j > worst_joint_jerk_dps3 {
                worst_joint_jerk_dps3 = j;
                worst_joint_name = jname.to_string();
                worst_joint_time_s = times.get(i).copied().unwrap_or(0.0);
            }
        }
    }

    let quat_yaw_deg = |q: Quat| -> f32 {
        let f = q * Vec3::Y;
        f.x.atan2(f.y).to_degrees()
    };
    let pelvis_yaws: Vec<f32> = pelvis_rot.iter().map(|&q| quat_yaw_deg(q)).collect();
    let chest_yaws: Vec<f32> = chest_rot.iter().map(|&q| quat_yaw_deg(q)).collect();
    let (pelvis_yaw_range_deg, _) = angle_range_and_std_deg(&pelvis_yaws);
    let (torso_yaw_range_deg, _) = angle_range_and_std_deg(&chest_yaws);

    let l_elbow_range_deg = (biomech.l_elbow_max_deg - biomech.l_elbow_min_deg).max(0.0);
    let r_elbow_range_deg = (biomech.r_elbow_max_deg - biomech.r_elbow_min_deg).max(0.0);

    // 2. Locomotion-specific gait fluidity checks (stride, foot stalls, arm swing, spine twist).
    let lower = clip_name.to_ascii_lowercase();
    let is_run = kind == ClipKind::Locomotion && lower.contains("run");
    let mut stride_length_m = None;
    let mut implied_speed_mps = None;
    let mut foot_air_stall_frames = 0usize;
    let mut l_arm_swing_m = None;
    let mut r_arm_swing_m = None;
    let mut short_stride_skate = false;
    let mut foot_air_stall = false;
    let mut frozen_run_arm = false;
    let mut stiff_run_torso = false;

    if kind == ClipKind::Locomotion && pelvis_pos.len() >= 4 {
        let rel_span_y = |pts: &[Vec3]| -> f32 {
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for (p, pel) in pts.iter().zip(pelvis_pos) {
                let ry = p.y - pel.y;
                min_y = min_y.min(ry);
                max_y = max_y.max(ry);
            }
            if min_y.is_finite() && max_y.is_finite() { (max_y - min_y).max(0.0) } else { 0.0 }
        };
        let lf_span = rel_span_y(lfoot_pos);
        let rf_span = rel_span_y(rfoot_pos);
        let full_stride = lf_span + rf_span;
        let speed_est = if length_s > 1e-4 { full_stride / length_s } else { 0.0 };
        stride_length_m = Some(full_stride);
        implied_speed_mps = Some(speed_est);

        let la_span = rel_span_y(lhand_pos);
        let ra_span = rel_span_y(rhand_pos);
        l_arm_swing_m = Some(la_span);
        r_arm_swing_m = Some(ra_span);

        // Count frames where an airborne foot (> 4cm above its lowest Z) stalls < 0.55 m/s!
        let min_lz = lfoot_pos.iter().map(|p| p.z).fold(f32::INFINITY, f32::min);
        let min_rz = rfoot_pos.iter().map(|p| p.z).fold(f32::INFINITY, f32::min);
        for i in 0..lfoot_pos.len() {
            if lfoot_pos[i].z > min_lz + 0.04 && lfoot_spd[i] < 0.55 {
                foot_air_stall_frames += 1;
            }
            if rfoot_pos[i].z > min_rz + 0.04 && rfoot_spd[i] < 0.55 {
                foot_air_stall_frames += 1;
            }
        }

        if is_run {
            short_stride_skate = speed_est < 2.85;
            foot_air_stall = foot_air_stall_frames >= 3;
            frozen_run_arm = la_span < 0.34 || ra_span < 0.14 || l_elbow_range_deg < 12.0;
            stiff_run_torso = pelvis_yaw_range_deg < 6.0 || torso_yaw_range_deg < 5.0;
        }
    }

    let snap_thresh = match kind {
        ClipKind::Locomotion => 150_000.0,
        ClipKind::Stance => 60_000.0,
        _ => 380_000.0,
    };
    let robotic_joint_snap = worst_joint_jerk_dps3 > snap_thresh;

    // 3. Composite 0..=100 Fluidity Score (penalizes every choppiness / mannequin / gait defect).
    let mut score: i32 = 100;
    if kinetic.simultaneous_mannequin {
        score -= 18;
    }
    if kinetic.rigid_broomstick {
        score -= 14;
    }
    if continuity.mid_swing_stall_count >= 3 {
        score -= 22;
    } else if continuity.mid_swing_stall_count > 0 {
        score -= 8;
    }
    if continuity.brick_wall_jerk_spike {
        score -= 18;
    }
    if short_stride_skate {
        score -= 18;
    }
    if foot_air_stall {
        score -= 18;
    }
    if frozen_run_arm {
        score -= 20;
    }
    if stiff_run_torso {
        score -= 12;
    }
    if robotic_joint_snap {
        score -= 15;
    }
    if biomech.impossible_elbow_frames > 0 {
        score -= 25;
    }

    FluidityGaitReport {
        fluidity_score: score.clamp(0, 100) as u8,
        worst_joint_name,
        worst_joint_jerk_dps3,
        worst_joint_time_s,
        stride_length_m,
        implied_speed_mps,
        foot_air_stall_frames,
        l_arm_swing_m,
        r_arm_swing_m,
        l_elbow_range_deg,
        r_elbow_range_deg,
        pelvis_yaw_range_deg,
        torso_yaw_range_deg,
        short_stride_skate,
        foot_air_stall,
        frozen_run_arm,
        stiff_run_torso,
        robotic_joint_snap,
    }
}

fn compute_verdict(
    clip_name: &str,
    kind: ClipKind,
    timing: &TimingReport,
    kinetic: &KineticReport,
    continuity: &ContinuityReport,
    biomech: &BiomechReport,
    cloth: &ClothReport,
    fluidity: &FluidityGaitReport,
) -> (Vec<String>, Vec<String>, Vec<String>, Verdict) {
    let mut flags = Vec::new();
    let mut rework = Vec::new();
    let mut polish = Vec::new();
    let is_parry = clip_name.to_ascii_lowercase().contains("parry");

    // Event contract checks.
    if !timing.unknown_events.is_empty() {
        flags.push("BAD_EVENT_TOKEN".into());
        polish.push(format!("unrecognized/invalid event token(s): {}", timing.unknown_events.join(", ")));
    }
    if kind.is_attack() && !is_parry && timing.hit_on_times.is_empty() && timing.hit_times.is_empty() {
        flags.push("NO_HIT_EVENT".into());
        rework.push("missing hit / hit_on event contract on attack clip".into());
    } else if kind.is_attack() && !is_parry && (timing.hit_on_times.is_empty() || timing.hit_off_times.is_empty()) {
        flags.push("NO_HIT_WINDOW".into());
        polish.push("missing hit_on/hit_off active sweep markers".into());
    }
    if kind.is_attack() && timing.cc_combo_s.is_none() && timing.cc_dodge_s.is_none() {
        flags.push("NO_CANCEL_EVENT".into());
        polish.push("missing cc:combo / cc:dodge cancel marker".into());
    }
    if kind == ClipKind::Evade && timing.evade_windows.is_empty() {
        flags.push("NO_EVADE_WINDOW".into());
        rework.push("missing evade_on / evade_off i-frame window".into());
    }

    // Loop seam checks.
    if let (Some(pm), Some(rd)) = (timing.loop_seam_pos_mm, timing.loop_seam_rot_deg)
        && (pm > 2.0 || rd > 0.5)
    {
        flags.push("LOOP_SEAM".into());
        if pm > 8.0 || rd > 3.0 {
            rework.push(format!("loop seam pop ({pm:.1} mm / {rd:.2} deg)"));
        } else {
            polish.push(format!("loop seam drift ({pm:.1} mm / {rd:.2} deg)"));
        }
    }

    // Kinetic chain & wrist-whip checks.
    if kinetic.simultaneous_mannequin && !is_parry {
        flags.push("SIMULTANEOUS / MANNEQUIN".into());
        polish.push(format!(
            "SIMULTANEOUS / MANNEQUIN: pelvis->hand lag {:.2}f @30fps (pelvis peak {:.3}s, hand {:.3}s)",
            kinetic.pelvis_to_hand_lag_f30, kinetic.peak_pelvis_time_s, kinetic.peak_hand_time_s
        ));
    }
    if kinetic.rigid_broomstick && !is_parry {
        flags.push("RIGID BROOMSTICK".into());
        polish.push(format!(
            "RIGID BROOMSTICK: hand->tip lag {:.2}f @30fps, wrist roll range {:.1} deg (std {:.1} deg)",
            kinetic.hand_to_tip_lag_f30, kinetic.wrist_roll_range_deg, kinetic.wrist_roll_std_deg
        ));
    }

    // Velocity continuity & anti-stiff checks.
    // A sustained stall (>= 3 frames @60Hz = 50ms) inside hit_on..hit_off is a hard REWORK waypoint stop;
    // a 1-2 frame zero-crossing (common at apex turnaround on straight punches/thrusts) is MINOR POLISH.
    if continuity.mid_swing_stall_count >= 3 {
        flags.push("MID-SWING STALL".into());
        let ts = continuity.first_stall_time_s.unwrap_or(0.0);
        rework.push(format!(
            "mid-swing waypoint stall: {} frames @60Hz < 0.35 m/s (first at {:.3}s, min {:.2} m/s)",
            continuity.mid_swing_stall_count, ts, continuity.strike_min_speed_mps
        ));
    } else if continuity.mid_swing_stall_count > 0 {
        flags.push("APEX_PAUSE".into());
        let ts = continuity.first_stall_time_s.unwrap_or(0.0);
        polish.push(format!(
            "brief strike-window speed dip: {} frame(s) @60Hz < 0.35 m/s (at {:.3}s, min {:.2} m/s)",
            continuity.mid_swing_stall_count, ts, continuity.strike_min_speed_mps
        ));
    }
    if continuity.brick_wall_jerk_spike && !is_parry {
        flags.push("JERK_SPIKE".into());
        polish.push(format!(
            "brick-wall jerk/decel spike (30fps peak {:.0} m/s^3, max 1f drop {:.0}%)",
            continuity.strike_peak_jerk_mps3,
            continuity.max_single_frame_drop_ratio * 100.0
        ));
    }

    // Biomechanical joint-limit & floor gates.
    if biomech.impossible_elbow_frames > 0 {
        flags.push("IMPOSSIBLE_ELBOW_POLE".into());
        rework.push(format!(
            "impossible elbow pole ({} frames; {})",
            biomech.impossible_elbow_frames,
            biomech.impossible_elbow_detail.as_deref().unwrap_or("pole inverted")
        ));
    }

    let min_elb = biomech.r_elbow_min_deg.min(biomech.l_elbow_min_deg);
    let max_elb = biomech.r_elbow_max_deg.max(biomech.l_elbow_max_deg);
    if min_elb < 12.0 || max_elb > 175.0 {
        flags.push("ELBOW_LIMIT".into());
        rework.push(format!(
            "elbow outside hard gate [12..175] deg (R {:.1}..{:.1}, L {:.1}..{:.1})",
            biomech.r_elbow_min_deg, biomech.r_elbow_max_deg, biomech.l_elbow_min_deg, biomech.l_elbow_max_deg
        ));
    } else if min_elb < 15.0 || max_elb > 168.0 {
        flags.push("ELBOW_SOFT_LOCK".into());
        polish.push(format!(
            "elbow outside [15..168] deg (R {:.1}..{:.1}, L {:.1}..{:.1})",
            biomech.r_elbow_min_deg, biomech.r_elbow_max_deg, biomech.l_elbow_min_deg, biomech.l_elbow_max_deg
        ));
    }

    let max_wrist = biomech.r_wrist_max_bend_deg.max(biomech.l_wrist_max_bend_deg);
    if max_wrist > 48.0 {
        flags.push("WRIST_BREAK".into());
        rework.push(format!(
            "wrist bend {:.1} deg > 48 deg (R {:.1}, L {:.1})",
            max_wrist, biomech.r_wrist_max_bend_deg, biomech.l_wrist_max_bend_deg
        ));
    } else if max_wrist > 36.0 {
        flags.push("WRIST_LIMIT".into());
        polish.push(format!(
            "wrist bend {:.1} deg > 36 deg (R {:.1}, L {:.1})",
            max_wrist, biomech.r_wrist_max_bend_deg, biomech.l_wrist_max_bend_deg
        ));
    }

    let min_knee = biomech.l_knee_min_deg.min(biomech.r_knee_min_deg);
    let max_knee = biomech.l_knee_max_deg.max(biomech.r_knee_max_deg);
    if min_knee < -5.0 {
        flags.push("KNEE_HYPEREXT".into());
        rework.push(format!(
            "knee backward hyperextension {:.1} deg (L min {:.1}, R min {:.1})",
            min_knee, biomech.l_knee_min_deg, biomech.r_knee_min_deg
        ));
    } else if min_knee < 0.0 || max_knee > 155.0 {
        flags.push("KNEE_LIMIT".into());
        polish.push(format!(
            "knee outside [0..155] deg (L {:.1}..{:.1}, R {:.1}..{:.1})",
            biomech.l_knee_min_deg, biomech.l_knee_max_deg, biomech.r_knee_min_deg, biomech.r_knee_max_deg
        ));
    }

    if kind == ClipKind::Locomotion {
        let is_run = clip_name.to_ascii_lowercase().contains("run");
        if is_run {
            // Real human 3.5+ m/s running has 3.8..12.1 cm vertical COM bounce (P50 = 7.6 cm);
            // capping runs at 2 cm forces a stiff groucho-walk shuffle!
            if biomech.root_z_bounce_cm > 12.5 {
                flags.push("RUN_BOUNCE".into());
                polish.push(format!("run rootdummy.z bounce {:.2} cm > 12.5 cm cap", biomech.root_z_bounce_cm));
            }
        } else if biomech.root_z_bounce_cm > 5.5 {
            flags.push("RUN_BOUNCE".into());
            polish.push(format!("walk rootdummy.z bounce {:.2} cm > 5.5 cm cap", biomech.root_z_bounce_cm));
        }
    } else if kind == ClipKind::Stance && biomech.root_z_bounce_cm > 0.8 {
        flags.push("STANCE_BOUNCE".into());
        polish.push(format!("stance rootdummy.z bounce {:.2} cm > 0.8 cm cap", biomech.root_z_bounce_cm));
    }

    if biomech.max_stretch_mm > 5.0 {
        flags.push("BONE_STRETCH".into());
        rework.push(format!("bone stretch {:.2} mm on {}", biomech.max_stretch_mm, biomech.max_stretch_bone));
    } else if biomech.max_stretch_mm > 1.0 {
        flags.push("BONE_STRETCH_MINOR".into());
        polish.push(format!("bone stretch {:.2} mm on {}", biomech.max_stretch_mm, biomech.max_stretch_bone));
    }

    if biomech.min_foot_sole_z_m < -0.020 {
        flags.push("FLOOR_CLIP".into());
        rework.push(format!(
            "foot floor clip sole Z = {:.3} m (bone Z = {:.3} m)",
            biomech.min_foot_sole_z_m, biomech.min_foot_bone_z_m
        ));
    } else if biomech.min_foot_sole_z_m < -0.005 {
        flags.push("FLOOR_GRAZE".into());
        polish.push(format!(
            "foot below -5 mm gate: sole Z = {:.3} m (bone Z = {:.3} m)",
            biomech.min_foot_sole_z_m, biomech.min_foot_bone_z_m
        ));
    }

    // Live cloth audit checks.
    if cloth.shelf_flagged {
        flags.push("CLOTH_BACK_SHELF".into());
        if cloth.max_rear_shelf_deg >= 20.0 {
            rework.push(format!(
                "grounded cloth hip shelf {:.1} deg >= 20 deg on {}",
                cloth.max_rear_shelf_deg, cloth.max_rear_shelf_chain
            ));
        } else {
            polish.push(format!(
                "grounded cloth hip shelf {:.1} deg >= 16 deg on {}",
                cloth.max_rear_shelf_deg, cloth.max_rear_shelf_chain
            ));
        }
    }
    if cloth.leg_clip_flagged {
        flags.push("CLOTH_LEG_CLIP".into());
        polish.push(format!(
            "live cloth min leg-capsule clearance {:.3} m ({} @ t={:.2}s)",
            cloth.min_leg_clearance_m, cloth.min_leg_clearance_chain, cloth.min_leg_clearance_time_s
        ));
    }
    if cloth.floor_clip_flagged {
        flags.push("CLOTH_FLOOR_CLIP".into());
        if cloth.min_floor_clearance_m < 0.0 {
            rework.push(format!("live cloth penetrated floor Z = {:.3} m", cloth.min_floor_clearance_m));
        } else {
            polish.push(format!("live cloth low floor clearance {:.3} m", cloth.min_floor_clearance_m));
        }
    }

    // V2 Locomotion Gait & Full-Body Smoothness gates.
    if fluidity.short_stride_skate {
        flags.push("SHORT_STRIDE_SKATE".into());
        polish.push(format!(
            "short run stride {:.2} m -> implied {:.2} m/s (< 2.85 m/s forces fast-forward leg buzz at 5.4 m/s!)",
            fluidity.stride_length_m.unwrap_or(0.0),
            fluidity.implied_speed_mps.unwrap_or(0.0)
        ));
    }
    if fluidity.foot_air_stall {
        flags.push("FOOT_AIR_STALL".into());
        polish.push(format!(
            "choppy locomotion: {} airborne foot sample(s) stalled < 0.55 m/s mid-stride",
            fluidity.foot_air_stall_frames
        ));
    }
    if fluidity.frozen_run_arm {
        flags.push("FROZEN_RUN_ARM".into());
        polish.push(format!(
            "robotic stiff run arm carry (L swing {:.2} m, R swing {:.2} m, L elbow range {:.1} deg)",
            fluidity.l_arm_swing_m.unwrap_or(0.0),
            fluidity.r_arm_swing_m.unwrap_or(0.0),
            fluidity.l_elbow_range_deg
        ));
    }
    if fluidity.stiff_run_torso {
        flags.push("STIFF_RUN_TORSO".into());
        polish.push(format!(
            "stiff run spine counter-twist (pelvis yaw range {:.1} deg, torso {:.1} deg)",
            fluidity.pelvis_yaw_range_deg, fluidity.torso_yaw_range_deg
        ));
    }
    if fluidity.robotic_joint_snap && !is_parry {
        flags.push("ROBOTIC_JOINT_SNAP".into());
        polish.push(format!(
            "full-body angular jerk snap on {} ({:.0} deg/s^3 @ {:.3}s)",
            fluidity.worst_joint_name, fluidity.worst_joint_jerk_dps3, fluidity.worst_joint_time_s
        ));
    }

    let verdict = if !rework.is_empty() {
        Verdict::Rework
    } else if !polish.is_empty() {
        Verdict::MinorPolish
    } else {
        Verdict::Ship
    };
    (flags, rework, polish, verdict)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_chain(
    label: &str,
    clips: &[String],
    anim_by_name: &HashMap<String, &Animation>,
    body: &Model,
    rest: &AnimPose,
    rig: &RigNodes,
    anim_scale: f32,
    fps: f32,
) -> Option<ChainReport> {
    let resolved: Vec<&Animation> = clips
        .iter()
        .filter_map(|c| anim_by_name.get(&c.to_ascii_lowercase()).copied())
        .collect();
    if resolved.len() < 2 {
        return None;
    }

    let dt = 1.0 / fps;
    let mut pose_a0 = rest.clone();
    let mut pose_a1 = rest.clone();
    let mut pose_b0 = rest.clone();
    let mut pose_b1 = rest.clone();
    let mut seams = Vec::with_capacity(resolved.len() - 1);

    for pair in resolved.windows(2) {
        let anim_a = pair[0];
        let anim_b = pair[1];
        let meta_a = ClipMeta::from_animation(anim_a);
        let handoff_s = meta_a
            .cancel_windows
            .iter()
            .find(|c| c.kind == CancelKind::Combo)
            .map(|c| c.start_s)
            .or_else(|| meta_a.hit_windows.last().map(|w| (w.end_s + 0.04).min(anim_a.length)))
            .unwrap_or(anim_a.length * 0.60)
            .clamp(0.0, anim_a.length);

        let bind_a = ClipBinding::compile(body, anim_a, anim_scale);
        let bind_b = ClipBinding::compile(body, anim_b, anim_scale);

        let t_prev = (handoff_s - dt).max(0.0);
        let t_b1 = dt.min(anim_b.length);

        bind_a.evaluate_from_rest(rest, anim_a, t_prev, true, &mut pose_a0);
        bind_a.evaluate_from_rest(rest, anim_a, handoff_s, true, &mut pose_a1);
        bind_b.evaluate_from_rest(rest, anim_b, 0.0, true, &mut pose_b0);
        bind_b.evaluate_from_rest(rest, anim_b, t_b1, true, &mut pose_b1);

        let wa0 = pose_a0.world(body);
        let wa1 = pose_a1.world(body);
        let wb0 = pose_b0.world(body);
        let wb1 = pose_b1.world(body);

        let is_unarmed = classify_clip(&anim_a.name, &meta_a) == ClipKind::UnarmedAttack;
        let hand_jump_cm = if is_unarmed {
            let dr = rig
                .rhand_g
                .map_or(0.0, |i| mat_pos(&wa1[i]).distance(mat_pos(&wb0[i])) * 100.0);
            let dl = rig
                .lhand_g
                .map_or(0.0, |i| mat_pos(&wa1[i]).distance(mat_pos(&wb0[i])) * 100.0);
            dr.max(dl)
        } else {
            rig.rhand_g
                .map_or(0.0, |i| mat_pos(&wa1[i]).distance(mat_pos(&wb0[i])) * 100.0)
        };

        let (_, blade_a) = sample_blade_hilt_and_axis(&wa1, rig);
        let (_, blade_b) = sample_blade_hilt_and_axis(&wb0, rig);
        let blade_dot = blade_a.dot(blade_b).clamp(-1.0, 1.0);
        let blade_angle_deg = blade_dot.acos().to_degrees();

        let root_z_delta_cm = rig
            .rootdummy
            .map_or(0.0, |i| (mat_pos(&wb0[i]).z - mat_pos(&wa1[i]).z).abs() * 100.0);

        let v_out = rig
            .rhand_g
            .map_or(Vec3::ZERO, |i| (mat_pos(&wa1[i]) - mat_pos(&wa0[i])) / (handoff_s - t_prev).max(1e-4));
        let v_in = rig
            .rhand_g
            .map_or(Vec3::ZERO, |i| (mat_pos(&wb1[i]) - mat_pos(&wb0[i])) / t_b1.max(1e-4));
        let vel_dot = if v_out.length() > 0.15 && v_in.length() > 0.15 {
            v_out.normalize().dot(v_in.normalize()).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        // Flag REWIND-TO-GUARD HITCH when hand teleports back toward neutral or blade sharply reverses.
        let rewind_hitch = if is_unarmed {
            hand_jump_cm > 36.0 || (vel_dot < -0.50 && hand_jump_cm > 22.0)
        } else {
            hand_jump_cm > 32.0
                || (blade_angle_deg > 75.0 && hand_jump_cm > 20.0)
                || (vel_dot < -0.35 && hand_jump_cm > 18.0)
        };

        let status = if rewind_hitch {
            "REWIND-TO-GUARD HITCH"
        } else if hand_jump_cm > 20.0 || (!is_unarmed && blade_angle_deg > 55.0) || root_z_delta_cm > 6.0 {
            "MODERATE SEAM"
        } else {
            "FIGURE-8 FLOW"
        };

        seams.push(SeamReport {
            from_clip: anim_a.name.clone(),
            to_clip: anim_b.name.clone(),
            handoff_s,
            hand_jump_cm,
            blade_dot,
            blade_angle_deg,
            root_z_delta_cm,
            vel_dot,
            rewind_hitch,
            status,
        });
    }

    Some(ChainReport {
        label: label.to_string(),
        clips: resolved.iter().map(|a| a.name.clone()).collect(),
        seams,
    })
}

// ============================================================================
// Geometry & Kinematics Helpers
// ============================================================================

#[inline]
fn mat_pos(m: &Mat4) -> Vec3 {
    m.w_axis.truncate()
}

#[inline]
fn mat_rot(m: &Mat4) -> Quat {
    let x = m.x_axis.truncate().normalize_or_zero();
    let y = m.y_axis.truncate().normalize_or_zero();
    let z = m.z_axis.truncate().normalize_or_zero();
    if x.length_squared() < 1e-6 || y.length_squared() < 1e-6 || z.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize()
}

fn sample_blade_hilt_and_axis(world: &[Mat4], rig: &RigNodes) -> (Vec3, Vec3) {
    if let Some(rh) = rig.rhand {
        let pos = mat_pos(&world[rh]);
        let axis = (mat_rot(&world[rh]) * Vec3::Z).normalize_or_zero();
        if axis.length_squared() > 1e-4 {
            return (pos, axis);
        }
    }
    if let Some(rhg) = rig.rhand_g {
        let pos = mat_pos(&world[rhg]);
        let axis = (mat_rot(&world[rhg]) * Vec3::Y).normalize_or_zero();
        if axis.length_squared() > 1e-4 {
            return (pos, axis);
        }
    }
    (Vec3::ZERO, Vec3::Z)
}

/// Measures wrist/forearm axial roll angle (degrees) in the arm plane: tracks how much the blade
/// normal twists around the forearm axis (captures both forearm pronation/supination & finger-spin
/// weapon flourishes while staying invariant to global character facing!).
fn sample_right_forearm_blade_roll_deg(world: &[Mat4], rig: &RigNodes) -> f32 {
    let (Some(sh), Some(el), Some(wr)) = (rig.rbicep, rig.rforearm, rig.rhand_g) else {
        return 0.0;
    };
    let p_sh = mat_pos(&world[sh]);
    let p_el = mat_pos(&world[el]);
    let p_wr = mat_pos(&world[wr]);
    let fore_dir = (p_wr - p_el).normalize_or_zero();
    if fore_dir.length_squared() < 1e-4 {
        return 0.0;
    }
    // Reference axis perpendicular to forearm derived from upper-arm hinge plane (fallback chest up).
    let upper_dir = (p_el - p_sh).normalize_or_zero();
    let mut ref_n = upper_dir - fore_dir * upper_dir.dot(fore_dir);
    if ref_n.length_squared() < 1e-4 {
        ref_n = Vec3::Z - fore_dir * fore_dir.z;
    }
    if ref_n.length_squared() < 1e-4 {
        ref_n = Vec3::Y - fore_dir * fore_dir.y;
    }
    ref_n = ref_n.normalize();
    let ref_b = fore_dir.cross(ref_n).normalize();

    let (_, blade_axis) = sample_blade_hilt_and_axis(world, rig);
    let b_perp = blade_axis - fore_dir * blade_axis.dot(fore_dir);
    if b_perp.length_squared() < 1e-4 {
        return 0.0;
    }
    let b_u = b_perp.normalize();
    b_u.dot(ref_b).atan2(b_u.dot(ref_n)).to_degrees()
}

/// Returns `(range_deg, std_deg)` over an unwrapped cyclic angle sequence in degrees.
fn angle_range_and_std_deg(angles_deg: &[f32]) -> (f32, f32) {
    if angles_deg.len() < 2 {
        return (0.0, 0.0);
    }
    let mut unwrapped = Vec::with_capacity(angles_deg.len());
    unwrapped.push(angles_deg[0]);
    for i in 1..angles_deg.len() {
        let mut d = angles_deg[i] - angles_deg[i - 1];
        while d > 180.0 {
            d -= 360.0;
        }
        while d < -180.0 {
            d += 360.0;
        }
        unwrapped.push(unwrapped[i - 1] + d);
    }
    let min_v = unwrapped.iter().copied().fold(f32::INFINITY, f32::min);
    let max_v = unwrapped.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mean = unwrapped.iter().sum::<f32>() / (unwrapped.len() as f32);
    let var = unwrapped.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / (unwrapped.len() as f32);
    (max_v - min_v, var.sqrt())
}

fn linear_velocity_curve(pts: &[Vec3], dt: f32) -> Vec<Vec3> {
    let n = pts.len();
    let mut out = vec![Vec3::ZERO; n];
    if n < 2 {
        return out;
    }
    out[0] = (pts[1] - pts[0]) / dt;
    out[n - 1] = (pts[n - 1] - pts[n - 2]) / dt;
    for i in 1..(n - 1) {
        out[i] = (pts[i + 1] - pts[i - 1]) / (2.0 * dt);
    }
    out
}

fn linear_speed_curve(pts: &[Vec3], dt: f32) -> Vec<f32> {
    linear_velocity_curve(pts, dt).into_iter().map(|v| v.length()).collect()
}

fn angular_speed_curve(rots: &[Quat], dt: f32) -> Vec<f32> {
    let n = rots.len();
    let mut out = vec![0.0_f32; n];
    if n < 2 {
        return out;
    }
    let q_angle_deg = |a: Quat, b: Quat| -> f32 {
        let d = a.dot(b).abs().clamp(0.0, 1.0);
        2.0 * d.acos().to_degrees()
    };
    out[0] = q_angle_deg(rots[0], rots[1]) / dt;
    out[n - 1] = q_angle_deg(rots[n - 2], rots[n - 1]) / dt;
    for i in 1..(n - 1) {
        out[i] = q_angle_deg(rots[i - 1], rots[i + 1]) / (2.0 * dt);
    }
    out
}

fn axis_angular_speed_curve(axes: &[Vec3], dt: f32) -> Vec<f32> {
    let n = axes.len();
    let mut out = vec![0.0_f32; n];
    if n < 2 {
        return out;
    }
    let ang = |a: Vec3, b: Vec3| -> f32 { a.dot(b).clamp(-1.0, 1.0).acos().to_degrees() };
    out[0] = ang(axes[0], axes[1]) / dt;
    out[n - 1] = ang(axes[n - 2], axes[n - 1]) / dt;
    for i in 1..(n - 1) {
        out[i] = ang(axes[i - 1], axes[i + 1]) / (2.0 * dt);
    }
    out
}

fn smooth3(vals: &[f32]) -> Vec<f32> {
    let n = vals.len();
    if n < 3 {
        return vals.to_vec();
    }
    let mut out = vals.to_vec();
    for i in 1..(n - 1) {
        out[i] = 0.25 * vals[i - 1] + 0.50 * vals[i] + 0.25 * vals[i + 1];
    }
    out
}

fn peak_in_window(vals: &[f32], times: &[f32], t_start: f32, t_end: f32) -> (f32, f32) {
    let mut best_t = times.first().copied().unwrap_or(0.0);
    let mut best_v = -1.0_f32;
    for (&v, &t) in vals.iter().zip(times) {
        if t >= t_start - 1e-4 && t <= t_end + 1e-4 && v > best_v {
            best_v = v;
            best_t = t;
        }
    }
    if best_v < 0.0 {
        for (&v, &t) in vals.iter().zip(times) {
            if v > best_v {
                best_v = v;
                best_t = t;
            }
        }
    }
    (best_t, best_v.max(0.0))
}

/// Interior elbow angle in degrees: `180°` = dead straight, `90°` = right angle, `15°` = deeply folded.
#[inline]
fn elbow_interior_deg(shoulder: Vec3, elbow: Vec3, wrist: Vec3) -> f32 {
    let to_sh = (shoulder - elbow).normalize_or_zero();
    let to_wr = (wrist - elbow).normalize_or_zero();
    if to_sh.length_squared() < 1e-4 || to_wr.length_squared() < 1e-4 {
        return 180.0;
    }
    to_sh.dot(to_wr).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Orthonormal chest basis `(right, fwd, up)` derived directly from shoulder & spine positions.
fn compute_chest_frame(world: &[Mat4], rig: &RigNodes) -> (Vec3, Vec3, Vec3) {
    let right = match (rig.lbicep, rig.rbicep) {
        (Some(l), Some(r)) => (mat_pos(&world[r]) - mat_pos(&world[l])).normalize_or_zero(),
        _ => Vec3::X,
    };
    let up = match (rig.pelvis, rig.torso_upr.or(rig.torso)) {
        (Some(p), Some(u)) => (mat_pos(&world[u]) - mat_pos(&world[p])).normalize_or_zero(),
        _ => Vec3::Z,
    };
    let right = if right.length_squared() > 1e-4 { right } else { Vec3::X };
    let up = if up.length_squared() > 1e-4 { up } else { Vec3::Z };
    let fwd = up.cross(right).normalize_or_zero();
    let fwd = if fwd.length_squared() > 1e-4 { fwd } else { Vec3::Y };
    let up_ortho = right.cross(fwd).normalize_or_zero();
    (right, fwd, if up_ortho.length_squared() > 1e-4 { up_ortho } else { Vec3::Z })
}

/// Posterior-lateral elbow pole sanity checker.
/// Flags impossible forward-elbow rear-hand contortions (e.g. old Ataru bug where hand is behind hip
/// while elbow pole points forward `+Y`) and anatomical backward elbow hinge inversions.
#[allow(clippy::too_many_arguments)]
fn check_elbow_pole_sanity(
    side_label: &str,
    side_sign: f32, // +1.0 for Right, -1.0 for Left
    shoulder: Vec3,
    elbow: Vec3,
    wrist: Vec3,
    bicep_fwd_w: Vec3,
    interior_deg: f32,
    chest: (Vec3, Vec3, Vec3),
    t: f32,
) -> Option<String> {
    if interior_deg > 162.0 {
        return None;
    }
    let (c_right, c_fwd, c_up) = chest;
    let span = wrist - shoulder;
    if span.length() < 0.05 {
        return None;
    }
    let s_dir = span.normalize();
    let e_off = elbow - shoulder;
    let pole = (e_off - s_dir * e_off.dot(s_dir)).normalize_or_zero();
    if pole.length_squared() < 1e-4 {
        return None;
    }

    let pole_fwd = pole.dot(c_fwd);
    let pole_right = pole.dot(c_right) * side_sign; // + = lateral outward, - = medial across chest
    let pole_up = pole.dot(c_up);

    let hand_rel = wrist - shoulder;
    let hand_fwd = hand_rel.dot(c_fwd);
    let hand_up = hand_rel.dot(c_up);
    let hand_lat = hand_rel.dot(c_right) * side_sign;

    // Case 1: Hand behind coronal plane (rear/low) while elbow juts strongly forward (`pole_fwd > 0.62`).
    if hand_fwd < -0.02 && hand_up < 0.12 && pole_fwd > 0.62 {
        return Some(format!(
            "{side_label} arm @ {t:.3}s: rear-hand forward-elbow contortion (hand_fwd={hand_fwd:.2}m, pole_fwd={pole_fwd:+.2}, elb={interior_deg:.0}deg)"
        ));
    }
    // Case 2: Elbow points sharply medial + forward + upward while hand is outside shoulder (dislocated wing).
    if hand_lat > 0.14 && pole_right < -0.58 && pole_fwd > 0.50 && pole_up > 0.15 {
        return Some(format!(
            "{side_label} arm @ {t:.3}s: medial-anterior inverted elbow (pole_lat={pole_right:+.2}, pole_fwd={pole_fwd:+.2}, elb={interior_deg:.0}deg)"
        ));
    }
    // Case 3: Genuine anatomical backward elbow hinge inversion (forearm bends opposite bicep anterior face).
    let upper = (elbow - shoulder).normalize_or_zero();
    let fore = (wrist - elbow).normalize_or_zero();
    let bend_perp = (fore - upper * fore.dot(upper)).normalize_or_zero();
    if interior_deg < 145.0 && bend_perp.length_squared() > 1e-4 && bicep_fwd_w.length_squared() > 1e-4 {
        // In KOTOR II rest pose, elbow bends toward `+bicep_fwd`; strongly negative dot (`< -0.78`)
        // when bicep hasn't rolled indicates backward hinge bend (also cross-checked against chest forward).
        let bicep_bend_dot = bend_perp.dot(bicep_fwd_w.normalize());
        if bicep_bend_dot < -0.82 && hand_fwd < 0.0 && pole_fwd > 0.45 {
            return Some(format!(
                "{side_label} arm @ {t:.3}s: backward elbow hinge (bicep_dot={bicep_bend_dot:+.2}, elb={interior_deg:.0}deg)"
            ));
        }
    }
    None
}

/// Decomposes live wrist delta relative to forearm rest into `(bend_swing_deg, axial_twist_deg)`.
fn wrist_bend_and_twist_deg(q_fore_w: Quat, q_hand_w: Quat, rest_rel: Quat, u_fore: Vec3) -> (f32, f32) {
    let live_rel = (q_fore_w.conjugate() * q_hand_w).normalize();
    let mut dq = (live_rel * rest_rel.conjugate()).normalize();
    if dq.w < 0.0 {
        dq = -dq;
    }
    // Twist-swing decomposition about u_fore: dq = q_twist * q_swing.
    let v = Vec3::new(dq.x, dq.y, dq.z);
    let proj = u_fore * v.dot(u_fore);
    let q_tw_raw = Quat::from_xyzw(proj.x, proj.y, proj.z, dq.w);
    let q_tw = if q_tw_raw.length_squared() > 1e-12 {
        let mut q = q_tw_raw.normalize();
        if q.w < 0.0 {
            q = -q;
        }
        q
    } else {
        Quat::IDENTITY
    };
    let mut q_sw = (q_tw.conjugate() * dq).normalize();
    if q_sw.w < 0.0 {
        q_sw = -q_sw;
    }
    let twist_deg = 2.0 * q_tw.w.clamp(-1.0, 1.0).acos().to_degrees();
    let bend_deg = 2.0 * q_sw.w.clamp(-1.0, 1.0).acos().to_degrees();
    (bend_deg, twist_deg)
}

/// Signed knee flexion angle in degrees: `0°` = straight, `+90°` = normal flexion, `< 0°` = backward hyperextension.
fn signed_knee_flexion_deg(thigh: Vec3, shin: Vec3, foot: Vec3, kneecap_fwd_w: Vec3) -> f32 {
    let t = (shin - thigh).normalize_or_zero();
    let s = (foot - shin).normalize_or_zero();
    if t.length_squared() < 1e-4 || s.length_squared() < 1e-4 {
        return 0.0;
    }
    let flex = t.dot(s).clamp(-1.0, 1.0).acos().to_degrees();
    if flex < 2.0 {
        return flex;
    }
    let bend_dir = (s - t * s.dot(t)).normalize_or_zero();
    let kf = kneecap_fwd_w.normalize_or_zero();
    if bend_dir.length_squared() > 1e-4 && kf.length_squared() > 1e-4 && bend_dir.dot(kf) > 0.35 {
        -flex
    } else {
        flex
    }
}

fn measure_loop_seam(p0: &AnimPose, p1: &AnimPose) -> (f32, f32) {
    let mut max_pos_mm = 0.0_f32;
    let mut max_rot_deg = 0.0_f32;
    for ((pos0, q0), (pos1, q1)) in p0.local.iter().zip(&p1.local) {
        let pm = pos0.distance(*pos1) * 1000.0;
        let rd = 2.0 * q0.dot(*q1).abs().clamp(0.0, 1.0).acos().to_degrees();
        max_pos_mm = max_pos_mm.max(pm);
        max_rot_deg = max_rot_deg.max(rd);
    }
    (max_pos_mm, max_rot_deg)
}

#[inline]
fn point_to_segment_dist(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-8 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

// ============================================================================
// Human-Readable & JSON Reporting
// ============================================================================

fn print_human_report(
    args: &CliArgs,
    body: &Model,
    pack: &Model,
    clips: &[ClipReport],
    chains: &[ChainReport],
    elapsed_s: f32,
) {
    let ship_n = clips.iter().filter(|c| c.verdict == Verdict::Ship).count();
    let polish_n = clips.iter().filter(|c| c.verdict == Verdict::MinorPolish).count();
    let rework_n = clips.iter().filter(|c| c.verdict == Verdict::Rework).count();

    println!("================================================================================================================================");
    println!("  PROJECT REDEMPTION — PROGRAMMATIC ANIMATION MOTION, FEEL & LIVE CLOTH INTERPRETER");
    println!("================================================================================================================================");
    println!(
        "  Body: {} ({} nodes, anim_scale={:.3}) | Pack: {} ({} clips evaluated @ {:.0} Hz in {:.2}s)",
        body.name,
        body.nodes.len(),
        body.animation_scale,
        pack.name,
        clips.len(),
        args.fps,
        elapsed_s
    );
    println!(
        "  Verdicts: SHIP = {}  |  MINOR POLISH = {}  |  REWORK = {}",
        ship_n, polish_n, rework_n
    );
    println!("--------------------------------------------------------------------------------------------------------------------------------");
    println!(
        "{:<22} {:<10} {:>5} {:>15} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>5}  {:<12} FLAGS",
        "CLIP",
        "KIND",
        "LEN",
        "ANT/ACT/FT/REC",
        "P->H",
        "H->T",
        "WROLL",
        "ARC°",
        "WRIST",
        "ELB_M",
        "SHLF°",
        "RZcm",
        "FLUID",
        "VERDICT"
    );
    println!("--------------------------------------------------------------------------------------------------------------------------------");

    for r in clips {
        let phase_str = if r.kind.is_attack() || r.kind == ClipKind::Evade {
            format!(
                "{:>2.0}/{:>2.0}/{:>2.0}/{:>2.0}%",
                r.timing.anticipation_pct, r.timing.active_pct, r.timing.follow_through_pct, r.timing.recovery_pct
            )
        } else if r.kind == ClipKind::HitReact {
            "   hit-react   ".to_string()
        } else {
            "   loop/idle   ".to_string()
        };
        let p2h = if r.kind.is_attack() {
            format!("{:>+5.1}f", r.kinetic.pelvis_to_hand_lag_f30)
        } else {
            "    -".to_string()
        };
        let h2t = if r.kind == ClipKind::LightsaberAttack {
            format!("{:>+5.1}f", r.kinetic.hand_to_tip_lag_f30)
        } else {
            "    -".to_string()
        };
        let wroll = if r.kind == ClipKind::LightsaberAttack {
            format!("{:>5.0}°", r.kinetic.wrist_roll_range_deg)
        } else {
            "    -".to_string()
        };
        let arc = if r.kind == ClipKind::LightsaberAttack {
            format!("{:>5.0}°", r.continuity.swept_blade_arc_deg)
        } else {
            "    -".to_string()
        };
        let max_wrist = r.biomech.r_wrist_max_bend_deg.max(r.biomech.l_wrist_max_bend_deg);
        let max_elb = r.biomech.r_elbow_max_deg.max(r.biomech.l_elbow_max_deg);
        let flag_str = if r.flags.is_empty() {
            "-".to_string()
        } else {
            r.flags.join(", ")
        };

        println!(
            "{:<22} {:<10} {:>4.2}s {:>15} {:>6} {:>6} {:>6} {:>6} {:>5.1}° {:>5.1}° {:>5.1}° {:>5.1} {:>4}  {:<12} {}",
            r.name,
            r.kind.as_str(),
            r.timing.length_s,
            phase_str,
            p2h,
            h2t,
            wroll,
            arc,
            max_wrist,
            max_elb,
            r.cloth.max_rear_shelf_deg,
            r.biomech.root_z_bounce_cm,
            r.fluidity.fluidity_score,
            r.verdict.as_str(),
            flag_str
        );
    }

    // Print detailed diagnostics for REWORK, MINOR POLISH (or all if --verbose).
    println!("\n--------------------------------------------------------------------------------------------------------------------------------");
    println!("  ACTIONABLE FINDINGS BY CLIP");
    println!("--------------------------------------------------------------------------------------------------------------------------------");
    let mut any_detail = false;
    for r in clips {
        if !args.verbose && r.verdict == Verdict::Ship {
            continue;
        }
        any_detail = true;
        println!(
            "  [{}] {} ({}, {:.3}s, FLUID={}/100 | {} peak {:.1} m/s, min {:.2} m/s, jerk {:.0} m/s^3 | worstJoint {} {:.0} deg/s^3 | stretch {:.2}mm {} | soleZ {:.3}m | cloth shelf {:.1}° {}, legClr {:.3}m, flrClr {:.3}m)",
            r.verdict.as_str(),
            r.name,
            r.kind.as_str(),
            r.timing.length_s,
            r.fluidity.fluidity_score,
            r.kinetic.effector_name,
            r.continuity.strike_peak_speed_mps,
            r.continuity.strike_min_speed_mps,
            r.continuity.strike_peak_jerk_mps3,
            r.fluidity.worst_joint_name,
            r.fluidity.worst_joint_jerk_dps3,
            r.biomech.max_stretch_mm,
            r.biomech.max_stretch_bone,
            r.biomech.min_foot_sole_z_m,
            r.cloth.max_rear_shelf_deg,
            r.cloth.max_rear_shelf_chain,
            r.cloth.min_leg_clearance_m,
            r.cloth.min_floor_clearance_m,
        );
        for rr in &r.rework_reasons {
            println!("      REWORK: {rr}");
        }
        for pr in &r.polish_reasons {
            println!("      POLISH: {pr}");
        }
    }
    if !any_detail {
        println!("  All evaluated clips passed every motion, biomechanics & live cloth gate cleanly (SHIP).");
    }

    // Combo-Handoff Seam Table.
    if !chains.is_empty() {
        println!("\n================================================================================================================================");
        println!("  COMBO-HANDOFF SEAM INTERPRETER (Clip A @ cc:combo -> Clip B @ frame 0)");
        println!("================================================================================================================================");
        println!(
            "{:<18} {:<36} {:>6} {:>8} {:>9} {:>7} {:>7}  SEAM VERDICT",
            "FORM / CHAIN", "HANDOFF (A -> B)", "T_CC", "HAND_JMP", "BLADE_ANG", "VEL_DOT", "RZ_DLT"
        );
        println!("--------------------------------------------------------------------------------------------------------------------------------");
        for chain in chains {
            for (idx, s) in chain.seams.iter().enumerate() {
                let lbl = if idx == 0 { chain.label.as_str() } else { "" };
                println!(
                    "{:<18} {:<36} {:>5.2}s {:>6.1}cm {:>8.1}° {:>+7.2} {:>5.1}cm  {}",
                    lbl,
                    format!("{} -> {}", s.from_clip, s.to_clip),
                    s.handoff_s,
                    s.hand_jump_cm,
                    s.blade_angle_deg,
                    s.vel_dot,
                    s.root_z_delta_cm,
                    s.status
                );
            }
        }
    }

    // Top Summary Rollup.
    let mut flag_counts: HashMap<&str, usize> = HashMap::new();
    for r in clips {
        for f in &r.flags {
            *flag_counts.entry(f.as_str()).or_insert(0) += 1;
        }
    }
    let mut sorted_flags: Vec<(&str, usize)> = flag_counts.into_iter().collect();
    sorted_flags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    println!("\n================================================================================================================================");
    println!("  TOP FLAG SUMMARY");
    println!("================================================================================================================================");
    if sorted_flags.is_empty() {
        println!("  Zero flags raised across all {} clips.", clips.len());
    } else {
        for (flag, count) in sorted_flags {
            println!("  {:>3}x  {}", count, flag);
        }
    }
    let total_seams: usize = chains.iter().map(|c| c.seams.len()).sum();
    let hitched_seams: usize = chains
        .iter()
        .flat_map(|c| c.seams.iter())
        .filter(|s| s.rewind_hitch)
        .count();
    if total_seams > 0 {
        println!("  Combo seams: {}/{} hitched (REWIND-TO-GUARD HITCH)", hitched_seams, total_seams);
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_f32(v: f32) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "null".to_string()
    }
}

fn json_opt_f32(v: Option<f32>) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{x:.4}"),
        _ => "null".to_string(),
    }
}

fn json_str_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| json_escape(s)).collect();
    format!("[{}]", inner.join(", "))
}

fn json_f32_list(items: &[f32]) -> String {
    let inner: Vec<String> = items.iter().map(|&x| json_f32(x)).collect();
    format!("[{}]", inner.join(", "))
}

fn render_json_report(
    args: &CliArgs,
    body: &Model,
    pack: &Model,
    clips: &[ClipReport],
    chains: &[ChainReport],
    elapsed_s: f32,
) -> String {
    let mut s = String::with_capacity(clips.len() * 1024);
    let ship_n = clips.iter().filter(|c| c.verdict == Verdict::Ship).count();
    let polish_n = clips.iter().filter(|c| c.verdict == Verdict::MinorPolish).count();
    let rework_n = clips.iter().filter(|c| c.verdict == Verdict::Rework).count();

    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"body\": {},", json_escape(&body.name));
    let _ = writeln!(s, "  \"pack\": {},", json_escape(&pack.name));
    let _ = writeln!(s, "  \"fps\": {},", json_f32(args.fps));
    let _ = writeln!(s, "  \"elapsed_s\": {},", json_f32(elapsed_s));
    let _ = writeln!(
        s,
        "  \"summary\": {{\"total\": {}, \"ship\": {}, \"minor_polish\": {}, \"rework\": {}}},",
        clips.len(),
        ship_n,
        polish_n,
        rework_n
    );

    let _ = writeln!(s, "  \"clips\": [");
    for (i, r) in clips.iter().enumerate() {
        let comma = if i + 1 < clips.len() { "," } else { "" };
        let _ = writeln!(s, "    {{");
        let _ = writeln!(s, "      \"name\": {},", json_escape(&r.name));
        let _ = writeln!(s, "      \"kind\": {},", json_escape(r.kind.as_str()));
        let _ = writeln!(s, "      \"verdict\": {},", json_escape(r.verdict.as_str()));
        let _ = writeln!(s, "      \"flags\": {},", json_str_list(&r.flags));
        let _ = writeln!(s, "      \"rework_reasons\": {},", json_str_list(&r.rework_reasons));
        let _ = writeln!(s, "      \"polish_reasons\": {},", json_str_list(&r.polish_reasons));
        let _ = writeln!(
            s,
            "      \"timing\": {{\"length_s\": {}, \"samples\": {}, \"hit_on\": {}, \"hit\": {}, \"hit_off\": {}, \"cc_combo_s\": {}, \"cc_dodge_s\": {}, \"anticipation_pct\": {}, \"active_pct\": {}, \"follow_through_pct\": {}, \"recovery_pct\": {}, \"loop_seam_pos_mm\": {}, \"loop_seam_rot_deg\": {}}},",
            json_f32(r.timing.length_s),
            r.timing.sample_count,
            json_f32_list(&r.timing.hit_on_times),
            json_f32_list(&r.timing.hit_times),
            json_f32_list(&r.timing.hit_off_times),
            json_opt_f32(r.timing.cc_combo_s),
            json_opt_f32(r.timing.cc_dodge_s),
            json_f32(r.timing.anticipation_pct),
            json_f32(r.timing.active_pct),
            json_f32(r.timing.follow_through_pct),
            json_f32(r.timing.recovery_pct),
            json_opt_f32(r.timing.loop_seam_pos_mm),
            json_opt_f32(r.timing.loop_seam_rot_deg),
        );
        let _ = writeln!(
            s,
            "      \"kinetic\": {{\"effector\": {}, \"peak_pelvis_s\": {}, \"peak_torso_s\": {}, \"peak_chest_s\": {}, \"peak_hand_s\": {}, \"peak_tip_ang_s\": {}, \"peak_pelvis_omega_dps\": {}, \"peak_hand_speed_mps\": {}, \"peak_tip_speed_mps\": {}, \"peak_tip_omega_dps\": {}, \"pelvis_to_hand_lag_f30\": {}, \"chest_to_hand_lag_f30\": {}, \"hand_to_tip_lag_f30\": {}, \"wrist_roll_range_deg\": {}, \"wrist_roll_std_deg\": {}, \"simultaneous_mannequin\": {}, \"rigid_broomstick\": {}}},",
            json_escape(&r.kinetic.effector_name),
            json_f32(r.kinetic.peak_pelvis_time_s),
            json_f32(r.kinetic.peak_torso_time_s),
            json_f32(r.kinetic.peak_chest_time_s),
            json_f32(r.kinetic.peak_hand_time_s),
            json_f32(r.kinetic.peak_tip_ang_time_s),
            json_f32(r.kinetic.peak_pelvis_omega_dps),
            json_f32(r.kinetic.peak_hand_speed_mps),
            json_f32(r.kinetic.peak_tip_speed_mps),
            json_f32(r.kinetic.peak_tip_omega_dps),
            json_f32(r.kinetic.pelvis_to_hand_lag_f30),
            json_f32(r.kinetic.chest_to_hand_lag_f30),
            json_f32(r.kinetic.hand_to_tip_lag_f30),
            json_f32(r.kinetic.wrist_roll_range_deg),
            json_f32(r.kinetic.wrist_roll_std_deg),
            r.kinetic.simultaneous_mannequin,
            r.kinetic.rigid_broomstick,
        );
        let _ = writeln!(
            s,
            "      \"continuity\": {{\"strike_min_speed_mps\": {}, \"strike_peak_speed_mps\": {}, \"strike_peak_jerk_mps3\": {}, \"max_single_frame_drop_ratio\": {}, \"mid_swing_stall_count\": {}, \"first_stall_time_s\": {}, \"brick_wall_jerk_spike\": {}, \"swept_blade_arc_deg\": {}, \"blade_chord_arc_deg\": {}}},",
            json_f32(r.continuity.strike_min_speed_mps),
            json_f32(r.continuity.strike_peak_speed_mps),
            json_f32(r.continuity.strike_peak_jerk_mps3),
            json_f32(r.continuity.max_single_frame_drop_ratio),
            r.continuity.mid_swing_stall_count,
            json_opt_f32(r.continuity.first_stall_time_s),
            r.continuity.brick_wall_jerk_spike,
            json_f32(r.continuity.swept_blade_arc_deg),
            json_f32(r.continuity.blade_chord_arc_deg),
        );
        let _ = writeln!(
            s,
            "      \"biomech\": {{\"r_elbow_min_deg\": {}, \"r_elbow_max_deg\": {}, \"l_elbow_min_deg\": {}, \"l_elbow_max_deg\": {}, \"impossible_elbow_frames\": {}, \"r_wrist_max_bend_deg\": {}, \"l_wrist_max_bend_deg\": {}, \"r_wrist_max_twist_deg\": {}, \"l_wrist_max_twist_deg\": {}, \"l_knee_min_deg\": {}, \"l_knee_max_deg\": {}, \"r_knee_min_deg\": {}, \"r_knee_max_deg\": {}, \"root_z_bounce_cm\": {}, \"root_z_peak_lift_cm\": {}, \"max_stretch_mm\": {}, \"max_stretch_bone\": {}, \"min_foot_bone_z_m\": {}, \"min_foot_sole_z_m\": {}}},",
            json_f32(r.biomech.r_elbow_min_deg),
            json_f32(r.biomech.r_elbow_max_deg),
            json_f32(r.biomech.l_elbow_min_deg),
            json_f32(r.biomech.l_elbow_max_deg),
            r.biomech.impossible_elbow_frames,
            json_f32(r.biomech.r_wrist_max_bend_deg),
            json_f32(r.biomech.l_wrist_max_bend_deg),
            json_f32(r.biomech.r_wrist_max_twist_deg),
            json_f32(r.biomech.l_wrist_max_twist_deg),
            json_f32(r.biomech.l_knee_min_deg),
            json_f32(r.biomech.l_knee_max_deg),
            json_f32(r.biomech.r_knee_min_deg),
            json_f32(r.biomech.r_knee_max_deg),
            json_f32(r.biomech.root_z_bounce_cm),
            json_f32(r.biomech.root_z_peak_lift_cm),
            json_f32(r.biomech.max_stretch_mm),
            json_escape(&r.biomech.max_stretch_bone),
            json_f32(r.biomech.min_foot_bone_z_m),
            json_f32(r.biomech.min_foot_sole_z_m),
        );
        let _ = writeln!(
            s,
            "      \"cloth\": {{\"active_chains\": {}, \"max_rear_shelf_deg\": {}, \"max_rear_shelf_chain\": {}, \"max_hem_swing_m\": {}, \"min_leg_clearance_m\": {}, \"min_leg_clearance_chain\": {}, \"min_leg_clearance_time_s\": {}, \"min_floor_clearance_m\": {}, \"shelf_flagged\": {}, \"leg_clip_flagged\": {}, \"floor_clip_flagged\": {}}},",
            r.cloth.active_chains,
            json_f32(r.cloth.max_rear_shelf_deg),
            json_escape(&r.cloth.max_rear_shelf_chain),
            json_f32(r.cloth.max_hem_swing_m),
            json_f32(r.cloth.min_leg_clearance_m),
            json_escape(&r.cloth.min_leg_clearance_chain),
            json_f32(r.cloth.min_leg_clearance_time_s),
            json_f32(r.cloth.min_floor_clearance_m),
            r.cloth.shelf_flagged,
            r.cloth.leg_clip_flagged,
            r.cloth.floor_clip_flagged,
        );
        let _ = writeln!(
            s,
            "      \"fluidity\": {{\"score\": {}, \"worst_joint\": {}, \"worst_joint_jerk_dps3\": {}, \"worst_joint_time_s\": {}, \"stride_length_m\": {}, \"implied_speed_mps\": {}, \"foot_air_stall_frames\": {}, \"l_arm_swing_m\": {}, \"r_arm_swing_m\": {}, \"l_elbow_range_deg\": {}, \"r_elbow_range_deg\": {}, \"pelvis_yaw_range_deg\": {}, \"torso_yaw_range_deg\": {}}}",
            r.fluidity.fluidity_score,
            json_escape(&r.fluidity.worst_joint_name),
            json_f32(r.fluidity.worst_joint_jerk_dps3),
            json_f32(r.fluidity.worst_joint_time_s),
            json_opt_f32(r.fluidity.stride_length_m),
            json_opt_f32(r.fluidity.implied_speed_mps),
            r.fluidity.foot_air_stall_frames,
            json_opt_f32(r.fluidity.l_arm_swing_m),
            json_opt_f32(r.fluidity.r_arm_swing_m),
            json_f32(r.fluidity.l_elbow_range_deg),
            json_f32(r.fluidity.r_elbow_range_deg),
            json_f32(r.fluidity.pelvis_yaw_range_deg),
            json_f32(r.fluidity.torso_yaw_range_deg),
        );
        let _ = writeln!(s, "    }}{comma}");
    }
    let _ = writeln!(s, "  ],");

    let _ = writeln!(s, "  \"chains\": [");
    for (ci, chain) in chains.iter().enumerate() {
        let ccomma = if ci + 1 < chains.len() { "," } else { "" };
        let _ = writeln!(s, "    {{");
        let _ = writeln!(s, "      \"label\": {},", json_escape(&chain.label));
        let _ = writeln!(s, "      \"clips\": {},", json_str_list(&chain.clips));
        let _ = writeln!(s, "      \"seams\": [");
        for (si, seam) in chain.seams.iter().enumerate() {
            let scomma = if si + 1 < chain.seams.len() { "," } else { "" };
            let _ = writeln!(
                s,
                "        {{\"from\": {}, \"to\": {}, \"handoff_s\": {}, \"hand_jump_cm\": {}, \"blade_dot\": {}, \"blade_angle_deg\": {}, \"root_z_delta_cm\": {}, \"vel_dot\": {}, \"rewind_hitch\": {}, \"status\": {}}}{scomma}",
                json_escape(&seam.from_clip),
                json_escape(&seam.to_clip),
                json_f32(seam.handoff_s),
                json_f32(seam.hand_jump_cm),
                json_f32(seam.blade_dot),
                json_f32(seam.blade_angle_deg),
                json_f32(seam.root_z_delta_cm),
                json_f32(seam.vel_dot),
                seam.rewind_hitch,
                json_escape(seam.status),
            );
        }
        let _ = writeln!(s, "      ]");
        let _ = writeln!(s, "    }}{ccomma}");
    }
    let _ = writeln!(s, "  ]");
    let _ = writeln!(s, "}}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elbow_interior_and_pole_sanity_detect_contortion() {
        let sh = Vec3::new(0.20, 0.0, 1.40);
        // Normal guard: elbow posterior-lateral-down, wrist forward.
        let el_ok = Vec3::new(0.32, -0.10, 1.15);
        let wr_ok = Vec3::new(0.25, 0.20, 1.15);
        let chest = (Vec3::X, Vec3::Y, Vec3::Z);
        let ang_ok = elbow_interior_deg(sh, el_ok, wr_ok);
        assert!((60.0..=130.0).contains(&ang_ok), "expected bent guard elbow, got {ang_ok}");
        assert!(check_elbow_pole_sanity("R", 1.0, sh, el_ok, wr_ok, Vec3::Y, ang_ok, chest, 0.2).is_none());

        // Impossible rear-hand forward-elbow contortion (Ataru bug): wrist behind hip, elbow jutting +Y forward.
        let el_bad = Vec3::new(0.22, 0.26, 1.25);
        let wr_bad = Vec3::new(0.18, -0.18, 1.18);
        let ang_bad = elbow_interior_deg(sh, el_bad, wr_bad);
        assert!(check_elbow_pole_sanity("R", 1.0, sh, el_bad, wr_bad, Vec3::Y, ang_bad, chest, 0.2).is_some());
    }

    #[test]
    fn knee_flexion_distinguishes_normal_vs_backward_hyperextension() {
        let thigh = Vec3::new(0.10, 0.0, 0.90);
        let shin = Vec3::new(0.10, 0.12, 0.50);
        // Normal bend: foot trails behind (-Y) relative to thigh->shin line.
        let foot_ok = Vec3::new(0.10, -0.15, 0.15);
        let deg_ok = signed_knee_flexion_deg(thigh, shin, foot_ok, Vec3::Y);
        assert!(deg_ok > 20.0 && deg_ok < 120.0, "expected positive knee flexion, got {deg_ok}");

        // Backward hyperextension (flamingo knee): foot kicks forward (+Y) past straight shin line.
        let foot_bad = Vec3::new(0.10, 0.45, 0.20);
        let deg_bad = signed_knee_flexion_deg(thigh, shin, foot_bad, Vec3::Y);
        assert!(deg_bad < -15.0, "expected negative backward hyperextension, got {deg_bad}");
    }

    #[test]
    fn wrist_twist_and_bend_decomposition_is_exact() {
        let q_fore = Quat::IDENTITY;
        let rest_rel = Quat::IDENTITY;
        let u_fore = Vec3::NEG_Z;
        // Pure 25 deg wrist bend about +X (orthogonal to u_fore = -Z).
        let q_bend = Quat::from_rotation_x(25.0_f32.to_radians());
        let (bend, twist) = wrist_bend_and_twist_deg(q_fore, q_bend, rest_rel, u_fore);
        assert!((bend - 25.0).abs() < 0.1, "expected 25 deg bend, got {bend}");
        assert!(twist < 0.1, "expected ~0 deg twist, got {twist}");

        // Pure 40 deg axial twist about -Z.
        let q_tw = Quat::from_rotation_z(-40.0_f32.to_radians());
        let (bend2, twist2) = wrist_bend_and_twist_deg(q_fore, q_tw, rest_rel, u_fore);
        assert!(bend2 < 0.1, "expected ~0 deg bend, got {bend2}");
        assert!((twist2 - 40.0).abs() < 0.1, "expected 40 deg twist, got {twist2}");
    }

    #[test]
    fn angle_unwrapping_handles_360_flourish() {
        let samples: Vec<f32> = (0..=36).map(|i| ((i as f32 * 10.0) % 360.0) - 180.0).collect();
        let (range, std) = angle_range_and_std_deg(&samples);
        assert!((range - 360.0).abs() < 1.0, "expected ~360 deg flourish range, got {range}");
        assert!(std > 90.0, "expected large roll std, got {std}");
    }

    #[test]
    fn json_escaping_quotes_and_backslashes() {
        assert_eq!(json_escape(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn continuity_detects_mid_swing_stall_and_swept_arc() {
        let dt = 1.0 / 60.0;
        let n = 61;
        let times: Vec<f32> = (0..n).map(|i| i as f32 * dt).collect();
        // Fast swing that dead-stops for 6 frames right inside [0.20, 0.45].
        let mut vel = vec![Vec3::new(10.0, 0.0, 0.0); n];
        for v in vel.iter_mut().take(24).skip(18) {
            *v = Vec3::new(0.10, 0.0, 0.0);
        }
        let spd: Vec<f32> = vel.iter().map(|v| v.length()).collect();
        let axes: Vec<Vec3> = (0..n)
            .map(|i| {
                let a = (i as f32 / (n - 1) as f32) * std::f32::consts::PI;
                Vec3::new(a.cos(), a.sin(), 0.0)
            })
            .collect();
        let rep = analyze_continuity(ClipKind::LightsaberAttack, &times, &vel, &spd, &axes, 0.20, 0.45, 0.55, 1.0, dt);
        assert_eq!(rep.mid_swing_stall_count, 6);
        assert!(rep.strike_min_speed_mps < 0.20);
        assert!(rep.swept_blade_arc_deg > 40.0, "expected swept arc > 40 deg, got {}", rep.swept_blade_arc_deg);
    }

    #[test]
    fn verdict_distinguishes_ship_polish_and_rework() {
        let clean_timing = TimingReport {
            length_s: 0.80,
            sample_count: 49,
            hit_on_times: vec![0.20],
            hit_times: vec![0.28],
            hit_off_times: vec![0.35],
            cc_combo_s: Some(0.45),
            cc_dodge_s: Some(0.45),
            evade_windows: Vec::new(),
            unknown_events: Vec::new(),
            anticipation_pct: 25.0,
            active_pct: 19.0,
            follow_through_pct: 12.0,
            recovery_pct: 44.0,
            loop_seam_pos_mm: None,
            loop_seam_rot_deg: None,
        };
        let clean_kin = KineticReport {
            effector_name: "rhand_tip".into(),
            peak_pelvis_time_s: 0.20,
            peak_torso_time_s: 0.23,
            peak_chest_time_s: 0.25,
            peak_hand_time_s: 0.28,
            peak_tip_ang_time_s: 0.31,
            peak_pelvis_omega_dps: 320.0,
            peak_hand_speed_mps: 8.5,
            peak_tip_speed_mps: 28.0,
            peak_tip_omega_dps: 900.0,
            pelvis_to_hand_lag_f30: 2.4,
            chest_to_hand_lag_f30: 0.9,
            hand_to_tip_lag_f30: 0.9,
            wrist_roll_range_deg: 42.0,
            wrist_roll_std_deg: 14.0,
            simultaneous_mannequin: false,
            rigid_broomstick: false,
        };
        let clean_cont = ContinuityReport {
            strike_min_speed_mps: 4.0,
            strike_peak_speed_mps: 28.0,
            strike_peak_jerk_mps3: 2400.0,
            max_single_frame_drop_ratio: 0.25,
            mid_swing_stall_count: 0,
            first_stall_time_s: None,
            brick_wall_jerk_spike: false,
            swept_blade_arc_deg: 110.0,
            blade_chord_arc_deg: 105.0,
        };
        let clean_bio = BiomechReport {
            r_elbow_min_deg: 45.0,
            r_elbow_max_deg: 148.0,
            l_elbow_min_deg: 50.0,
            l_elbow_max_deg: 140.0,
            impossible_elbow_frames: 0,
            impossible_elbow_detail: None,
            r_wrist_max_bend_deg: 24.0,
            l_wrist_max_bend_deg: 20.0,
            r_wrist_max_twist_deg: 2.0,
            l_wrist_max_twist_deg: 2.0,
            l_knee_min_deg: 10.0,
            l_knee_max_deg: 95.0,
            r_knee_min_deg: 12.0,
            r_knee_max_deg: 98.0,
            root_z_bounce_cm: 6.0,
            root_z_peak_lift_cm: 2.0,
            max_stretch_mm: 0.05,
            max_stretch_bone: "rbicep->rforearm".into(),
            min_foot_bone_z_m: 0.032,
            min_foot_sole_z_m: 0.002,
        };
        let clean_cloth = ClothReport {
            active_chains: 6,
            max_rear_shelf_deg: 8.0,
            max_rear_shelf_chain: "mRobe1".into(),
            max_hem_swing_m: 0.24,
            min_leg_clearance_m: 0.01,
            min_leg_clearance_chain: "-".into(),
            min_leg_clearance_time_s: 0.0,
            min_floor_clearance_m: 0.06,
            shelf_flagged: false,
            leg_clip_flagged: false,
            floor_clip_flagged: false,
        };

        let clean_fluid = FluidityGaitReport {
            fluidity_score: 100,
            worst_joint_name: "pelvis".into(),
            worst_joint_jerk_dps3: 15_000.0,
            worst_joint_time_s: 0.25,
            stride_length_m: None,
            implied_speed_mps: None,
            foot_air_stall_frames: 0,
            l_arm_swing_m: None,
            r_arm_swing_m: None,
            l_elbow_range_deg: 40.0,
            r_elbow_range_deg: 40.0,
            pelvis_yaw_range_deg: 25.0,
            torso_yaw_range_deg: 25.0,
            short_stride_skate: false,
            foot_air_stall: false,
            frozen_run_arm: false,
            stiff_run_torso: false,
            robotic_joint_snap: false,
        };

        let (_, _, _, v_ship) = compute_verdict(
            "rk_ls_l1",
            ClipKind::LightsaberAttack,
            &clean_timing,
            &clean_kin,
            &clean_cont,
            &clean_bio,
            &clean_cloth,
            &clean_fluid,
        );
        assert_eq!(v_ship, Verdict::Ship);

        // Mannequin + rigid broomstick -> MINOR POLISH with exact flags.
        let mut stiff_kin = clean_kin.clone();
        stiff_kin.simultaneous_mannequin = true;
        stiff_kin.rigid_broomstick = true;
        let (flags, _, _, v_polish) = compute_verdict(
            "rk_ls_l1",
            ClipKind::LightsaberAttack,
            &clean_timing,
            &stiff_kin,
            &clean_cont,
            &clean_bio,
            &clean_cloth,
            &clean_fluid,
        );
        assert_eq!(v_polish, Verdict::MinorPolish);
        assert!(flags.iter().any(|f| f == "SIMULTANEOUS / MANNEQUIN"));
        assert!(flags.iter().any(|f| f == "RIGID BROOMSTICK"));

        // Impossible elbow pole -> hard REWORK.
        let mut bad_bio = clean_bio.clone();
        bad_bio.impossible_elbow_frames = 3;
        bad_bio.impossible_elbow_detail = Some("L arm contortion".into());
        let (flags2, _, _, v_rework) = compute_verdict(
            "rk_mak_heartpiercer",
            ClipKind::LightsaberAttack,
            &clean_timing,
            &clean_kin,
            &clean_cont,
            &bad_bio,
            &clean_cloth,
            &clean_fluid,
        );
        assert_eq!(v_rework, Verdict::Rework);
        assert!(flags2.iter().any(|f| f == "IMPOSSIBLE_ELBOW_POLE"));

        // Robotic choppy run (short stride + frozen arm + foot air stall) -> caught by V2 gait gate!
        let mut bad_run = clean_fluid.clone();
        bad_run.short_stride_skate = true;
        bad_run.frozen_run_arm = true;
        bad_run.foot_air_stall = true;
        bad_run.foot_air_stall_frames = 6;
        let (run_flags, _, _, v_run) = compute_verdict(
            "rk_run_saber",
            ClipKind::Locomotion,
            &clean_timing,
            &clean_kin,
            &clean_cont,
            &clean_bio,
            &clean_cloth,
            &bad_run,
        );
        assert_eq!(v_run, Verdict::MinorPolish);
        assert!(run_flags.iter().any(|f| f == "SHORT_STRIDE_SKATE"));
        assert!(run_flags.iter().any(|f| f == "FROZEN_RUN_ARM"));
        assert!(run_flags.iter().any(|f| f == "FOOT_AIR_STALL"));
    }

    #[test]
    fn smoke_real_pack_if_present() {
        let body_p = default_body_mdl_path();
        let pack_p = default_pack_mdl_path();
        if !body_p.exists() || !pack_p.exists() {
            return;
        }
        let body = load_mdl(&body_p).expect("load pmbim.mdl");
        let pack = load_mdl(&pack_p).expect("load s_redeemed_combat.mdl");
        let rest = AnimPose::rest(&body);
        let rig = RigNodes::from_model(&body, &rest);
        let mut cloth = RobeClothSim::from_model(&body);
        assert!(cloth.chain_count() >= 4, "expected robe chains on pmbim");
        let anim = pack.animations.first().expect("pack has clips");
        let report = evaluate_clip(&body, &rest, &rig, &mut cloth, anim, body.animation_scale, 60.0);
        assert!(report.timing.length_s > 0.0);
        assert!(report.timing.sample_count >= 2);
    }
}
