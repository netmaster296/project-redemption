//! Opt-in Redeemed KOTOR Combat Engine V2 Playtest Controller.
//!
//! Activated ONLY when `redemption` is invoked with `--redeemed-pack <MANIFEST.toml>` or
//! `--gui redeemed_controls`. When inactive, vanilla `redemption` behavior is 100% unchanged.
//!
//! Unifies:
//! - Unified smoothstep `PoseGraph` locomotion + combat blending (`play.pose_override = true` always)
//! - Branching `X`/`Y` fighting-game combo tree + `Evade -> X/Y` dodge counters + soft target magnetism
//! - KOTOR II RPG stats (`STR/DEX/CON/INT/WIS/CHA`, DEX-scaled dodge distance, Master Force Speed & Valor)
//! - 5 castable Force Powers (Push, Lightning, Master Speed, Master Valor, Heal) with real VFX & audio
//! - Live interactive Sparring Arena (Sith Marauder + Echani Duelist, lock-on, damage numbers, Training/Active Duel)
//! - Diegetic Combat HUD, 0.22× Bullet-Time Radial Style Wheel & 4-Tab GTA VI–style Overlay (`redeemed_hud.rs`)

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use glam::{Vec2, Vec3};
use tsl_anim::{
    ActorId, ClipMetadataCatalog, ClipPackRegistry, ClipPlayback, CombatAnimMode, CombatInput,
    ComboTransition, ExtendedRigSolver, FiredAnimEvent, HitCursor, HitstopCoordinator, HitstopKind,
    LayerSlot, LightsaberForm, MovePhase, PackManifest, RobeClothSim, TwoHandHiltLockIK,
    UnclampedWalkmesh, WalkmeshClamp, WeaponWield, form_base_tempo, smootherstep,
    two_hand_hilt_lock_target_weight,
};
use tsl_formats::mdl::Model;
use tsl_render::anim_runtime::{RedeemedAnimController, TslWalkmeshClamp};
use tsl_render::area::{ObjectKind, Placed};
use tsl_render::camera::Camera;
use tsl_render::follow::{CameraStyle, FollowCamera, FollowInput, direction_of, yaw_of};
use tsl_render::gamepad::{self, Pad, PadFrame, button as pad_btn};
use tsl_render::player::World;
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_render::saber::Trail;
use tsl_render::scene::Scene;
use tsl_render::vfx::{On, Request as VfxRequest};
use tsl_render::window::{Play, PlaytestHook};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::redeemed_hud::{
    BTN_RESET_RECT, BTN_RESUME_RECT, CALLOUTS, DamagePopupHud, EnemyHudInfo,
    FORCE_JUMP_TOGGLE_RECT, FontAtlasData, ForceWaveRingVfx, HudSnapshot, ImpactSparkBurstVfx,
    ImpactVfxKind, RadialWheelState, RedeemedUiRenderer, TAB_AUDIO_RECT, TAB_CTRL_RECT,
    TAB_KBM_RECT, TAB_MOVE_RECT, TAB_STATS_RECT, UI_H, UI_W, WheelStyle, audio_minus_rect,
    audio_plus_rect, audio_row_rect, audio_slider_track_rect, force_form_btn_rect, key_row_rect,
    load_kotor_font, power_upgrade_btn_rect, rect_contains, stat_minus_rect, stat_plus_rect,
    stat_row_rect,
};

/// Canonical player actor ID for `RedeemedAnimController` & `HitstopCoordinator`.
const PLAYER_ACTOR_ID: ActorId = 1;
/// Synthetic opponent ID for manual hitstop test pulses.
const DUMMY_TARGET_ACTOR_ID: ActorId = 9_999;
/// Canonical single lightsaber model attached to unarmed stand-in players for Forms 1–7.
const PLAYTEST_SABER_MODEL: &str = "w_lghtsbr_001";
/// Crimson lightsaber model for the Sith Marauder sparring opponent (falls back to `w_lghtsbr_001`).
const SITH_SABER_MODEL: &str = "w_lghtsbr_002";
/// Violet lightsaber model for the Makashi Duelist Gauntlet opponent (falls back to `w_lghtsbr_002`).
const VIOLET_SABER_MODEL: &str = "w_lghtsbr_005";
/// Mandalorian blaster rifle / pistol models & glowing red laser bolt projectile model.
const MANDO_RIFLE_MODEL: &str = "w_blstrrfl_001";
const MANDO_PISTOL_MODEL: &str = "w_blstrpstl_001";
const BLASTER_BOLT_MODEL: &str = "w_laserfire_r";
const BLASTER_BOLT_POOL_SIZE: usize = 6;
/// Force-Jump Aerial Enemy-Vault tuning constants.
const FORCE_JUMP_COOLDOWN_S: f32 = 1.8;
const FLANK_ADVANTAGE_DURATION_S: f32 = 1.8;
const FLANK_ADVANTAGE_CRIT_BONUS: f32 = 0.35;
const FORCE_JUMP_MIN_DIST_M: f32 = 1.2;
const FORCE_JUMP_MAX_DIST_M: f32 = 5.8;
const FORCE_JUMP_LAND_BEHIND_M: f32 = 1.65;
const FORCE_JUMP_PEAK_HEIGHT_M: f32 = 2.15;
/// Authentic KOTOR II VFX IDs for Mandalorian Gunslinger blaster combat & Force Wave impact.
const VFX_BLASTER_RAPID_MUZZLE: u16 = 4022;
const VFX_BLASTER_DEFLECTION: u16 = 4023;
const VFX_BLASTER_IMPACT: u16 = 4024;
const VFX_BLASTER_POWER_CHARGE: u16 = 4038;
/// KOTOR II `baseitems.2da` row for a single-blade lightsaber (used for `weaponsounds.2da`).
const BASE_ITEM_LIGHTSABER: u32 = 8;
/// Base `pmbim` evade curve travel distance (`1.25 m * 1.06 animation_scale`).
const BASE_EVADE_CURVE_M: f32 = 1.325;
/// Bullet-time dt scale while the Radial Style Wheel is held open.
const WHEEL_BULLET_TIME_SCALE: f32 = 0.22;
/// Bullet-time dt scale triggered on a Perfect Evade (`0.35x` for `0.38 s` real time).
const PERFECT_EVADE_TIME_SCALE: f32 = 0.35;
const PERFECT_EVADE_SLOWMO_DURATION_S: f32 = 0.38;
/// Base Perfect Parry timing window (`220 ms`; extended `+80 ms` to `300 ms` in Form III Soresu!).
const BASE_PARRY_WINDOW_S: f32 = 0.22;
/// Post-cast lightsaber re-ignition delay (seconds) after open-handed Force Storm / Lightning /
/// Wave / Push finishes so the character's right hand blends smoothly back into ready-stance
/// guard grip BEFORE igniting the blade (prevents self-impaling blade poses!).
const SABER_POST_CAST_REIGNITE_DELAY_S: f32 = 0.20;
/// Fiery crimson-amber body shell VFX (`VFX_DUR_FLAME_BUMP_OUT`) for Unblockable Heavy telegraphs
/// (kept `once: false` and deleted immediately on hit/stagger/guard-break/KO — NEVER royal blue!).
const UNBLOCKABLE_TELEGRAPH_VFX: u16 = 2062;
/// Razer USB Vendor ID and Wolverine V3 Pro Product ID.
pub const RAZER_VID: u16 = 0x1532;
pub const WOLVERINE_V3_PRO_PID: u16 = 0x0A57;

// ============================================================================
// 1. Pack Manifest Loader
// ============================================================================

/// Loaded `redeemed_anim.toml` pack manifest, registry, and sidecar file paths.
#[derive(Clone, Debug)]
pub struct LoadedRedeemedPack {
    pub manifest_path: PathBuf,
    pub controls_path: PathBuf,
    pub controller_image_path: PathBuf,
    pub manifest: PackManifest,
    pub registry: ClipPackRegistry,
}

impl LoadedRedeemedPack {
    pub fn load(path: &Path) -> Result<Self, String> {
        let manifest_path = if path.is_dir() { path.join(tsl_anim::MANIFEST_FILENAME) } else { path.to_path_buf() };
        let manifest = PackManifest::load(&manifest_path)
            .map_err(|e| format!("--redeemed-pack {}: {e}", manifest_path.display()))?;
        let mut registry = ClipPackRegistry::redeemed();
        registry
            .register_manifest(&manifest)
            .map_err(|e| format!("--redeemed-pack {}: {e}", manifest_path.display()))?;
        let pack_dir = manifest_path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let controls_path = pack_dir.join("redeemed_controls.toml");
        let controller_image_path = pack_dir.join("ui").join("controller_razer_v3.png");
        Ok(Self { manifest_path, controls_path, controller_image_path, manifest, registry })
    }

    pub fn mount_into(&self, res: &mut Resources) {
        res.set_anim_packs(self.registry.clone());
    }

    pub fn build_catalog(&self, chain: &[Rc<Model>]) -> Result<ClipMetadataCatalog, String> {
        let mut catalog = ClipMetadataCatalog::new();
        for model in chain.iter().rev() {
            catalog.ingest_model(model);
        }
        for toml_str in self.registry.active_movesets() {
            catalog
                .apply_moveset_toml(toml_str)
                .map_err(|e| format!("redeemed moveset: {e}"))?;
        }
        Ok(catalog)
    }
}

// ============================================================================
// 2. KOTOR II RPG Combat Stats, Authentic TSL Forms & Upgradeable Force Tiers
// ============================================================================

/// Authentic KOTOR II base-game Lightsaber Form stat modifiers (`kotor_tsl_mechanics.md` §3.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightsaberFormModifiers {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub atk_bonus: i32,
    pub atk_vs_saber_bonus: i32,
    pub dmg_bonus: i32,
    pub def_all: i32,
    pub def_vs_target: i32,
    pub force_save: i32,
    pub crit_threat_delta: f32,
    pub crit_multiplier: f32,
    pub parry_window_bonus_s: f32,
    pub guard_break_bonus: f32,
    pub tempo: f32,
    pub hud_summary: &'static str,
}

impl LightsaberFormModifiers {
    /// Net Defense modifier against either the primary engaged target or a flanking/outnumbering foe.
    #[inline]
    pub fn net_defense(self, vs_primary_target: bool) -> i32 {
        self.def_all + if vs_primary_target { self.def_vs_target } else { 0 }
    }

    /// Active Perfect Parry timing window in seconds (`0.22 s` standard, `0.30 s` in Form III Soresu).
    #[inline]
    pub fn parry_window_s(self) -> f32 {
        BASE_PARRY_WINDOW_S + self.parry_window_bonus_s
    }
}

/// Returns authentic KOTOR II base-game combat modifiers for each of the 7 Lightsaber Forms.
pub fn lightsaber_form_modifiers(form: LightsaberForm) -> LightsaberFormModifiers {
    let tempo = form_base_tempo(form);
    match form {
        LightsaberForm::ShiiCho => LightsaberFormModifiers {
            name: "FORM I // SHII-CHO",
            subtitle: "DETERMINATION",
            atk_bonus: 1,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: 3,
            def_vs_target: -3,
            force_save: 0,
            crit_threat_delta: 0.0,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.0,
            tempo,
            hud_summary: "0.86X | ATK +1 | DEF +3 CROWD / +0 1V1",
        },
        LightsaberForm::Makashi => LightsaberFormModifiers {
            name: "FORM II // MAKASHI",
            subtitle: "CONTENTION",
            atk_bonus: 0,
            atk_vs_saber_bonus: 3,
            dmg_bonus: 3,
            def_all: 0,
            def_vs_target: 0,
            force_save: 2,
            crit_threat_delta: 0.0,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.0,
            tempo,
            hud_summary: "0.90X | +3 VS SABER | DMG +3 | F.SAVE +2",
        },
        LightsaberForm::Soresu => LightsaberFormModifiers {
            name: "FORM III // SORESU",
            subtitle: "RESILIENCE",
            atk_bonus: 0,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: 0,
            def_vs_target: 2,
            force_save: 0,
            crit_threat_delta: -0.05,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.080,
            guard_break_bonus: 1.0,
            tempo,
            hud_summary: "0.82X | DEF +2 | PARRY +80MS | CRIT -5%",
        },
        LightsaberForm::Ataru => LightsaberFormModifiers {
            name: "FORM IV // ATARU",
            subtitle: "AGGRESSION",
            atk_bonus: 0,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: -2,
            def_vs_target: 5,
            force_save: 0,
            crit_threat_delta: 0.05,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.0,
            tempo,
            hud_summary: "0.94X | DEF +3 1V1 / -2 ALL | CRIT +5%",
        },
        LightsaberForm::Shien => LightsaberFormModifiers {
            name: "FORM V // DJEM SO",
            subtitle: "PERSEVERANCE",
            atk_bonus: 2,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: 0,
            def_vs_target: -5,
            force_save: 0,
            crit_threat_delta: 0.0,
            crit_multiplier: 3.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.40,
            tempo,
            hud_summary: "0.74X | ATK +2 | 3.0X CRIT | GUARD CRUSH",
        },
        LightsaberForm::Niman => LightsaberFormModifiers {
            name: "FORM VI // NIMAN",
            subtitle: "MODERATION",
            atk_bonus: 1,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: 1,
            def_vs_target: 0,
            force_save: 1,
            crit_threat_delta: 0.0,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.0,
            tempo,
            hud_summary: "0.86X | ATK +1 | DEF +1 | F.SAVE +1",
        },
        LightsaberForm::Juyo => LightsaberFormModifiers {
            name: "FORM VII // JUYO",
            subtitle: "FEROCITY",
            atk_bonus: 0,
            atk_vs_saber_bonus: 0,
            dmg_bonus: 0,
            def_all: -4,
            def_vs_target: 2,
            force_save: -4,
            crit_threat_delta: 0.12,
            crit_multiplier: 2.0,
            parry_window_bonus_s: 0.0,
            guard_break_bonus: 1.15,
            tempo,
            hud_summary: "0.98X | CRIT +12% | DEF -2 | F.SAVE -4",
        },
    }
}

/// Authentic KOTOR II Force Forms (`None`, `Channel`, `Affinity`, `Potency`, `Mastery`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ForceForm {
    #[default]
    None,
    Channel,
    Affinity,
    Potency,
    Mastery,
}

/// Exact KOTOR II base-game Force Form modifiers applied to FP regen, Force damage, cost & duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForceFormModifiers {
    pub dmg_mult: f32,
    pub flat_dmg: i32,
    pub fp_cost_mult: f32,
    pub combat_fp_regen_mult: f32,
    pub duration_mult: f32,
    pub opp_force_save: i32,
    pub stun_potency_mult: f32,
    pub your_force_save: i32,
}

impl ForceForm {
    pub const ALL: [Self; 5] = [Self::None, Self::Channel, Self::Affinity, Self::Potency, Self::Mastery];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&f| f == self).unwrap_or(0)
    }

    pub fn step(self, delta: i32) -> Self {
        let idx = self.index() as i32;
        Self::ALL[(idx + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "standard" | "off" => Some(Self::None),
            "channel" | "force_channel" => Some(Self::Channel),
            "affinity" | "force_affinity" => Some(Self::Affinity),
            "potency" | "force_potency" => Some(Self::Potency),
            "mastery" | "force_mastery" => Some(Self::Mastery),
            _ => None,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "STANDARD",
            Self::Channel => "CHANNEL",
            Self::Affinity => "AFFINITY",
            Self::Potency => "POTENCY",
            Self::Mastery => "MASTERY",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::None => "STANDARD FORCE",
            Self::Channel => "FORCE CHANNEL",
            Self::Affinity => "FORCE AFFINITY",
            Self::Potency => "FORCE POTENCY",
            Self::Mastery => "FORCE MASTERY",
        }
    }

    pub fn hud_badge(self) -> &'static str {
        match self {
            Self::None => "FORCE FORM: STANDARD  [D-L/R]",
            Self::Channel => "FORCE CHANNEL (+500% REGEN | +3 DMG)",
            Self::Affinity => "FORCE AFFINITY (+500% COMBAT REGEN)",
            Self::Potency => "FORCE POTENCY (+30% DMG | +20% COST)",
            Self::Mastery => "FORCE MASTERY (+50% DUR | -2 OPP SAVE)",
        }
    }

    pub fn detail_line(self) -> &'static str {
        match self {
            Self::None => "1.0X DMG  |  1.0X FP COST  |  1.0X REGEN  |  1.0X DUR",
            Self::Channel => "+500% COMBAT FP REGEN (6X)  |  +3 FORCE DMG  |  +2 F.SAVE",
            Self::Affinity => "+500% COMBAT FP REGEN (6X)  |  NO FP COST PENALTY",
            Self::Potency => "+30% FORCE POWER DAMAGE  |  +20% FP COST",
            Self::Mastery => "+50% DURATION  |  -2 OPP SAVE (+15% STUN)  |  -4 YOUR SAVE  |  +20% COST",
        }
    }

    pub fn banner_text(self) -> &'static str {
        match self {
            Self::None => "FORCE FORM // STANDARD (1.0X COST & DMG)",
            Self::Channel => "FORCE FORM // FORCE CHANNEL (+500% REGEN | +3 DMG | +2 SAVE)",
            Self::Affinity => "FORCE FORM // FORCE AFFINITY (+500% COMBAT FP REGEN)",
            Self::Potency => "FORCE FORM // FORCE POTENCY (+30% DMG | +20% COST)",
            Self::Mastery => "FORCE FORM // FORCE MASTERY (+50% DUR | -2 OPP SAVE | +20% COST)",
        }
    }

    pub fn modifiers(self) -> ForceFormModifiers {
        match self {
            Self::None => ForceFormModifiers {
                dmg_mult: 1.0,
                flat_dmg: 0,
                fp_cost_mult: 1.0,
                combat_fp_regen_mult: 1.0,
                duration_mult: 1.0,
                opp_force_save: 0,
                stun_potency_mult: 1.0,
                your_force_save: 0,
            },
            Self::Channel => ForceFormModifiers {
                dmg_mult: 1.0,
                flat_dmg: 3,
                fp_cost_mult: 1.0,
                combat_fp_regen_mult: 6.0,
                duration_mult: 1.0,
                opp_force_save: 0,
                stun_potency_mult: 1.0,
                your_force_save: 2,
            },
            Self::Affinity => ForceFormModifiers {
                dmg_mult: 1.0,
                flat_dmg: 0,
                fp_cost_mult: 1.0,
                combat_fp_regen_mult: 6.0,
                duration_mult: 1.0,
                opp_force_save: 0,
                stun_potency_mult: 1.0,
                your_force_save: 0,
            },
            Self::Potency => ForceFormModifiers {
                dmg_mult: 1.30,
                flat_dmg: 0,
                fp_cost_mult: 1.20,
                combat_fp_regen_mult: 1.0,
                duration_mult: 1.0,
                opp_force_save: 0,
                stun_potency_mult: 1.0,
                your_force_save: 0,
            },
            Self::Mastery => ForceFormModifiers {
                dmg_mult: 1.0,
                flat_dmg: 0,
                fp_cost_mult: 1.20,
                combat_fp_regen_mult: 1.0,
                duration_mult: 1.50,
                opp_force_save: -2,
                stun_potency_mult: 1.15,
                your_force_save: -4,
            },
        }
    }
}

/// Upgradeable Force Power progression tiers (`1..=3` for each of the 5 Force lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForcePowerTiers {
    pub push: u8,
    pub lightning: u8,
    pub speed: u8,
    pub valor: u8,
    pub heal: u8,
}

impl Default for ForcePowerTiers {
    fn default() -> Self {
        Self { push: 2, lightning: 2, speed: 2, valor: 2, heal: 2 }
    }
}

impl ForcePowerTiers {
    pub fn tier_of(&self, power: ForcePower) -> u8 {
        match power {
            ForcePower::Push => self.push.clamp(1, 3),
            ForcePower::Lightning => self.lightning.clamp(1, 3),
            ForcePower::Speed => self.speed.clamp(1, 3),
            ForcePower::Valor => self.valor.clamp(1, 3),
            ForcePower::Heal => self.heal.clamp(1, 3),
        }
    }

    pub fn set_tier(&mut self, power: ForcePower, tier: u8) {
        let clamped = tier.clamp(1, 3);
        match power {
            ForcePower::Push => self.push = clamped,
            ForcePower::Lightning => self.lightning = clamped,
            ForcePower::Speed => self.speed = clamped,
            ForcePower::Valor => self.valor = clamped,
            ForcePower::Heal => self.heal = clamped,
        }
    }

    pub fn upgrade(&mut self, power: ForcePower) -> Option<u8> {
        let cur = self.tier_of(power);
        if cur >= 3 {
            return None;
        }
        let next = cur + 1;
        self.set_tier(power, next);
        Some(next)
    }
}

/// Live KOTOR II RPG attributes, HP/FP pools, Force Form, Power Tiers, Buff timers & derived metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterCombatStats {
    pub level: u8,
    pub str_base: u8,
    pub dex_base: u8,
    pub con_base: u8,
    pub int_base: u8,
    pub wis_base: u8,
    pub cha_base: u8,
    pub hp: f32,
    pub max_hp: f32,
    pub fp: f32,
    pub max_fp: f32,
    /// Active KOTOR II Force Form (`None`, `Channel`, `Affinity`, `Potency`, `Mastery`).
    pub force_form: ForceForm,
    /// Upgradeable Force Power Tiers (`1..=3` across all 5 Force lines).
    pub force_tiers: ForcePowerTiers,
    /// Unspent Force Mastery Upgrade Points (starts at `3`; `+1` per Active Duel opponent defeated!).
    pub upgrade_points: u32,
    /// Active Force Speed remaining seconds & active cast tier (`1..=3`).
    pub force_speed_s: f32,
    pub force_speed_max_s: f32,
    pub active_speed_tier: u8,
    /// Active Force Valor remaining seconds & active cast tier (`1..=3`).
    pub force_valor_s: f32,
    pub force_valor_max_s: f32,
    pub active_valor_tier: u8,
    /// Seconds elapsed since the player last engaged/took damage (drives in-combat vs out-of-combat regen).
    pub out_of_combat_s: f32,
    /// Unlocks Force-Jump Aerial Enemy-Vault (`B` + Forward over locked foe -> Flank Advantage!).
    /// Defaults to `true` so players can experience aerial vaults immediately; toggleable in Tab 4!
    pub force_jump_unlocked: bool,
}

impl Default for CharacterCombatStats {
    /// Default Level 12 Jedi Exile build (`STR 14, DEX 16, CON 14, INT 12, WIS 16, CHA 14`).
    fn default() -> Self {
        Self {
            level: 12,
            str_base: 14,
            dex_base: 16,
            con_base: 14,
            int_base: 12,
            wis_base: 16,
            cha_base: 14,
            hp: 180.0,
            max_hp: 180.0,
            fp: 160.0,
            max_fp: 160.0,
            force_form: ForceForm::None,
            force_tiers: ForcePowerTiers::default(),
            upgrade_points: 3,
            force_speed_s: 0.0,
            force_speed_max_s: 22.0,
            active_speed_tier: 0,
            force_valor_s: 0.0,
            force_valor_max_s: 25.0,
            active_valor_tier: 0,
            out_of_combat_s: 10.0,
            force_jump_unlocked: true,
        }
    }
}

impl CharacterCombatStats {
    /// Initializes from a loaded savegame `Creature` if valid, otherwise Level 12 Jedi Exile defaults.
    pub fn from_creature(creature: Option<&tsl_world::Creature>) -> Self {
        let Some(c) = creature else {
            return Self::default();
        };
        let a = c.stats.abilities;
        // CreatureStats::abilities order is ["Str", "Dex", "Int", "Wis", "Con", "Cha"].
        if a[0] < 6 || a[1] < 6 {
            return Self::default();
        }
        let level = (c.stats.rules.classes[0].level as u16 + c.stats.rules.classes[1].level as u16)
            .clamp(1, 50) as u8;
        let str_base = a[0].clamp(8, 30);
        let dex_base = a[1].clamp(8, 30);
        let int_base = a[2].clamp(8, 30);
        let wis_base = a[3].clamp(8, 30);
        let con_base = a[4].clamp(8, 30);
        let cha_base = a[5].clamp(8, 30);
        let max_hp = (100.0 + level as f32 * 8.0 + Self::ability_mod(con_base) as f32 * level as f32).clamp(100.0, 600.0);
        let max_fp = (80.0 + level as f32 * 7.0 + Self::ability_mod(wis_base) as f32 * level as f32).clamp(80.0, 500.0);
        Self {
            level,
            str_base,
            dex_base,
            con_base,
            int_base,
            wis_base,
            cha_base,
            hp: max_hp,
            max_hp,
            fp: max_fp,
            max_fp,
            force_form: ForceForm::None,
            force_tiers: ForcePowerTiers::default(),
            upgrade_points: 3,
            force_speed_s: 0.0,
            force_speed_max_s: 22.0,
            active_speed_tier: 0,
            force_valor_s: 0.0,
            force_valor_max_s: 25.0,
            active_valor_tier: 0,
            out_of_combat_s: 10.0,
            force_jump_unlocked: true,
        }
    }

    #[inline]
    pub fn ability_mod(score: u8) -> i32 {
        (score as i32 - 10).div_euclid(2)
    }

    #[inline]
    pub fn effective_speed_tier(&self) -> u8 {
        if self.force_speed_s <= 0.0 {
            0
        } else if self.active_speed_tier > 0 {
            self.active_speed_tier.clamp(1, 3)
        } else {
            self.force_tiers.speed.clamp(1, 3)
        }
    }

    #[inline]
    pub fn effective_valor_tier(&self) -> u8 {
        if self.force_valor_s <= 0.0 {
            0
        } else if self.active_valor_tier > 0 {
            self.active_valor_tier.clamp(1, 3)
        } else {
            self.force_tiers.valor.clamp(1, 3)
        }
    }

    #[inline]
    pub fn valor_bonus(&self) -> u8 {
        match self.effective_valor_tier() {
            1 => 2,
            2 => 3,
            3 => 5,
            _ => 0,
        }
    }

    #[inline]
    pub fn effective_str(&self) -> u8 {
        self.str_base.saturating_add(self.valor_bonus())
    }

    #[inline]
    pub fn effective_dex(&self) -> u8 {
        self.dex_base.saturating_add(self.valor_bonus())
    }

    #[inline]
    pub fn effective_con(&self) -> u8 {
        self.con_base.saturating_add(self.valor_bonus())
    }

    #[inline]
    pub fn effective_int(&self) -> u8 {
        self.int_base.saturating_add(self.valor_bonus())
    }

    #[inline]
    pub fn effective_wis(&self) -> u8 {
        self.wis_base.saturating_add(self.valor_bonus())
    }

    #[inline]
    pub fn effective_cha(&self) -> u8 {
        self.cha_base.saturating_add(self.valor_bonus())
    }

    /// DEX-driven dodge distance (meters) scaled by Force Speed Tier (`+0.35 / +0.55 / +0.75 m`).
    pub fn dodge_distance_m(&self) -> f32 {
        let dex_mod = Self::ability_mod(self.effective_dex());
        let speed_bonus = match self.effective_speed_tier() {
            1 => 0.35,
            2 => 0.55,
            3 => 0.75,
            _ => 0.0,
        };
        (1.80 + dex_mod as f32 * 0.25 + speed_bonus).clamp(1.40, 4.20)
    }

    /// Root-motion multiplier mapping `pmbim`'s base `1.325 m` evade curve to `dodge_distance_m`.
    pub fn evade_distance_scale(&self) -> f32 {
        self.dodge_distance_m() / BASE_EVADE_CURVE_M
    }

    pub fn move_speed_mult(&self) -> f32 {
        match self.effective_speed_tier() {
            1 => 1.25,
            2 => 1.38,
            3 => 1.50,
            _ => 1.0,
        }
    }

    pub fn attack_rate_mult(&self) -> f32 {
        match self.effective_speed_tier() {
            1 => 1.00,
            2 => 1.18,
            3 => 1.30,
            _ => 1.0,
        }
    }

    pub fn saber_light_damage(&self) -> i32 {
        let atk_mod = Self::ability_mod(self.effective_str()).max(Self::ability_mod(self.effective_dex()));
        (24 + atk_mod * 4).max(10)
    }

    pub fn saber_heavy_damage(&self) -> i32 {
        let atk_mod = Self::ability_mod(self.effective_str()).max(Self::ability_mod(self.effective_dex()));
        (38 + atk_mod * 6).max(16)
    }

    pub fn unarmed_light_damage(&self) -> i32 {
        let atk_mod = Self::ability_mod(self.effective_str()).max(Self::ability_mod(self.effective_dex()));
        (18 + atk_mod * 4).max(8)
    }

    pub fn unarmed_heavy_damage(&self) -> i32 {
        let atk_mod = Self::ability_mod(self.effective_str()).max(Self::ability_mod(self.effective_dex()));
        (32 + atk_mod * 5).max(14)
    }

    pub fn crit_chance(&self) -> f32 {
        (0.10 + Self::ability_mod(self.effective_dex()).max(0) as f32 * 0.03).clamp(0.05, 0.45)
    }

    pub fn effective_crit_chance(&self, form: LightsaberForm) -> f32 {
        (self.crit_chance() + lightsaber_form_modifiers(form).crit_threat_delta).clamp(0.02, 0.75)
    }

    /// V4 combined crit chance including exponential combo-depth bonus (`+55%` on Step 5
    /// finishers like Makashi `X-Y-X-X-Y` HEART PIERCER) and Force-Jump Vault Flank Advantage (`+35%`)!
    pub fn effective_crit_chance_v4(
        &self,
        form: LightsaberForm,
        combo_crit_bonus: f32,
        flank_advantage: bool,
    ) -> f32 {
        let flank_bonus = if flank_advantage { FLANK_ADVANTAGE_CRIT_BONUS } else { 0.0 };
        (self.effective_crit_chance(form) + combo_crit_bonus + flank_bonus).clamp(0.02, 0.95)
    }

    /// Computes authentic KOTOR II Lightsaber Form–modified melee strike damage!
    #[allow(clippy::too_many_arguments)]
    pub fn compute_melee_damage(
        &self,
        form: LightsaberForm,
        armed: bool,
        heavy: bool,
        target_armed: bool,
        is_crit: bool,
        target_guard_broken: bool,
        is_flank: bool,
    ) -> i32 {
        let base = match (armed, heavy) {
            (true, false) => self.saber_light_damage(),
            (true, true) => self.saber_heavy_damage(),
            (false, false) => self.unarmed_light_damage(),
            (false, true) => self.unarmed_heavy_damage(),
        };
        let fm = lightsaber_form_modifiers(form);
        let eff_atk = fm.atk_bonus + if target_armed { fm.atk_vs_saber_bonus } else { 0 };
        // Makashi's +3 dmg (and atk bonuses) apply BEFORE crit multiplication so Makashi +3 multiplies on crit!
        let mut dmg = (base + fm.dmg_bonus + eff_atk).max(4) as f32;
        if is_crit {
            dmg *= fm.crit_multiplier; // 3.0x in Form V Shien/Djem So, 2.0x standard!
        }
        if target_guard_broken {
            dmg *= 1.45; // Guard-broken stagger punish!
        }
        if is_flank {
            dmg *= 1.20; // Flank behind enemy guard!
        }
        dmg.round().max(1.0) as i32
    }

    /// V4 combo-depth-scaled melee damage: applies exponential combo-depth multiplier
    /// (`0.70x -> 0.85x -> 1.05x -> 1.35x -> 1.85x` Step 5 finisher; `1.15x` neutral `Y`).
    #[allow(clippy::too_many_arguments)]
    pub fn compute_melee_damage_v4(
        &self,
        form: LightsaberForm,
        armed: bool,
        heavy: bool,
        target_armed: bool,
        is_crit: bool,
        target_guard_broken: bool,
        is_flank: bool,
        combo_dmg_mult: f32,
    ) -> i32 {
        let raw = self.compute_melee_damage(
            form,
            armed,
            heavy,
            target_armed,
            is_crit,
            target_guard_broken,
            is_flank,
        );
        ((raw as f32) * combo_dmg_mult).round().max(1.0) as i32
    }

    /// Computes incoming enemy damage after authentic KOTOR II Lightsaber Form Defense,
    /// Force Saves, and Active Guard (`75%` mitigation on blockable strikes; shattered by Unblockables).
    pub fn compute_incoming_damage(
        &self,
        base_dmg: i32,
        form: LightsaberForm,
        vs_primary_target: bool,
        is_force_attack: bool,
        guarded: bool,
        unblockable: bool,
    ) -> i32 {
        let fm = lightsaber_form_modifiers(form);
        let ff = self.force_form.modifiers();
        let mult = if is_force_attack {
            let total_save = fm.force_save + ff.your_force_save;
            (1.0 - total_save as f32 * 0.05).clamp(0.55, 1.45)
        } else {
            let net_def = fm.net_defense(vs_primary_target);
            (1.0 - net_def as f32 * 0.04).clamp(0.60, 1.40)
        };
        let mut dmg = base_dmg as f32 * mult;
        if guarded && !unblockable {
            dmg *= 0.25; // Held LT Guard absorbs 75% of blockable strikes!
        }
        dmg.round().max(2.0) as i32
    }

    pub fn force_dc(&self) -> i32 {
        let opp_penalty = -self.force_form.modifiers().opp_force_save;
        10 + (self.level as i32 / 2)
            + Self::ability_mod(self.effective_wis())
            + Self::ability_mod(self.effective_cha()).div_euclid(2)
            + opp_penalty
    }

    /// Force-Form-adjusted FP cost for casting `power` at its current upgrade tier.
    pub fn effective_fp_cost(&self, power: ForcePower) -> f32 {
        let tier = self.force_tiers.tier_of(power);
        (power.base_fp_cost(tier) * self.force_form.modifiers().fp_cost_mult).round()
    }

    /// Force-Form-adjusted duration for `Speed` or `Valor` at its current tier (`1.5x` under Force Mastery!).
    pub fn effective_buff_duration(&self, power: ForcePower) -> f32 {
        let tier = self.force_tiers.tier_of(power);
        let base_s = match (power, tier) {
            (ForcePower::Speed, 1) => 18.0,
            (ForcePower::Speed, 2) => 22.0,
            (ForcePower::Speed, _) => 28.0,
            (ForcePower::Valor, 1) => 20.0,
            (ForcePower::Valor, 2) => 25.0,
            (ForcePower::Valor, _) => 30.0,
            _ => 0.0,
        };
        base_s * self.force_form.modifiers().duration_mult
    }

    /// Applies active Force Form damage multiplier (`+30%` Potency) and flat bonus (`+3` Channel).
    pub fn effective_force_damage(&self, base_dmg: i32) -> i32 {
        let ff = self.force_form.modifiers();
        ((base_dmg as f32 * ff.dmg_mult).round() as i32 + ff.flat_dmg).max(1)
    }

    pub fn force_push_damage(&self) -> i32 {
        let wis = Self::ability_mod(self.effective_wis());
        let base = match self.force_tiers.push {
            1 => (24 + wis * 5).max(12),
            2 => (30 + wis * 6).max(16),
            _ => (40 + wis * 7).max(22), // Tier 3 Force Wave 360 AoE!
        };
        self.effective_force_damage(base)
    }

    pub fn force_lightning_damage(&self) -> i32 {
        let wis = Self::ability_mod(self.effective_wis());
        let base = match self.force_tiers.lightning {
            1 => (26 + wis * 5).max(14),
            2 => (38 + wis * 7).max(20),
            _ => (64 + wis * 9).max(34), // Tier 3 FORCE STORM 360 AoE Sith Tempest!
        };
        self.effective_force_damage(base)
    }

    pub fn force_heal_amount(&self) -> f32 {
        let wis = Self::ability_mod(self.effective_wis());
        match self.force_tiers.heal {
            1 => (35 + wis * 6).max(20) as f32,
            2 => (55 + wis * 8).max(30) as f32,
            _ => (85 + wis * 10).max(45) as f32,
        }
    }

    /// Current FP regeneration rate (FP/sec): out-of-combat `7.0/s`, in-combat `2.5/s` (`15.0/s` = `6x` under Channel/Affinity!).
    pub fn current_fp_regen_per_s(&self) -> f32 {
        if self.out_of_combat_s >= 4.0 {
            7.0
        } else {
            2.5 * self.force_form.modifiers().combat_fp_regen_mult
        }
    }

    /// Spends 1 Force Mastery Upgrade Point to advance `power` up to Tier 3.
    pub fn upgrade_power(&mut self, power: ForcePower) -> Option<u8> {
        if self.upgrade_points == 0 {
            return None;
        }
        let next = self.force_tiers.upgrade(power)?;
        self.upgrade_points -= 1;
        Some(next)
    }

    /// Interactive Tab 4 attribute adjuster (`0=STR, 1=DEX, 2=CON, 3=INT, 4=WIS, 5=CHA`).
    pub fn adjust_attribute(&mut self, idx: usize, delta: i32) {
        let slot = match idx {
            0 => &mut self.str_base,
            1 => &mut self.dex_base,
            2 => &mut self.con_base,
            3 => &mut self.int_base,
            4 => &mut self.wis_base,
            5 => &mut self.cha_base,
            _ => return,
        };
        let next = (*slot as i32 + delta).clamp(8, 30) as u8;
        *slot = next;
        self.recompute_pools();
    }

    pub fn set_base_dex(&mut self, dex: u8) {
        self.dex_base = dex.clamp(8, 30);
    }

    fn recompute_pools(&mut self) {
        let new_hp = (180.0 + (self.effective_con() as f32 - 14.0) * 8.0).clamp(100.0, 500.0);
        let new_fp = (160.0 + (self.effective_wis() as f32 - 16.0) * 8.0).clamp(80.0, 460.0);
        self.max_hp = new_hp;
        self.hp = self.hp.min(self.max_hp);
        self.max_fp = new_fp;
        self.fp = self.fp.min(self.max_fp);
    }

    /// Steps passive FP regen (Force Form–scaled in combat, `7.0/s` out of combat),
    /// out-of-combat HP regen (`4.0/s`), and buff timers.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let had_valor = self.force_valor_s > 0.0;
        if self.force_speed_s > 0.0 {
            self.force_speed_s = (self.force_speed_s - dt).max(0.0);
            if self.force_speed_s <= 0.0 {
                self.active_speed_tier = 0;
            }
        }
        if self.force_valor_s > 0.0 {
            self.force_valor_s = (self.force_valor_s - dt).max(0.0);
            if self.force_valor_s <= 0.0 {
                self.active_valor_tier = 0;
            }
        }
        if had_valor && self.force_valor_s <= 0.0 {
            self.recompute_pools();
        }
        let fp_regen = self.current_fp_regen_per_s();
        self.fp = (self.fp + fp_regen * dt).min(self.max_fp);
        self.out_of_combat_s += dt;
        if self.out_of_combat_s >= 4.0 {
            self.hp = (self.hp + 4.0 * dt).min(self.max_hp);
        }
    }
}

/// The 5 castable Force Power lines (`RB + X/Y/A/B/LT` on controller, `F2..F6` on keyboard).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForcePower {
    Push,
    Lightning,
    Speed,
    Valor,
    Heal,
}

impl ForcePower {
    pub const ALL: [Self; 5] = [Self::Push, Self::Lightning, Self::Speed, Self::Valor, Self::Heal];

    #[inline]
    pub fn index(self) -> usize {
        match self {
            Self::Push => 0,
            Self::Lightning => 1,
            Self::Speed => 2,
            Self::Valor => 3,
            Self::Heal => 4,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "push" | "whirlwind" | "wave" => Some(Self::Push),
            "lightning" | "shock" | "storm" => Some(Self::Lightning),
            "speed" => Some(Self::Speed),
            "valor" => Some(Self::Valor),
            "heal" | "cure" => Some(Self::Heal),
            _ => None,
        }
    }

    pub fn base_fp_cost(self, tier: u8) -> f32 {
        match (self, tier.clamp(1, 3)) {
            (Self::Push, 1) => 15.0,
            (Self::Push, 2) => 22.0,
            (Self::Push, _) => 30.0,
            (Self::Lightning, 1) => 18.0,
            (Self::Lightning, 2) => 28.0,
            (Self::Lightning, _) => 48.0,
            (Self::Speed, 1) => 18.0,
            (Self::Speed, 2) => 22.0,
            (Self::Speed, _) => 28.0,
            (Self::Valor, 1) => 18.0,
            (Self::Valor, 2) => 22.0,
            (Self::Valor, _) => 28.0,
            (Self::Heal, 1) => 16.0,
            (Self::Heal, 2) => 22.0,
            (Self::Heal, _) => 28.0,
        }
    }

    pub fn cooldown_s(self, tier: u8) -> f32 {
        match (self, tier.clamp(1, 3)) {
            (Self::Push, 1) => 2.5,
            (Self::Push, 2) => 3.5,
            (Self::Push, _) => 5.0,
            (Self::Lightning, 1) => 2.5,
            (Self::Lightning, 2) => 4.2,
            (Self::Lightning, _) => 7.5,
            (Self::Speed, 1) => 3.0,
            (Self::Speed, 2) => 3.5,
            (Self::Speed, _) => 4.0,
            (Self::Valor, 1) => 3.0,
            (Self::Valor, 2) => 3.5,
            (Self::Valor, _) => 4.0,
            (Self::Heal, 1) => 4.0,
            (Self::Heal, 2) => 5.0,
            (Self::Heal, _) => 6.0,
        }
    }

    pub fn tier_name(self, tier: u8) -> &'static str {
        match (self, tier.clamp(1, 3)) {
            (Self::Push, 1) => "FORCE PUSH",
            (Self::Push, 2) => "FORCE WHIRLWIND",
            (Self::Push, _) => "FORCE WAVE",
            (Self::Lightning, 1) => "SHOCK",
            (Self::Lightning, 2) => "FORCE LIGHTNING",
            (Self::Lightning, _) => "FORCE STORM",
            (Self::Speed, 1) => "BURST OF SPEED",
            (Self::Speed, 2) => "KNIGHT SPEED",
            (Self::Speed, _) => "MASTER SPEED",
            (Self::Valor, 1) => "FORCE VALOR",
            (Self::Valor, 2) => "KNIGHT VALOR",
            (Self::Valor, _) => "MASTER VALOR",
            (Self::Heal, 1) => "CURE",
            (Self::Heal, 2) => "HEAL",
            (Self::Heal, _) => "MASTER HEAL",
        }
    }

    pub fn hud_short_name(self, tier: u8) -> &'static str {
        match (self, tier.clamp(1, 3)) {
            (Self::Push, 1) => "PUSH",
            (Self::Push, 2) => "WHIRL",
            (Self::Push, _) => "WAVE",
            (Self::Lightning, 1) => "SHOCK",
            (Self::Lightning, 2) => "LIGHTN",
            (Self::Lightning, _) => "STORM",
            (Self::Speed, 1) => "B.SPD",
            (Self::Speed, 2) => "K.SPD",
            (Self::Speed, _) => "M.SPD",
            (Self::Valor, 1) => "VALOR",
            (Self::Valor, 2) => "K.VAL",
            (Self::Valor, _) => "M.VAL",
            (Self::Heal, 1) => "CURE",
            (Self::Heal, 2) => "HEAL",
            (Self::Heal, _) => "M.HEAL",
        }
    }

    pub fn progression_summary(self) -> &'static str {
        match self {
            Self::Push => "PUSH -> WHIRLWIND -> FORCE WAVE (360 AOE)",
            Self::Lightning => "SHOCK -> LIGHTNING -> FORCE STORM (360 AOE)",
            Self::Speed => "BURST -> KNIGHT -> MASTER SPEED",
            Self::Valor => "VALOR -> KNIGHT -> MASTER VALOR",
            Self::Heal => "CURE -> HEAL -> MASTER HEAL",
        }
    }

    pub fn clip_candidates_for_tier(self, tier: u8) -> &'static [&'static str] {
        match (self, tier.clamp(1, 3)) {
            (Self::Push, 3) => &["rk_force_wave", "rk_force_push", "castout1", "castout2", "g2a1"],
            (Self::Push, _) => &["rk_force_push", "castout1", "castout2", "g2a1"],
            (Self::Lightning, 3) => &["rk_force_storm", "rk_force_light", "castout2", "castout1", "g2a1"],
            (Self::Lightning, _) => &["rk_force_light", "castout2", "castout1", "g2a1"],
            (Self::Speed | Self::Valor | Self::Heal, _) => &["rk_force_buff", "castout3", "castout1", "g2w1"],
        }
    }
}

// ============================================================================
// 3. Sparring Arena Opponent State (V4 4-Enemy Gauntlet & Tactical AI)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparringMode {
    Training,
    ActiveDuel,
    Gauntlet,
}

impl SparringMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Training => "TRAINING",
            Self::ActiveDuel => "ACTIVE DUEL",
            Self::Gauntlet => "GAUNTLET (4V1)",
        }
    }

    pub fn is_combat_ai_active(self) -> bool {
        matches!(self, Self::ActiveDuel | Self::Gauntlet)
    }

    pub fn next(self) -> Self {
        match self {
            Self::Training => Self::ActiveDuel,
            Self::ActiveDuel => Self::Gauntlet,
            Self::Gauntlet => Self::Training,
        }
    }
}

/// Distinct V4 combat arena enemy archetypes with unique HP, Guard, weapons, and AI behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyArchetype {
    /// 900 HP / 160 Guard — Relentless Juyo 3-hit chains, gap-closing lunge, Unblockable Cleave & Force Shock.
    SithMarauder,
    /// 780 HP / 135 Guard — Fast 3-hit unarmed chains, 28% lateral sidestep vs neutral heavy, 4.7 m/s flanking!
    EchaniMaster,
    /// 840 HP / 150 Guard — Master Counter-Duelist: raises parry-guard after 1-2 light hits -> instant CounterRiposte!
    MakashiDuelist,
    /// 720 HP / 115 Guard — Ranged Specialist (5.5-9.5m): 3-bolt Rapid Shot bursts (deflect/reflect!) + Unblockable Power Blast!
    MandalorianGunslinger,
}

impl EnemyArchetype {
    #[inline]
    pub fn is_ranged(self) -> bool {
        matches!(self, Self::MandalorianGunslinger)
    }

    /// True if this enemy participates in the given `SparringMode` (Training/ActiveDuel = 2v1, Gauntlet = 4v1).
    #[inline]
    pub fn active_in_mode(self, mode: SparringMode) -> bool {
        match mode {
            SparringMode::Training | SparringMode::ActiveDuel => {
                matches!(self, Self::SithMarauder | Self::EchaniMaster)
            }
            SparringMode::Gauntlet => true,
        }
    }
}

/// Distinct Active Duel / Gauntlet enemy attack patterns forcing Guard, Perfect Parry, Evade, and Guard-Break!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuelAttackKind {
    /// Relentless 3-hit combo sequence (blockable/parryable).
    LightCombo,
    /// Fast 0.38s counter-punish after blocking player light hits (blockable/parryable).
    CounterRiposte,
    /// Telegraphed crimson power strike! 0.68s hyper-armor wind-up, SHATTERS LT Guard!
    UnblockableHeavy,
    /// Sith Marauder mid-range Force Shock (3.5..6.8m, 0.65s wind-up, dodgeable with B i-frames).
    ForceShock,
    /// Mandalorian Gunslinger 3-bolt Rapid Shot burst (LT Guard deflects 0 dmg; Perfect Parry reflects for 65 dmg + Guard Break!).
    RapidShotBurst,
    /// Mandalorian Gunslinger crimson-telegraphed Unblockable Power Blast (must B Evade!).
    PowerBlast,
}

/// Live flying blaster bolt projectile fired by Mandalorian Gunslinger (or reflected straight back by Perfect Parry!).
#[derive(Clone, Copy, Debug)]
struct ActiveBlasterBolt {
    visual_inst: Option<usize>,
    shooter_idx: usize,
    pos: Vec3,
    vel: Vec3,
    base_dmg: i32,
    unblockable: bool,
    reflected: bool,
    age_s: f32,
    max_age_s: f32,
}

/// Pure outcome of resolving an incoming Mandalorian blaster bolt against the player's defense state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlasterDefenseOutcome {
    PerfectEvade,
    /// Perfect Parry reflects the bolt straight back into the shooter for `reflect_dmg` (65) + Guard Break!
    Reflected { reflect_dmg: i32 },
    /// Held `LT` Guard deflects normal Rapid Shot bolts cleanly for `0` damage!
    DeflectedZero,
    /// Unblockable Power Blast shatters held Guard for full damage!
    GuardShatter { dmg: i32 },
    /// Unblocked blaster hit.
    Hit { dmg: i32 },
}

/// Resolves an incoming blaster bolt against player evade i-frames, Perfect Parry reflection, and held Guard deflection.
pub(crate) fn resolve_blaster_bolt_defense(
    unblockable: bool,
    player_invuln: bool,
    guard_active: bool,
    guard_press_age_s: f32,
    parry_window_s: f32,
    base_dmg: i32,
) -> BlasterDefenseOutcome {
    if player_invuln {
        return BlasterDefenseOutcome::PerfectEvade;
    }
    if !unblockable && guard_active {
        if guard_press_age_s <= parry_window_s {
            return BlasterDefenseOutcome::Reflected { reflect_dmg: 65 };
        }
        return BlasterDefenseOutcome::DeflectedZero;
    }
    if unblockable && guard_active {
        return BlasterDefenseOutcome::GuardShatter { dmg: base_dmg };
    }
    BlasterDefenseOutcome::Hit { dmg: base_dmg }
}

/// Counts how many living enemies currently hold active melee vs ranged attack tokens.
/// Jade-Empire V4 Coordinator allows up to **2 melee + 1 ranged** simultaneous attackers!
pub(crate) fn count_active_attack_tokens(roster: &[(EnemyArchetype, bool, bool)]) -> (usize, usize) {
    let mut melee = 0usize;
    let mut ranged = 0usize;
    for &(arch, is_alive, is_attacking) in roster {
        if !is_alive || !is_attacking {
            continue;
        }
        if arch.is_ranged() {
            ranged += 1;
        } else {
            melee += 1;
        }
    }
    (melee, ranged)
}

/// Pure V4 exponential combo-depth damage multiplier & crit chance bonus curve!
///
/// - Neutral `Y` opener (`combo_depth <= 1 && is_neutral_heavy`): `(1.15x, +0%)` (strong Guard-Breaker)
/// - Step 1 (`X`): `(0.70x, +0%)`
/// - Step 2 (`X-X` / `X-Y`): `(0.85x, +5%)`
/// - Step 3 (`X-X-X` / `X-Y-X`): `(1.05x, +12%)`
/// - Step 4 (`X-X-X-Y` / `X-Y-X-X`): `(1.35x, +25%)`
/// - Step 5 Ultimate Finisher (`X-Y-X-X-Y`, e.g. `HEART PIERCER` / `VAAPAD VORTEX`): `(1.85x, +55% CRIT!)`
#[inline]
pub(crate) fn combo_depth_scaling(combo_depth: usize, is_neutral_heavy: bool) -> (f32, f32) {
    if is_neutral_heavy && combo_depth <= 1 {
        return (1.15, 0.0);
    }
    match combo_depth {
        0 | 1 => (0.70, 0.0),
        2 => (0.85, 0.05),
        3 => (1.05, 0.12),
        4 => (1.35, 0.25),
        _ => (1.85, 0.55),
    }
}

/// Resolved 360° camera-relative evade / Force-Jump Aerial Enemy-Vault decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EvadeResolution {
    pub input: CombatInput,
    /// Unit 2D world direction along which the evade travels.
    pub world_dir: Vec2,
    pub is_vault: bool,
    pub vault_target: Option<usize>,
}

/// Resolves a true 360° camera-relative evade direction from Left Stick / WASD `(lx, ly)`,
/// camera look yaw (`cam_look_yaw_deg`), player facing (`player_facing` radians CCW from `+X`),
/// and optional Force-Jump Aerial Enemy-Vault target `(enemy_idx, unit_dir_to_enemy)`.
pub(crate) fn resolve_360_evade_direction(
    stick_xy: Vec2,
    cam_look_yaw_deg: f32,
    player_facing: f32,
    force_jump_eligible: Option<(usize, Vec2)>,
) -> EvadeResolution {
    let player_fwd = Vec2::new(player_facing.cos(), player_facing.sin());
    let player_right = Vec2::new(player_fwd.y, -player_fwd.x);

    if stick_xy.length() < 0.22 {
        return EvadeResolution {
            input: CombatInput::EvadeBack,
            world_dir: -player_fwd,
            is_vault: false,
            vault_target: None,
        };
    }

    // Same exact camera horizontal basis (`cam_fwd_xy`, `cam_right_xy`) that drives walking!
    let cam_fwd = direction_of(cam_look_yaw_deg).normalize_or_zero();
    let cam_right = Vec2::new(cam_fwd.y, -cam_fwd.x);
    let aim_dir = (cam_fwd * stick_xy.y + cam_right * stick_xy.x).normalize_or_zero();
    let aim_dir = if aim_dir.length_squared() > 1e-6 { aim_dir } else { -player_fwd };

    let local_fwd = aim_dir.dot(player_fwd);
    let local_right = aim_dir.dot(player_right);

    if local_fwd > 0.50 {
        if let Some((target_idx, enemy_dir)) = force_jump_eligible {
            return EvadeResolution {
                input: CombatInput::EvadeVault,
                world_dir: enemy_dir,
                is_vault: true,
                vault_target: Some(target_idx),
            };
        }
        return EvadeResolution {
            input: CombatInput::EvadeForward,
            world_dir: aim_dir,
            is_vault: false,
            vault_target: None,
        };
    }

    let input = if local_fwd < -0.50 {
        CombatInput::EvadeBack
    } else if local_right >= 0.0 {
        CombatInput::EvadeRight
    } else {
        CombatInput::EvadeLeft
    };
    EvadeResolution { input, world_dir: aim_dir, is_vault: false, vault_target: None }
}

/// True while a Force-Jump Aerial Enemy-Vault is in its airborne arc (`t in 0.12..=0.78`),
/// temporarily ignoring living-enemy personal-space capsule collision so the player soars cleanly OVER their head!
#[inline]
pub(crate) fn is_vault_airborne(elapsed_s: f32, duration_s: f32) -> bool {
    let frac = elapsed_s / duration_s.max(1e-3);
    (0.12..=0.78).contains(&frac)
}

/// Active Force-Jump Aerial Enemy-Vault trajectory state.
#[derive(Clone, Copy, Debug)]
struct ForceVaultState {
    target_idx: usize,
    start_pos: Vec3,
    landing_pos: Vec3,
    elapsed_s: f32,
    duration_s: f32,
    peak_height_m: f32,
    landed_vfx_fired: bool,
}

#[derive(Clone, Copy, Debug)]
struct ActiveDuelAttack {
    kind: DuelAttackKind,
    elapsed_s: f32,
    hits_fired: u8,
    telegraph_vfx_fired: bool,
}

struct SparringEnemy {
    name: &'static str,
    archetype: EnemyArchetype,
    /// True when this opponent is active in the current `SparringMode` (2v1 vs 4v1 Gauntlet).
    active: bool,
    instance: usize,
    head_instance: Option<usize>,
    saber_instance: Option<usize>,
    armed: bool,
    spawn_pos: Vec3,
    pos: Vec3,
    facing: f32,
    hp: i32,
    max_hp: i32,
    guard: f32,
    max_guard: f32,
    idle_clip: &'static str,
    flinch_clip: &'static str,
    attack_clip: &'static str,
    stagger_s: f32,
    stun_s: f32,
    /// Remaining duration of active defensive guard (blocks Light X strikes; broken by Heavy Y / Force).
    blocking_s: f32,
    /// Remaining duration of Guard Broken stagger (`1.45x` bonus punish damage!).
    guard_broken_s: f32,
    /// Consecutive unblocked light hits taken (at 2 in Active Duel / 1-2 on Makashi Duelist -> snaps into active Guard!).
    light_hits_taken_streak: u8,
    /// Consecutive light hits blocked while guarding (retaliates with CounterRiposte!).
    blocked_light_streak: u8,
    /// Time elapsed since last struck by player (drives guard regen & streak reset).
    time_since_hit_s: f32,
    knockback_vel: Vec3,
    knockback_s: f32,
    /// Remaining duration of violent Force Wave/Push/Whirlwind airborne recoil (`"whirlwind"`).
    knockback_flinch_s: f32,
    dead_respawn_s: Option<f32>,
    lightning_beam_s: f32,
    /// True while `UNBLOCKABLE_TELEGRAPH_VFX` (`2062` fiery crimson-amber shell) is live on this enemy.
    telegraph_vfx_active: bool,
    /// Smooth `"getupdead"` rising timer after arena holo-respawn (prevents 1-frame idle snap).
    getup_s: f32,
    /// Active Duel / Gauntlet attack state machine.
    duel_attack: Option<ActiveDuelAttack>,
    duel_cooldown_s: f32,
    /// Cooldown & brief animation hold for Echani Master's active lateral sidestep evade.
    evade_cd_s: f32,
    evade_anim_s: f32,
    /// Lateral strafe direction (`+1.0` or `-1.0`) & timer for tactical circling.
    strafe_dir: f32,
    strafe_timer_s: f32,
    /// Monotonic attack cycle counter mixing LightCombo / UnblockableHeavy / ForceShock / RapidShot / PowerBlast cleanly.
    attack_counter: u32,
}

impl SparringEnemy {
    fn is_alive(&self) -> bool {
        self.active && self.dead_respawn_s.is_none() && self.hp > 0
    }

    fn is_unblockable_telegraph(&self) -> bool {
        self.duel_attack.is_some_and(|a| {
            matches!(a.kind, DuelAttackKind::UnblockableHeavy | DuelAttackKind::PowerBlast) && a.hits_fired == 0
        })
    }

    fn has_crimson_hyper_armor(&self) -> bool {
        self.duel_attack.is_some_and(|a| {
            (a.kind == DuelAttackKind::UnblockableHeavy && a.elapsed_s < 0.68)
                || (a.kind == DuelAttackKind::PowerBlast && a.elapsed_s < 0.78)
        })
    }

    fn status_tag(&self) -> Option<&'static str> {
        if self.dead_respawn_s.is_some() {
            Some("DEFEATED - RESPAWNING")
        } else if self.duel_attack.is_some_and(|a| a.kind == DuelAttackKind::PowerBlast && a.hits_fired == 0) {
            Some("POWER BLAST! EVADE [B]")
        } else if self.is_unblockable_telegraph() {
            Some("UNBLOCKABLE! EVADE [B]")
        } else if self.duel_attack.is_some_and(|a| a.kind == DuelAttackKind::ForceShock && a.hits_fired == 0) {
            Some("SITH SHOCK! EVADE [B]")
        } else if self.duel_attack.is_some_and(|a| a.kind == DuelAttackKind::RapidShotBurst) {
            Some("RAPID SHOT! GUARD [LT]")
        } else if self.guard_broken_s > 0.0 {
            Some("GUARD BROKEN")
        } else if self.stun_s > 0.0 {
            Some("SHOCK STUNNED")
        } else if self.blocking_s > 0.0 {
            Some("BLOCKING")
        } else if self.stagger_s > 0.0 {
            Some("STAGGERED")
        } else if self.duel_attack.is_some_and(|a| a.kind == DuelAttackKind::CounterRiposte) {
            Some("COUNTER RIPOSTE!")
        } else if self.duel_attack.is_some() {
            Some("ATTACKING!")
        } else {
            None
        }
    }
}

/// Pure helper evaluating whether an attacker at `attacker_pos` is flanking behind a defender at
/// `defender_pos` facing `defender_facing` (`dot(player_to_enemy, enemy_forward) > 0.35`).
#[inline]
pub(crate) fn is_flanking_attack(attacker_pos: Vec3, defender_pos: Vec3, defender_facing: f32) -> bool {
    let to_enemy = (defender_pos - attacker_pos).truncate();
    if to_enemy.length_squared() < 1e-4 {
        return false;
    }
    let enemy_fwd = Vec2::new(defender_facing.cos(), defender_facing.sin());
    to_enemy.normalize().dot(enemy_fwd) > 0.35
}

// ============================================================================
// 4. Razer Wolverine V3 Pro Hardware Identification & Remappable Controls
// ============================================================================

pub fn display_controller_name(raw_name: &str, ids: Option<(u16, u16)>) -> String {
    match ids {
        Some((RAZER_VID, WOLVERINE_V3_PRO_PID)) => "Razer Wolverine V3 Pro".to_string(),
        Some((RAZER_VID, _)) => {
            let trimmed = raw_name.trim();
            if trimmed.is_empty() || trimmed.to_ascii_lowercase().contains("xbox 360") {
                "Razer Controller".to_string()
            } else {
                trimmed.to_string()
            }
        }
        _ => {
            let trimmed = raw_name.trim();
            if trimmed.is_empty() {
                "Razer Wolverine V3 Pro".to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadBind {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    Back,
    Start,
    L3,
    R3,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

impl PadBind {
    pub const ALL: [Self; 16] = [
        Self::A, Self::B, Self::X, Self::Y,
        Self::LB, Self::RB, Self::LT, Self::RT,
        Self::Back, Self::Start, Self::L3, Self::R3,
        Self::DPadUp, Self::DPadDown, Self::DPadLeft, Self::DPadRight,
    ];

    pub fn token(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::LB => "LB",
            Self::RB => "RB",
            Self::LT => "LT",
            Self::RT => "RT",
            Self::Back => "View",
            Self::Start => "Menu",
            Self::L3 => "L3",
            Self::R3 => "R3",
            Self::DPadUp => "DPadUp",
            Self::DPadDown => "DPadDown",
            Self::DPadLeft => "DPadLeft",
            Self::DPadRight => "DPadRight",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::LB => "LB",
            Self::RB => "RB",
            Self::LT => "LT",
            Self::RT => "RT",
            Self::Back => "VIEW",
            Self::Start => "MENU",
            Self::L3 => "L3",
            Self::R3 => "R3",
            Self::DPadUp => "D-UP",
            Self::DPadDown => "D-DOWN",
            Self::DPadLeft => "D-LEFT",
            Self::DPadRight => "D-RIGHT",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "a" | "south" => Some(Self::A),
            "b" | "east" => Some(Self::B),
            "x" | "west" => Some(Self::X),
            "y" | "north" => Some(Self::Y),
            "lb" | "leftshoulder" => Some(Self::LB),
            "rb" | "rightshoulder" => Some(Self::RB),
            "lt" | "lefttrigger" => Some(Self::LT),
            "rt" | "righttrigger" => Some(Self::RT),
            "back" | "view" | "select" => Some(Self::Back),
            "start" | "menu" => Some(Self::Start),
            "l3" | "leftstick" | "ls" => Some(Self::L3),
            "r3" | "rightstick" | "rs" => Some(Self::R3),
            "dpadup" | "d-up" => Some(Self::DPadUp),
            "dpaddown" | "d-down" => Some(Self::DPadDown),
            "dpadleft" | "d-left" => Some(Self::DPadLeft),
            "dpadright" | "d-right" => Some(Self::DPadRight),
            _ => None,
        }
    }

    pub fn is_down(self, frame: &PadFrame) -> bool {
        match self {
            Self::A => frame.pressed(pad_btn::A),
            Self::B => frame.pressed(pad_btn::B),
            Self::X => frame.pressed(pad_btn::X),
            Self::Y => frame.pressed(pad_btn::Y),
            Self::LB => frame.pressed(pad_btn::LEFT_SHOULDER),
            Self::RB => frame.pressed(pad_btn::RIGHT_SHOULDER),
            Self::LT => frame.triggers.0 > 0.35,
            Self::RT => frame.triggers.1 > 0.35,
            Self::Back => frame.pressed(pad_btn::BACK),
            Self::Start => frame.pressed(pad_btn::START),
            Self::L3 => frame.pressed(pad_btn::LEFT_STICK),
            Self::R3 => frame.pressed(pad_btn::RIGHT_STICK),
            Self::DPadUp => matches!(frame.hat, Some(0 | 45 | 315)),
            Self::DPadRight => matches!(frame.hat, Some(45 | 90 | 135)),
            Self::DPadDown => matches!(frame.hat, Some(135 | 180 | 225)),
            Self::DPadLeft => matches!(frame.hat, Some(225 | 270 | 315)),
        }
    }

    pub fn just_pressed(self, prev: &PadFrame, now: &PadFrame) -> bool {
        self.is_down(now) && !self.is_down(prev)
    }

    #[cfg(test)]
    pub fn just_released(self, prev: &PadFrame, now: &PadFrame) -> bool {
        !self.is_down(now) && self.is_down(prev)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadAction {
    LightAttack,
    HeavyAttack,
    Evade,
    Interact,
    GuardFocus,
    SweepFinisher,
    IgniteSheathe,
    FormPrev,
    FormNext,
    ToggleUnarmed,
    HitstopPulse,
    ControlsMenu,
    FreeCamera,
}

impl PadAction {
    pub const ALL: [Self; 13] = [
        Self::LightAttack,
        Self::HeavyAttack,
        Self::Evade,
        Self::Interact,
        Self::GuardFocus,
        Self::SweepFinisher,
        Self::IgniteSheathe,
        Self::FormPrev,
        Self::FormNext,
        Self::ToggleUnarmed,
        Self::HitstopPulse,
        Self::ControlsMenu,
        Self::FreeCamera,
    ];

    pub fn config_key(self) -> &'static str {
        match self {
            Self::LightAttack => "light_attack",
            Self::HeavyAttack => "heavy_attack",
            Self::Evade => "evade",
            Self::Interact => "interact",
            Self::GuardFocus => "guard_focus",
            Self::SweepFinisher => "sweep_finisher",
            Self::IgniteSheathe => "ignite_sheathe",
            Self::FormPrev => "form_prev",
            Self::FormNext => "form_next",
            Self::ToggleUnarmed => "toggle_unarmed",
            Self::HitstopPulse => "hitstop_pulse",
            Self::ControlsMenu => "controls_menu",
            Self::FreeCamera => "free_camera",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LightAttack => "LIGHT ATTACK / COMBO",
            Self::HeavyAttack => "HEAVY ATTACK",
            Self::Evade => "DIRECTIONAL EVADE",
            Self::Interact => "INTERACT / CONFIRM",
            Self::GuardFocus => "GUARD / FOCUS (HOLD)",
            Self::SweepFinisher => "LOW SWEEP / FINISHER",
            Self::IgniteSheathe => "IGNITE / SHEATHE SABER",
            Self::FormPrev => "STYLE WHEEL / PREV FORM",
            Self::FormNext => "FORCE CAST (HOLD RB)",
            Self::ToggleUnarmed => "UNARMED / SABER TOGGLE",
            Self::HitstopPulse => "SPARRING DUEL MODE",
            Self::ControlsMenu => "4-TAB OVERLAY MENU",
            Self::FreeCamera => "FREE CAMERA TOGGLE",
        }
    }

    pub fn default_bind(self) -> PadBind {
        match self {
            Self::LightAttack => PadBind::X,
            Self::HeavyAttack => PadBind::Y,
            Self::Evade => PadBind::B,
            Self::Interact => PadBind::A,
            Self::GuardFocus => PadBind::LT,
            Self::SweepFinisher => PadBind::L3,
            Self::IgniteSheathe => PadBind::RT,
            Self::FormPrev => PadBind::LB,
            Self::FormNext => PadBind::RB,
            Self::ToggleUnarmed => PadBind::DPadDown,
            Self::HitstopPulse => PadBind::DPadUp,
            Self::ControlsMenu => PadBind::Start,
            Self::FreeCamera => PadBind::Back,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    LightAttack,
    HeavyAttack,
    SweepFinisher,
    EvadeLeft,
    EvadeRight,
    UnarmedStance,
    Form1,
    Form2,
    Form3,
    Form4,
    Form5,
    Form6,
    Form7,
    FormPrev,
    FormNext,
    HitstopPulse,
    InteractDoor,
    ControlsMenu,
    FreeCamera,
}

impl KeyAction {
    pub const ALL: [Self; 19] = [
        Self::LightAttack,
        Self::HeavyAttack,
        Self::SweepFinisher,
        Self::EvadeLeft,
        Self::EvadeRight,
        Self::UnarmedStance,
        Self::FormPrev,
        Self::FormNext,
        Self::HitstopPulse,
        Self::InteractDoor,
        Self::ControlsMenu,
        Self::FreeCamera,
        Self::Form1,
        Self::Form2,
        Self::Form3,
        Self::Form4,
        Self::Form5,
        Self::Form6,
        Self::Form7,
    ];

    pub fn config_key(self) -> &'static str {
        match self {
            Self::LightAttack => "light_attack",
            Self::HeavyAttack => "heavy_attack",
            Self::SweepFinisher => "sweep_finisher",
            Self::EvadeLeft => "evade_left",
            Self::EvadeRight => "evade_right",
            Self::UnarmedStance => "unarmed_stance",
            Self::Form1 => "form_1_shiicho",
            Self::Form2 => "form_2_makashi",
            Self::Form3 => "form_3_soresu",
            Self::Form4 => "form_4_ataru",
            Self::Form5 => "form_5_shien",
            Self::Form6 => "form_6_niman",
            Self::Form7 => "form_7_juyo",
            Self::FormPrev => "form_prev",
            Self::FormNext => "form_next",
            Self::HitstopPulse => "hitstop_pulse",
            Self::InteractDoor => "interact_door",
            Self::ControlsMenu => "controls_menu",
            Self::FreeCamera => "free_camera",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LightAttack => "LIGHT ATTACK (OR LMB)",
            Self::HeavyAttack => "HEAVY ATTACK (OR RMB)",
            Self::SweepFinisher => "LOW SWEEP / FINISHER",
            Self::EvadeLeft => "EVADE LEFT (I-FRAMES)",
            Self::EvadeRight => "EVADE RIGHT (I-FRAMES)",
            Self::UnarmedStance => "UNARMED MARTIAL ARTS",
            Self::Form1 => "FORM I: SHII-CHO",
            Self::Form2 => "FORM II: MAKASHI",
            Self::Form3 => "FORM III: SORESU",
            Self::Form4 => "FORM IV: ATARU",
            Self::Form5 => "FORM V: SHIEN / DJEM SO",
            Self::Form6 => "FORM VI: NIMAN",
            Self::Form7 => "FORM VII: JUYO / VAAPAD",
            Self::FormPrev => "PREV FORCE FORM",
            Self::FormNext => "NEXT FORCE FORM",
            Self::HitstopPulse => "TEST HITSTOP PULSE",
            Self::InteractDoor => "INTERACT / OPEN DOOR",
            Self::ControlsMenu => "4-TAB OVERLAY MENU",
            Self::FreeCamera => "FREE CAMERA TOGGLE",
        }
    }

    pub fn default_key(self) -> KeyCode {
        match self {
            Self::LightAttack => KeyCode::KeyJ,
            Self::HeavyAttack => KeyCode::KeyK,
            Self::SweepFinisher => KeyCode::KeyL,
            Self::EvadeLeft => KeyCode::KeyQ,
            Self::EvadeRight => KeyCode::KeyE,
            Self::UnarmedStance => KeyCode::Digit0,
            Self::Form1 => KeyCode::Digit1,
            Self::Form2 => KeyCode::Digit2,
            Self::Form3 => KeyCode::Digit3,
            Self::Form4 => KeyCode::Digit4,
            Self::Form5 => KeyCode::Digit5,
            Self::Form6 => KeyCode::Digit6,
            Self::Form7 => KeyCode::Digit7,
            Self::FormPrev => KeyCode::BracketLeft,
            Self::FormNext => KeyCode::BracketRight,
            Self::HitstopPulse => KeyCode::KeyB,
            Self::InteractDoor => KeyCode::KeyF,
            Self::ControlsMenu => KeyCode::Tab,
            Self::FreeCamera => KeyCode::F8,
        }
    }
}

pub fn keycode_name(code: KeyCode) -> &'static str {
    match code {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::Tab => "TAB",
        KeyCode::Space => "SPACE",
        KeyCode::Enter => "ENTER",
        KeyCode::Backspace => "BKSP",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::Semicolon => ";",
        KeyCode::Quote => "'",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::ArrowUp => "UP",
        KeyCode::ArrowDown => "DOWN",
        KeyCode::ArrowLeft => "LEFT",
        KeyCode::ArrowRight => "RIGHT",
        KeyCode::ShiftLeft => "L-SHIFT",
        KeyCode::ShiftRight => "R-SHIFT",
        KeyCode::ControlLeft => "L-CTRL",
        KeyCode::ControlRight => "R-CTRL",
        KeyCode::AltLeft => "L-ALT",
        KeyCode::AltRight => "R-ALT",
        _ => "KEY",
    }
}

pub fn parse_keycode(name: &str) -> Option<KeyCode> {
    let up = name.trim().to_ascii_uppercase();
    let code = match up.as_str() {
        "A" => KeyCode::KeyA,
        "B" => KeyCode::KeyB,
        "C" => KeyCode::KeyC,
        "D" => KeyCode::KeyD,
        "E" => KeyCode::KeyE,
        "F" => KeyCode::KeyF,
        "G" => KeyCode::KeyG,
        "H" => KeyCode::KeyH,
        "I" => KeyCode::KeyI,
        "J" => KeyCode::KeyJ,
        "K" => KeyCode::KeyK,
        "L" => KeyCode::KeyL,
        "M" => KeyCode::KeyM,
        "N" => KeyCode::KeyN,
        "O" => KeyCode::KeyO,
        "P" => KeyCode::KeyP,
        "Q" => KeyCode::KeyQ,
        "R" => KeyCode::KeyR,
        "S" => KeyCode::KeyS,
        "T" => KeyCode::KeyT,
        "U" => KeyCode::KeyU,
        "V" => KeyCode::KeyV,
        "W" => KeyCode::KeyW,
        "X" => KeyCode::KeyX,
        "Y" => KeyCode::KeyY,
        "Z" => KeyCode::KeyZ,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "2" => KeyCode::Digit2,
        "3" => KeyCode::Digit3,
        "4" => KeyCode::Digit4,
        "5" => KeyCode::Digit5,
        "6" => KeyCode::Digit6,
        "7" => KeyCode::Digit7,
        "8" => KeyCode::Digit8,
        "9" => KeyCode::Digit9,
        "TAB" => KeyCode::Tab,
        "SPACE" => KeyCode::Space,
        "ENTER" => KeyCode::Enter,
        "BKSP" | "BACKSPACE" => KeyCode::Backspace,
        "[" | "BRACKETLEFT" => KeyCode::BracketLeft,
        "]" | "BRACKETRIGHT" => KeyCode::BracketRight,
        "," | "COMMA" => KeyCode::Comma,
        "." | "PERIOD" => KeyCode::Period,
        "/" | "SLASH" => KeyCode::Slash,
        ";" | "SEMICOLON" => KeyCode::Semicolon,
        "'" | "QUOTE" => KeyCode::Quote,
        "-" | "MINUS" => KeyCode::Minus,
        "=" | "EQUAL" => KeyCode::Equal,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "UP" => KeyCode::ArrowUp,
        "DOWN" => KeyCode::ArrowDown,
        "LEFT" => KeyCode::ArrowLeft,
        "RIGHT" => KeyCode::ArrowRight,
        "L-SHIFT" => KeyCode::ShiftLeft,
        "R-SHIFT" => KeyCode::ShiftRight,
        "L-CTRL" => KeyCode::ControlLeft,
        "R-CTRL" => KeyCode::ControlRight,
        "L-ALT" => KeyCode::AltLeft,
        "R-ALT" => KeyCode::AltRight,
        _ => return None,
    };
    Some(code)
}

/// Live persistent audio mixer levels (`0.0..=1.0`), adjustable in Tab 5 (`5. AUDIO`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSettings {
    pub master: f32,
    pub effects: f32,
    pub force_sfx: f32,
    pub music: f32,
    pub voice: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 0.85,
            effects: 0.85,
            force_sfx: 0.50,
            music: 0.75,
            voice: 0.90,
        }
    }
}

impl AudioSettings {
    pub fn get(&self, index: usize) -> f32 {
        match index {
            0 => self.master,
            1 => self.effects,
            2 => self.force_sfx,
            3 => self.music,
            _ => self.voice,
        }
    }

    pub fn set(&mut self, index: usize, value: f32) {
        let v = (value.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        match index {
            0 => self.master = v,
            1 => self.effects = v,
            2 => self.force_sfx = v,
            3 => self.music = v,
            _ => self.voice = v,
        }
    }

    pub fn adjust(&mut self, index: usize, delta_pct: i32) {
        let cur = self.get(index);
        self.set(index, cur + delta_pct as f32 * 0.01);
    }

    pub fn label(index: usize) -> &'static str {
        match index {
            0 => "Master Volume",
            1 => "Sound Effects",
            2 => "Force Powers",
            3 => "Music Volume",
            _ => "Voiceover Volume",
        }
    }

    pub fn push_to_engine(&self) {
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::AudioSliders {
            master: self.master,
            effects: self.effects,
            music: self.music,
            voice: self.voice,
            force_sfx: self.force_sfx,
        });
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlsConfig {
    pub pad: HashMap<PadAction, PadBind>,
    pub keys: HashMap<KeyAction, KeyCode>,
    pub audio: AudioSettings,
}

impl Default for ControlsConfig {
    fn default() -> Self {
        let pad = PadAction::ALL.into_iter().map(|a| (a, a.default_bind())).collect();
        let keys = KeyAction::ALL.into_iter().map(|a| (a, a.default_key())).collect();
        Self { pad, keys, audio: AudioSettings::default() }
    }
}

impl ControlsConfig {
    pub fn pad_bind(&self, action: PadAction) -> PadBind {
        self.pad.get(&action).copied().unwrap_or_else(|| action.default_bind())
    }

    pub fn key_bind(&self, action: KeyAction) -> KeyCode {
        self.keys.get(&action).copied().unwrap_or_else(|| action.default_key())
    }

    #[cfg(test)]
    pub fn pad_action_for(&self, bind: PadBind) -> Option<PadAction> {
        PadAction::ALL.into_iter().find(|&a| self.pad_bind(a) == bind)
    }

    pub fn rebind_pad(&mut self, action: PadAction, new_bind: PadBind) {
        let old = self.pad_bind(action);
        if old == new_bind {
            return;
        }
        if let Some(other) = PadAction::ALL.into_iter().find(|&a| a != action && self.pad_bind(a) == new_bind) {
            self.pad.insert(other, old);
        }
        self.pad.insert(action, new_bind);
    }

    pub fn rebind_key(&mut self, action: KeyAction, new_key: KeyCode) {
        let old = self.key_bind(action);
        if old == new_key {
            return;
        }
        if let Some(other) = KeyAction::ALL.into_iter().find(|&a| a != action && self.key_bind(a) == new_key) {
            self.keys.insert(other, old);
        }
        self.keys.insert(action, new_key);
    }

    pub fn reset_defaults(&mut self) {
        *self = Self::default();
    }

    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        out.push_str("# Redeemed KOTOR Combat Engine V2 Controls & Keybinds\n");
        out.push_str("# Auto-saved by redemption 4-Tab Overlay (Start / Tab / F1)\n\n");
        out.push_str("[gamepad]\n");
        for action in PadAction::ALL {
            out.push_str(&format!("{} = \"{}\"\n", action.config_key(), self.pad_bind(action).token()));
        }
        out.push_str("\n[keyboard]\n");
        for action in KeyAction::ALL {
            out.push_str(&format!("{} = \"{}\"\n", action.config_key(), keycode_name(self.key_bind(action))));
        }
        out.push_str("\n[audio]\n");
        out.push_str(&format!("master = {:.2}\n", self.audio.master));
        out.push_str(&format!("effects = {:.2}\n", self.audio.effects));
        out.push_str(&format!("force_sfx = {:.2}\n", self.audio.force_sfx));
        out.push_str(&format!("music = {:.2}\n", self.audio.music));
        out.push_str(&format!("voice = {:.2}\n", self.audio.voice));
        out
    }

    pub fn from_toml(text: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = "";
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = sec.trim();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            match section {
                "gamepad" => {
                    if let Some(action) = PadAction::ALL.into_iter().find(|a| a.config_key() == key)
                        && let Some(bind) = PadBind::parse(val)
                    {
                        cfg.pad.insert(action, bind);
                    }
                }
                "keyboard" => {
                    if let Some(action) = KeyAction::ALL.into_iter().find(|a| a.config_key() == key)
                        && let Some(code) = parse_keycode(val)
                    {
                        cfg.keys.insert(action, code);
                    }
                }
                "audio" => {
                    if let Ok(f) = val.parse::<f32>()
                        && f.is_finite()
                    {
                        let f = f.clamp(0.0, 1.0);
                        match key {
                            "master" => cfg.audio.master = f,
                            "effects" => cfg.audio.effects = f,
                            "force_sfx" => cfg.audio.force_sfx = f,
                            "music" => cfg.audio.music = f,
                            "voice" => cfg.audio.voice = f,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, self.to_toml()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

// ============================================================================
// 5. 4-Tab GTA VI–Style Overlay Menu State
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTab {
    Controller,
    Keyboard,
    Movelist,
    Stats,
    Audio,
}

impl MenuTab {
    pub const ALL: [Self; 5] = [Self::Controller, Self::Keyboard, Self::Movelist, Self::Stats, Self::Audio];

    pub fn step(self, delta: i32) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0) as i32;
        Self::ALL[(idx + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebindTarget {
    Pad(PadAction),
    Key(KeyAction),
}

/// Action returned by `ControlsMenuState` handlers so `RedeemedPlaytest` applies config/stat changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    None,
    ControlsChanged,
    AdjustStat { index: usize, delta: i32 },
    ResetStats,
    SelectForceForm(ForceForm),
    UpgradeForcePower(ForcePower),
    ToggleForceJump,
}

pub struct ControlsMenuState {
    pub open: bool,
    pub tab: MenuTab,
    pub controls: ControlsConfig,
    pub controls_path: PathBuf,
    pub controller_image_path: PathBuf,
    pub controller_name: String,
    pub controller_connected: bool,
    pub live_pad: Option<PadFrame>,
    pub selected_callout: usize,
    pub selected_key_row: usize,
    pub selected_stat_row: usize,
    pub selected_audio_row: usize,
    pub hovered_callout: Option<usize>,
    pub hovered_key_row: Option<usize>,
    pub hovered_stat_row: Option<usize>,
    pub hovered_stat_btn: Option<(usize, i32)>,
    pub hovered_fform_btn: Option<usize>,
    pub hovered_upgrade_btn: Option<usize>,
    pub hovered_force_jump_btn: bool,
    pub hovered_audio_row: Option<usize>,
    pub hovered_audio_btn: Option<(usize, i32)>,
    pub hovered_audio_track: Option<usize>,
    pub dragging_audio_slider: Option<usize>,
    pub hovered_tab: Option<MenuTab>,
    pub hovered_reset: bool,
    pub hovered_resume: bool,
    pub awaiting: Option<RebindTarget>,
    pub status_flash: Option<String>,
    pub cursor_virtual: (f32, f32),
}

impl ControlsMenuState {
    pub fn new(controls: ControlsConfig, controls_path: PathBuf, controller_image_path: PathBuf) -> Self {
        Self {
            open: false,
            tab: MenuTab::Controller,
            controls,
            controls_path,
            controller_image_path,
            controller_name: "Razer Wolverine V3 Pro".to_string(),
            controller_connected: false,
            live_pad: None,
            selected_callout: 12,
            selected_key_row: 0,
            selected_stat_row: 1, // Highlight DEX initially so player can test dodge distance immediately!
            selected_audio_row: 2, // Highlight Force Powers channel initially
            hovered_callout: None,
            hovered_key_row: None,
            hovered_stat_row: None,
            hovered_stat_btn: None,
            hovered_fform_btn: None,
            hovered_upgrade_btn: None,
            hovered_force_jump_btn: false,
            hovered_audio_row: None,
            hovered_audio_btn: None,
            hovered_audio_track: None,
            dragging_audio_slider: None,
            hovered_tab: None,
            hovered_reset: false,
            hovered_resume: false,
            awaiting: None,
            status_flash: None,
            cursor_virtual: (-100.0, -100.0),
        }
    }

    pub fn open_with(&mut self, controls: &ControlsConfig) {
        self.controls = controls.clone();
        self.open = true;
        self.awaiting = None;
        self.status_flash = None;
    }

    pub fn set_controller_status(&mut self, name: &str, connected: bool) {
        if !name.is_empty() {
            self.controller_name = name.to_string();
        }
        self.controller_connected = connected;
    }

    pub fn set_live_pad(&mut self, frame: Option<PadFrame>) {
        self.live_pad = frame;
    }

    fn persist(&mut self, message: impl Into<String>) {
        let msg = message.into();
        if let Err(e) = self.controls.save(&self.controls_path) {
            eprintln!("redeemed controls save: {e}");
        }
        println!("redeemed controls: {msg}");
        self.status_flash = Some(msg);
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32, window: (u32, u32)) {
        let vx = x / window.0.max(1) as f32 * UI_W;
        let vy = y / window.1.max(1) as f32 * UI_H;
        self.cursor_virtual = (vx, vy);
        self.hovered_tab = if rect_contains(TAB_CTRL_RECT, vx, vy) {
            Some(MenuTab::Controller)
        } else if rect_contains(TAB_KBM_RECT, vx, vy) {
            Some(MenuTab::Keyboard)
        } else if rect_contains(TAB_MOVE_RECT, vx, vy) {
            Some(MenuTab::Movelist)
        } else if rect_contains(TAB_STATS_RECT, vx, vy) {
            Some(MenuTab::Stats)
        } else if rect_contains(TAB_AUDIO_RECT, vx, vy) {
            Some(MenuTab::Audio)
        } else {
            None
        };
        self.hovered_reset = rect_contains(BTN_RESET_RECT, vx, vy);
        self.hovered_resume = rect_contains(BTN_RESUME_RECT, vx, vy);
        self.hovered_callout = (self.tab == MenuTab::Controller)
            .then(|| CALLOUTS.iter().position(|c| rect_contains(c.card_rect, vx, vy)))
            .flatten();
        self.hovered_key_row = (self.tab == MenuTab::Keyboard)
            .then(|| (0..KeyAction::ALL.len()).find(|&i| rect_contains(key_row_rect(i), vx, vy)))
            .flatten();
        self.hovered_stat_row = (self.tab == MenuTab::Stats)
            .then(|| (0..6).find(|&i| rect_contains(stat_row_rect(i), vx, vy)))
            .flatten();
        self.hovered_stat_btn = (self.tab == MenuTab::Stats)
            .then(|| {
                (0..6).find_map(|i| {
                    if rect_contains(stat_minus_rect(i), vx, vy) {
                        Some((i, -1))
                    } else if rect_contains(stat_plus_rect(i), vx, vy) {
                        Some((i, 1))
                    } else {
                        None
                    }
                })
            })
            .flatten();
        self.hovered_fform_btn = (self.tab == MenuTab::Stats)
            .then(|| (0..ForceForm::ALL.len()).find(|&i| rect_contains(force_form_btn_rect(i), vx, vy)))
            .flatten();
        self.hovered_upgrade_btn = (self.tab == MenuTab::Stats)
            .then(|| (0..ForcePower::ALL.len()).find(|&i| rect_contains(power_upgrade_btn_rect(i), vx, vy)))
            .flatten();
        self.hovered_force_jump_btn = self.tab == MenuTab::Stats && rect_contains(FORCE_JUMP_TOGGLE_RECT, vx, vy);
        self.hovered_audio_row = (self.tab == MenuTab::Audio)
            .then(|| (0..5).find(|&i| rect_contains(audio_row_rect(i), vx, vy)))
            .flatten();
        self.hovered_audio_btn = (self.tab == MenuTab::Audio)
            .then(|| {
                (0..5).find_map(|i| {
                    if rect_contains(audio_minus_rect(i), vx, vy) {
                        Some((i, -5))
                    } else if rect_contains(audio_plus_rect(i), vx, vy) {
                        Some((i, 5))
                    } else {
                        None
                    }
                })
            })
            .flatten();
        self.hovered_audio_track = (self.tab == MenuTab::Audio)
            .then(|| (0..5).find(|&i| rect_contains(audio_slider_track_rect(i), vx, vy)))
            .flatten();
        if let Some(idx) = self.dragging_audio_slider
            && self.tab == MenuTab::Audio
        {
            let tr = audio_slider_track_rect(idx);
            let frac = ((vx - tr[0]) / tr[2].max(1.0)).clamp(0.0, 1.0);
            self.controls.audio.set(idx, frac);
            self.controls.audio.push_to_engine();
            self.status_flash = Some(format!(
                "{} -> {}%",
                AudioSettings::label(idx),
                (self.controls.audio.get(idx) * 100.0).round() as i32
            ));
        }
    }

    pub fn on_mouse_release(&mut self) -> MenuEvent {
        if let Some(idx) = self.dragging_audio_slider.take() {
            let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
            self.persist(format!("{} set to {pct}%", AudioSettings::label(idx)));
            return MenuEvent::ControlsChanged;
        }
        MenuEvent::None
    }

    pub fn on_click(&mut self) -> MenuEvent {
        if let Some(tab) = self.hovered_tab {
            self.tab = tab;
            self.awaiting = None;
            self.dragging_audio_slider = None;
            return MenuEvent::None;
        }
        if self.hovered_resume {
            self.awaiting = None;
            self.dragging_audio_slider = None;
            self.open = false;
            return MenuEvent::None;
        }
        if self.hovered_reset {
            self.awaiting = None;
            if self.tab == MenuTab::Stats {
                self.status_flash = Some("Reset character attributes to Level 12 Jedi Exile defaults".to_string());
                return MenuEvent::ResetStats;
            }
            if self.tab == MenuTab::Audio {
                self.controls.audio = AudioSettings::default();
                self.controls.audio.push_to_engine();
                self.persist("Reset audio sliders to balanced defaults");
                return MenuEvent::ControlsChanged;
            }
            self.controls.reset_defaults();
            self.controls.audio.push_to_engine();
            self.persist("Reset all controls to defaults");
            return MenuEvent::ControlsChanged;
        }
        match self.tab {
            MenuTab::Controller => {
                if let Some(idx) = self.hovered_callout {
                    self.selected_callout = idx;
                    if let Some(action) = CALLOUTS[idx].action {
                        self.awaiting = Some(RebindTarget::Pad(action));
                        self.status_flash = Some(format!("Press any controller button for {}...", action.label()));
                    }
                }
            }
            MenuTab::Keyboard => {
                if let Some(idx) = self.hovered_key_row {
                    self.selected_key_row = idx;
                    let action = KeyAction::ALL[idx];
                    self.awaiting = Some(RebindTarget::Key(action));
                    self.status_flash = Some(format!("Press any key for {}...", action.label()));
                }
            }
            MenuTab::Stats => {
                if self.hovered_force_jump_btn {
                    return MenuEvent::ToggleForceJump;
                }
                if let Some((idx, delta)) = self.hovered_stat_btn {
                    self.selected_stat_row = idx;
                    return MenuEvent::AdjustStat { index: idx, delta };
                }
                if let Some(ff_idx) = self.hovered_fform_btn {
                    let ff = ForceForm::ALL[ff_idx];
                    self.status_flash = Some(ff.banner_text().to_string());
                    return MenuEvent::SelectForceForm(ff);
                }
                if let Some(up_idx) = self.hovered_upgrade_btn {
                    let pwr = ForcePower::ALL[up_idx];
                    return MenuEvent::UpgradeForcePower(pwr);
                }
                if let Some(idx) = self.hovered_stat_row {
                    self.selected_stat_row = idx;
                }
            }
            MenuTab::Audio => {
                if let Some((idx, delta_pct)) = self.hovered_audio_btn {
                    self.selected_audio_row = idx;
                    self.controls.audio.adjust(idx, delta_pct);
                    self.controls.audio.push_to_engine();
                    let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                    self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                    return MenuEvent::ControlsChanged;
                }
                if let Some(idx) = self.hovered_audio_track {
                    self.selected_audio_row = idx;
                    self.dragging_audio_slider = Some(idx);
                    let tr = audio_slider_track_rect(idx);
                    let frac = ((self.cursor_virtual.0 - tr[0]) / tr[2].max(1.0)).clamp(0.0, 1.0);
                    self.controls.audio.set(idx, frac);
                    self.controls.audio.push_to_engine();
                    let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                    self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                    return MenuEvent::ControlsChanged;
                }
                if let Some(idx) = self.hovered_audio_row {
                    self.selected_audio_row = idx;
                }
            }
            MenuTab::Movelist => {}
        }
        MenuEvent::None
    }

    pub fn handle_key(&mut self, code: KeyCode, menu_key: KeyCode) -> MenuEvent {
        if let Some(RebindTarget::Key(action)) = self.awaiting {
            if code == KeyCode::Escape {
                self.awaiting = None;
                self.status_flash = Some("Rebind cancelled".to_string());
                return MenuEvent::None;
            }
            if !matches!(code, KeyCode::F12 | KeyCode::Escape) {
                self.controls.rebind_key(action, code);
                self.awaiting = None;
                self.persist(format!("Bound {} -> [{}]", action.label(), keycode_name(code)));
                return MenuEvent::ControlsChanged;
            }
            return MenuEvent::None;
        }
        if self.awaiting.is_some() {
            if code == KeyCode::Escape {
                self.awaiting = None;
                self.status_flash = Some("Rebind cancelled".to_string());
            }
            return MenuEvent::None;
        }

        if code == KeyCode::Escape || code == menu_key || code == KeyCode::F1 {
            self.open = false;
            return MenuEvent::None;
        }
        match code {
            KeyCode::Digit1 => self.tab = MenuTab::Controller,
            KeyCode::Digit2 => self.tab = MenuTab::Keyboard,
            KeyCode::Digit3 => self.tab = MenuTab::Movelist,
            KeyCode::Digit4 => self.tab = MenuTab::Stats,
            KeyCode::Digit5 => self.tab = MenuTab::Audio,
            KeyCode::BracketLeft | KeyCode::KeyQ => self.tab = self.tab.step(-1),
            KeyCode::BracketRight | KeyCode::KeyE => self.tab = self.tab.step(1),
            KeyCode::ArrowLeft | KeyCode::Minus => {
                if self.tab == MenuTab::Stats {
                    return MenuEvent::AdjustStat { index: self.selected_stat_row, delta: -1 };
                }
                if self.tab == MenuTab::Audio {
                    let idx = self.selected_audio_row;
                    self.controls.audio.adjust(idx, -5);
                    self.controls.audio.push_to_engine();
                    let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                    self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                    return MenuEvent::ControlsChanged;
                }
                self.tab = self.tab.step(-1);
            }
            KeyCode::ArrowRight | KeyCode::Equal => {
                if self.tab == MenuTab::Stats {
                    return MenuEvent::AdjustStat { index: self.selected_stat_row, delta: 1 };
                }
                if self.tab == MenuTab::Audio {
                    let idx = self.selected_audio_row;
                    self.controls.audio.adjust(idx, 5);
                    self.controls.audio.push_to_engine();
                    let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                    self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                    return MenuEvent::ControlsChanged;
                }
                self.tab = self.tab.step(1);
            }
            KeyCode::ArrowUp => match self.tab {
                MenuTab::Controller => {
                    self.selected_callout = (self.selected_callout + CALLOUTS.len() - 1) % CALLOUTS.len();
                }
                MenuTab::Keyboard => {
                    self.selected_key_row = (self.selected_key_row + KeyAction::ALL.len() - 1) % KeyAction::ALL.len();
                }
                MenuTab::Stats => {
                    self.selected_stat_row = (self.selected_stat_row + 5) % 6;
                }
                MenuTab::Audio => {
                    self.selected_audio_row = (self.selected_audio_row + 4) % 5;
                }
                MenuTab::Movelist => {}
            },
            KeyCode::ArrowDown => match self.tab {
                MenuTab::Controller => {
                    self.selected_callout = (self.selected_callout + 1) % CALLOUTS.len();
                }
                MenuTab::Keyboard => {
                    self.selected_key_row = (self.selected_key_row + 1) % KeyAction::ALL.len();
                }
                MenuTab::Stats => {
                    self.selected_stat_row = (self.selected_stat_row + 1) % 6;
                }
                MenuTab::Audio => {
                    self.selected_audio_row = (self.selected_audio_row + 1) % 5;
                }
                MenuTab::Movelist => {}
            },
            KeyCode::Enter => match self.tab {
                MenuTab::Controller => {
                    if let Some(action) = CALLOUTS[self.selected_callout].action {
                        self.awaiting = Some(RebindTarget::Pad(action));
                        self.status_flash = Some(format!("Press any controller button for {}...", action.label()));
                    }
                }
                MenuTab::Keyboard => {
                    let action = KeyAction::ALL[self.selected_key_row];
                    self.awaiting = Some(RebindTarget::Key(action));
                    self.status_flash = Some(format!("Press any key for {}...", action.label()));
                }
                MenuTab::Stats => {
                    return MenuEvent::AdjustStat { index: self.selected_stat_row, delta: 1 };
                }
                MenuTab::Audio | MenuTab::Movelist => {}
            },
            KeyCode::KeyR => {
                if self.tab == MenuTab::Stats {
                    self.status_flash = Some("Reset character attributes to defaults".to_string());
                    return MenuEvent::ResetStats;
                }
                if self.tab == MenuTab::Audio {
                    self.controls.audio = AudioSettings::default();
                    self.controls.audio.push_to_engine();
                    self.persist("Reset audio sliders to balanced defaults");
                    return MenuEvent::ControlsChanged;
                }
                self.controls.reset_defaults();
                self.controls.audio.push_to_engine();
                self.persist("Reset all controls to defaults");
                return MenuEvent::ControlsChanged;
            }
            _ => {}
        }
        MenuEvent::None
    }

    pub fn handle_pad_frame(&mut self, prev: &PadFrame, now: &PadFrame) -> MenuEvent {
        if let Some(RebindTarget::Pad(action)) = self.awaiting {
            if PadBind::Back.just_pressed(prev, now) {
                self.awaiting = None;
                self.status_flash = Some("Rebind cancelled".to_string());
                return MenuEvent::None;
            }
            for bind in PadBind::ALL {
                if bind != PadBind::Back && bind.just_pressed(prev, now) {
                    self.controls.rebind_pad(action, bind);
                    self.awaiting = None;
                    self.persist(format!("Bound {} -> [{}]", action.label(), bind.badge()));
                    return MenuEvent::ControlsChanged;
                }
            }
            return MenuEvent::None;
        }

        if PadBind::Start.just_pressed(prev, now) || PadBind::B.just_pressed(prev, now) {
            self.open = false;
            return MenuEvent::None;
        }
        if PadBind::LB.just_pressed(prev, now) {
            self.tab = self.tab.step(-1);
            return MenuEvent::None;
        }
        if PadBind::RB.just_pressed(prev, now) {
            self.tab = self.tab.step(1);
            return MenuEvent::None;
        }
        if PadBind::DPadUp.just_pressed(prev, now) {
            match self.tab {
                MenuTab::Controller => {
                    self.selected_callout = (self.selected_callout + CALLOUTS.len() - 1) % CALLOUTS.len();
                }
                MenuTab::Keyboard => {
                    self.selected_key_row = (self.selected_key_row + KeyAction::ALL.len() - 1) % KeyAction::ALL.len();
                }
                MenuTab::Stats => {
                    self.selected_stat_row = (self.selected_stat_row + 5) % 6;
                }
                MenuTab::Audio => {
                    self.selected_audio_row = (self.selected_audio_row + 4) % 5;
                }
                MenuTab::Movelist => {}
            }
        }
        if PadBind::DPadDown.just_pressed(prev, now) {
            match self.tab {
                MenuTab::Controller => {
                    self.selected_callout = (self.selected_callout + 1) % CALLOUTS.len();
                }
                MenuTab::Keyboard => {
                    self.selected_key_row = (self.selected_key_row + 1) % KeyAction::ALL.len();
                }
                MenuTab::Stats => {
                    self.selected_stat_row = (self.selected_stat_row + 1) % 6;
                }
                MenuTab::Audio => {
                    self.selected_audio_row = (self.selected_audio_row + 1) % 5;
                }
                MenuTab::Movelist => {}
            }
        }
        if self.tab == MenuTab::Stats {
            if PadBind::DPadLeft.just_pressed(prev, now) {
                return MenuEvent::AdjustStat { index: self.selected_stat_row, delta: -1 };
            }
            if PadBind::DPadRight.just_pressed(prev, now) {
                return MenuEvent::AdjustStat { index: self.selected_stat_row, delta: 1 };
            }
        }
        if self.tab == MenuTab::Audio {
            if PadBind::DPadLeft.just_pressed(prev, now) {
                let idx = self.selected_audio_row;
                self.controls.audio.adjust(idx, -5);
                self.controls.audio.push_to_engine();
                let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                return MenuEvent::ControlsChanged;
            }
            if PadBind::DPadRight.just_pressed(prev, now) {
                let idx = self.selected_audio_row;
                self.controls.audio.adjust(idx, 5);
                self.controls.audio.push_to_engine();
                let pct = (self.controls.audio.get(idx) * 100.0).round() as i32;
                self.persist(format!("{} -> {pct}%", AudioSettings::label(idx)));
                return MenuEvent::ControlsChanged;
            }
        }
        if PadBind::A.just_pressed(prev, now) && self.tab == MenuTab::Controller {
            if let Some(action) = CALLOUTS[self.selected_callout].action {
                self.awaiting = Some(RebindTarget::Pad(action));
                self.status_flash = Some(format!("Press any controller button for {}...", action.label()));
            }
        }
        if PadBind::Y.just_pressed(prev, now) {
            if self.tab == MenuTab::Stats {
                self.status_flash = Some("Reset character attributes to defaults".to_string());
                return MenuEvent::ResetStats;
            }
            if self.tab == MenuTab::Audio {
                self.controls.audio = AudioSettings::default();
                self.controls.audio.push_to_engine();
                self.persist("Reset audio sliders to balanced defaults");
                return MenuEvent::ControlsChanged;
            }
            self.controls.reset_defaults();
            self.controls.audio.push_to_engine();
            self.persist("Reset all controls to defaults");
            return MenuEvent::ControlsChanged;
        }
        MenuEvent::None
    }
}

// ============================================================================
// 6. Redeemed Combat Playtest Runtime
// ============================================================================

struct SpecialClipState {
    clip: String,
    display_name: String,
    cursor: HitCursor,
    is_heavy: bool,
}

/// Active interruptible wind-up for high-commitment Force casts (Force Storm 0.38s, Force Wave 0.28s, Force Lightning 0.22s).
#[derive(Clone, Copy, Debug)]
struct PendingForceCast {
    power: ForcePower,
    tier: u8,
    release_in_s: f32,
    released: bool,
    interrupt_window_s: f32,
}

/// Live interactive & headless Combat Engine V3 controller wrapping `RedeemedAnimController`.
pub struct RedeemedPlaytest {
    pack: LoadedRedeemedPack,
    controls: ControlsConfig,
    catalog: ClipMetadataCatalog,
    chain_scales: Vec<f32>,
    walkmesh: TslWalkmeshClamp,
    controller: RedeemedAnimController,
    /// Real-time world-space Verlet/PBD robe & wide-sleeve cloth solver (zero-cost no-op on unrobed models).
    player_cloth: RobeClothSim,
    /// Optional Tier-3 forearm twist & mid-spine solver (zero-cost no-op on 2004 models).
    player_ext_rig: ExtendedRigSolver,
    /// Post-PoseGraph analytical 2-bone left-arm lightsaber hilt-lock IK solver.
    player_hilt_ik: Option<TwoHandHiltLockIK>,
    /// Smoothed blend weight (`0.0..=1.0`) for [`TwoHandHiltLockIK`].
    hilt_ik_weight: f32,
    shared_hitstop: HitstopCoordinator,
    stats: CharacterCombatStats,
    /// Per-power cooldown countdowns `[Push, Lightning, Speed, Valor, Heal]` (anti-spam).
    force_cooldowns: [f32; 5],
    /// Pending interruptible cast wind-up (Force Storm / Force Wave / Force Lightning).
    pending_force_cast: Option<PendingForceCast>,
    /// Set true whenever an enemy strike interrupts a Force cast wind-up.
    cast_windup_interrupted: bool,
    saber_instance: Option<usize>,
    saber_ignited: bool,
    /// Temporarily hides the ignited saber blade during open-handed Force Lightning / Storm / Push / Wave casts.
    saber_hidden_for_cast: bool,
    /// Post-cast re-ignition delay (`0.20 s`) letting arms return to ready-stance grip before re-igniting.
    saber_reignite_delay_s: f32,
    /// Brief post-transition suppression window (seconds) during which saber motion trails stay
    /// cleanly reset to at-rest blade geometry (prevents smears on re-ignition, form switch, and startup).
    saber_trail_suppress_s: f32,
    last_form: LightsaberForm,
    special_clip: Option<SpecialClipState>,
    /// Tracks active `BaseLocomotion` clip name so smoothstep crossfades never restart redundantly.
    base_loco_clip: String,
    currently_moving: bool,
    /// Optional explicit camera yaw override from `--drive cam_yaw=<deg>` (cleared by manual input or `cam_yaw=auto`).
    cam_yaw_override: Option<f32>,
    /// Live sparring opponents spawned on `--play --redeemed-pack`.
    enemies: Vec<SparringEnemy>,
    sparring_mode: SparringMode,
    locked_enemy: Option<usize>,
    last_hit_enemy: Option<usize>,
    popups: Vec<DamagePopupHud>,
    impact_bursts: Vec<ImpactSparkBurstVfx>,
    force_waves: Vec<ForceWaveRingVfx>,
    vfx_seed_counter: u32,
    banner: Option<(String, f32, f32)>,
    hit_counter: u32,
    hit_counter_decay_s: f32,
    speed_sparkle_accum_s: f32,
    /// Tracks whether Master Force Speed's ongoing cyan Fresnel aura (`2040`) is active on the player.
    speed_aura_active: bool,
    /// Tracks an open-space Force Lightning / Storm target points + remaining duration for clean `2066` deletion.
    open_lightning_beams: Vec<(Vec3, f32)>,
    /// Tracks active Force Push / Wave `1012` shockwave VFX for crisp cleanup.
    push_vfx_cleanup: Vec<(On, f32)>,
    /// Tracks active Force Whirlwind `1018` VFX for crisp cleanup.
    whirlwind_vfx_cleanup: Vec<(On, f32)>,
    /// Tracks enemy Sith Shock `2066` beam on player for clean deletion.
    sith_shock_vfx_s: f32,
    /// Triggers a takeoff Force-wind burst VFX (`1002`) on the next frame after `StartEvade`.
    pending_evade_vfx: bool,
    /// Schedules a second mid-dash Force-wind wake burst (`1002`) on high-DEX / Speed evades (`>= 3.2 m`).
    evade_mid_vfx_s: Option<f32>,
    /// V4 true 360° camera-relative world unit vector redirecting grounded evade root-motion magnitude!
    evade_world_dir: Option<Vec2>,
    /// Active Force-Jump Aerial Enemy-Vault arc (`B` + Forward over locked foe -> 180° flip + Flank Advantage!).
    active_vault: Option<ForceVaultState>,
    /// Cooldown timer (1.8 s) preventing Force-Jump Vault spam.
    force_jump_cd: f32,
    /// Active `FLANK ADVANTAGE!` buff timer (1.8 s on vault landing: +35% crit + bypasses frontal Guard!).
    flank_advantage_s: f32,
    /// Cached most recent camera-relative movement stick / WASD vector `(right, forward)` for 360° evades.
    last_raw_input: Vec2,
    /// Tracked WASD key hold states `[W, S, A, D]` for keyboard 360° evade / Force-Jump Vault aiming.
    held_wasd: [bool; 4],
    /// Pre-spawned hidden `w_laserfire_r` visual instances pooled for Mandalorian Gunslinger blaster bolts!
    blaster_bolt_pool: Vec<usize>,
    /// Live flying blaster bolts (both enemy Rapid Shot / Power Blast and Perfect-Parry reflected bolts!).
    active_bolts: Vec<ActiveBlasterBolt>,
    hud_visible: bool,
    wheel: RadialWheelState,
    lb_held: bool,
    lb_hold_s: f32,
    rb_held: bool,
    rb_hold_s: f32,
    rb_power_used: bool,
    v_wheel_held: bool,
    pad_prev: PadFrame,
    pad_live: Option<PadFrame>,
    pad_name: String,
    pad_ids: Option<(u16, u16)>,
    pad_connected: bool,
    lt_hold_s: f32,
    lt_combo_used: bool,
    guard_active: bool,
    guard_pad_held: bool,
    guard_key_held: bool,
    guard_drive_held: bool,
    /// Time elapsed since player began holding Guard (used for `0.22 s` / `0.30 s` Soresu Perfect Parry!).
    guard_press_age_s: f32,
    /// True while `rk_ls_guard` / `rk_ua_guard` is actively playing on `FullAction`.
    guard_clip_playing: bool,
    /// Real-time remaining duration of `0.35x` Perfect Evade bullet-time slow-mo!
    perfect_evade_slowmo_s: f32,
    /// Remaining window during which the next `Evade -> X/Y` counter is a guaranteed critical strike!
    guaranteed_counter_crit_s: f32,
    /// Wall-clock accumulator driving HUD flashing telegraph pulse.
    hud_clock_s: f32,
    pending_rumble: Option<(f32, f32, u32)>,
    rumble_remaining_s: f32,
    rmb_press: Option<(Instant, (f32, f32))>,
    mouse_pos: (f32, f32),
    window_size: (u32, u32),
    saber_trail_snapshot: Vec<(usize, Trail)>,
    active_sweep: ActiveSweepState,
    target_shake: Option<(usize, Vec3, f32)>,
    last_title: String,
    last_clip_logged: String,
    last_phase_logged: MovePhase,
    last_invuln_logged: bool,
    last_root_delta: Vec3,
    menu: ControlsMenuState,
    ui_gpu: Option<RedeemedUiRenderer>,
    font_data: Option<FontAtlasData>,
}

/// Equips a Redeemed playtest stand-in player with a real head and classic KOTOR II Jedi robes
/// (`body_variation = 9` -> `PMBIM`). Never called in vanilla mode.
pub fn equip_redeemed_stand_in(res: &mut Resources, pc: &mut tsl_world::Creature) {
    pc.stats.head = 1;
    pc.stats.duplicating_head = 0xff;
    let base_item = res.table("baseitems").and_then(|t| {
        let is_armour = |row: usize| {
            t.get(row, "modeltype")
                .and_then(|v| v.trim().parse::<i32>().ok())
                == Some(1)
        };
        (0..t.rows())
            .find(|&r| {
                is_armour(r)
                    && t.get(r, "label").is_some_and(|l| {
                        let l = l.to_ascii_lowercase();
                        l.contains("jedi") || l.contains("robe")
                    })
            })
            .or_else(|| (0..t.rows()).find(|&r| is_armour(r)))
    });
    if let Some(row) = base_item {
        let mut robe = tsl_world::Item::new(tsl_world::INVALID);
        robe.base_item = row as u32;
        robe.body_variation = 9;
        robe.texture_variation = 1;
        pc.equipment.push((tsl_render::dress::SLOT_BODY, robe));
    }
}

/// Ensures the player creature has a right-hand lightsaber item attached in `scene`.
pub fn ensure_playtest_lightsaber(res: &mut Resources, scene: &mut Scene, player_inst: usize) -> Option<usize> {
    if let Some(existing) = find_right_hand_item(scene, player_inst) {
        return Some(existing);
    }
    let hook = scene.instances.get(player_inst)?.model.find("rhand")?;
    let template_placed = scene.instances.get(player_inst)?.placed.clone();
    let placed = Placed {
        kind: ObjectKind::Item,
        model: PLAYTEST_SABER_MODEL.to_string(),
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        ..template_placed
    };
    scene.add(res, placed, Some((player_inst, hook)))
}

fn find_right_hand_item(scene: &Scene, body: usize) -> Option<usize> {
    let rhand = scene.instances.get(body)?.model.find("rhand")?;
    scene.instances.iter().position(|inst| {
        inst.placed.kind == ObjectKind::Item && inst.attach == Some((body, rhand))
    })
}

fn build_walkmesh_clamp(play: &Play) -> TslWalkmeshClamp {
    match &play.world {
        World::Sim(sim) => TslWalkmeshClamp::from_area(&sim.walkmesh),
        World::Walls(area) => TslWalkmeshClamp::from_area(area),
        World::Server => TslWalkmeshClamp::from_area(&tsl_walkmesh::Area {
            rooms: Vec::new(),
            materials: tsl_walkmesh::SurfaceMaterials::from_masks(tsl_walkmesh::MaterialMasks {
                walkable: 0,
                walk_check: 0,
                line_of_sight: 0,
                all: 0,
            }),
        }),
    }
}

fn form_display_name(form: LightsaberForm) -> &'static str {
    match form {
        LightsaberForm::ShiiCho => "FORM I // SHII-CHO",
        LightsaberForm::Makashi => "FORM II // MAKASHI",
        LightsaberForm::Soresu => "FORM III // SORESU",
        LightsaberForm::Ataru => "FORM IV // ATARU",
        LightsaberForm::Shien => "FORM V // DJEM SO",
        LightsaberForm::Niman => "FORM VI // NIMAN",
        LightsaberForm::Juyo => "FORM VII // JUYO",
    }
}

fn form_unarmed_display_name(form: LightsaberForm) -> &'static str {
    match form {
        LightsaberForm::ShiiCho => "FORM I // SHII-CHO (UNARMED)",
        LightsaberForm::Makashi => "FORM II // MAKASHI (UNARMED)",
        LightsaberForm::Soresu => "FORM III // SORESU (UNARMED)",
        LightsaberForm::Ataru => "FORM IV // ATARU (UNARMED)",
        LightsaberForm::Shien => "FORM V // DJEM SO (UNARMED)",
        LightsaberForm::Niman => "FORM VI // NIMAN (UNARMED)",
        LightsaberForm::Juyo => "FORM VII // JUYO (UNARMED)",
    }
}

fn form_from_digit(d: u8) -> Option<LightsaberForm> {
    match d {
        1 => Some(LightsaberForm::ShiiCho),
        2 => Some(LightsaberForm::Makashi),
        3 => Some(LightsaberForm::Soresu),
        4 => Some(LightsaberForm::Ataru),
        5 => Some(LightsaberForm::Shien),
        6 => Some(LightsaberForm::Niman),
        7 => Some(LightsaberForm::Juyo),
        _ => None,
    }
}

fn is_heavy_clip(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("hvy")
        || lower.contains("heartpiercer")
        || lower.contains("somersault")
        || lower.contains("butterfly")
        || lower.contains("backflip")
        || lower.contains("low_punish")
        || lower.contains("roundhouse")
        || lower.contains("spin")
        || lower.contains("sweep")
        || lower.contains("knee")
        || lower.contains("backfist")
        || lower.contains("cleave")
        || lower.contains("thrust")
        || lower.contains("ata_leap")
        || lower.contains("ua_upper")
        || lower.contains("ua_sidekick")
}

/// Minimum horizontal personal-space capsule radius (meters) maintained between living sparring
/// opponents and an armed lightsaber player so blades cross cleanly in mid-blade sweet spot.
const SPARRING_MIN_SEP_M: f32 = 1.25;
/// Tighter close-quarters personal-space radius (meters) when fighting unarmed so punches,
/// elbows, knees, and kicks visibly connect squarely on the target without torso clipping.
const SPARRING_MIN_SEP_UNARMED_M: f32 = 0.68;
/// Minimum horizontal clearance radius (meters) maintained around defeated prone corpses so combat
/// root motion and locomotion never sweep or walk straight through a fallen opponent's full body.
const CORPSE_MIN_SEP_M: f32 = 1.75;
/// Knockback impulse distance (meters) pushing a newly KO'd enemy body cleanly away from the player
/// (compensates for KOTOR II's `"dead"` collapse extending ~1.1 m forward toward the attacker).
const KO_PUSH_DIST_M: f32 = 2.05;
/// Ideal target-magnetism melee spacing for armed lightsaber combos (meters).
const MAGNETISM_SPACING_SABER_M: f32 = 1.32;
/// Ideal target-magnetism melee spacing for unarmed martial-arts combos (meters).
const MAGNETISM_SPACING_UNARMED_M: f32 = 0.78;

/// Returns authentic physical strike contact spacing (meters) for the current clip so elbows,
/// hooks, uppercuts, straight punches, kicks, and lightsabers each land in true limb/blade range.
fn ideal_melee_spacing_for_clip(clip_name: &str, is_unarmed: bool) -> f32 {
    if !is_unarmed {
        return MAGNETISM_SPACING_SABER_M;
    }
    let lower = clip_name.to_ascii_lowercase();
    if lower.contains("elbow")
        || lower.contains("knee")
        || lower.contains("hook")
        || lower.contains("upper")
    {
        0.72
    } else if lower.contains("roundhouse") {
        0.84
    } else if lower.contains("kick")
        || lower.contains("sweep")
        || lower.contains("low_punish")
    {
        0.96
    } else {
        MAGNETISM_SPACING_UNARMED_M
    }
}

// ============================================================================
// 5b. Continuous 5-Substep Swept Lightsaber & Unarmed Limb Hitboxes
// ============================================================================

/// Anatomical / weapon zone intersected by a live swept strike segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitZone {
    BladeClash,
    Head,
    Torso,
    Legs,
}

/// World-space hurtbox capsule `[a, b]` with radius `radius` anchored on a live skeleton.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HurtCapsule {
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
    pub zone: HitZone,
}

/// Live per-swing swept hitbox tracking state (supports multi-enemy cleave without double-hitting).
#[derive(Clone, Debug, Default)]
struct ActiveSweepState {
    clip_key: String,
    window_id: u16,
    prev_segments: Vec<(Vec3, Vec3, f32)>,
    /// Previous frame's weapon/limb segments tracked continuously during the entire attack clip
    /// (including Windup) so Frame 1 of `hit_on` ALWAYS sweeps `f(hit_on - 1) -> f(hit_on)` with
    /// zero entry-frame tunneling on fast swings!
    last_frame_clip_key: String,
    last_frame_segments: Vec<(Vec3, Vec3, f32)>,
    hit_enemies: Vec<usize>,
    hit_generic_instances: Vec<usize>,
    /// Short fallback sweep timer opened around discrete `"hit"` on legacy clips without `hit_on..hit_off`.
    fallback_hit_timer_s: f32,
}

impl ActiveSweepState {
    fn reset(&mut self) {
        self.clip_key.clear();
        self.window_id = 0;
        self.prev_segments.clear();
        self.last_frame_clip_key.clear();
        self.last_frame_segments.clear();
        self.hit_enemies.clear();
        self.hit_generic_instances.clear();
        self.fallback_hit_timer_s = 0.0;
    }
}

/// Exact closest points between line segments `[a0, a1]` and `[b0, b1]` (Ericson §5.1.9).
/// Returns `(dist_sq, closest_on_a, closest_on_b)`.
pub(crate) fn closest_points_segments(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> (f32, Vec3, Vec3) {
    let d1 = a1 - a0;
    let d2 = b1 - b0;
    let r = a0 - b0;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let eps = 1e-8;

    let (s, t) = if a <= eps && e <= eps {
        (0.0, 0.0)
    } else if a <= eps {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= eps {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom.abs() > eps {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };

    let ca = a0 + d1 * s;
    let cb = b0 + d2 * t;
    ((ca - cb).length_squared(), ca, cb)
}

/// Continuous multi-substep swept segment-vs-capsule intersection test (anti-tunneling for fast swings).
/// Checks `BladeClash` priority first when present, else returns the earliest/closest body contact
/// point and [`HitZone`].
pub(crate) fn swept_segment_vs_capsules(
    prev_a: Vec3,
    prev_b: Vec3,
    cur_a: Vec3,
    cur_b: Vec3,
    weapon_radius: f32,
    capsules: &[HurtCapsule],
    substeps: usize,
) -> Option<(Vec3, HitZone)> {
    let steps = substeps.max(1);
    for step in 1..=steps {
        let frac = step as f32 / steps as f32;
        let sa = prev_a.lerp(cur_a, frac);
        let sb = prev_b.lerp(cur_b, frac);

        let mut best_clash: Option<(f32, Vec3)> = None;
        let mut best_body: Option<(f32, Vec3, HitZone)> = None;

        for cap in capsules {
            let (d2, ca, cb) = closest_points_segments(sa, sb, cap.a, cap.b);
            let max_r = weapon_radius + cap.radius;
            if d2 <= max_r * max_r {
                // Place spark/contact point right on the target surface between blade/limb and hurtbox.
                let contact = cb.lerp(ca, 0.35);
                if cap.zone == HitZone::BladeClash {
                    if best_clash.is_none_or(|(bd, _)| d2 < bd) {
                        best_clash = Some((d2, contact));
                    }
                } else if best_body.is_none_or(|(bd, _, _)| d2 < bd) {
                    best_body = Some((d2, contact, cap.zone));
                }
            }
        }

        if let Some((_, pt)) = best_clash {
            return Some((pt, HitZone::BladeClash));
        }
        if let Some((_, pt, zone)) = best_body {
            return Some((pt, zone));
        }
    }
    None
}

fn find_node_world_pos(scene: &Scene, instance: usize, names: &[&str]) -> Option<Vec3> {
    let inst = scene.instances.get(instance)?;
    for &name in names {
        if let Some(idx) = inst.model.find(name)
            && let Some(m) = inst.world.get(idx)
        {
            return Some(m.w_axis.truncate());
        }
    }
    None
}

/// Extracts the live world-space lightsaber blade segment `(hilt, tip, radius)` directly from
/// `Scene::sabers` and the attached saber instance's world transform.
fn saber_blade_segment_world(
    scene: &Scene,
    owner_inst: usize,
    saber_inst: Option<usize>,
    radius: f32,
) -> Option<(Vec3, Vec3, f32)> {
    if let Some(si) = saber_inst
        && let Some(s_inst) = scene.instances.get(si)
        && !s_inst.hidden
    {
        for blade in &scene.sabers.blades {
            if let Some(it) = scene.items.get(blade.item)
                && it.instance == si
                && let Some(&world_m) = s_inst.world.get(it.node)
                && blade.positions.len() >= 4
            {
                let hilt = world_m.transform_point3(Vec3::from(blade.positions[0]));
                let tip = world_m.transform_point3(Vec3::from(blade.positions[3]));
                if (tip - hilt).length_squared() > 0.04 {
                    return Some((hilt, tip, radius));
                }
            }
        }
        // Fallback: saber instance root transform with standard 1.06 m blade along +Z.
        if let Some(&root_m) = s_inst.world.first() {
            let hilt = root_m.w_axis.truncate();
            let dir = root_m.z_axis.truncate().normalize_or_zero();
            if dir.length_squared() > 0.5 {
                return Some((hilt, hilt + dir * 1.06, radius));
            }
        }
    }
    // Ultimate fallback: `rhand` socket on owner skeleton.
    let inst = scene.instances.get(owner_inst)?;
    let rhand = inst.model.find("rhand")?;
    let m = *inst.world.get(rhand)?;
    let hilt = m.w_axis.truncate();
    let dir = m.z_axis.truncate().normalize_or_zero();
    Some((hilt, hilt + if dir.length_squared() > 0.5 { dir } else { Vec3::Z } * 1.06, radius))
}

/// Extracts active striking limb world-space segments `(proximal, distal, radius)` for unarmed clips.
fn unarmed_limb_segments_world(scene: &Scene, player_inst: usize, clip_name: &str) -> Vec<(Vec3, Vec3, f32)> {
    let lower = clip_name.to_ascii_lowercase();
    let pairs: &[(&[&str], &[&str], f32)] = if lower.contains("kick")
        || lower.contains("roundhouse")
        || lower.contains("sweep")
        || lower.contains("low_punish")
    {
        &[
            (&["rshin_g", "rshin"], &["rfootT_g", "rfoot_g", "rfoot"], 0.16),
            (&["lshin_g", "lshin"], &["lfootT_g", "lfoot_g", "lfoot"], 0.16),
        ]
    } else if lower.contains("knee") {
        &[
            (&["rthigh_g", "rthigh"], &["rshin_g", "rshin"], 0.17),
            (&["lthigh_g", "lthigh"], &["lshin_g", "lshin"], 0.17),
        ]
    } else if lower.contains("elbow") {
        &[
            (&["Rbicep_g", "rbicep_g", "Rbicep"], &["Rforearm_g", "rforearm_g", "Rforearm"], 0.16),
            (&["Lbicep_g", "lbicep_g", "Lbicep"], &["Lforearm_g", "lforearm_g", "Lforearm"], 0.16),
        ]
    } else if lower.contains("jab") || lower.contains("palm") || lower.contains("left") {
        &[
            (&["Lforearm_g", "lforearm_g", "Lforearm"], &["Lhand_g", "lhand_g", "lhand"], 0.15),
            (&["Rforearm_g", "rforearm_g", "Rforearm"], &["Rhand_g", "rhand_g", "rhand"], 0.15),
        ]
    } else if lower.contains("cross")
        || lower.contains("hook")
        || lower.contains("upper")
        || lower.contains("backfist")
    {
        &[
            (&["Rforearm_g", "rforearm_g", "Rforearm"], &["Rhand_g", "rhand_g", "rhand"], 0.15),
            (&["Lforearm_g", "lforearm_g", "Lforearm"], &["Lhand_g", "lhand_g", "lhand"], 0.15),
        ]
    } else {
        &[
            (&["Rforearm_g", "rforearm_g", "Rforearm"], &["Rhand_g", "rhand_g", "rhand"], 0.15),
            (&["Lforearm_g", "lforearm_g", "Lforearm"], &["Lhand_g", "lhand_g", "lhand"], 0.15),
            (&["rshin_g", "rshin"], &["rfootT_g", "rfoot_g", "rfoot"], 0.16),
            (&["lshin_g", "lshin"], &["lfootT_g", "lfoot_g", "lfoot"], 0.16),
        ]
    };

    let mut out = Vec::with_capacity(pairs.len());
    for &(a_names, b_names, r) in pairs {
        if let (Some(a), Some(b)) = (
            find_node_world_pos(scene, player_inst, a_names),
            find_node_world_pos(scene, player_inst, b_names),
        ) {
            // Extend distal fist/boot slightly (+0.08 m) to cover knuckles/toes past wrist/ankle bone joint.
            let ext = (b - a).normalize_or_zero() * 0.08;
            out.push((a, b + ext, r));
        }
    }
    out
}

/// Builds live world-space skeleton hurtbox capsules (Head, Torso, Legs, plus active guard saber)
/// for a sparring opponent.
fn enemy_hurtboxes_world(scene: &Scene, enemy: &SparringEnemy) -> Vec<HurtCapsule> {
    let mut caps = Vec::with_capacity(5);
    let inst = enemy.instance;

    // Active guard lightsaber blade capsule takes visual clash priority when enemy is blocking!
    if enemy.armed
        && enemy.blocking_s > 0.0
        && enemy.guard_broken_s <= 0.0
        && let Some((a, b, r)) = saber_blade_segment_world(scene, inst, enemy.saber_instance, 0.15)
    {
        caps.push(HurtCapsule { a, b, radius: r, zone: HitZone::BladeClash });
    }

    let pelvis = find_node_world_pos(scene, inst, &["pelvis_g", "pelvis"]);
    let torso_upr = find_node_world_pos(scene, inst, &["torsoUpr_g", "torsoupr_g", "torso_g", "torso"]);
    let neck = find_node_world_pos(scene, inst, &["necklwr_g", "neck_g", "neck"]);
    let head = find_node_world_pos(scene, inst, &["head_g", "headhook", "head"]);

    if let (Some(p), Some(tu)) = (pelvis, torso_upr) {
        caps.push(HurtCapsule {
            a: p - Vec3::Z * 0.06,
            b: tu + Vec3::Z * 0.08,
            radius: 0.27,
            zone: HitZone::Torso,
        });
    }
    if let (Some(n), Some(h)) = (neck.or(torso_upr), head) {
        caps.push(HurtCapsule {
            a: n,
            b: h + Vec3::Z * 0.15,
            radius: 0.16,
            zone: HitZone::Head,
        });
    }
    if let (Some(lt), Some(lf)) = (
        find_node_world_pos(scene, inst, &["lthigh_g", "lthigh"]),
        find_node_world_pos(scene, inst, &["lfoot_g", "lshin_g", "lfoot"]),
    ) {
        caps.push(HurtCapsule { a: lt, b: lf, radius: 0.16, zone: HitZone::Legs });
    }
    if let (Some(rt), Some(rf)) = (
        find_node_world_pos(scene, inst, &["rthigh_g", "rthigh"]),
        find_node_world_pos(scene, inst, &["rfoot_g", "rshin_g", "rfoot"]),
    ) {
        caps.push(HurtCapsule { a: rt, b: rf, radius: 0.16, zone: HitZone::Legs });
    }

    if caps.is_empty() {
        // Non-humanoid fallback capsule.
        caps.push(HurtCapsule {
            a: enemy.pos + Vec3::Z * 0.22,
            b: enemy.pos + Vec3::Z * 1.65,
            radius: 0.34,
            zone: HitZone::Torso,
        });
    }
    caps
}

/// Configures the opt-in Redeemed third-person action-combat follow camera (NEVER called in vanilla
/// `--play`): pulls distance to `4.55 m` with waist-centered `eye_height = 1.08` and a gentle `80°`
/// (`-10°` downward) look pitch so the hero's full boots sit cleanly above the bottom HUD strip while
/// overhead saber cleaves keep generous headroom below the top enemy bar.
pub(crate) fn configure_combat_camera(scene: &Scene, play: &mut Play) {
    let style = CameraStyle {
        distance: 4.55,
        speed: 20.0,
        pitch: 80.0,
        tilt_up: 18.0,
        tilt_down: 18.0,
        height: 0.92,
        tilt_speed: 30.0,
        rotation: 180.0,
        view_angle: 56.0,
    };
    let eye_height = 1.08;
    let preserved_yaw = if play.follow.yaw.is_finite() {
        play.follow.yaw
    } else {
        yaw_of(Vec2::from_angle(play.player.facing))
    };
    let options = play.follow.options;
    let mouse_look_option = play.follow.mouse_look_option;
    let mut follow = FollowCamera::new(style, options, play.player.pos, play.player.facing, eye_height);
    follow.mouse_look_option = mouse_look_option;
    let target_tilt = style.pitch - 90.0; // -10.0 deg -> look_pitch = 80.0 deg inside [-18, +18]
    follow.stick.tilt = target_tilt;
    follow.tilt = target_tilt;
    follow.yaw = preserved_yaw;
    let rays = play.world.rays_in(scene, play.motion.appearance.as_deref());
    for _ in 0..8 {
        follow.frame(play.player.pos, Vec3::Z, &FollowInput::default(), 0.0, &rays);
    }
    play.follow = follow;
}

/// Computes the next smoothly-eased `FollowCamera::yaw` framing a locked target at `+18°`
/// over-the-shoulder action angle (shortest angular delta, exponential rate `4.5 * dt`).
pub(crate) fn ease_duel_lock_yaw(cur_yaw: f32, player_pos: Vec3, target_pos: Vec3, dt: f32) -> f32 {
    let to_target = (target_pos - player_pos).truncate();
    if to_target.length_squared() <= 0.16 || dt <= 0.0 {
        return cur_yaw;
    }
    let desired_yaw = yaw_of(to_target) + 18.0;
    let delta = (desired_yaw - cur_yaw + 180.0).rem_euclid(360.0) - 180.0;
    let alpha = 1.0 - (-4.5 * dt).exp();
    cur_yaw + delta * alpha
}

/// Enforces a walkmesh-clamped minimum horizontal personal-space radius between a living enemy and
/// the player so unarmed combos and close-quarters strikes never clip through the opponent's torso.
pub(crate) fn enforce_personal_space(
    enemy_pos: Vec3,
    player_pos: Vec3,
    player_facing: f32,
    min_sep: f32,
    max_step: f32,
    walkmesh: &impl WalkmeshClamp,
    ground_z_fn: impl Fn(f32, f32) -> Option<f32>,
) -> Vec3 {
    let away = (enemy_pos - player_pos).truncate();
    let dist = away.length();
    if dist >= min_sep {
        return enemy_pos;
    }
    let dir = if dist > 1e-4 {
        away / dist
    } else {
        Vec2::new(player_facing.cos(), player_facing.sin())
    };
    let push = (min_sep - dist).min(max_step.max(0.0));
    if push <= 1e-5 {
        return enemy_pos;
    }
    let moved = walkmesh.clamp_move(enemy_pos, Vec3::new(dir.x * push, dir.y * push, 0.0), 0.42);
    let mut next = moved.position;
    if let Some(z) = ground_z_fn(next.x, next.y) {
        next.z = z;
    }
    next
}

/// Helper that advances `start` by `delta` via `walkmesh.clamp_move` and, when an invisible
/// multi-room walkmesh seam stops the ray short in open ground (like `601dan`'s courtyard seam),
/// verifies continuous walkable ground along the step (within `0.65 m` height) plus `radius`
/// clearance ahead of the destination before accepting the seam-crossing step.
pub(crate) fn clamp_move_crossing_room_seams(
    start: Vec3,
    delta: Vec3,
    radius: f32,
    walkmesh: &impl WalkmeshClamp,
    ground_z_fn: &impl Fn(f32, f32) -> Option<f32>,
) -> Vec3 {
    let desired_len = delta.truncate().length();
    let moved = walkmesh.clamp_move(start, delta, radius);
    let mut next = moved.position;
    let moved_len = (next - start).truncate().length();
    if desired_len > 1e-4 && moved_len < desired_len * 0.75 {
        let dir = delta.truncate() / desired_len;
        for frac in [1.0f32, 0.85, 0.70, 0.55, 0.40, 0.25] {
            let cand_xy = start.truncate() + delta.truncate() * frac;
            let mut continuous = true;
            let mut cand_z = start.z;
            for s in [0.25f32, 0.50, 0.75, 1.0] {
                let p = start.truncate() + (cand_xy - start.truncate()) * s;
                let Some(z) = ground_z_fn(p.x, p.y) else {
                    continuous = false;
                    break;
                };
                if (z - start.z).abs() > 0.65 {
                    continuous = false;
                    break;
                }
                cand_z = z;
            }
            if !continuous {
                continue;
            }
            let ahead = cand_xy + dir * radius.min(0.40);
            if !ground_z_fn(ahead.x, ahead.y).is_some_and(|z| (z - cand_z).abs() <= 0.65) {
                continue;
            }
            let probe = Vec3::new(cand_xy.x, cand_xy.y, cand_z);
            // Real arena walls clamp zero-delta probes (`hit_wall == true`), whereas valid
            // walkable ground across an internal room seam accepts `probe` cleanly.
            let check = walkmesh.clamp_move(probe, Vec3::ZERO, radius);
            if !check.hit_wall && (check.position - probe).truncate().length() <= 0.05 {
                next = probe;
                break;
            }
        }
    }
    if let Some(z) = ground_z_fn(next.x, next.y) {
        next.z = z;
    }
    next
}

/// Projects a player's `candidate` world position outside every living sparring enemy's
/// `living_min_sep` (`1.58 m`) torso cylinder AND every defeated enemy's `corpse_min_sep` (`1.75 m`)
/// prone footprint (walkmesh-clamped), preventing combat root motion or walking from clipping
/// into living torsos or sweeping straight through fallen bodies.
pub(crate) fn clamp_player_against_enemies(
    candidate: Vec3,
    prev_pos: Vec3,
    enemies: &[(Vec3, bool)],
    living_min_sep: f32,
    corpse_min_sep: f32,
    walkmesh: &impl WalkmeshClamp,
    ground_z_fn: impl Fn(f32, f32) -> Option<f32>,
) -> Vec3 {
    let mut pos = candidate;
    for &(enemy_pos, alive) in enemies {
        let min_r = if alive { living_min_sep } else { corpse_min_sep };
        let delta = (pos - enemy_pos).truncate();
        let dist = delta.length();
        if dist >= min_r {
            continue;
        }
        // Prevent tunneling across an enemy's center: if `candidate` overshot past `enemy_pos`
        // relative to `prev_pos`, push back onto the approach side instead of popping through!
        let prev_away = (prev_pos - enemy_pos).truncate();
        let dir = if prev_away.length_squared() > 1e-4 && delta.dot(prev_away) < 0.0 {
            prev_away.normalize()
        } else if dist > 1e-4 {
            delta / dist
        } else if prev_away.length_squared() > 1e-4 {
            prev_away.normalize()
        } else {
            Vec2::NEG_Y
        };
        let target_xy = enemy_pos.truncate() + dir * min_r;
        let push = Vec3::new(target_xy.x - pos.x, target_xy.y - pos.y, 0.0);
        if push.length_squared() <= 1e-10 {
            continue;
        }
        pos = clamp_move_crossing_room_seams(pos, push, 0.35, walkmesh, &ground_z_fn);
    }
    pos
}

/// Builds the separation circles passed to [`clamp_player_against_enemies`]:
/// - Living enemies occupy a single cylinder at `pos` (`living_min_sep = 1.58 m`).
/// - Defeated corpses lie supine across ~1.5 m in KOTOR II's `"dead"` animation (feet along
/// `+facing`, head along `-facing`), so they emit circles at root (`pos`), feet (`+0.65 m`),
/// and head/shoulders (`-0.85 m`) at `corpse_min_sep = 1.75 m`, ensuring the player's boots
/// never stand on or clip a fallen head, torso, or legs from any angle!
pub(crate) fn build_enemy_separation_circles(enemies: &[(Vec3, f32, bool)]) -> Vec<(Vec3, bool)> {
    let mut circles = Vec::with_capacity(enemies.len() * 3);
    for &(pos, facing, alive) in enemies {
        circles.push((pos, alive));
        if !alive {
            let fwd = Vec3::new(facing.cos(), facing.sin(), 0.0);
            circles.push((pos + fwd * 0.65, false));
            circles.push((pos - fwd * 0.85, false));
        }
    }
    circles
}

/// Pushes a newly defeated enemy cleanly `push_m` (`2.05 m`) away from `player_pos` along
/// `(enemy_pos - player_pos)` (walkmesh-clamped with room-seam crossing) so the player never stands
/// atop a fallen body.
pub(crate) fn push_defeated_enemy_away(
    enemy_pos: Vec3,
    player_pos: Vec3,
    player_facing: f32,
    push_m: f32,
    walkmesh: &impl WalkmeshClamp,
    ground_z_fn: impl Fn(f32, f32) -> Option<f32>,
) -> Vec3 {
    let away = (enemy_pos - player_pos).truncate();
    let dir = if away.length_squared() > 1e-4 {
        away.normalize()
    } else {
        Vec2::new(player_facing.cos(), player_facing.sin())
    };
    clamp_move_crossing_room_seams(
        enemy_pos,
        Vec3::new(dir.x * push_m, dir.y * push_m, 0.0),
        0.42,
        walkmesh,
        &ground_z_fn,
    )
}

/// Computes a safe arena holo-respawn position: uses `spawn_pos` when `>= 2.6 m` from `player_pos`,
/// otherwise shifts `2.8 m` away from `player_pos` along `spawn_pos - player_pos` (walkmesh-clamped)
/// so a respawning opponent never materializes inside or right next to the player.
pub(crate) fn compute_safe_respawn_pos(
    spawn_pos: Vec3,
    player_pos: Vec3,
    player_facing: f32,
    walkmesh: &impl WalkmeshClamp,
    ground_z_fn: impl Fn(f32, f32) -> Option<f32>,
) -> Vec3 {
    let away = (spawn_pos - player_pos).truncate();
    let dist = away.length();
    if dist >= 2.6 {
        let mut p = spawn_pos;
        if let Some(z) = ground_z_fn(p.x, p.y) {
            p.z = z;
        }
        return p;
    }
    let base_dir = if dist > 1e-4 {
        away / dist
    } else {
        Vec2::new(player_facing.cos(), player_facing.sin())
    };
    let candidates = [
        base_dir,
        Vec2::new(-base_dir.y, base_dir.x),
        Vec2::new(base_dir.y, -base_dir.x),
        -base_dir,
    ];
    let mut best = spawn_pos;
    let mut best_dist = -1.0f32;
    for dir in candidates {
        let moved = walkmesh.clamp_move(player_pos, Vec3::new(dir.x * 2.8, dir.y * 2.8, 0.0), 0.42);
        let mut p = moved.position;
        if let Some(z) = ground_z_fn(p.x, p.y) {
            p.z = z;
        }
        let d = (p - player_pos).truncate().length();
        if d > best_dist {
            best = p;
            best_dist = d;
        }
        if d >= 2.55 {
            break;
        }
    }
    best
}

/// Returns whether a generic scene creature instance should be skipped by melee hit-scans because
/// it belongs to the sparring arena roster (prevents defeated sparring enemies from receiving
/// standing flinch overlays or shake on top of their prone `"dead"` pose!).
#[inline]
pub(crate) fn is_excluded_generic_creature(instance: usize, sparring_instances: &[(usize, bool)]) -> bool {
    sparring_instances.iter().any(|&(inst, _alive)| inst == instance)
}

/// Deletes ALL active instances of `visual` on `on` (`Scene::delete_visual_effect` stops one per call,
/// so dual-hand beams like two `2066` effects must loop until every matching effect is stopped).
fn delete_all_vfx(scene: &mut Scene, on: On, visual: u16) {
    while scene.delete_visual_effect(on, visual) {}
}

/// Resets a single `SceneSaber` blade's motion-trail ring buffer and rebuilds its at-rest quad
/// strip vertices immediately so non-attack snaps never leave a stray white flash smear on screen.
pub(crate) fn reset_saber_blade_to_at_rest(blade: &mut tsl_render::saber::SceneSaber) {
    blade.trail = Trail::default();
    let now = tsl_render::saber::World {
        position: [0.0; 3],
        orientation: [1.0, 0.0, 0.0, 0.0],
    };
    let mut tris = tsl_render::saber::triangles(&tsl_render::saber::draw(&blade.trail, &blade.mesh(), &now));
    let fill = tris.first().copied().unwrap_or(([0.0; 3], [0.0; 2]));
    tris.truncate(tsl_render::saber::CAPACITY);
    tris.resize(tsl_render::saber::CAPACITY, fill);
    if tris != blade.vertices {
        blade.vertices = tris;
        blade.version = blade.version.wrapping_add(1);
    }
}

/// Clears the motion-trail ring buffer and restores crisp at-rest geometry for every lightsaber
/// blade draw item belonging to `saber_inst`.
pub(crate) fn clear_saber_trails(scene: &mut Scene, saber_inst: usize) {
    for blade in &mut scene.sabers.blades {
        if scene.items.get(blade.item).is_some_and(|it| it.instance == saber_inst) {
            reset_saber_blade_to_at_rest(blade);
        }
    }
}

/// Returns whether the player's lightsaber should emit dynamic swept motion trails on this frame.
/// Trails are emitted ONLY during active melee swings/parries — NEVER during stance idles,
/// locomotion crossfades, form switches, re-ignition recovery, Force casts, guard, evades,
/// or bullet-time Style Wheel pauses.
#[allow(clippy::too_many_arguments)]
pub(crate) fn should_emit_saber_trail(
    blade_on: bool,
    wheel_open: bool,
    guard_clip_playing: bool,
    is_evading: bool,
    phase: MovePhase,
    special_clip_name: Option<&str>,
    suppress_s: f32,
) -> bool {
    if !blade_on || wheel_open || guard_clip_playing || is_evading || suppress_s > 0.0 {
        return false;
    }
    if let Some(clip) = special_clip_name {
        let lower = clip.to_ascii_lowercase();
        return !lower.starts_with("rk_force_") && !lower.starts_with("castout") && lower != "g2w1";
    }
    matches!(phase, MovePhase::Active | MovePhase::FollowThrough)
}

/// Enemy afflicted-posture playback descriptor returned by [`select_enemy_status_spec`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EnemyStatusAnimSpec {
    pub anims: [&'static str; 4],
    pub hold_end: bool,
    pub rate: f32,
    pub max_transition: f32,
}

/// Selects the authentic KOTOR II afflicted animation & playback parameters for a sparring enemy:
/// - Force Wave / Push knockback recoil (`knockback_flinch_s > 0.0`) -> violent airborne `"whirlwind"`
/// - Active Force Storm / Lightning electrocution (`lightning_beam_s > 0.0`) -> writhing `"choke"`
/// - Guard Broken / Poise Shattered (`guard_broken_s > 0.0`) -> collapsed `"kneel"` (`once = true`,
/// fast `2.2x` drop holding low on knees at 50% height for BOTH Sith Marauder & Echani Duelist!)
/// - Shock Stunned without guard break (`stun_s > 0.0`) -> doubled-over `"horror"`
pub(crate) fn select_enemy_status_spec(
    knockback_flinch_s: f32,
    lightning_beam_s: f32,
    guard_broken_s: f32,
    stun_s: f32,
    flinch_clip: &'static str,
) -> Option<EnemyStatusAnimSpec> {
    if knockback_flinch_s > 0.0 {
        Some(EnemyStatusAnimSpec {
            anims: ["whirlwind", "horror", "kneel", flinch_clip],
            hold_end: false,
            rate: 1.35,
            max_transition: 0.06,
        })
    } else if lightning_beam_s > 0.0 {
        Some(EnemyStatusAnimSpec {
            anims: ["choke", "horror", "kneel", flinch_clip],
            hold_end: false,
            rate: 1.0,
            max_transition: 0.10,
        })
    } else if guard_broken_s > 0.0 {
        Some(EnemyStatusAnimSpec {
            anims: ["kneel", "horror", "choke", flinch_clip],
            hold_end: true,
            rate: 2.2,
            max_transition: 0.08,
        })
    } else if stun_s > 0.0 {
        Some(EnemyStatusAnimSpec {
            anims: ["horror", "choke", "kneel", flinch_clip],
            hold_end: false,
            rate: 1.0,
            max_transition: 0.12,
        })
    } else {
        None
    }
}

/// Legacy status-animation priority helper (kept for compatibility with V3.1 tests).
#[cfg(test)]
pub(crate) fn select_enemy_status_anims(
    lightning_beam_s: f32,
    guard_broken_s: f32,
    stun_s: f32,
    flinch_clip: &'static str,
) -> Option<[&'static str; 4]> {
    select_enemy_status_spec(0.0, lightning_beam_s, guard_broken_s, stun_s, flinch_clip).map(|s| s.anims)
}

/// Switches a sparring enemy's animation using `play_channel` (preserving `clock` when already
/// playing, syncing attached heads, supporting `hold_end` / `rate` cleanly) while capping blend
/// transition time (`<= max_transition`). Optionally clears any lingering hit-flinch overlay.
fn set_enemy_animation_snappy_ex(
    scene: &mut Scene,
    inst_idx: usize,
    names: &[&str],
    max_transition: f32,
    hold_end: bool,
    rate: f32,
    clear_overlay: bool,
) {
    let chosen = scene.instances.get(inst_idx).and_then(|inst| {
        names
            .iter()
            .find_map(|n| tsl_render::anim::find_animation(&inst.chain, n).map(|a| a.name.clone()))
    });
    let Some(target_name) = chosen else { return };
    let prev_anim = scene
        .instances
        .get(inst_idx)
        .and_then(|i| i.animations.first().cloned());
    if clear_overlay
        && let Some(inst) = scene.instances.get_mut(inst_idx)
    {
        inst.overlay = None;
    }
    let flags = if hold_end { 1 } else { 0 };
    scene.play_channel(inst_idx, &target_name, rate, flags, 0.0);
    if let Some(inst) = scene.instances.get_mut(inst_idx) {
        let changed = prev_anim
            .as_deref()
            .is_none_or(|p| !p.eq_ignore_ascii_case(&target_name));
        if changed {
            inst.transition = inst.transition.min(max_transition);
        }
    }
}

/// Switches a sparring enemy's normal looping animation (`rate = 1.0`, `once = false`) with capped blend.
fn set_enemy_animation_snappy(scene: &mut Scene, inst_idx: usize, names: &[&str], max_transition: f32) {
    set_enemy_animation_snappy_ex(scene, inst_idx, names, max_transition, false, 1.0, false);
}

/// Immediately deletes any live Unblockable Heavy crimson telegraph VFX (`2062`) on `enemy`.
fn clear_enemy_telegraph_vfx(scene: &mut Scene, enemy: &mut SparringEnemy) {
    if enemy.telegraph_vfx_active {
        enemy.telegraph_vfx_active = false;
        delete_all_vfx(scene, On::Instance(enemy.instance), UNBLOCKABLE_TELEGRAPH_VFX);
    }
}

/// Pure state-snapping core backing [`snap_saber_retracted`]: forces an instance to the end of
/// its `"off"` animation with zero blend transition (`weight = 1.0`, `transition = 0.0`,
/// `once = true`, `pose = None`) and resets every matching lightsaber blade's `Trail` ring.
pub(crate) fn snap_saber_state_retracted(
    inst: &mut tsl_render::scene::Instance,
    blades: &mut [tsl_render::saber::SceneSaber],
    items: &[tsl_render::scene::DrawItem],
    saber_inst: usize,
) {
    let off_len = inst
        .animations
        .first()
        .and_then(|name| tsl_render::anim::find_animation(&inst.chain, name))
        .map_or(0.0, |a| a.length);
    inst.clock = off_len;
    inst.weight = 1.0;
    inst.transition = 0.0;
    inst.once = true;
    inst.pose = None;
    for blade in blades {
        if items.get(blade.item).is_some_and(|it| it.instance == saber_inst) {
            reset_saber_blade_to_at_rest(blade);
        }
    }
}

/// Immediately snaps a lightsaber instance to its fully-retracted `"off"` pose on frame 0
/// (`weight = 1.0`, `transition = 0.0`, `clock = anim.length`, `once = true`, `pose = None`)
/// and clears its active `Trail` ring in `scene.sabers.blades` so zero stray blade stub or
/// trail ribbon lingers on the first frame of Force Lightning or Force Wave!
pub(crate) fn snap_saber_retracted(scene: &mut Scene, saber_inst: usize) {
    scene.set_animation(saber_inst, &["off"]);
    if let Some(inst) = scene.instances.get_mut(saber_inst) {
        snap_saber_state_retracted(inst, &mut scene.sabers.blades, &scene.items, saber_inst);
    }
}

/// Immediately snaps a lightsaber instance to its fully-ignited `"powered"` pose with zero blend
/// transition and crisp at-rest blade geometry (no half-ignited stub or re-ignition smear!).
pub(crate) fn snap_saber_powered_clean(scene: &mut Scene, saber_inst: usize) {
    scene.set_animation(saber_inst, &["powered"]);
    if let Some(inst) = scene.instances.get_mut(saber_inst) {
        inst.clock = 0.0;
        inst.weight = 1.0;
        inst.transition = 0.0;
        inst.once = false;
        inst.pose = None;
    }
    clear_saber_trails(scene, saber_inst);
}

/// Returns whether the lightsaber blade visual should currently be ignited (`"powered"` vs `"off"`).
#[inline]
pub(crate) fn effective_saber_blade_on(
    wield: WeaponWield,
    saber_ignited: bool,
    saber_hidden_for_cast: bool,
) -> bool {
    !matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
        && saber_ignited
        && !saber_hidden_for_cast
}

/// Returns whether casting `power` should temporarily extinguish/hide an ignited lightsaber blade
/// (all open-handed Force casts: Push/Whirlwind/Force Wave and Shock/Lightning/Force Storm).
#[inline]
pub(crate) fn should_hide_saber_for_power(
    power: ForcePower,
    wield: WeaponWield,
    saber_ignited: bool,
) -> bool {
    matches!(power, ForcePower::Lightning | ForcePower::Push)
        && saber_ignited
        && !matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
}

/// Returns whether a saber hidden for Force Lightning / Storm / Push / Whirlwind / Wave should now
/// be restored (cast finished or interrupted).
#[inline]
pub(crate) fn should_restore_saber_after_cast(
    saber_hidden_for_cast: bool,
    active_special_display: Option<&str>,
) -> bool {
    saber_hidden_for_cast
        && !matches!(
            active_special_display,
            Some(
                "SHOCK"
                    | "FORCE LIGHTNING"
                    | "FORCE STORM"
                    | "FORCE PUSH"
                    | "FORCE WHIRLWIND"
                    | "FORCE WAVE"
            )
        )
}

/// Returns whether the post-cast re-ignition gate allows restoring the lightsaber on this frame
/// (requires `reignite_delay_s <= 0.0` so arms blend back into guard grip BEFORE igniting!).
#[inline]
pub(crate) fn should_restore_saber_now(
    saber_hidden_for_cast: bool,
    active_special_display: Option<&str>,
    reignite_delay_s: f32,
) -> bool {
    reignite_delay_s <= 0.0 && should_restore_saber_after_cast(saber_hidden_for_cast, active_special_display)
}

/// Resolves a `--drive lock=<name|idx>` specifier against `(enemy_name, is_alive)` entries.
pub(crate) fn resolve_enemy_lock_spec(enemies: &[(&str, bool)], spec: &str) -> Option<usize> {
    let q = spec.trim().to_ascii_lowercase();
    if q.is_empty() || enemies.is_empty() {
        return None;
    }
    if let Ok(idx) = q.parse::<usize>() {
        return (idx < enemies.len()).then_some(idx);
    }
    enemies
        .iter()
        .enumerate()
        .find(|(_, (name, alive))| *alive && name.to_ascii_lowercase().contains(&q))
        .or_else(|| {
            enemies
                .iter()
                .enumerate()
                .find(|(_, (name, _))| name.to_ascii_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
}

/// Picks the nearest living enemy (excluding `defeated_idx`) when auto-switching lock-on on defeat.
pub(crate) fn pick_next_alive_enemy(
    enemies: &[(Vec3, bool)],
    defeated_idx: usize,
    ref_pos: Vec3,
) -> Option<usize> {
    enemies
        .iter()
        .enumerate()
        .filter(|(i, (_, alive))| *i != defeated_idx && *alive)
        .min_by(|(_, (a, _)), (_, (b, _))| {
            a.distance_squared(ref_pos).total_cmp(&b.distance_squared(ref_pos))
        })
        .map(|(i, _)| i)
}

/// Pre-spawns a small pool of hidden `w_laserfire_r` visual instances for Mandalorian Gunslinger
/// blaster bolts & Perfect-Parry reflected bolts (zero runtime `Resources` access required during combat!).
fn spawn_blaster_bolt_pool(res: &mut Resources, scene: &mut Scene) -> Vec<usize> {
    let mut pool = Vec::with_capacity(BLASTER_BOLT_POOL_SIZE);
    if res.model(BLASTER_BOLT_MODEL).is_none() {
        return pool;
    }
    for i in 0..BLASTER_BOLT_POOL_SIZE {
        let placed = Placed {
            object: None,
            kind: ObjectKind::Item,
            model: BLASTER_BOLT_MODEL.to_string(),
            position: [0.0, 0.0, -50.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: format!("rk_blaster_bolt_{i}"),
            weapons: Vec::new(),
            client: None,
        };
        if let Some(inst) = scene.add(res, placed, None) {
            if let Some(slot) = scene.instances.get_mut(inst) {
                slot.hidden = true;
            }
            pool.push(inst);
        }
    }
    pool
}

/// Spawns all 4 distinct V4 Combat Arena opponents cleanly on the walkmesh:
/// 1. `SITH MARAUDER` (900 HP / 160 Guard, black Sith robe + crimson saber) — Active in all 3 modes
/// 2. `ECHANI MASTER` (780 HP / 135 Guard, silver Echani Light Armor + white hair, unarmed) — Active in all 3 modes
/// 3. `MAKASHI DUELIST` (840 HP / 150 Guard, Visas crimson-black noble Sith robes + violet saber) — Gauntlet 4v1
/// 4. `MANDALORIAN GUNSLINGER` (720 HP / 115 Guard, Mandalore Beskar armor + blaster rifle) — Gauntlet 4v1
fn spawn_sparring_enemies(
    res: &mut Resources,
    scene: &mut Scene,
    play: &Play,
    walkmesh: &TslWalkmeshClamp,
) -> Vec<SparringEnemy> {
    let mut out = Vec::new();
    let origin = play.player.pos;
    let forward_yaw = play.player.facing;

    enum WeaponSpec {
        None,
        Saber(&'static [&'static str]),
        Blaster(&'static [&'static str]),
    }

    struct Spec {
        name: &'static str,
        archetype: EnemyArchetype,
        angle_offset: f32,
        dist: f32,
        body_variants: &'static [(&'static str, Option<&'static str>)],
        head_models: &'static [&'static str],
        weapon: WeaponSpec,
        max_hp: i32,
        max_guard: f32,
        idle_clip: &'static str,
        flinch_clip: &'static str,
        attack_clip: &'static str,
    }

    let specs = [
        Spec {
            name: "SITH MARAUDER",
            archetype: EnemyArchetype::SithMarauder,
            angle_offset: -0.62,
            dist: 5.5,
            body_variants: &[
                ("pmbjm", None),
                ("pmbhm", Some("pmbh02")),
                ("pmbim", Some("pmbi02")),
            ],
            head_models: &["pmhc01", "pmha01"],
            weapon: WeaponSpec::Saber(&[SITH_SABER_MODEL, PLAYTEST_SABER_MODEL]),
            max_hp: 900,
            max_guard: 160.0,
            idle_clip: "g2r1",
            flinch_clip: "g8d1",
            attack_clip: "g2a1",
        },
        Spec {
            name: "ECHANI MASTER",
            archetype: EnemyArchetype::EchaniMaster,
            angle_offset: 0.34,
            dist: 4.6,
            // Authentic KOTOR II Echani Light Armor (`a_light_07` -> `pfbcm` / `pfbc03`, sleek pale/silver
            // martial-arts combat suit) + Handmaiden silver-white hair (`p_handmaidenh`) so every combatant
            // separates cleanly at 15 m!
            body_variants: &[
                ("pfbcm", Some("pfbc03")),
                ("pfbdm", Some("pfbd02")),
                ("pfbnm", Some("pfbn01")),
                ("p_handmaidenba", None),
            ],
            head_models: &["p_handmaidenh", "pfhc01", "pfha01", "pmhc02"],
            weapon: WeaponSpec::None,
            max_hp: 780,
            max_guard: 135.0,
            idle_clip: "g8r1",
            flinch_clip: "g8d1",
            attack_clip: "g8a1",
        },
        Spec {
            name: "MAKASHI DUELIST",
            archetype: EnemyArchetype::MakashiDuelist,
            angle_offset: -0.18,
            dist: 6.4,
            // Crimson-and-black hooded Miraluka aristocratic Sith duelist (`p_visasbb` + `p_visash`)
            // wielding a violet lightsaber (`w_lghtsbr_005`) — clean fallbacks to `n_darkjhim` / `pmbkm`!
            body_variants: &[
                ("p_visasbb", None),
                ("n_darkjhim", None),
                ("pmbkm", None),
                ("pfbjm", None),
            ],
            head_models: &["p_visash", "pfhc02", "pmhc02"],
            weapon: WeaponSpec::Saber(&[VIOLET_SABER_MODEL, SITH_SABER_MODEL, PLAYTEST_SABER_MODEL]),
            max_hp: 840,
            max_guard: 150.0,
            idle_clip: "g2r2",
            flinch_clip: "g8d1",
            attack_clip: "g2a1",
        },
        Spec {
            name: "MANDALORIAN GUNSLINGER",
            archetype: EnemyArchetype::MandalorianGunslinger,
            angle_offset: 0.78,
            dist: 7.4,
            // Full iconic helmeted Beskar armor (`p_mandalorebb`, fallback `n_mandalorian`) — helmet built into body!
            body_variants: &[
                ("p_mandalorebb", None),
                ("n_mandalorian", None),
                ("n_sithcommando", None),
            ],
            head_models: &[],
            weapon: WeaponSpec::Blaster(&[MANDO_RIFLE_MODEL, MANDO_PISTOL_MODEL]),
            max_hp: 720,
            max_guard: 115.0,
            idle_clip: "g7r1",
            flinch_clip: "g7d1",
            attack_clip: "b7a1",
        },
    ];

    for spec in specs {
        let dir_ang = forward_yaw + spec.angle_offset;
        let desired = Vec3::new(dir_ang.cos() * spec.dist, dir_ang.sin() * spec.dist, 0.0);
        let clamped = walkmesh.clamp_move(origin, desired, 0.42);
        let mut pos = clamped.position;
        if (pos - origin).truncate().length() < spec.dist * 0.65 {
            let target = origin + desired;
            if let Some(z) = walkmesh.ground_height(target.x, target.y) {
                pos = Vec3::new(target.x, target.y, z);
            } else if (pos - origin).truncate().length() < 1.6 {
                let straight = Vec3::new(forward_yaw.cos() * 3.8, forward_yaw.sin() * 3.8, 0.0);
                pos = walkmesh.clamp_move(origin, straight, 0.42).position;
            }
        }
        if let Some(z) = walkmesh.ground_height(pos.x, pos.y) {
            pos.z = z;
        }
        let to_player = (origin - pos).truncate();
        let facing = to_player.y.atan2(to_player.x);
        let model_facing = facing - std::f32::consts::FRAC_PI_2;

        let Some((body_model, wanted_tex)) = spec
            .body_variants
            .iter()
            .copied()
            .find(|(m, _)| res.model(m).is_some())
        else {
            continue;
        };
        let body_tex = wanted_tex
            .filter(|t| res.texture(t).is_some())
            .map(str::to_string);

        let initial_active = spec.archetype.active_in_mode(SparringMode::Training);

        let placed = Placed {
            object: None,
            kind: ObjectKind::Creature,
            model: body_model.to_string(),
            position: pos.to_array(),
            facing: model_facing,
            head: None,
            head_texture: None,
            texture: body_tex,
            tweak_colour: None,
            animation: Some(spec.idle_clip.to_string()),
            template: format!("rk_sparring_{}", spec.name.to_ascii_lowercase().replace(' ', "_")),
            weapons: Vec::new(),
            client: None,
        };
        let Some(body_inst) = scene.add(res, placed, None) else {
            continue;
        };
        if !initial_active && let Some(slot) = scene.instances.get_mut(body_inst) {
            slot.hidden = true;
        }

        // Attach head on `headhook` (skip for full-helmeted models like `p_mandalorebb` / `n_mandalorian`).
        let mut head_instance = None;
        if !spec.head_models.is_empty()
            && let Some(head_hook) = scene.instances[body_inst].model.find("headhook")
            && let Some(head_model) = spec.head_models.iter().copied().find(|m| res.model(m).is_some())
        {
            let head_placed = Placed {
                object: None,
                kind: ObjectKind::Creature,
                model: head_model.to_string(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: head_model.to_string(),
                weapons: Vec::new(),
                client: None,
            };
            if let Some(hi) = scene.add(res, head_placed, Some((body_inst, head_hook))) {
                if !initial_active && let Some(slot) = scene.instances.get_mut(hi) {
                    slot.hidden = true;
                }
                head_instance = Some(hi);
            }
        }

        // Attach right-hand weapon (lightsaber for Sith Marauder / Makashi Duelist, blaster rifle for Mandalorian).
        let mut saber_instance = None;
        let mut armed_saber = false;
        if let Some(rhand) = scene.instances[body_inst].model.find("rhand") {
            match spec.weapon {
                WeaponSpec::None => {}
                WeaponSpec::Saber(cands) => {
                    armed_saber = true;
                    if let Some(saber_mdl) = cands.iter().copied().find(|m| res.model(m).is_some()) {
                        let saber_placed = Placed {
                            object: None,
                            kind: ObjectKind::Item,
                            model: saber_mdl.to_string(),
                            position: [0.0; 3],
                            facing: 0.0,
                            head: None,
                            head_texture: None,
                            texture: None,
                            tweak_colour: None,
                            animation: Some("powered".to_string()),
                            template: saber_mdl.to_string(),
                            weapons: Vec::new(),
                            client: None,
                        };
                        if let Some(si) = scene.add(res, saber_placed, Some((body_inst, rhand))) {
                            scene.set_animation(si, &["powered"]);
                            if !initial_active && let Some(slot) = scene.instances.get_mut(si) {
                                slot.hidden = true;
                            }
                            saber_instance = Some(si);
                        }
                    }
                }
                WeaponSpec::Blaster(cands) => {
                    if let Some(blaster_mdl) = cands.iter().copied().find(|m| res.model(m).is_some()) {
                        let blaster_placed = Placed {
                            object: None,
                            kind: ObjectKind::Item,
                            model: blaster_mdl.to_string(),
                            position: [0.0; 3],
                            facing: 0.0,
                            head: None,
                            head_texture: None,
                            texture: None,
                            tweak_colour: None,
                            animation: None,
                            template: blaster_mdl.to_string(),
                            weapons: Vec::new(),
                            client: None,
                        };
                        if let Some(bi) = scene.add(res, blaster_placed, Some((body_inst, rhand))) {
                            if !initial_active && let Some(slot) = scene.instances.get_mut(bi) {
                                slot.hidden = true;
                            }
                            saber_instance = Some(bi);
                        }
                    }
                }
            }
        }

        scene.set_animation(body_inst, &[spec.idle_clip, "g2r1", "pause1"]);

        out.push(SparringEnemy {
            name: spec.name,
            archetype: spec.archetype,
            active: initial_active,
            instance: body_inst,
            head_instance,
            saber_instance,
            armed: armed_saber,
            spawn_pos: pos,
            pos,
            facing,
            hp: spec.max_hp,
            max_hp: spec.max_hp,
            guard: spec.max_guard,
            max_guard: spec.max_guard,
            idle_clip: spec.idle_clip,
            flinch_clip: spec.flinch_clip,
            attack_clip: spec.attack_clip,
            stagger_s: 0.0,
            stun_s: 0.0,
            blocking_s: 0.0,
            guard_broken_s: 0.0,
            light_hits_taken_streak: 0,
            blocked_light_streak: 0,
            time_since_hit_s: 10.0,
            knockback_vel: Vec3::ZERO,
            knockback_s: 0.0,
            knockback_flinch_s: 0.0,
            dead_respawn_s: None,
            lightning_beam_s: 0.0,
            telegraph_vfx_active: false,
            getup_s: 0.0,
            duel_attack: None,
            duel_cooldown_s: 0.45,
            evade_cd_s: 0.0,
            evade_anim_s: 0.0,
            strafe_dir: if out.len() % 2 == 0 { 1.0 } else { -1.0 },
            strafe_timer_s: 1.6,
            attack_counter: 0,
        });
    }
    if !out.is_empty() {
        println!(
            "redeemed V4: spawned {} arena opponents ({})",
            out.len(),
            out.iter().map(|e| format!("{} [{}HP]", e.name, e.max_hp)).collect::<Vec<_>>().join(", ")
        );
    }
    out
}

impl RedeemedPlaytest {
    pub fn new(
        pack: LoadedRedeemedPack,
        res: &mut Resources,
        scene: &mut Scene,
        play: &mut Play,
        start_powered: bool,
        player_creature: Option<&tsl_world::Creature>,
    ) -> Result<Self, String> {
        let player_inst = play.instance.ok_or("--redeemed-pack with --play: player instance missing")?;
        let saber_instance = ensure_playtest_lightsaber(res, scene, player_inst);
        let controls = ControlsConfig::load_or_default(&pack.controls_path);
        let font_data = load_kotor_font(res);
        let stats = CharacterCombatStats::from_creature(player_creature);

        let (skeleton, chain) = {
            let inst = &scene.instances[player_inst];
            (inst.model.clone(), inst.chain.clone())
        };
        let chain_scales = res.model_chain_scales(&chain);
        let catalog = pack.build_catalog(&chain)?;
        let walkmesh = build_walkmesh_clamp(play);

        let initial_form = LightsaberForm::Soresu;
        let initial_wield = WeaponWield::OneHand;
        let mut controller = RedeemedAnimController::new(
            PLAYER_ACTOR_ID,
            CombatAnimMode::Redeemed,
            &skeleton,
            initial_form,
            initial_wield,
            &catalog,
        );
        controller.set_position(play.player.pos);
        controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
        controller.set_actor_radius(play.player.radius.clamp(0.25, 0.55));
        let anim_scale = chain_scales.get(1).copied().unwrap_or_else(|| {
            if skeleton.animation_scale > 0.0 { skeleton.animation_scale } else { 1.0 }
        });
        controller.set_animation_scale(anim_scale);
        controller.set_attack_rate_scale(stats.attack_rate_mult());
        controller.set_evade_distance_scale(stats.evade_distance_scale());

        let base_loco_clip = controller.combo.current_stance_clip(&catalog);
        let player_cloth = RobeClothSim::from_model(&skeleton);
        let player_ext_rig = ExtendedRigSolver::from_model(&skeleton);
        let player_hilt_ik = TwoHandHiltLockIK::from_model(&skeleton);
        let enemies = spawn_sparring_enemies(res, scene, play, &walkmesh);
        let blaster_bolt_pool = spawn_blaster_bolt_pool(res, scene);
        let locked_enemy = enemies.iter().position(|e| e.is_alive());

        let menu = ControlsMenuState::new(
            controls.clone(),
            pack.controls_path.clone(),
            pack.controller_image_path.clone(),
        );

        let mut this = Self {
            pack,
            controls,
            catalog,
            chain_scales,
            walkmesh,
            controller,
            player_cloth,
            player_ext_rig,
            player_hilt_ik,
            hilt_ik_weight: 0.0,
            shared_hitstop: HitstopCoordinator::new(CombatAnimMode::Redeemed),
            stats,
            force_cooldowns: [0.0; 5],
            pending_force_cast: None,
            cast_windup_interrupted: false,
            saber_instance,
            saber_ignited: start_powered || saber_instance.is_some(),
            saber_hidden_for_cast: false,
            saber_reignite_delay_s: 0.0,
            saber_trail_suppress_s: 0.25,
            last_form: initial_form,
            special_clip: None,
            base_loco_clip,
            currently_moving: false,
            cam_yaw_override: None,
            enemies,
            sparring_mode: SparringMode::Training,
            locked_enemy,
            last_hit_enemy: None,
            popups: Vec::new(),
            impact_bursts: Vec::new(),
            force_waves: Vec::new(),
            vfx_seed_counter: 1,
            banner: None,
            hit_counter: 0,
            hit_counter_decay_s: 0.0,
            speed_sparkle_accum_s: 0.0,
            speed_aura_active: false,
            open_lightning_beams: Vec::new(),
            push_vfx_cleanup: Vec::new(),
            whirlwind_vfx_cleanup: Vec::new(),
            sith_shock_vfx_s: 0.0,
            pending_evade_vfx: false,
            evade_mid_vfx_s: None,
            evade_world_dir: None,
            active_vault: None,
            force_jump_cd: 0.0,
            flank_advantage_s: 0.0,
            last_raw_input: Vec2::ZERO,
            held_wasd: [false; 4],
            blaster_bolt_pool,
            active_bolts: Vec::new(),
            hud_visible: true,
            wheel: RadialWheelState::default(),
            lb_held: false,
            lb_hold_s: 0.0,
            rb_held: false,
            rb_hold_s: 0.0,
            rb_power_used: false,
            v_wheel_held: false,
            pad_prev: PadFrame::default(),
            pad_live: None,
            pad_name: String::new(),
            pad_ids: None,
            pad_connected: false,
            lt_hold_s: 0.0,
            lt_combo_used: false,
            guard_active: false,
            guard_pad_held: false,
            guard_key_held: false,
            guard_drive_held: false,
            guard_press_age_s: 0.0,
            guard_clip_playing: false,
            perfect_evade_slowmo_s: 0.0,
            guaranteed_counter_crit_s: 0.0,
            hud_clock_s: 0.0,
            pending_rumble: None,
            rumble_remaining_s: 0.0,
            rmb_press: None,
            mouse_pos: (640.0, 360.0),
            window_size: (1280, 720),
            saber_trail_snapshot: Vec::new(),
            active_sweep: ActiveSweepState::default(),
            target_shake: None,
            last_title: String::new(),
            last_clip_logged: String::new(),
            last_phase_logged: MovePhase::Stance,
            last_invuln_logged: false,
            last_root_delta: Vec3::ZERO,
            menu,
            ui_gpu: None,
            font_data,
        };
        configure_combat_camera(scene, play);
        this.sync_saber_visual(scene, player_inst);
        this.sync_player_audio_profile(scene, player_inst);
        this.controls.audio.push_to_engine();
        this.apply_current_pose_immediate(scene, play);
        Ok(this)
    }

    pub fn print_banner(&self) {
        let pack_count = self.pack.manifest.clip_packs.len();
        let clip_count = self.catalog.len();
        println!(
            "redeemed V2: mounted {} ({pack_count} clip-pack, {clip_count} clips, walkmesh {} faces, {} arena enemies)",
            self.pack.manifest_path.display(),
            self.walkmesh.walkable_face_count(),
            self.enemies.len(),
        );
        println!(
            "redeemed V2: DEX {} -> dodge {:.2}m | Force Powers: [RB+X/F2] Push  [RB+Y/F3] Lightning  [RB+A/F4] Speed  [RB+B/F5] Valor  [RB+LT/F6] Heal",
            self.stats.effective_dex(),
            self.stats.dodge_distance_m()
        );
        println!(
            "redeemed V2: [Hold LB / V] 0.22x Style Wheel  [R3 / T / MMB] Target Lock  [D-Up / G] Training/Active Duel  [Start / Tab / F1] 4-Tab Overlay  [H] HUD"
        );
    }

    fn show_banner(&mut self, msg: impl Into<String>, duration_s: f32) {
        self.banner = Some((msg.into(), duration_s, duration_s));
    }

    fn current_wheel_style(&self) -> WheelStyle {
        if matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            WheelStyle::Unarmed
        } else {
            WheelStyle::Form(self.controller.combo.active_form())
        }
    }

    fn apply_wheel_style(&mut self, style: WheelStyle, scene: &mut Scene, play: Option<&mut Play>) {
        match style {
            WheelStyle::Form(form) => self.select_form(form, scene, play),
            WheelStyle::Unarmed => self.toggle_unarmed(scene, play),
        }
    }

    fn apply_player_post_pose_ik(
        &mut self,
        skeleton: &Model,
        pose: &mut tsl_render::anim::Pose,
        dt: f32,
    ) {
        let clip_for_ik: &str = if self.guard_clip_playing {
            "rk_ls_guard"
        } else if self.currently_moving && !self.is_in_combat_action() {
            &self.base_loco_clip
        } else {
            self.active_clip_name()
        };
        let target_w = two_hand_hilt_lock_target_weight(
            self.controller.combo.active_form(),
            self.controller.combo.wield(),
            clip_for_ik,
            self.guard_active && self.guard_clip_playing,
            self.saber_ignited && !self.saber_hidden_for_cast,
        );
        if !dt.is_finite() || dt <= 1e-6 {
            self.hilt_ik_weight = target_w;
        } else {
            let max_step = (dt * 12.5).clamp(0.0, 1.0);
            let diff = target_w - self.hilt_ik_weight;
            self.hilt_ik_weight = if diff.abs() <= max_step {
                target_w
            } else {
                (self.hilt_ik_weight + diff.signum() * max_step).clamp(0.0, 1.0)
            };
        }
        if self.hilt_ik_weight > 1e-4
            && let Some(ik) = self.player_hilt_ik.as_mut()
        {
            ik.solve_left_hand_local(skeleton, &mut pose.local, &pose.scale, self.hilt_ik_weight);
        }
        self.player_ext_rig.solve_local(&mut pose.local);
    }

    fn step_player_cloth(
        &mut self,
        skeleton: &Model,
        pose: &mut tsl_render::anim::Pose,
        play: &Play,
        dt: f32,
        freeze: bool,
    ) {
        let model_yaw = play.player.facing - std::f32::consts::FRAC_PI_2;
        let ground_z = self
            .walkmesh
            .ground_height(play.player.pos.x, play.player.pos.y)
            .unwrap_or(play.player.pos.z);
        self.player_cloth.step_local(
            skeleton,
            &mut pose.local,
            &pose.scale,
            play.player.pos,
            model_yaw,
            ground_z,
            dt,
            freeze,
        );
    }

    fn apply_current_pose_immediate(&mut self, scene: &mut Scene, play: &mut Play) {
        let Some(player_inst) = play.instance else { return };
        let (skeleton, chain) = {
            let inst = &scene.instances[player_inst];
            (inst.model.clone(), inst.chain.clone())
        };
        let out = self.controller.tick_with_shared_hitstop(
            &skeleton,
            &chain,
            Some(&self.chain_scales),
            &self.catalog,
            &self.walkmesh,
            &self.shared_hitstop,
            0.0,
        );
        if let Some(mut pose) = out.pose {
            self.apply_player_post_pose_ik(&skeleton, &mut pose, 0.0);
            self.step_player_cloth(&skeleton, &mut pose, play, 0.0, false);
            play.pose_override = true;
            play.shake_offset = out.render_shake_offset;
            if let Some(inst) = scene.instances.get_mut(player_inst) {
                inst.pose = Some(pose);
                inst.animations.clear();
                inst.overlay = None;
                inst.then = None;
                inst.weight = 1.0;
            }
            let t = scene.time;
            scene.update(t);
            if let Some(saber) = self.saber_instance {
                clear_saber_trails(scene, saber);
            }
        }
    }

    fn sync_saber_visual(&self, scene: &mut Scene, player_inst: usize) {
        let Some(saber) = self.saber_instance else { return };
        let wield = self.controller.combo.wield();
        let armed = !matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
        let blade_on = effective_saber_blade_on(wield, self.saber_ignited, self.saber_hidden_for_cast);
        let was_off_or_hidden = scene.instances.get(saber).is_some_and(|inst| {
            inst.hidden || !inst.animations.first().is_some_and(|a| a.eq_ignore_ascii_case("powered"))
        });
        if let Some(inst) = scene.instances.get_mut(saber) {
            inst.hidden = !armed || self.saber_hidden_for_cast;
        }
        if blade_on {
            if was_off_or_hidden {
                snap_saber_powered_clean(scene, saber);
            } else {
                scene.set_animation(saber, &["powered"]);
            }
        } else if self.saber_hidden_for_cast {
            snap_saber_retracted(scene, saber);
        } else {
            snap_saber_retracted(scene, saber);
        }
        if let Some(c) = scene.instances.get_mut(player_inst).and_then(|i| i.client.as_mut()) {
            c.power(blade_on);
        }
    }

    fn restore_saber_after_cast(&mut self, scene: &mut Scene, player_inst: Option<usize>) {
        self.saber_reignite_delay_s = 0.0;
        if !self.saber_hidden_for_cast {
            return;
        }
        // Always terminate Force Lightning / Storm beams cleanly before re-igniting the lightsaber!
        self.stop_active_lightning_beams(scene, player_inst);
        self.saber_hidden_for_cast = false;
        self.saber_trail_suppress_s = self.saber_trail_suppress_s.max(0.25);
        self.saber_trail_snapshot.clear();
        if let Some(p_inst) = player_inst {
            self.sync_saber_visual(scene, p_inst);
        } else if let Some(saber) = self.saber_instance {
            let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
            if let Some(inst) = scene.instances.get_mut(saber) {
                inst.hidden = !armed;
            }
            if armed && self.saber_ignited {
                snap_saber_powered_clean(scene, saber);
            } else {
                snap_saber_retracted(scene, saber);
            }
        }
        if let Some(saber) = self.saber_instance {
            clear_saber_trails(scene, saber);
        }
    }

    fn should_emit_player_saber_trail(&self) -> bool {
        let blade_on = effective_saber_blade_on(
            self.controller.combo.wield(),
            self.saber_ignited,
            self.saber_hidden_for_cast,
        );
        should_emit_saber_trail(
            blade_on,
            self.wheel.open,
            self.guard_clip_playing,
            self.controller.combo.is_evading(),
            self.controller.combo.phase(),
            self.special_clip.as_ref().map(|s| s.clip.as_str()),
            self.saber_trail_suppress_s,
        )
    }

    fn current_living_min_sep(&self) -> f32 {
        if matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            SPARRING_MIN_SEP_UNARMED_M
        } else {
            SPARRING_MIN_SEP_M
        }
    }

    fn enemy_separation_circles(&self) -> Vec<(Vec3, bool)> {
        let raw: Vec<(Vec3, f32, bool)> = self
            .enemies
            .iter()
            .filter(|e| e.active)
            .map(|e| (e.pos, e.facing, e.is_alive()))
            .collect();
        build_enemy_separation_circles(&raw)
    }

    fn is_currently_vault_airborne(&self) -> bool {
        self.active_vault.is_some_and(|v| is_vault_airborne(v.elapsed_s, v.duration_s))
    }

    fn clear_active_bolts(&mut self, scene: &mut Scene) {
        for bolt in self.active_bolts.drain(..) {
            if let Some(vi) = bolt.visual_inst
                && let Some(inst) = scene.instances.get_mut(vi)
            {
                inst.hidden = true;
            }
        }
    }

    fn set_enemy_visibility(scene: &mut Scene, enemy: &SparringEnemy, visible: bool) {
        let hidden = !visible;
        if let Some(inst) = scene.instances.get_mut(enemy.instance) {
            inst.hidden = hidden;
        }
        if let Some(hi) = enemy.head_instance
            && let Some(inst) = scene.instances.get_mut(hi)
        {
            inst.hidden = hidden;
        }
        if let Some(si) = enemy.saber_instance
            && let Some(inst) = scene.instances.get_mut(si)
        {
            inst.hidden = hidden;
        }
    }

    fn clear_guard_for_action(&mut self) {
        self.guard_drive_held = false;
        self.guard_active = false;
        self.guard_press_age_s = 0.0;
        self.stop_guard_clip();
    }

    fn stop_active_lightning_beams(&mut self, scene: &mut Scene, player_inst: Option<usize>) {
        if let Some(p_inst) = player_inst {
            delete_all_vfx(scene, On::Instance(p_inst), 1021);
        }
        for e in &mut self.enemies {
            if e.lightning_beam_s > 0.0 {
                e.lightning_beam_s = 0.0;
                delete_all_vfx(scene, On::Instance(e.instance), 2066);
                delete_all_vfx(scene, On::Instance(e.instance), 2061);
                delete_all_vfx(scene, On::Instance(e.instance), 2038);
                delete_all_vfx(scene, On::Instance(e.instance), 1021);
            }
        }
        for (pt, _) in self.open_lightning_beams.drain(..) {
            delete_all_vfx(scene, On::Point(pt), 2066);
            delete_all_vfx(scene, On::Point(pt), 2061);
            delete_all_vfx(scene, On::Point(pt), 2038);
        }
    }

    fn stop_active_push_vfx(&mut self, scene: &mut Scene) {
        for (on, _) in self.push_vfx_cleanup.drain(..) {
            delete_all_vfx(scene, on, 1012);
            delete_all_vfx(scene, on, 1017);
            delete_all_vfx(scene, on, 2067);
        }
    }

    fn stop_active_whirlwind_vfx(&mut self, scene: &mut Scene) {
        for (on, _) in self.whirlwind_vfx_cleanup.drain(..) {
            delete_all_vfx(scene, on, 1018);
        }
    }

    fn stop_guard_clip(&mut self) {
        if self.guard_clip_playing {
            self.guard_clip_playing = false;
            self.controller.pose_graph.stop(LayerSlot::FullAction, 0.12);
        }
    }

    /// Selects an authentic KOTOR II Force Form (`None`, `Channel`, `Affinity`, `Potency`, `Mastery`).
    pub fn set_force_form(&mut self, form: ForceForm, play: Option<&Play>) {
        self.stats.force_form = form;
        self.show_banner(form.banner_text(), 1.8);
        if let Some(p) = play {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                sound: "gui_actuse".to_string(),
                at: p.player.pos.to_array(),
                group: 12,
                pitch: 0.12,
            });
        }
        println!("redeemed: force form -> {} ({})", form.display_name(), form.detail_line());
    }

    pub fn cycle_force_form(&mut self, delta: i32, play: Option<&Play>) {
        let next = self.stats.force_form.step(delta);
        self.set_force_form(next, play);
    }

    /// Spends 1 Force Mastery Upgrade Point to bump `power` up one tier (up to Tier 3: Force Storm / Force Wave!).
    pub fn upgrade_force_power(&mut self, power: ForcePower, play: Option<&Play>) -> bool {
        let Some(new_tier) = self.stats.upgrade_power(power) else {
            let cur = self.stats.force_tiers.tier_of(power);
            if cur >= 3 {
                self.show_banner(format!("{} ALREADY MAX TIER III", power.tier_name(3)), 1.3);
            } else {
                self.show_banner("NO MASTERY POINTS (DEFEAT DUEL FOES FOR +1)", 1.5);
            }
            return false;
        };
        let name = power.tier_name(new_tier);
        let tier_roman = match new_tier {
            1 => "I",
            2 => "II",
            _ => "III",
        };
        let msg = format!("UPGRADED -> {} (TIER {})!", name, tier_roman);
        self.menu.status_flash = Some(msg.clone());
        self.show_banner(msg, 1.9);
        if let Some(p) = play {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                sound: "gui_actuse".to_string(),
                at: p.player.pos.to_array(),
                group: 12,
                pitch: 0.22,
            });
        }
        println!(
            "redeemed: upgraded {:?} -> {} (tier {}, {} points left)",
            power, name, new_tier, self.stats.upgrade_points
        );
        true
    }

    fn sync_player_audio_profile(&self, scene: &mut Scene, player_inst: usize) {
        let Some(id) = scene.instances.get(player_inst).and_then(|i| i.placed.object).map(|o| o.0) else {
            return;
        };
        let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
            && self.saber_ignited;
        let entry = scene.creature_audio.entry(id).or_default();
        entry.right = if armed { Some(BASE_ITEM_LIGHTSABER) } else { None };
    }

    fn sync_rpg_multipliers(&mut self, play: &mut Play) {
        play.speed_multiplier = self.stats.move_speed_mult();
        self.controller.set_attack_rate_scale(self.stats.attack_rate_mult());
        self.controller.set_evade_distance_scale(self.stats.evade_distance_scale());
    }

    pub fn current_stance_label(&self) -> &'static str {
        let form = self.controller.combo.active_form();
        match self.controller.combo.wield() {
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle => form_unarmed_display_name(form),
            _ => form_display_name(form),
        }
    }

    pub fn active_clip_name(&self) -> &str {
        if let Some(sp) = &self.special_clip {
            &sp.clip
        } else {
            self.controller.combo.active_clip()
        }
    }

    fn is_in_combat_action(&self) -> bool {
        self.special_clip.is_some() || self.controller.combo.phase() != MovePhase::Stance
    }

    /// Resolves the best locomotion clip (`runss`/`run` or `walkss`/`walk`) available in `catalog`.
    fn resolve_locomotion_clip(&self, walking: bool) -> &'static str {
        let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
            && self.saber_ignited;
        let candidates: &[&str] = match (walking, armed) {
            (true, true) => &["walkss", "walk", "cwalk"],
            (true, false) => &["walk", "cwalk"],
            (false, true) => &["rk_run_saber", "runss", "run", "crun"],
            (false, false) => &["run", "crun"],
        };
        for &c in candidates {
            if self.catalog.get(c).is_some() {
                return c;
            }
        }
        if walking { "walk" } else { "run" }
    }

    /// Switches to lightsaber form `1..=7` cleanly whether standing, moving, or recovering.
    /// Preserves current Unarmed vs Armed wield so switching Forms I–VII while unarmed
    /// seamlessly switches martial arts movesets (`RT` / `D-Down` / `U` toggles Saber <-> Unarmed).
    pub fn select_form(&mut self, form: LightsaberForm, scene: &mut Scene, play: Option<&mut Play>) {
        let wield = if matches!(
            self.controller.combo.wield(),
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle
        ) {
            WeaponWield::UnarmedStyle
        } else {
            WeaponWield::OneHand
        };
        self.select_form_with_wield(form, wield, scene, play);
    }

    /// Switches Form I–VII while keeping the caller's chosen armed/unarmed wield cleanly.
    fn select_form_with_wield(
        &mut self,
        form: LightsaberForm,
        wield: WeaponWield,
        scene: &mut Scene,
        play: Option<&mut Play>,
    ) {
        self.special_clip = None;
        self.pending_force_cast = None;
        self.clear_guard_for_action();
        self.saber_hidden_for_cast = false;
        self.saber_reignite_delay_s = 0.0;
        self.saber_trail_suppress_s = self.saber_trail_suppress_s.max(0.25);
        self.saber_trail_snapshot.clear();
        let p_inst = play.as_deref().and_then(|p| p.instance);
        self.stop_active_lightning_beams(scene, p_inst);
        self.last_form = form;
        let armed = !matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
        self.saber_ignited = armed;
        self.controller.combo.set_wield(wield, &self.catalog);
        let keep_loco = self.currently_moving;
        let is_startup_frame0 = self.hud_clock_s <= 0.0;
        let _ = self.controller.force_form_switch(form, &self.catalog, keep_loco);
        let stance = self.controller.combo.current_stance_clip(&self.catalog);
        if !keep_loco {
            let xfade = if is_startup_frame0 { 0.0 } else { 0.16 };
            self.controller.pose_graph.play(LayerSlot::BaseLocomotion, &stance, xfade, true);
            self.base_loco_clip = stance.clone();
        }
        if let Some(p) = play {
            if let Some(player_inst) = p.instance {
                self.sync_saber_visual(scene, player_inst);
                self.sync_player_audio_profile(scene, player_inst);
            }
            if is_startup_frame0 {
                self.apply_current_pose_immediate(scene, p);
            }
            let at = p.player.pos.to_array();
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                sound: "gui_actuse".to_string(),
                at,
                group: 12,
                pitch: if armed { 0.0 } else { -0.08 },
            });
        }
        if let Some(saber) = self.saber_instance {
            clear_saber_trails(scene, saber);
        }
        let lbl = if armed { form_display_name(form) } else { form_unarmed_display_name(form) };
        self.show_banner(lbl, 1.6);
        println!("redeemed: stance -> {lbl} ({stance})");
    }

    pub fn cycle_form(&mut self, delta: i32, scene: &mut Scene, play: Option<&mut Play>) {
        let idx = LightsaberForm::ALL
            .iter()
            .position(|&f| f == self.last_form)
            .unwrap_or(2) as i32;
        let next = (idx + delta).rem_euclid(LightsaberForm::ALL.len() as i32) as usize;
        // Preserve armed/unarmed discipline so LB/RB taps cycle all 7 unarmed martial arts forms too!
        let cur_wield = self.controller.combo.wield();
        self.select_form_with_wield(LightsaberForm::ALL[next], cur_wield, scene, play);
    }

    pub fn select_unarmed(&mut self, scene: &mut Scene, play: Option<&mut Play>) {
        // Preserves the active Form I-VII so every form has its own martial arts moveset!
        self.select_form_with_wield(self.last_form, WeaponWield::UnarmedStyle, scene, play);
    }

    pub fn toggle_unarmed(&mut self, scene: &mut Scene, play: Option<&mut Play>) {
        if matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            self.select_form_with_wield(self.last_form, WeaponWield::OneHand, scene, play);
        } else {
            self.select_form_with_wield(self.last_form, WeaponWield::UnarmedStyle, scene, play);
        }
    }

    pub fn toggle_ignite_sheathe(&mut self, scene: &mut Scene, play: Option<&mut Play>) {
        // RT toggles Unarmed <-> Saber while preserving active Form I-VII!
        self.toggle_unarmed(scene, play);
    }

    /// Toggles or cycles target lock-on among living sparring opponents (`R3` / `T` / Middle-Click).
    pub fn cycle_target_lock(&mut self, play: Option<&Play>) {
        let alive: Vec<usize> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_alive())
            .map(|(i, _)| i)
            .collect();
        if alive.is_empty() {
            self.locked_enemy = None;
            return;
        }
        let next = match self.locked_enemy {
            Some(cur) => {
                if let Some(pos) = alive.iter().position(|&i| i == cur) {
                    if alive.len() == 1 {
                        None
                    } else {
                        Some(alive[(pos + 1) % alive.len()])
                    }
                } else {
                    Some(alive[0])
                }
            }
            None => {
                let origin = play.map_or(self.controller.position(), |p| p.player.pos);
                alive
                    .into_iter()
                    .min_by(|&a, &b| {
                        self.enemies[a]
                            .pos
                            .distance_squared(origin)
                            .total_cmp(&self.enemies[b].pos.distance_squared(origin))
                    })
            }
        };
        self.locked_enemy = next;
        if let Some(idx) = next {
            self.show_banner(format!("TARGET LOCK // {}", self.enemies[idx].name), 1.3);
            println!("redeemed: target lock -> {}", self.enemies[idx].name);
        } else {
            self.show_banner("TARGET LOCK CLEARED", 1.0);
        }
    }

    /// Locks onto a specific sparring enemy by index (`"0"`, `"1"`) or name substring (`"echani"`, `"sith"`),
    /// or clears lock (`"none"` / `"off"` / `"clear"`). Used by `--drive lock=<name|idx>`.
    fn lock_enemy_by_spec(&mut self, spec: &str) -> bool {
        let q = spec.trim().to_ascii_lowercase();
        if q.is_empty() {
            return false;
        }
        if matches!(q.as_str(), "none" | "off" | "clear") {
            self.locked_enemy = None;
            self.show_banner("TARGET LOCK CLEARED", 1.0);
            return true;
        }
        let chosen = resolve_enemy_lock_spec(
            &self.enemies.iter().map(|e| (e.name, e.is_alive())).collect::<Vec<_>>(),
            &q,
        );
        if let Some(idx) = chosen {
            self.locked_enemy = Some(idx);
            self.show_banner(format!("TARGET LOCK // {}", self.enemies[idx].name), 1.3);
            println!("redeemed: target lock -> {} (spec={q})", self.enemies[idx].name);
            true
        } else {
            false
        }
    }

    pub fn set_sparring_mode(&mut self, mode: SparringMode, scene: &mut Scene, play: Option<&Play>) {
        self.sparring_mode = mode;
        self.clear_active_bolts(scene);
        let (p_pos, p_facing) = play.map_or((self.controller.position(), 0.0), |p| (p.player.pos, p.player.facing));
        for e in &mut self.enemies {
            let should_be_active = e.archetype.active_in_mode(mode);
            let activating = should_be_active && !e.active;
            e.active = should_be_active;
            e.duel_attack = None;
            e.blocking_s = 0.0;
            e.light_hits_taken_streak = 0;
            e.blocked_light_streak = 0;
            e.duel_cooldown_s = if e.archetype.is_ranged() { 0.55 } else { 0.38 };
            clear_enemy_telegraph_vfx(scene, e);
            Self::set_enemy_visibility(scene, e, should_be_active);
            if activating {
                e.dead_respawn_s = None;
                e.hp = e.max_hp;
                e.guard = e.max_guard;
                e.stagger_s = 0.0;
                e.stun_s = 0.0;
                e.guard_broken_s = 0.0;
                e.knockback_s = 0.0;
                e.knockback_flinch_s = 0.0;
                e.pos = compute_safe_respawn_pos(
                    e.spawn_pos,
                    p_pos,
                    p_facing,
                    &self.walkmesh,
                    |x, y| self.walkmesh.ground_height(x, y),
                );
                let to_p = (p_pos - e.pos).truncate();
                e.facing = to_p.y.atan2(to_p.x);
                scene.set_transform(e.instance, e.pos, e.facing - std::f32::consts::FRAC_PI_2);
                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.14);
                if let Some(si) = e.saber_instance && e.armed {
                    snap_saber_powered_clean(scene, si);
                }
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1015,
                    once: true,
                    on: On::Instance(e.instance),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            }
        }
        // Keep target lock pointed at an active living enemy!
        if self.locked_enemy.is_some_and(|i| !self.enemies.get(i).is_some_and(|e| e.is_alive())) {
            self.locked_enemy = self.enemies.iter().position(|e| e.is_alive());
        }
        let active_count = self.enemies.iter().filter(|e| e.active).count();
        self.show_banner(format!("SPARRING ARENA // {}", mode.label()), 1.6);
        println!("redeemed V4: sparring mode -> {} ({active_count} active foes)", mode.label());
    }

    pub fn toggle_sparring_mode(&mut self, scene: &mut Scene, play: Option<&Play>) {
        let next = self.sparring_mode.next();
        self.set_sparring_mode(next, scene, play);
    }

    /// Soft target magnetism: when initiating an attack near a locked or nearby (`<= 3.8 m`) enemy,
    /// smoothly turns toward the target and gently closes gap distance (`+0.35 m` max, clamped on walkmesh).
    fn apply_target_magnetism(&mut self, play: Option<&mut Play>) {
        let Some(p) = play else { return };
        let origin = p.player.pos;
        let candidate = self
            .locked_enemy
            .and_then(|i| self.enemies.get(i).filter(|e| e.is_alive()))
            .filter(|e| e.pos.distance(origin) <= 4.2)
            .map(|e| e.pos)
            .or_else(|| {
                self.enemies
                    .iter()
                    .filter(|e| e.is_alive())
                    .map(|e| (e.pos.distance(origin), e.pos))
                    .filter(|(d, _)| *d <= 3.8)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, pos)| pos)
            });

        let Some(target_pos) = candidate else { return };
        let delta = (target_pos - origin).truncate();
        let dist = delta.length();
        if dist < 0.10 {
            return;
        }
        let dir = delta / dist;
        p.player.facing = dir.y.atan2(dir.x);
        self.controller.set_facing_yaw(p.player.facing - std::f32::consts::FRAC_PI_2);

        // Gently close gap distance into authentic physical blade/limb contact distance
        // (`1.32 m` lightsaber, `0.72..0.92 m` unarmed) using room-seam-crossing walkmesh clamp
        // so Dantooine courtyard room boundaries NEVER stall a combat lunge!
        let is_unarmed = matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
        let ideal_spacing = ideal_melee_spacing_for_clip(self.active_clip_name(), is_unarmed);
        let max_step_in = if is_unarmed { 1.15 } else { 0.95 };
        let living_sep = self.current_living_min_sep();
        let mut next = if dist > ideal_spacing {
            let step = (dist - ideal_spacing).min(max_step_in);
            clamp_move_crossing_room_seams(
                origin,
                Vec3::new(dir.x * step, dir.y * step, 0.0),
                0.35,
                &self.walkmesh,
                &|x, y| self.walkmesh.ground_height(x, y),
            )
        } else {
            origin
        };
        if !self.enemies.is_empty() {
            let circles = self.enemy_separation_circles();
            next = clamp_player_against_enemies(
                next,
                origin,
                &circles,
                living_sep,
                CORPSE_MIN_SEP_M,
                &self.walkmesh,
                |x, y| self.walkmesh.ground_height(x, y),
            );
        }
        if (next - origin).length_squared() > 1e-8 {
            p.player.pos = next;
            self.controller.set_position(next);
        }
    }

    /// Triggers Light Attack (`CombatInput::LightAttack`).
    pub fn trigger_light(&mut self, play: Option<&mut Play>) {
        if self.special_clip.is_some() {
            return;
        }
        self.saber_reignite_delay_s = 0.0;
        self.clear_guard_for_action();
        self.stats.out_of_combat_s = 0.0;
        self.apply_target_magnetism(play);
        let tr = self.controller.push_input(CombatInput::LightAttack, &self.catalog);
        self.log_transition(&tr);
    }

    /// Triggers Heavy Attack (`CombatInput::HeavyAttack`).
    /// When Unarmed against a kneeling Guard-Broken enemy, automatically routes `rk_ua_low_punish`
    /// (fallback `rk_low_sweep`) so the strike slams cleanly into the kneeling target!
    pub fn trigger_heavy(&mut self, mut play: Option<&mut Play>) {
        if self.special_clip.is_some() {
            return;
        }
        self.saber_reignite_delay_s = 0.0;
        self.clear_guard_for_action();
        self.stats.out_of_combat_s = 0.0;
        self.apply_target_magnetism(play.as_deref_mut());
        let origin = play.as_deref().map_or(self.controller.position(), |p| p.player.pos);
        let kneeling_target = self
            .locked_enemy
            .and_then(|i| self.enemies.get(i).filter(|e| e.is_alive()))
            .filter(|e| e.pos.distance(origin) <= 3.8)
            .or_else(|| {
                self.enemies
                    .iter()
                    .filter(|e| e.is_alive() && e.pos.distance(origin) <= 3.6)
                    .min_by(|a, b| a.pos.distance_squared(origin).total_cmp(&b.pos.distance_squared(origin)))
            })
            .is_some_and(|e| e.guard_broken_s > 0.0);
        self.controller.combo.set_target_kneeling(kneeling_target);
        let tr = self.controller.push_input(CombatInput::HeavyAttack, &self.catalog);
        self.controller.combo.set_target_kneeling(false);
        self.log_transition(&tr);
    }

    /// Triggers Low Sweep (`rk_low_sweep`) when unarmed, or Spin Finisher (`rk_ls_hvy_spin` / `rk_juyo_spin`) when armed.
    pub fn trigger_sweep_finisher(&mut self, play: Option<&mut Play>) {
        self.saber_reignite_delay_s = 0.0;
        self.clear_guard_for_action();
        self.stats.out_of_combat_s = 0.0;
        self.apply_target_magnetism(play);
        let (clip, disp) = match self.controller.combo.wield() {
            WeaponWield::Unarmed | WeaponWield::UnarmedStyle => ("rk_low_sweep", "Silat Dragon Sweep"),
            _ => {
                if self.catalog.get("rk_ls_hvy_spin").is_some() {
                    ("rk_ls_hvy_spin", "Maul Whirlwind")
                } else {
                    ("rk_juyo_spin", "Maul Whirlwind")
                }
            }
        };
        let len = self.catalog.get(clip).map_or(1.2, |m| m.length_s);
        let strip_root_xy = self
            .catalog
            .get(clip)
            .is_some_and(|m| !matches!(m.root_motion, tsl_anim::RootMotionSpec::None));
        self.controller.combo.reset_to_stance(&self.catalog);
        let pb = ClipPlayback::new(clip, false)
            .with_rate(self.stats.attack_rate_mult() * form_base_tempo(self.controller.combo.active_form()))
            .with_strip_root_xy(strip_root_xy);
        self.controller.pose_graph.play_with_options(LayerSlot::FullAction, pb, 0.08, None, None);
        self.special_clip = Some(SpecialClipState {
            clip: clip.to_string(),
            display_name: disp.to_string(),
            cursor: HitCursor::new(clip, len, false),
            is_heavy: true,
        });
        println!("redeemed: finisher -> {clip} ({:.2}s)", len);
    }

    /// Checks whether the player can trigger a Force-Jump Aerial Enemy-Vault right now,
    /// returning `Some((target_idx, unit_dir_to_enemy))` when `force_jump_unlocked`, cooldown ready,
    /// and a locked living enemy stands within `1.2..=5.8 m`.
    fn force_jump_vault_candidate(&self, player_pos: Vec3) -> Option<(usize, Vec2)> {
        if !self.stats.force_jump_unlocked || self.force_jump_cd > 0.0 {
            return None;
        }
        let idx = self.locked_enemy?;
        let enemy = self.enemies.get(idx).filter(|e| e.is_alive())?;
        let delta = (enemy.pos - player_pos).truncate();
        let dist = delta.length();
        if (FORCE_JUMP_MIN_DIST_M..=FORCE_JUMP_MAX_DIST_M).contains(&dist) {
            Some((idx, delta / dist))
        } else {
            None
        }
    }

    /// Triggers true 360° camera-relative aimed evade (`Left`/`Right`/`Back`/`Forward`/Diagonal)
    /// OR **Force-Jump Aerial Enemy-Vault** when pushing Forward over a locked enemy (`1.2..5.8 m`)!
    pub fn trigger_aimed_evade(&mut self, stick_xy: Vec2, play: Option<&mut Play>) {
        let Some(p) = play else {
            self.trigger_evade_input(CombatInput::EvadeBack);
            return;
        };
        let cam_look_yaw = p.follow.look_yaw;
        let player_facing = p.player.facing;
        let eligible = self.force_jump_vault_candidate(p.player.pos);
        let res = resolve_360_evade_direction(stick_xy, cam_look_yaw, player_facing, eligible);
        if res.is_vault && let Some(target_idx) = res.vault_target {
            self.trigger_force_jump_vault(target_idx, p);
        } else {
            self.trigger_evade_input_along(res.input, Some(res.world_dir));
        }
    }

    /// Launches the **Force-Jump Aerial Enemy-Vault** cleanly OVER `target_idx`'s head to `1.65 m`
    /// behind their back, rotating `180°` + camera yaw on landing and granting `1.8 s` `FLANK ADVANTAGE!`.
    fn trigger_force_jump_vault(&mut self, target_idx: usize, play: &mut Play) -> bool {
        let Some(enemy) = self.enemies.get(target_idx).filter(|e| e.is_alive()) else {
            self.trigger_evade_input_along(CombatInput::EvadeForward, None);
            return false;
        };
        let start_pos = play.player.pos;
        let delta = (enemy.pos - start_pos).truncate();
        let dist = delta.length();
        if dist < 0.25 {
            self.trigger_evade_input_along(CombatInput::EvadeForward, None);
            return false;
        }
        let dir = delta / dist;
        // Face cleanly toward the enemy on takeoff!
        play.player.facing = dir.y.atan2(dir.x);
        self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);

        // Compute walkmesh-valid landing spot 1.65 m behind the enemy's back (crossing room seams cleanly!).
        let behind_delta = Vec3::new(dir.x * FORCE_JUMP_LAND_BEHIND_M, dir.y * FORCE_JUMP_LAND_BEHIND_M, 0.0);
        let mut landing_pos = clamp_move_crossing_room_seams(
            enemy.pos,
            behind_delta,
            0.35,
            &self.walkmesh,
            &|x, y| self.walkmesh.ground_height(x, y),
        );
        // If a wall sits right behind the enemy (< 1.40 m clearance), step laterally to clear their capsule.
        if (landing_pos - enemy.pos).truncate().length() < SPARRING_MIN_SEP_M {
            let perp = Vec2::new(-dir.y, dir.x);
            for side in [1.0f32, -1.0] {
                let alt = clamp_move_crossing_room_seams(
                    enemy.pos,
                    Vec3::new(dir.x * 0.8 + perp.x * side * 1.45, dir.y * 0.8 + perp.y * side * 1.45, 0.0),
                    0.35,
                    &self.walkmesh,
                    &|x, y| self.walkmesh.ground_height(x, y),
                );
                if (alt - enemy.pos).truncate().length() >= SPARRING_MIN_SEP_M - 0.05 {
                    landing_pos = alt;
                    break;
                }
            }
        }

        self.clear_guard_for_action();
        self.pending_force_cast = None;
        if self.special_clip.take().is_some() {
            self.controller.combo.reset_to_stance(&self.catalog);
        }
        self.controller.set_evade_distance_scale(self.stats.evade_distance_scale());
        let tr = self.controller.push_input(CombatInput::EvadeVault, &self.catalog);
        if !matches!(tr, ComboTransition::StartEvade { .. }) {
            return false;
        }

        let clip_name = tr.clip_name().unwrap_or(tsl_anim::EVADE_VAULT_CLIP);
        let duration_s = self
            .catalog
            .get(clip_name)
            .map_or(0.68, |m| m.length_s)
            .clamp(0.55, 0.90);
        // Check whether the authored clip itself lifts rootdummy Z >= 1.2 m (so we never double-lift on 61-clip pack!).
        let clip_max_z = self
            .catalog
            .get(clip_name)
            .and_then(|m| match &m.root_motion {
                tsl_anim::RootMotionSpec::RootDummy(c) => {
                    c.offsets.iter().map(|o| o.z).fold(None, |acc: Option<f32>, z| Some(acc.map_or(z, |a| a.max(z))))
                }
                _ => None,
            })
            .unwrap_or(0.0);
        let peak_height_m = if clip_max_z >= 1.2 { 0.0 } else { FORCE_JUMP_PEAK_HEIGHT_M };

        self.evade_world_dir = None;
        self.active_vault = Some(ForceVaultState {
            target_idx,
            start_pos,
            landing_pos,
            elapsed_s: 0.0,
            duration_s,
            peak_height_m,
            landed_vfx_fired: false,
        });
        self.force_jump_cd = FORCE_JUMP_COOLDOWN_S;
        self.pending_evade_vfx = true;
        // Takeoff airstream sweeps cloak downward & backward as the Jedi vaults skyward!
        self.player_cloth.add_impulse(Vec3::new(-dir.x * 18.0, -dir.y * 18.0, -22.0), 0.24);
        self.player_cloth.add_radial_blast(12.0, 4.0, 0.22);
        self.show_banner("FORCE JUMP VAULT! (FLANK CRIT)", 1.9);
        self.queue_rumble(0.35, 0.25, 65);
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
            sound: "v_imp_fjump".to_string(),
            at: start_pos.to_array(),
            group: 13,
            pitch: 0.08,
        });
        println!(
            "redeemed V4: FORCE JUMP VAULT over {} ({:.2}m arc -> behind back, clip={clip_name})",
            self.enemies[target_idx].name,
            (landing_pos - start_pos).truncate().length()
        );
        self.log_transition(&tr);
        true
    }

    /// Triggers directional evade (`EvadeLeft`, `EvadeRight`, `EvadeBack`, or `EvadeForward`).
    pub fn trigger_evade_input(&mut self, input: CombatInput) {
        self.trigger_evade_input_along(input, None);
    }

    /// Triggers directional evade with an optional exact 360° world-space unit aim direction.
    fn trigger_evade_input_along(&mut self, input: CombatInput, world_dir: Option<Vec2>) {
        self.clear_guard_for_action();
        self.pending_force_cast = None;
        self.active_vault = None;
        if self.special_clip.take().is_some() {
            self.controller.combo.reset_to_stance(&self.catalog);
        }
        self.controller.set_evade_distance_scale(self.stats.evade_distance_scale());
        let tr = self.controller.push_input(input, &self.catalog);
        if matches!(tr, ComboTransition::StartEvade { .. }) {
            let resolved_dir = world_dir.filter(|d| d.length_squared() > 1e-4).map(Vec2::normalize);
            self.evade_world_dir = resolved_dir;
            self.pending_evade_vfx = true;
            // Slipstream kick opposite the 360° evade vector whips cloak & sleeves cleanly!
            let evade_dir = resolved_dir.unwrap_or_else(|| {
                let yaw = self.controller.facing_yaw();
                let fwd = Vec2::new(-yaw.sin(), yaw.cos());
                let right = Vec2::new(yaw.cos(), yaw.sin());
                match input {
                    CombatInput::EvadeForward => fwd,
                    CombatInput::EvadeLeft => -right,
                    CombatInput::EvadeRight => right,
                    _ => -fwd,
                }
            });
            self.player_cloth
                .add_impulse(Vec3::new(-evade_dir.x * 24.0, -evade_dir.y * 24.0, 6.5), 0.24);
            self.player_cloth.add_radial_blast(8.0, 3.0, 0.20);
            self.queue_rumble(0.18, 0.12, 40);
        }
        self.log_transition(&tr);
    }

    /// Casts one of the 5 tiered Force Power lines (`Push/Whirlwind/Wave`, `Shock/Lightning/Force Storm`,
    /// `Burst/Knight/Master Speed`, `Force/Knight/Master Valor`, `Cure/Heal/Master Heal`) with
    /// Force Form scaling, anti-spam cooldowns, and interruptible cast commitment on heavy AoE powers!
    pub fn cast_force_power(
        &mut self,
        power: ForcePower,
        scene: &mut Scene,
        mut play: Option<&mut Play>,
    ) -> bool {
        let tier = self.stats.force_tiers.tier_of(power);
        let power_name = power.tier_name(tier);
        let cd_rem = self.force_cooldowns[power.index()];
        if cd_rem > 0.01 {
            self.show_banner(format!("{power_name} ON COOLDOWN ({cd_rem:.1}S)"), 1.1);
            return false;
        }
        let cost = self.stats.effective_fp_cost(power);
        if self.stats.fp < cost {
            self.show_banner(format!("INSUFFICIENT FORCE ({:.0} FP NEEDED)", cost), 1.2);
            return false;
        }
        self.stats.fp = (self.stats.fp - cost).max(0.0);
        self.stats.out_of_combat_s = 0.0;
        self.force_cooldowns[power.index()] = power.cooldown_s(tier);
        self.cast_windup_interrupted = false;
        self.clear_guard_for_action();
        self.pending_force_cast = None;

        // Play cast animation cleanly on FullAction (graceful fallback if rk_force_storm/wave not in pack yet).
        let clip = power
            .clip_candidates_for_tier(tier)
            .iter()
            .copied()
            .find(|c| self.catalog.get(c).is_some())
            .unwrap_or("g2a1");
        let len = self.catalog.get(clip).map_or(0.85, |m| m.length_s);
        let (cast_rate, cursor_len) = match (power, tier) {
            (ForcePower::Lightning, 3) => (1.0, len.max(1.13)), // rk_force_storm 1.13s Sith Tempest!
            (ForcePower::Lightning, _) => (1.0, len),
            (ForcePower::Push, 3) => (1.0, len.max(0.90)), // rk_force_wave 360 AoE!
            _ => (1.15, len.min(0.78)),
        };
        self.controller.combo.reset_to_stance(&self.catalog);
        let pb = ClipPlayback::new(clip, false).with_rate(cast_rate);
        self.controller.pose_graph.play_with_options(LayerSlot::FullAction, pb, 0.08, None, None);
        self.special_clip = Some(SpecialClipState {
            clip: clip.to_string(),
            display_name: power_name.to_string(),
            cursor: HitCursor::new(clip, cursor_len, false),
            is_heavy: matches!((power, tier), (ForcePower::Lightning | ForcePower::Push, 3)),
        });

        let (player_pos, player_facing, player_inst) = match play.as_deref() {
            Some(p) => (p.player.pos, p.player.facing, p.instance),
            None => (self.controller.position(), 0.0, None),
        };

        // Switching to any other Force power terminates any lingering Lightning beam or Push flare,
        // and hides/retracts the lightsaber cleanly for open-handed Push/Whirlwind/Wave & Shock/Lightning/Storm casts!
        if power != ForcePower::Push {
            self.stop_active_push_vfx(scene);
            self.stop_active_whirlwind_vfx(scene);
        }
        self.stop_active_lightning_beams(scene, player_inst);
        self.saber_reignite_delay_s = 0.0;
        if should_hide_saber_for_power(power, self.controller.combo.wield(), self.saber_ignited) {
            self.saber_hidden_for_cast = true;
            self.saber_trail_suppress_s = self.saber_trail_suppress_s.max(0.25);
            self.saber_trail_snapshot.clear();
            if let Some(saber_inst) = self.saber_instance {
                snap_saber_retracted(scene, saber_inst);
                if let Some(inst) = scene.instances.get_mut(saber_inst) {
                    inst.hidden = true;
                }
            }
            if let Some(p_inst) = player_inst
                && let Some(c) = scene.instances.get_mut(p_inst).and_then(|i| i.client.as_mut())
            {
                c.power(false);
            }
        } else {
            self.restore_saber_after_cast(scene, player_inst);
        }

        // High-commitment powers (Force Storm 0.38s, Force Wave 0.28s, Force Lightning T2 0.20s)
        // require a brief interruptible cast wind-up so reckless casting in melee gets punished!
        match (power, tier) {
            (ForcePower::Lightning, 3) => {
                if let Some(p_inst) = player_inst {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 1021,
                        once: true,
                        on: On::Instance(p_inst),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                self.pending_force_cast = Some(PendingForceCast {
                    power,
                    tier,
                    release_in_s: 0.38,
                    released: false,
                    interrupt_window_s: 0.38,
                });
                self.show_banner("CHANNELING FORCE STORM...", 0.7);
            }
            (ForcePower::Push, 3) => {
                // Sync Force Wave 360 radial burst VFX (`4037` + `1012`) & knockback directly onto
                // `rk_force_wave`'s exact authored `hit` impact frame (zero 12-frame visual delay!).
                let wave_hit_s = self
                    .catalog
                    .get(clip)
                    .and_then(|m| m.hit_times_s.first().copied())
                    .unwrap_or(0.3333);
                self.pending_force_cast = Some(PendingForceCast {
                    power,
                    tier,
                    release_in_s: wave_hit_s,
                    released: false,
                    interrupt_window_s: wave_hit_s,
                });
                self.show_banner("GATHERING FORCE WAVE...", 0.6);
            }
            (ForcePower::Lightning, 2) => {
                self.pending_force_cast = Some(PendingForceCast {
                    power,
                    tier,
                    release_in_s: 0.18,
                    released: false,
                    interrupt_window_s: 0.35,
                });
            }
            _ => {
                self.execute_force_payload(power, tier, scene, play.as_deref_mut(), player_pos, player_facing, player_inst);
            }
        }

        println!(
            "redeemed: cast {} [T{tier}] (cost {:.0} FP, cd {:.1}s, FP {:.0}/{:.0})",
            power_name, cost, power.cooldown_s(tier), self.stats.fp, self.stats.max_fp
        );
        true
    }

    /// Executes the combat / VFX / sound payload of a Force Power (immediately or when wind-up finishes).
    #[allow(clippy::too_many_arguments)]
    fn execute_force_payload(
        &mut self,
        power: ForcePower,
        tier: u8,
        scene: &mut Scene,
        mut play: Option<&mut Play>,
        player_pos: Vec3,
        player_facing: f32,
        player_inst: Option<usize>,
    ) {
        let forward = Vec2::new(player_facing.cos(), player_facing.sin());
        let stun_mult = self.stats.force_form.modifiers().stun_potency_mult;

        match power {
            ForcePower::Push => {
                self.stop_active_push_vfx(scene);
                self.stop_active_whirlwind_vfx(scene);
                let dmg = self.stats.force_push_damage();
                if let Some(p_inst) = player_inst {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 4037,
                        once: true,
                        on: On::Instance(p_inst),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }

                if tier >= 3 {
                    // TIER 3: FORCE WAVE — 360-degree AoE synced directly onto the exact impact frame:
                    // clean luminous radial `4037` + inner/outer `1012` rings (zero `1014` dark pepper clouds!).
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 4037,
                        once: true,
                        on: On::Point(player_pos + Vec3::Z * 0.95),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    // TIER 3: FORCE WAVE — unmistakable expanding 360° KOTOR II shockwave dome (`3001` VFX_FNF_FORCE_WAVE
                    // TIER 3: FORCE WAVE — clean translucent 3D perspective 360-degree shockwave ring
                    // (replaces legacy opaque `3001`/`3002` screen-blinding noise sprites!) + knockback!
                    self.force_waves.push(ForceWaveRingVfx {
                        origin: player_pos,
                        age_s: 0.0,
                        lifetime_s: 0.56,
                        max_radius: 6.8,
                    });
                    self.player_cloth.add_radial_blast(36.0, 14.0, 0.42);
                    let mut hit_any = 0usize;
                    for idx in 0..self.enemies.len() {
                        if !self.enemies[idx].is_alive() {
                            continue;
                        }
                        let delta = (self.enemies[idx].pos - player_pos).truncate();
                        let dist = delta.length();
                        if dist <= 8.0 {
                            hit_any += 1;
                            let dir = if dist > 1e-4 { delta / dist } else { forward };
                            self.enemies[idx].knockback_vel = Vec3::new(dir.x * 16.5, dir.y * 16.5, 0.0);
                            self.enemies[idx].knockback_s = 0.56; // ~3.45 m blast across room seams!
                            self.enemies[idx].knockback_flinch_s = 0.56;
                            // Immediate 1-frame launch impulse on the exact impact frame (zero delay!).
                            self.enemies[idx].pos = clamp_move_crossing_room_seams(
                                self.enemies[idx].pos,
                                Vec3::new(dir.x * 0.45, dir.y * 0.45, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            self.enemies[idx].blocking_s = 0.0;
                            self.enemies[idx].guard = 0.0;
                            self.enemies[idx].guard_broken_s = (1.8 * stun_mult).min(2.6);
                            self.enemies[idx].stagger_s = (1.8 * stun_mult).min(2.6);
                            self.enemies[idx].duel_attack = None;
                            clear_enemy_telegraph_vfx(scene, &mut self.enemies[idx]);
                            let e_inst = self.enemies[idx].instance;
                            let e_pos_now = self.enemies[idx].pos;
                            let e_facing_now = self.enemies[idx].facing;
                            scene.set_transform(e_inst, e_pos_now, e_facing_now - std::f32::consts::FRAC_PI_2);
                            let flinch = self.enemies[idx].flinch_clip;
                            set_enemy_animation_snappy_ex(
                                scene,
                                e_inst,
                                &["whirlwind", "horror", "kneel", flinch],
                                0.05,
                                false,
                                1.35,
                                true,
                            );
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 1017,
                                once: true,
                                on: On::Instance(e_inst),
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: Some(2),
                            });
                            self.push_impact_burst(e_pos_now + Vec3::Z * 1.15, ImpactVfxKind::GuardBreak);
                            self.damage_enemy(idx, dmg, false, true, true, "WAVE BREAK", scene, player_pos, player_facing);
                        }
                    }
                    self.queue_rumble(0.85, 0.95, 160);
                    self.show_banner(
                        if hit_any > 0 { format!("FORCE WAVE 360  ({hit_any} GUARD BROKEN!)") } else { "FORCE WAVE 360".to_string() },
                        1.7,
                    );
                } else if tier == 2 {
                    // TIER 2: FORCE WHIRLWIND — lifts/spins target + 2.4 s stun (`1018` VFX_IMP_FORCE_WHIRLWIND) + GUARD BREAK!
                    self.player_cloth.add_radial_blast(22.0, 11.0, 0.36);
                    self.player_cloth
                        .add_impulse(Vec3::new(forward.x * 14.0, forward.y * 14.0, 6.0), 0.30);
                    let target_idx = self
                        .locked_enemy
                        .filter(|&i| self.enemies.get(i).is_some_and(|e| e.is_alive() && e.pos.distance(player_pos) <= 8.5))
                        .or_else(|| {
                            self.enemies
                                .iter()
                                .enumerate()
                                .filter(|(_, e)| e.is_alive() && e.pos.distance(player_pos) <= 8.5)
                                .min_by(|(_, a), (_, b)| {
                                    a.pos.distance_squared(player_pos).total_cmp(&b.pos.distance_squared(player_pos))
                                })
                                .map(|(i, _)| i)
                        });
                    if let Some(idx) = target_idx {
                        let e_inst = self.enemies[idx].instance;
                        let on_t = On::Instance(e_inst);
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 1018,
                            once: false,
                            on: on_t,
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.whirlwind_vfx_cleanup.push((on_t, 1.8));
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 4037,
                            once: true,
                            on: on_t,
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        let delta = (self.enemies[idx].pos - player_pos).truncate();
                        let dir = if delta.length_squared() > 1e-4 { delta.normalize() } else { forward };
                        self.enemies[idx].knockback_vel = Vec3::new(dir.x * 7.5, dir.y * 7.5, 0.0);
                        self.enemies[idx].knockback_s = 0.28;
                        self.enemies[idx].knockback_flinch_s = 0.90;
                        self.enemies[idx].stun_s = 2.4 * stun_mult;
                        self.enemies[idx].blocking_s = 0.0;
                        self.enemies[idx].guard = 0.0;
                        self.enemies[idx].guard_broken_s = 1.8;
                        self.enemies[idx].duel_attack = None;
                        clear_enemy_telegraph_vfx(scene, &mut self.enemies[idx]);
                        self.damage_enemy(idx, dmg, false, true, false, "WHIRLWIND", scene, player_pos, player_facing);
                        self.show_banner(format!("FORCE WHIRLWIND  (-{dmg} | STUNNED)"), 1.6);
                    } else {
                        let pt = player_pos + Vec3::new(forward.x * 3.0, forward.y * 3.0, 1.0);
                        let on = On::Point(pt);
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 1018,
                            once: false,
                            on,
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.whirlwind_vfx_cleanup.push((on, 1.4));
                        self.show_banner("FORCE WHIRLWIND", 1.4);
                    }
                    self.queue_rumble(0.70, 0.85, 130);
                } else {
                    // TIER 1: FORCE PUSH — single frontal cone knockback + GUARD BREAK!
                    self.player_cloth
                        .add_impulse(Vec3::new(forward.x * 16.0, forward.y * 16.0, 8.0), 0.28);
                    self.player_cloth.add_radial_blast(14.0, 6.0, 0.24);
                    for step in [1.6f32, 3.0] {
                        let pt = player_pos + Vec3::new(forward.x * step, forward.y * step, 1.0);
                        let on = On::Point(pt);
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 1012,
                            once: false,
                            on,
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.push_vfx_cleanup.push((on, 0.60));
                    }
                    let mut hit_any = 0usize;
                    for idx in 0..self.enemies.len() {
                        if !self.enemies[idx].is_alive() {
                            continue;
                        }
                        let delta = (self.enemies[idx].pos - player_pos).truncate();
                        let dist = delta.length();
                        let dir = delta.normalize_or_zero();
                        let in_cone = dist <= 7.0 && (dist < 1.2 || dir.dot(forward) >= 0.30);
                        if in_cone {
                            hit_any += 1;
                            let push_dir = if dir.length_squared() > 1e-4 { dir } else { forward };
                            self.enemies[idx].knockback_vel = Vec3::new(push_dir.x * 14.5, push_dir.y * 14.5, 0.0);
                            self.enemies[idx].knockback_s = 0.52;
                            self.enemies[idx].knockback_flinch_s = 0.52;
                            self.enemies[idx].blocking_s = 0.0;
                            self.enemies[idx].guard = (self.enemies[idx].guard - 55.0).max(0.0);
                            if self.enemies[idx].guard <= 0.0 {
                                self.enemies[idx].guard_broken_s = 1.6;
                            }
                            self.enemies[idx].stagger_s = 1.1 * stun_mult;
                            self.enemies[idx].duel_attack = None;
                            clear_enemy_telegraph_vfx(scene, &mut self.enemies[idx]);
                            let e_inst = self.enemies[idx].instance;
                            let on_target = On::Instance(e_inst);
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 4037,
                                once: true,
                                on: on_target,
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 1012,
                                once: false,
                                on: on_target,
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            self.push_vfx_cleanup.push((on_target, 0.60));
                            self.damage_enemy(idx, dmg, false, true, false, "PUSH", scene, player_pos, player_facing);
                        }
                    }
                    self.queue_rumble(0.65, 0.80, 120);
                    self.show_banner(
                        if hit_any > 0 { format!("FORCE PUSH  ({hit_any} BLASTED)") } else { "FORCE PUSH".to_string() },
                        1.5,
                    );
                }

                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: "v_imp_frcpush".to_string(),
                    at: player_pos.to_array(),
                    group: 13,
                    pitch: if tier >= 3 { -0.10 } else { 0.0 },
                });
            }
            ForcePower::Lightning => {
                self.stop_active_lightning_beams(scene, None);
                let dmg = self.stats.force_lightning_damage();

                if tier >= 3 {
                    // TIER 3: FORCE STORM — 360-degree AoE Sith Tempest hitting EVERY living enemy within 10.5 m!
                    self.player_cloth.add_radial_blast(34.0, 16.0, 0.55);
                    let mut hit_count = 0usize;
                    let targets: Vec<usize> = self
                        .enemies
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.is_alive() && e.pos.distance(player_pos) <= 10.5)
                        .map(|(i, _)| i)
                        .collect();

                    // Face locked/primary Storm target so outstretched hands project lightning forward (never across face!)
                    let primary_storm_idx = self
                        .locked_enemy
                        .filter(|i| targets.contains(i))
                        .or_else(|| targets.first().copied());
                    if let Some(p_idx) = primary_storm_idx {
                        let p_tgt = self.enemies[p_idx].pos;
                        if let Some(p) = play.as_deref_mut() {
                            let d = (p_tgt - player_pos).truncate();
                            if d.length_squared() > 1e-4 {
                                p.player.facing = d.y.atan2(d.x);
                                self.controller.set_facing_yaw(p.player.facing - std::f32::consts::FRAC_PI_2);
                                if let Some(pi) = p.instance {
                                    scene.set_transform(pi, p.player.pos, p.player.facing - std::f32::consts::FRAC_PI_2);
                                }
                            }
                        }
                    }

                    for &idx in &targets {
                        hit_count += 1;
                        let target_inst = self.enemies[idx].instance;
                        let target_chest = self.enemies[idx].pos + Vec3::Z * 1.15;
                        // Attach ONE class-7 Force Storm Arc (`2061` v_fstorm_dur) directly onto target
                        // from player's left hand (`source_flag=3`), PLUS a second Dark Lightning Arc
                        // (`2038` v_lightnx_dur) from right hand (`source_flag=4`) onto `On::Point(target_chest)`
                        // so both arcs render simultaneously without class-7 single-slot eviction!
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 2061,
                            once: false,
                            on: On::Instance(target_inst),
                            other: player_inst,
                            source_flag: 3,
                            target_flag: 0,
                            size: None,
                        });
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 2038,
                            once: false,
                            on: On::Point(target_chest),
                            other: player_inst,
                            source_flag: 4,
                            target_flag: 0,
                            size: None,
                        });
                        self.open_lightning_beams.push((target_chest, 0.85));
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 1021,
                            once: true,
                            on: On::Instance(target_inst),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.enemies[idx].lightning_beam_s = 0.85;
                        self.enemies[idx].stun_s = (1.8 * stun_mult).min(2.6);
                        self.enemies[idx].blocking_s = 0.0;
                        self.enemies[idx].guard = 0.0;
                        self.enemies[idx].guard_broken_s = 2.0;
                        self.enemies[idx].duel_attack = None;
                        clear_enemy_telegraph_vfx(scene, &mut self.enemies[idx]);
                        self.damage_enemy(idx, dmg, false, true, true, "STORM", scene, player_pos, player_facing);
                    }
                    // Also fire crackling ambient tempest tendrils if < 2 enemies were in range so 360 Storm always looks titanic!
                    if hit_count < 2 {
                        for k in 0..4 {
                            let ang = player_facing + (k as f32) * std::f32::consts::FRAC_PI_2;
                            let pt = player_pos + Vec3::new(ang.cos() * 4.8, ang.sin() * 4.8, 1.3);
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 2066,
                                once: false,
                                on: On::Point(pt),
                                other: player_inst,
                                source_flag: if k % 2 == 0 { 3 } else { 4 },
                                target_flag: 0,
                                size: None,
                            });
                            self.open_lightning_beams.push((pt, 0.65));
                        }
                    }
                    self.queue_rumble(0.95, 1.0, 220);
                    self.show_banner(
                        if hit_count > 0 {
                            format!("FORCE STORM 360  ({hit_count} HIT | -{dmg} GUARD SHATTER)")
                        } else {
                            "FORCE STORM 360".to_string()
                        },
                        1.9,
                    );
                } else if tier == 2 {
                    // TIER 2: FORCE LIGHTNING — dual-hand 2066 arcs frontal cone up to 2 targets within 12.0 m!
                    self.player_cloth.add_radial_blast(18.0, 9.0, 0.38);
                    let mut candidates: Vec<(f32, usize)> = self
                        .enemies
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.is_alive() && e.pos.distance(player_pos) <= 12.0)
                        .map(|(i, e)| (e.pos.distance(player_pos), i))
                        .collect();
                    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
                    // Put locked enemy first if valid.
                    if let Some(lock) = self.locked_enemy
                        && let Some(pos) = candidates.iter().position(|&(_, i)| i == lock)
                    {
                        let item = candidates.remove(pos);
                        candidates.insert(0, item);
                    }
                    candidates.truncate(2);

                    if !candidates.is_empty() {
                        let primary_pos = self.enemies[candidates[0].1].pos;
                        if let Some(p) = play.as_deref_mut() {
                            let d = (primary_pos - player_pos).truncate();
                            if d.length_squared() > 1e-4 {
                                p.player.facing = d.y.atan2(d.x);
                                self.controller.set_facing_yaw(p.player.facing - std::f32::consts::FRAC_PI_2);
                            }
                        }
                        for &(_, idx) in &candidates {
                            let target_inst = self.enemies[idx].instance;
                            for source_flag in [3u8, 4u8] {
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: 2066,
                                    once: false,
                                    on: On::Instance(target_inst),
                                    other: player_inst,
                                    source_flag,
                                    target_flag: 0,
                                    size: None,
                                });
                            }
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 1021,
                                once: true,
                                on: On::Instance(target_inst),
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            self.enemies[idx].lightning_beam_s = 0.65;
                            self.enemies[idx].stun_s = 1.4 * stun_mult;
                            self.enemies[idx].blocking_s = 0.0;
                            self.enemies[idx].guard = (self.enemies[idx].guard - 40.0).max(0.0);
                            self.enemies[idx].duel_attack = None;
                            clear_enemy_telegraph_vfx(scene, &mut self.enemies[idx]);
                            self.damage_enemy(idx, dmg, false, true, false, "LIGHTNING", scene, player_pos, player_facing);
                        }
                        self.show_banner(format!("FORCE LIGHTNING  (-{dmg} STUN)"), 1.6);
                    } else {
                        let pt = player_pos + Vec3::new(forward.x * 5.0, forward.y * 5.0, 1.1);
                        for source_flag in [3u8, 4u8] {
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: 2066,
                                once: false,
                                on: On::Point(pt),
                                other: player_inst,
                                source_flag,
                                target_flag: 0,
                                size: None,
                            });
                        }
                        self.open_lightning_beams.push((pt, 0.65));
                        self.show_banner("FORCE LIGHTNING", 1.4);
                    }
                    self.queue_rumble(0.85, 0.90, 160);
                } else {
                    // TIER 1: SHOCK — single-target 2066 arc from lhand (`source_flag = 3`)!
                    self.player_cloth.add_radial_blast(12.0, 6.0, 0.26);
                    let target_idx = self
                        .locked_enemy
                        .filter(|&i| self.enemies.get(i).is_some_and(|e| e.is_alive() && e.pos.distance(player_pos) <= 10.0))
                        .or_else(|| {
                            self.enemies
                                .iter()
                                .enumerate()
                                .filter(|(_, e)| e.is_alive() && e.pos.distance(player_pos) <= 10.0)
                                .min_by(|(_, a), (_, b)| {
                                    a.pos.distance_squared(player_pos).total_cmp(&b.pos.distance_squared(player_pos))
                                })
                                .map(|(i, _)| i)
                        });
                    if let Some(idx) = target_idx {
                        let target_inst = self.enemies[idx].instance;
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 2066,
                            once: false,
                            on: On::Instance(target_inst),
                            other: player_inst,
                            source_flag: 3,
                            target_flag: 0,
                            size: None,
                        });
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 1021,
                            once: true,
                            on: On::Instance(target_inst),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                        self.enemies[idx].lightning_beam_s = 0.65;
                        self.enemies[idx].stun_s = 0.9 * stun_mult;
                        self.damage_enemy(idx, dmg, false, true, false, "SHOCK", scene, player_pos, player_facing);
                        self.show_banner(format!("SHOCK  (-{dmg})"), 1.4);
                    } else {
                        let pt = player_pos + Vec3::new(forward.x * 5.0, forward.y * 5.0, 1.1);
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: 2066,
                            once: false,
                            on: On::Point(pt),
                            other: player_inst,
                            source_flag: 3,
                            target_flag: 0,
                            size: None,
                        });
                        self.open_lightning_beams.push((pt, 0.65));
                        self.show_banner("SHOCK", 1.3);
                    }
                    self.queue_rumble(0.55, 0.65, 110);
                }

                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: "v_pro_lightning".to_string(),
                    at: player_pos.to_array(),
                    group: 13,
                    pitch: if tier >= 3 { -0.12 } else { 0.0 },
                });
            }
            ForcePower::Speed => {
                self.player_cloth.add_radial_blast(18.0, 10.0, 0.32);
                let dur = self.stats.effective_buff_duration(ForcePower::Speed);
                self.stats.active_speed_tier = tier;
                self.stats.force_speed_s = dur;
                self.stats.force_speed_max_s = dur;
                self.speed_sparkle_accum_s = 0.0;
                if let Some(p) = play.as_deref_mut() {
                    self.sync_rpg_multipliers(p);
                }
                if let Some(p_inst) = player_inst {
                    for vfx_row in [1022u16, 1002] {
                        let _ = scene.add_visual_effect(&VfxRequest {
                            visual: vfx_row,
                            once: true,
                            on: On::Instance(p_inst),
                            other: None,
                            source_flag: 0,
                            target_flag: 0,
                            size: None,
                        });
                    }
                }
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: "v_imp_speed".to_string(),
                    at: player_pos.to_array(),
                    group: 13,
                    pitch: 0.0,
                });
                self.queue_rumble(0.35, 0.45, 90);
                self.show_banner(
                    format!(
                        "{}  ({:.2}X SPD | {:.2}X ATK | {:.0}S)",
                        ForcePower::Speed.tier_name(tier),
                        self.stats.move_speed_mult(),
                        self.stats.attack_rate_mult(),
                        dur
                    ),
                    2.0,
                );
            }
            ForcePower::Valor => {
                self.player_cloth.add_radial_blast(16.0, 10.0, 0.32);
                let dur = self.stats.effective_buff_duration(ForcePower::Valor);
                self.stats.active_valor_tier = tier;
                self.stats.force_valor_s = dur;
                self.stats.force_valor_max_s = dur;
                self.stats.recompute_pools();
                if let Some(p) = play.as_deref_mut() {
                    self.sync_rpg_multipliers(p);
                }
                if let Some(p_inst) = player_inst {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 1015,
                        once: true,
                        on: On::Instance(p_inst),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: "v_pro_frcshield".to_string(),
                    at: player_pos.to_array(),
                    group: 13,
                    pitch: 0.05,
                });
                self.queue_rumble(0.45, 0.55, 110);
                self.show_banner(
                    format!(
                        "{}  (+{} ALL ATTRIBUTES | {:.0}S)",
                        ForcePower::Valor.tier_name(tier),
                        self.stats.valor_bonus(),
                        dur
                    ),
                    2.0,
                );
            }
            ForcePower::Heal => {
                self.player_cloth.add_radial_blast(12.0, 9.0, 0.30);
                let heal = self.stats.force_heal_amount();
                self.stats.hp = (self.stats.hp + heal).min(self.stats.max_hp);
                if let Some(p_inst) = player_inst {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 1019,
                        once: true,
                        on: On::Instance(p_inst),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                self.popups.push(DamagePopupHud {
                    world_pos: player_pos + Vec3::Z * 1.9,
                    text: format!("+{:.0} HP", heal),
                    is_crit: false,
                    is_force: true,
                    is_heavy: false,
                    age_s: 0.0,
                    lifetime_s: 1.3,
                });
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                    sound: "v_imp_heal".to_string(),
                    at: player_pos.to_array(),
                    group: 13,
                    pitch: 0.0,
                });
                self.queue_rumble(0.25, 0.35, 80);
                self.show_banner(format!("{}  (+{:.0} VITALITY)", ForcePower::Heal.tier_name(tier), heal), 1.6);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn damage_enemy(
        &mut self,
        idx: usize,
        amount: i32,
        is_crit: bool,
        is_force: bool,
        is_heavy: bool,
        prefix: &str,
        scene: &mut Scene,
        player_pos: Vec3,
        player_facing: f32,
    ) {
        let Some(enemy) = self.enemies.get_mut(idx) else { return };
        if !enemy.is_alive() {
            return;
        }
        enemy.hp = (enemy.hp - amount).max(0);
        let e_inst = enemy.instance;
        let mut e_pos = enemy.pos;
        let e_facing = enemy.facing;
        let flinch = enemy.flinch_clip;
        let enemy_saber = enemy.saber_instance;
        let enemy_armed = enemy.armed;
        let defeated = enemy.hp <= 0;
        let enemy_name = enemy.name;

        if defeated {
            enemy.dead_respawn_s = Some(3.5);
            enemy.duel_attack = None;
            enemy.stagger_s = 0.0;
            enemy.stun_s = 0.0;
            enemy.blocking_s = 0.0;
            enemy.guard_broken_s = 0.0;
            enemy.light_hits_taken_streak = 0;
            enemy.blocked_light_streak = 0;
            enemy.knockback_s = 0.0;
            enemy.knockback_flinch_s = 0.0;
            enemy.knockback_vel = Vec3::ZERO;
            enemy.getup_s = 0.0;
            enemy.lightning_beam_s = 0.0;
            enemy.telegraph_vfx_active = false;
            let ko_pos = push_defeated_enemy_away(
                e_pos,
                player_pos,
                player_facing,
                KO_PUSH_DIST_M,
                &self.walkmesh,
                |x, y| self.walkmesh.ground_height(x, y),
            );
            enemy.pos = ko_pos;
            e_pos = ko_pos;
        } else {
            enemy.time_since_hit_s = 0.0;
        }

        self.last_hit_enemy = Some(idx);
        self.hit_counter += 1;
        self.hit_counter_decay_s = 1.75;

        let popup_text = if is_crit && !prefix.is_empty() {
            format!("{prefix} CRIT -{amount}!")
        } else if is_crit {
            format!("CRIT -{amount}!")
        } else if !prefix.is_empty() {
            format!("{prefix} -{amount}")
        } else {
            format!("-{amount}")
        };
        self.popups.push(DamagePopupHud {
            world_pos: e_pos + Vec3::Z * 1.92,
            text: popup_text,
            is_crit,
            is_force,
            is_heavy,
            age_s: 0.0,
            lifetime_s: 1.25,
        });
        if !is_force {
            // Crisp lightsaber/melee contact sparks on landed hit!
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 4004,
                once: true,
                on: On::Point(e_pos + Vec3::Z * 1.18),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
        }

        if defeated {
            if self.target_shake.is_some_and(|(ti, _, _)| ti == e_inst) {
                self.target_shake = None;
            }
            if let Some(inst) = scene.instances.get_mut(e_inst) {
                inst.overlay = None;
                inst.then = None;
            }
            delete_all_vfx(scene, On::Instance(e_inst), 2066);
            delete_all_vfx(scene, On::Instance(e_inst), 2038);
            delete_all_vfx(scene, On::Instance(e_inst), 1021);
            delete_all_vfx(scene, On::Instance(e_inst), UNBLOCKABLE_TELEGRAPH_VFX);
            scene.play_channel(e_inst, "dead", 1.0, 0, 0.0);
            if scene.instances[e_inst].animations.first().is_none_or(|a| !a.eq_ignore_ascii_case("dead")) {
                scene.set_animation(e_inst, &["dead", "dead1"]);
            }
            scene.set_transform(e_inst, e_pos, e_facing - std::f32::consts::FRAC_PI_2);
            if let Some(si) = enemy_saber && enemy_armed {
                snap_saber_retracted(scene, si);
            }
            if self.sparring_mode.is_combat_ai_active() {
                self.stats.upgrade_points += 1;
                self.show_banner(
                    format!("{enemy_name} DEFEATED!  (+1 FORCE MASTERY POINT)"),
                    2.0,
                );
                println!(
                    "redeemed: {enemy_name} defeated in {}! (+1 Mastery Point -> {} total)",
                    self.sparring_mode.label(),
                    self.stats.upgrade_points
                );
            } else {
                println!("redeemed: {enemy_name} defeated! (auto-respawn in 3.5s)");
            }
        } else if !self.enemies[idx].has_crimson_hyper_armor()
            && self.enemies[idx].blocking_s <= 0.0
            && self.enemies[idx].lightning_beam_s <= 0.0
            && self.enemies[idx].guard_broken_s <= 0.0
            && self.enemies[idx].stun_s <= 0.0
            && self.enemies[idx].knockback_flinch_s <= 0.0
        {
            scene.play_overlay(e_inst, flinch, 1.0, 1);
        }

        // Immediately auto-switch lock-on to the next living opponent so combos & camera never stall on a corpse.
        if defeated && self.locked_enemy == Some(idx) {
            let snapshot: Vec<(Vec3, bool)> = self.enemies.iter().map(|e| (e.pos, e.is_alive())).collect();
            let next_alive = pick_next_alive_enemy(&snapshot, idx, e_pos);
            self.locked_enemy = next_alive;
            if let Some(next_idx) = next_alive {
                self.show_banner(format!("TARGET LOCK // {}", self.enemies[next_idx].name), 1.3);
                println!("redeemed: auto-switched target lock -> {}", self.enemies[next_idx].name);
            }
        }
    }

    pub fn trigger_test_hitstop(&mut self, scene: &mut Scene, play: Option<&Play>) {
        let heavy = is_heavy_clip(self.active_clip_name()) || !self.is_in_combat_action();
        let kind = if heavy { HitstopKind::HeavyHit } else { HitstopKind::LightHit };
        let (pos, facing) = play.map_or((self.controller.position(), 0.0), |p| (p.player.pos, p.player.facing));
        let forward = Vec3::new(facing.cos(), facing.sin(), 0.0);
        let ms = self.shared_hitstop.trigger_impact(
            PLAYER_ACTOR_ID,
            DUMMY_TARGET_ACTOR_ID,
            kind,
            Some(forward),
        );
        self.queue_rumble(0.75, 0.90, 95);
        let impact_at = pos + forward * 1.35 + Vec3::Z * 1.15;
        self.spawn_impact_sparks(scene, impact_at, false);
        if let Some(player_inst) = play.and_then(|p| p.instance) {
            self.emit_impact_sound(scene, player_inst, None, heavy, false);
        }
        println!("redeemed: hitstop pulse ({kind:?}, {ms} ms)");
    }

    fn queue_rumble(&mut self, left: f32, right: f32, ms: u32) {
        self.pending_rumble = Some((left, right, ms));
    }

    fn log_transition(&self, tr: &ComboTransition) {
        match tr {
            ComboTransition::StartAttack { clip, combo_step, is_heavy, .. } => {
                println!(
                    "redeemed: {} attack step {} -> {clip} [{}]",
                    if *is_heavy { "heavy" } else { "light" },
                    combo_step + 1,
                    self.controller.combo.current_move_display_name()
                );
            }
            ComboTransition::BufferedChain { from_clip, to_clip, combo_step, crossfade_s, .. } => {
                println!(
                    "redeemed: chain step {} ({from_clip} -> {to_clip}, {:.0} ms blend) [{}]",
                    combo_step + 1,
                    crossfade_s * 1000.0,
                    self.controller.combo.current_move_display_name()
                );
            }
            ComboTransition::StartEvade { clip, cancelled_phase, .. } => {
                println!(
                    "redeemed: evade -> {clip} ({:.2}m, cancelled {cancelled_phase:?})",
                    self.stats.dodge_distance_m()
                );
            }
            _ => {}
        }
    }

    fn apply_menu_event(&mut self, ev: MenuEvent, play: Option<&mut Play>) {
        match ev {
            MenuEvent::None => {}
            MenuEvent::ControlsChanged => {
                self.controls = self.menu.controls.clone();
                self.controls.audio.push_to_engine();
            }
            MenuEvent::AdjustStat { index, delta } => {
                self.stats.adjust_attribute(index, delta);
                if let Some(p) = play {
                    self.sync_rpg_multipliers(p);
                } else {
                    self.controller.set_evade_distance_scale(self.stats.evade_distance_scale());
                }
            }
            MenuEvent::ResetStats => {
                self.stats = CharacterCombatStats::default();
                if let Some(p) = play {
                    self.sync_rpg_multipliers(p);
                } else {
                    self.controller.set_evade_distance_scale(self.stats.evade_distance_scale());
                }
            }
            MenuEvent::SelectForceForm(ff) => {
                self.set_force_form(ff, play.as_deref());
            }
            MenuEvent::UpgradeForcePower(pwr) => {
                let _ = self.upgrade_force_power(pwr, play.as_deref());
            }
            MenuEvent::ToggleForceJump => {
                self.stats.force_jump_unlocked = !self.stats.force_jump_unlocked;
                let state_str = if self.stats.force_jump_unlocked { "ENABLED" } else { "DISABLED" };
                let msg = format!("FORCE JUMP VAULT [{state_str}]");
                self.menu.status_flash = Some(msg.clone());
                self.show_banner(msg, 1.6);
                println!("redeemed V4: Force Jump Vault -> {state_str}");
            }
        }
    }

    /// Executes a `--drive` combat token (`form=1..7`, `fform=none|channel|affinity|potency|mastery`,
    /// `upgrade=push|lightning|speed|valor|heal`, `unarmed`, `light`, `heavy`, `sweep`,
    /// `guard=on|off`, `parry`, `evade_l`, `evade_r`, `evade_b`, `hitstop`, `saber=on|off`,
    /// `force=push|lightning|storm|wave|speed|valor|heal`, `wheel=open|open:N|close`,
    /// `menu=controls|keyboard|movelist|stats|close`, `lock`, `sparring=training|duel`, `dex=N`, `hud=on|off`).
    pub fn apply_drive_token(&mut self, token: &str, scene: &mut Scene, play: &mut Play) -> bool {
        let lower = token.trim().to_ascii_lowercase();
        if let Some(num) = lower.strip_prefix("form=") {
            if let Ok(d) = num.parse::<u8>()
                && let Some(form) = form_from_digit(d)
            {
                self.select_form(form, scene, Some(play));
                return true;
            }
            return false;
        }
        if let Some(ff_str) = lower.strip_prefix("fform=") {
            if let Some(ff) = ForceForm::parse(ff_str) {
                self.set_force_form(ff, Some(play));
                return true;
            }
            return false;
        }
        if let Some(up_str) = lower.strip_prefix("upgrade=") {
            if let Some(p) = ForcePower::parse(up_str) {
                let _ = self.upgrade_force_power(p, Some(play));
                return true;
            }
            return false;
        }
        if let Some(pwr) = lower.strip_prefix("force=") {
            let Some(p) = ForcePower::parse(pwr) else {
                return false;
            };
            let _ = self.cast_force_power(p, scene, Some(play));
            return true;
        }
        if let Some(w) = lower.strip_prefix("wheel=") {
            if w == "open" {
                self.wheel.open_for(self.current_wheel_style());
                return true;
            }
            if let Some(idx_str) = w.strip_prefix("open:").or_else(|| w.strip_prefix("open/"))
                && let Ok(idx) = idx_str.parse::<usize>()
            {
                self.wheel.open_for(self.current_wheel_style());
                self.wheel.hovered = idx.min(7);
                self.wheel.stick_aimed = true;
                return true;
            }
            if w == "close" {
                let picked = self.wheel.close();
                self.apply_wheel_style(picked, scene, Some(play));
                return true;
            }
            return false;
        }
        if let Some(m) = lower.strip_prefix("menu=") {
            match m {
                "controls" | "controller" => {
                    self.menu.open_with(&self.controls);
                    self.menu.tab = MenuTab::Controller;
                    return true;
                }
                "keyboard" | "kbm" => {
                    self.menu.open_with(&self.controls);
                    self.menu.tab = MenuTab::Keyboard;
                    return true;
                }
                "movelist" | "combos" => {
                    self.menu.open_with(&self.controls);
                    self.menu.tab = MenuTab::Movelist;
                    return true;
                }
                "stats" => {
                    self.menu.open_with(&self.controls);
                    self.menu.tab = MenuTab::Stats;
                    return true;
                }
                "audio" | "sound" => {
                    self.menu.open_with(&self.controls);
                    self.menu.tab = MenuTab::Audio;
                    return true;
                }
                "close" => {
                    self.menu.open = false;
                    return true;
                }
                _ => return false,
            }
        }
        if let Some(sp) = lower.strip_prefix("sparring=") {
            match sp {
                "training" => {
                    self.set_sparring_mode(SparringMode::Training, scene, Some(play));
                    return true;
                }
                "duel" | "active" => {
                    self.set_sparring_mode(SparringMode::ActiveDuel, scene, Some(play));
                    return true;
                }
                "gauntlet" | "4v1" | "arena" => {
                    self.set_sparring_mode(SparringMode::Gauntlet, scene, Some(play));
                    return true;
                }
                _ => return false,
            }
        }
        if let Some(fj) = lower.strip_prefix("force_jump=") {
            match fj {
                "on" | "true" | "1" | "enabled" => {
                    self.stats.force_jump_unlocked = true;
                    self.show_banner("FORCE JUMP VAULT [ENABLED]", 1.4);
                    return true;
                }
                "off" | "false" | "0" | "disabled" => {
                    self.stats.force_jump_unlocked = false;
                    self.show_banner("FORCE JUMP VAULT [DISABLED]", 1.4);
                    return true;
                }
                _ => return false,
            }
        }
        if let Some(lock_spec) = lower.strip_prefix("lock=") {
            return self.lock_enemy_by_spec(lock_spec);
        }
        if let Some(yaw_str) = lower.strip_prefix("cam_yaw=") {
            if yaw_str == "auto" {
                self.cam_yaw_override = None;
                return true;
            }
            if let Ok(deg) = yaw_str.parse::<f32>()
                && deg.is_finite()
            {
                self.cam_yaw_override = Some(deg);
                play.follow.yaw = deg;
                let rays = play.world.rays_in(scene, play.motion.appearance.as_deref());
                for _ in 0..8 {
                    play.follow.frame(play.player.pos, Vec3::Z, &FollowInput::default(), 0.0, &rays);
                }
                return true;
            }
            return false;
        }
        if let Some(dex_str) = lower.strip_prefix("dex=")
            && let Ok(dex) = dex_str.parse::<u8>()
        {
            self.stats.set_base_dex(dex);
            self.sync_rpg_multipliers(play);
            println!("redeemed: DEX set to {} -> dodge {:.2}m", self.stats.effective_dex(), self.stats.dodge_distance_m());
            return true;
        }
        match lower.as_str() {
            "unarmed" => {
                self.select_unarmed(scene, Some(play));
                true
            }
            "light" => {
                self.trigger_light(Some(play));
                true
            }
            "heavy" => {
                self.trigger_heavy(Some(play));
                true
            }
            "sweep" => {
                self.trigger_sweep_finisher(Some(play));
                true
            }
            "evade_l" => {
                self.trigger_evade_input(CombatInput::EvadeLeft);
                true
            }
            "evade_r" => {
                self.trigger_evade_input(CombatInput::EvadeRight);
                true
            }
            "evade_b" => {
                self.trigger_evade_input(CombatInput::EvadeBack);
                true
            }
            "evade_f" => {
                let fwd = Vec2::new(play.player.facing.cos(), play.player.facing.sin());
                self.trigger_evade_input_along(CombatInput::EvadeForward, Some(fwd));
                true
            }
            "vault" => {
                let candidate = self
                    .force_jump_vault_candidate(play.player.pos)
                    .or_else(|| {
                        if !self.stats.force_jump_unlocked || self.force_jump_cd > 0.0 {
                            return None;
                        }
                        self.enemies
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| e.is_alive())
                            .find_map(|(i, e)| {
                                let d = (e.pos - play.player.pos).truncate();
                                let len = d.length();
                                (FORCE_JUMP_MIN_DIST_M..=FORCE_JUMP_MAX_DIST_M)
                                    .contains(&len)
                                    .then_some((i, d / len))
                            })
                    });
                if let Some((idx, _)) = candidate {
                    self.locked_enemy = Some(idx);
                    self.trigger_force_jump_vault(idx, play);
                } else {
                    let fwd = Vec2::new(play.player.facing.cos(), play.player.facing.sin());
                    self.trigger_evade_input_along(CombatInput::EvadeForward, Some(fwd));
                }
                true
            }
            "hitstop" => {
                self.trigger_test_hitstop(scene, Some(play));
                true
            }
            "lock" => {
                self.cycle_target_lock(Some(play));
                true
            }
            "hud=on" => {
                self.hud_visible = true;
                true
            }
            "hud=off" => {
                self.hud_visible = false;
                true
            }
            "saber=on" => {
                self.saber_ignited = true;
                if let Some(i) = play.instance {
                    self.sync_saber_visual(scene, i);
                }
                true
            }
            "saber=off" => {
                self.saber_ignited = false;
                if let Some(i) = play.instance {
                    self.sync_saber_visual(scene, i);
                }
                true
            }
            "guard=on" | "parry" => {
                self.guard_drive_held = true;
                self.guard_active = true;
                self.guard_press_age_s = 0.0;
                true
            }
            "guard=off" => {
                self.guard_drive_held = false;
                self.guard_active = self.guard_pad_held || self.guard_key_held;
                if !self.guard_active {
                    self.stop_guard_clip();
                }
                true
            }
            _ => false,
        }
    }

    /// Runs one deterministic simulation frame (shared by `--drive`, `--record-dir`, and live `Viewer`).
    pub fn step_driven_frame(&mut self, dt: f32, raw_input: Vec2, walking: bool, scene: &mut Scene, play: &mut Play) {
        let scaled_dt = dt * self.time_scale();
        let paused = self.menu.open;
        let eff_input = if self.wheel.open || paused { Vec2::ZERO } else { raw_input };
        let input = self.pre_play_frame_inner(scaled_dt, paused, eff_input, walking, scene, play);
        play.frame(scene, input, walking, scaled_dt, !paused, None);
        let _ = self.post_play_frame_inner(scaled_dt, paused, eff_input, scene, play, None);
    }

    /// Headless UI overlay draw hook for `--record-dir` and `--screenshot`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_headless(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        gamma: f32,
        camera: &Camera,
    ) {
        self.draw_ui_layers(device, queue, target, format, size, gamma, camera);
    }

    fn build_hud_snapshot(&self) -> HudSnapshot {
        let active_form = self.controller.combo.active_form();
        let show_guard_badge = self.guard_active && !self.is_in_combat_action();
        let (saber_badge, saber_on) = if show_guard_badge {
            ("GUARDING", true)
        } else if matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
            ("UNARMED", false)
        } else if self.saber_hidden_for_cast {
            ("FORCE CAST", false)
        } else if self.saber_ignited {
            ("SABER ON", true)
        } else {
            ("SHEATHED", false)
        };
        let move_name = if let Some(sp) = &self.special_clip {
            sp.display_name.clone()
        } else if self.guard_clip_playing {
            "Active Guard".to_string()
        } else {
            self.controller.combo.current_move_display_name().to_string()
        };
        let (next_x_hint, next_y_hint) = self.controller.combo.next_branch_hints();

        // Top-center enemy bar prioritizes locked active enemy, else most recently hit active enemy, else first active enemy.
        let enemy_idx = self
            .locked_enemy
            .filter(|&i| self.enemies.get(i).is_some_and(|e| e.active))
            .or_else(|| self.last_hit_enemy.filter(|&i| self.enemies.get(i).is_some_and(|e| e.active)))
            .or_else(|| self.enemies.iter().position(|e| e.active));

        let enemy = enemy_idx.map(|i| {
            let e = &self.enemies[i];
            let unblockable_alert = e.is_unblockable_telegraph()
                || e.duel_attack.is_some_and(|a| a.kind == DuelAttackKind::ForceShock && a.hits_fired == 0);
            EnemyHudInfo {
                name: e.name.to_string(),
                mode_label: self.sparring_mode.label(),
                hp: e.hp,
                max_hp: e.max_hp,
                guard: e.guard,
                max_guard: e.max_guard,
                is_blocking: e.blocking_s > 0.0,
                is_guard_broken: e.guard_broken_s > 0.0,
                is_unblockable_telegraph: unblockable_alert,
                status_tag: e.status_tag(),
                locked: self.locked_enemy == Some(i) && e.is_alive(),
                world_anchor: e.pos + Vec3::Z * 1.35,
            }
        });

        let banner = self.banner.as_ref().map(|(msg, rem, total)| {
            let alpha = (*rem / (*total * 0.35).max(0.1)).clamp(0.0, 1.0);
            (msg.clone(), alpha)
        });

        HudSnapshot {
            visible: self.hud_visible,
            stats: self.stats.clone(),
            active_form,
            force_cooldowns: self.force_cooldowns,
            style_header: self.current_stance_label().to_string(),
            saber_badge,
            saber_on,
            combo_path: self.controller.combo.combo_path_tokens(),
            move_name,
            hit_counter: self.hit_counter,
            next_x_hint,
            next_y_hint,
            is_invulnerable: self.controller.combo.is_invulnerable(),
            guard_active: show_guard_badge,
            perfect_evade_slowmo_s: self.perfect_evade_slowmo_s,
            guaranteed_counter_crit: self.guaranteed_counter_crit_s > 0.0,
            flank_advantage_s: self.flank_advantage_s,
            hud_clock_s: self.hud_clock_s,
            rb_force_held: self.rb_held,
            sparring_mode_label: self.sparring_mode.label(),
            enemy,
            popups: self.popups.clone(),
            impact_bursts: self.impact_bursts.clone(),
            force_waves: self.force_waves.clone(),
            banner,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ui_layers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        gamma: f32,
        camera: &Camera,
    ) {
        let hud = self.build_hud_snapshot();
        let renderer = self.ui_gpu.get_or_insert_with(|| {
            RedeemedUiRenderer::new(
                device,
                queue,
                format,
                Some(&self.menu.controller_image_path),
                self.font_data.as_ref(),
            )
        });
        renderer.draw_playtest(&hud, &self.wheel, &self.menu, camera, device, queue, target, size, gamma);
    }

    fn pre_play_frame_inner(
        &mut self,
        dt: f32,
        paused: bool,
        raw_input: Vec2,
        walking: bool,
        scene: &mut Scene,
        play: &mut Play,
    ) -> Vec2 {
        let Some(player_inst) = play.instance else { return raw_input };
        if paused {
            return Vec2::ZERO;
        }

        // Update RPG timers, cooldowns, Perfect Evade slow-mo, HUD popups, banner decay, and multipliers.
        let real_dt = dt / self.time_scale().max(0.05);
        self.hud_clock_s += real_dt;
        if self.saber_trail_suppress_s > 0.0 {
            self.saber_trail_suppress_s = (self.saber_trail_suppress_s - real_dt).max(0.0);
        }
        if self.saber_reignite_delay_s > 0.0 {
            self.saber_reignite_delay_s = (self.saber_reignite_delay_s - real_dt).max(0.0);
        }
        if self.perfect_evade_slowmo_s > 0.0 {
            self.perfect_evade_slowmo_s = (self.perfect_evade_slowmo_s - real_dt).max(0.0);
        }
        if self.guaranteed_counter_crit_s > 0.0 {
            self.guaranteed_counter_crit_s = (self.guaranteed_counter_crit_s - real_dt).max(0.0);
        }
        if self.force_jump_cd > 0.0 {
            self.force_jump_cd = (self.force_jump_cd - real_dt).max(0.0);
        }
        if self.flank_advantage_s > 0.0 {
            self.flank_advantage_s = (self.flank_advantage_s - real_dt).max(0.0);
        }
        self.last_raw_input = raw_input;
        for cd in &mut self.force_cooldowns {
            if *cd > 0.0 {
                *cd = (*cd - dt).max(0.0);
            }
        }
        self.guard_active = (self.guard_pad_held || self.guard_key_held || self.guard_drive_held)
            && !self.is_in_combat_action();
        if self.guard_active {
            self.guard_press_age_s += real_dt;
        } else {
            self.guard_press_age_s = 0.0;
        }
        self.stats.step(dt);
        self.sync_rpg_multipliers(play);

        // Advance pending high-commitment Force cast wind-up (Force Storm 0.38s / Force Wave / Lightning).
        if let Some(mut pending) = self.pending_force_cast {
            pending.release_in_s -= dt;
            pending.interrupt_window_s -= dt;
            if !pending.released && pending.release_in_s <= 0.0 {
                pending.released = true;
                self.pending_force_cast = if pending.interrupt_window_s > 0.0 { Some(pending) } else { None };
                let p_pos = play.player.pos;
                let p_facing = play.player.facing;
                let p_inst = play.instance;
                self.execute_force_payload(pending.power, pending.tier, scene, Some(play), p_pos, p_facing, p_inst);
            } else if pending.released && pending.interrupt_window_s <= 0.0 {
                self.pending_force_cast = None;
            } else {
                self.pending_force_cast = Some(pending);
            }
        }

        // Clean up Master Force Speed's ongoing cyan aura shell (`2040`) when the buff expires.
        if self.speed_aura_active && self.stats.force_speed_s <= 0.0 {
            self.speed_aura_active = false;
            delete_all_vfx(scene, On::Instance(player_inst), 2040);
        }

        // Auto-stop enemy Sith Shock `2066` arc on player after brief burst.
        if self.sith_shock_vfx_s > 0.0 {
            self.sith_shock_vfx_s -= dt;
            if self.sith_shock_vfx_s <= 0.0 {
                delete_all_vfx(scene, On::Instance(player_inst), 2066);
            }
        }

        // Auto-stop open-space Force Lightning / Force Storm beams (`2066`) once their duration ends.
        if !self.open_lightning_beams.is_empty() {
            let mut i = 0;
            while i < self.open_lightning_beams.len() {
                self.open_lightning_beams[i].1 -= dt;
                if self.open_lightning_beams[i].1 <= 0.0 {
                    let (pt, _) = self.open_lightning_beams.swap_remove(i);
                    delete_all_vfx(scene, On::Point(pt), 2066);
                    delete_all_vfx(scene, On::Point(pt), 2061);
                    delete_all_vfx(scene, On::Point(pt), 2038);
                } else {
                    i += 1;
                }
            }
        }

        // Auto-stop Force Push / Wave shockwave & transient plasma spark bursts cleanly.
        if !self.push_vfx_cleanup.is_empty() {
            let mut i = 0;
            while i < self.push_vfx_cleanup.len() {
                self.push_vfx_cleanup[i].1 -= dt;
                if self.push_vfx_cleanup[i].1 <= 0.0 {
                    let (on, _) = self.push_vfx_cleanup.swap_remove(i);
                    delete_all_vfx(scene, on, 1012);
                    delete_all_vfx(scene, on, 1017);
                    delete_all_vfx(scene, on, 2067);
                } else {
                    i += 1;
                }
            }
        }

        // Auto-stop Force Whirlwind `1018` VFX after stun duration.
        if !self.whirlwind_vfx_cleanup.is_empty() {
            let mut i = 0;
            while i < self.whirlwind_vfx_cleanup.len() {
                self.whirlwind_vfx_cleanup[i].1 -= dt;
                if self.whirlwind_vfx_cleanup[i].1 <= 0.0 {
                    let (on, _) = self.whirlwind_vfx_cleanup.swap_remove(i);
                    delete_all_vfx(scene, on, 1018);
                } else {
                    i += 1;
                }
            }
        }

        if self.hit_counter_decay_s > 0.0 {
            self.hit_counter_decay_s -= dt;
            if self.hit_counter_decay_s <= 0.0 {
                self.hit_counter = 0;
            }
        }
        for p in &mut self.popups {
            p.age_s += real_dt;
        }
        self.popups.retain(|p| p.age_s < p.lifetime_s);
        for b in &mut self.impact_bursts {
            b.age_s += real_dt;
        }
        self.impact_bursts.retain(|b| b.age_s < b.lifetime_s);
        for w in &mut self.force_waves {
            w.age_s += real_dt;
        }
        self.force_waves.retain(|w| w.age_s < w.lifetime_s);
        if let Some((_, ref mut rem, _)) = self.banner {
            *rem -= real_dt;
            if *rem <= 0.0 {
                self.banner = None;
            }
        }

        let moving = raw_input.length_squared() > 1e-4 || play.route.is_some();
        self.currently_moving = moving;

        // Feed movement stick to ComboState so moving cancels recovery tail when `cancel_move` opens!
        let _ = self.controller.push_input(CombatInput::Movement(raw_input.x, raw_input.y), &self.catalog);
        let combat_active = self.is_in_combat_action();

        // Safety invariant: restore the lightsaber blade once an open-handed Force cast finishes
        // AND the `0.20 s` post-cast re-ignition delay has elapsed so the right hand blends back
        // into ready-stance guard orientation FIRST (zero self-impaling blade frames!).
        if should_restore_saber_now(
            self.saber_hidden_for_cast,
            self.special_clip.as_ref().map(|s| s.display_name.as_str()),
            self.saber_reignite_delay_s,
        ) {
            self.restore_saber_after_cast(scene, Some(player_inst));
        }

        // Evade takeoff Force-wind burst (`1002` = VFX_IMP_FORCE_JUMP_ADVANCED) at takeoff spot!
        if self.pending_evade_vfx {
            self.pending_evade_vfx = false;
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 1002,
                once: true,
                on: On::Point(play.player.pos + Vec3::Z * 0.55),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
            if self.stats.dodge_distance_m() >= 3.2 {
                self.evade_mid_vfx_s = Some(0.12);
            }
        }

        // Subtle Force-wind dash trail (`1002`) while Master Force Speed is active AND moving/combating (NOT stationary!).
        if self.stats.force_speed_s > 0.0 && (moving || combat_active) {
            self.speed_sparkle_accum_s += dt;
            if self.speed_sparkle_accum_s >= 0.42 {
                self.speed_sparkle_accum_s = 0.0;
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1002,
                    once: true,
                    on: On::Point(play.player.pos + Vec3::Z * 0.55),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            }
        }

        // UNIFIED SMOOTHSTEP POSEGRAPH (Fixes the 0ms hard-snap bug!):
        // Keep `play.pose_override = true` ALWAYS, smoothly crossfading BaseLocomotion between
        // `"run"`/`"walk"` (0.16s) and the active form stance `g2r1..g2r7`/`rk_stance_unarmed` (0.18s)!
        // Holding Guard (`LT` / `Shift` / `Alt`) while in neutral/recovery plays `rk_ls_guard` or `rk_ua_guard` on FullAction!
        let can_show_guard_pose = self.guard_active
            && self.special_clip.is_none()
            && matches!(self.controller.combo.phase(), MovePhase::Stance | MovePhase::Recovery);
        if can_show_guard_pose && !moving {
            if !self.guard_clip_playing {
                let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
                let cands: &[&str] = if armed {
                    &["rk_ls_guard", "g2r3", "g2r1"]
                } else {
                    &["rk_ua_guard", "rk_stance_unarmed", "g8r1"]
                };
                let gclip = cands.iter().copied().find(|c| self.catalog.get(c).is_some()).unwrap_or("g2r3");
                self.controller.pose_graph.play(LayerSlot::FullAction, gclip, 0.10, true);
                self.guard_clip_playing = true;
            }
        } else if self.guard_clip_playing {
            self.stop_guard_clip();
        }

        if !combat_active {
            if moving {
                let loco = self.resolve_locomotion_clip(walking);
                if !self.base_loco_clip.eq_ignore_ascii_case(loco) {
                    self.controller.pose_graph.play(LayerSlot::BaseLocomotion, loco, 0.16, true);
                    self.base_loco_clip = loco.to_string();
                }
                let ref_speed = if walking { 1.7 } else { 5.4 };
                let input_mag = raw_input.length().clamp(0.35, 1.0);
                let target_speed = play.motion.drive.speed.max(
                    (if walking { play.player.walk_speed } else { play.player.run_speed })
                        * self.stats.move_speed_mult()
                        * input_mag,
                );
                let rate = (target_speed / ref_speed).clamp(0.75, 2.25);
                if let Some(layer) = self.controller.pose_graph.layer_mut(LayerSlot::BaseLocomotion)
                    && let Some(inc) = layer.incoming.as_mut()
                {
                    inc.rate = rate;
                }
            } else {
                let stance = self.controller.combo.current_stance_clip(&self.catalog);
                if !self.base_loco_clip.eq_ignore_ascii_case(&stance) {
                    self.controller.pose_graph.play(LayerSlot::BaseLocomotion, &stance, 0.18, true);
                    self.base_loco_clip = stance;
                }
                if let Some(layer) = self.controller.pose_graph.layer_mut(LayerSlot::BaseLocomotion)
                    && let Some(inc) = layer.incoming.as_mut()
                {
                    inc.rate = 1.0;
                }
            }
        } else {
            // During active combat actions, ensure BaseLocomotion holds the active form stance so
            // smoothstep FullAction fade-out returns cleanly to stance!
            let stance = self.controller.combo.current_stance_clip(&self.catalog);
            if !self.base_loco_clip.eq_ignore_ascii_case(&stance) {
                self.controller.pose_graph.play(LayerSlot::BaseLocomotion, &stance, 0.12, true);
                self.base_loco_clip = stance;
            }
        }

        self.controller.set_position(play.player.pos);
        self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
        self.shared_hitstop.step(dt);

        let (skeleton, chain) = {
            let inst = &scene.instances[player_inst];
            (inst.model.clone(), inst.chain.clone())
        };
        // Always extract unclamped root-motion delta inside `tick_with_shared_hitstop` and clamp
        // via `clamp_move_crossing_room_seams` below so Dantooine courtyard room boundaries NEVER
        // freeze combat lunges, Ataru flips, or unarmed stepping strikes!
        let unclamped_wm = UnclampedWalkmesh;
        let out = self.controller.tick_with_shared_hitstop(
            &skeleton,
            &chain,
            Some(&self.chain_scales),
            &self.catalog,
            &unclamped_wm,
            &self.shared_hitstop,
            dt,
        );
        if !self.controller.combo.is_evading() && self.evade_world_dir.take().is_some() {
            // Immediately re-align facing toward locked opponent on evade exit so exiting
            // lateral/forward dashes never leaves the hero briefly facing away from the target.
            if let Some(idx) = self.locked_enemy
                && let Some(enemy) = self.enemies.get(idx).filter(|e| e.is_alive())
            {
                let to_e = (enemy.pos - play.player.pos).truncate();
                if to_e.length_squared() > 0.04 {
                    play.player.facing = to_e.y.atan2(to_e.x);
                    self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
                }
            }
        }

        // Advance any active direct sweep/finisher/Force cast clip cursor in lockstep with `effective_dt`.
        let mut extra_events: Vec<FiredAnimEvent> = Vec::new();
        if let Some(sp) = self.special_clip.as_mut() {
            if let Some(meta) = self.catalog.get(&sp.clip) {
                extra_events.extend(sp.cursor.advance_clip(meta, out.effective_dt));
            } else {
                extra_events.extend(sp.cursor.advance(&[], out.effective_dt));
            }
            if sp.cursor.is_finished() {
                self.special_clip = None;
                self.controller.pose_graph.stop(LayerSlot::FullAction, 0.16);
                self.stop_active_lightning_beams(scene, Some(player_inst));
                if self.saber_hidden_for_cast {
                    // Wait 0.20 s while FullAction fades cleanly back to ready stance BEFORE
                    // re-igniting the blade (prevents horizontal self-impaling blade poses!).
                    self.saber_reignite_delay_s = SABER_POST_CAST_REIGNITE_DELAY_S;
                    self.saber_trail_suppress_s = self.saber_trail_suppress_s.max(0.45);
                }
            }
        }

        // V4 Force-Jump Aerial Enemy-Vault arc OR True 360° Aimed Evade OR normal combat root motion!
        self.last_root_delta = out.root_motion.applied_delta;
        if let Some(mut v) = self.active_vault {
            v.elapsed_s += out.effective_dt;
            let t = (v.elapsed_s / v.duration_s.max(0.1)).clamp(0.0, 1.0);
            let s = smootherstep(t);
            let prev_pos = play.player.pos;
            let xy = v.start_pos.truncate().lerp(v.landing_pos.truncate(), s);
            let gz = self.walkmesh.ground_height(xy.x, xy.y).unwrap_or(v.start_pos.z);
            let z_arc = if v.peak_height_m > 0.0 {
                4.0 * v.peak_height_m * t * (1.0 - t)
            } else {
                0.0
            };
            let next = Vec3::new(xy.x, xy.y, gz + z_arc);
            play.player.pos = next;
            self.controller.set_position(next);
            self.last_root_delta = next - prev_pos;

            // Dynamic Jade-Empire FlipForward Vault Camera Framing: smoothly track the airborne
            // `rootdummy` apex through the real `StickCamera` fields (`stick.eye_height`,
            // `stick.distance`, `stick.tilt`) so the somersaulting hero sits dead-center with
            // generous sky headroom below the top HUD bar AND the ground enemy remains in frame!
            let vault_arc_norm = (4.0 * t * (1.0 - t)).clamp(0.0, 1.0);
            play.follow.stick.eye_height = 1.08 + 1.45 * vault_arc_norm;
            play.follow.stick.distance = 4.55 + 2.35 * vault_arc_norm;
            play.follow.stick.tilt = -10.0 + 4.0 * vault_arc_norm;

            // Smoothly spin player facing & follow camera 180° onto the enemy's unprotected back on descent!
            if t >= 0.48
                && let Some(enemy) = self.enemies.get(v.target_idx).filter(|e| e.is_alive())
            {
                let to_enemy = (enemy.pos - next).truncate();
                if to_enemy.length_squared() > 0.04 {
                    let target_facing = to_enemy.y.atan2(to_enemy.x);
                    let diff = (target_facing - play.player.facing + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI;
                    play.player.facing += diff * (dt * 12.0).clamp(0.0, 1.0);
                    self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
                    if self.cam_yaw_override.is_none() {
                        let desired_cam = yaw_of(to_enemy) + 18.0;
                        let cam_delta = (desired_cam - play.follow.yaw + 180.0).rem_euclid(360.0) - 180.0;
                        play.follow.yaw += cam_delta * (dt * 8.5).clamp(0.0, 1.0);
                    }
                }
            }

            // Kinetic Force-gust landing burst (`1022`) + 1.8 s FLANK ADVANTAGE! (+35% crit & guard bypass)
            if t >= 0.84 && !v.landed_vfx_fired {
                v.landed_vfx_fired = true;
                self.flank_advantage_s = FLANK_ADVANTAGE_DURATION_S;
                self.player_cloth.add_radial_blast(28.0, 12.0, 0.34);
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1022,
                    once: true,
                    on: On::Point(Vec3::new(next.x, next.y, gz + 0.25)),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
                self.queue_rumble(0.45, 0.30, 65);
                self.popups.push(DamagePopupHud {
                    world_pos: next + Vec3::Z * 1.95,
                    text: "FLANK ADVANTAGE! +35% CRIT".to_string(),
                    is_crit: true,
                    is_force: false,
                    is_heavy: false,
                    age_s: 0.0,
                    lifetime_s: 1.35,
                });
            }

            if t >= 1.0 || !self.controller.combo.is_evading() {
                play.player.pos.z = gz;
                play.follow.stick.eye_height = 1.08;
                play.follow.stick.distance = 4.55;
                play.follow.stick.tilt = -10.0;
                play.follow.eye_height = 1.08;
                play.follow.tilt = -10.0;
                self.controller.set_position(play.player.pos);
                self.active_vault = None;
            } else {
                self.active_vault = Some(v);
            }
        } else if combat_active && out.root_motion.applied_delta.length_squared() > 1e-10 {
            let prev_pos = play.player.pos;
            let mut next = if self.controller.combo.is_evading()
                && let Some(aim_dir) = self.evade_world_dir
            {
                // True 360° aimed evade: redirect the clip's horizontal root-motion magnitude directly onto `aim_dir`!
                let step_mag = out.root_motion.applied_delta.truncate().length();
                let desired = Vec3::new(aim_dir.x * step_mag, aim_dir.y * step_mag, 0.0);
                let moved = clamp_move_crossing_room_seams(
                    prev_pos,
                    desired,
                    0.35,
                    &self.walkmesh,
                    &|x, y| self.walkmesh.ground_height(x, y),
                );
                self.last_root_delta = moved - prev_pos;
                moved
            } else {
                let desired = Vec3::new(
                    out.root_motion.applied_delta.x,
                    out.root_motion.applied_delta.y,
                    0.0,
                );
                let moved = clamp_move_crossing_room_seams(
                    prev_pos,
                    desired,
                    0.35,
                    &self.walkmesh,
                    &|x, y| self.walkmesh.ground_height(x, y),
                );
                self.last_root_delta = moved - prev_pos;
                moved
            };
            if !self.enemies.is_empty() {
                let circles = self.enemy_separation_circles();
                let living_sep = self.current_living_min_sep();
                next = clamp_player_against_enemies(
                    next,
                    prev_pos,
                    &circles,
                    living_sep,
                    CORPSE_MIN_SEP_M,
                    &self.walkmesh,
                    |x, y| self.walkmesh.ground_height(x, y),
                );
            }
            play.player.pos = next;
            self.controller.set_position(next);
        }

        // Smooth Sleeping-Dogs / Jade-Empire wind-up combat lunge: during forward melee attacks
        // (excluding evasive backflips, Force casts, guards, and evades), glide smoothly into true
        // physical blade/limb strike range across the wind-up & early active frames so strikes
        // visibly connect at authentic contact distance instead of swinging short at air!
        if combat_active
            && self.active_vault.is_none()
            && !self.controller.combo.is_evading()
            && !self.shared_hitstop.is_frozen(PLAYER_ACTOR_ID)
            && matches!(out.phase, MovePhase::Windup | MovePhase::Active)
        {
            let active_clip = self.active_clip_name().to_ascii_lowercase();
            let is_non_closing = active_clip.starts_with("rk_force_")
                || active_clip.contains("backflip")
                || active_clip.contains("evade")
                || active_clip.contains("guard")
                || active_clip.contains("parry");
            if !is_non_closing
                && let Some(target_pos) = self
                    .locked_enemy
                    .and_then(|i| self.enemies.get(i).filter(|e| e.is_alive()))
                    .map(|e| e.pos)
            {
                let origin = play.player.pos;
                let delta = (target_pos - origin).truncate();
                let dist = delta.length();
                let is_unarmed = matches!(
                    self.controller.combo.wield(),
                    WeaponWield::Unarmed | WeaponWield::UnarmedStyle
                );
                let is_aerial_flip = active_clip.contains("somersault")
                    || active_clip.contains("butterfly")
                    || active_clip.contains("ata_leap");
                let max_engage_dist = if is_aerial_flip {
                    4.6
                } else if is_unarmed {
                    2.8
                } else {
                    3.8
                };
                let ideal = ideal_melee_spacing_for_clip(&active_clip, is_unarmed);
                let is_roundhouse = is_unarmed && active_clip.contains("roundhouse");
                let is_kick_clip = is_unarmed
                    && (is_roundhouse
                        || active_clip.contains("kick")
                        || active_clip.contains("sweep"));
                // On `rk_roundhouse`, the kicking right shin whips along +48 deg right of model +Y;
                // smoothly pre-turn the stance +48 deg CCW into a genuine Muay Thai hip-turnover pivot
                // so the shin/instep connects squarely dead-center into the target's torso/head!
                let roundhouse_yaw_off = if is_roundhouse { 0.84_f32 } else { 0.0_f32 };
                if is_roundhouse && dist > 1e-3 && dist <= max_engage_dist {
                    let dir = delta / dist;
                    play.player.facing = dir.y.atan2(dir.x) + roundhouse_yaw_off;
                    self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
                }
                if dist > ideal + 0.03 && dist <= max_engage_dist {
                    let dir = delta / dist;
                    play.player.facing = dir.y.atan2(dir.x) + roundhouse_yaw_off;
                    self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
                    let speed = if is_aerial_flip { 8.0 } else { 5.8 };
                    let step = (dist - ideal).min(speed * out.effective_dt.max(0.0));
                    if step > 1e-4 {
                        let mut next = clamp_move_crossing_room_seams(
                            origin,
                            Vec3::new(dir.x * step, dir.y * step, 0.0),
                            0.35,
                            &self.walkmesh,
                            &|x, y| self.walkmesh.ground_height(x, y),
                        );
                        let circles = self.enemy_separation_circles();
                        let living_sep = self.current_living_min_sep();
                        next = clamp_player_against_enemies(
                            next,
                            origin,
                            &circles,
                            living_sep,
                            CORPSE_MIN_SEP_M,
                            &self.walkmesh,
                            |x, y| self.walkmesh.ground_height(x, y),
                        );
                        play.player.pos = next;
                        self.controller.set_position(next);
                        self.last_root_delta += next - origin;
                    }
                } else if is_kick_clip && dist < (ideal - 0.14).max(0.62) && dist > 1e-3 && matches!(out.phase, MovePhase::Windup) {
                    // Authentic martial-arts kick spacing: only micro-step back when jammed inside clinch (<0.68m)
                    // so the shin/foot strikes cleanly at torso/head range without whiffing short!
                    let dir = delta / dist;
                    play.player.facing = dir.y.atan2(dir.x) + roundhouse_yaw_off;
                    self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
                    let back_step = (ideal - dist).min(3.2 * out.effective_dt.max(0.0));
                    if back_step > 1e-4 {
                        let next = clamp_move_crossing_room_seams(
                            origin,
                            Vec3::new(-dir.x * back_step, -dir.y * back_step, 0.0),
                            0.35,
                            &self.walkmesh,
                            &|x, y| self.walkmesh.ground_height(x, y),
                        );
                        play.player.pos = next;
                        self.controller.set_position(next);
                        self.last_root_delta += next - origin;
                    }
                }
            }
        }

        // Second mid-dash Force-wind wake burst (`1002`) on high-DEX / Force Speed evades (`>= 3.2 m`).
        if let Some(rem) = self.evade_mid_vfx_s.as_mut() {
            *rem -= dt;
            if *rem <= 0.0 {
                self.evade_mid_vfx_s = None;
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1002,
                    once: true,
                    on: On::Point(play.player.pos + Vec3::Z * 0.55),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            }
        }

        // Smart Duel Lock-On Camera Framing: gently ease `play.follow.yaw` toward a +18 deg
        // over-the-shoulder action angle behind the player toward the locked opponent when the user
        // is not manually rotating the camera (keeps hero & target crisp in 3/4 view and bystanders clear).
        if play.follow_input.mouse_look || play.follow_input.axis.abs() >= 1e-4 {
            self.cam_yaw_override = None;
        } else if self.cam_yaw_override.is_none()
            && play.driving
            && !self.wheel.open
            && let Some(idx) = self.locked_enemy
            && let Some(enemy) = self.enemies.get(idx).filter(|e| e.is_alive())
        {
            play.follow.yaw = ease_duel_lock_yaw(play.follow.yaw, play.player.pos, enemy.pos, dt);
        }

        // Snapshot player saber trails if hitstop asks to pause blade trails.
        self.saber_trail_snapshot.clear();
        if out.freeze_saber_trail
            && let Some(saber_inst) = self.saber_instance
        {
            for (idx, blade) in scene.sabers.blades.iter().enumerate() {
                if scene.items.get(blade.item).is_some_and(|it| it.instance == saber_inst) {
                    self.saber_trail_snapshot.push((idx, blade.trail.clone()));
                }
            }
        }

        // Write evaluated smoothstep PoseGraph pose (plus 2H hilt-lock IK, Tier-3 rig split & cloth physics!) onto the player instance.
        if let Some(mut pose) = out.pose {
            self.apply_player_post_pose_ik(&skeleton, &mut pose, dt);
            self.step_player_cloth(&skeleton, &mut pose, play, dt, out.freeze_dangly);
            play.pose_override = true;
            play.shake_offset = out.render_shake_offset;
            if let Some(inst) = scene.instances.get_mut(player_inst) {
                inst.pose = Some(pose);
                inst.animations.clear();
                inst.overlay = None;
                inst.then = None;
                inst.weight = 1.0;
            }
        }

        // Process fired animation events (hits, swings, footsteps, evade i-frames).
        for ev in out.fired_events.iter().chain(extra_events.iter()) {
            self.handle_fired_event(ev, scene, play);
        }

        // Step live sparring enemies (knockback, stun, respawn, Active Duel / 4v1 Gauntlet AI & blaster bolts!).
        self.step_sparring_enemies(dt, scene, play);
        self.step_blaster_bolts(dt, scene, play);

        // Enforce living (`1.58 m`) and defeated-corpse (`1.75 m`) personal space unconditionally on
        // EVERY tick EXCEPT while airborne mid-Force-Jump Vault (`0.12..=0.78`), so you soar right OVER
        // an enemy's head cleanly without bouncing off their chest!
        if !self.enemies.is_empty() && !self.is_currently_vault_airborne() {
            let prev_pos = play.player.pos;
            let circles = self.enemy_separation_circles();
            let living_sep = self.current_living_min_sep();
            let clamped = clamp_player_against_enemies(
                prev_pos,
                prev_pos,
                &circles,
                living_sep,
                CORPSE_MIN_SEP_M,
                &self.walkmesh,
                |x, y| self.walkmesh.ground_height(x, y),
            );
            if (clamped - prev_pos).length_squared() > 1e-8 {
                play.player.pos = clamped;
                self.controller.set_position(clamped);
            }
        }

        // Telemetry logging on clip / phase / i-frame transitions.
        let active_clip = self.active_clip_name().to_string();
        if active_clip != self.last_clip_logged || out.is_invulnerable != self.last_invuln_logged {
            if out.is_invulnerable && !self.last_invuln_logged {
                println!("redeemed: [I-FRAMES ON] {active_clip}");
            } else if !out.is_invulnerable && self.last_invuln_logged {
                println!("redeemed: [I-FRAMES OFF] {active_clip}");
            }
            self.last_clip_logged = active_clip;
            self.last_phase_logged = out.phase;
            self.last_invuln_logged = out.is_invulnerable;
        }

        if combat_active { Vec2::ZERO } else { raw_input }
    }

    /// Spawns a visible glowing red blaster bolt projectile (`w_laserfire_r`) from a Mandalorian Gunslinger
    /// flying toward the player (with muzzle flash + authentic KOTOR II blaster SFX!).
    fn spawn_blaster_bolt(
        &mut self,
        shooter_idx: usize,
        from: Vec3,
        target: Vec3,
        base_dmg: i32,
        unblockable: bool,
        scene: &mut Scene,
    ) {
        let dir = (target - from).normalize_or_zero();
        if dir.length_squared() < 1e-4 {
            return;
        }
        let speed = if unblockable { 21.0 } else { 17.5 };
        // Grab an idle pooled `w_laserfire_r` visual instance (zero runtime Resources load!).
        let visual_inst = self.blaster_bolt_pool.iter().copied().find(|&vi| {
            !self.active_bolts.iter().any(|b| b.visual_inst == Some(vi))
        });
        let yaw = dir.y.atan2(dir.x) - std::f32::consts::FRAC_PI_2;
        if let Some(vi) = visual_inst {
            if let Some(inst) = scene.instances.get_mut(vi) {
                inst.hidden = false;
            }
            scene.set_transform(vi, from, yaw);
        }
        let _ = scene.add_visual_effect(&VfxRequest {
            visual: if unblockable { VFX_BLASTER_POWER_CHARGE } else { VFX_BLASTER_RAPID_MUZZLE },
            once: true,
            on: On::Point(from),
            other: None,
            source_flag: 0,
            target_flag: 0,
            size: None,
        });
        tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
            sound: if unblockable { "cb_sh_pwrblast1" } else { "cb_sh_blast1" }.to_string(),
            at: from.to_array(),
            group: 13,
            pitch: if unblockable { -0.08 } else { 0.04 },
        });
        self.active_bolts.push(ActiveBlasterBolt {
            visual_inst,
            shooter_idx,
            pos: from,
            vel: dir * speed,
            base_dmg,
            unblockable,
            reflected: false,
            age_s: 0.0,
            max_age_s: 1.4,
        });
    }

    /// Advances all live Mandalorian blaster bolts & Perfect-Parry reflected bolts!
    fn step_blaster_bolts(&mut self, dt: f32, scene: &mut Scene, play: &Play) {
        if dt <= 0.0 || self.active_bolts.is_empty() {
            return;
        }
        let player_pos = play.player.pos;
        let player_chest = player_pos + Vec3::Z * 1.15;
        let player_inst = play.instance;
        let active_form = self.controller.combo.active_form();
        let parry_window_s = lightsaber_form_modifiers(active_form).parry_window_s();
        let player_invuln = self.controller.combo.is_invulnerable();
        let locked_idx = self.locked_enemy;

        let mut i = 0;
        let mut perfect_evade_triggered = false;
        while i < self.active_bolts.len() {
            let mut remove = false;
            let mut bolt = self.active_bolts[i];
            bolt.age_s += dt;
            bolt.pos += bolt.vel * dt;

            if bolt.reflected {
                // Reflected bolt rockets straight back into the Mandalorian Gunslinger for 65 dmg + Guard Break!
                let target_idx = bolt.shooter_idx;
                let hit_shooter = self.enemies.get(target_idx).is_some_and(|e| {
                    e.is_alive() && (e.pos + Vec3::Z * 1.15 - bolt.pos).length() <= 0.95
                });
                if hit_shooter {
                    remove = true;
                    let e_inst = self.enemies[target_idx].instance;
                    let e_pos = self.enemies[target_idx].pos;
                    let flinch = self.enemies[target_idx].flinch_clip;
                    self.enemies[target_idx].guard = 0.0;
                    self.enemies[target_idx].blocking_s = 0.0;
                    self.enemies[target_idx].guard_broken_s = 1.9;
                    self.enemies[target_idx].stagger_s = 1.9;
                    self.enemies[target_idx].duel_attack = None;
                    clear_enemy_telegraph_vfx(scene, &mut self.enemies[target_idx]);
                    set_enemy_animation_snappy_ex(scene, e_inst, &["kneel", "horror", flinch], 0.08, true, 2.2, true);
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: VFX_BLASTER_IMPACT,
                        once: true,
                        on: On::Point(e_pos + Vec3::Z * 1.15),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                        sound: "cb_ht_blastleth1".to_string(),
                        at: e_pos.to_array(),
                        group: 14,
                        pitch: 0.06,
                    });
                    self.damage_enemy(
                        target_idx,
                        bolt.base_dmg,
                        true,
                        false,
                        true,
                        "REFLECT",
                        scene,
                        player_pos,
                        play.player.facing,
                    );
                    self.queue_rumble(0.70, 0.85, 100);
                } else if bolt.age_s >= bolt.max_age_s {
                    remove = true;
                }
            } else {
                // Enemy bolt approaching player!
                let dist_to_player = (bolt.pos - player_chest).length();
                if dist_to_player <= 0.85 {
                    let outcome = resolve_blaster_bolt_defense(
                        bolt.unblockable,
                        player_invuln,
                        self.guard_active,
                        self.guard_press_age_s,
                        parry_window_s,
                        bolt.base_dmg,
                    );
                    match outcome {
                        BlasterDefenseOutcome::PerfectEvade => {
                            remove = true;
                            perfect_evade_triggered = true;
                        }
                        BlasterDefenseOutcome::Reflected { reflect_dmg } => {
                            // PERFECT PARRY: reflect the visible bolt STRAIGHT BACK into the shooter for 65 dmg + Guard Break!
                            let shooter_pos = self
                                .enemies
                                .get(bolt.shooter_idx)
                                .map_or(bolt.pos - bolt.vel, |e| e.pos + Vec3::Z * 1.15);
                            let back_dir = (shooter_pos - player_chest).normalize_or_zero();
                            bolt.reflected = true;
                            bolt.base_dmg = reflect_dmg;
                            bolt.unblockable = false;
                            bolt.pos = player_chest + back_dir * 0.45;
                            bolt.vel = back_dir * 24.0;
                            bolt.age_s = 0.0;
                            bolt.max_age_s = 1.2;
                            self.stats.fp = (self.stats.fp + 15.0).min(self.stats.max_fp);
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: VFX_BLASTER_DEFLECTION,
                                once: true,
                                on: On::Point(player_chest + back_dir * 0.55),
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            if let Some(p_inst) = player_inst {
                                self.emit_impact_sound(scene, p_inst, None, true, true);
                            }
                            self.show_banner("BLASTER REFLECTED!  (-65 GUARD BREAK)", 1.6);
                            self.queue_rumble(0.75, 0.85, 95);
                            println!("redeemed V4: PERFECT PARRY reflected Mandalorian blaster bolt (65 dmg + Guard Break)!");
                        }
                        BlasterDefenseOutcome::DeflectedZero => {
                            // Held LT Guard deflects normal Rapid Shot bolts cleanly for 0 damage!
                            remove = true;
                            self.stats.fp = (self.stats.fp + 4.0).min(self.stats.max_fp);
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: VFX_BLASTER_DEFLECTION,
                                once: true,
                                on: On::Point(player_chest),
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            if let Some(p_inst) = player_inst {
                                self.emit_impact_sound(scene, p_inst, None, false, true);
                            }
                            self.popups.push(DamagePopupHud {
                                world_pos: player_pos + Vec3::Z * 1.9,
                                text: "DEFLECTED 0".to_string(),
                                is_crit: false,
                                is_force: false,
                                is_heavy: false,
                                age_s: 0.0,
                                lifetime_s: 0.95,
                            });
                            self.queue_rumble(0.22, 0.28, 45);
                        }
                        BlasterDefenseOutcome::GuardShatter { dmg } | BlasterDefenseOutcome::Hit { dmg } => {
                            remove = true;
                            let shattered = matches!(outcome, BlasterDefenseOutcome::GuardShatter { .. });
                            if shattered {
                                self.guard_drive_held = false;
                                self.stop_guard_clip();
                                self.show_banner("POWER BLAST SHATTERED GUARD!  EVADE [B]!", 1.5);
                            }
                            let vs_primary = locked_idx == Some(bolt.shooter_idx);
                            let final_dmg = self.stats.compute_incoming_damage(
                                dmg,
                                active_form,
                                vs_primary,
                                false,
                                false,
                                bolt.unblockable,
                            );
                            self.stats.hp = (self.stats.hp - final_dmg as f32).max(15.0);
                            self.stats.out_of_combat_s = 0.0;
                            let _ = scene.add_visual_effect(&VfxRequest {
                                visual: VFX_BLASTER_IMPACT,
                                once: true,
                                on: On::Point(player_chest),
                                other: None,
                                source_flag: 0,
                                target_flag: 0,
                                size: None,
                            });
                            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                                sound: "cb_ht_blastleth1".to_string(),
                                at: player_pos.to_array(),
                                group: 14,
                                pitch: 0.0,
                            });
                            self.popups.push(DamagePopupHud {
                                world_pos: player_pos + Vec3::Z * 1.85,
                                text: if shattered { format!("SHATTER -{final_dmg}") } else { format!("-{final_dmg}") },
                                is_crit: shattered,
                                is_force: false,
                                is_heavy: bolt.unblockable,
                                age_s: 0.0,
                                lifetime_s: 1.15,
                            });
                            self.queue_rumble(if shattered { 0.80 } else { 0.45 }, if shattered { 0.90 } else { 0.55 }, 85);
                        }
                    }
                } else if bolt.age_s >= bolt.max_age_s {
                    remove = true;
                }
            }

            if remove {
                if let Some(vi) = bolt.visual_inst
                    && let Some(inst) = scene.instances.get_mut(vi)
                {
                    inst.hidden = true;
                }
                self.active_bolts.swap_remove(i);
            } else {
                if let Some(vi) = bolt.visual_inst {
                    let yaw = bolt.vel.y.atan2(bolt.vel.x) - std::f32::consts::FRAC_PI_2;
                    scene.set_transform(vi, bolt.pos, yaw);
                }
                self.active_bolts[i] = bolt;
                i += 1;
            }
        }

        if perfect_evade_triggered {
            self.stats.fp = (self.stats.fp + 20.0).min(self.stats.max_fp);
            self.perfect_evade_slowmo_s = PERFECT_EVADE_SLOWMO_DURATION_S;
            self.guaranteed_counter_crit_s = 2.4;
            self.show_banner("PERFECT EVADE!  (0.35X FOCUS | +20 FP | CRIT READY)", 1.5);
            self.queue_rumble(0.25, 0.55, 85);
        }
    }

    fn step_sparring_enemies(&mut self, dt: f32, scene: &mut Scene, play: &Play) {
        if dt <= 0.0 {
            return;
        }
        let player_pos = play.player.pos;
        let player_inst = play.instance;
        let mode = self.sparring_mode;
        let combat_ai = mode.is_combat_ai_active();
        let active_form = self.controller.combo.active_form();
        let form_mod = lightsaber_form_modifiers(active_form);
        let parry_window_s = form_mod.parry_window_s();
        let player_invuln = self.controller.combo.is_invulnerable();
        let player_vault_airborne = self.is_currently_vault_airborne();
        let player_recovering = self.controller.combo.phase() == MovePhase::Recovery;
        let locked_idx = self.locked_enemy;

        struct IncomingEnemyStrike {
            enemy_idx: usize,
            base_dmg: i32,
            unblockable: bool,
            is_force: bool,
        }
        struct PendingBoltSpawn {
            shooter_idx: usize,
            from: Vec3,
            target: Vec3,
            base_dmg: i32,
            unblockable: bool,
        }

        let mut incoming_strikes: Vec<IncomingEnemyStrike> = Vec::new();
        let mut pending_bolts: Vec<PendingBoltSpawn> = Vec::new();
        let mut perfect_evade = false;

        // Precompute initial active Jade-Empire Attack Tokens (up to 2 melee + 1 ranged attacking simultaneously!).
        let token_snapshot: Vec<(EnemyArchetype, bool, bool)> = self
            .enemies
            .iter()
            .map(|e| (e.archetype, e.is_alive(), e.duel_attack.is_some()))
            .collect();
        let (mut active_melee_tokens, mut active_ranged_tokens) = count_active_attack_tokens(&token_snapshot);

        for idx in 0..self.enemies.len() {
            if !self.enemies[idx].active {
                continue;
            }
            let e = &mut self.enemies[idx];

            // Auto-stop Force Lightning beams (`2066` / `2038`) AND `1021` lightning shells cleanly!
            if e.lightning_beam_s > 0.0 {
                e.lightning_beam_s -= dt;
                if e.lightning_beam_s <= 0.0 {
                    delete_all_vfx(scene, On::Instance(e.instance), 2066);
                    delete_all_vfx(scene, On::Instance(e.instance), 2061);
                    delete_all_vfx(scene, On::Instance(e.instance), 2038);
                    delete_all_vfx(scene, On::Instance(e.instance), 1021);
                }
            }

            // Immediately strip crimson Unblockable telegraph VFX the moment the wind-up ends or
            // the enemy is staggered / guard-broken / stunned / defeated!
            if e.telegraph_vfx_active
                && (!e.is_unblockable_telegraph()
                    || e.stagger_s > 0.0
                    || e.guard_broken_s > 0.0
                    || e.stun_s > 0.0
                    || e.hp <= 0)
            {
                clear_enemy_telegraph_vfx(scene, e);
            }

            // Respawn countdown when defeated: clean arena holo-respawn with `1015` shimmer + smooth `getupdead`!
            if let Some(rem) = e.dead_respawn_s.as_mut() {
                *rem -= dt;
                if *rem <= 0.0 {
                    e.dead_respawn_s = None;
                    e.hp = e.max_hp;
                    e.guard = e.max_guard;
                    e.pos = compute_safe_respawn_pos(
                        e.spawn_pos,
                        player_pos,
                        play.player.facing,
                        &self.walkmesh,
                        |x, y| self.walkmesh.ground_height(x, y),
                    );
                    e.stagger_s = 0.0;
                    e.stun_s = 0.0;
                    e.blocking_s = 0.0;
                    e.guard_broken_s = 0.0;
                    e.light_hits_taken_streak = 0;
                    e.blocked_light_streak = 0;
                    e.time_since_hit_s = 10.0;
                    e.knockback_s = 0.0;
                    e.knockback_flinch_s = 0.0;
                    e.knockback_vel = Vec3::ZERO;
                    e.duel_attack = None;
                    e.evade_cd_s = 0.0;
                    e.evade_anim_s = 0.0;
                    clear_enemy_telegraph_vfx(scene, e);
                    e.duel_cooldown_s = 0.65;
                    let to_p = (player_pos - e.pos).truncate();
                    e.facing = to_p.y.atan2(to_p.x);
                    scene.set_transform(e.instance, e.pos, e.facing - std::f32::consts::FRAC_PI_2);
                    if let Some(inst) = scene.instances.get_mut(e.instance) {
                        inst.overlay = None;
                    }
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: 1015,
                        once: true,
                        on: On::Instance(e.instance),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                    if let Some((len, _)) =
                        scene.play_once(e.instance, &["getupdead"], &[e.idle_clip, "g2r1", "pause1"], &[])
                    {
                        e.getup_s = len.max(0.1);
                    } else {
                        e.getup_s = 0.0;
                        set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.18);
                    }
                    if let Some(si) = e.saber_instance && e.armed {
                        scene.set_animation(si, &["powered"]);
                    }
                    println!("redeemed: {} respawned!", e.name);
                }
                continue;
            }

            e.time_since_hit_s += dt;
            if e.time_since_hit_s >= 1.6 {
                e.light_hits_taken_streak = 0;
                e.blocked_light_streak = 0;
            }
            if e.evade_cd_s > 0.0 {
                e.evade_cd_s = (e.evade_cd_s - dt).max(0.0);
            }
            if e.evade_anim_s > 0.0 {
                e.evade_anim_s = (e.evade_anim_s - dt).max(0.0);
            }
            if e.getup_s > 0.0 {
                e.getup_s = (e.getup_s - dt).max(0.0);
            }
            if e.stagger_s > 0.0 {
                e.stagger_s = (e.stagger_s - dt).max(0.0);
            }
            if e.stun_s > 0.0 {
                e.stun_s = (e.stun_s - dt).max(0.0);
            }
            if e.blocking_s > 0.0 {
                e.blocking_s = (e.blocking_s - dt).max(0.0);
                if e.blocking_s <= 0.0 {
                    e.blocked_light_streak = 0;
                }
            }
            if e.knockback_flinch_s > 0.0 {
                e.knockback_flinch_s = (e.knockback_flinch_s - dt).max(0.0);
            }
            if e.guard_broken_s > 0.0 {
                e.guard_broken_s = (e.guard_broken_s - dt).max(0.0);
                if e.guard_broken_s <= 0.0 {
                    e.guard = (e.max_guard * 0.60).max(e.guard);
                }
            } else if e.blocking_s <= 0.0 && e.stagger_s <= 0.0 && e.stun_s <= 0.0 && e.time_since_hit_s >= 1.6 {
                e.guard = (e.guard + 16.0 * dt).min(e.max_guard);
            }

            // Walkmesh-clamped knockback slide crossing internal courtyard room seams cleanly!
            if e.knockback_s > 0.0 {
                let step_dt = dt.min(e.knockback_s);
                e.pos = clamp_move_crossing_room_seams(
                    e.pos,
                    e.knockback_vel * step_dt,
                    0.42,
                    &self.walkmesh,
                    &|x, y| self.walkmesh.ground_height(x, y),
                );
                e.knockback_s = (e.knockback_s - dt).max(0.0);
                e.knockback_vel *= 0.93f32.powf((dt * 60.0).max(0.0));
            }

            // Smoothly face player when not stunned / guard-broken (slower turn while guarding so flanking works!).
            let to_player = (player_pos - e.pos).truncate();
            let dist = to_player.length();
            if e.stun_s <= 0.0 && e.guard_broken_s <= 0.0 && dist > 0.15 {
                let desired = to_player.y.atan2(to_player.x);
                let diff = (desired - e.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                let turn_rate = if e.blocking_s > 0.0 { 2.2 } else { 8.5 };
                e.facing += diff * (dt * turn_rate).clamp(0.0, 1.0);
            }

            let rising = e.getup_s > 0.0 || scene.instances.get(e.instance).is_some_and(|i| i.then.is_some());

            // V4 Aggressive Jade-Empire Active Duel & 4v1 Gauntlet AI!
            let mut moving_duel = false;
            if combat_ai
                && !rising
                && e.stun_s <= 0.0
                && e.stagger_s <= 0.0
                && e.guard_broken_s <= 0.0
                && e.knockback_s <= 0.0
                && e.evade_anim_s <= 0.0
            {
                if e.blocking_s > 0.0 {
                    let gclips: &[&str] = if e.armed {
                        &["rk_ls_guard", "g2r3", e.idle_clip, "g2r1"]
                    } else {
                        &["rk_ua_guard", "rk_stance_unarmed", e.idle_clip, "g8r1"]
                    };
                    set_enemy_animation_snappy(scene, e.instance, gclips, 0.14);
                } else if let Some(mut atk) = e.duel_attack {
                    atk.elapsed_s += dt;
                    match atk.kind {
                        DuelAttackKind::LightCombo => {
                            // Relentless 3-hit combo chains! (Makashi lunges forward cleanly on windup!)
                            let (t1, t2, t3, t_end, base_dmg, cd_lo, cd_hi) = match e.archetype {
                                EnemyArchetype::EchaniMaster => (0.32, 0.64, 0.98, 1.28, 18, 0.26, 0.44),
                                EnemyArchetype::MakashiDuelist => (0.34, 0.70, 1.06, 1.36, 23, 0.30, 0.48),
                                _ => (0.36, 0.74, 1.12, 1.42, 22, 0.28, 0.50),
                            };
                            // Subtle forward lunge step during attack windup if player backed up slightly!
                            if dist > 2.20 && dist < 4.5 && atk.elapsed_s < t3 {
                                let dir = to_player / dist;
                                let lunge_spd = if e.archetype == EnemyArchetype::MakashiDuelist { 3.6 } else { 2.8 };
                                e.pos = clamp_move_crossing_room_seams(
                                    e.pos,
                                    Vec3::new(dir.x * lunge_spd * dt, dir.y * lunge_spd * dt, 0.0),
                                    0.42,
                                    &self.walkmesh,
                                    &|x, y| self.walkmesh.ground_height(x, y),
                                );
                            }
                            let reach = if e.archetype == EnemyArchetype::MakashiDuelist { 3.05 } else { 2.85 };
                            if atk.hits_fired == 0 && atk.elapsed_s >= t1 {
                                atk.hits_fired = 1;
                                if dist <= reach {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg,
                                            unblockable: false,
                                            is_force: false,
                                        });
                                    }
                                }
                            } else if atk.hits_fired == 1 && atk.elapsed_s >= t2 {
                                atk.hits_fired = 2;
                                // Swap to second combo clip for readable 3-hit cadence!
                                let c2: &[&str] = match e.archetype {
                                    EnemyArchetype::MakashiDuelist => &["rk_mak_l2", "rk_ls_l2", e.attack_clip],
                                    EnemyArchetype::EchaniMaster => &["rk_cross", "rk_elbow", e.attack_clip],
                                    _ => &["rk_juyo_flurry", "rk_ls_l2", e.attack_clip],
                                };
                                set_enemy_animation_snappy(scene, e.instance, c2, 0.10);
                                if dist <= reach + 0.10 {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg,
                                            unblockable: false,
                                            is_force: false,
                                        });
                                    }
                                }
                            } else if atk.hits_fired == 2 && atk.elapsed_s >= t3 {
                                atk.hits_fired = 3;
                                let c3: &[&str] = match e.archetype {
                                    EnemyArchetype::MakashiDuelist => &["rk_ls_hvy_thrust", "rk_mak_l1", e.attack_clip],
                                    EnemyArchetype::EchaniMaster => &["rk_knee", "rk_roundhouse", e.attack_clip],
                                    _ => &["rk_ls_l3", "rk_ls_l4", e.attack_clip],
                                };
                                set_enemy_animation_snappy(scene, e.instance, c3, 0.10);
                                if dist <= reach + 0.15 {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg: base_dmg + 4,
                                            unblockable: false,
                                            is_force: false,
                                        });
                                    }
                                }
                            }
                            if atk.elapsed_s >= t_end {
                                e.duel_attack = None;
                                e.duel_cooldown_s = if e.attack_counter % 2 == 0 { cd_lo } else { cd_hi };
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                        DuelAttackKind::CounterRiposte => {
                            // Sharp fast 0.38s punish after blocking player light hits!
                            if atk.hits_fired == 0 && atk.elapsed_s >= 0.38 {
                                atk.hits_fired = 1;
                                if dist <= 3.05 {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg: if e.archetype == EnemyArchetype::MakashiDuelist { 28 } else { 24 },
                                            unblockable: false,
                                            is_force: false,
                                        });
                                    }
                                }
                            }
                            if atk.elapsed_s >= 0.72 {
                                e.duel_attack = None;
                                e.duel_cooldown_s = 0.42;
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                        DuelAttackKind::UnblockableHeavy => {
                            // Fiery crimson hyper-armor Unblockable Falling Cleave (`2062` telegraph)!
                            if !atk.telegraph_vfx_fired {
                                atk.telegraph_vfx_fired = true;
                                e.telegraph_vfx_active = true;
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: UNBLOCKABLE_TELEGRAPH_VFX,
                                    once: false,
                                    on: On::Instance(e.instance),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: 4004,
                                    once: true,
                                    on: On::Instance(e.instance),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                            }
                            if atk.hits_fired == 0 && atk.elapsed_s >= 0.68 {
                                atk.hits_fired = 1;
                                clear_enemy_telegraph_vfx(scene, e);
                                if dist <= 3.20 {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg: if e.armed { 46 } else { 40 },
                                            unblockable: true,
                                            is_force: false,
                                        });
                                    }
                                }
                            }
                            if atk.elapsed_s >= 1.24 {
                                e.duel_attack = None;
                                clear_enemy_telegraph_vfx(scene, e);
                                e.duel_cooldown_s = 0.56;
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                        DuelAttackKind::ForceShock => {
                            if !atk.telegraph_vfx_fired {
                                atk.telegraph_vfx_fired = true;
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: 4037,
                                    once: true,
                                    on: On::Instance(e.instance),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                            }
                            if atk.hits_fired == 0 && atk.elapsed_s >= 0.65 {
                                atk.hits_fired = 1;
                                if let Some(p_inst) = player_inst {
                                    let _ = scene.add_visual_effect(&VfxRequest {
                                        visual: 2066,
                                        once: false,
                                        on: On::Instance(p_inst),
                                        other: Some(e.instance),
                                        source_flag: 3,
                                        target_flag: 0,
                                        size: None,
                                    });
                                    self.sith_shock_vfx_s = 0.45;
                                }
                                if dist <= 7.5 {
                                    if player_invuln {
                                        perfect_evade = true;
                                    } else {
                                        incoming_strikes.push(IncomingEnemyStrike {
                                            enemy_idx: idx,
                                            base_dmg: 26,
                                            unblockable: false,
                                            is_force: true,
                                        });
                                    }
                                }
                            }
                            if atk.elapsed_s >= 1.10 {
                                e.duel_attack = None;
                                e.duel_cooldown_s = 0.62;
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                        DuelAttackKind::RapidShotBurst => {
                            // Mandalorian Gunslinger 3-bolt Rapid Shot burst at 0.30s, 0.56s, 0.82s!
                            let muzzle = e.pos
                                + Vec3::new(e.facing.cos() * 0.65, e.facing.sin() * 0.65, 1.28);
                            let aim_target = player_pos + Vec3::Z * 1.15;
                            let fire_times = [0.30f32, 0.56, 0.82];
                            if (atk.hits_fired as usize) < fire_times.len()
                                && atk.elapsed_s >= fire_times[atk.hits_fired as usize]
                            {
                                atk.hits_fired += 1;
                                pending_bolts.push(PendingBoltSpawn {
                                    shooter_idx: idx,
                                    from: muzzle,
                                    target: aim_target,
                                    base_dmg: 16,
                                    unblockable: false,
                                });
                            }
                            if atk.elapsed_s >= 1.12 {
                                e.duel_attack = None;
                                e.duel_cooldown_s = 0.95;
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g7r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                        DuelAttackKind::PowerBlast => {
                            // Mandalorian Gunslinger crimson-telegraphed Unblockable Power Blast (must B Evade!)
                            if !atk.telegraph_vfx_fired {
                                atk.telegraph_vfx_fired = true;
                                e.telegraph_vfx_active = true;
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: UNBLOCKABLE_TELEGRAPH_VFX,
                                    once: false,
                                    on: On::Instance(e.instance),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                                let _ = scene.add_visual_effect(&VfxRequest {
                                    visual: VFX_BLASTER_POWER_CHARGE,
                                    once: true,
                                    on: On::Instance(e.instance),
                                    other: None,
                                    source_flag: 0,
                                    target_flag: 0,
                                    size: None,
                                });
                            }
                            if atk.hits_fired == 0 && atk.elapsed_s >= 0.78 {
                                atk.hits_fired = 1;
                                clear_enemy_telegraph_vfx(scene, e);
                                let muzzle = e.pos
                                    + Vec3::new(e.facing.cos() * 0.65, e.facing.sin() * 0.65, 1.28);
                                pending_bolts.push(PendingBoltSpawn {
                                    shooter_idx: idx,
                                    from: muzzle,
                                    target: player_pos + Vec3::Z * 1.15,
                                    base_dmg: 38,
                                    unblockable: true,
                                });
                            }
                            if atk.elapsed_s >= 1.26 {
                                e.duel_attack = None;
                                clear_enemy_telegraph_vfx(scene, e);
                                e.duel_cooldown_s = 1.15;
                                set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g7r1", "pause1"], 0.16);
                            } else {
                                e.duel_attack = Some(atk);
                            }
                        }
                    }
                } else {
                    // Faster cooldown decay when punishing player recovery openings!
                    let cd_mult = if player_recovering { 1.45 } else { 1.0 };
                    e.duel_cooldown_s = (e.duel_cooldown_s - dt * cd_mult).max(0.0);
                    e.strafe_timer_s -= dt;
                    if e.strafe_timer_s <= 0.0 {
                        e.strafe_dir = -e.strafe_dir;
                        e.strafe_timer_s = 1.4 + (e.attack_counter % 3) as f32 * 0.25;
                    }

                    if e.archetype == EnemyArchetype::MandalorianGunslinger {
                        // RANGED SPECIALIST: maintain 5.5..9.5 m tactical spacing + fire Rapid Shot / Power Blast!
                        let dir = if dist > 1e-4 { to_player / dist } else { Vec2::X };
                        let tangent = Vec2::new(-dir.y, dir.x) * e.strafe_dir;
                        if dist < 5.0 {
                            // Kite back & strafe at 3.6 m/s to hold optimal blaster range!
                            let move_dir = (-dir * 0.85 + tangent * 0.55).normalize_or_zero();
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(move_dir.x * 3.6 * dt, move_dir.y * 3.6 * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["run", "walk", e.idle_clip], 0.16);
                        } else if dist > 9.8 && dist < 18.0 {
                            let move_dir = (dir + tangent * 0.25).normalize_or_zero();
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(move_dir.x * 3.8 * dt, move_dir.y * 3.8 * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["run", "walk", e.idle_clip], 0.16);
                        } else if e.duel_cooldown_s <= 0.0 && active_ranged_tokens < 1 && dist <= 13.0 {
                            active_ranged_tokens += 1;
                            e.attack_counter += 1;
                            let kind = if e.attack_counter % 3 == 0 {
                                DuelAttackKind::PowerBlast
                            } else {
                                DuelAttackKind::RapidShotBurst
                            };
                            e.duel_attack = Some(ActiveDuelAttack {
                                kind,
                                elapsed_s: 0.0,
                                hits_fired: 0,
                                telegraph_vfx_fired: false,
                            });
                            let anims: &[&str] = if kind == DuelAttackKind::PowerBlast {
                                &["b7a2", "b7a1", e.attack_clip, e.idle_clip]
                            } else {
                                &["b7a1", "b7a3", e.attack_clip, e.idle_clip]
                            };
                            set_enemy_animation_snappy(scene, e.instance, anims, 0.10);
                        } else {
                            // Tactical lateral strafe at 2.1 m/s while lining up next burst!
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(tangent.x * 2.1 * dt, tangent.y * 2.1 * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["walk", e.idle_clip], 0.16);
                        }
                    } else {
                        // MELEE ARCHETYPES (Sith Marauder, Echani Master, Makashi Duelist):
                        // Up to 2 melee attackers hold active tokens simultaneously; 3rd circles aggressively at 3.2 m!
                        let has_token = active_melee_tokens < 2;
                        let approach_spd = match e.archetype {
                            EnemyArchetype::EchaniMaster => 4.7,
                            EnemyArchetype::SithMarauder => 4.8,
                            EnemyArchetype::MakashiDuelist => 4.5,
                            EnemyArchetype::MandalorianGunslinger => 3.8,
                        };
                        // Sith Marauder ranged Force Shock at 3.5..6.8 m!
                        if e.archetype == EnemyArchetype::SithMarauder
                            && has_token
                            && e.duel_cooldown_s <= 0.0
                            && (3.5..=6.8).contains(&dist)
                            && e.attack_counter % 4 == 2
                        {
                            active_melee_tokens += 1;
                            e.attack_counter += 1;
                            e.duel_attack = Some(ActiveDuelAttack {
                                kind: DuelAttackKind::ForceShock,
                                elapsed_s: 0.0,
                                hits_fired: 0,
                                telegraph_vfx_fired: false,
                            });
                            set_enemy_animation_snappy(scene, e.instance, &["rk_force_light", "castout2", "castout1", e.attack_clip], 0.12);
                        } else if !has_token {
                            // 3rd melee circles aggressively at 3.2 m ready to pounce the millisecond a token opens!
                            let dir = if dist > 1e-4 { to_player / dist } else { Vec2::X };
                            let tangent = Vec2::new(-dir.y, dir.x) * e.strafe_dir;
                            let radial_bias = ((dist - 3.2) * 0.7).clamp(-1.0, 1.0);
                            let move_dir = (tangent + dir * radial_bias).normalize_or_zero();
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(move_dir.x * 2.85 * dt, move_dir.y * 2.85 * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["run", "walk", e.idle_clip], 0.16);
                        } else if dist > 2.55 && dist < 16.0 {
                            // Aggressive 4.5–4.8 m/s dash-close + flanking arc whenever player backsteps away!
                            let dir = to_player / dist;
                            let flank_bias = if e.archetype == EnemyArchetype::EchaniMaster { 0.35 } else { 0.22 };
                            let tangent = Vec2::new(-dir.y, dir.x) * e.strafe_dir * flank_bias;
                            let move_dir = (dir + tangent).normalize_or_zero();
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(move_dir.x * approach_spd * dt, move_dir.y * approach_spd * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["run", "walk", e.idle_clip], 0.14);
                        } else if e.duel_cooldown_s <= 0.0 && dist <= 2.90 {
                            active_melee_tokens += 1;
                            e.attack_counter += 1;
                            let kind = if e.attack_counter % 3 == 0 {
                                DuelAttackKind::UnblockableHeavy
                            } else {
                                DuelAttackKind::LightCombo
                            };
                            e.duel_attack = Some(ActiveDuelAttack {
                                kind,
                                elapsed_s: 0.0,
                                hits_fired: 0,
                                telegraph_vfx_fired: false,
                            });
                            let anims: &[&str] = match (kind, e.archetype) {
                                (DuelAttackKind::UnblockableHeavy, EnemyArchetype::SithMarauder) => &["rk_djm_hvy", "rk_ls_hvy_cleave", e.attack_clip, "g2a1"],
                                (DuelAttackKind::UnblockableHeavy, EnemyArchetype::MakashiDuelist) => &["rk_mak_heartpiercer", "rk_ls_hvy_thrust", "rk_ls_hvy_cleave", e.attack_clip],
                                (DuelAttackKind::UnblockableHeavy, _) => &["rk_roundhouse", "rk_knee", e.attack_clip, "g8a1"],
                                (_, EnemyArchetype::MakashiDuelist) => &["rk_mak_l1", "rk_ls_l1", e.attack_clip, "g2a1"],
                                (_, EnemyArchetype::EchaniMaster) => &["rk_ua_palm", "rk_jab", e.attack_clip, "g8a1"],
                                _ => &["rk_ls_l1", e.attack_clip, "g2a1"],
                            };
                            set_enemy_animation_snappy(scene, e.instance, anims, 0.10);
                        } else if dist <= 3.8 && dist > 1.68 {
                            // Tight aggressive lateral strafe while brief cooldown ticks!
                            let dir = to_player / dist;
                            let tangent = Vec2::new(-dir.y, dir.x) * e.strafe_dir;
                            let strafe_spd = if e.archetype == EnemyArchetype::EchaniMaster { 2.65 } else { 2.15 };
                            e.pos = clamp_move_crossing_room_seams(
                                e.pos,
                                Vec3::new(tangent.x * strafe_spd * dt, tangent.y * strafe_spd * dt, 0.0),
                                0.42,
                                &self.walkmesh,
                                &|x, y| self.walkmesh.ground_height(x, y),
                            );
                            moving_duel = true;
                            set_enemy_animation_snappy(scene, e.instance, &["walk", e.idle_clip], 0.14);
                        }
                    }
                }
            }
            if !rising {
                if let Some(spec) = select_enemy_status_spec(
                    e.knockback_flinch_s,
                    e.lightning_beam_s,
                    e.guard_broken_s,
                    e.stun_s,
                    e.flinch_clip,
                ) {
                    set_enemy_animation_snappy_ex(
                        scene,
                        e.instance,
                        &spec.anims,
                        spec.max_transition,
                        spec.hold_end,
                        spec.rate,
                        true,
                    );
                } else if !moving_duel && e.duel_attack.is_none() && e.blocking_s <= 0.0 && e.evade_anim_s <= 0.0 {
                    set_enemy_animation_snappy(scene, e.instance, &[e.idle_clip, "g2r1", "pause1"], 0.18);
                }
            }

            // Enforce walkmesh-clamped personal-space capsule EXCEPT while player is airborne mid-Vault!
            if !player_vault_airborne {
                let max_push = (dt * 9.0).max(0.24);
                let living_sep = if matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle) {
                    SPARRING_MIN_SEP_UNARMED_M
                } else {
                    SPARRING_MIN_SEP_M
                };
                e.pos = enforce_personal_space(
                    e.pos,
                    player_pos,
                    play.player.facing,
                    living_sep,
                    max_push,
                    &self.walkmesh,
                    |x, y| self.walkmesh.ground_height(x, y),
                );
            }

            // Apply stun electric micro-shake or coordinated hitstop shake.
            let shake = if e.stun_s > 0.0 {
                let s = (scene.time * 55.0).sin() * 0.045;
                Vec3::new(s, (scene.time * 41.0).cos() * 0.035, 0.0)
            } else {
                self.shared_hitstop.defender_shake_offset((e.instance as ActorId) + 100)
            };
            scene.set_transform(e.instance, e.pos + shake, e.facing - std::f32::consts::FRAC_PI_2);
        }

        for pb in pending_bolts {
            self.spawn_blaster_bolt(pb.shooter_idx, pb.from, pb.target, pb.base_dmg, pb.unblockable, scene);
        }

        if perfect_evade {
            self.stats.fp = (self.stats.fp + 20.0).min(self.stats.max_fp);
            self.perfect_evade_slowmo_s = PERFECT_EVADE_SLOWMO_DURATION_S;
            self.guaranteed_counter_crit_s = 2.4;
            self.show_banner("PERFECT EVADE!  (0.35X FOCUS | +20 FP | CRIT READY)", 1.5);
            self.queue_rumble(0.25, 0.55, 85);
            println!("redeemed: PERFECT EVADE! (0.35x bullet-time 0.38s, +20 FP, guaranteed counter crit)");
        }

        // Resolve all incoming enemy hits against Player Guard, Perfect Parry, Force Saves & Cast Interruption!
        for strike in incoming_strikes {
            let e_idx = strike.enemy_idx;
            let vs_primary = locked_idx == Some(e_idx);

            // 1. PERFECT PARRY check (`LT` pressed within 0.22s, or 0.30s in Form III Soresu!)
            if !strike.unblockable
                && !strike.is_force
                && self.guard_active
                && self.guard_press_age_s <= parry_window_s
            {
                let e_inst = self.enemies[e_idx].instance;
                let e_pos = self.enemies[e_idx].pos;
                let dir = (e_pos - player_pos).normalize_or_zero();
                self.shared_hitstop.trigger_impact_ms(
                    PLAYER_ACTOR_ID,
                    (e_inst as ActorId) + 100,
                    HitstopKind::Parry,
                    95,
                    Some(dir),
                );
                // Break enemy poise immediately and drop them visibly onto their knees!
                self.enemies[e_idx].stagger_s = 1.6;
                self.enemies[e_idx].guard = 0.0;
                self.enemies[e_idx].guard_broken_s = 1.6;
                self.enemies[e_idx].duel_attack = None;
                clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
                let flinch = self.enemies[e_idx].flinch_clip;
                set_enemy_animation_snappy_ex(scene, e_inst, &["kneel", "horror", "choke", flinch], 0.08, true, 2.2, true);
                self.stats.fp = (self.stats.fp + 20.0).min(self.stats.max_fp);
                self.stop_guard_clip();
                // Play rk_ls_parry (armed) or rk_jab (unarmed) cleanly on FullAction!
                let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
                let pclip = if armed {
                    ["rk_ls_parry", "rk_ls_l1", "g2p1"]
                        .into_iter()
                        .find(|c| self.catalog.get(c).is_some())
                        .unwrap_or("rk_ls_l1")
                } else {
                    ["rk_ua_guard", "rk_jab", "g8p1"]
                        .into_iter()
                        .find(|c| self.catalog.get(c).is_some())
                        .unwrap_or("rk_jab")
                };
                let plen = self.catalog.get(pclip).map_or(0.45, |m| m.length_s).min(0.55);
                self.controller.combo.reset_to_stance(&self.catalog);
                self.controller.pose_graph.play_with_options(
                    LayerSlot::FullAction,
                    ClipPlayback::new(pclip, false),
                    0.04,
                    None,
                    None,
                );
                self.special_clip = Some(SpecialClipState {
                    clip: pclip.to_string(),
                    display_name: "Perfect Parry!".to_string(),
                    cursor: HitCursor::new(pclip, plen, false),
                    is_heavy: false,
                });
                for vfx in [1015u16, 4004] {
                    let _ = scene.add_visual_effect(&VfxRequest {
                        visual: vfx,
                        once: true,
                        on: On::Point(player_pos + dir * 0.75 + Vec3::Z * 1.25),
                        other: None,
                        source_flag: 0,
                        target_flag: 0,
                        size: None,
                    });
                }
                if let Some(p_inst) = player_inst {
                    self.emit_impact_sound(scene, p_inst, Some(e_inst), true, true);
                }
                self.popups.push(DamagePopupHud {
                    world_pos: e_pos + Vec3::Z * 2.0,
                    text: "PARRY! POISE BROKEN".to_string(),
                    is_crit: true,
                    is_force: false,
                    is_heavy: false,
                    age_s: 0.0,
                    lifetime_s: 1.4,
                });
                self.show_banner("PERFECT PARRY!  (+20 FP | POISE BROKEN)", 1.6);
                self.queue_rumble(0.85, 0.95, 110);
                println!("redeemed: PERFECT PARRY! (95 ms hitstop, +20 FP, {} poise broken)", self.enemies[e_idx].name);
                continue;
            }

            // 2. Normal Held Guard vs Unblockable Guard Shatter vs Unblocked Hit!
            let guard_shattered = strike.unblockable && self.guard_active;
            let blocked_normal = !strike.unblockable && !strike.is_force && self.guard_active;
            if guard_shattered {
                self.guard_drive_held = false;
                self.stop_guard_clip();
                self.show_banner("GUARD SHATTERED!  EVADE [B] UNBLOCKABLES!", 1.5);
            }
            let dmg = self.stats.compute_incoming_damage(
                strike.base_dmg,
                active_form,
                vs_primary,
                strike.is_force,
                blocked_normal,
                strike.unblockable,
            );
            self.stats.hp = (self.stats.hp - dmg as f32).max(15.0);
            self.stats.out_of_combat_s = 0.0;

            // Cast Windup Interruption: an unblocked hit during the first 0.35s/0.38s of Force Storm / Wave / Lightning interrupts!
            if !blocked_normal
                && self.pending_force_cast.is_some_and(|c| c.interrupt_window_s > 0.0)
            {
                self.pending_force_cast = None;
                self.cast_windup_interrupted = true;
                self.special_clip = None;
                self.stop_active_lightning_beams(scene, player_inst);
                if self.saber_hidden_for_cast {
                    self.saber_reignite_delay_s = SABER_POST_CAST_REIGNITE_DELAY_S;
                    self.saber_trail_suppress_s = self.saber_trail_suppress_s.max(0.45);
                }
                self.controller.pose_graph.stop(LayerSlot::FullAction, 0.08);
                self.show_banner("CAST INTERRUPTED!", 1.4);
                println!("redeemed: Force cast wind-up interrupted by {}!", self.enemies[e_idx].name);
            }

            let popup_txt = if guard_shattered {
                format!("SHATTER -{dmg}")
            } else if blocked_normal {
                format!("GUARD -{dmg}")
            } else {
                format!("-{dmg}")
            };
            self.popups.push(DamagePopupHud {
                world_pos: player_pos + Vec3::Z * 1.85,
                text: popup_txt,
                is_crit: guard_shattered,
                is_force: strike.is_force,
                is_heavy: strike.unblockable,
                age_s: 0.0,
                lifetime_s: 1.15,
            });
            self.spawn_impact_sparks(scene, player_pos + Vec3::Z * 1.15, blocked_normal);
            if let Some(p_inst) = player_inst {
                self.emit_impact_sound(scene, p_inst, Some(self.enemies[e_idx].instance), strike.unblockable, blocked_normal);
            }
            self.queue_rumble(if blocked_normal { 0.25 } else { 0.60 }, if blocked_normal { 0.35 } else { 0.75 }, 85);
        }
    }

    fn post_play_frame_inner(
        &mut self,
        dt: f32,
        paused: bool,
        _raw_input: Vec2,
        scene: &mut Scene,
        play: &mut Play,
        mut pad: Option<&mut (dyn Pad + 'static)>,
    ) -> Option<String> {
        // Restore snapshotted saber trails during hitstop freeze, OR clear stray saber trails on
        // all non-attack frames (stance, locomotion, form switches, re-ignition, guard, evades, wheel)
        // so non-attack pose snaps NEVER paint white flash smears across the screen!
        if !self.saber_trail_snapshot.is_empty() {
            for (idx, trail) in self.saber_trail_snapshot.drain(..) {
                if let Some(blade) = scene.sabers.blades.get_mut(idx) {
                    blade.trail = trail;
                }
            }
        } else if !self.should_emit_player_saber_trail()
            && let Some(saber_inst) = self.saber_instance
        {
            clear_saber_trails(scene, saber_inst);
        }

        // Also keep sparring enemy sabers crisp (no stray smears when knocked back, guard-broken,
        // electrocuted, respawning, idling, or paused in Style Wheel bullet-time).
        for e in &self.enemies {
            if e.armed && let Some(si) = e.saber_instance {
                let enemy_swinging = e.is_alive()
                    && e.duel_attack.is_some()
                    && e.guard_broken_s <= 0.0
                    && e.stun_s <= 0.0
                    && e.knockback_s <= 0.0
                    && !self.wheel.open;
                if !enemy_swinging {
                    clear_saber_trails(scene, si);
                }
            }
        }

        // Evaluate real 3D swept lightsaber blade & unarmed limb hitboxes directly against live
        // enemy skeleton hurtboxes (Head, Torso, Legs, Active Guard Blade) now that `scene.update`
        // has refreshed every bone & saber world transform for the current frame!
        self.step_swept_hitboxes(dt, paused, scene, play);

        // Deflect walking/running/combat settle cleanly outside living enemy torsos (`1.25 m` saber / `0.86 m` unarmed)
        // and defeated prone corpses (`1.75 m`) on EVERY tick — EXCEPT while airborne mid-Vault (`0.12..=0.78`)!
        if !self.enemies.is_empty() && !self.is_currently_vault_airborne() {
            let prev_pos = self.controller.position();
            let circles = self.enemy_separation_circles();
            let living_sep = self.current_living_min_sep();
            let clamped = clamp_player_against_enemies(
                play.player.pos,
                prev_pos,
                &circles,
                living_sep,
                CORPSE_MIN_SEP_M,
                &self.walkmesh,
                |x, y| self.walkmesh.ground_height(x, y),
            );
            if (clamped - play.player.pos).length_squared() > 1e-8 {
                play.player.pos = clamped;
                self.controller.set_position(clamped);
                if let Some(p_inst) = play.instance {
                    scene.set_transform(
                        p_inst,
                        play.player.pos + play.shake_offset,
                        play.player.facing - std::f32::consts::FRAC_PI_2,
                    );
                }
            }
        }
        if !self.is_in_combat_action() {
            self.controller.set_position(play.player.pos);
            self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
        }

        // Apply subtle defender micro-shake on a struck non-sparring creature during hitstop.
        if let Some((target_inst, base_pos, mut rem)) = self.target_shake.take() {
            rem -= dt;
            if rem > 0.0
                && let Some(inst) = scene.instances.get_mut(target_inst)
            {
                let shake = self.shared_hitstop.defender_shake_offset((target_inst as ActorId) + 100);
                let facing = inst.placed.facing;
                scene.set_transform(target_inst, base_pos + shake, facing);
                self.target_shake = Some((target_inst, base_pos, rem));
            } else if let Some(inst) = scene.instances.get(target_inst) {
                let facing = inst.placed.facing;
                scene.set_transform(target_inst, base_pos, facing);
            }
        }

        // Drive tactile rumble timer on the connected controller.
        if let Some(pad) = pad.as_deref_mut() {
            if let Some((l, r, ms)) = self.pending_rumble.take() {
                pad.rumble(0.0, 0.0, 0);
                pad.rumble(l, r, ms);
                self.rumble_remaining_s = (ms as f32 / 1000.0).max(0.02);
            } else if self.rumble_remaining_s > 0.0 && !paused {
                self.rumble_remaining_s -= dt;
                if self.rumble_remaining_s <= 0.0 {
                    self.rumble_remaining_s = 0.0;
                    pad.rumble(0.0, 0.0, 0);
                }
            }
        } else {
            self.pending_rumble = None;
        }

        // Subtle window title telemetry suffix.
        let stance = self.current_stance_label();
        let clip = self.active_clip_name();
        let path = self.controller.combo.combo_path_tokens();
        let path_tag = if path.is_empty() { String::new() } else { format!(" [{path}]") };
        let iframe_tag = if self.controller.combo.is_invulnerable() { " [IFRAME]" } else { "" };
        let suffix = format!(
            " | [{stance}] {clip}{path_tag}{iframe_tag} | DEX {} ({:.2}m)",
            self.stats.effective_dex(),
            self.stats.dodge_distance_m()
        );
        if suffix != self.last_title {
            self.last_title = suffix.clone();
            Some(suffix)
        } else {
            None
        }
    }

    fn handle_fired_event(&mut self, ev: &FiredAnimEvent, scene: &mut Scene, play: &Play) {
        let Some(player_inst) = play.instance else { return };
        let lower = ev.raw.to_ascii_lowercase();
        if ev.is_hit() {
            let clip_name = self.active_clip_name().to_string();
            // Force cast clips apply their dedicated Force Push / Lightning / Buff effects directly
            // in `cast_force_power` and must never fire a spurious melee hit on their release event.
            if clip_name.starts_with("rk_force_") {
                return;
            }
            // Multi-hit spin/flurry clips (e.g. `hit:2` on `rk_juyo_spin` / `rk_ls_hvy_spin`) re-arm
            // already-struck targets so the second rotation cleaves cleanly without double-hitting on
            // single frames!
            if ev.hit_ordinal.is_some_and(|ord| ord >= 2) {
                self.active_sweep.hit_enemies.clear();
                self.active_sweep.hit_generic_instances.clear();
            }
            // If this clip has no `hit_on..hit_off` active sweep window (e.g. legacy vanilla clip),
            // open a short 110 ms physical sweep window around the discrete `"hit"` event so it still
            // uses authentic 3D blade/limb-to-capsule collision instead of a phantom distance cone!
            let has_explicit_window = self
                .special_clip
                .as_ref()
                .map_or(!self.controller.combo.active_hit_windows().is_empty(), |sp| {
                    !sp.cursor.active_hit_windows().is_empty()
                });
            if !has_explicit_window {
                self.active_sweep.fallback_hit_timer_s = self.active_sweep.fallback_hit_timer_s.max(0.11);
            }
        } else if lower == "swingshort" || lower == "swinglong" || lower == "swingtwirl" {
            let event = match lower.as_str() {
                "swinglong" => "SwingLong",
                "swingtwirl" => "SwingTwirl",
                _ => "SwingShort",
            };
            if let Some(obj_id) = scene.instances[player_inst].placed.object.map(|o| o.0) {
                let digit = (scene.rand.rand() as u32) % 3;
                tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Swing {
                    object: obj_id,
                    event,
                    digit,
                });
            }
        } else if ev.is_footstep() {
            let at = play.player.pos.to_array();
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                sound: "fs_stone_r1".to_string(),
                at,
                group: 12,
                pitch: 0.08,
            });
        }
    }

    /// Evaluates continuous 5-substep swept lightsaber blade & unarmed limb hitboxes against
    /// every living enemy's real skeleton hurtboxes (`Head`, `Torso`, `Legs`, `BladeClash`) during
    /// active `hit_on..hit_off` (or legacy fallback) windows. Supports multi-enemy cleaving and
    /// spawns impact/clash sparks at the exact 3D contact point!
    fn step_swept_hitboxes(&mut self, dt: f32, paused: bool, scene: &mut Scene, play: &Play) {
        let Some(player_inst) = play.instance else { return };
        if paused || self.shared_hitstop.is_frozen(PLAYER_ACTOR_ID) {
            return;
        }
        if self.active_sweep.fallback_hit_timer_s > 0.0 {
            self.active_sweep.fallback_hit_timer_s = (self.active_sweep.fallback_hit_timer_s - dt).max(0.0);
        }

        let clip_name = self.active_clip_name().to_string();
        let lower_clip = clip_name.to_ascii_lowercase();
        let non_attack = lower_clip.starts_with("rk_force_")
            || lower_clip.contains("guard")
            || lower_clip.contains("parry")
            || lower_clip.contains("evade")
            || (!self.is_in_combat_action() && self.active_sweep.fallback_hit_timer_s <= 0.0);

        let active_window_id: Option<u16> = if non_attack {
            None
        } else if let Some(sp) = self.special_clip.as_ref() {
            sp.cursor
                .active_hit_windows()
                .first()
                .copied()
                .or_else(|| (self.active_sweep.fallback_hit_timer_s > 0.0).then_some(u16::MAX))
        } else {
            self.controller
                .combo
                .active_hit_windows()
                .first()
                .copied()
                .or_else(|| (self.active_sweep.fallback_hit_timer_s > 0.0).then_some(u16::MAX))
        };

        let wield = self.controller.combo.wield();
        let armed = !matches!(wield, WeaponWield::Unarmed | WeaponWield::UnarmedStyle);
        let cur_segments: Vec<(Vec3, Vec3, f32)> = if non_attack {
            Vec::new()
        } else if armed {
            if !effective_saber_blade_on(wield, self.saber_ignited, self.saber_hidden_for_cast) {
                Vec::new()
            } else {
                saber_blade_segment_world(scene, player_inst, self.saber_instance, 0.13)
                    .into_iter()
                    .collect()
            }
        } else {
            unarmed_limb_segments_world(scene, player_inst, &clip_name)
        };

        let combo_step_tag = self.controller.combo.combo_step().unwrap_or(99);
        let clip_key = format!("{lower_clip}#{combo_step_tag}");

        let Some(window_id) = active_window_id else {
            if std::env::var_os("TSL_SWEEP_DEBUG").is_some() && !non_attack {
                println!(
                    "SWEEP_DBG[{clip_name}]: NO active window (fallback={:.3}, phase={:?}, t={:.3}/{:.3})",
                    self.active_sweep.fallback_hit_timer_s,
                    self.controller.combo.phase(),
                    self.controller.combo.hit_cursor().clip_time_s(),
                    self.controller.combo.hit_cursor().clip_length_s(),
                );
            }
            if !self.active_sweep.prev_segments.is_empty() || !self.active_sweep.hit_enemies.is_empty() {
                self.active_sweep.clip_key.clear();
                self.active_sweep.window_id = 0;
                self.active_sweep.prev_segments.clear();
                self.active_sweep.hit_enemies.clear();
                self.active_sweep.hit_generic_instances.clear();
            }
            if !non_attack && !cur_segments.is_empty() {
                self.active_sweep.last_frame_clip_key = clip_key;
                self.active_sweep.last_frame_segments = cur_segments;
            } else {
                self.active_sweep.last_frame_clip_key.clear();
                self.active_sweep.last_frame_segments.clear();
            }
            return;
        };

        if self.active_sweep.clip_key != clip_key || self.active_sweep.window_id != window_id {
            self.active_sweep.clip_key = clip_key.clone();
            self.active_sweep.window_id = window_id;
            // Seed entry sweep from the immediately preceding Windup frame of the SAME clip so
            // fast blade arcs crossing the target between f(hit_on - 1) and f(hit_on) never tunnel!
            if self.active_sweep.last_frame_clip_key == clip_key {
                self.active_sweep.prev_segments = self.active_sweep.last_frame_segments.clone();
            } else {
                self.active_sweep.prev_segments.clear();
            }
            self.active_sweep.hit_enemies.clear();
            self.active_sweep.hit_generic_instances.clear();
        }

        if cur_segments.is_empty() {
            if std::env::var_os("TSL_SWEEP_DEBUG").is_some() {
                println!("SWEEP_DBG[{clip_name}]: EMPTY cur_segments! armed={armed} saber={:?}", self.saber_instance);
            }
            return;
        }
        if std::env::var_os("TSL_SWEEP_DEBUG").is_some() {
            let (ca, cb, r) = cur_segments[0];
            let ppos = play.player.pos;
            let locked = self.locked_enemy.and_then(|i| self.enemies.get(i));
            if let Some(e) = locked {
                let h = enemy_hurtboxes_world(scene, e);
                let min_d = h.iter().map(|c| closest_points_segments(ca, cb, c.a, c.b).0.sqrt() - (r + c.radius)).fold(f32::INFINITY, f32::min);
                println!(
                    "SWEEP_DBG[{clip_name}] w={window_id} armed={armed} seg0=({:.2},{:.2},{:.2})->({:.2},{:.2},{:.2}) p=({:.2},{:.2},{:.2}) e=({:.2},{:.2},{:.2}) dist2d={:.2} caps={} clearance={:.3}m",
                    ca.x, ca.y, ca.z, cb.x, cb.y, cb.z, ppos.x, ppos.y, ppos.z, e.pos.x, e.pos.y, e.pos.z,
                    (e.pos - ppos).truncate().length(), h.len(), min_d
                );
            }
        }

        let heavy = self.special_clip.as_ref().is_some_and(|s| s.is_heavy)
            || self.controller.combo.is_current_strike_heavy()
            || is_heavy_clip(&clip_name);

        let prev_segs = self.active_sweep.prev_segments.clone();
        let mut hits_to_apply: Vec<(usize, Vec3, HitZone)> = Vec::new();
        for (e_idx, enemy) in self.enemies.iter().enumerate() {
            if !enemy.is_alive() || self.active_sweep.hit_enemies.contains(&e_idx) {
                continue;
            }
            // Fast broadphase rejection before skeleton capsule checks.
            if (enemy.pos - play.player.pos).truncate().length_squared() > 3.6 * 3.6 {
                continue;
            }
            let hurtboxes = enemy_hurtboxes_world(scene, enemy);
            let mut best: Option<(Vec3, HitZone)> = None;
            for (seg_i, &(ca, cb, r)) in cur_segments.iter().enumerate() {
                let (pa, pb) = prev_segs
                    .get(seg_i)
                    .map_or((ca, cb), |&(a, b, _)| (a, b));
                if let Some((pt, zone)) = swept_segment_vs_capsules(pa, pb, ca, cb, r, &hurtboxes, 5) {
                    if zone == HitZone::BladeClash || best.is_none() {
                        best = Some((pt, zone));
                    }
                    if zone == HitZone::BladeClash {
                        break;
                    }
                }
            }
            if let Some((contact_pos, zone)) = best {
                hits_to_apply.push((e_idx, contact_pos, zone));
            }
        }

        for (e_idx, contact_pos, zone) in hits_to_apply {
            self.active_sweep.hit_enemies.push(e_idx);
            self.resolve_melee_hit_on_sparring_enemy(
                e_idx,
                contact_pos,
                zone,
                &clip_name,
                heavy,
                armed,
                scene,
                play,
            );
        }

        // Also test non-sparring ambient module creatures with the same real swept segments!
        let sparring_instances: Vec<(usize, bool)> =
            self.enemies.iter().map(|e| (e.instance, e.is_alive())).collect();
        let mut generic_hits: Vec<(usize, Vec3, Vec3)> = Vec::new();
        for (i, inst) in scene.instances.iter().enumerate() {
            if i == player_inst
                || self.active_sweep.hit_generic_instances.contains(&i)
                || is_excluded_generic_creature(i, &sparring_instances)
                || inst.attach.is_some()
                || inst.hidden
                || inst.placed.kind != ObjectKind::Creature
            {
                continue;
            }
            let pos = inst.base.w_axis.truncate();
            if (pos - play.player.pos).truncate().length_squared() > 3.4 * 3.4 {
                continue;
            }
            let caps = [HurtCapsule {
                a: pos + Vec3::Z * 0.22,
                b: pos + Vec3::Z * 1.65,
                radius: 0.34,
                zone: HitZone::Torso,
            }];
            for (seg_i, &(ca, cb, r)) in cur_segments.iter().enumerate() {
                let (pa, pb) = prev_segs.get(seg_i).map_or((ca, cb), |&(a, b, _)| (a, b));
                if let Some((contact, _)) = swept_segment_vs_capsules(pa, pb, ca, cb, r, &caps, 5) {
                    generic_hits.push((i, pos, contact));
                    break;
                }
            }
        }
        for (target_inst, target_pos, contact_pos) in generic_hits {
            self.active_sweep.hit_generic_instances.push(target_inst);
            let kind = if heavy { HitstopKind::HeavyHit } else { HitstopKind::LightHit };
            let dir = (target_pos - play.player.pos).normalize_or_zero();
            let target_actor = (target_inst as ActorId) + 100;
            let ms = self.shared_hitstop.trigger_impact(PLAYER_ACTOR_ID, target_actor, kind, Some(dir));
            self.target_shake = Some((target_inst, target_pos, (ms as f32 / 1000.0) + 0.05));
            self.spawn_impact_sparks(scene, contact_pos, false);
            scene.play_overlay(target_inst, "g2d1", 1.0, 1);
            self.emit_impact_sound(scene, player_inst, Some(target_inst), heavy, false);
            if heavy {
                self.queue_rumble(0.75, 0.90, 95);
            } else {
                self.queue_rumble(0.25, 0.35, 45);
            }
            println!("redeemed: SWEPT HIT on instance {target_inst} ({clip_name}, {ms} ms hitstop)");
        }

        self.active_sweep.last_frame_clip_key = clip_key;
        self.active_sweep.last_frame_segments = cur_segments.clone();
        self.active_sweep.prev_segments = cur_segments;
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_melee_hit_on_sparring_enemy(
        &mut self,
        e_idx: usize,
        contact_pos: Vec3,
        hit_zone: HitZone,
        clip_name: &str,
        heavy: bool,
        armed: bool,
        scene: &mut Scene,
        play: &Play,
    ) {
        let Some(player_inst) = play.instance else { return };
        let active_form = self.controller.combo.active_form();
        let form_mod = lightsaber_form_modifiers(active_form);

        let target_inst = self.enemies[e_idx].instance;
        let target_pos = self.enemies[e_idx].pos;
        let target_facing = self.enemies[e_idx].facing;
        let target_armed = self.enemies[e_idx].armed;
        let target_arch = self.enemies[e_idx].archetype;
        let dir = (target_pos - play.player.pos).normalize_or_zero();
        let target_actor = (target_inst as ActorId) + 100;

        let combo_depth = self.controller.combo.combo_depth();
        let is_neutral_heavy = self.controller.combo.is_neutral_heavy() || (combo_depth == 0 && heavy);
        let is_deep_finisher = self.controller.combo.is_deep_finisher();
        let (combo_dmg_mult, combo_crit_bonus) = combo_depth_scaling(combo_depth, is_neutral_heavy);
        let move_display_name = self.controller.combo.current_move_display_name();
        let flank_buff_active = self.flank_advantage_s > 0.0;
        let is_geom_flank = is_flanking_attack(play.player.pos, target_pos, target_facing);
        let is_flank = is_geom_flank || flank_buff_active;
        let enemy_blocking =
            (self.enemies[e_idx].blocking_s > 0.0 || hit_zone == HitZone::BladeClash)
                && !is_flank
                && self.enemies[e_idx].guard_broken_s <= 0.0;

        // V4 ECHANI MASTER ACTIVE LATERAL SIDESTEP EVADE:
        if target_arch == EnemyArchetype::EchaniMaster
            && self.sparring_mode.is_combat_ai_active()
            && is_neutral_heavy
            && !is_flank
            && self.enemies[e_idx].guard_broken_s <= 0.0
            && self.enemies[e_idx].stun_s <= 0.0
            && self.enemies[e_idx].stagger_s <= 0.0
            && self.enemies[e_idx].evade_cd_s <= 0.0
            && (scene.rand.rand() % 100) < 28
        {
            let perp = Vec2::new(-dir.y, dir.x) * self.enemies[e_idx].strafe_dir;
            self.enemies[e_idx].strafe_dir = -self.enemies[e_idx].strafe_dir;
            self.enemies[e_idx].evade_cd_s = 2.4;
            self.enemies[e_idx].evade_anim_s = 0.45;
            self.enemies[e_idx].duel_attack = None;
            clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
            let ev_pos = clamp_move_crossing_room_seams(
                target_pos,
                Vec3::new(perp.x * 1.45, perp.y * 1.45, 0.0),
                0.42,
                &self.walkmesh,
                &|x, y| self.walkmesh.ground_height(x, y),
            );
            self.enemies[e_idx].pos = ev_pos;
            scene.set_transform(target_inst, ev_pos, target_facing - std::f32::consts::FRAC_PI_2);
            let ev_clip = if self.enemies[e_idx].strafe_dir > 0.0 { "rk_evade_r" } else { "rk_evade_l" };
            set_enemy_animation_snappy(scene, target_inst, &[ev_clip, "g8r1"], 0.06);
            self.popups.push(DamagePopupHud {
                world_pos: ev_pos + Vec3::Z * 2.0,
                text: "EVADED!".to_string(),
                is_crit: false,
                is_force: false,
                is_heavy: false,
                age_s: 0.0,
                lifetime_s: 1.0,
            });
            println!("redeemed V4: ECHANI MASTER sidestepped neutral heavy!");
            return;
        }

        // CASE 1: Enemy is actively Blocking a frontal Light (`X`) strike -> clash sparks AT EXACT CONTACT POINT!
        if enemy_blocking && !heavy {
            let raw_dmg = self.stats.compute_melee_damage_v4(
                active_form,
                armed,
                false,
                target_armed,
                false,
                false,
                false,
                combo_dmg_mult,
            );
            let chip = ((raw_dmg as f32 * 0.15).round() as i32).max(2);
            let guard_drain = 25.0 * form_mod.guard_break_bonus;
            self.enemies[e_idx].guard = (self.enemies[e_idx].guard - guard_drain).max(0.0);
            self.enemies[e_idx].time_since_hit_s = 0.0;
            self.spawn_impact_sparks(scene, contact_pos, true);
            self.emit_impact_sound(scene, player_inst, Some(target_inst), false, true);

            if self.enemies[e_idx].guard <= 0.0 {
                self.enemies[e_idx].blocking_s = 0.0;
                self.enemies[e_idx].guard_broken_s = 1.8;
                self.enemies[e_idx].stagger_s = 1.8;
                self.enemies[e_idx].duel_attack = None;
                self.enemies[e_idx].blocked_light_streak = 0;
                self.enemies[e_idx].light_hits_taken_streak = 0;
                clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
                let flinch = self.enemies[e_idx].flinch_clip;
                set_enemy_animation_snappy_ex(scene, target_inst, &["kneel", "horror", "choke", flinch], 0.08, true, 2.2, true);
                self.shared_hitstop.trigger_impact_ms(PLAYER_ACTOR_ID, target_actor, HitstopKind::HeavyHit, 95, Some(dir));
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1015,
                    once: true,
                    on: On::Point(contact_pos),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
                self.show_banner("GUARD BROKEN!  (1.45X PUNISH WINDOW)", 1.6);
                self.damage_enemy(e_idx, chip, false, false, false, "GUARD BREAK", scene, play.player.pos, play.player.facing);
            } else {
                self.shared_hitstop.trigger_impact(PLAYER_ACTOR_ID, target_actor, HitstopKind::Block, Some(dir));
                self.enemies[e_idx].blocked_light_streak += 1;
                self.damage_enemy(e_idx, chip, false, false, false, "BLOCKED!", scene, play.player.pos, play.player.facing);
                self.queue_rumble(0.22, 0.30, 45);
                let riposte_thresh = if target_arch == EnemyArchetype::MakashiDuelist { 1 } else { 2 };
                if self.sparring_mode.is_combat_ai_active()
                    && self.enemies[e_idx].blocked_light_streak >= riposte_thresh
                {
                    self.enemies[e_idx].blocked_light_streak = 0;
                    self.enemies[e_idx].blocking_s = 0.0;
                    self.enemies[e_idx].duel_attack = Some(ActiveDuelAttack {
                        kind: DuelAttackKind::CounterRiposte,
                        elapsed_s: 0.0,
                        hits_fired: 0,
                        telegraph_vfx_fired: false,
                    });
                    let anim = match target_arch {
                        EnemyArchetype::MakashiDuelist => "rk_mak_l2",
                        _ if target_armed => "rk_ls_l2",
                        _ => "rk_cross",
                    };
                    set_enemy_animation_snappy(scene, target_inst, &[anim, self.enemies[e_idx].attack_clip, "g2a1"], 0.10);
                    self.show_banner("ENEMY COUNTER-RIPOSTE!  GUARD [LT] / EVADE [B]", 1.3);
                    println!("redeemed V4: {} blocked light hit -> COUNTER-RIPOSTE!", self.enemies[e_idx].name);
                }
            }
            return;
        }

        // CASE 2: Unblocked / Heavy Guard-Breaker / Flank / Deep-Combo Finisher / Guard-Broken Punish!
        let broke_guard_now = enemy_blocking && heavy;
        let was_guard_broken = self.enemies[e_idx].guard_broken_s > 0.0;
        let crit_roll = (scene.rand.rand() % 100) as f32 / 100.0;
        let forced_crit = self.guaranteed_counter_crit_s > 0.0;
        if forced_crit {
            self.guaranteed_counter_crit_s = 0.0;
        }
        let eff_crit_chance = self
            .stats
            .effective_crit_chance_v4(active_form, combo_crit_bonus, flank_buff_active);
        let is_crit = forced_crit || crit_roll < eff_crit_chance;
        let dmg = self.stats.compute_melee_damage_v4(
            active_form,
            armed,
            heavy,
            target_armed,
            is_crit,
            was_guard_broken,
            is_flank,
            combo_dmg_mult,
        );

        let base_poise = if broke_guard_now {
            self.enemies[e_idx].guard
        } else if heavy {
            42.0 * form_mod.guard_break_bonus
        } else {
            12.0 * form_mod.guard_break_bonus
        };
        let poise_drain = base_poise + if is_deep_finisher { 65.0 } else { 0.0 };
        if !was_guard_broken {
            self.enemies[e_idx].guard = (self.enemies[e_idx].guard - poise_drain).max(0.0);
        }
        let triggered_guard_break = broke_guard_now || (!was_guard_broken && self.enemies[e_idx].guard <= 0.0);

        let ms = if is_deep_finisher {
            if triggered_guard_break {
                self.enemies[e_idx].blocking_s = 0.0;
                self.enemies[e_idx].guard = 0.0;
                self.enemies[e_idx].guard_broken_s = 2.0;
                self.enemies[e_idx].stagger_s = 2.0;
                self.enemies[e_idx].duel_attack = None;
                self.enemies[e_idx].light_hits_taken_streak = 0;
                self.enemies[e_idx].blocked_light_streak = 0;
                clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
                let flinch = self.enemies[e_idx].flinch_clip;
                set_enemy_animation_snappy_ex(scene, target_inst, &["kneel", "horror", "choke", flinch], 0.08, true, 2.2, true);
                let _ = scene.add_visual_effect(&VfxRequest {
                    visual: 1015,
                    once: true,
                    on: On::Point(contact_pos),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size: None,
                });
            } else {
                self.enemies[e_idx].stagger_s = 0.95;
                self.enemies[e_idx].duel_attack = None;
                clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
            }
            self.enemies[e_idx].knockback_vel = Vec3::new(dir.x * 4.2, dir.y * 4.2, 0.0);
            self.enemies[e_idx].knockback_s = 0.28;
            self.show_banner(
                format!(
                    "{}{}  (-{dmg})",
                    move_display_name.to_ascii_uppercase(),
                    if is_crit { " CRIT!" } else { " FINISHER!" }
                ),
                1.8,
            );
            self.queue_rumble(0.85, 0.70, 120);
            self.shared_hitstop.trigger_impact_ms(PLAYER_ACTOR_ID, target_actor, HitstopKind::HeavyHit, 135, Some(dir))
        } else if triggered_guard_break {
            self.enemies[e_idx].blocking_s = 0.0;
            self.enemies[e_idx].guard = 0.0;
            self.enemies[e_idx].guard_broken_s = 1.8;
            self.enemies[e_idx].stagger_s = 1.8;
            self.enemies[e_idx].duel_attack = None;
            self.enemies[e_idx].light_hits_taken_streak = 0;
            self.enemies[e_idx].blocked_light_streak = 0;
            clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
            let flinch = self.enemies[e_idx].flinch_clip;
            set_enemy_animation_snappy_ex(scene, target_inst, &["kneel", "horror", "choke", flinch], 0.08, true, 2.2, true);
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 1015,
                once: true,
                on: On::Point(contact_pos),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: None,
            });
            self.show_banner("GUARD BROKEN!  (1.45X PUNISH WINDOW)", 1.6);
            self.queue_rumble(0.90, 1.0, 120);
            self.shared_hitstop.trigger_impact_ms(PLAYER_ACTOR_ID, target_actor, HitstopKind::HeavyHit, 95, Some(dir))
        } else {
            let kind = if heavy { HitstopKind::HeavyHit } else { HitstopKind::LightHit };
            if heavy {
                self.enemies[e_idx].stagger_s = 0.65;
                self.enemies[e_idx].duel_attack = None;
                self.enemies[e_idx].light_hits_taken_streak = 0;
                clear_enemy_telegraph_vfx(scene, &mut self.enemies[e_idx]);
                self.enemies[e_idx].knockback_vel = Vec3::new(dir.x * 2.8, dir.y * 2.8, 0.0);
                self.enemies[e_idx].knockback_s = 0.22;
                self.queue_rumble(0.75, 0.90, 95);
            } else {
                self.queue_rumble(0.28, 0.38, 48);
                let guard_thresh = if target_arch == EnemyArchetype::MakashiDuelist {
                    if self.enemies[e_idx].attack_counter % 2 == 0 { 1 } else { 2 }
                } else {
                    2
                };
                if self.sparring_mode.is_combat_ai_active()
                    && !was_guard_broken
                    && !target_arch.is_ranged()
                    && self.enemies[e_idx].stun_s <= 0.0
                    && !self.enemies[e_idx].has_crimson_hyper_armor()
                {
                    self.enemies[e_idx].light_hits_taken_streak += 1;
                    if self.enemies[e_idx].light_hits_taken_streak >= guard_thresh {
                        self.enemies[e_idx].light_hits_taken_streak = 0;
                        self.enemies[e_idx].blocked_light_streak = 0;
                        self.enemies[e_idx].blocking_s = 1.4;
                        self.enemies[e_idx].duel_attack = None;
                        self.popups.push(DamagePopupHud {
                            world_pos: target_pos + Vec3::Z * 2.15,
                            text: "GUARD UP! USE [Y]".to_string(),
                            is_crit: false,
                            is_force: true,
                            is_heavy: false,
                            age_s: 0.0,
                            lifetime_s: 1.1,
                        });
                    }
                }
            }
            self.shared_hitstop.trigger_impact(PLAYER_ACTOR_ID, target_actor, kind, Some(dir))
        };

        // Spawn blazing 3D ballistic contact sparks / plasma flash / Guard-Shatter ring strictly at exact 3D contact!
        let vfx_kind = if triggered_guard_break {
            ImpactVfxKind::GuardBreak
        } else if broke_guard_now || hit_zone == HitZone::BladeClash {
            ImpactVfxKind::BladeClash
        } else if !armed {
            if is_crit { ImpactVfxKind::SaberCrit } else { ImpactVfxKind::UnarmedHit }
        } else if is_crit || is_deep_finisher {
            ImpactVfxKind::SaberCrit
        } else {
            ImpactVfxKind::SaberHit
        };
        self.push_impact_burst(contact_pos, vfx_kind);
        self.spawn_impact_sparks(scene, contact_pos, broke_guard_now || hit_zone == HitZone::BladeClash);
        // Give even light/medium hits on armed foes crisp visible torso push-back recoil!
        if !triggered_guard_break && !heavy && !is_deep_finisher {
            self.enemies[e_idx].knockback_vel = Vec3::new(dir.x * 1.9, dir.y * 1.9, 0.0);
            self.enemies[e_idx].knockback_s = self.enemies[e_idx].knockback_s.max(0.14);
        }
        self.emit_impact_sound(scene, player_inst, Some(target_inst), heavy || is_deep_finisher, false);

        let finisher_prefix_owned = move_display_name.to_ascii_uppercase();
        let prefix = if is_deep_finisher {
            finisher_prefix_owned.as_str()
        } else if triggered_guard_break {
            "GUARD BREAK"
        } else if is_flank {
            "FLANK!"
        } else if was_guard_broken {
            "PUNISH"
        } else {
            ""
        };
        self.damage_enemy(
            e_idx,
            dmg,
            is_crit,
            false,
            heavy || is_deep_finisher,
            prefix,
            scene,
            play.player.pos,
            play.player.facing,
        );
        println!(
            "redeemed: SWEPT HIT {} [{hit_zone:?}] at ({:.2},{:.2},{:.2}) for {dmg}{}{} ({clip_name}, depth={combo_depth}, {ms} ms hitstop)",
            self.enemies[e_idx].name,
            contact_pos.x,
            contact_pos.y,
            contact_pos.z,
            if is_crit { " CRIT!" } else { "" },
            if is_deep_finisher {
                " [STEP-5 FINISHER]"
            } else if is_flank {
                " [FLANK]"
            } else if triggered_guard_break {
                " [GUARD BROKEN]"
            } else {
                ""
            }
        );
    }

    fn push_impact_burst(&mut self, origin: Vec3, kind: ImpactVfxKind) {
        self.vfx_seed_counter = self.vfx_seed_counter.wrapping_add(1);
        let lifetime_s = match kind {
            ImpactVfxKind::GuardBreak => 0.42,
            ImpactVfxKind::SaberCrit => 0.36,
            ImpactVfxKind::BladeClash => 0.34,
            ImpactVfxKind::SaberHit => 0.30,
            ImpactVfxKind::UnarmedHit => 0.28,
        };
        if self.impact_bursts.len() >= 16 {
            self.impact_bursts.remove(0);
        }
        self.impact_bursts.push(ImpactSparkBurstVfx {
            origin,
            kind,
            age_s: 0.0,
            lifetime_s,
            seed: self.vfx_seed_counter,
        });
    }

    fn spawn_impact_sparks(&mut self, scene: &mut Scene, at: Vec3, is_clash: bool) {
        let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
            && self.saber_ignited;
        if is_clash {
            self.push_impact_burst(at, ImpactVfxKind::BladeClash);
        }
        let row = if armed { 4004u16 } else { 4003u16 };
        let on = On::Point(at);
        let _ = scene.add_visual_effect(&VfxRequest {
            visual: row,
            once: true,
            on,
            other: None,
            source_flag: 0,
            target_flag: 0,
            size: Some(2),
        });
        // Pair crisp plasma spark burst (`2067` PLC_ESparkSm2, auto-cleaned after 0.28s) right at
        // exact 3D blade/limb contact point so impacts & clashes pop cleanly at 10-15 m scale!
        let _ = scene.add_visual_effect(&VfxRequest {
            visual: 2067,
            once: false,
            on,
            other: None,
            source_flag: 0,
            target_flag: 0,
            size: Some(2),
        });
        self.push_vfx_cleanup.push((on, 0.28));
        if is_clash || armed {
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 4003,
                once: true,
                on,
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: Some(2),
            });
        }
        if is_clash {
            let _ = scene.add_visual_effect(&VfxRequest {
                visual: 1017,
                once: true,
                on,
                other: None,
                source_flag: 0,
                target_flag: 0,
                size: Some(2),
            });
        }
    }

    fn emit_impact_sound(&self, scene: &mut Scene, attacker_inst: usize, target_inst: Option<usize>, heavy: bool, parry: bool) {
        let attacker_id = scene.instances[attacker_inst].placed.object.map_or(0, |o| o.0);
        let armed = !matches!(self.controller.combo.wield(), WeaponWield::Unarmed | WeaponWield::UnarmedStyle)
            && self.saber_ignited;
        if let Some(t_inst) = target_inst
            && let Some(target_id) = scene.instances[t_inst].placed.object.map(|o| o.0)
        {
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Hit(tsl_render::sound_calls::Hit {
                attacker: attacker_id,
                target: target_id,
                target_kind: ObjectKind::Creature,
                attack_kind: if armed { 1 } else { 7 },
                weapon_class: if armed { 2 } else { 8 },
                parry,
                digit: u32::from(heavy),
                force_shield: false,
            }));
        } else {
            let sound = if parry {
                "cb_ht_saber3"
            } else if armed {
                "cb_ht_saber1"
            } else {
                "cb_ht_flesh1"
            };
            let at = scene.instances[attacker_inst].base.w_axis.truncate().to_array();
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::OneShot {
                sound: sound.to_string(),
                at,
                group: 14,
                pitch: if parry { 0.12 } else { 0.05 },
            });
        }
    }

    fn handle_module_loaded(&mut self, scene: &mut Scene, play: &mut Play) {
        self.walkmesh = build_walkmesh_clamp(play);
        self.special_clip = None;
        self.pending_force_cast = None;
        self.cast_windup_interrupted = false;
        self.guard_clip_playing = false;
        self.perfect_evade_slowmo_s = 0.0;
        self.guaranteed_counter_crit_s = 0.0;
        self.saber_hidden_for_cast = false;
        self.saber_reignite_delay_s = 0.0;
        self.saber_trail_suppress_s = 0.25;
        self.speed_aura_active = false;
        self.open_lightning_beams.clear();
        self.push_vfx_cleanup.clear();
        self.whirlwind_vfx_cleanup.clear();
        self.sith_shock_vfx_s = 0.0;
        self.cam_yaw_override = None;
        self.pending_evade_vfx = false;
        self.evade_mid_vfx_s = None;
        self.evade_world_dir = None;
        self.active_vault = None;
        self.force_jump_cd = 0.0;
        self.flank_advantage_s = 0.0;
        self.blaster_bolt_pool.clear();
        self.active_bolts.clear();
        self.active_sweep.reset();
        self.target_shake = None;
        self.enemies.clear();
        self.locked_enemy = None;
        self.last_hit_enemy = None;
        self.popups.clear();
        configure_combat_camera(scene, play);
        if let Some(player_inst) = play.instance {
            self.player_cloth = RobeClothSim::from_model(&scene.instances[player_inst].model);
            self.player_ext_rig = ExtendedRigSolver::from_model(&scene.instances[player_inst].model);
            self.player_hilt_ik = TwoHandHiltLockIK::from_model(&scene.instances[player_inst].model);
            self.hilt_ik_weight = 0.0;
            self.saber_instance = find_right_hand_item(scene, player_inst);
            self.controller.set_position(play.player.pos);
            self.controller.set_facing_yaw(play.player.facing - std::f32::consts::FRAC_PI_2);
            self.sync_saber_visual(scene, player_inst);
            self.sync_player_audio_profile(scene, player_inst);
        } else {
            self.player_cloth = RobeClothSim::empty();
            self.player_ext_rig = ExtendedRigSolver::empty();
            self.player_hilt_ik = None;
            self.hilt_ik_weight = 0.0;
        }
    }
}

impl PlaytestHook for RedeemedPlaytest {
    fn menu_open(&self) -> bool {
        self.menu.open
    }

    fn captures_sticks(&self) -> bool {
        self.menu.open || self.wheel.open
    }

    fn time_scale(&self) -> f32 {
        if self.wheel.open && !self.menu.open {
            WHEEL_BULLET_TIME_SCALE
        } else if self.perfect_evade_slowmo_s > 0.0 && !self.menu.open {
            PERFECT_EVADE_TIME_SCALE
        } else {
            1.0
        }
    }

    fn on_pad(
        &mut self,
        pad_name: &str,
        pad_ids: Option<(u16, u16)>,
        frame: Option<&PadFrame>,
        scene: &mut Scene,
        mut play: Option<&mut Play>,
    ) -> bool {
        self.pad_connected = frame.is_some();
        if frame.is_some() {
            self.pad_name = display_controller_name(pad_name, pad_ids);
            self.pad_ids = pad_ids;
        }
        self.menu.set_controller_status(&self.pad_name, self.pad_connected);

        let Some(&now) = frame else {
            self.pad_prev = PadFrame::default();
            self.pad_live = None;
            self.rb_held = false;
            self.lb_held = false;
            self.menu.set_live_pad(None);
            return false;
        };
        let prev = self.pad_prev;
        self.pad_prev = now;
        self.pad_live = Some(now);
        self.menu.set_live_pad(Some(now));

        // 1. 4-Tab Overlay menu routing.
        if self.menu.open {
            let ev = self.menu.handle_pad_frame(&prev, &now);
            self.apply_menu_event(ev, play.as_deref_mut());
            return true;
        }

        // 2. Start / Menu opens the 4-Tab GTA VI–style Overlay.
        if self.controls.pad_bind(PadAction::ControlsMenu).just_pressed(&prev, &now) {
            self.wheel.open = false;
            self.menu.open_with(&self.controls);
            return true;
        }

        // 3. Free Camera toggle (`Back / View`).
        if self.controls.pad_bind(PadAction::FreeCamera).just_pressed(&prev, &now)
            && let Some(p) = play.as_mut()
        {
            p.driving = !p.driving;
            println!("redeemed: {}", if p.driving { "play camera" } else { "free camera" });
            return true;
        }

        let driving = play.as_ref().is_some_and(|p| p.driving);
        if !driving {
            return true;
        }

        // 4. HOLD LB -> Bullet-Time Radial Style Wheel (or Quick Tap LB -> Prev Form!).
        let lb_bind = self.controls.pad_bind(PadAction::FormPrev);
        let lb_down = lb_bind.is_down(&now);
        let lb_was = lb_bind.is_down(&prev);
        self.lb_held = lb_down;
        if lb_down {
            if !lb_was {
                self.lb_hold_s = 0.0;
                self.wheel.open_for(self.current_wheel_style());
            } else {
                self.lb_hold_s += 1.0 / 60.0;
            }
            // Aim with Right Stick first, else Left Stick (screen Y-down = -stick.y).
            let (rx, ry) = (now.right.0, -now.right.1);
            let (lx, ly) = (now.left.0, -now.left.1);
            if rx * rx + ry * ry > 0.09 {
                self.wheel.update_aim(rx, ry, 0.30);
            } else if lx * lx + ly * ly > 0.09 {
                self.wheel.update_aim(lx, ly, 0.30);
            }
            return true;
        } else if lb_was {
            let aimed = self.wheel.stick_aimed;
            let picked = self.wheel.close();
            if aimed || self.lb_hold_s >= 0.18 {
                self.apply_wheel_style(picked, scene, play.as_deref_mut());
            } else {
                // Quick tap LB (< 0.18s without stick aim) cycles to previous form cleanly!
                self.cycle_form(-1, scene, play.as_deref_mut());
            }
            self.lb_hold_s = 0.0;
        }

        // 5. HOLD RB + X/Y/A/B/LT -> 5 Castable Force Powers! (Quick tap RB without cast cycles next form).
        let rb_bind = self.controls.pad_bind(PadAction::FormNext);
        let rb_down = rb_bind.is_down(&now);
        let rb_was = rb_bind.is_down(&prev);
        self.rb_held = rb_down;
        if rb_down {
            if !rb_was {
                self.rb_hold_s = 0.0;
                self.rb_power_used = false;
            } else {
                self.rb_hold_s += 1.0 / 60.0;
            }
            if PadBind::X.just_pressed(&prev, &now) {
                self.rb_power_used = true;
                let _ = self.cast_force_power(ForcePower::Push, scene, play.as_deref_mut());
            } else if PadBind::Y.just_pressed(&prev, &now) {
                self.rb_power_used = true;
                let _ = self.cast_force_power(ForcePower::Lightning, scene, play.as_deref_mut());
            } else if PadBind::A.just_pressed(&prev, &now) {
                self.rb_power_used = true;
                let _ = self.cast_force_power(ForcePower::Speed, scene, play.as_deref_mut());
            } else if PadBind::B.just_pressed(&prev, &now) {
                self.rb_power_used = true;
                let _ = self.cast_force_power(ForcePower::Valor, scene, play.as_deref_mut());
            } else if PadBind::LT.just_pressed(&prev, &now) {
                self.rb_power_used = true;
                let _ = self.cast_force_power(ForcePower::Heal, scene, play.as_deref_mut());
            }
            return true;
        } else if rb_was {
            if !self.rb_power_used && self.rb_hold_s < 0.22 {
                self.cycle_form(1, scene, play.as_deref_mut());
            }
            self.rb_hold_s = 0.0;
            self.rb_power_used = false;
        }

        // 6. R3 Click -> Target Lock-On / Cycle!
        if PadBind::R3.just_pressed(&prev, &now) {
            self.cycle_target_lock(play.as_deref());
        }

        // 7. Active Guard & Perfect Parry (`LT` hold / tap within 0.22s, or 0.30s in Soresu!) + `LT + Y` Finisher.
        let guard_bind = self.controls.pad_bind(PadAction::GuardFocus);
        let guard_down = guard_bind.is_down(&now);
        let guard_was = guard_bind.is_down(&prev);
        self.guard_pad_held = guard_down;
        if guard_down && !guard_was {
            self.guard_press_age_s = 0.0;
            self.lt_hold_s = 0.0;
            self.lt_combo_used = false;
        } else if guard_down {
            self.lt_hold_s += 1.0 / 60.0;
        } else if guard_was {
            self.lt_hold_s = 0.0;
            self.lt_combo_used = false;
        }
        self.guard_active = self.guard_pad_held || self.guard_key_held || self.guard_drive_held;

        // 8. Heavy Attack (`Y`) — or `LT + Y` Finisher.
        if self.controls.pad_bind(PadAction::HeavyAttack).just_pressed(&prev, &now) {
            if guard_down {
                self.lt_combo_used = true;
                self.trigger_sweep_finisher(play.as_deref_mut());
            } else {
                self.trigger_heavy(play.as_deref_mut());
            }
        }

        // 9. Dedicated Sweep / Finisher (`L3`).
        if self.controls.pad_bind(PadAction::SweepFinisher).just_pressed(&prev, &now) {
            self.trigger_sweep_finisher(play.as_deref_mut());
        }

        // 10. Light Attack / Branching Combo (`X`).
        if self.controls.pad_bind(PadAction::LightAttack).just_pressed(&prev, &now) {
            self.trigger_light(play.as_deref_mut());
        }

        // 11. True 360° Camera-Relative Aimed Evade & Force-Jump Aerial Enemy-Vault (`B` + Left Stick)!
        if self.controls.pad_bind(PadAction::Evade).just_pressed(&prev, &now) {
            self.trigger_aimed_evade(Vec2::new(now.left.0, now.left.1), play.as_deref_mut());
        }

        // 12. Interact (`A` -> nearest door ahead).
        if self.controls.pad_bind(PadAction::Interact).just_pressed(&prev, &now)
            && let Some(p) = play.as_mut()
            && let Some(line) = p.use_door(scene)
        {
            println!("{line}");
        }

        // 13. Ignite / Sheathe Saber (`RT`).
        if self.controls.pad_bind(PadAction::IgniteSheathe).just_pressed(&prev, &now) {
            self.toggle_ignite_sheathe(scene, play.as_deref_mut());
        }

        // 14. D-Pad Left / Right cycle authentic KOTOR II Force Forms (None / Channel / Affinity / Potency / Mastery)!
        if PadBind::DPadLeft.just_pressed(&prev, &now) {
            self.cycle_force_form(-1, play.as_deref());
        } else if PadBind::DPadRight.just_pressed(&prev, &now) {
            self.cycle_force_form(1, play.as_deref());
        }

        // 15. D-Pad Down -> Toggle Unarmed Martial Arts <-> Lightsaber.
        if self.controls.pad_bind(PadAction::ToggleUnarmed).just_pressed(&prev, &now) {
            self.toggle_unarmed(scene, play.as_deref_mut());
        }

        // 16. D-Pad Up -> Cycle Sparring Arena Mode (TRAINING -> ACTIVE DUEL 2v1 -> GAUNTLET 4v1)!
        if self.controls.pad_bind(PadAction::HitstopPulse).just_pressed(&prev, &now) {
            self.toggle_sparring_mode(scene, play.as_deref());
        }

        true
    }

    fn on_key(
        &mut self,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        shift: bool,
        alt: bool,
        scene: &mut Scene,
        mut play: Option<&mut Play>,
    ) -> bool {
        // 1. 4-Tab Overlay menu owns all keyboard input cleanly while open.
        if self.menu.open {
            if pressed && !repeat {
                let menu_key = self.controls.key_bind(KeyAction::ControlsMenu);
                let ev = self.menu.handle_key(code, menu_key);
                self.apply_menu_event(ev, play.as_deref_mut());
            }
            return true;
        }

        // 2. Hold `V` on keyboard opens Bullet-Time Radial Style Wheel (release equips hovered style!).
        if code == KeyCode::KeyV {
            if pressed && !repeat && !self.v_wheel_held {
                self.v_wheel_held = true;
                self.wheel.open_for(self.current_wheel_style());
            } else if !pressed && self.v_wheel_held {
                self.v_wheel_held = false;
                let picked = self.wheel.close();
                self.apply_wheel_style(picked, scene, play.as_deref_mut());
            }
            return true;
        }

        // 2b. Track WASD hold states (non-consuming) for 360° keyboard evade / Force-Jump Vault aiming!
        match code {
            KeyCode::KeyW => self.held_wasd[0] = pressed,
            KeyCode::KeyS => self.held_wasd[1] = pressed,
            KeyCode::KeyA => self.held_wasd[2] = pressed,
            KeyCode::KeyD => self.held_wasd[3] = pressed,
            _ => {}
        }

        // 2c. Hold Left-Shift or Left-Alt activates Guard / Perfect Parry on keyboard!
        if matches!(code, KeyCode::ShiftLeft | KeyCode::AltLeft) {
            if pressed && !self.guard_key_held {
                self.guard_key_held = true;
                self.guard_press_age_s = 0.0;
                self.guard_active = true;
            } else if !pressed {
                self.guard_key_held = false;
                self.guard_active = self.guard_pad_held || self.guard_drive_held;
            }
            return false;
        }

        if !pressed || repeat {
            return false;
        }

        // 3. Tab or F1 opens the 4-Tab Overlay!
        let menu_key = self.controls.key_bind(KeyAction::ControlsMenu);
        if code == menu_key || code == KeyCode::F1 {
            self.wheel.open = false;
            self.menu.open_with(&self.controls);
            return true;
        }

        // 4. 5 Force Powers on F2..F6!
        match code {
            KeyCode::F2 => {
                let _ = self.cast_force_power(ForcePower::Push, scene, play.as_deref_mut());
                return true;
            }
            KeyCode::F3 => {
                let _ = self.cast_force_power(ForcePower::Lightning, scene, play.as_deref_mut());
                return true;
            }
            KeyCode::F4 => {
                let _ = self.cast_force_power(ForcePower::Speed, scene, play.as_deref_mut());
                return true;
            }
            KeyCode::F5 => {
                let _ = self.cast_force_power(ForcePower::Valor, scene, play.as_deref_mut());
                return true;
            }
            KeyCode::F6 => {
                let _ = self.cast_force_power(ForcePower::Heal, scene, play.as_deref_mut());
                return true;
            }
            _ => {}
        }

        // 5. Toggle HUD visibility (`H`), Target Lock (`T`), Sparring Mode (`G`), Free Camera (`F8`).
        if code == KeyCode::KeyH {
            self.hud_visible = !self.hud_visible;
            println!("redeemed: HUD {}", if self.hud_visible { "shown" } else { "hidden" });
            return true;
        }
        if code == KeyCode::KeyT {
            self.cycle_target_lock(play.as_deref());
            return true;
        }
        if code == KeyCode::KeyG {
            self.toggle_sparring_mode(scene, play.as_deref());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::FreeCamera) {
            if let Some(p) = play.as_mut() {
                p.driving = !p.driving;
                println!("redeemed: {}", if p.driving { "play camera" } else { "free camera" });
            }
            return true;
        }

        let driving = play.as_ref().is_some_and(|p| p.driving);
        if !driving {
            return false;
        }

        // 6. True 360° Directional Evades & Force-Jump Vault (`Space` + WASD, `Alt+W/A/S/D`, `Q/E/X`).
        if code == KeyCode::Space {
            let mut sx = (if self.held_wasd[3] { 1.0 } else { 0.0 }) - (if self.held_wasd[2] { 1.0 } else { 0.0 });
            let mut sy = (if self.held_wasd[0] { 1.0 } else { 0.0 }) - (if self.held_wasd[1] { 1.0 } else { 0.0 });
            if sx == 0.0 && sy == 0.0 {
                sx = self.last_raw_input.x;
                sy = self.last_raw_input.y;
            }
            self.trigger_aimed_evade(Vec2::new(sx, sy), play.as_deref_mut());
            return true;
        }
        if alt && code == KeyCode::KeyW {
            self.trigger_aimed_evade(Vec2::new(0.0, 1.0), play.as_deref_mut());
            return true;
        }
        if alt && code == KeyCode::KeyA {
            self.trigger_aimed_evade(Vec2::new(-1.0, 0.0), play.as_deref_mut());
            return true;
        }
        if alt && code == KeyCode::KeyD {
            self.trigger_aimed_evade(Vec2::new(1.0, 0.0), play.as_deref_mut());
            return true;
        }
        if alt && code == KeyCode::KeyS {
            self.trigger_aimed_evade(Vec2::new(0.0, -1.0), play.as_deref_mut());
            return true;
        }
        if code == KeyCode::KeyX {
            self.trigger_aimed_evade(Vec2::new(0.0, -1.0), play.as_deref_mut());
            return true;
        }

        // 7. Shift + Heavy Attack -> Low Sweep / Spin Finisher.
        if shift && code == self.controls.key_bind(KeyAction::HeavyAttack) {
            self.trigger_sweep_finisher(play.as_deref_mut());
            return true;
        }

        // 8. Primary combat bindings.
        if code == self.controls.key_bind(KeyAction::LightAttack) {
            self.trigger_light(play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::HeavyAttack) {
            self.trigger_heavy(play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::SweepFinisher) {
            self.trigger_sweep_finisher(play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::EvadeLeft) {
            self.trigger_aimed_evade(Vec2::new(-1.0, 0.0), play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::EvadeRight) {
            self.trigger_aimed_evade(Vec2::new(1.0, 0.0), play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::UnarmedStance) {
            self.toggle_unarmed(scene, play.as_deref_mut());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::FormPrev) {
            self.cycle_force_form(-1, play.as_deref());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::FormNext) {
            self.cycle_force_form(1, play.as_deref());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::HitstopPulse) {
            self.trigger_test_hitstop(scene, play.as_deref());
            return true;
        }
        if code == self.controls.key_bind(KeyAction::InteractDoor) {
            if let Some(p) = play.as_mut()
                && let Some(line) = p.use_door(scene)
            {
                println!("{line}");
            }
            return true;
        }

        // 9. Forms 1..7 direct hotkeys.
        for (action, form) in [
            (KeyAction::Form1, LightsaberForm::ShiiCho),
            (KeyAction::Form2, LightsaberForm::Makashi),
            (KeyAction::Form3, LightsaberForm::Soresu),
            (KeyAction::Form4, LightsaberForm::Ataru),
            (KeyAction::Form5, LightsaberForm::Shien),
            (KeyAction::Form6, LightsaberForm::Niman),
            (KeyAction::Form7, LightsaberForm::Juyo),
        ] {
            if code == self.controls.key_bind(action) {
                self.select_form(form, scene, play.as_deref_mut());
                return true;
            }
        }

        false
    }

    fn on_mouse_move(&mut self, x: f32, y: f32, window: (u32, u32)) {
        self.mouse_pos = (x, y);
        self.window_size = window;
        self.menu.on_mouse_move(x, y, window);
        if self.wheel.open {
            let vx = x / window.0.max(1) as f32 * UI_W;
            let vy = y / window.1.max(1) as f32 * UI_H;
            self.wheel.update_aim(vx - UI_W * 0.5, vy - UI_H * 0.455, 24.0);
        }
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        looking: bool,
        _scene: &mut Scene,
        mut play: Option<&mut Play>,
    ) -> bool {
        if self.menu.open {
            if button == MouseButton::Left {
                let ev = if pressed { self.menu.on_click() } else { self.menu.on_mouse_release() };
                self.apply_menu_event(ev, play.as_deref_mut());
            }
            return true;
        }
        if self.wheel.open {
            return true;
        }
        let driving = play.as_ref().is_some_and(|p| p.driving);
        if !driving {
            return false;
        }
        match button {
            MouseButton::Middle if pressed => {
                self.cycle_target_lock(play.as_deref());
                true
            }
            MouseButton::Left if pressed && !looking => {
                self.trigger_light(play.as_deref_mut());
                true
            }
            MouseButton::Right => {
                if pressed {
                    self.rmb_press = Some((Instant::now(), self.mouse_pos));
                } else if let Some((t0, p0)) = self.rmb_press.take() {
                    let dx = self.mouse_pos.0 - p0.0;
                    let dy = self.mouse_pos.1 - p0.1;
                    if t0.elapsed().as_secs_f32() < 0.22 && (dx * dx + dy * dy) < 64.0 {
                        self.trigger_heavy(play.as_deref_mut());
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn pre_play_frame(
        &mut self,
        dt: f32,
        paused: bool,
        input: Vec2,
        walking: bool,
        scene: &mut Scene,
        play: &mut Play,
    ) -> Vec2 {
        self.pre_play_frame_inner(dt, paused, input, walking, scene, play)
    }

    fn post_play_frame(
        &mut self,
        dt: f32,
        paused: bool,
        raw_input: Vec2,
        scene: &mut Scene,
        play: &mut Play,
        pad: Option<&mut (dyn Pad + 'static)>,
    ) -> Option<String> {
        self.post_play_frame_inner(dt, paused, raw_input, scene, play, pad)
    }

    fn on_module_loaded(&mut self, scene: &mut Scene, play: &mut Play) {
        self.handle_module_loaded(scene, play);
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        gamma: f32,
        camera: &Camera,
    ) {
        self.draw_ui_layers(device, queue, target, format, size, gamma, camera);
    }
}

// ============================================================================
// 7. Standalone `--gui redeemed_controls` Preview & Screenshot Entry Point
// ============================================================================

/// Runs redemption --gui redeemed_controls [--game DIR] [--redeemed-pack MANIFEST.toml]
/// [--size WxH] [--tab controller|keyboard|movelist|stats] [--screenshot OUT.png].
pub fn run_controls_gui(raw: &[String]) -> Result<(), String> {
    let mut game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).or_else(tsl_render::steam_install);
    let mut pack_path: Option<PathBuf> = None;
    let mut screenshot: Option<PathBuf> = None;
    let mut width = 1280u32;
    let mut height = 720u32;
    let mut tab = MenuTab::Controller;

    let mut it = raw.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--gui" | "redeemed_controls" => {}
            "--game" => game = Some(PathBuf::from(it.next().ok_or("--game needs a folder")?)),
            "--redeemed-pack" => pack_path = Some(PathBuf::from(it.next().ok_or("--redeemed-pack needs a manifest")?)),
            "--screenshot" => screenshot = Some(PathBuf::from(it.next().ok_or("--screenshot needs a file")?)),
            "--size" => {
                let s = it.next().ok_or("--size needs WxH")?;
                let (w, h) = s.split_once(['x', 'X']).ok_or("--size wants WxH")?;
                width = w.parse().map_err(|e| format!("--size: {e}"))?;
                height = h.parse().map_err(|e| format!("--size: {e}"))?;
            }
            "--tab" => {
                tab = match it.next().map(|s| s.to_ascii_lowercase()).as_deref() {
                    Some("keyboard" | "kbm") => MenuTab::Keyboard,
                    Some("movelist" | "combos") => MenuTab::Movelist,
                    Some("stats") => MenuTab::Stats,
                    _ => MenuTab::Controller,
                };
            }
            "-h" | "--help" => {
                println!(
                    "usage: redemption --gui redeemed_controls [--game DIR] [--redeemed-pack MANIFEST.toml] [--size WxH] [--tab controller|keyboard|movelist|stats] [--screenshot OUT.png]"
                );
                return Ok(());
            }
            _ => {}
        }
    }

    let (controls_path, controller_img) = match &pack_path {
        Some(p) => {
            let loaded = LoadedRedeemedPack::load(p)?;
            (loaded.controls_path, loaded.controller_image_path)
        }
        None => (PathBuf::from("redeemed_controls.toml"), PathBuf::from("ui/controller_razer_v3.png")),
    };
    let controls = ControlsConfig::load_or_default(&controls_path);
    let mut state = ControlsMenuState::new(controls, controls_path, controller_img);
    state.open = true;
    state.tab = tab;
    let stats = CharacterCombatStats::default();

    let font_data = game
        .as_deref()
        .and_then(|g| Resources::new(g, None, DEFAULT_TEXTURE_PACK).ok())
        .and_then(|mut res| load_kotor_font(&mut res));

    if let Some(path) = screenshot {
        return render_controls_screenshot(&state, &stats, font_data.as_ref(), width, height, &path);
    }

    run_controls_window(state, stats, font_data, width, height)
}

fn render_controls_screenshot(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    font_data: Option<&FontAtlasData>,
    width: u32,
    height: u32,
    path: &Path,
) -> Result<(), String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .map_err(|e| format!("no GPU adapter: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("redeemed controls shot"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| format!("no GPU device: {e}"))?;

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = RedeemedUiRenderer::new(
        &device,
        &queue,
        format,
        Some(&state.controller_image_path),
        font_data,
    );
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("controls shot target"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    renderer.draw_menu(state, stats, LightsaberForm::Soresu, &device, &queue, &view, (width, height), true, 1.0);

    let padded = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("controls shot readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::Wait);
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let mapped = slice.get_mapped_range();
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        rgba.extend_from_slice(&mapped[start..start + (width * 4) as usize]);
    }
    drop(mapped);
    staging.unmap();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    tsl_render::gpu::write_png(path, width, height, &rgba)?;
    println!("wrote {} ({width}x{height}, redeemed_controls)", path.display());
    Ok(())
}

struct ControlsWindowActive {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: RedeemedUiRenderer,
}

struct ControlsWindowApp {
    state: ControlsMenuState,
    stats: CharacterCombatStats,
    font_data: Option<FontAtlasData>,
    width: u32,
    height: u32,
    instance: wgpu::Instance,
    active: Option<ControlsWindowActive>,
    pad: Option<Box<dyn Pad>>,
    pad_prev: PadFrame,
}

fn run_controls_window(
    state: ControlsMenuState,
    stats: CharacterCombatStats,
    font_data: Option<FontAtlasData>,
    width: u32,
    height: u32,
) -> Result<(), String> {
    #[cfg(feature = "pad")]
    let pad: Option<Box<dyn Pad>> = gamepad::GilrsPad::new().map(|p| Box::new(p) as Box<dyn Pad>);
    #[cfg(not(feature = "pad"))]
    let pad: Option<Box<dyn Pad>> = None;
    let mut app = ControlsWindowApp {
        state,
        stats,
        font_data,
        width,
        height,
        instance: wgpu::Instance::new(&wgpu::InstanceDescriptor::default()),
        active: None,
        pad,
        pad_prev: PadFrame::default(),
    };
    tsl_render::winit_loop::run(&mut app)
}

impl ControlsWindowApp {
    fn apply_ev(&mut self, ev: MenuEvent) {
        match ev {
            MenuEvent::AdjustStat { index, delta } => self.stats.adjust_attribute(index, delta),
            MenuEvent::ResetStats => self.stats = CharacterCombatStats::default(),
            MenuEvent::SelectForceForm(ff) => self.stats.force_form = ff,
            MenuEvent::UpgradeForcePower(pwr) => {
                let _ = self.stats.upgrade_power(pwr);
            }
            MenuEvent::ToggleForceJump => {
                self.stats.force_jump_unlocked = !self.stats.force_jump_unlocked;
            }
            MenuEvent::None | MenuEvent::ControlsChanged => {}
        }
    }
}

impl ApplicationHandler for ControlsWindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Redeemed KOTOR V2 — 4-Tab Combat Overlay")
            .with_inner_size(winit::dpi::PhysicalSize::new(self.width, self.height));
        let Ok(window) = event_loop.create_window(attrs).map(Arc::new) else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = self.instance.create_surface(window.clone()) else {
            event_loop.exit();
            return;
        };
        let Ok(adapter) = pollster::block_on(self.instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        })) else {
            event_loop.exit();
            return;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("redeemed controls window"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })) else {
            event_loop.exit();
            return;
        };
        let size = window.inner_size();
        let formats = surface.get_capabilities(&adapter).formats;
        let format = formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or(formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = RedeemedUiRenderer::new(
            &device,
            &queue,
            format,
            Some(&self.state.controller_image_path),
            self.font_data.as_ref(),
        );
        self.active = Some(ControlsWindowActive { window, surface, config, device, queue, renderer });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(a) = &mut self.active {
                    a.config.width = size.width.max(1);
                    a.config.height = size.height.max(1);
                    a.surface.configure(&a.device, &a.config);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let win = self.active.as_ref().map_or((self.width, self.height), |a| (a.config.width, a.config.height));
                self.state.on_mouse_move(position.x as f32, position.y as f32, win);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let ev = self.state.on_click();
                self.apply_ev(ev);
                if !self.state.open {
                    event_loop.exit();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                let ev = self.state.on_mouse_release();
                self.apply_ev(ev);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let menu_key = self.state.controls.key_bind(KeyAction::ControlsMenu);
                    let ev = self.state.handle_key(code, menu_key);
                    self.apply_ev(ev);
                    if !self.state.open {
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(pad) = self.pad.as_mut() {
                    let raw_name = pad.name();
                    let ids = pad.ids();
                    if let Some(now) = pad.poll() {
                        let name = display_controller_name(&raw_name, ids);
                        self.state.set_controller_status(&name, true);
                        self.state.set_live_pad(Some(now));
                        let prev = self.pad_prev;
                        self.pad_prev = now;
                        let ev = self.state.handle_pad_frame(&prev, &now);
                        self.apply_ev(ev);
                        if !self.state.open {
                            event_loop.exit();
                            return;
                        }
                    } else {
                        self.state.set_controller_status("Razer Wolverine V3 Pro", false);
                        self.state.set_live_pad(None);
                    }
                }
                let Some(a) = &mut self.active else { return };
                let frame = match a.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(_) => {
                        a.surface.configure(&a.device, &a.config);
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                a.renderer.draw_menu(
                    &self.state,
                    &self.stats,
                    LightsaberForm::Soresu,
                    &a.device,
                    &a.queue,
                    &view,
                    (a.config.width, a.config.height),
                    true,
                    1.0,
                );
                frame.present();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(a) = &self.active {
            a.window.request_redraw();
        }
    }
}

// ============================================================================
// 8. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redeemed_hud::{CardSide, DIAG_H, DIAG_W, DIAG_X, DIAG_Y, diag_point};

    #[test]
    fn recognizes_razer_wolverine_v3_pro_and_generic_xinput() {
        assert_eq!(
            display_controller_name("Xbox 360 Controller for Windows", Some((RAZER_VID, WOLVERINE_V3_PRO_PID))),
            "Razer Wolverine V3 Pro"
        );
        assert_eq!(
            display_controller_name("", Some((RAZER_VID, 0x0999))),
            "Razer Controller"
        );
        assert_eq!(
            display_controller_name("DualSense Wireless Controller", Some((0x054C, 0x0CE6))),
            "DualSense Wireless Controller"
        );
        assert_eq!(display_controller_name("", None), "Razer Wolverine V3 Pro");
    }

    #[test]
    fn controls_config_rebinds_with_swap_and_roundtrips_toml() {
        let mut cfg = ControlsConfig::default();
        assert_eq!(cfg.pad_bind(PadAction::LightAttack), PadBind::X);
        assert_eq!(cfg.pad_bind(PadAction::HeavyAttack), PadBind::Y);
        assert_eq!(cfg.pad_action_for(PadBind::B), Some(PadAction::Evade));

        cfg.rebind_pad(PadAction::LightAttack, PadBind::Y);
        assert_eq!(cfg.pad_bind(PadAction::LightAttack), PadBind::Y);
        assert_eq!(cfg.pad_bind(PadAction::HeavyAttack), PadBind::X);

        cfg.rebind_key(KeyAction::LightAttack, KeyCode::KeyK);
        assert_eq!(cfg.key_bind(KeyAction::LightAttack), KeyCode::KeyK);
        assert_eq!(cfg.key_bind(KeyAction::HeavyAttack), KeyCode::KeyJ);

        let text = cfg.to_toml();
        let parsed = ControlsConfig::from_toml(&text);
        assert_eq!(parsed, cfg);

        cfg.reset_defaults();
        assert_eq!(cfg, ControlsConfig::default());
    }

    #[test]
    fn menu_state_switches_all_4_tabs_adjusts_stats_and_rebinds() {
        let dir = std::env::temp_dir().join("tsl_redeemed_controls_v2_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("redeemed_controls.toml");
        let mut menu = ControlsMenuState::new(ControlsConfig::default(), path.clone(), dir.join("none.png"));
        menu.open = true;
        assert_eq!(menu.tab, MenuTab::Controller);

        // RB steps through all 4 tabs: Controller -> Keyboard -> Movelist -> Stats -> Controller!
        let empty = PadFrame::default();
        let rb = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..Default::default() };
        let lb = PadFrame { buttons: 1 << pad_btn::LEFT_SHOULDER, ..Default::default() };
        menu.handle_pad_frame(&empty, &rb);
        assert_eq!(menu.tab, MenuTab::Keyboard);
        menu.handle_pad_frame(&empty, &rb);
        assert_eq!(menu.tab, MenuTab::Movelist);
        menu.handle_pad_frame(&empty, &rb);
        assert_eq!(menu.tab, MenuTab::Stats);

        // On Stats tab, D-Pad Right emits AdjustStat(+1) on selected row (DEX = index 1)!
        let d_right = PadFrame { hat: Some(90), ..Default::default() };
        assert_eq!(menu.handle_pad_frame(&empty, &d_right), MenuEvent::AdjustStat { index: 1, delta: 1 });

        // LB steps back cleanly.
        menu.handle_pad_frame(&empty, &lb);
        assert_eq!(menu.tab, MenuTab::Movelist);
        menu.handle_pad_frame(&empty, &lb);
        assert_eq!(menu.tab, MenuTab::Keyboard);
        menu.handle_pad_frame(&empty, &lb);
        assert_eq!(menu.tab, MenuTab::Controller);

        // Select X callout (idx 12 = LightAttack), press A to await rebind, press RB to bind!
        menu.selected_callout = 12;
        let a_btn = PadFrame { buttons: 1 << pad_btn::A, ..Default::default() };
        menu.handle_pad_frame(&empty, &a_btn);
        assert_eq!(menu.awaiting, Some(RebindTarget::Pad(PadAction::LightAttack)));
        let ev = menu.handle_pad_frame(&empty, &rb);
        assert_eq!(ev, MenuEvent::ControlsChanged);
        assert_eq!(menu.controls.pad_bind(PadAction::LightAttack), PadBind::RB);
        assert!(path.is_file(), "rebind must persist redeemed_controls.toml");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rpg_stats_dex_dodge_formula_and_force_valor_and_speed_buffs() {
        let mut s = CharacterCombatStats::default();
        // Default Level 12 Jedi Exile: DEX 16 -> mod +3 -> 1.80 + 0.75 = 2.55 m!
        assert_eq!(s.effective_dex(), 16);
        assert!((s.dodge_distance_m() - 2.55).abs() < 1e-4);
        assert!((s.move_speed_mult() - 1.0).abs() < 1e-4);
        assert!((s.attack_rate_mult() - 1.0).abs() < 1e-4);

        // Default V3 starts at Tier 2 Knight Valor (+3 ALL) & Tier 2 Knight Speed (1.38x / 1.18x / +0.55m)!
        s.force_valor_s = 30.0;
        assert_eq!(s.effective_dex(), 19); // mod +4 -> 1.80 + 1.00 = 2.80 m
        assert_eq!(s.effective_str(), 17);
        assert_eq!(s.effective_wis(), 19);
        assert!((s.dodge_distance_m() - 2.80).abs() < 1e-4);

        s.force_speed_s = 22.0;
        assert!((s.dodge_distance_m() - 3.35).abs() < 1e-4);
        assert!((s.move_speed_mult() - 1.38).abs() < 1e-4);
        assert!((s.attack_rate_mult() - 1.18).abs() < 1e-4);

        // Upgrade to Tier 3 Master Force Valor (+5 ALL) & Master Force Speed (+0.75 m, 1.50x move, 1.30x atk)!
        assert_eq!(s.upgrade_power(ForcePower::Valor), Some(3));
        assert_eq!(s.upgrade_power(ForcePower::Speed), Some(3));
        assert_eq!(s.effective_dex(), 21); // mod +5 -> 1.80 + 1.25 = 3.05 m + 0.75 m = 3.80 m
        assert_eq!(s.effective_str(), 19);
        assert_eq!(s.effective_wis(), 21);
        assert!((s.dodge_distance_m() - 3.80).abs() < 1e-4);
        assert!((s.move_speed_mult() - 1.50).abs() < 1e-4);
        assert!((s.attack_rate_mult() - 1.30).abs() < 1e-4);

        // Tier 1 Burst of Speed & Force Valor (+2 ALL, 1.25x move, 1.00x atk, +0.35 m dodge)!
        s.force_tiers.valor = 1;
        s.force_tiers.speed = 1;
        assert_eq!(s.effective_dex(), 18); // mod +4 -> 2.80 + 0.35 = 3.15 m
        assert!((s.dodge_distance_m() - 3.15).abs() < 1e-4);
        assert!((s.move_speed_mult() - 1.25).abs() < 1e-4);
        assert!((s.attack_rate_mult() - 1.00).abs() < 1e-4);

        // Extreme high DEX clamps cleanly at 4.20 m; low DEX clamps cleanly at 1.40 m!
        s.force_tiers.valor = 3;
        s.force_tiers.speed = 3;
        s.set_base_dex(30);
        assert!((s.dodge_distance_m() - 4.20).abs() < 1e-4);
        s.force_valor_s = 0.0;
        s.force_speed_s = 0.0;
        s.set_base_dex(8); // mod -1 -> 1.80 - 0.25 = 1.55 m
        assert!((s.dodge_distance_m() - 1.55).abs() < 1e-4);

        // Passive out-of-combat FP regen 7.0/s and HP regen 4.0/s!
        s.fp = 100.0;
        s.hp = 120.0;
        s.out_of_combat_s = 5.0;
        s.step(2.0);
        assert!((s.fp - 114.0).abs() < 1e-3);
        assert!((s.hp - 128.0).abs() < 1e-3);
    }

    #[test]
    fn v3_all_4_tsl_force_forms_apply_exact_base_game_modifiers() {
        let mut s = CharacterCombatStats::default();
        s.out_of_combat_s = 0.5; // actively in combat!
        assert_eq!(s.upgrade_power(ForcePower::Lightning), Some(3)); // Tier 3 Force Storm (48 FP)
        assert_eq!(s.upgrade_power(ForcePower::Speed), Some(3)); // Tier 3 Master Speed (28s base)

        // Baseline None: 2.5 FP/s in combat, 1.0x cost, 1.0x dmg, 1.0x duration.
        s.force_form = ForceForm::None;
        assert!((s.current_fp_regen_per_s() - 2.5).abs() < 1e-4);
        let base_storm = s.force_lightning_damage();
        assert!((s.effective_fp_cost(ForcePower::Lightning) - 48.0).abs() < 1e-4);
        assert!((s.effective_buff_duration(ForcePower::Speed) - 28.0).abs() < 1e-4);

        // Force Channel: +500% in-combat FP regen (6x = 15.0/s!), +3 flat Force dmg, +2 Force Saves!
        s.force_form = ForceForm::Channel;
        assert!((s.current_fp_regen_per_s() - 15.0).abs() < 1e-4);
        assert_eq!(s.force_lightning_damage(), base_storm + 3);
        assert_eq!(s.force_form.modifiers().your_force_save, 2);
        assert!((s.effective_fp_cost(ForcePower::Lightning) - 48.0).abs() < 1e-4);

        // Force Affinity: +500% in-combat FP regen (6x = 15.0/s!), neutral dmg/cost!
        s.force_form = ForceForm::Affinity;
        assert!((s.current_fp_regen_per_s() - 15.0).abs() < 1e-4);
        assert_eq!(s.force_lightning_damage(), base_storm);
        assert!((s.effective_fp_cost(ForcePower::Lightning) - 48.0).abs() < 1e-4);

        // Force Potency: +30% Force Power Damage, +20% FP Cost (48 * 1.2 = 57.6 -> rounded 58)!
        s.force_form = ForceForm::Potency;
        let expected_pot = (base_storm as f32 * 1.30).round() as i32;
        assert_eq!(s.force_lightning_damage(), expected_pot);
        assert!((s.effective_fp_cost(ForcePower::Lightning) - 58.0).abs() < 1e-3);

        // Force Mastery: +50% Duration (28 * 1.5 = 42s), -2 Opp Force Saves (+15% stun potency), -4 Your Force Saves, +20% Cost!
        s.force_form = ForceForm::Mastery;
        let m = s.force_form.modifiers();
        assert!((s.effective_buff_duration(ForcePower::Speed) - 42.0).abs() < 1e-4);
        assert_eq!(m.opp_force_save, -2);
        assert_eq!(m.your_force_save, -4);
        assert!((m.stun_potency_mult - 1.15).abs() < 1e-4);
        assert!((s.effective_fp_cost(ForcePower::Lightning) - 58.0).abs() < 1e-3);

        // ForceForm parser & step helpers.
        assert_eq!(ForceForm::parse("potency"), Some(ForceForm::Potency));
        assert_eq!(ForceForm::parse("mastery"), Some(ForceForm::Mastery));
        assert_eq!(ForceForm::parse("channel"), Some(ForceForm::Channel));
        assert_eq!(ForceForm::parse("affinity"), Some(ForceForm::Affinity));
        assert_eq!(ForceForm::parse("none"), Some(ForceForm::None));
        assert_eq!(ForceForm::None.step(1), ForceForm::Channel);
        assert_eq!(ForceForm::Mastery.step(1), ForceForm::None);
        assert_eq!(ForceForm::None.step(-1), ForceForm::Mastery);
    }

    #[test]
    fn v3_all_7_tsl_lightsaber_forms_apply_exact_base_game_modifiers() {
        let s = CharacterCombatStats::default();

        // Form I Shii-Cho: +1 ATK, +3 DEF all, -3 DEF vs target (0 net 1v1, +3 outnumbered!)
        let f1 = lightsaber_form_modifiers(LightsaberForm::ShiiCho);
        assert_eq!((f1.atk_bonus, f1.def_all, f1.def_vs_target, f1.net_defense(true), f1.net_defense(false)), (1, 3, -3, 0, 3));

        // Form II Makashi: +3 ATK vs saber, +3 DMG (multiplies on crit!), +2 Force Saves!
        let f2 = lightsaber_form_modifiers(LightsaberForm::Makashi);
        assert_eq!((f2.atk_vs_saber_bonus, f2.dmg_bonus, f2.force_save), (3, 3, 2));
        let soresu_norm = s.compute_melee_damage(LightsaberForm::Soresu, true, false, false, false, false, false);
        let mak_norm = s.compute_melee_damage(LightsaberForm::Makashi, true, false, false, false, false, false);
        assert_eq!(mak_norm - soresu_norm, 3, "Makashi +3 flat dmg bonus vs unarmed enemy");
        let soresu_crit = s.compute_melee_damage(LightsaberForm::Soresu, true, false, false, true, false, false);
        let mak_crit = s.compute_melee_damage(LightsaberForm::Makashi, true, false, false, true, false, false);
        assert_eq!(mak_crit - soresu_crit, 6, "Makashi +3 dmg multiplies on 2x crit!");
        let mak_vs_saber = s.compute_melee_damage(LightsaberForm::Makashi, true, false, true, false, false, false);
        assert_eq!(mak_vs_saber - mak_norm, 3, "Makashi gains +3 bonus vs lightsaber enemy");

        // Form III Soresu: +2 DEF vs target, -5% crit threat, +80ms Perfect Parry window!
        let f3 = lightsaber_form_modifiers(LightsaberForm::Soresu);
        assert_eq!(f3.def_vs_target, 2);
        assert!((f3.crit_threat_delta + 0.05).abs() < 1e-4);
        assert!((BASE_PARRY_WINDOW_S + f3.parry_window_bonus_s - 0.30).abs() < 1e-4);
        assert!((f3.parry_window_s() - 0.30).abs() < 1e-4);
        assert!(s.effective_crit_chance(LightsaberForm::Soresu) < s.effective_crit_chance(LightsaberForm::ShiiCho));

        // Form IV Ataru: -2 DEF all, +5 DEF vs target (+3 net 1v1!), +5% crit threat!
        let f4 = lightsaber_form_modifiers(LightsaberForm::Ataru);
        assert_eq!((f4.def_all, f4.def_vs_target, f4.net_defense(true)), (-2, 5, 3));
        assert!((f4.crit_threat_delta - 0.05).abs() < 1e-4);

        // Form V Shien / Djem So: +2 ATK, -5 DEF vs target, 3.0x CRIT MULTIPLIER, bonus Guard-Break poise!
        let f5 = lightsaber_form_modifiers(LightsaberForm::Shien);
        assert_eq!((f5.atk_bonus, f5.def_vs_target), (2, -5));
        assert!((f5.crit_multiplier - 3.0).abs() < 1e-4);
        assert!(f5.guard_break_bonus > 1.25);
        let shien_norm = s.compute_melee_damage(LightsaberForm::Shien, true, true, true, false, false, false);
        let shien_crit = s.compute_melee_damage(LightsaberForm::Shien, true, true, true, true, false, false);
        assert_eq!(shien_crit, shien_norm * 3, "Shien/Djem So crits deal 3.0x damage!");

        // Form VI Niman: +1 ATK, +1 DEF all, +1 Force Save!
        let f6 = lightsaber_form_modifiers(LightsaberForm::Niman);
        assert_eq!((f6.atk_bonus, f6.def_all, f6.force_save), (1, 1, 1));

        // Form VII Juyo / Vaapad: -4 DEF all, +2 DEF vs target (-2 net 1v1), -4 Force Save, +12% crit!
        let f7 = lightsaber_form_modifiers(LightsaberForm::Juyo);
        assert_eq!((f7.def_all, f7.def_vs_target, f7.net_defense(true), f7.force_save), (-4, 2, -2, -4));
        assert!((f7.crit_threat_delta - 0.12).abs() < 1e-4);
        assert!(s.effective_crit_chance(LightsaberForm::Juyo) > s.effective_crit_chance(LightsaberForm::Ataru));

        // Defense modifiers directly impact incoming damage (Soresu/Ataru take less 1v1 than Shien/Juyo)!
        let dmg_soresu = s.compute_incoming_damage(30, LightsaberForm::Soresu, true, false, false, false);
        let dmg_shien = s.compute_incoming_damage(30, LightsaberForm::Shien, true, false, false, false);
        assert!(dmg_soresu < dmg_shien, "Soresu (+2 DEF) must take less damage than Shien (-5 DEF)");
        // Force Saves directly impact Force damage (Makashi +2 takes less than Juyo -4)!
        let fdmg_makashi = s.compute_incoming_damage(30, LightsaberForm::Makashi, true, true, false, false);
        let fdmg_juyo = s.compute_incoming_damage(30, LightsaberForm::Juyo, true, true, false, false);
        assert!(fdmg_makashi < fdmg_juyo, "Makashi (+2 Force Save) must resist Force better than Juyo (-4)");
    }

    #[test]
    fn v3_force_power_tier_upgrades_storm_wave_and_cooldown_anti_spam() {
        let mut s = CharacterCombatStats::default();
        assert_eq!(s.upgrade_points, 3);
        assert_eq!(s.force_tiers, ForcePowerTiers { push: 2, lightning: 2, speed: 2, valor: 2, heal: 2 });

        // Upgrade Lightning T2 -> T3 FORCE STORM (48 FP, 7.5s CD, rk_force_storm)!
        let t2_dmg = s.force_lightning_damage();
        assert_eq!(s.upgrade_power(ForcePower::Lightning), Some(3));
        assert_eq!(s.force_tiers.lightning, 3);
        assert_eq!(s.upgrade_points, 2);
        assert_eq!(ForcePower::Lightning.tier_name(3), "FORCE STORM");
        assert!((ForcePower::Lightning.base_fp_cost(3) - 48.0).abs() < 1e-4);
        assert!((ForcePower::Lightning.cooldown_s(3) - 7.5).abs() < 1e-4);
        assert_eq!(ForcePower::Lightning.clip_candidates_for_tier(3)[0], "rk_force_storm");
        assert!(s.force_lightning_damage() > t2_dmg, "Force Storm must deal more dmg than T2 Force Lightning");
        assert_eq!(s.upgrade_power(ForcePower::Lightning), None, "already at max Tier 3");
        assert_eq!(s.upgrade_points, 2);

        // Upgrade Push T2 -> T3 FORCE WAVE (30 FP, 5.0s CD, rk_force_wave)!
        assert_eq!(s.upgrade_power(ForcePower::Push), Some(3));
        assert_eq!(s.force_tiers.push, 3);
        assert_eq!(ForcePower::Push.tier_name(3), "FORCE WAVE");
        assert!((ForcePower::Push.base_fp_cost(3) - 30.0).abs() < 1e-4);
        assert!((ForcePower::Push.cooldown_s(3) - 5.0).abs() < 1e-4);
        assert_eq!(ForcePower::Push.clip_candidates_for_tier(3)[0], "rk_force_wave");

        // Upgrade Heal T2 -> T3 MASTER HEAL, spending final point!
        assert_eq!(s.upgrade_power(ForcePower::Heal), Some(3));
        assert_eq!(s.upgrade_points, 0);
        assert_eq!(ForcePower::Heal.tier_name(3), "MASTER HEAL");
        assert_eq!(s.upgrade_power(ForcePower::Speed), None, "cannot upgrade with 0 points");

        // Saber stays hidden during Shock / Force Lightning / Force Storm AND Force Push / Whirlwind / Force Wave casts,
        // and restores cleanly afterward or on Speed/Valor/Heal!
        assert!(!should_restore_saber_after_cast(true, Some("SHOCK")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE LIGHTNING")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE STORM")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE PUSH")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE WHIRLWIND")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE WAVE")));
        assert!(should_restore_saber_after_cast(true, Some("MASTER SPEED")));

        // Drive parser accepts storm & wave aliases cleanly.
        assert_eq!(ForcePower::parse("storm"), Some(ForcePower::Lightning));
        assert_eq!(ForcePower::parse("wave"), Some(ForcePower::Push));
        assert_eq!(ForcePower::parse("whirlwind"), Some(ForcePower::Push));
    }

    #[test]
    fn v3_jade_empire_duel_guard_parry_flank_guard_break_and_tab4_clicks() {
        let s = CharacterCombatStats::default();

        // 1. Flanking geometry: enemy at (0, 2) facing -Y (-FRAC_PI_2 toward player at origin).
        let enemy_pos = Vec3::new(0.0, 2.0, 0.0);
        let enemy_facing = -std::f32::consts::FRAC_PI_2;
        assert!(!is_flanking_attack(Vec3::new(0.0, 0.0, 0.0), enemy_pos, enemy_facing), "frontal strike is NOT a flank");
        assert!(is_flanking_attack(Vec3::new(0.0, 3.6, 0.0), enemy_pos, enemy_facing), "strike from behind enemy IS a flank");

        // 2. Active Guard (`LT`) absorbs 75% of blockable hits (25% chip), whereas UnblockableHeavy shatters guard!
        let unblocked = s.compute_incoming_damage(40, LightsaberForm::ShiiCho, true, false, false, false);
        let guarded = s.compute_incoming_damage(40, LightsaberForm::ShiiCho, true, false, true, false);
        let shattered = s.compute_incoming_damage(40, LightsaberForm::ShiiCho, true, false, false, true);
        assert_eq!(unblocked, 40);
        assert_eq!(guarded, 10, "held LT guard must absorb 75% (only 25% chip)");
        assert_eq!(shattered, 40, "UnblockableHeavy shatters guard for full damage");

        // 3. Guard-Broken Punish multiplier (1.45x) and Flank bonus (1.20x)!
        let normal = s.compute_melee_damage(LightsaberForm::ShiiCho, true, false, true, false, false, false);
        let punish = s.compute_melee_damage(LightsaberForm::ShiiCho, true, false, true, false, true, false);
        let flank = s.compute_melee_damage(LightsaberForm::ShiiCho, true, false, true, false, false, true);
        assert!(punish >= ((normal as f32) * 1.40) as i32, "Guard-Broken punish must apply ~1.45x multiplier");
        assert!(flank > normal, "Flank strike must deal bonus damage");

        // 4. Perfect Evade bullet-time constants.
        assert!((PERFECT_EVADE_TIME_SCALE - 0.35).abs() < 1e-4);
        assert!((PERFECT_EVADE_SLOWMO_DURATION_S - 0.38).abs() < 1e-4);

        // 5. Tab 4 interactive mouse hit-testing for Force Form selection & Force Power Upgrade!
        let dir = std::env::temp_dir().join("tsl_redeemed_v3_tab4_test");
        let _ = fs::create_dir_all(&dir);
        let mut menu = ControlsMenuState::new(ControlsConfig::default(), dir.join("c.toml"), dir.join("n.png"));
        menu.open = true;
        menu.tab = MenuTab::Stats;
        let [fx, fy, fw, fh] = crate::redeemed_hud::force_form_btn_rect(3); // Potency
        menu.on_mouse_move(fx + fw * 0.5, fy + fh * 0.5, (1280, 720));
        assert_eq!(menu.on_click(), MenuEvent::SelectForceForm(ForceForm::Potency));
        let [ux, uy, uw, uh] = crate::redeemed_hud::power_upgrade_btn_rect(1); // Lightning -> Force Storm
        menu.on_mouse_move(ux + uw * 0.5, uy + uh * 0.5, (1280, 720));
        assert_eq!(menu.on_click(), MenuEvent::UpgradeForcePower(ForcePower::Lightning));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn radial_wheel_aims_all_8_slices_cleanly() {
        let mut w = RadialWheelState::default();
        w.open_for(WheelStyle::Form(LightsaberForm::Soresu));
        assert!(w.open);
        assert_eq!(w.selected_style(), WheelStyle::Form(LightsaberForm::Soresu));

        // Top (0, -1) -> Form I Shii-Cho
        w.update_aim(0.0, -1.0, 0.2);
        assert_eq!(w.selected_style(), WheelStyle::Form(LightsaberForm::ShiiCho));
        // Right (1, 0) -> Form III Soresu
        w.update_aim(1.0, 0.0, 0.2);
        assert_eq!(w.selected_style(), WheelStyle::Form(LightsaberForm::Soresu));
        // Bottom (0, 1) -> Form V Shien/Djem So
        w.update_aim(0.0, 1.0, 0.2);
        assert_eq!(w.selected_style(), WheelStyle::Form(LightsaberForm::Shien));
        // Left (-1, 0) -> Form VII Juyo
        w.update_aim(-1.0, 0.0, 0.2);
        assert_eq!(w.selected_style(), WheelStyle::Form(LightsaberForm::Juyo));
        // Upper-Left (-0.7, -0.7) -> Unarmed Martial Arts!
        w.update_aim(-0.7, -0.7, 0.2);
        assert_eq!(w.selected_style(), WheelStyle::Unarmed);
        assert_eq!(w.close(), WheelStyle::Unarmed);
        assert!(!w.open);
    }

    #[test]
    fn callout_cards_never_overlap_controller_opaque_body() {
        let body_l = DIAG_X + 0.217 * DIAG_W;
        let body_r = DIAG_X + 0.783 * DIAG_W;
        let body_t = DIAG_Y + 0.193 * DIAG_H;
        let body_b = DIAG_Y + 0.854 * DIAG_H;
        for c in CALLOUTS {
            let [x, y, w, h] = c.card_rect;
            let overlaps_x = x < body_r && (x + w) > body_l;
            let overlaps_y = y < body_b && (y + h) > body_t;
            assert!(
                !(overlaps_x && overlaps_y),
                "callout {} card {:?} overlaps controller body",
                c.badge,
                c.card_rect
            );
        }
    }

    #[test]
    fn leader_lines_clear_all_other_button_anchors() {
        fn point_seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
            let (vx, vy) = (b.0 - a.0, b.1 - a.1);
            let len_sq = vx * vx + vy * vy;
            let t = if len_sq > 1e-6 { ((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len_sq } else { 0.0 };
            let t = t.clamp(0.0, 1.0);
            let (cx, cy) = (a.0 + t * vx, a.1 + t * vy);
            ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
        }

        let anchors: Vec<(&str, (f32, f32))> = CALLOUTS
            .iter()
            .map(|c| (c.badge, diag_point(c.anchor_uv.0, c.anchor_uv.1)))
            .collect();

        for (i, c) in CALLOUTS.iter().enumerate() {
            let mut pts = Vec::with_capacity(c.elbows.len() + 2);
            pts.push(diag_point(c.anchor_uv.0, c.anchor_uv.1));
            pts.extend_from_slice(c.elbows);
            let [x, y, w, h] = c.card_rect;
            let end = match c.attach {
                CardSide::Left => (x + w, y + h * 0.5),
                CardSide::Right => (x, y + h * 0.5),
                CardSide::Bottom => (x + w * 0.5, y),
            };
            pts.push(end);

            for (j, (other_badge, other_pt)) in anchors.iter().enumerate() {
                if i == j {
                    continue;
                }
                for seg in pts.windows(2) {
                    let dist = point_seg_dist(*other_pt, seg[0], seg[1]);
                    assert!(
                        dist >= 14.0,
                        "callout {} leader segment {:?}->{:?} grazes {} anchor {:?} (dist={dist:.1}px)",
                        c.badge,
                        seg[0],
                        seg[1],
                        other_badge,
                        other_pt
                    );
                }
            }
        }
    }

    #[test]
    fn pad_bind_edges_and_form_digits_work_cleanly() {
        let rest = PadFrame::default();
        let x_held = PadFrame { buttons: 1 << pad_btn::X, ..Default::default() };
        let lt_held = PadFrame { triggers: (0.8, 0.0), ..Default::default() };
        let dpad_down = PadFrame { hat: Some(180), ..Default::default() };
        let dpad_up = PadFrame { hat: Some(0), ..Default::default() };
        let dpad_left = PadFrame { hat: Some(270), ..Default::default() };
        let dpad_right = PadFrame { hat: Some(90), ..Default::default() };

        assert!(PadBind::X.just_pressed(&rest, &x_held));
        assert!(!PadBind::X.just_pressed(&x_held, &x_held));
        assert!(PadBind::X.just_released(&x_held, &rest));
        assert!(PadBind::LT.just_pressed(&rest, &lt_held));
        assert!(PadBind::DPadDown.just_pressed(&rest, &dpad_down));
        assert!(!PadBind::DPadUp.just_pressed(&rest, &dpad_down));
        assert!(PadBind::DPadUp.just_pressed(&rest, &dpad_up));
        assert!(PadBind::DPadLeft.just_pressed(&rest, &dpad_left));
        assert!(PadBind::DPadRight.just_pressed(&rest, &dpad_right));

        assert_eq!(form_from_digit(1), Some(LightsaberForm::ShiiCho));
        assert_eq!(form_from_digit(3), Some(LightsaberForm::Soresu));
        assert_eq!(form_from_digit(7), Some(LightsaberForm::Juyo));
        assert_eq!(form_from_digit(0), None);
        assert_eq!(form_from_digit(8), None);
    }

    #[test]
    fn auto_switch_lock_on_enemy_defeat_picks_next_living_opponent() {
        let enemies = vec![
            (Vec3::new(0.0, 4.6, 0.0), false), // defeated Echani
            (Vec3::new(-3.0, 5.5, 0.0), true), // living Sith Marauder
        ];
        // Defeating enemy 0 immediately switches lock-on to living enemy 1.
        assert_eq!(pick_next_alive_enemy(&enemies, 0, Vec3::new(0.0, 4.6, 0.0)), Some(1));

        // If all remaining enemies are defeated, returns None cleanly.
        let all_dead = vec![
            (Vec3::new(0.0, 4.6, 0.0), false),
            (Vec3::new(-3.0, 5.5, 0.0), false),
        ];
        assert_eq!(pick_next_alive_enemy(&all_dead, 0, Vec3::ZERO), None);

        // With multiple living enemies, picks the nearest living one.
        let three = vec![
            (Vec3::new(0.0, 4.0, 0.0), false),
            (Vec3::new(10.0, 0.0, 0.0), true),
            (Vec3::new(1.5, 4.0, 0.0), true),
        ];
        assert_eq!(pick_next_alive_enemy(&three, 0, Vec3::new(0.0, 4.0, 0.0)), Some(2));
    }

    #[test]
    fn personal_space_capsule_enforces_min_sep_and_respects_walkmesh() {
        let arena = tsl_anim::AabbWalkmeshClamp {
            min_x: -10.0,
            max_x: 10.0,
            min_y: -10.0,
            max_y: 10.0,
            ground_z: 0.0,
        };
        let player = Vec3::new(0.0, 0.0, 0.0);

        // Enemy intruding at 0.55 m is pushed smoothly back to >= 1.58 m.
        let pushed = enforce_personal_space(
            Vec3::new(0.55, 0.0, 0.0),
            player,
            0.0,
            SPARRING_MIN_SEP_M,
            1.5,
            &arena,
            |_, _| Some(0.0),
        );
        assert!(
            (pushed - player).truncate().length() >= SPARRING_MIN_SEP_M - 1e-4,
            "expected >= {SPARRING_MIN_SEP_M} m, got {:.4}",
            (pushed - player).truncate().length()
        );

        // Exact overlap (0.0 m) pushes cleanly along player facing.
        let from_overlap = enforce_personal_space(
            player,
            player,
            std::f32::consts::FRAC_PI_2,
            SPARRING_MIN_SEP_M,
            2.0,
            &arena,
            |_, _| Some(0.0),
        );
        assert!(from_overlap.y >= SPARRING_MIN_SEP_M - 1e-4);

        // Enemy already at 1.85 m is untouched.
        let far = Vec3::new(0.0, 1.85, 0.0);
        assert_eq!(
            enforce_personal_space(far, player, 0.0, SPARRING_MIN_SEP_M, 1.0, &arena, |_, _| Some(0.0)),
            far
        );

        // Pinned near wall: clamped safely inside arena bounds (`max_x - radius`).
        let near_wall = enforce_personal_space(
            Vec3::new(9.5, 0.0, 0.0),
            Vec3::new(9.1, 0.0, 0.0),
            0.0,
            SPARRING_MIN_SEP_M,
            1.0,
            &arena,
            |_, _| Some(0.0),
        );
        assert!(near_wall.x <= 10.0 - 0.42 + 1e-4);
    }

    #[test]
    fn saber_hide_and_restore_lifecycle_for_force_lightning() {
        // Ignited lightsaber hides during Force Lightning/Storm AND Force Push/Whirlwind/Wave,
        // but stays on for Speed / Valor / Heal and never hides when unarmed or already off.
        assert!(should_hide_saber_for_power(ForcePower::Lightning, WeaponWield::OneHand, true));
        assert!(should_hide_saber_for_power(ForcePower::Push, WeaponWield::OneHand, true));
        assert!(!should_hide_saber_for_power(ForcePower::Speed, WeaponWield::OneHand, true));
        assert!(!should_hide_saber_for_power(ForcePower::Valor, WeaponWield::OneHand, true));
        assert!(!should_hide_saber_for_power(ForcePower::Heal, WeaponWield::OneHand, true));
        assert!(!should_hide_saber_for_power(ForcePower::Lightning, WeaponWield::OneHand, false));
        assert!(!should_hide_saber_for_power(ForcePower::Push, WeaponWield::UnarmedStyle, true));

        // While hidden for cast, effective blade visual is OFF even though logical `saber_ignited` remains true!
        assert!(!effective_saber_blade_on(WeaponWield::OneHand, true, true));
        // Still actively casting Lightning/Storm or Push/Wave -> do not restore yet.
        assert!(!should_restore_saber_after_cast(true, Some("FORCE LIGHTNING")));
        assert!(!should_restore_saber_after_cast(true, Some("FORCE WAVE")));
        // Cast finished (`None`) or interrupted by another clip -> immediately restore blade!
        assert!(should_restore_saber_after_cast(true, None));
        assert!(should_restore_saber_after_cast(true, Some("MASTER FORCE SPEED")));
        // Once restored (`saber_hidden_for_cast = false`), effective blade visual is ON again!
        assert!(effective_saber_blade_on(WeaponWield::OneHand, true, false));
    }

    #[test]
    fn v31_saber_trail_gating_hunched_enemy_status_and_popup_stagger() {
        // 1. Saber motion trails emit ONLY during active melee swings/parries — NEVER on stance,
        // form switch suppression, windup, recovery, guard, evades, wheel, or Force casts!
        assert!(should_emit_saber_trail(true, false, false, false, MovePhase::Active, None, 0.0));
        assert!(should_emit_saber_trail(true, false, false, false, MovePhase::FollowThrough, None, 0.0));
        assert!(should_emit_saber_trail(true, false, false, false, MovePhase::Stance, Some("rk_ls_parry"), 0.0));
        assert!(should_emit_saber_trail(true, false, false, false, MovePhase::Stance, Some("rk_ls_hvy_spin"), 0.0));
        assert!(!should_emit_saber_trail(true, false, false, false, MovePhase::Stance, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, false, false, MovePhase::Windup, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, false, false, MovePhase::Recovery, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, false, false, MovePhase::Active, None, 0.15));
        assert!(!should_emit_saber_trail(true, true, false, false, MovePhase::Active, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, true, false, MovePhase::Active, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, false, true, MovePhase::Active, None, 0.0));
        assert!(!should_emit_saber_trail(true, false, false, false, MovePhase::Active, Some("rk_force_wave"), 0.0));
        assert!(!should_emit_saber_trail(false, false, false, false, MovePhase::Active, None, 0.0));

        // 2. Enemy status posture selection: Force Wave knockback -> "whirlwind", Storm -> "choke",
        // Guard Broken -> held "kneel" (50% height drop on BOTH rigs!), Shock Stun -> "horror"!
        assert_eq!(select_enemy_status_spec(0.5, 0.0, 1.8, 0.0, "g2d1").map(|s| s.anims[0]), Some("whirlwind"));
        assert_eq!(select_enemy_status_anims(0.8, 1.5, 1.2, "g2d1").map(|a| a[0]), Some("choke"));
        let gb_spec = select_enemy_status_spec(0.0, 0.0, 1.5, 0.0, "g8d1").expect("guard broken spec");
        assert_eq!(gb_spec.anims[0], "kneel");
        assert!(gb_spec.hold_end, "guard-broken kneel must hold collapsed pose on knees!");
        assert_eq!(select_enemy_status_anims(0.0, 0.0, 1.0, "g8d1").map(|a| a[0]), Some("horror"));
        assert_eq!(select_enemy_status_anims(0.0, 0.0, 0.0, "g2d1"), None);

        // 3. Screen-space floating damage/status popup vertical staggering (`>= 32 px` vertical, `140 px` horizontal!).
        let stacked = vec![
            (0usize, 640.0, 300.0, 180.0, 0.05), // PARRY! POISE BROKEN
            (1usize, 644.0, 296.0, 64.0, 0.12),  // PUNISH -55
            (2usize, 638.0, 298.0, 64.0, 0.30),  // -38
        ];
        let laid = crate::redeemed_hud::stagger_popup_screen_positions(&stacked);
        assert_eq!(laid.len(), 3);
        assert!((laid[0].2 - laid[1].2).abs() >= 31.5, "popup 0 and 1 must stagger by >= 32 px: {laid:?}");
        assert!((laid[1].2 - laid[2].2).abs() >= 31.5, "popup 1 and 2 must stagger by >= 32 px: {laid:?}");
        assert!((laid[0].2 - laid[2].2).abs() >= 63.0, "popup 0 and 2 must stagger by >= 64 px: {laid:?}");
        assert!(laid[1].1 > 644.0 && laid[2].1 < 638.0, "subsequent bumped popups alternate horizontally: {laid:?}");

        // 4. V3.2 polish invariants: post-cast 0.20s saber re-ignition gate, crimson telegraph VFX,
        // high-luminance popup colors + full alpha for first 75%, and Tab 4 button inset inside row border!
        assert!((SABER_POST_CAST_REIGNITE_DELAY_S - 0.20).abs() < 1e-4);
        assert!(!should_restore_saber_now(true, None, 0.15), "must wait for 0.20s post-cast re-ignition delay");
        assert!(should_restore_saber_now(true, None, 0.0), "restores cleanly once re-ignition delay hits 0");
        assert_eq!(UNBLOCKABLE_TELEGRAPH_VFX, 2062, "unblockable telegraph must use fiery crimson-amber 2062, not blue 1015");
        assert_eq!(crate::redeemed_hud::popup_color_rgb("-42", false, false), [0.98, 0.99, 1.0]);
        assert_eq!(crate::redeemed_hud::popup_color_rgb("CRIT -87!", true, false), [1.0, 0.90, 0.24]);
        assert_eq!(crate::redeemed_hud::popup_color_rgb("STORM -118", false, true), [0.88, 0.78, 1.0]);
        assert_eq!(crate::redeemed_hud::popup_color_rgb("WAVE BREAK -64", false, true), [0.45, 0.96, 1.0]);
        assert_eq!(crate::redeemed_hud::popup_color_rgb("GUARD BREAK -32", false, false), [1.0, 0.82, 0.22]);
        assert_eq!(crate::redeemed_hud::popup_color_rgb("BLOCKED! -6", false, false), [0.85, 0.92, 0.98]);
        assert!((crate::redeemed_hud::popup_alpha(0.80, 1.25) - 1.0).abs() < 1e-4, "full alpha for first 75% of lifetime");
        assert!(crate::redeemed_hud::popup_alpha(1.15, 1.25) < 0.5, "smooth fade in final 0.25 s");
        for idx in 0..5 {
            let btn = crate::redeemed_hud::power_upgrade_btn_rect(idx);
            let row_right = 664.0 + 536.0;
            assert!(
                btn[0] + btn[2] <= row_right - 8.0,
                "Tab 4 row {idx} upgrade button right {} must sit >= 8 px inside row right {row_right}",
                btn[0] + btn[2]
            );
        }

        // 5. Force Channel Tab 4 copy contract.
        assert!(ForceForm::Channel.detail_line().contains("+500% COMBAT FP REGEN (6X)"));
        assert!((2.5 * ForceForm::Channel.modifiers().combat_fp_regen_mult - 15.0).abs() < 1e-4);
    }

    #[test]
    fn lock_drive_tokens_resolve_by_name_and_index() {
        let roster = [("SITH MARAUDER", true), ("ECHANI DUELIST", true)];
        assert_eq!(resolve_enemy_lock_spec(&roster, "sith"), Some(0));
        assert_eq!(resolve_enemy_lock_spec(&roster, "marauder"), Some(0));
        assert_eq!(resolve_enemy_lock_spec(&roster, "echani"), Some(1));
        assert_eq!(resolve_enemy_lock_spec(&roster, "0"), Some(0));
        assert_eq!(resolve_enemy_lock_spec(&roster, "1"), Some(1));
        assert_eq!(resolve_enemy_lock_spec(&roster, "99"), None);
        assert_eq!(resolve_enemy_lock_spec(&roster, "droid"), None);
    }

    #[test]
    fn duel_lock_camera_eases_smoothly_to_plus_18_over_the_shoulder() {
        // Target straight along +Y -> `yaw_of((0, 1)) = 0 deg` -> desired = `+18.0 deg`.
        let mut yaw = 0.0f32;
        let player = Vec3::ZERO;
        let target = Vec3::new(0.0, 4.6, 0.0);
        for _ in 0..60 {
            yaw = ease_duel_lock_yaw(yaw, player, target, 1.0 / 30.0);
        }
        assert!((yaw - 18.0).abs() < 0.05, "expected ~18.0 deg, got {yaw:.3}");

        // Shortest-arc wraparound test across +-180 deg boundary (target along -Y -> yaw_of = 180/-180 -> desired = -162/+198).
        let next = ease_duel_lock_yaw(-175.0, player, Vec3::new(0.0, -4.6, 0.0), 0.1);
        assert!(
            next > -175.0 && next < -160.0,
            "expected smooth shortest-arc turn toward -162 deg, got {next:.3}"
        );
    }

    #[test]
    fn defeated_sparring_enemies_excluded_from_generic_creature_hit_scan() {
        // Instance 118 = living Sith Marauder, instance 119 = defeated Echani Duelist.
        let roster = [(118usize, true), (119usize, false)];
        assert!(
            is_excluded_generic_creature(119, &roster),
            "defeated sparring enemy must NEVER fall into generic creature flinch/shake scan"
        );
        assert!(
            is_excluded_generic_creature(118, &roster),
            "living sparring enemy is handled by sparring arc scan, not generic fallback"
        );
        assert!(
            !is_excluded_generic_creature(42, &roster),
            "non-sparring ambient module creature remains eligible"
        );
    }

    #[test]
    fn root_motion_personal_space_clamp_enforces_living_and_corpse_radii() {
        let arena = tsl_anim::AabbWalkmeshClamp {
            min_x: -12.0,
            max_x: 12.0,
            min_y: -12.0,
            max_y: 12.0,
            ground_z: 0.0,
        };
        assert!((SPARRING_MIN_SEP_M - 1.25).abs() < 1e-4);
        assert!((SPARRING_MIN_SEP_UNARMED_M - 0.68).abs() < 1e-4);
        assert!((CORPSE_MIN_SEP_M - 1.75).abs() < 1e-4);
        assert!((KO_PUSH_DIST_M - 2.05).abs() < 1e-4);
        assert!((0.72..=0.86).contains(&MAGNETISM_SPACING_UNARMED_M));

        let living_enemy = Vec3::new(0.0, 2.0, 0.0);
        let dead_enemy = Vec3::new(5.0, 0.0, 0.0);
        let enemies = [(living_enemy, true), (dead_enemy, false)];

        // 1. Forward combat lunge into living enemy torso is clamped cleanly outside >= 1.25 m!
        let prev = Vec3::new(0.0, 0.2, 0.0);
        let lunge_into_torso = Vec3::new(0.0, 1.5, 0.0);
        let clamped = clamp_player_against_enemies(
            lunge_into_torso,
            prev,
            &enemies,
            SPARRING_MIN_SEP_M,
            CORPSE_MIN_SEP_M,
            &arena,
            |_, _| Some(0.0),
        );
        let sep_living = (clamped - living_enemy).truncate().length();
        assert!(sep_living >= SPARRING_MIN_SEP_M - 1e-4, "expected >= 1.25 m, got {sep_living:.4}");
        assert!(clamped.y < living_enemy.y, "must remain on approach side without tunneling");

        // 2. Overshooting past enemy center pulls back onto approach side instead of popping through!
        let overshoot = Vec3::new(0.0, 2.3, 0.0);
        let anti_tunnel = clamp_player_against_enemies(
            overshoot,
            prev,
            &enemies,
            SPARRING_MIN_SEP_M,
            CORPSE_MIN_SEP_M,
            &arena,
            |_, _| Some(0.0),
        );
        assert!(anti_tunnel.y <= living_enemy.y - SPARRING_MIN_SEP_M + 1e-3);

        // 3. Sweeping into a defeated corpse is deflected outside >= 1.75 m!
        let prev_c = Vec3::new(3.0, 0.0, 0.0);
        let into_corpse = Vec3::new(4.2, 0.0, 0.0);
        let clamped_corpse = clamp_player_against_enemies(
            into_corpse,
            prev_c,
            &enemies,
            SPARRING_MIN_SEP_M,
            CORPSE_MIN_SEP_M,
            &arena,
            |_, _| Some(0.0),
        );
        let sep_corpse = (clamped_corpse - dead_enemy).truncate().length();
        assert!(sep_corpse >= CORPSE_MIN_SEP_M - 1e-4, "expected >= 1.75 m from corpse, got {sep_corpse:.4}");

        // 4. KO push moves defeated enemy 2.05 m cleanly away from player, corpse separation includes
        // both root and forward fallen-torso circles, and safe respawn shifts >= 2.6 m!
        let ko_pushed = push_defeated_enemy_away(
            Vec3::new(0.0, 1.58, 0.0),
            Vec3::ZERO,
            std::f32::consts::FRAC_PI_2,
            KO_PUSH_DIST_M,
            &arena,
            |_, _| Some(0.0),
        );
        assert!((ko_pushed.y - 3.63).abs() < 1e-3, "expected KO push to y=3.63, got {:.3}", ko_pushed.y);

        let corpse_circles = build_enemy_separation_circles(&[(Vec3::new(0.0, 3.63, 0.0), -std::f32::consts::FRAC_PI_2, false)]);
        assert_eq!(corpse_circles.len(), 3, "fallen corpse must emit root, feet (+0.65m), and head (-0.85m) circles");
        assert!((corpse_circles[1].0.y - 2.98).abs() < 1e-3, "corpse feet circle extends +0.65 m along facing");
        assert!((corpse_circles[2].0.y - 4.48).abs() < 1e-3, "corpse head circle extends -0.85 m along -facing");

        let respawn_near = compute_safe_respawn_pos(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.5, 0.0),
            std::f32::consts::FRAC_PI_2,
            &arena,
            |_, _| Some(0.0),
        );
        assert!(
            (respawn_near - Vec3::new(0.0, 0.5, 0.0)).truncate().length() >= 2.6,
            "respawn near player must shift safely away (got {respawn_near:?})"
        );
    }

    #[test]
    fn instant_saber_retraction_snaps_off_animation_and_clears_trail() {
        let Some(game) = tsl_render::steam_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Ok(mut res) = Resources::new(&game, None, DEFAULT_TEXTURE_PACK) else { return };
        let area = tsl_render::area::Area {
            sim: None,
            module: String::new(),
            name: "saber snap test".into(),
            layout: Default::default(),
            visibility: None,
            lighting: Default::default(),
            rooms: Vec::new(),
            objects: Vec::new(),
            entry: None,
            warnings: Vec::new(),
            head_tracks: Default::default(),
            creature_audio: Default::default(),
        };
        let mut scene = Scene::build(&mut res, &area, 0.0);
        let placed = Placed {
            object: None,
            kind: ObjectKind::Item,
            model: PLAYTEST_SABER_MODEL.to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: Some("powered".to_string()),
            template: PLAYTEST_SABER_MODEL.to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let Some(saber_inst) = scene.add(&mut res, placed, None) else { return };
        scene.set_animation(saber_inst, &["powered"]);
        scene.update(0.10);
        // Simulate active saber motion trail samples in the ring before Force Lightning cast.
        scene.set_transform(saber_inst, Vec3::new(0.4, 0.0, 1.0), 0.4);
        scene.update(0.12);
        scene.set_transform(saber_inst, Vec3::new(0.8, 0.0, 1.0), 0.8);
        scene.update(0.14);
        assert!(
            scene.sabers.blades.iter().any(|b| scene.items[b.item].instance == saber_inst && b.trail.count >= 2),
            "expected active saber trail before retraction"
        );

        // Snap retracted immediately on frame 0!
        snap_saber_retracted(&mut scene, saber_inst);
        let inst = &scene.instances[saber_inst];
        let off_len = tsl_render::anim::find_animation(&inst.chain, "off").map_or(0.0, |a| a.length);
        assert_eq!(inst.animations, vec!["off".to_string()]);
        assert!((inst.clock - off_len).abs() < 1e-5, "clock must snap directly to end of off anim");
        assert_eq!(inst.weight, 1.0, "weight must be 1.0 so zero powered pose blends in");
        assert_eq!(inst.transition, 0.0, "transition must be 0.0 for instant retraction");
        assert!(inst.once);
        assert!(inst.pose.is_none());
        assert!(
            scene
                .sabers
                .blades
                .iter()
                .filter(|b| scene.items[b.item].instance == saber_inst)
                .all(|b| b.trail.count == 0),
            "all saber blade trails must be cleared immediately on cast frame 0"
        );
    }

    #[test]
    fn v4_360_camera_relative_evade_projection_all_angles_and_rotated_cameras() {
        // Player facing +Y (pi/2), camera looking +Y (look_yaw = 0 deg -> cam_fwd = (0,1), cam_right = (1,0)).
        let facing_north = std::f32::consts::FRAC_PI_2;

        // 1. Neutral stick -> Backstep (-player_fwd = (0, -1))
        let r_neu = resolve_360_evade_direction(Vec2::new(0.05, 0.05), 0.0, facing_north, None);
        assert_eq!(r_neu.input, CombatInput::EvadeBack);
        assert!((r_neu.world_dir - Vec2::new(0.0, -1.0)).length() < 1e-4);

        // 2. Forward stick (0, +1) -> EvadeForward along +Y
        let r_fwd = resolve_360_evade_direction(Vec2::new(0.0, 1.0), 0.0, facing_north, None);
        assert_eq!(r_fwd.input, CombatInput::EvadeForward);
        assert!((r_fwd.world_dir - Vec2::new(0.0, 1.0)).length() < 1e-4);

        // 3. Back, Left, Right, and 45-deg Diagonal!
        let r_back = resolve_360_evade_direction(Vec2::new(0.0, -1.0), 0.0, facing_north, None);
        assert_eq!(r_back.input, CombatInput::EvadeBack);
        assert!((r_back.world_dir - Vec2::new(0.0, -1.0)).length() < 1e-4);

        let r_right = resolve_360_evade_direction(Vec2::new(1.0, 0.0), 0.0, facing_north, None);
        assert_eq!(r_right.input, CombatInput::EvadeRight);
        assert!((r_right.world_dir - Vec2::new(1.0, 0.0)).length() < 1e-4);

        let r_left = resolve_360_evade_direction(Vec2::new(-1.0, 0.0), 0.0, facing_north, None);
        assert_eq!(r_left.input, CombatInput::EvadeLeft);
        assert!((r_left.world_dir - Vec2::new(-1.0, 0.0)).length() < 1e-4);

        let r_diag = resolve_360_evade_direction(Vec2::new(1.0, 0.4), 0.0, facing_north, None);
        let expected_diag = Vec2::new(1.0, 0.4).normalize();
        assert_eq!(r_diag.input, CombatInput::EvadeRight);
        assert!((r_diag.world_dir - expected_diag).length() < 1e-4, "360 diagonal world_dir must match exact stick aim");

        // 4. Camera rotated +90 deg CCW (look_yaw = 90 deg -> cam_fwd = (-1, 0) West, cam_right = (0, 1) North)!
        // Pushing stick RIGHT (1, 0) aims camera-right = +Y (player's forward!) -> EvadeForward along +Y!
        let r_cam90_r = resolve_360_evade_direction(Vec2::new(1.0, 0.0), 90.0, facing_north, None);
        assert_eq!(r_cam90_r.input, CombatInput::EvadeForward);
        assert!((r_cam90_r.world_dir - Vec2::new(0.0, 1.0)).length() < 1e-4);
        // Pushing stick UP (0, 1) aims camera-forward = -X (player's left!) -> EvadeLeft along -X!
        let r_cam90_f = resolve_360_evade_direction(Vec2::new(0.0, 1.0), 90.0, facing_north, None);
        assert_eq!(r_cam90_f.input, CombatInput::EvadeLeft);
        assert!((r_cam90_f.world_dir - Vec2::new(-1.0, 0.0)).length() < 1e-4);

        // 5. Camera rotated 180 deg (look_yaw = 180 deg -> cam_fwd = (0, -1) South, cam_right = (-1, 0) West)!
        // Pushing stick UP (0, 1) aims South (-Y = behind player!) -> EvadeBack along -Y!
        let r_cam180_f = resolve_360_evade_direction(Vec2::new(0.0, 1.0), 180.0, facing_north, None);
        assert_eq!(r_cam180_f.input, CombatInput::EvadeBack);
        assert!((r_cam180_f.world_dir - Vec2::new(0.0, -1.0)).length() < 1e-4);
        // Pushing stick DOWN (0, -1) aims North (+Y = player forward!) -> EvadeForward along +Y!
        let r_cam180_b = resolve_360_evade_direction(Vec2::new(0.0, -1.0), 180.0, facing_north, None);
        assert_eq!(r_cam180_b.input, CombatInput::EvadeForward);
        assert!((r_cam180_b.world_dir - Vec2::new(0.0, 1.0)).length() < 1e-4);
    }

    #[test]
    fn v4_force_jump_aerial_vault_eligibility_airborne_window_and_tab4_toggle() {
        let facing_north = std::f32::consts::FRAC_PI_2;
        let enemy_dir = Vec2::new(0.0, 1.0);

        // 1. Default stats have force_jump_unlocked = true!
        let stats = CharacterCombatStats::default();
        assert!(stats.force_jump_unlocked, "Force Jump Vault must default to unlocked");

        // 2. Pushing Forward with eligible locked enemy -> CombatInput::EvadeVault targeting enemy!
        let vault = resolve_360_evade_direction(Vec2::new(0.0, 1.0), 0.0, facing_north, Some((0, enemy_dir)));
        assert_eq!(vault.input, CombatInput::EvadeVault);
        assert!(vault.is_vault);
        assert_eq!(vault.vault_target, Some(0));

        // 3. Without eligible target (locked off / force_jump disabled / out of range) -> clean EvadeForward fallback!
        let fwd = resolve_360_evade_direction(Vec2::new(0.0, 1.0), 0.0, facing_north, None);
        assert_eq!(fwd.input, CombatInput::EvadeForward);
        assert!(!fwd.is_vault);
        assert_eq!(fwd.vault_target, None);

        // 4. Pushing sideways even with eligible locked enemy -> lateral evade, NOT vault!
        let side = resolve_360_evade_direction(Vec2::new(1.0, 0.0), 0.0, facing_north, Some((0, enemy_dir)));
        assert_eq!(side.input, CombatInput::EvadeRight);
        assert!(!side.is_vault);

        // 5. Airborne capsule-ignore window covers t in 0.12..=0.78 cleanly!
        assert!(!is_vault_airborne(0.05, 1.0));
        assert!(is_vault_airborne(0.15, 1.0));
        assert!(is_vault_airborne(0.50, 1.0));
        assert!(is_vault_airborne(0.75, 1.0));
        assert!(!is_vault_airborne(0.85, 1.0));

        // 6. Tab 4 clickable FORCE JUMP VAULT toggle emits MenuEvent::ToggleForceJump!
        let dir = std::env::temp_dir().join("tsl_redeemed_v4_tab4_fj_test");
        let _ = fs::create_dir_all(&dir);
        let mut menu = ControlsMenuState::new(ControlsConfig::default(), dir.join("c.toml"), dir.join("n.png"));
        menu.open = true;
        menu.tab = MenuTab::Stats;
        let [fx, fy, fw, fh] = FORCE_JUMP_TOGGLE_RECT;
        menu.on_mouse_move(fx + fw * 0.5, fy + fh * 0.5, (1280, 720));
        assert!(menu.hovered_force_jump_btn);
        assert_eq!(menu.on_click(), MenuEvent::ToggleForceJump);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v4_combo_depth_scaling_and_heart_piercer_deep_finisher_crit() {
        let s = CharacterCombatStats::default();

        // Exact exponential combo-depth damage & crit bonus curve!
        assert_eq!(combo_depth_scaling(1, false), (0.70, 0.0));
        assert_eq!(combo_depth_scaling(2, false), (0.85, 0.05));
        assert_eq!(combo_depth_scaling(3, false), (1.05, 0.12));
        assert_eq!(combo_depth_scaling(4, false), (1.35, 0.25));
        assert_eq!(combo_depth_scaling(5, false), (1.85, 0.55));
        assert_eq!(combo_depth_scaling(1, true), (1.15, 0.0));

        // Makashi X-Y-X-X-Y HEART PIERCER (Step 5): +55% crit pushes total crit into ~74% range!
        let base_crit = s.effective_crit_chance(LightsaberForm::Makashi);
        let hp_crit = s.effective_crit_chance_v4(LightsaberForm::Makashi, 0.55, false);
        assert!((hp_crit - (base_crit + 0.55)).abs() < 1e-4);
        assert!(hp_crit >= 0.70, "HEART PIERCER crit chance must be >= 70%, got {:.2}%", hp_crit * 100.0);

        // Force-Jump Vault FLANK ADVANTAGE adds +35% crit (clamped cleanly <= 95%)!
        let flank_crit = s.effective_crit_chance_v4(LightsaberForm::Makashi, 0.0, true);
        assert!((flank_crit - (base_crit + 0.35)).abs() < 1e-4);
        let stacked_crit = s.effective_crit_chance_v4(LightsaberForm::Juyo, 0.55, true);
        assert!((stacked_crit - 0.95).abs() < 1e-4);

        // Step 5 finisher damage scales monotonically above Step 1!
        let d1 = s.compute_melee_damage_v4(LightsaberForm::Makashi, true, false, true, false, false, false, 0.70);
        let d5 = s.compute_melee_damage_v4(LightsaberForm::Makashi, true, true, true, true, false, false, 1.85);
        assert!(d5 > d1 * 4, "Step 5 HEART PIERCER CRIT ({d5}) must tower over Step 1 light ({d1})");

        // Heavy damage popup color is vivid orange-gold [1.0, 0.58, 0.18] (NOT dark crimson)!
        assert_eq!(
            crate::redeemed_hud::popup_color_rgb_ex("-58", false, false, true),
            [1.0, 0.58, 0.18]
        );
        assert_eq!(
            crate::redeemed_hud::popup_color_rgb_ex("HEART PIERCER CRIT -240!", true, false, true),
            [1.0, 0.90, 0.24]
        );
    }

    #[test]
    fn v4_4_enemy_gauntlet_roster_attack_tokens_and_mandalorian_blaster_deflection_reflection() {
        // 1. 3-state SparringMode cycle: Training -> ActiveDuel -> Gauntlet -> Training!
        assert_eq!(SparringMode::Training.next(), SparringMode::ActiveDuel);
        assert_eq!(SparringMode::ActiveDuel.next(), SparringMode::Gauntlet);
        assert_eq!(SparringMode::Gauntlet.next(), SparringMode::Training);
        assert!(!SparringMode::Training.is_combat_ai_active());
        assert!(SparringMode::ActiveDuel.is_combat_ai_active());
        assert!(SparringMode::Gauntlet.is_combat_ai_active());

        // 2. Roster membership: Training & ActiveDuel = 2v1; Gauntlet = all 4 distinct archetypes!
        let all_arch = [
            EnemyArchetype::SithMarauder,
            EnemyArchetype::EchaniMaster,
            EnemyArchetype::MakashiDuelist,
            EnemyArchetype::MandalorianGunslinger,
        ];
        assert_eq!(all_arch.iter().filter(|a| a.active_in_mode(SparringMode::Training)).count(), 2);
        assert_eq!(all_arch.iter().filter(|a| a.active_in_mode(SparringMode::ActiveDuel)).count(), 2);
        assert_eq!(all_arch.iter().filter(|a| a.active_in_mode(SparringMode::Gauntlet)).count(), 4);

        // 3. Jade-Empire Attack-Token Coordinator: up to 2 melee + 1 ranged attacking simultaneously!
        let active_roster = [
            (EnemyArchetype::SithMarauder, true, true),
            (EnemyArchetype::EchaniMaster, true, true),
            (EnemyArchetype::MakashiDuelist, true, false),
            (EnemyArchetype::MandalorianGunslinger, true, true),
        ];
        let (melee_tok, ranged_tok) = count_active_attack_tokens(&active_roster);
        assert_eq!((melee_tok, ranged_tok), (2, 1));

        // 4. Mandalorian Gunslinger Rapid Shot vs Power Blast defense resolution!
        // - Held LT Guard (outside parry window) -> DeflectedZero (0 damage!)
        assert_eq!(
            resolve_blaster_bolt_defense(false, false, true, 0.50, 0.22, 16),
            BlasterDefenseOutcome::DeflectedZero
        );
        // - Perfect Parry (LT within 0.22s / 0.30s Soresu) -> Reflected straight back for 65 dmg!
        assert_eq!(
            resolve_blaster_bolt_defense(false, false, true, 0.12, 0.22, 16),
            BlasterDefenseOutcome::Reflected { reflect_dmg: 65 }
        );
        // - Evade i-frames -> PerfectEvade (works against BOTH Rapid Shot AND Unblockable Power Blast!)
        assert_eq!(
            resolve_blaster_bolt_defense(true, true, false, 0.0, 0.22, 38),
            BlasterDefenseOutcome::PerfectEvade
        );
        // - Unblockable Power Blast into held LT Guard -> GuardShatter (must B Evade!)
        assert_eq!(
            resolve_blaster_bolt_defense(true, false, true, 0.05, 0.22, 38),
            BlasterDefenseOutcome::GuardShatter { dmg: 38 }
        );
        // - Unblocked Rapid Shot -> Hit
        assert_eq!(
            resolve_blaster_bolt_defense(false, false, false, 0.0, 0.22, 16),
            BlasterDefenseOutcome::Hit { dmg: 16 }
        );

        // 5. Verify Makashi Duelist & Mandalorian Gunslinger models load cleanly from KOTOR II install!
        if let Some(game) = tsl_render::steam_install().filter(|g| g.join("chitin.key").is_file())
            && let Ok(mut res) = Resources::new(&game, None, DEFAULT_TEXTURE_PACK)
        {
            assert!(res.model("p_visasbb").is_some(), "p_visasbb (Makashi Duelist) must load");
            assert!(res.model("p_visash").is_some(), "p_visash head must load");
            assert!(res.model(VIOLET_SABER_MODEL).is_some(), "w_lghtsbr_005 violet saber must load");
            assert!(res.model("p_mandalorebb").is_some(), "p_mandalorebb (Mandalorian Gunslinger) must load");
            assert!(res.model(MANDO_RIFLE_MODEL).is_some(), "w_blstrrfl_001 blaster rifle must load");
            assert!(res.model(BLASTER_BOLT_MODEL).is_some(), "w_laserfire_r red blaster bolt must load");
        }
    }

    #[test]
    fn v5_audio_settings_toml_roundtrip_and_tab5_slider_controls() {
        // 1. Default AudioSettings keep Force Powers attenuated (50%) and roundtrip cleanly via TOML.
        let mut cfg = ControlsConfig::default();
        assert!((cfg.audio.force_sfx - 0.50).abs() < 1e-4);
        cfg.audio.set(0, 0.72); // Master
        cfg.audio.set(2, 0.35); // Force Powers
        cfg.audio.set(3, 0.60); // Music
        let parsed = ControlsConfig::from_toml(&cfg.to_toml());
        assert!((parsed.audio.master - 0.72).abs() < 1e-3);
        assert!((parsed.audio.force_sfx - 0.35).abs() < 1e-3);
        assert!((parsed.audio.music - 0.60).abs() < 1e-3);

        // 2. Tab 5 switching, keyboard/gamepad step, and mouse track drag scrub.
        let dir = std::env::temp_dir().join("tsl_redeemed_v5_audio_tab_test");
        let _ = fs::create_dir_all(&dir);
        let mut menu = ControlsMenuState::new(ControlsConfig::default(), dir.join("c.toml"), dir.join("n.png"));
        menu.open = true;
        menu.handle_key(KeyCode::Digit5, KeyCode::Tab);
        assert_eq!(menu.tab, MenuTab::Audio);

        // Click Force Powers slider track (row 2) at 25% along the bar!
        let [tx, ty, tw, th] = crate::redeemed_hud::audio_slider_track_rect(2);
        menu.on_mouse_move(tx + tw * 0.25, ty + th * 0.5, (1280, 720));
        assert_eq!(menu.on_click(), MenuEvent::ControlsChanged);
        assert!((menu.controls.audio.force_sfx - 0.25).abs() < 0.02);

        // Drag mouse while holding left button to 40%, then release!
        menu.on_mouse_move(tx + tw * 0.40, ty + th * 0.5, (1280, 720));
        assert!((menu.controls.audio.force_sfx - 0.40).abs() < 0.02);
        assert_eq!(menu.on_mouse_release(), MenuEvent::ControlsChanged);

        // Click [+] button on row 2 -> +5% -> 45%!
        let [px, py, pw, ph] = crate::redeemed_hud::audio_plus_rect(2);
        menu.on_mouse_move(px + pw * 0.5, py + ph * 0.5, (1280, 720));
        assert_eq!(menu.on_click(), MenuEvent::ControlsChanged);
        assert!((menu.controls.audio.force_sfx - 0.45).abs() < 0.02);

        // Keyboard R resets audio defaults cleanly!
        assert_eq!(menu.handle_key(KeyCode::KeyR, KeyCode::Tab), MenuEvent::ControlsChanged);
        assert!((menu.controls.audio.force_sfx - 0.50).abs() < 1e-4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn v5_swept_blade_and_unarmed_limb_hitboxes_prevent_tunneling_and_detect_exact_contact() {
        // Enemy torso capsule centered at (0, 1.4, 0.9..1.55), r = 0.27.
        let torso = HurtCapsule {
            a: Vec3::new(0.0, 1.4, 0.90),
            b: Vec3::new(0.0, 1.4, 1.55),
            radius: 0.27,
            zone: HitZone::Torso,
        };
        let guard_blade = HurtCapsule {
            a: Vec3::new(-0.15, 1.12, 0.95),
            b: Vec3::new(0.25, 1.12, 1.65),
            radius: 0.15,
            zone: HitZone::BladeClash,
        };

        // 1. High-speed horizontal lightsaber sweep from far right (+1.0 X) to far left (-1.0 X) in 1 frame:
        // endpoints alone are > 1.0 m away, so naive single-frame checks tunnel, while 5-substep sweep catches it!
        let prev_hilt = Vec3::new(0.45, 0.40, 1.25);
        let prev_tip = Vec3::new(1.15, 1.35, 1.25);
        let cur_hilt = Vec3::new(-0.45, 0.40, 1.25);
        let cur_tip = Vec3::new(-1.15, 1.35, 1.25);
        let hit = swept_segment_vs_capsules(prev_hilt, prev_tip, cur_hilt, cur_tip, 0.11, &[torso], 5);
        let (pt, zone) = hit.expect("5-substep sweep must catch fast blade slicing straight through torso");
        assert_eq!(zone, HitZone::Torso);
        assert!((pt.x).abs() < 0.35 && (pt.y - 1.3).abs() < 0.35 && (pt.z - 1.25).abs() < 0.25);

        // 2. Same sweep with enemy actively blocking: BladeClash takes exact contact priority on the guard blade!
        let clash = swept_segment_vs_capsules(prev_hilt, prev_tip, cur_hilt, cur_tip, 0.11, &[torso, guard_blade], 5);
        let (cpt, czone) = clash.expect("blade-on-blade sweep must register BladeClash");
        assert_eq!(czone, HitZone::BladeClash);
        assert!((cpt.y - 1.12).abs() < 0.25, "clash sparks must spawn at real blade crossing, got {cpt:?}");

        // 3. Air whiff 2.4 m away registers ZERO hit (no phantom 3.4 m cone hits!).
        let far_torso = HurtCapsule {
            a: Vec3::new(0.0, 3.2, 0.90),
            b: Vec3::new(0.0, 3.2, 1.55),
            radius: 0.27,
            zone: HitZone::Torso,
        };
        assert!(
            swept_segment_vs_capsules(prev_hilt, prev_tip, cur_hilt, cur_tip, 0.11, &[far_torso], 5).is_none(),
            "swinging in air far from enemy must NOT register a phantom hit"
        );

        // 4. Close-quarters unarmed punch (0.94 m spacing) physically connects squarely on enemy head/torso!
        let close_head = HurtCapsule {
            a: Vec3::new(0.0, 0.94, 1.48),
            b: Vec3::new(0.0, 0.94, 1.72),
            radius: 0.16,
            zone: HitZone::Head,
        };
        let punch_hit = swept_segment_vs_capsules(
            Vec3::new(0.15, 0.35, 1.52),
            Vec3::new(0.10, 0.62, 1.54),
            Vec3::new(0.12, 0.55, 1.56),
            Vec3::new(0.02, 0.88, 1.58),
            0.15,
            &[close_head],
            5,
        );
        let (ppt, pzone) = punch_hit.expect("unarmed punch at 0.94 m spacing must connect cleanly");
        assert_eq!(pzone, HitZone::Head);
        assert!((ppt.y - 0.90).abs() < 0.15);
    }
}
