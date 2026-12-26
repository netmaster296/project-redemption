//! Opt-in Project Redemption Runtime Animation Controller (`RedeemedAnimController`).
//!
//! Unifies Phases 1–4 of `tsl-anim` behind a single clean bridge for `tsl-render`:
//! - [`tsl_anim::PoseGraph`] (5-layer masked pose evaluation & dual-clip crossfades)
//! - [`tsl_anim::CombatComboState`] (variable-duration combo/cancel/evade FSM + 40 ms blends + i-frames)
//! - [`tsl_anim::HitCursor`] (monotonic multi-`"hit"`, `"snd_footstep"`, `"evade_on"`/`"evade_off"` tracking)
//! - [`tsl_anim::RootMotionExtractor`] + [`TslWalkmeshClamp`] (world-space `rootdummy` motion clamped
//! against `tsl-walkmesh` room faces with visual XY stripping preserving vertical Z height)
//! - [`tsl_anim::HitstopCoordinator`] (synchronized attacker + defender animation clock freeze
//! saber-trail & dangly pause queries, and subtle defender-only micro-shake decay)
//!
//! **reference-Preservation Guarantee:** defaults strictly to [`CombatAnimMode::Vanilla`], in which
//! [`RedeemedAnimController::tick`] is a zero-side-effect no-op so vanilla rendering stays 100%
//! bit-identical.

use std::rc::Rc;

use glam::{Mat4, Vec2, Vec3};
use tsl_anim::{
    ActorId, AnimEventToken, AnimPose, ClipMetadataCatalog, ClipPlayback, CombatAnimMode, CombatComboState,
    CombatInput, ComboTransition, FiredAnimEvent, HitstopCoordinator, HitstopKind, LayerSlot, LightsaberForm,
    MovePhase, PoseGraph, RootMotionExtractor, RootMotionSpec, TriWalkmeshClamp, WalkmeshClamp, WalkmeshMoveResult,
    WeaponWield, smoothstep, strip_root_xy_for_model,
};
use tsl_formats::mdl::Model;

use crate::anim::Pose;
use crate::scene::Instance;

/// Converts a renderer-agnostic [`tsl_anim::AnimPose`] directly into a [`crate::anim::Pose`].
#[inline]
pub fn anim_pose_to_render_pose(pose: AnimPose) -> Pose {
    Pose { local: pose.local, scale: pose.scale }
}

/// Applies an evaluated [`tsl_anim::AnimPose`] (plus optional render-only hitstop micro-shake)
/// directly onto a [`crate::scene::Instance`]'s skin/world transform buffers.
pub fn apply_anim_pose_to_instance(inst: &mut Instance, pose: AnimPose, render_shake_offset: Vec3) {
    let render_pose = anim_pose_to_render_pose(pose);
    inst.skin_local = render_pose.local.clone();
    inst.model_space = render_pose.world(&inst.model);
    let base = if render_shake_offset.length_squared() > 0.0 {
        Mat4::from_translation(render_shake_offset) * inst.base
    } else {
        inst.base
    };
    inst.world = inst.model_space.iter().map(|m| base * *m).collect();
    inst.pose = Some(render_pose);
}

/// Bridges a real KOTOR II [`tsl_walkmesh::Area`] onto [`tsl_anim::WalkmeshClamp`] by indexing all
/// walkable room triangles (per `area.materials.walk(mat) != 0`) for smooth wall/cliff sliding.
#[derive(Clone, Debug)]
pub struct TslWalkmeshClamp {
    inner: TriWalkmeshClamp,
}

impl TslWalkmeshClamp {
    /// Extracts every walkable face from `area`'s non-placeholder rooms into a wall-sliding clamper.
    pub fn from_area(area: &tsl_walkmesh::Area) -> Self {
        let mut tris = Vec::new();
        for room in &area.rooms {
            if room.is_placeholder() {
                continue;
            }
            let Some(wm) = &room.walkmesh else { continue };
            for (face_idx, &[i0, i1, i2]) in wm.faces.iter().enumerate() {
                let mat = wm.materials.get(face_idx).copied().unwrap_or(0);
                if area.materials.walk(mat) == 0 {
                    continue;
                }
                let (Some(&a), Some(&b), Some(&c)) = (
                    wm.vertices.get(i0 as usize),
                    wm.vertices.get(i1 as usize),
                    wm.vertices.get(i2 as usize),
                ) else {
                    continue;
                };
                tris.push([Vec3::from(a), Vec3::from(b), Vec3::from(c)]);
            }
        }
        Self { inner: TriWalkmeshClamp::from_walkable_triangles(&tris) }
    }

    pub fn walkable_face_count(&self) -> usize {
        self.inner.walkable_face_count()
    }

    pub fn boundary_edge_count(&self) -> usize {
        self.inner.boundary_edge_count()
    }

    pub fn ground_height(&self, x: f32, y: f32) -> Option<f32> {
        self.inner.ground_height(x, y)
    }

    pub fn ground_height_near(&self, x: f32, y: f32, ref_z: f32, max_step_up: f32) -> Option<f32> {
        self.inner.ground_height_near(x, y, ref_z, max_step_up)
    }
}

impl WalkmeshClamp for TslWalkmeshClamp {
    fn clamp_move(&self, start: Vec3, desired_delta: Vec3, actor_radius: f32) -> WalkmeshMoveResult {
        self.inner.clamp_move(start, desired_delta, actor_radius)
    }
}

