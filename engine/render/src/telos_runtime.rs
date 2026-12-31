//! Unified live runtime integration for the Telos IV Overhaul (`231tel` / `233tel` Surface +
//! `232tel` Military Base):
//!
//! - **GPU Ocean Ripple Bridge:** Forwards `Scene::drain_water_ripples()` (footstep wading ripples)
//!   and `SwoopDrivebyState::drain_water_ripples()` (repulsor hover wakes) into
//!   `tsl_render::telos_surface::{push_water_ripple_aged, push_swoop_wake}` every frame.
//! - **Telos Surface (`231tel` / `233tel`):** Drives `TelosMercTacticsController` +
//!   `SwoopDrivebyState` connected 1:1 via `LiveSwoopMountBridge`, dispatching crossfire/kiting
//!   locomotion, visual + mechanical close-range weapon swaps, SoundSet callouts, sentry alarm
//!   runs, Droid Master war-droid buffs, swoop strafing runs, Force Push/Stun dismounts, and
//!   quest-safe death syncs.
//! - **Telos Military Base (`232tel`):** Drives `TelosBaseDeathtrapState` (8 gas chambers / 36
//!   `G_T_TRAP012` nozzles synced to `Security` terminal, `232TEL_Reactor` multi-stage power-up
//!   awakening respecting `TermB1`/`TermSA`, turret/droid crossfire) + `TelosTankBossState`
//!   (`DrdTank` reinforced HP/AC/DR, Overcharge Short-Circuit Stagger, Enraged Overdrive,
//!   sweeping flamethrower, infinite telegraphed grenades, ground-stomp shockwave, twin shoulder
//!   rapid-fire turrets, and 1:1 `SyncBossDeath` protecting `tr_shuttle.ncs`).

use std::collections::{HashMap, HashSet};

use glam::Vec3;
use tsl_nwscript::commands::{INVALID, globals, locals};
use tsl_nwscript::vm::Value;
use tsl_render::camera::Camera;
use tsl_render::effects::FrameEffects;
use tsl_render::faction_reputation::{
    FactionSnapshot, evaluate_resonances, persist_active_resonances, snapshot_from_runner,
};
use tsl_render::follow::shake_ms;
use tsl_render::planetary_lighting::vanilla_lighting_override_disabled;
use tsl_render::player_speeder::{
    PartySpeederState, SpeederCombatAction, SpeederCompanionSnap, SpeederDialogueContext,
    SpeederEvent, SpeederHostileSnap, SpeederInteractKind, SpeederSimEvent, SpeederUpdateContext,
    WreckSalvageSpot, build_baodur_speeder_dlg, is_telos_surface_speeder_module,
};
use tsl_render::dantooine_korriban_env::{self, DantooineKorribanEnvState};
use tsl_render::dxun_onderon_env::{self, DxunOnderonEnvState};
use tsl_render::malachor_emperor_env::{self, MalachorEmperorEnvState};
use tsl_render::nar_shaddaa_env::{self, NarShaddaaEnvState};
use tsl_render::peragus_atmosphere::{self, PeragusAtmosphereState};
use tsl_render::polar_academy::{self, PolarAcademyState};
use tsl_render::telos_ascent_skybox::{self, TelosAscentAtmosphereState};
use tsl_render::scene::Scene;
use tsl_render::sound_calls::{self, Call};
use tsl_render::swoop_driveby::{
    SwoopCreatureSnap, SwoopDrivebyState, SwoopFinisherExecution, SwoopFinisherPrompt,
    SwoopPartyMemberSnap, SwoopRamTelegraph, SwoopSimSyncEvent, SwoopUpdateContext,
};
use tsl_render::telos_base_deathtrap::{
    AirlockDoorInput, AlertSeverity, BaseDeathtrapAction, BaseDeathtrapContext,
    BaseDefenseUnitInput, GLOBAL_232_REACTOR, GLOBAL_232_TURRETS_A, LOCAL_SECURITY_GAS_OFF,
    PartyMemberInput, TAG_GAS_VENT_TRAP, TelosBaseDeathtrapState,
};
use tsl_render::telos_merc_ai::{
    AreaWalkmeshAdapter, DroidMasterBuffOrder, ForceInterruptFlags, MAX_PENDING_STAGGER_EVENTS,
    MercWeaponLoadout, ParkedSwoopSlot, SentryDroidDirective, SwoopMountBridge,
    TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S, TelosMercConfig, TelosMercTacticsController,
    TelosStaggerThreat, TelosStaggerThreatPhase, apply_sim_tactical_directive,
    collect_sim_battlefield_with_locks, is_telos_surface_tactical_module, telos_roster,
};
use tsl_render::telos_surface;
use tsl_render::telos_tank_boss::{
    TankBossAction, TankBossSimInput, TankDamageKind, TankPartyTarget, TelosTankBossState,
};
use tsl_render::telos_tank_golem_narrative::{
    DLG_EPIPHANY_BASE, DLG_EPIPHANY_KREIA, DLG_EPIPHANY_SURFACE, DLG_KREIA_EXT_MEDITATE,
    DLG_KREIA_GOLEM_POST, DLG_TELOS_GOLEM_75, EpiphanySource, ExileNarrativeStats,
    TelosGolemNarrativeState, build_epiphany_dlg, build_golem_cutscene_dlg,
    build_kreia_confrontation_dlg, build_kreia_meditation_dlg, is_epiphany_claimed,
    is_kreia_active_and_conscious, register_all_golem_narrative_dlgs,
};
use tsl_render::vfx::{On, Request as VfxRequest};
use tsl_render::window::{
    RedeemedCreatureStunEvent, RedeemedForcePushEvent, RedeemedPlayerCombatFlags,
    RedeemedSimHitEvent, TelosLiveHudContext,
};
use tsl_sim::area::Thing;
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

/// 1:1 `SwoopMountBridge` linking `TelosMercTacticsController` to `SwoopDrivebyState`.
struct LiveSwoopMountBridge<'a> {
    swoop: &'a mut SwoopDrivebyState,
    scene: &'a mut Scene,
}

impl SwoopMountBridge for LiveSwoopMountBridge<'_> {
    fn available_parked_swoops(&self) -> Vec<ParkedSwoopSlot> {
        self.swoop
            .available_parked_swoops()
            .into_iter()
            .map(|r| ParkedSwoopSlot {
                bike_index: r.bike_index,
                placeable_inst: r.placeable_inst,
                position: r.position,
                facing: r.facing,
            })
            .collect()
    }

    fn is_creature_mounted(&self, sim_id: u32) -> bool {
        self.swoop.is_creature_mounted(sim_id)
    }

    fn try_request_mount(
        &mut self,
        sim_id: u32,
        creature_inst: usize,
        bike_index: usize,
        creature_pos: Vec3,
    ) -> bool {
        self.swoop
            .try_request_mount(sim_id, creature_inst, bike_index, creature_pos, self.scene)
    }
}

/// Tactical floating alert queued for `PlayUi` HUD presentation (`(text, color_rgb, duration_s)`).
#[derive(Clone, Debug)]
pub struct TelosHudNotice {
    pub text: String,
    pub color: [f32; 3],
    pub duration_s: f32,
}

/// Owns all live Telos Surface (`231tel`/`233tel`), Military Base (`232tel`), and
/// galaxy-wide Faction Reputation / Awakened Golem Narrative controllers.
pub struct TelosOverhaulRuntime {
    active_module: String,
    merc_ctrl: TelosMercTacticsController,
    merc_loadouts: HashMap<u32, MercWeaponLoadout>,
    merc_boss_tuned: HashSet<u32>,
    swoop_driveby: SwoopDrivebyState,
    party_speeder: PartySpeederState,
    speeder_dlg_running: bool,
    speeder_extra_colliders: Vec<([f32; 3], [f32; 3], f32)>,
    pending_speeder_combat_actions: Vec<SpeederCombatAction>,
    cached_finisher_prompt: Option<SwoopFinisherPrompt>,
    cached_ram_telegraph: Option<SwoopRamTelegraph>,
    cached_speeder_interact: Option<tsl_render::player_speeder::SpeederInteractPrompt>,
    base_deathtrap: TelosBaseDeathtrapState,
    saw_gas_trap_triggers: bool,
    tank_boss: TelosTankBossState,
    golem_narrative: TelosGolemNarrativeState,
    golem_cutscene_dlg_running: bool,
    golem_defeat_dlg_running: bool,
    polar_academy: Option<PolarAcademyState>,
    peragus_atmosphere: Option<PeragusAtmosphereState>,
    nar_shaddaa_env: Option<NarShaddaaEnvState>,
    telos_ascent: Option<TelosAscentAtmosphereState>,
    dxun_onderon: Option<DxunOnderonEnvState>,
    dantooine_korriban: Option<DantooineKorribanEnvState>,
    malachor_emperor: Option<MalachorEmperorEnvState>,
    bound_tank_sim_id: Option<u32>,
    faction_sync_accum_s: f32,
    faction_seeded: bool,
    last_in_dialog: bool,
    last_faction_snapshot: Option<FactionSnapshot>,
    prev_hp_by_sim_id: HashMap<u32, i32>,
    prev_stunned_ids: HashSet<u32>,
    camera_pos: Vec3,
    player_flags: RedeemedPlayerCombatFlags,
    pending_kills: Vec<u32>,
    pending_notices: Vec<TelosHudNotice>,
    pending_stagger_threats: Vec<TelosStaggerThreat>,
    placeables_dirty: bool,
}

impl Default for TelosOverhaulRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl TelosOverhaulRuntime {
    pub fn new() -> Self {
        Self {
            active_module: String::new(),
            merc_ctrl: TelosMercTacticsController::new(TelosMercConfig::default()),
            merc_loadouts: HashMap::new(),
            merc_boss_tuned: HashSet::new(),
            swoop_driveby: SwoopDrivebyState::new(),
            party_speeder: PartySpeederState::new(),
            speeder_dlg_running: false,
            speeder_extra_colliders: Vec::new(),
            pending_speeder_combat_actions: Vec::new(),
            cached_finisher_prompt: None,
            cached_ram_telegraph: None,
            cached_speeder_interact: None,
            base_deathtrap: TelosBaseDeathtrapState::new(),
            saw_gas_trap_triggers: false,
            tank_boss: TelosTankBossState::new(),
            golem_narrative: TelosGolemNarrativeState::new(),
            golem_cutscene_dlg_running: false,
            golem_defeat_dlg_running: false,
            polar_academy: None,
            peragus_atmosphere: None,
            nar_shaddaa_env: None,
            telos_ascent: None,
            dxun_onderon: None,
            dantooine_korriban: None,
            malachor_emperor: None,
            bound_tank_sim_id: None,
            faction_sync_accum_s: 0.0,
            faction_seeded: false,
            last_in_dialog: false,
            last_faction_snapshot: None,
            prev_hp_by_sim_id: HashMap::new(),
            prev_stunned_ids: HashSet::new(),
            camera_pos: Vec3::ZERO,
            player_flags: RedeemedPlayerCombatFlags::default(),
            pending_kills: Vec::new(),
            pending_notices: Vec::new(),
            pending_stagger_threats: Vec::new(),
            placeables_dirty: false,
        }
    }

    pub fn take_placeables_dirty(&mut self) -> bool {
        std::mem::take(&mut self.placeables_dirty)
    }

    /// Resets all module-scoped Telos subsystems on module leave / load.
    pub fn reset_for_module_leave(&mut self, scene: Option<&mut Scene>) {
        if let Some(sc) = scene {
            self.swoop_driveby.shutdown(sc);
            self.party_speeder.shutdown(sc);
        }
        self.active_module.clear();
        self.merc_ctrl.reset();
        self.merc_loadouts.clear();
        self.merc_boss_tuned.clear();
        self.speeder_dlg_running = false;
        self.speeder_extra_colliders.clear();
        self.pending_speeder_combat_actions.clear();
        self.cached_finisher_prompt = None;
        self.cached_ram_telegraph = None;
        self.cached_speeder_interact = None;
        self.base_deathtrap.reset();
        self.saw_gas_trap_triggers = false;
        self.tank_boss.reset();
        self.golem_cutscene_dlg_running = false;
        self.golem_defeat_dlg_running = false;
        self.polar_academy = None;
        self.peragus_atmosphere = None;
        self.nar_shaddaa_env = None;
        self.telos_ascent = None;
        self.dxun_onderon = None;
        self.dantooine_korriban = None;
        self.malachor_emperor = None;
        self.bound_tank_sim_id = None;
        self.faction_sync_accum_s = 0.0;
        // Preserve `self.faction_seeded` across module transitions so previously seeded standings
        // never re-suppress or re-spam after crossing area loads!
        self.last_in_dialog = false;
        self.prev_hp_by_sim_id.clear();
        self.prev_stunned_ids.clear();
        self.pending_kills.clear();
        self.pending_notices.clear();
        let _ = self.take_pending_stagger_threats();
        self.placeables_dirty = false;
    }