/// Per-frame output returned by [`RedeemedAnimController::tick`].
#[derive(Clone, Debug)]
pub struct RedeemedTickOutput {
    /// Evaluated local skeleton pose (`None` in [`CombatAnimMode::Vanilla`] — caller runs vanilla path).
    pub pose: Option<Pose>,
    /// Walkmesh-clamped world-space actor position after applying extracted root motion.
    pub world_position: Vec3,
    /// Walkmesh move diagnostics (`applied_delta`, `hit_wall`, `slid`, `wall_normal`).
    pub root_motion: WalkmeshMoveResult,
    /// Monotonic events crossed on this frame (`hit`, `hit:<n>`, `snd_footstep`, `evade_on`, `evade_off`, etc.).
    pub fired_events: Vec<FiredAnimEvent>,
    /// Combo/cancel/evade/form transitions executed on this frame.
    pub transitions: Vec<ComboTransition>,
    /// Current logical combat phase (`Windup`, `Active`, `FollowThrough`, `Recovery`, `Stance`).
    pub phase: MovePhase,
    /// Whether an `evade_on` .. `evade_off` i-frame window is currently active.
    pub is_invulnerable: bool,
    /// Effective animation clock delta consumed by this actor after hitstop scaling (`0.0` while frozen).
    pub effective_dt: f32,
    /// Whether this actor is currently frozen in coordinated hitstop.
    pub hitstop_active: bool,
    /// Whether attached saber trails for this actor should pause (`running = false`).
    pub freeze_saber_trail: bool,
    /// Whether attached dangly cloth/hair meshes for this actor should pause.
    pub freeze_dangly: bool,
    /// Subtle render-only defender micro-shake offset (`Vec3::ZERO` for attackers or unfrozen actors).
    pub render_shake_offset: Vec3,
}

/// Active evade dash motion profile synced strictly to the clip's `evade_on..evade_off` window
/// (`~15%..65%` of clip) with a C¹ smoothstep bell-curve velocity (`6u(1-u)`) that reaches exact
/// `0.0 m/s` BEFORE recovery begins (zero post-stand skating, zero chained-evade teleport snaps!).
#[derive(Clone, Debug)]
struct ActiveEvadeMotion {
    dash_start_s: f32,
    dash_end_s: f32,
    local_dir: Vec2,
    total_distance_m: f32,
    applied_progress: f32,
}

impl ActiveEvadeMotion {
    fn from_clip(
        clip_name: &str,
        catalog: &ClipMetadataCatalog,
        animation_scale: f32,
        evade_distance_scale: f32,
        back_fallback: bool,
    ) -> Self {
        let meta = catalog.get(clip_name);
        let len = meta.map_or(0.667, |m| m.length_s).max(0.10);
        let mut dash_start_s = len * 0.15;
        let mut dash_end_s = len * 0.65;
        if let Some(m) = meta {
            if let Some(on) = m.events.iter().find(|e| matches!(e.token, AnimEventToken::EvadeOn)) {
                dash_start_s = on.time.clamp(0.0, len * 0.45);
            }
            if let Some(off) = m.events.iter().find(|e| matches!(e.token, AnimEventToken::EvadeOff)) {
                dash_end_s = off.time.clamp(dash_start_s + 0.05, len * 0.85);
            }
        }
        if dash_end_s <= dash_start_s + 0.04 {
            dash_start_s = len * 0.15;
            dash_end_s = len * 0.65;
        }

        let lower = clip_name.to_ascii_lowercase();
        let (curve_dist, curve_dir) = match meta.map(|m| &m.root_motion) {
            Some(RootMotionSpec::RootDummy(c)) if c.total_xy_distance > 1e-3 => {
                let d = Vec2::from(c.net_delta_xy);
                let dir = if d.length_squared() > 1e-6 { d.normalize() } else { Vec2::NEG_Y };
                (c.total_xy_distance * animation_scale, dir)
            }
            _ => {
                let dir = if lower.contains("evade_l") {
                    Vec2::NEG_X
                } else if lower.contains("evade_r") {
                    Vec2::X
                } else if lower.contains("evade_fwd") {
                    Vec2::Y
                } else {
                    Vec2::NEG_Y
                };
                (1.25 * animation_scale, dir)
            }
        };

        let local_dir = if back_fallback { Vec2::NEG_Y } else { curve_dir };
        // Normalize overly long authored curves (e.g. `rk_evade_fwd` at 2.54 m vs `rk_evade_l/r/b`
        // at ~1.30 m) so `evade_distance_scale` yields consistent grounded distance across all 4 directions!
        let effective_base = curve_dist.clamp(0.80, 1.45);
        let total_distance_m = (effective_base * evade_distance_scale).clamp(0.50, 3.20);

        Self {
            dash_start_s,
            dash_end_s,
            local_dir,
            total_distance_m,
            applied_progress: 0.0,
        }
    }

    #[inline]
    fn step_local_delta(&mut self, clip_time_s: f32) -> Vec3 {
        let dur = (self.dash_end_s - self.dash_start_s).max(1e-4);
        let u = ((clip_time_s - self.dash_start_s) / dur).clamp(0.0, 1.0);
        let next_progress = smoothstep(u);
        let delta_p = (next_progress - self.applied_progress).max(0.0);
        self.applied_progress = self.applied_progress.max(next_progress);
        if delta_p <= 1e-7 {
            return Vec3::ZERO;
        }
        let dist = delta_p * self.total_distance_m;
        Vec3::new(self.local_dir.x * dist, self.local_dir.y * dist, 0.0)
    }

    #[inline]
    fn finish_remaining_local_delta(&mut self) -> Vec3 {
        let delta_p = (1.0 - self.applied_progress).max(0.0);
        self.applied_progress = 1.0;
        if delta_p <= 1e-7 {
            return Vec3::ZERO;
        }
        let dist = delta_p * self.total_distance_m;
        Vec3::new(self.local_dir.x * dist, self.local_dir.y * dist, 0.0)
    }
}

/// Opt-in per-actor Project Redemption animation controller unifying [`PoseGraph`],
/// [`CombatComboState`], [`RootMotionExtractor`], and [`HitstopCoordinator`].
pub struct RedeemedAnimController {
    actor_id: ActorId,
    mode: CombatAnimMode,
    actor_radius: f32,
    animation_scale: f32,
    attack_rate_scale: f32,
    evade_distance_scale: f32,
    pub pose_graph: PoseGraph,
    pub combo: CombatComboState,
    pub root_motion: RootMotionExtractor,
    pub hitstop: HitstopCoordinator,
    active_evade: Option<ActiveEvadeMotion>,
    position: Vec3,
    facing_yaw: f32,
}

impl RedeemedAnimController {
    /// Creates a new controller initialized for `skeleton`.
    ///
    /// Pass [`CombatAnimMode::Vanilla`] (default) for a zero-behavior passthrough, or
    /// [`CombatAnimMode::Redeemed`] to enable the full Phases 1–4 pipeline.
    pub fn new(
        actor_id: ActorId,
        mode: CombatAnimMode,
        skeleton: &Model,
        form: LightsaberForm,
        wield: WeaponWield,
        catalog: &ClipMetadataCatalog,
    ) -> Self {
        let mut pose_graph = PoseGraph::new(skeleton);
        let combo = CombatComboState::new(mode, form, wield, catalog);
        let animation_scale = if skeleton.animation_scale > 0.0 { skeleton.animation_scale } else { 1.0 };
        if mode.is_redeemed() {
            pose_graph.play(LayerSlot::BaseLocomotion, combo.active_clip(), 0.0, true);
        }
        Self {
            actor_id,
            mode,
            actor_radius: 0.35,
            animation_scale,
            attack_rate_scale: 1.0,
            evade_distance_scale: 1.0,
            pose_graph,
            combo,
            root_motion: RootMotionExtractor::new(),
            hitstop: HitstopCoordinator::new(mode),
            active_evade: None,
            position: Vec3::ZERO,
            facing_yaw: 0.0,
        }
    }

    pub fn actor_id(&self) -> ActorId {
        self.actor_id
    }

    pub fn mode(&self) -> CombatAnimMode {
        self.mode
    }

    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn set_position(&mut self, pos: Vec3) {
        self.position = pos;
    }

    pub fn facing_yaw(&self) -> f32 {
        self.facing_yaw
    }

    pub fn set_facing_yaw(&mut self, yaw: f32) {
        self.facing_yaw = yaw;
    }

    pub fn set_actor_radius(&mut self, radius: f32) {
        self.actor_radius = radius.max(0.0);
    }

    pub fn set_animation_scale(&mut self, scale: f32) {
        self.animation_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    }

    pub fn attack_rate_scale(&self) -> f32 {
        self.attack_rate_scale
    }

    /// Dynamic attack playback multiplier (e.g. `1.30` for Master Force Speed; `1.0` default).
    pub fn set_attack_rate_scale(&mut self, scale: f32) {
        let clamped = if scale.is_finite() && scale > 0.0 { scale.clamp(0.25, 3.0) } else { 1.0 };
        let prev = self.attack_rate_scale.max(1e-3);
        self.attack_rate_scale = clamped;
        self.combo.set_attack_rate_scale(clamped);
        if self.combo.combo_step().is_some()
            && let Some(layer) = self.pose_graph.layer_mut(LayerSlot::FullAction)
            && let Some(inc) = layer.incoming.as_mut()
        {
            inc.rate = (inc.rate / prev) * clamped;
        }
    }

    pub fn evade_distance_scale(&self) -> f32 {
        self.evade_distance_scale
    }

    /// Dynamic evade root-motion distance multiplier driven by DEX + Master Force Speed.
    pub fn set_evade_distance_scale(&mut self, scale: f32) {
        self.evade_distance_scale = if scale.is_finite() && scale > 0.0 { scale.clamp(0.4, 4.0) } else { 1.0 };
    }

    /// Immediately switches lightsaber form (updating `combo` and `PoseGraph`) regardless of
    /// current locomotion/recovery state.
    pub fn force_form_switch(
        &mut self,
        form: LightsaberForm,
        catalog: &ClipMetadataCatalog,
        keep_base_locomotion: bool,
    ) -> ComboTransition {
        if self.mode.is_vanilla() {
            return ComboTransition::None;
        }
        let tr = self.combo.force_form_switch(form, catalog);
        self.active_evade = None;
        if let ComboTransition::FormSwitched { stance_clip, crossfade_s, .. } = &tr {
            if !keep_base_locomotion {
                self.pose_graph.play(LayerSlot::BaseLocomotion, stance_clip, *crossfade_s, true);
            }
            self.pose_graph.stop(LayerSlot::FullAction, *crossfade_s);
        }
        tr
    }

    /// Guarded mid-combat lightsaber form switch respecting anti-cancel cooldown & cancel windows,
    /// mirroring any accepted `FormSwitched` transition directly onto `PoseGraph`.
    pub fn try_switch_form_guarded(
        &mut self,
        form: LightsaberForm,
        catalog: &ClipMetadataCatalog,
    ) -> Option<ComboTransition> {
        if self.mode.is_vanilla() {
            return None;
        }
        let tr = self.combo.try_switch_form_guarded(form, catalog);
        if tr.is_none() {
            return None;
        }
        self.apply_transition_to_graph(&tr, catalog);
        Some(tr)
    }