    pub fn live_hud_context(&self) -> TelosLiveHudContext {
        TelosLiveHudContext {
            swoop_finisher_prompt: self.cached_finisher_prompt.clone(),
            swoop_ram_telegraph: self.cached_ram_telegraph,
            speeder_hud: self
                .party_speeder
                .is_enabled()
                .then(|| self.party_speeder.hud_snapshot()),
            speeder_mounted: self.party_speeder.is_mounted(),
            speeder_interact_prompt: self.cached_speeder_interact.clone(),
            speeder_rider_pose: self.party_speeder.mounted_rider_pose(),
        }
    }

    pub fn take_speeder_combat_actions(&mut self) -> Vec<SpeederCombatAction> {
        std::mem::take(&mut self.pending_speeder_combat_actions)
    }

    pub fn apply_golem_vision(&mut self, fx: &mut FrameEffects, camera: &mut Camera) {
        let vis = self.golem_narrative.vision_state();
        if vis.active {
            vis.apply_to_frame_effects(fx);
            if vis.pov_camera_active {
                let pos = vis.pov_eye;
                let tgt = vis.pov_target;
                camera.position = pos;
                let dir = (tgt - pos).normalize_or_zero();
                if dir.length_squared() > 1e-4 {
                    camera.yaw = dir.y.atan2(dir.x);
                    camera.pitch = dir.z.clamp(-0.98, 0.98).asin();
                }
            }
        }
    }

    pub fn execute_ground_finisher(
        &mut self,
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
    ) -> Option<SwoopFinisherExecution> {
        let exile_pos = runner
            .creature_of(pc_id)
            .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
        let exec = self.swoop_driveby.try_execute_ground_finisher(exile_pos, scene)?;
        self.dispatch_swoop_sim_events(runner, scene);
        self.cached_finisher_prompt = self.swoop_driveby.active_finisher_prompt(exile_pos);
        Some(exec)
    }

    pub fn on_speeder_interact(
        &mut self,
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) -> bool {
        if !self.party_speeder.is_enabled() {
            return false;
        }
        let exile_pos = runner
            .creature_of(pc_id)
            .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
        let exile_inst = instance_of(pc_id);
        let solid_obstacles = runner
            .server
            .area
            .as_ref()
            .map(tsl_render::window::extract_solid_placeable_obstacles)
            .unwrap_or_default();
        if self.party_speeder.is_mounted() {
            let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
            let _ = self.party_speeder.toggle_mount(
                pc_id,
                exile_inst,
                exile_pos,
                scene,
                wm,
                &self.speeder_extra_colliders,
                &solid_obstacles,
            );
            self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
            return true;
        }
        let Some(prompt) = self.party_speeder.nearest_interact_prompt(exile_pos) else {
            return false;
        };
        match prompt.kind {
            SpeederInteractKind::SalvageEnemyWreck(_) => {
                if let Some(bike_idx) = self.party_speeder.try_salvage_wreck(exile_pos, Some(runner)) {
                    let _ = self.swoop_driveby.claim_wreck_salvage(bike_idx);
                    self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
                    return true;
                }
                false
            }
            SpeederInteractKind::InspectBrokenSpeeder | SpeederInteractKind::RepairScavengedSpeeder => {
                let dctx = SpeederDialogueContext::from_runner(runner);
                let dlg = build_baodur_speeder_dlg(&dctx);
                runner
                    .server
                    .dialogue
                    .register_custom_dlg("pr_baodur_spdr", dlg);
                let _ = runner.engine_call(
                    "ActionStartConversation",
                    &[
                        Value::Object(pc_id),
                        Value::String("pr_baodur_spdr".into()),
                        Value::Int(0),
                        Value::Int(0),
                        Value::Int(1),
                    ],
                    pc_id,
                );
                self.speeder_dlg_running = true;
                true
            }
            SpeederInteractKind::FieldPatchDisabledSpeeder => {
                let dctx = SpeederDialogueContext::from_runner(runner);
                let ok = self
                    .party_speeder
                    .field_repair_disabled(dctx.baodur_in_party, dctx.party_best_repair);
                self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
                ok
            }
            SpeederInteractKind::MountSpeeder => {
                let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
                let ok = self.party_speeder.toggle_mount(
                    pc_id,
                    exile_inst,
                    exile_pos,
                    scene,
                    wm,
                    &self.speeder_extra_colliders,
                    &solid_obstacles,
                );
                self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
                ok
            }
        }
    }

    pub fn set_view_state(&mut self, camera_pos: Vec3, flags: RedeemedPlayerCombatFlags) {
        self.camera_pos = camera_pos;
        self.player_flags = flags;
    }

    pub fn is_creature_mounted(&self, sim_id: u32) -> bool {
        self.swoop_driveby.is_creature_mounted(sim_id)
    }

    pub fn nearest_mounted_swoop_pos(&self, from: Vec3) -> Option<Vec3> {
        self.swoop_driveby.nearest_mounted_swoop_pos(from)
    }

    /// Returns `true` when `sim_id` is the live `DrdTank` boss currently governed by `TelosTankBossState`.
    pub fn is_bound_tank_boss(&self, sim_id: u32) -> bool {
        self.bound_tank_sim_id == Some(sim_id) && self.tank_boss.hp() > 0
    }

    /// Returns all live `sim_id`s whose 3D transform/attacks are authoritatively driven by
    /// `SwoopDrivebyState` (mounted swoop riders) or `TelosTankBossState` (`232tel` `DrdTank`),
    /// so `RedeemedPlaytest` keeps them lock-on/damage/Force-Push-targetable without overwriting
    /// their saddle flight transforms or multi-phase boss poses!
    pub fn externally_piloted_sim_ids(&self) -> Vec<u32> {
        let mut ids = self.swoop_driveby.mounted_sim_ids();
        if let Some(tid) = self.bound_tank_sim_id
            && self.tank_boss.hp() > 0
            && !ids.contains(&tid)
        {
            ids.push(tid);
        }
        ids
    }