    /// Feeds a combat input into [`CombatComboState`] and mirrors any immediate transition onto
    /// [`PoseGraph`] (40 ms buffered crossfades, stance switches, evade cancels).
    pub fn push_input(&mut self, input: CombatInput, catalog: &ClipMetadataCatalog) -> ComboTransition {
        if self.mode.is_vanilla() {
            return ComboTransition::None;
        }
        let transition = self.combo.handle_input(input, catalog);
        self.apply_transition_to_graph(&transition, catalog);
        transition
    }

    /// Triggers coordinated hitstop directly on this controller's [`HitstopCoordinator`]
    /// (use an external shared [`HitstopCoordinator`] via [`Self::tick_with_hitstop`] when syncing
    /// attacker & defender controllers together!).
    pub fn trigger_hitstop(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        kind: HitstopKind,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        self.hitstop.trigger_impact(attacker, defender, kind, impact_dir)
    }

    /// Advances the controller by real-time `world_dt` using its internal [`HitstopCoordinator`].
    pub fn tick(
        &mut self,
        skeleton: &Model,
        chain: &[Rc<Model>],
        chain_scales: Option<&[f32]>,
        catalog: &ClipMetadataCatalog,
        walkmesh: &dyn WalkmeshClamp,
        world_dt: f32,
    ) -> RedeemedTickOutput {
        self.hitstop.step(world_dt);
        let eff_dt = self.hitstop.actor_dt(self.actor_id, world_dt);
        let hitstop_active = self.hitstop.is_frozen(self.actor_id);
        let freeze_saber_trail = self.hitstop.freeze_saber_trail(self.actor_id);
        let freeze_dangly = self.hitstop.freeze_dangly(self.actor_id);
        let shake = self.hitstop.defender_shake_offset(self.actor_id);
        self.tick_inner(
            skeleton,
            chain,
            chain_scales,
            catalog,
            walkmesh,
            eff_dt,
            hitstop_active,
            freeze_saber_trail,
            freeze_dangly,
            shake,
        )
    }