    pub fn take_pending_kills(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pending_kills)
    }

    pub fn take_pending_notices(&mut self) -> Vec<TelosHudNotice> {
        std::mem::take(&mut self.pending_notices)
    }

    /// Drains unresolved `Impact`-phase Telos stagger threats queued for authoritative d20 saving
    /// throw resolution in `RedeemedPlaytest` / `tsl_rules::stagger` (never pre-arms cooldowns).
    pub fn take_pending_stagger_threats(&mut self) -> Vec<TelosStaggerThreat> {
        std::mem::take(&mut self.pending_stagger_threats)
    }

    /// Mirrors a confirmed failed-save anti-stunlock immunity cooldown (`>= 3.5 s`) across BOTH
    /// `TelosMercTacticsController` and `SwoopDrivebyState`.
    pub fn record_confirmed_stagger_cooldown(&mut self, target_sim_id: u32, cooldown_s: f32) {
        self.merc_ctrl
            .record_target_stagger_cooldown(target_sim_id, cooldown_s);
        self.swoop_driveby
            .record_target_stagger_cooldown(target_sim_id, cooldown_s);
    }

    /// Main per-frame tick called from `PlaySim::frame`.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        dt: f32,
        runner: &mut Runner,
        pc_id: u32,
        redeemed_live_active: bool,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        // 1. Always bridge footstep shallow-water ripples -> GPU ocean shader (`telos_surface.rs`)!
        for r in scene.drain_water_ripples() {
            telos_surface::push_water_ripple_aged(r.world_xy, r.age_s, r.time_s, r.strength);
        }

        if vanilla_lighting_override_disabled() {
            return;
        }

        let module = runner.server.module.name.trim().to_ascii_lowercase();
        if module.is_empty() {
            return;
        }
        if self.active_module != module {
            self.reset_for_module_leave(Some(scene));
            self.active_module = module.clone();
            register_all_golem_narrative_dlgs(runner);
            self.ensure_golem_epiphany_and_meditation_hooks(runner, &module);
            self.golem_narrative.sync_from_runner(runner);
            self.sync_factions_and_resonances(runner);
            if polar_academy::is_polar_academy_module(&module) {
                self.polar_academy = Some(polar_academy::apply_polar_academy_atmosphere(scene));
            }
            if peragus_atmosphere::is_peragus_harbinger_module(&module) {
                self.peragus_atmosphere = Some(peragus_atmosphere::apply_peragus_atmosphere(scene));
            }
            if nar_shaddaa_env::is_nar_shaddaa_env_module(&module) {
                self.nar_shaddaa_env = Some(nar_shaddaa_env::apply_nar_shaddaa_env(scene));
            }
            if module == "003ebo" {
                let ascent_active = is_telos_ascent_live(runner, &module);
                self.telos_ascent = Some(telos_ascent_skybox::apply_telos_ascent_atmosphere(
                    scene,
                    ascent_active,
                ));
            }
            if dxun_onderon_env::is_dxun_onderon_env_module(&module) {
                self.dxun_onderon = Some(dxun_onderon_env::apply_dxun_onderon_env(scene));
            }
            if dantooine_korriban_env::is_dantooine_korriban_module(&module) {
                self.dantooine_korriban =
                    Some(dantooine_korriban_env::apply_dantooine_korriban_env(scene));
            }
            if malachor_emperor_env::is_malachor_emperor_module(&module) {
                self.malachor_emperor =
                    Some(malachor_emperor_env::apply_malachor_emperor_env(scene));
            }
            if is_telos_surface_tactical_module(&module) {
                self.swoop_driveby.init_for_module(&module, scene);
            }
            if is_telos_surface_speeder_module(&module) {
                self.speeder_extra_colliders =
                    tsl_render::env_overhaul::load_room_replacement_colliders_for_scene(scene);
                self.party_speeder
                    .set_water_level_z(telos_surface::water_level_z());
                let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
                self.party_speeder
                    .init_for_module(&module, Some(runner), scene, wm);
            }
        }

        if let Some(pa) = self.polar_academy.as_mut() {
            polar_academy::update_polar_academy(pa, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(per) = self.peragus_atmosphere.as_mut() {
            peragus_atmosphere::update_peragus_atmosphere(per, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(nar) = self.nar_shaddaa_env.as_mut() {
            nar_shaddaa_env::update_nar_shaddaa_env(nar, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(ascent) = self.telos_ascent.as_mut() {
            let ascent_active = is_telos_ascent_live(runner, &module);
            telos_ascent_skybox::sync_telos_ascent_atmosphere(ascent, scene, ascent_active);
            telos_ascent_skybox::update_telos_ascent_atmosphere(ascent, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(dxn) = self.dxun_onderon.as_mut() {
            dxun_onderon_env::update_dxun_onderon_env(dxn, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(dk) = self.dantooine_korriban.as_mut() {
            dantooine_korriban_env::update_dantooine_korriban_env(dk, scene, dt.clamp(0.0, 0.1));
        }
        if let Some(mal) = self.malachor_emperor.as_mut() {
            let emp_active = is_malachor_emperor_threshold_live(runner);
            malachor_emperor_env::set_emperor_threshold_active(mal, scene, emp_active);
            malachor_emperor_env::update_malachor_emperor_env(mal, scene, dt.clamp(0.0, 0.1));
        }

        let in_dialog = runner.server.dialogue.gui_state != 0
            || (runner.server.dialogue.gui_owner != 0
                && runner.server.dialogue.gui_owner != INVALID);
        let dialog_just_closed = self.last_in_dialog && !in_dialog;
        self.last_in_dialog = in_dialog;

        // Sync 12-faction reputation standings & Force Sight x G0-T0 Resonance on dialogue close & every 3s.
        self.faction_sync_accum_s += dt.clamp(0.0, 0.25);
        if dialog_just_closed || self.faction_sync_accum_s >= 3.0 {
            self.faction_sync_accum_s = 0.0;
            self.sync_factions_and_resonances(runner);
        }

        // Sync speeder state strictly from persistent `PR_TEL_SPEEDER_ST`/`FL` globals mutated by
        // actual `pr_spdr_*` dialogue scripts (Escape or "Leave" causes ZERO repair / ZERO Influence!).
        if dialog_just_closed && self.speeder_dlg_running {
            self.speeder_dlg_running = false;
            self.party_speeder.sync_from_runner(runner);
            self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
        }

        // Resume `232tel` Tank Droid boss cleanly into Honor-Awakened combat once 75% cutscene closes.
        // Early Force Sight is ONLY granted if the player clicked `[Intelligence 16]` firing `pr_glm_fsight`
        // (pressing Escape returns `early_sight == false` with ZERO free Force Sight!).
        if dialog_just_closed && self.golem_cutscene_dlg_running {
            self.golem_cutscene_dlg_running = false;
            let early_sight = self.golem_narrative.finalize_golem_cutscene_exit(runner);
            if early_sight {
                self.pending_notices.push(TelosHudNotice {
                    text: "FORCE SIGHT AWAKENED [INT 16]".to_string(),
                    color: [0.68, 0.48, 1.0],
                    duration_s: 4.0,
                });
            }
            let resume_actions = self
                .tank_boss
                .resume_from_awakened_cutscene(early_sight, scene);
            self.dispatch_tank_actions(&resume_actions, runner, pc_id, scene, instance_of);
        }
        if dialog_just_closed && self.golem_defeat_dlg_running {
            self.golem_defeat_dlg_running = false;
            self.golem_narrative.finalize_kreia_confrontation_exit(runner);
        }
        self.golem_narrative.step_vision(dt.clamp(0.0, 0.1));

        // 2. Telos Surface Exterior (`231tel` / `233tel`): Mercenary Tactics + Swoop Drive-Bys!
        if is_telos_surface_tactical_module(&module) {
            self.tick_telos_surface(
                dt,
                &module,
                in_dialog,
                runner,
                pc_id,
                redeemed_live_active,
                scene,
                instance_of,
            );
            return;
        }

        // 3. Telos Military Base (`232tel`): HK-50 Deathtrap Facility + Tank Droid Boss!
        if TelosBaseDeathtrapState::is_telos_military_base(&module) {
            self.tick_telos_military_base(
                dt,
                &module,
                in_dialog,
                runner,
                pc_id,
                redeemed_live_active,
                scene,
                instance_of,
            );
        }
    }

    // ------------------------------------------------------------------------
    // Redeemed Action Combat Direct Event Handlers
    // ------------------------------------------------------------------------

    pub fn on_redeemed_sim_hit(
        &mut self,
        hit: RedeemedSimHitEvent,
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        if vanilla_lighting_override_disabled() {
            return;
        }
        let module = runner.server.module.name.trim().to_ascii_lowercase();

        // Forward-Dodge `X` light lunge locks retreating mercenaries out of backpedaling (`2.6 s`)!
        if hit.forward_dodge_light && is_telos_surface_tactical_module(&module) {
            let _ = self.merc_ctrl.on_forward_dodge_light_hit(hit.sim_id);
        }

        // Mounted swoop mercenary reactivity (sparks, wobble, heavy-hit dismount, fiery crash!)
        if self.swoop_driveby.is_creature_mounted(hit.sim_id) {
            let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
            let _ = self.swoop_driveby.on_creature_damaged(
                hit.sim_id,
                hit.raw_damage,
                hit.from_pos,
                hit.new_hp,
                hit.max_hp,
                scene,
                wm,
            );
            self.dispatch_swoop_sim_events(runner, scene);
        }

        // `232tel` Tank Droid (`DrdTank`) authoritative armor DR, Overcharge Stagger, Enrage & Death!
        if TelosBaseDeathtrapState::is_telos_military_base(&module)
            && self.is_tank_droid_sim_id(runner, hit.sim_id, scene, instance_of)
        {
            self.bound_tank_sim_id = Some(hit.sim_id);
            let (_, actions) =
                self.tank_boss
                    .on_damaged(hit.raw_damage, hit.kind, hit.from_pos, scene);
            self.dispatch_tank_actions(&actions, runner, pc_id, scene, instance_of);
        }
    }

    pub fn on_redeemed_force_push(
        &mut self,
        push: RedeemedForcePushEvent,
        runner: &mut Runner,
        scene: &mut Scene,
    ) {
        if vanilla_lighting_override_disabled() || !self.swoop_driveby.is_enabled() {
            return;
        }
        let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
        let knocked = self.swoop_driveby.on_force_push(
            push.origin,
            push.forward,
            push.radius,
            push.cone_cos,
            push.force_strength,
            scene,
            wm,
        );
        if !knocked.is_empty() {
            self.dispatch_swoop_sim_events(runner, scene);
        }
    }

    pub fn on_redeemed_creature_stun(
        &mut self,
        stun: RedeemedCreatureStunEvent,
        runner: &mut Runner,
        scene: &mut Scene,
    ) {
        if vanilla_lighting_override_disabled() {
            return;
        }
        self.record_confirmed_stagger_cooldown(
            stun.sim_id,
            stun.duration_s.max(TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S),
        );
        if !self.swoop_driveby.is_enabled() {
            return;
        }
        let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
        if self
            .swoop_driveby
            .on_creature_stunned(stun.sim_id, stun.duration_s, scene, wm)
        {
            self.dispatch_swoop_sim_events(runner, scene);
        }
    }

    // ------------------------------------------------------------------------
    // Telos Surface (`231tel` / `233tel`) Tick: Merc Tactics + Swoop Drive-Bys
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn tick_telos_surface(
        &mut self,
        dt: f32,
        module: &str,
        in_dialog: bool,
        runner: &mut Runner,
        pc_id: u32,
        redeemed_live_active: bool,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        // 1. Collect live battlefield snapshot (mercs, sentries, party, active mines) with live backpedal locks!
        let snap = collect_sim_battlefield_with_locks(
            runner,
            module,
            |id| instance_of(id),
            |id| self.merc_ctrl.backpedal_lock_remaining(id),
        );

        // 2. Classic-mode observer: forward sim HP drops & Force Stun on mounted swoop riders!
        if !redeemed_live_active && !in_dialog {
            let mounted = self.swoop_driveby.mounted_sim_ids();
            let pc_pos = runner
                .creature_of(pc_id)
                .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
            for sid in mounted {
                if let Some(c) = runner.creature_of(sid) {
                    let cur_hp = c.data.object.current_hit_points() as i32;
                    let max_hp = (c.data.object.max_hp as i32).max(cur_hp).max(1);
                    let prev = self.prev_hp_by_sim_id.insert(sid, cur_hp).unwrap_or(cur_hp);
                    if cur_hp < prev {
                        let dmg = (prev - cur_hp).max(1);
                        let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
                        let _ = self.swoop_driveby.on_creature_damaged(
                            sid, dmg, pc_pos, cur_hp, max_hp, scene, wm,
                        );
                    }
                    let interrupts = ForceInterruptFlags::from_sim_creature(runner, sid);
                    let stunned_now = interrupts.is_interrupted();
                    if stunned_now && self.prev_stunned_ids.insert(sid) {
                        let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
                        let _ = self.swoop_driveby.on_creature_stunned(sid, 2.0, scene, wm);
                    } else if !stunned_now {
                        self.prev_stunned_ids.remove(&sid);
                    }
                }
            }
        }

        // 3. Run escalating Military Mercenary Tactics with live 1:1 SwoopMountBridge!
        let tick_res = if let Some(area) = runner.server.area.as_ref() {
            let wm = AreaWalkmeshAdapter::new(&area.walkmesh).with_deep_water(
                module
                    .eq_ignore_ascii_case("231tel")
                    .then_some(telos_roster::TEL231_DEEP_OCEAN_MIN_Y),
                None,
                &[],
            );
            let mut bridge = LiveSwoopMountBridge {
                swoop: &mut self.swoop_driveby,
                scene,
            };
            self.merc_ctrl.tick_campaign(
                module,
                in_dialog,
                dt,
                &snap.mercs,
                &snap.sentries,
                snap.minefield_ridge.as_ref(),
                &snap.party,
                &wm,
                &mut bridge,
            )
        } else {
            Default::default()
        };

        // 4. Dispatch merc tactical directives (crossfire, kiting, visual + mechanical weapon swaps, callouts).
        for directive in &tick_res.directives {
            let loadout = self.merc_loadouts.entry(directive.sim_id).or_insert_with(|| {
                runner
                    .creature_of(directive.sim_id)
                    .map(|c| MercWeaponLoadout::from_sim_creature(&c.data, directive.role))
                    .unwrap_or_else(|| MercWeaponLoadout::for_role(directive.role, 20, 1))
            });
            let _ = apply_sim_tactical_directive(runner, scene, directive, loadout, dt);

            // Apply boss/elite tuning once upon live combat engagement (strictly post-hostility!).
            if let Some(tuning) = directive.boss_tuning
                && !directive.suppress_ground_ai
                && directive.aim_target_id.is_some()
                && self.merc_boss_tuned.insert(directive.sim_id)
                && let Some(Thing::Creature(cr)) = runner
                    .server
                    .area
                    .as_mut()
                    .and_then(|a| a.objects.get_mut(&ObjectId(directive.sim_id)))
            {
                let cur = cr.data.object.current_hit_points() as i32;
                let base_max = (cr.data.object.max_hp as i32).max(cur).max(1);
                let boosted = ((base_max as f32) * tuning.hp_scale_mult).round() as i32;
                if boosted > base_max {
                    let delta = boosted - base_max;
                    cr.data.object.max_hp = boosted.clamp(1, i32::from(i16::MAX)) as u32;
                    cr.data.object.current_hp = (cur + delta).clamp(1, boosted) as u32;
                    cr.data.current_hit_points_read = (cur + delta).clamp(1, boosted) as i16;
                }
                cr.data.stats.natural_ac =
                    cr.data.stats.natural_ac.saturating_add(tuning.ac_bonus.max(0) as u8);
            }
            if directive.boss_phase_shift_triggered {
                self.pending_notices.push(TelosHudNotice {
                    text: "MERCENARY COMMANDER SURGE!".to_string(),
                    color: [1.0, 0.52, 0.22],
                    duration_s: 3.0,
                });
            }
        }

        // 5. Dispatch Sentry Droid alarm flee directives (`231_D_SentryCut`, `231_D_SentryB`, `233_D_SentryD`).
        for sd in &tick_res.sentry_directives {
            self.apply_sentry_directive(runner, sd, dt);
        }

        // 6. Dispatch Droid Master (`233_mercdm`) War Droid Overdrive buff orders!
        for buff in &tick_res.droid_buff_orders {
            self.apply_droid_master_buff(runner, scene, buff, instance_of);
        }

        // 7. Build live `SwoopUpdateContext` & tick + render Swoop Bike Drive-Bys!
        let swoop_ctx =
            self.build_swoop_context(module, in_dialog, runner, pc_id, scene, instance_of);
        {
            let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
            self.swoop_driveby.update(dt, &swoop_ctx, scene, wm);
            self.swoop_driveby.render(scene);
        }

        // 8. Bridge Swoop shallow-water repulsor wakes -> GPU ocean shader!
        for w in self.swoop_driveby.drain_water_ripples() {
            telos_surface::push_swoop_wake(w.world_xy, w.time_s, w.strength, w.radius_m);
        }

        // 8b. Check live parryable incoming swoop ram passes & cache `[Y] FINISHER!` prompt!
        let exile_pos = runner
            .creature_of(pc_id)
            .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
        let ram_teles = self.swoop_driveby.active_ram_telegraphs();
        self.cached_ram_telegraph = ram_teles.first().copied();
        if !in_dialog
            && (self.player_flags.is_perfect_parry || self.player_flags.is_deflecting)
            && let Some(tele) = ram_teles.iter().find(|t| t.parry_window_open)
        {
            let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
            if let Some(outcome) = self.swoop_driveby.on_ram_parry(
                tele.bike_index,
                self.player_flags.is_perfect_parry,
                exile_pos,
                scene,
                wm,
            ) {
                scene
                    .vfx
                    .shake
                    .shake_camera(0, shake_ms((outcome.camera_shake * 0.45).clamp(0.15, 0.55)));
                self.pending_notices.push(TelosHudNotice {
                    text: if outcome.bike_destroyed {
                        "PERFECT PARRY! SPEEDER DESTROYED -- [Y] FINISHER!".to_string()
                    } else {
                        "SWOOP RAM DEFLECTED!".to_string()
                    },
                    color: if outcome.bike_destroyed {
                        [1.0, 0.82, 0.24]
                    } else {
                        [0.40, 0.94, 0.92]
                    },
                    duration_s: 2.6,
                });
            }
        }
        self.cached_finisher_prompt = self.swoop_driveby.active_finisher_prompt(exile_pos);

        // 8c. Forward live player parry/deflect & evade states against active mercenary stagger
        //     telegraphs so Perfect Parries trigger the 1.4 s `ForceInterrupted` punish window live!
        if !in_dialog
            && (self.player_flags.is_perfect_parry
                || self.player_flags.is_deflecting
                || self.player_flags.is_evading)
        {
            let merc_teles = self.merc_ctrl.active_stagger_telegraphs();
            for tele in merc_teles {
                if tele.target_sim_id != pc_id {
                    continue;
                }
                if tele.parryable
                    && (self.player_flags.is_perfect_parry || self.player_flags.is_deflecting)
                {
                    let _ = self.merc_ctrl.notify_parry_against_merc(
                        tele.attacker_sim_id,
                        self.player_flags.is_perfect_parry,
                    );
                } else if tele.dodgeable && self.player_flags.is_evading {
                    let _ = self
                        .merc_ctrl
                        .notify_target_dodged_threat(pc_id, Some(tele.threat_id));
                }
            }
        }

        // 9. Dispatch authoritative Swoop sim sync events, resolved twin-laser party hits,
        //    and unified Merc + Swoop skill-expression stagger cues / handoff queue!
        self.dispatch_swoop_sim_events(runner, scene);
        self.dispatch_swoop_party_hits(runner, pc_id, scene);
        self.dispatch_telos_stagger_threats(&tick_res.stagger_threats, pc_id, scene);

        // 10. Sync enemy swoop wrecks -> Party Utility Speeder (`player_speeder.rs`) and tick live!
        if self.party_speeder.is_enabled() {
            let wrecks: Vec<WreckSalvageSpot> = self
                .swoop_driveby
                .all_wrecks()
                .iter()
                .map(|w| WreckSalvageSpot {
                    bike_index: w.bike_index,
                    pos: w.pos,
                    salvaged: w.salvaged,
                })
                .collect();
            self.party_speeder.sync_enemy_wrecks(&wrecks);
            self.tick_party_speeder(dt, module, in_dialog, runner, pc_id, scene, instance_of);
        }
    }

    fn apply_sentry_directive(&mut self, runner: &mut Runner, sd: &SentryDroidDirective, dt: f32) {
        if sd.alarm_triggered_this_tick {
            if let Some(c) = runner.creature_of(sd.sim_id) {
                sound_calls::push(Call::OneShot {
                    sound: "cs_warnsiren".to_string(),
                    at: c.data.object.position(),
                    group: 13,
                    pitch: 1.05,
                });
            }
            self.pending_notices.push(TelosHudNotice {
                text: "SENTRY DROID ALERTED MERCENARY PATROLS!".to_string(),
                color: [1.0, 0.35, 0.25],
                duration_s: 3.5,
            });
        }
        let Some(target) = sd.move_target else {
            return;
        };
        if sd.move_speed_mps <= 0.01 {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let Some(area) = runner.server.area.as_mut() else {
            return;
        };
        let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sd.sim_id)) else {
            return;
        };
        if cr.data.object.current_hit_points() <= 0 {
            return;
        }
        let cur = Vec3::from(cr.data.object.position());
        let delta = (target - cur).truncate();
        let dist = delta.length();
        if dist <= 0.15 {
            return;
        }
        let step = (sd.move_speed_mps * dt).min(dist);
        let next_xy = cur.truncate() + (delta / dist) * step;
        if let Ok((gz, found)) = tsl_walkmesh::compute_height(
            &area.walkmesh,
            [next_xy.x, next_xy.y, cur.z + 0.5],
            true,
            None,
        ) && found.room.is_some()
            && (gz - cur.z).abs() <= 1.5
        {
            let yaw = delta.y.atan2(delta.x);
            cr.data
                .object
                .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
            area.set_position(
                ObjectId(sd.sim_id),
                [next_xy.x, next_xy.y, gz].map(f32::to_bits),
                true,
            );
            let st = runner.server.state_mut(sd.sim_id);
            st.motion.running = true;
            st.motion.animation = 0x2714;
        }
    }

    fn apply_droid_master_buff(
        &mut self,
        runner: &mut Runner,
        scene: &mut Scene,
        buff: &DroidMasterBuffOrder,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        for &droid_id in &buff.target_droid_ids {
            if let Some(Thing::Creature(cr)) = runner
                .server
                .area
                .as_mut()
                .and_then(|a| a.objects.get_mut(&ObjectId(droid_id)))
            {
                let cur = cr.data.object.current_hit_points() as i32;
                let max_hp = (cr.data.object.max_hp as i32).max(cur);
                if cur > 0 && buff.shield_recharge_hp > 0 {
                    let healed = (cur + buff.shield_recharge_hp).min(max_hp);
                    cr.data.object.current_hp = healed as u32;
                    cr.data.current_hit_points_read = healed as i16;
                }
                let pos = Vec3::from(cr.data.object.position());
                sound_calls::push(Call::OneShot {
                    sound: "cs_droidactive".to_string(),
                    at: pos.to_array(),
                    group: 13,
                    pitch: 1.08,
                });
                let on = instance_of(droid_id)
                    .map(On::Instance)
                    .unwrap_or(On::Point(pos + Vec3::Z * 1.1));
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1025,
                    once: true,
                    on,
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            }
        }
    }

    fn build_swoop_context(
        &self,
        module: &str,
        in_dialog: bool,
        runner: &Runner,
        pc_id: u32,
        scene: &Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) -> SwoopUpdateContext {
        let mut ctx = SwoopUpdateContext {
            module_name: module.to_string(),
            listener_pos: self.camera_pos,
            party_engaged_in_combat: false,
            paused: in_dialog,
            player_guard_active: self.player_flags.is_deflecting,
            player_perfect_parry_active: self.player_flags.is_perfect_parry,
            player_evading: self.player_flags.is_evading,
            party: Vec::new(),
            creatures: Vec::new(),
            external_mount_ai_active: true,
        };
        let Some(area) = runner.server.area.as_ref() else {
            return ctx;
        };

        let party_set: HashSet<u32> = runner.server.party.creatures.iter().copied().collect();
        for &cid in &runner.server.party.creatures {
            let Some(cr) = area.creature(ObjectId(cid)) else {
                continue;
            };
            let hp = cr.data.object.current_hit_points() as i32;
            let pos = Vec3::from(cr.data.object.position());
            let right_base = cr
                .data
                .equipment
                .iter()
                .find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND)
                .map_or(u32::MAX, |(_, it)| it.base_item);
            let wielding_saber = matches!(right_base, 8..=10);
            if tsl_sim::combat::in_combat(runner, cid) {
                ctx.party_engaged_in_combat = true;
            }
            if cid == pc_id && self.camera_pos.length_squared() < 1e-4 {
                ctx.listener_pos = pos;
            }
            ctx.party.push(SwoopPartyMemberSnap {
                sim_id: cid,
                position: pos,
                velocity: Vec3::ZERO,
                alive: hp > 0,
                wielding_saber,
            });
        }

        let party_centroid = if !ctx.party.is_empty() {
            let sum: Vec3 = ctx.party.iter().map(|p| p.position).sum();
            Some(sum / (ctx.party.len() as f32))
        } else {
            None
        };

        for &oid in &area.list {
            let cid = oid.0;
            if party_set.contains(&cid) {
                continue;
            }
            let Some(cr) = area.creature(oid) else {
                continue;
            };
            let Some(inst) = instance_of(cid) else {
                continue;
            };
            let c = &cr.data;
            let hp = c.object.current_hit_points() as i32;
            let max_hp = (c.object.max_hp as i32).max(hp).max(1);
            let tag = String::from_utf8_lossy(&c.object.tag).trim().to_string();
            let template = scene
                .instances
                .get(inst)
                .map(|i| i.placed.template.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| tag.clone());
            let pos = Vec3::from(c.object.position());
            let is_hostile = creature_is_hostile(runner, cid, pc_id, c.stats.faction);
            let in_combat = tsl_sim::combat::in_combat(runner, cid);
            if is_hostile
                && hp > 0
                && (in_combat
                    || party_centroid
                        .is_some_and(|pc| pc.truncate().distance(pos.truncate()) <= 26.0))
            {
                ctx.party_engaged_in_combat = true;
            }
            let stunned = ForceInterruptFlags::from_sim_creature(runner, cid).is_interrupted();
            ctx.creatures.push(SwoopCreatureSnap {
                sim_id: cid,
                scene_inst: inst,
                tag,
                template,
                position: pos,
                current_hp: hp,
                max_hp,
                hostile: is_hostile,
                stunned,
                in_combat,
            });
        }

        ctx
    }

    fn dispatch_swoop_sim_events(&mut self, runner: &mut Runner, scene: &mut Scene) {
        let events = self.swoop_driveby.drain_sim_events();
        for ev in events {
            match ev {
                SwoopSimSyncEvent::CreaturePositionSync {
                    sim_id,
                    pos,
                    facing,
                } => {
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) {
                            cr.data
                                .object
                                .set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
                        }
                        area.set_position(
                            ObjectId(sim_id),
                            pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                }
                SwoopSimSyncEvent::CreatureDismounted {
                    sim_id,
                    creature_inst,
                    land_pos,
                    facing,
                    stunned_s,
                    knocked_down,
                } => {
                    scene.set_external_control(creature_inst, false);
                    scene.set_transform(
                        creature_inst,
                        land_pos,
                        facing - std::f32::consts::FRAC_PI_2,
                    );
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) {
                            cr.data
                                .object
                                .set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
                        }
                        area.set_position(
                            ObjectId(sim_id),
                            land_pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                    if stunned_s > 0.0 || knocked_down {
                        let _ = scene.set_animation(
                            creature_inst,
                            &["kneel", "horror", "whirlwind", "cpause1"],
                        );
                    }
                }
                SwoopSimSyncEvent::CreatureKilled {
                    sim_id,
                    creature_inst,
                    death_pos,
                    ..
                }
                | SwoopSimSyncEvent::CreatureExecuted {
                    sim_id,
                    creature_inst,
                    pos: death_pos,
                } => {
                    scene.set_external_control(creature_inst, false);
                    scene.set_transform(creature_inst, death_pos, 0.0);
                    if let Some(area) = runner.server.area.as_mut() {
                        area.set_position(
                            ObjectId(sim_id),
                            death_pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                    if !self.pending_kills.contains(&sim_id) {
                        self.pending_kills.push(sim_id);
                    }
                }
                SwoopSimSyncEvent::CreatureThrownProne {
                    sim_id,
                    creature_inst,
                    land_pos,
                    facing,
                    nonlethal_blast_damage,
                    ..
                } => {
                    scene.set_external_control(creature_inst, true);
                    scene.set_transform(
                        creature_inst,
                        land_pos,
                        facing - std::f32::consts::FRAC_PI_2,
                    );
                    let _ = scene.set_animation(creature_inst, &["dead", "dead1", "kneel"]);
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) {
                            cr.data
                                .object
                                .set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
                            let cur = cr.data.object.current_hit_points() as i32;
                            if cur > 1 && nonlethal_blast_damage > 0 {
                                let clamped = (cur - nonlethal_blast_damage).max(1);
                                cr.data.object.current_hp = clamped as u32;
                                cr.data.current_hit_points_read = clamped as i16;
                            }
                        }
                        area.set_position(
                            ObjectId(sim_id),
                            land_pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                }
                SwoopSimSyncEvent::CreatureGettingUp {
                    sim_id,
                    creature_inst,
                    pos,
                } => {
                    scene.set_external_control(creature_inst, false);
                    let _ = scene.set_animation(creature_inst, &["getupdead", "cpause1", "pause1"]);
                    if let Some(area) = runner.server.area.as_mut() {
                        area.set_position(
                            ObjectId(sim_id),
                            pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                }
            }
        }
    }

    fn dispatch_swoop_party_hits(&mut self, runner: &mut Runner, pc_id: u32, scene: &mut Scene) {
        let hits = self.swoop_driveby.drain_party_hits();
        for hit in hits {
            if hit.deflectable
                && hit.target_sim_id == pc_id
                && (self.player_flags.is_deflecting || self.player_flags.is_evading)
            {
                if self.player_flags.is_deflecting {
                    emit_deflect_feedback(scene, hit.hit_pos);
                }
                continue;
            }
            let _ = tsl_sim::combat::apply_redeemed_damage(
                runner,
                hit.attacker_sim_id,
                hit.target_sim_id,
                hit.damage.max(1),
            );
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 1004,
                once: true,
                on: On::Point(hit.hit_pos),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
        }
    }

    /// Dispatches `tick_res.stagger_threats` + post-tick `TelosMercTacticsController` +
    /// `SwoopDrivebyState` stagger threats each tick, presenting readable audio/HUD/VFX cues on
    /// telegraph/parry/dodge phases and queueing unresolved `Impact` threats into
    /// `self.pending_stagger_threats` for authoritative d20 saving throw resolution in
    /// `RedeemedPlaytest` / `tsl_rules::stagger` (zero fake local rolls or pre-armed cooldowns).
    fn dispatch_telos_stagger_threats(
        &mut self,
        merc_tick_threats: &[TelosStaggerThreat],
        pc_id: u32,
        scene: &mut Scene,
    ) {
        let merc_extra = self.merc_ctrl.drain_stagger_threats();
        let swoop_threats = self.swoop_driveby.drain_stagger_threats();
        for threat in merc_tick_threats
            .iter()
            .copied()
            .chain(merc_extra)
            .chain(swoop_threats)
        {
            self.handle_single_telos_stagger_threat(&threat, pc_id, scene);
        }
    }

    fn handle_single_telos_stagger_threat(
        &mut self,
        threat: &TelosStaggerThreat,
        pc_id: u32,
        scene: &mut Scene,
    ) {
        let is_pc = threat.target_sim_id == pc_id;
        match threat.phase {
            TelosStaggerThreatPhase::Telegraphing => {
                sound_calls::push(Call::OneShot {
                    sound: threat.kind.telegraph_sfx().to_string(),
                    at: threat.origin_pos.to_array(),
                    group: 13,
                    pitch: 1.0,
                });
                if is_pc {
                    self.pending_notices.push(TelosHudNotice {
                        text: threat.kind.bark_text().to_string(),
                        color: threat.kind.telegraph_color_rgb(),
                        duration_s: threat.windup_total_s.clamp(0.45, 1.5),
                    });
                }
            }
            TelosStaggerThreatPhase::Impact => {
                if is_pc && threat.parryable && self.player_flags.is_perfect_parry {
                    emit_deflect_feedback(scene, threat.impact_pos);
                    self.pending_notices.push(TelosHudNotice {
                        text: "PERFECT PARRY -- STAGGER REVERSED!".to_string(),
                        color: [0.76, 0.62, 0.18],
                        duration_s: 2.0,
                    });
                    return;
                }
                if is_pc && threat.parryable && self.player_flags.is_deflecting {
                    emit_deflect_feedback(scene, threat.impact_pos);
                    return;
                }
                if is_pc && threat.dodgeable && self.player_flags.is_evading {
                    self.pending_notices.push(TelosHudNotice {
                        text: "STAGGER EVADED!".to_string(),
                        color: [0.35, 0.76, 0.72],
                        duration_s: 1.4,
                    });
                    return;
                }
                if self.pending_stagger_threats.len() >= MAX_PENDING_STAGGER_EVENTS {
                    self.pending_stagger_threats.remove(0);
                }
                self.pending_stagger_threats.push(*threat);
            }
            TelosStaggerThreatPhase::NegatedByParry => {
                emit_deflect_feedback(scene, threat.impact_pos);
            }
            TelosStaggerThreatPhase::ReversedOnPerfectParry => {
                emit_deflect_feedback(scene, threat.impact_pos);
                self.pending_notices.push(TelosHudNotice {
                    text: "PERFECT PARRY -- STAGGER REVERSED!".to_string(),
                    color: [0.76, 0.62, 0.18],
                    duration_s: 2.0,
                });
            }
            TelosStaggerThreatPhase::NegatedByDodge => {
                if is_pc {
                    self.pending_notices.push(TelosHudNotice {
                        text: "STAGGER EVADED!".to_string(),
                        color: [0.35, 0.76, 0.72],
                        duration_s: 1.4,
                    });
                }
            }
            TelosStaggerThreatPhase::SuppressedByCooldown => {}
        }
    }

    // ------------------------------------------------------------------------
    // Telos Military Base (`232tel`) Tick: HK-50 Deathtrap + Tank Droid Boss
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn tick_telos_military_base(
        &mut self,
        dt: f32,
        module: &str,
        in_dialog: bool,
        runner: &mut Runner,
        pc_id: u32,
        redeemed_live_active: bool,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        if in_dialog {
            return;
        }

        // 1. Build live `BaseDeathtrapContext` & tick HK-50 Deathtrap facility!
        let base_ctx =
            self.build_base_deathtrap_context(module, runner, pc_id, scene, instance_of);
        let base_actions = self.base_deathtrap.update(dt, &base_ctx, scene);
        self.dispatch_base_actions(&base_actions, runner, pc_id, scene);

        // 2. Build live `TankBossSimInput` for `DrdTank` (`c_drdmkfour001`) & tick boss!
        if let Some(tank_input) =
            self.build_tank_boss_input(module, runner, pc_id, scene, instance_of)
        {
            let tid = tank_input.sim_id;
            self.bound_tank_sim_id = Some(tid);

            // In Classic KOTOR II mode, route sim HP drops through `tank_boss.on_damaged` so
            // heavy armor DR, Overcharge Stagger, Enraged Overdrive, & core explosion all fire live!
            if !redeemed_live_active
                && tank_input.is_alive
                && let Some(cur_hp) = tank_input.sim_current_hp
            {
                let prev = self.prev_hp_by_sim_id.insert(tid, cur_hp).unwrap_or(cur_hp);
                if cur_hp < prev {
                    let raw = (prev - cur_hp).max(1);
                    let pc_pos = runner
                        .creature_of(pc_id)
                        .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
                    let (_, dmg_actions) = self.tank_boss.on_damaged(
                        raw,
                        TankDamageKind::StandardBlaster,
                        pc_pos,
                        scene,
                    );
                    self.dispatch_tank_actions(&dmg_actions, runner, pc_id, scene, instance_of);
                }
            }

            // Suppress vanilla `tsl-sim` combat actions (`k_ai_master` / `SPELL_DROID_FLAME_THROWER`
            // needle-ray & sideways vanilla grenades) while our multi-phase `TelosTankBossState`
            // authoritatively pilots `DrdTank`!
            if tank_input.is_hostile && tank_input.is_alive {
                runner.clear_all_actions(tid, false);
                if let Some(inst) = tank_input.scene_inst {
                    scene.set_external_control(inst, true);
                }
            } else if let Some(inst) = tank_input.scene_inst {
                scene.set_external_control(inst, false);
            }

            let tank_actions = self.tank_boss.update(dt, &tank_input, scene);
            self.dispatch_tank_actions(&tank_actions, runner, pc_id, scene, instance_of);

            if let Some(c) = runner.creature_of(tid) {
                self.prev_hp_by_sim_id
                    .insert(tid, c.data.object.current_hit_points() as i32);
            }
        }
    }

    fn build_base_deathtrap_context(
        &mut self,
        module: &str,
        runner: &Runner,
        pc_id: u32,
        scene: &Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) -> BaseDeathtrapContext {
        let g = &runner.server.globals;
        let reactor_online = globals::get_value_number(g, GLOBAL_232_REACTOR.as_bytes()).1 != 0
            || globals::get_value_boolean(g, GLOBAL_232_REACTOR.as_bytes()).1 != 0;
        let turrets_a_active = globals::get_value_number(g, GLOBAL_232_TURRETS_A.as_bytes()).1 != 0
            || globals::get_value_boolean(g, GLOBAL_232_TURRETS_A.as_bytes()).1 != 0;

        let mut security_gas_disabled = false;
        let mut gas_trap_positions = Vec::new();
        let mut airlock_doors = Vec::new();
        let mut party_members = Vec::new();
        let mut defenses = Vec::new();

        if let Some(area) = runner.server.area.as_ref() {
            let party_set: HashSet<u32> = runner.server.party.creatures.iter().copied().collect();

            for &oid in &area.list {
                match area.get(oid) {
                    Some(Thing::Placeable(p)) => {
                        let tag = String::from_utf8_lossy(&p.object.tag);
                        let end = p
                            .template
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(p.template.len());
                        let tpl = String::from_utf8_lossy(&p.template[..end]);
                        if tag.trim().eq_ignore_ascii_case("security")
                            || tpl.trim().eq_ignore_ascii_case("pnltel002")
                        {
                            let purged = runner.server.state(oid.0).is_some_and(|s| {
                                locals::value(
                                    &s.locals,
                                    LOCAL_SECURITY_GAS_OFF as i32,
                                    globals::Kind::Boolean,
                                ) != 0
                            });
                            if purged {
                                security_gas_disabled = true;
                            }
                        }
                    }
                    Some(Thing::Trigger(t)) => {
                        let tag = String::from_utf8_lossy(&t.object.tag);
                        if tag.trim().eq_ignore_ascii_case(TAG_GAS_VENT_TRAP)
                            || (t.is_trap != 0
                                && tag.to_ascii_lowercase().contains("trap012"))
                        {
                            self.saw_gas_trap_triggers = true;
                            gas_trap_positions.push(Vec3::from(t.object.position()));
                        }
                    }
                    Some(Thing::Door(d)) => {
                        let tag = String::from_utf8_lossy(&d.object.tag).trim().to_string();
                        if tag.to_ascii_lowercase().starts_with("telosdoor3") {
                            airlock_doors.push(AirlockDoorInput {
                                tag,
                                is_closed: d.open_state == 0,
                            });
                        }
                    }
                    Some(Thing::Creature(cr)) => {
                        let cid = oid.0;
                        let c = &cr.data;
                        let hp = c.object.current_hit_points() as i32;
                        let max_hp = (c.object.max_hp as i32).max(hp).max(1);
                        let pos = Vec3::from(c.object.position());
                        let is_droid = c.stats.race == 5;
                        if party_set.contains(&cid) {
                            party_members.push(PartyMemberInput {
                                sim_id: cid,
                                pos,
                                is_droid,
                                is_alive: hp > 0,
                                poison_immune: is_droid,
                                is_deflecting: cid == pc_id && self.player_flags.is_deflecting,
                                hp,
                                max_hp,
                            });
                        } else {
                            let tag = String::from_utf8_lossy(&c.object.tag).trim().to_string();
                            let inst_opt = instance_of(cid);
                            let resref = inst_opt
                                .and_then(|i| scene.instances.get(i))
                                .map(|i| i.placed.template.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| tag.clone());
                            let model_name = inst_opt
                                .and_then(|i| scene.instances.get(i))
                                .map(|i| i.model.name.as_str())
                                .unwrap_or("");
                            let tag_lo = tag.to_ascii_lowercase();
                            let res_lo = resref.to_ascii_lowercase();
                            let is_turret = tag_lo.contains("turret") || res_lo.contains("turret");
                            let is_tank = TelosTankBossState::is_tank_droid_entity(
                                &tag, &resref, model_name,
                            );
                            if is_droid
                                || is_turret
                                || is_tank
                                || TelosBaseDeathtrapState::is_generator_awakened_unit(
                                    &tag, &resref,
                                )
                            {
                                let is_hostile =
                                    creature_is_hostile(runner, cid, pc_id, c.stats.faction);
                                let o = c.object.orientation();
                                let facing =
                                    if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) };
                                let is_ion_weapon = tag_lo.contains("turreti")
                                    || res_lo.contains("ion")
                                    || res_lo.contains("turret");
                                defenses.push(BaseDefenseUnitInput {
                                    sim_id: cid,
                                    scene_inst: instance_of(cid),
                                    tag,
                                    resref,
                                    pos,
                                    facing,
                                    is_turret,
                                    is_ion_weapon,
                                    is_hostile,
                                    is_alive: hp > 0,
                                    is_dormant: !is_hostile && hp > 0,
                                    is_tank_droid: is_tank,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let live_gas_trap_positions = if self.saw_gas_trap_triggers {
            Some(gas_trap_positions)
        } else {
            None
        };

        BaseDeathtrapContext {
            module_name: module.to_string(),
            reactor_online,
            turrets_a_active,
            security_gas_disabled,
            live_gas_trap_positions,
            airlock_doors,
            party_members,
            defenses,
            camera_pos: self.camera_pos,
        }
    }

    fn dispatch_base_actions(
        &mut self,
        actions: &[BaseDeathtrapAction],
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
    ) {
        for act in actions {
            match act {
                BaseDeathtrapAction::ApplyPoisonGasDamage {
                    target_sim_id,
                    damage,
                    ..
                }
                | BaseDeathtrapAction::ApplyPoisonDotTick {
                    target_sim_id,
                    damage,
                    ..
                } => {
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        INVALID,
                        *target_sim_id,
                        (*damage).max(1),
                    );
                }
                BaseDeathtrapAction::ActivateDefenseUnit {
                    sim_id,
                    rally_point,
                    ..
                } => {
                    let _ = runner.engine_call(
                        "ChangeToStandardFaction",
                        &[Value::Object(*sim_id), Value::Int(1)],
                        *sim_id,
                    );
                    if let Some(rally) = rally_point
                        && let Some(area) = runner.server.area.as_mut()
                        && let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(*sim_id))
                    {
                        let cur = Vec3::from(cr.data.object.position());
                        let delta = (*rally - cur).truncate();
                        if delta.length_squared() > 0.25 {
                            let yaw = delta.y.atan2(delta.x);
                            cr.data
                                .object
                                .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
                        }
                    }
                }
                BaseDeathtrapAction::UnlockSecurityDoor { door_tag } => {
                    let door_id = runner.server.area.as_ref().and_then(|area| {
                        area.list.iter().copied().find(|&oid| {
                            matches!(
                                area.get(oid),
                                Some(Thing::Door(d))
                                    if String::from_utf8_lossy(&d.object.tag)
                                        .trim()
                                        .eq_ignore_ascii_case(door_tag)
                            )
                        })
                    });
                    if let Some(did) = door_id {
                        if let Some(Thing::Door(d)) = runner
                            .server
                            .area
                            .as_mut()
                            .and_then(|a| a.objects.get_mut(&did))
                        {
                            d.locked = 0;
                        }
                        let _ = runner.engine_call(
                            "SetLocked",
                            &[Value::Object(did.0), Value::Int(0)],
                            pc_id,
                        );
                        let _ = runner.engine_call(
                            "ActionOpenDoor",
                            &[Value::Object(did.0)],
                            did.0,
                        );
                    }
                }
                BaseDeathtrapAction::ApplyCrossfireHit {
                    attacker_sim_id,
                    target_sim_id,
                    damage,
                    ..
                } => {
                    if *target_sim_id == pc_id && self.player_flags.is_evading {
                        continue;
                    }
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        *attacker_sim_id,
                        *target_sim_id,
                        (*damage).max(1),
                    );
                }
                BaseDeathtrapAction::CrossfireBoltDeflected { impact_pos, .. } => {
                    emit_deflect_feedback(scene, *impact_pos);
                }
                BaseDeathtrapAction::HudAlert {
                    text,
                    severity,
                    duration_s,
                } => {
                    let color = match severity {
                        AlertSeverity::Info => [0.45, 0.92, 0.72],
                        AlertSeverity::Warning => [1.0, 0.78, 0.25],
                        AlertSeverity::Critical => [1.0, 0.28, 0.22],
                    };
                    println!("telos 232tel: {text}");
                    self.pending_notices.push(TelosHudNotice {
                        text: text.clone(),
                        color,
                        duration_s: *duration_s,
                    });
                }
                BaseDeathtrapAction::CameraShake { duration_s, .. } => {
                    scene.vfx.shake.shake_camera(0, shake_ms(*duration_s));
                }
            }
        }
    }

    fn is_tank_droid_sim_id(
        &self,
        runner: &Runner,
        sim_id: u32,
        scene: &Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) -> bool {
        if self.bound_tank_sim_id == Some(sim_id) {
            return true;
        }
        let Some(c) = runner.creature_of(sim_id) else {
            return false;
        };
        let tag = String::from_utf8_lossy(&c.data.object.tag);
        let inst_opt = instance_of(sim_id);
        let resref = inst_opt
            .and_then(|i| scene.instances.get(i))
            .map(|i| i.placed.template.as_str())
            .unwrap_or("");
        let model_name = inst_opt
            .and_then(|i| scene.instances.get(i))
            .map(|i| i.model.name.as_str())
            .unwrap_or("");
        TelosTankBossState::is_tank_droid_entity(tag.trim(), resref.trim(), model_name)
    }

    fn build_tank_boss_input(
        &self,
        module: &str,
        runner: &Runner,
        pc_id: u32,
        scene: &Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) -> Option<TankBossSimInput> {
        let area = runner.server.area.as_ref()?;
        let mut tank_oid = None;
        for &oid in &area.list {
            let Some(cr) = area.creature(oid) else {
                continue;
            };
            let tag = String::from_utf8_lossy(&cr.data.object.tag);
            let inst_opt = instance_of(oid.0);
            let resref = inst_opt
                .and_then(|i| scene.instances.get(i))
                .map(|i| i.placed.template.as_str())
                .unwrap_or("");
            let model_name = inst_opt
                .and_then(|i| scene.instances.get(i))
                .map(|i| i.model.name.as_str())
                .unwrap_or("");
            if TelosTankBossState::is_tank_droid_entity(tag.trim(), resref.trim(), model_name) {
                tank_oid = Some(oid);
                break;
            }
        }
        let oid = tank_oid?;
        let cr = area.creature(oid)?;
        let c = &cr.data;
        let tag = String::from_utf8_lossy(&c.object.tag).trim().to_string();
        let inst_opt = instance_of(oid.0);
        let resref = inst_opt
            .and_then(|i| scene.instances.get(i))
            .map(|i| i.placed.template.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "c_drdmkfour001".to_string());
        let model_name = inst_opt
            .and_then(|i| scene.instances.get(i))
            .map(|i| i.model.name.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "c_tankdroid".to_string());
        let hp = c.object.current_hit_points() as i32;
        let pos = Vec3::from(c.object.position());
        let o = c.object.orientation();
        // Convert KOTOR forward unit vector `(o[0], o[1])` to `+Y`-forward yaw (`atan2(-x, y)`)
        // matching `TelosTankBossState::facing` and `Scene::set_transform` 1:1!
        let facing = if o[0] == 0.0 && o[1] == 0.0 {
            0.0
        } else {
            (-o[0]).atan2(o[1])
        };
        let is_hostile = creature_is_hostile(runner, oid.0, pc_id, c.stats.faction);

        let pc_level = area
            .creature(ObjectId(pc_id))
            .map(|pc| {
                let sum: i32 = pc
                    .data
                    .stats
                    .rules
                    .classes
                    .iter()
                    .map(|cl| i32::from(cl.level))
                    .sum();
                sum.max(1)
            })
            .unwrap_or(10);

        let mut party = Vec::new();
        for &cid in &runner.server.party.creatures {
            let Some(pm) = area.creature(ObjectId(cid)) else {
                continue;
            };
            let pm_hp = pm.data.object.current_hit_points() as i32;
            party.push(TankPartyTarget {
                sim_id: cid,
                pos: Vec3::from(pm.data.object.position()),
                is_alive: pm_hp > 0,
                is_deflecting: cid == pc_id && self.player_flags.is_deflecting,
                is_evading: cid == pc_id && self.player_flags.is_evading,
            });
        }

        Some(TankBossSimInput {
            module_name: module.to_string(),
            sim_id: oid.0,
            scene_inst: inst_opt,
            tag,
            resref,
            model_name,
            pos,
            facing,
            is_hostile,
            is_alive: hp > 0,
            sim_current_hp: Some(hp),
            pc_level,
            camera_pos: self.camera_pos,
            party,
        })
    }

    fn dispatch_tank_actions(
        &mut self,
        actions: &[TankBossAction],
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        let tank_id = self.bound_tank_sim_id.unwrap_or(INVALID);
        for act in actions {
            match act {
                TankBossAction::SyncBossStats {
                    sim_id,
                    hp,
                    max_hp,
                    ac,
                    ..
                } => {
                    if let Some(Thing::Creature(cr)) = runner
                        .server
                        .area
                        .as_mut()
                        .and_then(|a| a.objects.get_mut(&ObjectId(*sim_id)))
                    {
                        let clamped_max = (*max_hp).clamp(1, i32::from(i16::MAX));
                        let clamped_hp = (*hp).clamp(0, clamped_max);
                        // Clear retail `DrdTank`'s `multiplier_set` so `max_hit_points_virtual`
                        // never double-multiplies our already level-scaled `520..765` boss HP by
                        // `autobalance.2da` (~9x -> 6,651 HP)!
                        cr.data.multiplier_set = 0;
                        cr.data.object.max_hp = clamped_max as u32;
                        cr.data.object.current_hp = clamped_hp as u32;
                        cr.data.current_hit_points_read = clamped_hp as i16;
                        // Base creature AC is 10 + dex; store reinforced armor delta cleanly.
                        cr.data.stats.natural_ac = (*ac - 10).clamp(0, 30) as u8;
                    }
                    self.prev_hp_by_sim_id.insert(*sim_id, *hp);
                }
                TankBossAction::SyncBossPose {
                    sim_id,
                    pos,
                    facing,
                    anim_clip,
                } => {
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(*sim_id)) {
                            // `TelosTankBossState::facing` is `+Y`-forward (`fwd = (-sin, cos)`).
                            cr.data.object.set_orientation(
                                [-(*facing).sin(), (*facing).cos(), 0.0].map(f32::to_bits),
                            );
                        }
                        area.set_position(
                            ObjectId(*sim_id),
                            pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                    if let Some(inst) = instance_of(*sim_id) {
                        // `C_TankDroid.mdl`'s front twin-cannon chest & gun muzzles (`lbullet`/`rbullet`)
                        // face local `-X`; `rot_z = facing - FRAC_PI_2` maps local `-X` -> `(-sin, cos)`,
                        // aligning the visual chassis 1:1 with `TelosTankBossState::facing` (`+Y` forward)!
                        scene.set_transform(inst, *pos, *facing - std::f32::consts::FRAC_PI_2);
                        if !anim_clip.is_empty() {
                            let _ = scene.set_animation(inst, &[anim_clip, "cpause1", "pause1"]);
                        }
                    }
                }
                TankBossAction::SyncBossDeath { sim_id } => {
                    if !self.pending_kills.contains(sim_id) {
                        self.pending_kills.push(*sim_id);
                    }
                }
                TankBossAction::TriggerAwakenedGolemCutscene {
                    sim_id,
                    boss_pos,
                    boss_facing,
                    boss_hp_frac,
                    optical_pov_pos,
                } => {
                    let exile_pos = runner
                        .creature_of(pc_id)
                        .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
                    let _ = self.golem_narrative.on_tank_boss_cutscene_trigger(
                        *sim_id,
                        *boss_pos,
                        *boss_facing,
                        *boss_hp_frac,
                        *optical_pov_pos,
                        exile_pos,
                        Some(runner),
                    );
                    let stats = ExileNarrativeStats::from_runner(runner);
                    let dlg = build_golem_cutscene_dlg(&stats);
                    runner
                        .server
                        .dialogue
                        .register_custom_dlg(DLG_TELOS_GOLEM_75, dlg);
                    let _ = runner.engine_call(
                        "ActionStartConversation",
                        &[
                            Value::Object(pc_id),
                            Value::String(DLG_TELOS_GOLEM_75.into()),
                            Value::Int(0),
                            Value::Int(0),
                            Value::Int(1),
                        ],
                        *sim_id,
                    );
                    self.golem_cutscene_dlg_running = true;
                }
                TankBossAction::NotifyBossDefeatedForNarrative {
                    sim_id,
                    boss_pos,
                    honor_awakened,
                } => {
                    let stats = ExileNarrativeStats::from_runner(runner);
                    let _ = self.golem_narrative.on_tank_boss_defeated(
                        *sim_id,
                        *boss_pos,
                        *honor_awakened,
                        &stats,
                        Some(runner),
                    );
                    let early_sight = self.golem_narrative.early_force_sight_unlocked();
                    let dlg = build_kreia_confrontation_dlg(&stats, early_sight, *honor_awakened);
                    runner
                        .server
                        .dialogue
                        .register_custom_dlg(DLG_KREIA_GOLEM_POST, dlg);
                    let _ = runner.engine_call(
                        "ActionStartConversation",
                        &[
                            Value::Object(pc_id),
                            Value::String(DLG_KREIA_GOLEM_POST.into()),
                            Value::Int(0),
                            Value::Int(0),
                            Value::Int(1),
                        ],
                        pc_id,
                    );
                    self.golem_defeat_dlg_running = true;
                }
                TankBossAction::ApplyThrusterExhaustHit {
                    target_sim_id,
                    damage,
                    push_vel,
                    ..
                } => {
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        tank_id,
                        *target_sim_id,
                        (*damage).max(1),
                    );
                    apply_walkmesh_knockback(runner, *target_sim_id, *push_vel);
                }
                TankBossAction::ApplyFlamethrowerHit {
                    target_sim_id,
                    damage,
                    ..
                }
                | TankBossAction::ApplyBurnDotTick {
                    target_sim_id,
                    damage,
                    ..
                }
                | TankBossAction::ApplyShoulderBoltHit {
                    target_sim_id,
                    damage,
                    ..
                } => {
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        tank_id,
                        *target_sim_id,
                        (*damage).max(1),
                    );
                }
                TankBossAction::ApplyGrenadeExplosionHit {
                    target_sim_id,
                    damage,
                    knockback_vel,
                    ..
                }
                | TankBossAction::ApplyGroundStompHit {
                    target_sim_id,
                    damage,
                    knockback_vel,
                    ..
                } => {
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        tank_id,
                        *target_sim_id,
                        (*damage).max(1),
                    );
                    apply_walkmesh_knockback(runner, *target_sim_id, *knockback_vel);
                    let _ = pc_id;
                }
                TankBossAction::ShoulderBoltDeflected { impact_pos, .. } => {
                    emit_deflect_feedback(scene, *impact_pos);
                }
                TankBossAction::CameraShake { duration_s, .. } => {
                    scene.vfx.shake.shake_camera(0, shake_ms(*duration_s));
                }
                TankBossAction::BossBanner {
                    text,
                    urgent,
                    duration_s,
                } => {
                    println!("telos tank boss: {text}");
                    self.pending_notices.push(TelosHudNotice {
                        text: text.clone(),
                        color: if *urgent {
                            [1.0, 0.30, 0.20]
                        } else {
                            [1.0, 0.80, 0.28]
                        },
                        duration_s: *duration_s,
                    });
                }
            }
        }
    }
    // ------------------------------------------------------------------------
    // Party Utility Speeder (`player_speeder.rs`) + 12-Faction Reputation Helpers
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn tick_party_speeder(
        &mut self,
        dt: f32,
        module: &str,
        in_dialog: bool,
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        let exile_pos = runner
            .creature_of(pc_id)
            .map_or(self.camera_pos, |c| Vec3::from(c.data.object.position()));
        let exile_inst = instance_of(pc_id);
        let mut hostiles = Vec::new();
        let mut companions = Vec::new();
        if let Some(area) = runner.server.area.as_ref() {
            let party_set: HashSet<u32> = runner.server.party.creatures.iter().copied().collect();
            for &cid in &runner.server.party.creatures {
                if cid == pc_id {
                    continue;
                }
                if let Some(cr) = area.creature(ObjectId(cid)) {
                    companions.push(SpeederCompanionSnap {
                        sim_id: cid,
                        scene_inst: instance_of(cid),
                        position: Vec3::from(cr.data.object.position()),
                        alive: cr.data.object.current_hit_points() > 0,
                    });
                }
            }
            for &oid in &area.list {
                let cid = oid.0;
                if party_set.contains(&cid) {
                    continue;
                }
                let Some(cr) = area.creature(oid) else {
                    continue;
                };
                let hp = cr.data.object.current_hit_points() as i32;
                if hp <= 0 {
                    continue;
                }
                if creature_is_hostile(runner, cid, pc_id, cr.data.stats.faction) {
                    hostiles.push(SpeederHostileSnap {
                        sim_id: cid,
                        position: Vec3::from(cr.data.object.position()),
                        radius_m: 0.75,
                        height_m: 1.85,
                        alive: true,
                        is_droid_or_turret: cr.data.stats.race == 5,
                        is_mounted_swoop: self.swoop_driveby.is_creature_mounted(cid),
                    });
                }
            }
        }
        let solid_obstacles = runner
            .server
            .area
            .as_ref()
            .map(tsl_render::window::extract_solid_placeable_obstacles)
            .unwrap_or_default();
        let s_ctx = SpeederUpdateContext {
            module_name: module,
            paused: false,
            in_dialog,
            listener_pos: self.camera_pos,
            exile_pos,
            exile_sim_id: pc_id,
            exile_scene_inst: exile_inst,
            drive: self.player_flags.speeder_drive.clone(),
            combat: self.player_flags.speeder_combat.clone(),
            hostiles: &hostiles,
            companions: &companions,
            extra_colliders: &self.speeder_extra_colliders,
            solid_obstacles: &solid_obstacles,
            indoor_zones: &[],
        };
        {
            let wm = runner.server.area.as_ref().map(|a| &a.walkmesh);
            self.party_speeder.update(dt, &s_ctx, scene, wm);
            self.party_speeder.render(scene);
        }
        self.cached_speeder_interact = self.party_speeder.nearest_interact_prompt(exile_pos);
        self.dispatch_speeder_outputs(runner, pc_id, scene, instance_of);
    }

    fn dispatch_speeder_outputs(
        &mut self,
        runner: &mut Runner,
        pc_id: u32,
        scene: &mut Scene,
        instance_of: &impl Fn(u32) -> Option<usize>,
    ) {
        for w in self.party_speeder.drain_water_wakes() {
            telos_surface::push_swoop_wake(w.world_xy, w.time_s, w.strength, w.radius_m);
        }
        self.pending_speeder_combat_actions
            .extend(self.party_speeder.drain_combat_actions());
        for sev in self.party_speeder.drain_sim_events() {
            match sev {
                SpeederSimEvent::SyncRiderPosition { sim_id, pos, yaw } => {
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) {
                            cr.data
                                .object
                                .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
                        }
                        area.set_position(
                            ObjectId(sim_id),
                            pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                }
                SpeederSimEvent::DamageHostile {
                    target_sim_id,
                    damage,
                    hit_pos,
                    impulse,
                    ..
                } => {
                    let _ = tsl_sim::combat::apply_redeemed_damage(
                        runner,
                        pc_id,
                        target_sim_id,
                        damage.max(1),
                    );
                    apply_walkmesh_knockback(runner, target_sim_id, impulse);
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 1004,
                        once: true,
                        on: On::Point(hit_pos),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                SpeederSimEvent::EscortCompanion(order) => {
                    if order.needs_catchup_warp
                        && let Some(area) = runner.server.area.as_mut()
                    {
                        area.set_position(
                            ObjectId(order.sim_id),
                            order.target_pos.to_array().map(f32::to_bits),
                            true,
                        );
                        if let Some(inst) = order.scene_inst.or_else(|| instance_of(order.sim_id)) {
                            scene.set_transform(
                                inst,
                                order.target_pos,
                                order.target_yaw - std::f32::consts::FRAC_PI_2,
                            );
                        }
                    }
                }
                SpeederSimEvent::RiderDismounted {
                    sim_id,
                    land_pos,
                    yaw,
                    nonlethal_chip_damage,
                    ..
                } => {
                    if let Some(area) = runner.server.area.as_mut() {
                        if let Some(Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) {
                            cr.data
                                .object
                                .set_orientation([yaw.cos(), yaw.sin(), 0.0].map(f32::to_bits));
                            if nonlethal_chip_damage > 0 {
                                let cur = cr.data.object.current_hit_points() as i32;
                                let clamped = (cur - nonlethal_chip_damage).max(1);
                                cr.data.object.current_hp = clamped as u32;
                                cr.data.current_hit_points_read = clamped as i16;
                            }
                        }
                        area.set_position(
                            ObjectId(sim_id),
                            land_pos.to_array().map(f32::to_bits),
                            true,
                        );
                    }
                }
            }
        }
        for ev in self.party_speeder.drain_events() {
            if let SpeederEvent::HudNotice(msg) = ev {
                self.pending_notices.push(TelosHudNotice {
                    text: msg,
                    color: [0.46, 0.94, 0.88],
                    duration_s: 3.4,
                });
            } else if let SpeederEvent::AutoDismountedForIndoor { reason, .. } = ev {
                self.pending_notices.push(TelosHudNotice {
                    text: reason,
                    color: [0.96, 0.82, 0.36],
                    duration_s: 3.2,
                });
            }
        }
    }

    fn sync_factions_and_resonances(&mut self, runner: &mut Runner) {
        // Strictly gated behind Citadel Restoration Droid delivery (`PR_REP_UNLOCKED != 0 ||
        // 203TEL_DroidInt_1 >= 4`): ZERO firing on Peragus, Harbinger, or pre-rescue Citadel!
        if !tsl_sim::faction_bridge::is_reputation_active(runner) {
            return;
        }
        // Single authoritative retail ledger sync -> emits White/Black Flag popups cleanly with
        // zero double-writer race against `faction_reputation.rs`!
        // On the very first sync of a newly loaded save (`!self.faction_seeded`), suppress
        // retroactive `StatusSummary` modal popups so loading a mid/late-game save never slams
        // open a 13-row pause modal on Frame 1 while still seeding standings silently.
        let seeded = self.faction_seeded;
        let pre_summary_len = runner.server.summary_events.len();
        let _ = tsl_sim::faction_bridge::poll_and_sync(runner);
        if !seeded && runner.server.summary_events.len() > pre_summary_len {
            let tail = runner.server.summary_events.split_off(pre_summary_len);
            for ev in tail {
                if ev.0 != tsl_sim::faction_bridge::SUMMARY_EVENT_REP_GAINED
                    && ev.0 != tsl_sim::faction_bridge::SUMMARY_EVENT_REP_LOST
                {
                    runner.server.summary_events.push(ev);
                }
            }
        }
        let snap = snapshot_from_runner(runner);
        let resonances = evaluate_resonances(&snap);
        let newly_active = persist_active_resonances(&mut runner.server.globals, &resonances);
        self.faction_seeded = true;
        if seeded {
            for res_id in newly_active {
                let title = resonances
                    .iter()
                    .find(|r| r.def.id == res_id)
                    .map_or("FORCE ECHO", |r| r.def.title);
                self.pending_notices.push(TelosHudNotice {
                    text: format!("RESONANCE: {title}"),
                    color: [0.74, 0.54, 1.0],
                    duration_s: 3.6,
                });
            }
        }
        self.last_faction_snapshot = Some(snap);
    }

    /// Spawns lightweight, walkmesh-clamped interactive Telos `+INT` epiphany nodes (`pr_tel_epi1..3`)
    /// and outside-Ebon-Hawk Kreia Force Sight meditation hook (`pr_tel_kreia_m`) so every Golem
    /// narrative dialogue is 100% reachable live in-game with zero dead code.
    fn ensure_golem_epiphany_and_meditation_hooks(&mut self, runner: &mut Runner, module: &str) {
        let stats = ExileNarrativeStats::from_runner(runner);
        // Refresh dynamic epiphany & meditation DLGs for the player's current stats/skills.
        for (resref, src) in [
            (DLG_EPIPHANY_SURFACE, EpiphanySource::SurfaceHarmonicArrays),
            (DLG_EPIPHANY_BASE, EpiphanySource::MilitaryBaseAnomalyLogs),
            (DLG_EPIPHANY_KREIA, EpiphanySource::KreiaDialecticOfScars),
        ] {
            runner
                .server
                .dialogue
                .register_custom_dlg(resref, build_epiphany_dlg(src, &stats));
        }
        if self
            .golem_narrative
            .can_offer_kreia_outside_meditation(module, Some(runner))
            && is_kreia_active_and_conscious(runner)
        {
            runner
                .server
                .dialogue
                .register_custom_dlg(DLG_KREIA_EXT_MEDITATE, build_kreia_meditation_dlg(&stats));
            if spawn_telos_narrative_placeable(
                runner,
                b"pr_kreia_med",
                "Quiet Reflection: Kreia's Lesson",
                DLG_KREIA_EXT_MEDITATE,
                "pr_kmed_use",
                34,
                None,
            ) {
                self.placeables_dirty = true;
            }
        }

        let spec: Option<(&[u8], &str, &str, EpiphanySource, [f32; 3])> = match module {
            "231tel" => Some((
                b"pr_epi_surf",
                "Ithorian Harmonic Relay",
                DLG_EPIPHANY_SURFACE,
                EpiphanySource::SurfaceHarmonicArrays,
                [238.5, 267.5, 111.2],
            )),
            "232tel" => Some((
                b"pr_epi_base",
                "Sublevel Telemetry Console",
                DLG_EPIPHANY_BASE,
                EpiphanySource::MilitaryBaseAnomalyLogs,
                [100.0, 118.0, 6.88],
            )),
            "233tel" => Some((
                b"pr_epi_kreia",
                "Scorched Ridge Overlook",
                DLG_EPIPHANY_KREIA,
                EpiphanySource::KreiaDialecticOfScars,
                [196.0, 212.0, 99.0],
            )),
            _ => None,
        };
        if let Some((tag, display_name, dlg, src, hint_pos)) = spec
            && !is_epiphany_claimed(runner, src)
            && spawn_telos_narrative_placeable(
                runner,
                tag,
                display_name,
                dlg,
                "pr_epi_use",
                34,
                Some(hint_pos),
            )
        {
            self.placeables_dirty = true;
        }
    }
}

fn spawn_telos_narrative_placeable(
    runner: &mut Runner,
    tag: &[u8],
    display_name: &str,
    dlg_resref: &str,
    on_used_script: &str,
    appearance: u32,
    hint_pos: Option<[f32; 3]>,
) -> bool {
    let existing_id = runner.server.area.as_ref().and_then(|area| {
        area.list.iter().find_map(|&oid| match area.get(oid) {
            Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some(oid),
            _ => None,
        })
    });
    if let Some(oid) = existing_id {
        if let Some(area) = runner.server.area.as_mut()
            && let Some(Thing::Placeable(p)) = area.objects.get_mut(&oid)
        {
            if p.scripts[12].is_empty() && !on_used_script.is_empty() {
                p.scripts[12] = on_used_script.as_bytes().to_vec();
            }
            p.useable = 1;
        }
        return false;
    }
    let pos = {
        let Some(area) = runner.server.area.as_ref() else {
            return false;
        };
        let pc_pos = runner
            .server
            .party
            .creatures
            .first()
            .and_then(|&cid| area.creature(ObjectId(cid)))
            .map(|c| c.data.object.position())
            .unwrap_or([0.0, 0.0, 0.0]);
        let raw_pos = hint_pos.unwrap_or([pc_pos[0] + 1.8, pc_pos[1] + 1.2, pc_pos[2]]);
        match tsl_walkmesh::compute_height(
            &area.walkmesh,
            [raw_pos[0], raw_pos[1], raw_pos[2] + 1.5],
            true,
            None,
        ) {
            Ok((gz, found)) if found.room.is_some() => [raw_pos[0], raw_pos[1], gz],
            _ => raw_pos,
        }
    };
    let id = runner.server.ids.allocate(false);
    let mut pl = tsl_world::Placeable::new(id);
    pl.object.tag = tag.to_vec();
    let mut tmpl = [0u8; 16];
    let tn = tag.len().min(16);
    tmpl[..tn].copy_from_slice(&tag[..tn]);
    pl.template = tmpl;
    pl.appearance = appearance;
    pl.useable = 1;
    pl.is_static = 0;
    pl.has_inventory = 0;
    pl.object.plot = 1;
    pl.object.max_hp = 500;
    pl.object.current_hp = 500;
    for slot in &mut pl.scripts {
        slot.clear();
    }
    if !on_used_script.is_empty() {
        pl.scripts[12] = on_used_script.as_bytes().to_vec();
    }
    let mut conv = [0u8; 16];
    let cn = dlg_resref.len().min(16);
    conv[..cn].copy_from_slice(&dlg_resref.as_bytes()[..cn]);
    pl.conversation = conv;
    pl.object.set_position(pos.map(f32::to_bits), false);
    pl.loc_name = tsl_world::loc::Loc {
        strref: u32::MAX,
        strings: vec![(0, display_name.as_bytes().to_vec())],
        fetched: false,
    };
    runner.server.module.tags.add(&pl.object.tag, id.0);
    runner
        .server
        .made
        .push((tsl_nwscript::commands::kind::PLACEABLE, id.0));
    if let Some(area) = runner.server.area.as_mut() {
        pl.object.area = area.header.id;
        let resman = &runner.server.resman;
        let read_file = |name: &str, ty: tsl_formats::ResType| resman.read(name, ty).ok().flatten();
        area.place_placeable(pl, &runner.server.rules, &read_file);
        true
    } else {
        false
    }
}

fn is_telos_ascent_live(runner: &Runner, module: &str) -> bool {
    let tsf_hail_done = i32::from(
        tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            b"PR_TSF_HAIL_DONE",
        )
        .1,
    );
    let escape_telos = i32::from(
        tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            b"262TEL_Escape_Telos",
        )
        .1,
    );
    let ebo_bg = i32::from(
        tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            b"003EBO_BACKGROUND",
        )
        .1,
    );
    let active_dlg_owner = tsl_sim::dialogue::running(runner).or_else(|| {
        let owner = runner.server.dialogue.gui_owner;
        (runner.server.dialogue.gui_state != 0 && owner != 0 && owner != INVALID).then_some(owner)
    });
    let dlg_is_tsf_hail = active_dlg_owner.is_some_and(|owner| {
        runner
            .server
            .dialogue
            .last_conversation
            .eq_ignore_ascii_case(b"pr_tsf_hail")
            || runner.server.area.as_ref().is_some_and(|area| {
                matches!(
                    area.get(ObjectId(owner)),
                    Some(Thing::Placeable(p))
                        if p.object.tag.eq_ignore_ascii_case(b"pr_tsf_comm")
                )
            })
    });
    let holo_creature_present = runner.server.area.as_ref().is_some_and(|area| {
        area.list.iter().any(|&oid| {
            matches!(
                area.get(oid),
                Some(Thing::Creature(c))
                    if c.data.object.tag.eq_ignore_ascii_case(b"pr_tsf_holo")
                        || c.data.object.tag.eq_ignore_ascii_case(b"pr_tsf_korr")
            )
        })
    });
    let holocall_active = dlg_is_tsf_hail || holo_creature_present;
    telos_ascent_skybox::is_telos_ascent_active(
        module,
        tsf_hail_done,
        escape_telos,
        ebo_bg,
        holocall_active,
    )
}

fn is_malachor_emperor_threshold_live(runner: &Runner) -> bool {
    if tsl_nwscript::commands::globals::get_value_number(
        &runner.server.globals,
        b"PR_EMPEROR_STATE",
    )
    .1 > 0
        || tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            b"PR_EMP_UNLOCK",
        )
        .1 > 0
        || tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            b"PR_EMP_OUTCOME",
        )
        .1 > 0
    {
        return true;
    }
    runner.server.area.as_ref().is_some_and(|area| {
        area.list.iter().any(|&oid| match area.get(oid) {
            Some(Thing::Placeable(p)) => {
                p.object.tag.eq_ignore_ascii_case(b"pr_emp_throne")
                    || p.object.tag.eq_ignore_ascii_case(b"pr_emp_gate")
            }
            Some(Thing::Creature(c)) => c.data.object.tag.eq_ignore_ascii_case(b"pr_emp_boss"),
            _ => false,
        })
    })
}

fn creature_is_hostile(runner: &Runner, cid: u32, pc_id: u32, faction: u32) -> bool {
    if runner.server.factions.count > 0 {
        runner
            .reputation(cid, pc_id)
            .map_or(matches!(faction, 1 | 3), |r| r <= 10)
    } else {
        matches!(faction, 1 | 3)
    }
}

fn emit_deflect_feedback(scene: &mut Scene, pos: Vec3) {
    sound_calls::push(Call::OneShot {
        sound: "cb_ht_saber1".to_string(),
        at: pos.to_array(),
        group: 13,
        pitch: 1.0,
    });
    let _ = scene.add_visual_effect(&VfxRequest {
        visual: 1004,
        once: true,
        on: On::Point(pos),
        other: None,
        source_flag: 0,
        target_flag: 0,
        size: None,
    });
}

fn apply_walkmesh_knockback(runner: &mut Runner, sim_id: u32, vel: Vec3) {
    let impulse = vel.truncate();
    if impulse.length_squared() < 0.04 {
        return;
    }
    let Some(area) = runner.server.area.as_mut() else {
        return;
    };
    let Some(cr) = area.creature(ObjectId(sim_id)) else {
        return;
    };
    let cur = Vec3::from(cr.data.object.position());
    let disp = impulse.clamp_length_max(2.2) * 0.25;
    let next_xy = cur.truncate() + disp;
    if let Ok((gz, found)) = tsl_walkmesh::compute_height(
        &area.walkmesh,
        [next_xy.x, next_xy.y, cur.z + 0.5],
        true,
        None,
    ) && found.room.is_some()
        && (gz - cur.z).abs() <= 1.25
    {
        area.set_position(
            ObjectId(sim_id),
            [next_xy.x, next_xy.y, gz].map(f32::to_bits),
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_render::telos_merc_ai::TelosStaggerThreatKind;

    fn set_num_global(runner: &mut Runner, name: &str, val: u8) {
        tsl_sim::undivided::set_global(&mut runner.server, name, val);
    }

    fn test_runner_with_placeable(module: &str, placeable_id: u32, tag: &[u8]) -> Runner {
        let mut server = tsl_sim::server::Server::blank_for_test();
        server.module.name = module.to_string();
        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 0,
            walk_check: 0,
            line_of_sight: 0,
            all: 0,
        };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        if placeable_id != 0 {
            let oid = ObjectId(placeable_id);
            let mut pl = tsl_world::Placeable::new(oid);
            pl.object.tag = tag.to_vec();
            area.list.push(oid);
            area.objects.insert(oid, Thing::Placeable(Box::new(pl)));
        }
        server.area = Some(area);
        Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap())
    }

    #[test]
    fn stagger_impact_queues_without_prearming_and_confirmed_cooldown_arms_both() {
        let mut rt = TelosOverhaulRuntime::new();
        let mut scene = Scene::blank();
        let pc_id = 0x8000_0010;
        let impact = TelosStaggerThreat::new(
            77,
            TelosStaggerThreatKind::VeteranHeavyMeleeCleave,
            TelosStaggerThreatPhase::Impact,
            0x8000_0099,
            pc_id,
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            16,
            10,
            3,
            0.0,
        );

        rt.dispatch_telos_stagger_threats(&[impact], pc_id, &mut scene);

        // Unresolved Impact must NEVER emit a fake "STAGGERED!" banner or pre-arm cooldowns.
        assert!(
            rt.take_pending_notices().is_empty(),
            "unresolved Impact must not emit fake STAGGERED/RESISTED HUD banners"
        );
        assert!(
            !rt.merc_ctrl.is_target_on_stagger_cooldown(pc_id)
                && !rt.swoop_driveby.is_target_on_stagger_cooldown(pc_id),
            "Impact queueing must never pre-arm anti-stunlock cooldown before authoritative save"
        );

        let queued = rt.take_pending_stagger_threats();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].threat_id, 77);
        assert!(rt.take_pending_stagger_threats().is_empty());

        // Confirmed failed-save cooldown bridges cleanly to BOTH merc and swoop controllers.
        rt.record_confirmed_stagger_cooldown(pc_id, TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S);
        assert!(rt.merc_ctrl.is_target_on_stagger_cooldown(pc_id));
        assert!(rt.swoop_driveby.is_target_on_stagger_cooldown(pc_id));

        // Queue obeys MAX_PENDING_STAGGER_EVENTS cap (dropping oldest) and clears on leave.
        let flood: Vec<TelosStaggerThreat> = (1..=80u64)
            .map(|id| {
                TelosStaggerThreat::new(
                    id,
                    TelosStaggerThreatKind::HeavyRepeaterFocusBurst,
                    TelosStaggerThreatPhase::Impact,
                    0x8000_0099,
                    pc_id,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    14,
                    8,
                    2,
                    0.0,
                )
            })
            .collect();
        rt.dispatch_telos_stagger_threats(&flood, pc_id, &mut scene);
        assert_eq!(rt.pending_stagger_threats.len(), MAX_PENDING_STAGGER_EVENTS);
        assert_eq!(rt.pending_stagger_threats.first().unwrap().threat_id, 17);
        assert_eq!(rt.pending_stagger_threats.last().unwrap().threat_id, 80);

        rt.reset_for_module_leave(None);
        assert!(rt.take_pending_stagger_threats().is_empty());
    }

    #[test]
    fn ascent_holocall_and_emperor_threshold_predicates_cover_live_tsf_hail_and_cycles_echoes() {
        let comm_id = 0x8000_0500;
        let mut runner = test_runner_with_placeable("003ebo", comm_id, b"pr_tsf_comm");
        set_num_global(&mut runner, "PR_TSF_HAIL_DONE", 0);
        set_num_global(&mut runner, "262TEL_Escape_Telos", 1);
        set_num_global(&mut runner, "003EBO_BACKGROUND", 8);

        // Post-Polar departure with persistent pr_tsf_comm but NO active dialogue -> false.
        assert!(!is_telos_ascent_live(&runner, "003ebo"));

        // Active pr_tsf_hail owned by pr_tsf_comm activates skybox even on ebo_bg == 8!
        runner.server.dialogue.gui_state = 1;
        runner.server.dialogue.gui_owner = comm_id;
        runner.server.dialogue.last_conversation = b"pr_tsf_hail".to_vec();
        assert!(is_telos_ascent_live(&runner, "003ebo"));

        // Setting PR_TSF_HAIL_DONE = 1 mid-speech must NOT snap the skybox off while dialog runs!
        set_num_global(&mut runner, "PR_TSF_HAIL_DONE", 1);
        assert!(is_telos_ascent_live(&runner, "003ebo"));

        // Closing the dialogue cleanly restores vanilla skybox even though pr_tsf_comm persists.
        runner.server.dialogue.gui_state = 0;
        runner.server.dialogue.gui_owner = 0;
        assert!(!is_telos_ascent_live(&runner, "003ebo"));

        // Standalone cycles_echoes Emperor Threshold on 907mal: pr_emp_gate / PR_EMP_UNLOCK / PR_EMP_OUTCOME.
        let mut mal_blank = test_runner_with_placeable("907mal", 0, b"");
        assert!(!is_malachor_emperor_threshold_live(&mal_blank));
        set_num_global(&mut mal_blank, "PR_EMP_UNLOCK", 1);
        assert!(is_malachor_emperor_threshold_live(&mal_blank));

        let mut mal_outcome = test_runner_with_placeable("907mal", 0, b"");
        set_num_global(&mut mal_outcome, "PR_EMP_OUTCOME", 2);
        assert!(is_malachor_emperor_threshold_live(&mal_outcome));

        let mal_gate = test_runner_with_placeable("907mal", 0x8000_0600, b"pr_emp_gate");
        assert!(is_malachor_emperor_threshold_live(&mal_gate));
    }
}