    /// Advances the controller by real-time `world_dt` using a shared external [`HitstopCoordinator`]
    /// (already stepped once per frame for the whole encounter) so attacker and defender freeze and
    /// unfreeze on the exact same microsecond!
    #[allow(clippy::too_many_arguments)]
    pub fn tick_with_shared_hitstop(
        &mut self,
        skeleton: &Model,
        chain: &[Rc<Model>],
        chain_scales: Option<&[f32]>,
        catalog: &ClipMetadataCatalog,
        walkmesh: &dyn WalkmeshClamp,
        shared_hitstop: &HitstopCoordinator,
        world_dt: f32,
    ) -> RedeemedTickOutput {
        let eff_dt = shared_hitstop.actor_dt(self.actor_id, world_dt);
        let hitstop_active = shared_hitstop.is_frozen(self.actor_id);
        let freeze_saber_trail = shared_hitstop.freeze_saber_trail(self.actor_id);
        let freeze_dangly = shared_hitstop.freeze_dangly(self.actor_id);
        let shake = shared_hitstop.defender_shake_offset(self.actor_id);
        self.tick_inner(
            skeleton,
            chain,
            chain_scales,
            catalog,
            walkmesh,
            eff_dt,
            hitstop_active,
            freeze_saber_trail,
            freeze_dangly,
            shake,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn tick_inner(
        &mut self,
        skeleton: &Model,
        chain: &[Rc<Model>],
        chain_scales: Option<&[f32]>,
        catalog: &ClipMetadataCatalog,
        walkmesh: &dyn WalkmeshClamp,
        eff_dt: f32,
        hitstop_active: bool,
        freeze_saber_trail: bool,
        freeze_dangly: bool,
        render_shake_offset: Vec3,
    ) -> RedeemedTickOutput {
        if self.mode.is_vanilla() {
            return RedeemedTickOutput {
                pose: None,
                world_position: self.position,
                root_motion: WalkmeshMoveResult {
                    position: self.position,
                    applied_delta: Vec3::ZERO,
                    hit_wall: false,
                    slid: false,
                    wall_normal: None,
                },
                fired_events: Vec::new(),
                transitions: Vec::new(),
                phase: MovePhase::Stance,
                is_invulnerable: false,
                effective_dt: eff_dt,
                hitstop_active: false,
                freeze_saber_trail: false,
                freeze_dangly: false,
                render_shake_offset: Vec3::ZERO,
            };
        }

        // 1. Advance combo FSM + monotonic HitCursor by hitstop-scaled effective dt.
        let was_active_evade = self.active_evade.is_some();
        let combo_out = self.combo.step(catalog, eff_dt);
        let mut evade_finish_delta_local = Vec3::ZERO;
        let ended_evade_this_tick = was_active_evade
            && combo_out.transitions.iter().any(|t| matches!(t, ComboTransition::ReturnToStance { .. }));
        if ended_evade_this_tick
            && let Some(ev) = self.active_evade.as_mut()
        {
            // Flush any unfinished dash progress on huge-dt single steps; at normal 30/60 Hz
            // `applied_progress` is already `1.0` at `evade_off`, so this is exact `Vec3::ZERO`.
            evade_finish_delta_local = ev.finish_remaining_local_delta();
        }
        for tr in &combo_out.transitions {
            self.apply_transition_to_graph(tr, catalog);
        }

        // 2. Advance PoseGraph layers by the exact same effective dt.
        self.pose_graph.step(eff_dt);

        // 3. Extract blended world-space root motion from LayerSlot::FullAction and clamp to walkmesh.
        let rm_delta = self.root_motion.extract_from_pose_graph_layer(
            &self.pose_graph,
            LayerSlot::FullAction,
            catalog,
            self.facing_yaw,
            self.animation_scale,
        );
        let desired_xy = if self.combo.is_evading() && !self.combo.is_vault_evading() {
            if let Some(ev) = self.active_evade.as_mut() {
                let local = ev.step_local_delta(combo_out.clip_time_s);
                let world = tsl_anim::local_delta_to_world(local, self.facing_yaw);
                Vec3::new(world.x, world.y, 0.0)
            } else {
                Vec3::ZERO
            }
        } else if self.combo.is_vault_evading() {
            // Force-Jump Aerial Vault uses its dedicated parametric arc in `RedeemedPlaytest`.
            Vec3::ZERO
        } else if ended_evade_this_tick {
            let world = tsl_anim::local_delta_to_world(evade_finish_delta_local, self.facing_yaw);
            Vec3::new(world.x, world.y, 0.0)
        } else {
            rm_delta.world_xy()
        };
        let move_res = if desired_xy.length_squared() > 1e-12 {
            let moved = walkmesh.clamp_move(self.position, desired_xy, self.actor_radius);
            self.position = moved.position;
            moved
        } else {
            WalkmeshMoveResult {
                position: self.position,
                applied_delta: Vec3::ZERO,
                hit_wall: false,
                slid: false,
                wall_normal: None,
            }
        };

        // 4. Evaluate 5-layer skeleton pose and guarantee planar rootdummy XY stripping when an
        // action with extracted root motion is active (preserving vertical Z height!).
        let mut anim_pose = self.pose_graph.evaluate_rc(skeleton, chain, chain_scales);
        let strip_active = self.pose_graph.layer(LayerSlot::FullAction).is_some_and(|l| {
            l.weight > 0.0
                && (l.incoming.as_ref().is_some_and(|p| p.strip_root_xy)
                    || l.outgoing.as_ref().is_some_and(|p| p.strip_root_xy))
        });
        if strip_active {
            let _ = strip_root_xy_for_model(&mut anim_pose, self.pose_graph.rest_pose(), skeleton);
        }

        RedeemedTickOutput {
            pose: Some(anim_pose_to_render_pose(anim_pose)),
            world_position: self.position,
            root_motion: move_res,
            fired_events: combo_out.events,
            transitions: combo_out.transitions,
            phase: combo_out.phase,
            is_invulnerable: combo_out.is_invulnerable,
            effective_dt: eff_dt,
            hitstop_active,
            freeze_saber_trail,
            freeze_dangly,
            render_shake_offset,
        }
    }

    fn apply_transition_to_graph(&mut self, transition: &ComboTransition, catalog: &ClipMetadataCatalog) {
        match transition {
            ComboTransition::None => {}
            ComboTransition::StartAttack { clip, crossfade_s, playback_rate, strip_root_xy, .. }
            | ComboTransition::BufferedChain { to_clip: clip, crossfade_s, playback_rate, strip_root_xy, .. } => {
                self.active_evade = None;
                let pb = ClipPlayback::new(clip, false)
                    .with_rate(*playback_rate)
                    .with_strip_root_xy(*strip_root_xy);
                self.pose_graph.play_with_options(LayerSlot::FullAction, pb, *crossfade_s, None, None);
            }
            ComboTransition::EnterRecovery { recovery_clip, crossfade_s, .. } => {
                self.active_evade = None;
                let pb = ClipPlayback::new(recovery_clip, false).with_strip_root_xy(false);
                self.pose_graph.play_with_options(LayerSlot::FullAction, pb, *crossfade_s, None, None);
            }
            ComboTransition::StartEvade { clip, crossfade_s, strip_root_xy, .. } => {
                if self.combo.is_vault_evading() {
                    self.active_evade = None;
                } else {
                    self.active_evade = Some(ActiveEvadeMotion::from_clip(
                        clip,
                        catalog,
                        self.animation_scale,
                        self.evade_distance_scale,
                        self.combo.is_evade_back_fallback(),
                    ));
                }
                let pb = ClipPlayback::new(clip, false).with_strip_root_xy(*strip_root_xy);
                self.pose_graph.play_with_options(LayerSlot::FullAction, pb, *crossfade_s, None, None);
            }
            ComboTransition::FormSwitched { stance_clip, crossfade_s, .. } => {
                self.active_evade = None;
                self.pose_graph.play(LayerSlot::BaseLocomotion, stance_clip, *crossfade_s, true);
                self.pose_graph.stop(LayerSlot::FullAction, *crossfade_s);
            }
            ComboTransition::ReturnToStance { stance_clip, crossfade_s } => {
                self.active_evade = None;
                self.pose_graph.play(LayerSlot::BaseLocomotion, stance_clip, *crossfade_s, true);
                self.pose_graph.stop(LayerSlot::FullAction, *crossfade_s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Animation, Controller, Event, Game, NODE_HEADER, Node, Part};

    fn dummy(name: &str, idx: u16, parent: Option<usize>, pos: [f32; 3]) -> Node {
        Node {
            flags: NODE_HEADER,
            supernode: idx,
            name_index: idx,
            name: name.into(),
            parent,
            children: Vec::new(),
            position: pos,
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: Vec::new(),
            part: Part::None,
        }
    }

    fn make_clip(
        name: &str,
        length: f32,
        events: &[(&str, f32)],
        root_end: [f32; 3],
    ) -> Animation {
        let mut rd = dummy("rootdummy", 2, Some(1), [0.0; 3]);
        rd.controllers.push(Controller {
            kind: Controller::POSITION,
            target: 0x10,
            columns: 3,
            times: vec![0.0, length],
            values: vec![0.0, 0.0, 0.0, root_end[0], root_end[1], root_end[2]],
            packed_words: Vec::new(),
        });
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length,
            transition: 0.15,
            root: "s_female02".into(),
            node_count: 5,
            events: events.iter().map(|&(n, t)| Event { time: t, name: n.into() }).collect(),
            nodes: vec![rd],
        }
    }

    fn test_model_with_clips() -> Rc<Model> {
        let mut nodes = vec![
            dummy("s_female02", 0, None, [0.0; 3]),
            dummy("cutscenedummy", 1, Some(0), [0.0; 3]),
            dummy("rootdummy", 2, Some(1), [0.0, 0.0, 1.063]),
            dummy("torso_g", 3, Some(2), [0.0; 3]),
            dummy("pelvis_g", 4, Some(2), [0.0; 3]),
        ];
        nodes[0].children.push(1);
        nodes[1].children.push(2);
        nodes[2].children.extend([3, 4]);
        Rc::new(Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_female02".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.06,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: nodes.iter().map(|n| n.name.clone()).collect(),
            nodes,
            animations: vec![
                make_clip("g2r7", 1.3333, &[], [0.0, 0.0, 0.0]),
                make_clip(
                    "rk_juyo_l1",
                    0.90,
                    &[("hit_on", 0.36), ("hit", 0.40), ("hit_off", 0.50), ("cc:combo", 0.53)],
                    [0.0, 0.434, 0.0],
                ),
                make_clip(
                    "rk_juyo_hvy",
                    1.3333,
                    &[("hit_on", 0.60), ("hit", 0.6333), ("hit_off", 0.7333), ("cc:dodge", 0.90)],
                    [0.0, 0.5283, 0.14],
                ),
                make_clip(
                    "rk_evade_l",
                    0.60,
                    &[("evade_on", 0.10), ("evade_off", 0.4333), ("cc:dodge", 0.4667)],
                    [-1.2264, 0.0, 0.0],
                ),
            ],
        })
    }

    fn tsl_walkmesh_square_area() -> tsl_walkmesh::Area {
        // Real tsl_walkmesh::Area built with tsl_walkmesh::test_mesh (4m x 4m room, x/y in [-2, 2]).
        let wm = tsl_walkmesh::test_mesh::room(
            &[
                ([[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0]], 1),
                ([[-2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]], 1),
            ],
            |_, _| -1,
        );
        let mats = tsl_walkmesh::SurfaceMaterials::from_masks(tsl_walkmesh::MaterialMasks {
            walkable: 1 << 1,
            walk_check: 1 << 1,
            line_of_sight: 0,
            all: tsl_walkmesh::ALL_MATERIALS,
        });
        tsl_walkmesh::Area {
            rooms: vec![tsl_walkmesh::Room {
                model: tsl_formats::ResRef::new("testroom"),
                position: [0.0; 3],
                walkmesh: Some(wm),
            }],
            materials: mats,
        }
    }

    #[test]
    fn runtime_controller_unifies_combo_root_motion_tsl_walkmesh_and_coordinated_hitstop() {
        let model = test_model_with_clips();
        let chain = vec![model.clone()];
        let catalog = ClipMetadataCatalog::from_model(&model);
        let area = tsl_walkmesh_square_area();
        let walkmesh = TslWalkmeshClamp::from_area(&area);
        assert_eq!(walkmesh.walkable_face_count(), 2);
        assert_eq!(walkmesh.boundary_edge_count(), 4);

        let mut attacker = RedeemedAnimController::new(
            1,
            CombatAnimMode::Redeemed,
            &model,
            LightsaberForm::Juyo,
            WeaponWield::OneHand,
            &catalog,
        );
        let mut defender = RedeemedAnimController::new(
            2,
            CombatAnimMode::Redeemed,
            &model,
            LightsaberForm::Juyo,
            WeaponWield::OneHand,
            &catalog,
        );
        let mut shared_hitstop = HitstopCoordinator::new(CombatAnimMode::Redeemed);

        // 1. Start Juyo light opener -> step into hit@0.40s -> verify root motion + visual XY strip!
        let tr = attacker.push_input(CombatInput::LightAttack, &catalog);
        assert_eq!(tr.clip_name(), Some("rk_juyo_l1"));

        let out = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.42);
        assert!(out.fired_events.iter().any(|e| e.is_hit()));
        assert!(out.world_position.y > 0.15, "forward root motion must advance world Y: {:?}", out.world_position);

        // Visual rootdummy XY must be stripped back to rest (0, 0) while preserving Z!
        let pose = out.pose.as_ref().unwrap();
        let rd = model.find("rootdummy").unwrap();
        assert!(pose.local[rd].0.x.abs() < 1e-5);
        assert!(pose.local[rd].0.y.abs() < 1e-5);

        // 2. Trigger heavy coordinated hitstop -> BOTH attacker & defender freeze in lockstep;
        // ONLY defender shakes!
        shared_hitstop.trigger_impact(1, 2, HitstopKind::HeavyHit, Some(Vec3::Y));
        shared_hitstop.step(0.020);
        let atk_frozen = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.020);
        let def_frozen = defender.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.020);
        assert!(atk_frozen.hitstop_active && def_frozen.hitstop_active);
        assert!(atk_frozen.freeze_saber_trail && def_frozen.freeze_dangly);
        assert_eq!(atk_frozen.effective_dt, 0.0);
        assert_eq!(def_frozen.effective_dt, 0.0);
        assert_eq!(atk_frozen.render_shake_offset, Vec3::ZERO);
        assert!(def_frozen.render_shake_offset.length() > 1e-4);

        // 3. Unfreeze hitstop and advance rk_juyo_l1 into Recovery (past hit_off@0.50, cc:combo@0.53),
        // then evade-cancel left near the -X wall of the tsl-walkmesh area:
        // i-frames open on evade_on@0.10, close on evade_off@0.4333, and actor clamps inside wall (-1.65)!
        shared_hitstop.step(0.100);
        let _ = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.100);
        shared_hitstop.step(0.15);
        let _ = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.15);
        assert_eq!(attacker.combo.phase(), MovePhase::Recovery);

        attacker.set_position(Vec3::new(-1.3, 0.0, 0.0));
        let ev_tr = attacker.push_input(CombatInput::EvadeLeft, &catalog);
        assert!(matches!(ev_tr, ComboTransition::StartEvade { ref clip, cancelled_phase: MovePhase::Recovery, .. } if clip == "rk_evade_l"));

        // Step past evade_on@0.10s -> invulnerable!
        shared_hitstop.step(0.15);
        let mid_ev = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.15);
        assert!(mid_ev.is_invulnerable);

        // Step past evade_off@0.4333s -> vulnerable again & clamped safely inside tsl-walkmesh!
        shared_hitstop.step(0.40);
        let end_ev = attacker.tick_with_shared_hitstop(&model, &chain, None, &catalog, &walkmesh, &shared_hitstop, 0.40);
        assert!(!end_ev.is_invulnerable);
        assert!(end_ev.world_position.x >= -1.66, "tsl-walkmesh clamp must keep evade in bounds: {:?}", end_ev.world_position);
        assert!(walkmesh.ground_height(end_ev.world_position.x, end_ev.world_position.y).is_some());
    }

    #[test]
    fn vanilla_mode_runtime_controller_is_100_percent_noop() {
        let model = test_model_with_clips();
        let chain = vec![model.clone()];
        let catalog = ClipMetadataCatalog::from_model(&model);
        let area = tsl_walkmesh_square_area();
        let walkmesh = TslWalkmeshClamp::from_area(&area);

        let mut ctrl = RedeemedAnimController::new(
            1,
            CombatAnimMode::Vanilla,
            &model,
            LightsaberForm::Juyo,
            WeaponWield::OneHand,
            &catalog,
        );
        assert_eq!(ctrl.push_input(CombatInput::LightAttack, &catalog), ComboTransition::None);
        assert_eq!(ctrl.trigger_hitstop(1, 2, HitstopKind::HeavyHit, None), 0);
        let out = ctrl.tick(&model, &chain, None, &catalog, &walkmesh, 0.5);
        assert!(out.pose.is_none());
        assert_eq!(out.world_position, Vec3::ZERO);
        assert!(out.fired_events.is_empty());
        assert!(out.transitions.is_empty());
        assert!(!out.hitstop_active);
        assert!(!out.is_invulnerable);
    }

    #[test]
    fn evade_distance_scale_and_attack_rate_scale_respond_to_rpg_stats() {
        let model = test_model_with_clips();
        let chain = vec![model.clone()];
        let catalog = ClipMetadataCatalog::from_model(&model);
        let walkmesh = tsl_anim::UnclampedWalkmesh;

        // Baseline dodge distance (scale = 1.0) vs DEX+Force Speed boosted (scale = 2.0)
        let mut base = RedeemedAnimController::new(1, CombatAnimMode::Redeemed, &model, LightsaberForm::Juyo, WeaponWield::OneHand, &catalog);
        let mut boosted = RedeemedAnimController::new(2, CombatAnimMode::Redeemed, &model, LightsaberForm::Juyo, WeaponWield::OneHand, &catalog);
        boosted.set_evade_distance_scale(2.0);
        boosted.set_attack_rate_scale(1.30);

        base.push_input(CombatInput::EvadeLeft, &catalog);
        boosted.push_input(CombatInput::EvadeLeft, &catalog);
        let mut base_end = Vec3::ZERO;
        let mut boost_end = Vec3::ZERO;
        for _ in 0..20 {
            base_end = base.tick(&model, &chain, None, &catalog, &walkmesh, 0.03).world_position;
            boost_end = boosted.tick(&model, &chain, None, &catalog, &walkmesh, 0.03).world_position;
        }
        assert!(base_end.length() > 1.0, "base dodge should travel > 1.0 m: {base_end:?}");
        let ratio = boost_end.length() / base_end.length();
        assert!((ratio - 2.0).abs() < 0.08, "2.0x evade_distance_scale should double travel (ratio={ratio:.3})");

        // EvadeBack fallback moves backward (-Y) cleanly even when rk_evade_b is absent!
        boosted.set_position(Vec3::ZERO);
        boosted.set_facing_yaw(0.0);
        let ev_b = boosted.push_input(CombatInput::EvadeBack, &catalog);
        assert_eq!(ev_b.clip_name(), Some("rk_evade_l"));
        let mut back_pos = Vec3::ZERO;
        for _ in 0..20 {
            back_pos = boosted.tick(&model, &chain, None, &catalog, &walkmesh, 0.03).world_position;
        }
        assert!(back_pos.y < -1.5, "EvadeBack fallback must move along -Y: {back_pos:?}");
        assert!(back_pos.x.abs() < 1e-3, "EvadeBack fallback must not drift laterally: {back_pos:?}");
    }

    #[test]
    fn chained_evade_l_r_b_is_continuous_and_has_zero_post_recovery_skating() {
        // Build a test model matching the real 65-clip pack's rk_evade_l / rk_evade_r / rk_evade_b
        // (0.667s, evade_on@0.10, evade_off@0.433, cc:dodge@0.50, WITH rootdummy drift through 0.667s!).
        let mut nodes = vec![
            dummy("s_female02", 0, None, [0.0; 3]),
            dummy("cutscenedummy", 1, Some(0), [0.0; 3]),
            dummy("rootdummy", 2, Some(1), [0.0, 0.0, 1.063]),
            dummy("torso_g", 3, Some(2), [0.0; 3]),
            dummy("pelvis_g", 4, Some(2), [0.0; 3]),
        ];
        nodes[0].children.push(1);
        nodes[1].children.push(2);
        nodes[2].children.extend([3, 4]);
        let ev_events: &[(&str, f32)] = &[
            ("evade_on", 0.10),
            ("evade_off", 0.4333),
            ("cc:combo", 0.50),
            ("cc:dodge", 0.50),
        ];
        let model = Rc::new(Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_female02".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: nodes.len() as u32,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.06,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: nodes.iter().map(|n| n.name.clone()).collect(),
            nodes,
            animations: vec![
                make_clip("g2r1", 1.3333, &[], [0.0, 0.0, 0.0]),
                make_clip("rk_evade_l", 0.6667, ev_events, [-1.25, 0.0, 0.0]),
                make_clip("rk_evade_r", 0.6667, ev_events, [1.25, 0.0, 0.0]),
                make_clip("rk_evade_b", 0.6667, ev_events, [0.0, -1.20, 0.0]),
            ],
        });
        let chain = vec![model.clone()];
        let catalog = ClipMetadataCatalog::from_model(&model);
        let walkmesh = tsl_anim::UnclampedWalkmesh;
        let rd = model.find("rootdummy").unwrap();

        let mut ctrl = RedeemedAnimController::new(
            1,
            CombatAnimMode::Redeemed,
            &model,
            LightsaberForm::ShiiCho,
            WeaponWield::OneHand,
            &catalog,
        );
        // Realistic endgame Exile evade scale (~2.57 m grounded travel).
        ctrl.set_evade_distance_scale(2.57 / 1.325);
        ctrl.set_facing_yaw(0.0);

        let dt = 1.0 / 60.0;
        let mut prev_pos = ctrl.position();
        let mut max_step_m = 0.0_f32;
        let mut max_recovery_vel_mps = 0.0_f32;
        let mut max_stance_vel_mps = 0.0_f32;

        // Chain evade_l -> evade_r -> evade_b across 60 Hz steps!
        let sequence = [
            (CombatInput::EvadeLeft, "rk_evade_l"),
            (CombatInput::EvadeRight, "rk_evade_r"),
            (CombatInput::EvadeBack, "rk_evade_b"),
        ];
        for (idx, (inp, expected_clip)) in sequence.into_iter().enumerate() {
            let tr = ctrl.push_input(inp, &catalog);
            assert_eq!(tr.clip_name(), Some(expected_clip), "chained evade #{idx} must start {expected_clip}");
            let start_pos = ctrl.position();
            // Step 36 frames (0.60 s: covers anticipation 0..0.10, active dash 0.10..0.433, and recovery 0.433..0.60!).
            // For the last evade (`evade_b`), step 55 frames (0.917 s) to run all the way into stance!
            let frames = if idx + 1 == sequence.len() { 55 } else { 36 };
            for f in 0..frames {
                let out = ctrl.tick(&model, &chain, None, &catalog, &walkmesh, dt);
                let step = (out.world_position - prev_pos).truncate().length();
                let vel = step / dt;
                max_step_m = max_step_m.max(step);
                assert!(
                    step <= 0.25,
                    "evade {expected_clip} frame {f} jumped {step:.4}m (> 0.25m teleport limit!)"
                );
                // After evade_off (0.433s = frame 26; allow 1-frame boundary settle -> frame >= 28):
                // velocity MUST be < 0.05 m/s (zero post-stand skating!).
                if f >= 28 && out.phase == MovePhase::Recovery {
                    max_recovery_vel_mps = max_recovery_vel_mps.max(vel);
                    assert!(
                        vel < 0.05,
                        "post-evade_off skating detected on {expected_clip} frame {f}: {vel:.4} m/s"
                    );
                }
                if out.phase == MovePhase::Stance {
                    max_stance_vel_mps = max_stance_vel_mps.max(vel);
                    assert!(
                        vel < 0.05,
                        "post-evade stance skating detected on {expected_clip} frame {f}: {vel:.4} m/s"
                    );
                }
                // Visual rootdummy XY must stay strictly stripped to rest (0, 0) on every frame!
                if let Some(pose) = &out.pose {
                    assert!(pose.local[rd].0.x.abs() < 1e-4, "rootdummy X leaked on {expected_clip} f{f}");
                    assert!(pose.local[rd].0.y.abs() < 1e-4, "rootdummy Y leaked on {expected_clip} f{f}");
                }
                prev_pos = out.world_position;
            }
            let travel = (ctrl.position() - start_pos).truncate().length();
            assert!(
                (1.80..=2.95).contains(&travel),
                "evade {expected_clip} travel must be grounded & athletic (1.80..=2.95m), got {travel:.3}m"
            );
        }
        assert!(max_step_m <= 0.25, "max single-frame step across chained evades was {max_step_m:.4}m");
        assert!(max_recovery_vel_mps < 0.05, "max recovery velocity was {max_recovery_vel_mps:.4} m/s");
        assert!(max_stance_vel_mps < 0.05, "max post-evade stance velocity was {max_stance_vel_mps:.4} m/s");
    }
}
