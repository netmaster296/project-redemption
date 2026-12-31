//! Save-gated combat stagger rules and Echo Duelist critical-stagger mechanics
//! (Project Redemption Spec Sections 7.4 and 7.6).
//!
//! Provides pure, deterministic d20 Save-vs-DC resolution for:
//! - `EchoDuelistCrit`: Body Undivided Prestige (`Echo Duelist`) critical hits
//!   (`Will` save vs `10 + attacker_level / 2 + int_mod.max(0)`, plus unconditional
//!   `+8 FP` refund on crit or perfect parry).
//! - `EnemyHeavyHit`: enemy heavy strikes / power attacks (`Fortitude` save).
//! - `EnemyCrit`: enemy critical hits (`Fortitude` save).
//! - `GrenadeBlast`: thermal/frag/concussion/plasma grenade blasts (`Reflex` save).
//! - `SwoopChargeImpact`: Telos Surface swoop drive-by rams and heavy charges
//!   (higher of `Reflex` or `Fortitude`, with optional explicit `SaveKind` override).
//! - `ForceWaveImpact`: Force Push / Whirlwind / Wave kinetic blasts (`Fortitude` save;
//!   default `5 + caster_level + wis_or_cha_mod.max(0)` aligned with retail KOTOR II
//!   `engine/combat/src/cast.rs::spell_save_dc`, or exact `.with_dc_override(spell_save_dc)`
//!   passed by live Force-power callers).
//!
//! Also provides [`StaggerCooldownTracker`], a per-actor anti-stunlock grace window
//! (`2.0 s` post-stagger for standard actors, `4.0 s` post-stagger for bosses) so
//! neither the Exile, companions, nor bosses can ever be infinitely stunlocked.
//!
//! # Ready-to-Drop Integration (`engine/render/src/redeemed_playtest.rs`)
//!
//! Once `80bf724f`'s `rpg-rules` branch lands on `main`, wire enemy-staggers-party and
//! Echo Duelist crit staggers in 5 lines inside `redeemed_playtest.rs`:
//!
//! ```ignore
//! use tsl_rules::stagger::{
//!     DefenderSaves, StaggerRequest, StaggerSource, format_stagger_log,
//! };
//!
//! let req = StaggerRequest::new(
//!     StaggerSource::EnemyHeavyHit,
//!     enemy.level,
//!     enemy.str_mod,
//!     DefenderSaves::new(pc_fort, pc_ref, pc_will),
//!     roll_d20_seeded(rng_seed),
//! )
//! .with_immunity(in_evade_iframes || in_cutscene);
//! let res = self.stagger_cooldowns.resolve_and_track(PLAYER_ACTOR_ID, &req);
//! if res.staggered {
//!     self.trigger_player_stagger(res.clip_name, res.duration_s, res.evade_cancel_at_s);
//! }
//! if res.attacker_fp_refund > 0 {
//!     self.grant_echo_duelist_fp(res.attacker_fp_refund);
//! }
//! self.push_combat_log(format_stagger_log(&res));
//! ```

use std::collections::HashMap;
use std::fmt;

use crate::{Answer, Save, World};

/// Shared custom Echo Stagger animation clip in `pack/s_redeemed_combat.mdl`.
pub const ECHO_STAGGER_CLIP_NAME: &str = "rk_echo_stagger";

/// Full playback duration of `rk_echo_stagger` in seconds (`23f @ 30fps`).
pub const ECHO_STAGGER_DURATION_S: f32 = 0.767;

/// Elapsed time (seconds) at which a staggered actor may cancel recovery with an Evade
/// (`cc:evade@0.567s`, `73.9%` of clip).
pub const ECHO_STAGGER_EVADE_CANCEL_AT_S: f32 = 0.567;

/// Unconditional Force Point refund granted to an `Echo Duelist` on critical hit or perfect parry
/// (Spec Section 7.4).
pub const ECHO_DUELIST_CRIT_PARRY_FP_BONUS: i32 = 8;

/// Post-stagger anti-stunlock immunity window (seconds) for the Exile, companions, and standard
/// enemies after the stagger animation finishes.
pub const STAGGER_IMMUNITY_GRACE_S: f32 = 2.0;

/// Post-stagger anti-stunlock immunity window (seconds) for boss actors after stagger finishes.
pub const BOSS_STAGGER_IMMUNITY_S: f32 = 4.0;

const _: () = {
    assert!(ECHO_STAGGER_CLIP_NAME.len() <= 16);
    assert!(ECHO_STAGGER_EVADE_CANCEL_AT_S > 0.0);
    assert!(ECHO_STAGGER_EVADE_CANCEL_AT_S < ECHO_STAGGER_DURATION_S);
    assert!(ECHO_DUELIST_CRIT_PARRY_FP_BONUS == 8);
    assert!(STAGGER_IMMUNITY_GRACE_S > 0.0);
    assert!(BOSS_STAGGER_IMMUNITY_S >= STAGGER_IMMUNITY_GRACE_S);
};

/// KOTOR II d20 saving throw category used by save-gated stagger rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveKind {
    Fortitude,
    Reflex,
    Will,
}

impl SaveKind {
    /// Pure-ASCII combat-log name for this saving throw.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fortitude => "Fortitude",
            Self::Reflex => "Reflex",
            Self::Will => "Will",
        }
    }

    /// Converts to `tsl-rules`'s core [`Save`] enum (1 = Fort, 2 = Reflex, 3 = Will).
    #[inline]
    pub const fn as_rules_save(self) -> Save {
        match self {
            Self::Fortitude => Save::Fort,
            Self::Reflex => Save::Reflex,
            Self::Will => Save::Will,
        }
    }
}

impl From<Save> for SaveKind {
    #[inline]
    fn from(save: Save) -> Self {
        match save {
            Save::Fort => Self::Fortitude,
            Save::Reflex => Self::Reflex,
            Save::Will => Self::Will,
        }
    }
}

impl From<SaveKind> for Save {
    #[inline]
    fn from(kind: SaveKind) -> Self {
        kind.as_rules_save()
    }
}

impl fmt::Display for SaveKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Complete Fortitude / Reflex / Will saving throw bonus profile for a defender.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefenderSaves {
    pub fortitude: i32,
    pub reflex: i32,
    pub will: i32,
}

impl DefenderSaves {
    /// Constructs a defender saving throw profile.
    #[inline]
    pub const fn new(fortitude: i32, reflex: i32, will: i32) -> Self {
        Self { fortitude, reflex, will }
    }

    /// Returns the save bonus for a specific [`SaveKind`].
    #[inline]
    pub const fn bonus(self, kind: SaveKind) -> i32 {
        match kind {
            SaveKind::Fortitude => self.fortitude,
            SaveKind::Reflex => self.reflex,
            SaveKind::Will => self.will,
        }
    }
}

/// Reads a creature's current Fortitude / Reflex / Will totals from a `tsl-rules` [`World`].
pub fn defender_saves_from_world<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<DefenderSaves> {
    Ok(DefenderSaves {
        fortitude: crate::stats::fort_save(w, s, false)?,
        reflex: crate::stats::reflex_save(w, s, false)?,
        will: crate::stats::will_save(w, s, false)?,
    })
}

/// Combat event capable of triggering a save-gated Echo Stagger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StaggerSource {
    /// Body Undivided Prestige (`Echo Duelist`) critical hit (`Will` save vs
    /// `10 + attacker_level / 2 + int_mod.max(0)`, plus `+8 FP` refund).
    EchoDuelistCrit,
    /// Enemy heavy strike / Power Attack against Exile or party (`Fortitude` save vs
    /// `10 + attacker_level / 2 + str_or_power_mod.max(0)`).
    EnemyHeavyHit,
    /// Enemy critical hit against Exile or party (`Fortitude` save vs
    /// `12 + attacker_level / 2 + attacker_stat_mod.max(0)`).
    EnemyCrit,
    /// Thermal / frag / concussion / plasma grenade impact (`Reflex` save vs item DC or
    /// default `15 + attacker_level / 2`).
    GrenadeBlast,
    /// Telos Surface swoop drive-by ram or heavy charge impact (higher of `Reflex` or
    /// `Fortitude`, preferring `Reflex` on ties; DC `14 + attacker_level / 2`).
    SwoopChargeImpact,
    /// Force Push / Whirlwind / Wave kinetic blast (`Fortitude` save vs retail-aligned default
    /// `5 + caster_level + wis_or_cha_mod.max(0)`; live Force-power callers should pass
    /// `.with_dc_override(spell_save_dc)` from `engine/combat/src/cast.rs`).
    ForceWaveImpact,
}

impl StaggerSource {
    /// All stagger source variants in canonical order.
    pub const ALL: [Self; 6] = [
        Self::EchoDuelistCrit,
        Self::EnemyHeavyHit,
        Self::EnemyCrit,
        Self::GrenadeBlast,
        Self::SwoopChargeImpact,
        Self::ForceWaveImpact,
    ];

    /// Primary saving throw category associated with this stagger source.
    ///
    /// Note that [`StaggerSource::SwoopChargeImpact`] defaults to [`SaveKind::Reflex`] and
    /// falls back to [`SaveKind::Fortitude`] in [`Self::select_save`] whenever the defender's
    /// Fortitude bonus is strictly higher.
    #[inline]
    pub const fn primary_save_kind(self) -> SaveKind {
        match self {
            Self::EchoDuelistCrit => SaveKind::Will,
            Self::EnemyHeavyHit | Self::EnemyCrit | Self::ForceWaveImpact => SaveKind::Fortitude,
            Self::GrenadeBlast | Self::SwoopChargeImpact => SaveKind::Reflex,
        }
    }

    /// Selects the saving throw kind and matching defender bonus for this stagger source.
    ///
    /// For [`StaggerSource::SwoopChargeImpact`], picks the higher of `Reflex` and `Fortitude`
    /// (preferring `Reflex` on a tie) so agile scouts can sidestep while sturdy guardians can
    /// brace against a charging swoop.
    #[inline]
    pub const fn select_save(self, saves: DefenderSaves) -> (SaveKind, i32) {
        match self {
            Self::SwoopChargeImpact => {
                if saves.fortitude > saves.reflex {
                    (SaveKind::Fortitude, saves.fortitude)
                } else {
                    (SaveKind::Reflex, saves.reflex)
                }
            }
            _ => {
                let kind = self.primary_save_kind();
                (kind, saves.bonus(kind))
            }
        }
    }

    /// Computes the default d20 Difficulty Class for this source (negative ability modifiers
    /// are clamped safely to `0`).
    #[inline]
    pub const fn default_dc(self, attacker_level: u8, attacker_stat_mod: i32) -> i32 {
        compute_stagger_dc(self, attacker_level, attacker_stat_mod, None)
    }
}

/// Computes the Difficulty Class for a [`StaggerSource`].
///
/// - When `dc_override` is `Some(dc)` (for example, an item-defined grenade DC or a retail
///   `engine/combat/src/cast.rs::spell_save_dc` value for Force powers), returns `dc.max(1)`.
/// - Otherwise applies the canonical Spec Sections 7.4 / 7.6 formula with negative stat
///   modifiers clamped safely to `0` and saturating integer addition:
///   - `EchoDuelistCrit`: `10 + attacker_level / 2 + int_mod.max(0)`
///   - `EnemyHeavyHit`: `10 + attacker_level / 2 + str_or_power_mod.max(0)`
///   - `EnemyCrit`: `12 + attacker_level / 2 + attacker_stat_mod.max(0)`
///   - `GrenadeBlast`: `15 + attacker_level / 2`
///   - `SwoopChargeImpact`: `14 + attacker_level / 2`
///   - `ForceWaveImpact`: `5 + caster_level + wis_or_cha_mod.max(0)` (matches retail KOTOR II
///     `cast.rs::spell_save_dc` base curve; live casters with Force Focus / dual WIS+CHA should
///     pass `.with_dc_override(spell_save_dc)`)
#[inline]
pub const fn compute_stagger_dc(
    source: StaggerSource,
    attacker_level: u8,
    attacker_stat_mod: i32,
    dc_override: Option<i32>,
) -> i32 {
    if let Some(dc) = dc_override {
        return if dc < 1 { 1 } else { dc };
    }
    let level = attacker_level as i32;
    let half_level = level / 2;
    let pos_mod = if attacker_stat_mod > 0 { attacker_stat_mod } else { 0 };
    match source {
        StaggerSource::EchoDuelistCrit | StaggerSource::EnemyHeavyHit => {
            10_i32.saturating_add(half_level).saturating_add(pos_mod)
        }
        StaggerSource::EnemyCrit => 12_i32.saturating_add(half_level).saturating_add(pos_mod),
        StaggerSource::GrenadeBlast => 15_i32.saturating_add(half_level),
        StaggerSource::SwoopChargeImpact => 14_i32.saturating_add(half_level),
        StaggerSource::ForceWaveImpact => 5_i32.saturating_add(level).saturating_add(pos_mod),
    }
}

/// Returns the Echo Duelist Force Point refund (`+8 FP`) on critical hit or perfect parry
/// (Spec Section 7.4).
///
/// The `+8 FP` refund is granted unconditionally whenever an `Echo Duelist` lands a critical
/// hit or executes a perfect parry, even if the target resists or is immune to the stagger
/// saving throw itself.
#[inline]
pub const fn echo_duelist_fp_refund(is_echo_duelist: bool) -> i32 {
    if is_echo_duelist {
        ECHO_DUELIST_CRIT_PARRY_FP_BONUS
    } else {
        0
    }
}

/// Structured input describing a single save-gated stagger attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaggerRequest {
    /// Source of the stagger attempt.
    pub source: StaggerSource,
    /// Attacker, thrower, or caster level used in DC scaling.
    pub attacker_level: u8,
    /// Attacker ability/power modifier (INT for `EchoDuelistCrit`, STR/power for
    /// `EnemyHeavyHit`, primary stat for `EnemyCrit`, WIS/CHA for `ForceWaveImpact`).
    pub attacker_stat_mod: i32,
    /// Optional explicit DC override (e.g., item-specific grenade DC).
    pub dc_override: Option<i32>,
    /// Defender's Fortitude / Reflex / Will save bonuses.
    pub defender_saves: DefenderSaves,
    /// Optional explicit save override (e.g., forcing `SaveKind::Reflex` on
    /// `SwoopChargeImpact` instead of automatic higher-of-Reflex/Fortitude).
    pub save_kind_override: Option<SaveKind>,
    /// Deterministic d20 roll (`1..=20`, clamped safely if out of range).
    pub d20_roll: u8,
    /// True when the defender is immune via dodge i-frames, Mind-Affecting / Force Immunity
    /// against `EchoDuelistCrit`, unmovable boss phase, or external grace.
    pub defender_immune: bool,
    /// True when the defender is a boss (uses `BOSS_STAGGER_IMMUNITY_S` in cooldown tracking).
    pub defender_is_boss: bool,
    /// True when the attacker has the `Echo Duelist` prestige class (grants `+8 FP` on
    /// `StaggerSource::EchoDuelistCrit` regardless of whether the target saves).
    pub is_echo_duelist_attacker: bool,
}

impl StaggerRequest {
    /// Creates a standard stagger request.
    ///
    /// Sets `is_echo_duelist_attacker = true` automatically when `source` is
    /// [`StaggerSource::EchoDuelistCrit`] (override via [`Self::with_echo_duelist_attacker`]).
    #[inline]
    pub const fn new(
        source: StaggerSource,
        attacker_level: u8,
        attacker_stat_mod: i32,
        defender_saves: DefenderSaves,
        d20_roll: u8,
    ) -> Self {
        Self {
            source,
            attacker_level,
            attacker_stat_mod,
            dc_override: None,
            defender_saves,
            save_kind_override: None,
            d20_roll,
            defender_immune: false,
            defender_is_boss: false,
            is_echo_duelist_attacker: matches!(source, StaggerSource::EchoDuelistCrit),
        }
    }

    /// Sets an explicit DC override (for example, an item-defined grenade DC).
    #[inline]
    pub const fn with_dc_override(mut self, dc: i32) -> Self {
        self.dc_override = Some(dc);
        self
    }

    /// Forces a specific [`SaveKind`] instead of the source's default selection.
    #[inline]
    pub const fn with_save_kind_override(mut self, kind: SaveKind) -> Self {
        self.save_kind_override = Some(kind);
        self
    }

    /// Marks whether the defender is currently immune to stagger.
    #[inline]
    pub const fn with_immunity(mut self, immune: bool) -> Self {
        self.defender_immune = immune;
        self
    }

    /// Marks whether the defender uses boss-tier post-stagger immunity duration.
    #[inline]
    pub const fn with_boss_defender(mut self, is_boss: bool) -> Self {
        self.defender_is_boss = is_boss;
        self
    }

    /// Explicitly sets whether the attacker has the `Echo Duelist` prestige class.
    #[inline]
    pub const fn with_echo_duelist_attacker(mut self, is_echo_duelist: bool) -> Self {
        self.is_echo_duelist_attacker = is_echo_duelist;
        self
    }

    /// Computes the effective Difficulty Class for this request.
    #[inline]
    pub const fn effective_dc(&self) -> i32 {
        compute_stagger_dc(
            self.source,
            self.attacker_level,
            self.attacker_stat_mod,
            self.dc_override,
        )
    }

    /// Resolves the active [`SaveKind`] and matching defender save bonus for this request.
    #[inline]
    pub const fn resolved_save(&self) -> (SaveKind, i32) {
        if let Some(kind) = self.save_kind_override {
            (kind, self.defender_saves.bonus(kind))
        } else {
            self.source.select_save(self.defender_saves)
        }
    }
}

/// Exact d20 saving-throw disposition for a stagger check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaggerOutcome {
    /// Defender failed the saving throw (or rolled a natural 1) and is staggered.
    Staggered { roll: u8, total: i32, dc: i32, natural_one: bool },
    /// Defender met/beat the DC (or rolled a natural 20) and resisted the stagger.
    Resisted { roll: u8, total: i32, dc: i32, natural_twenty: bool },
    /// Defender was immune (active i-frames, anti-stunlock grace cooldown, Mind/Force
    /// immunity, or unmovable boss flag).
    ResistedImmune,
}

/// Complete output of a save-gated stagger check.
///
/// When `staggered` is `false`, `duration_s` and `evade_cancel_at_s` are `0.0` so callers
/// never accidentally apply lock duration on a resisted or immune hit, while `clip_name`
/// still identifies [`ECHO_STAGGER_CLIP_NAME`] (`"rk_echo_stagger"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaggerResolution {
    pub source: StaggerSource,
    pub outcome: StaggerOutcome,
    pub staggered: bool,
    pub save_kind: SaveKind,
    pub d20_roll: u8,
    pub save_total: i32,
    pub dc: i32,
    pub clip_name: &'static str,
    pub duration_s: f32,
    pub evade_cancel_at_s: f32,
    pub attacker_fp_refund: i32,
}

/// Pure d20 Save-vs-DC stagger resolver.
///
/// Resolution order:
/// 1. Clamp `dc = dc.max(1)` so direct callers and [`compute_stagger_dc`] share the same floor.
/// 2. If `source == StaggerSource::EchoDuelistCrit && !is_echo_duelist_attacker`, short-circuit
///    immediately to [`StaggerOutcome::ResistedImmune`] (`staggered = false`, `duration_s = 0.0`,
///    `attacker_fp_refund = 0`) so non-Echo-Duelist attackers can never inflict Echo Duelist
///    Will-save staggers or claim the `+8 FP` refund.
/// 3. `attacker_fp_refund`: `+8 FP` when `source == StaggerSource::EchoDuelistCrit` and
///    `is_echo_duelist_attacker` is `true` (unconditional on crit, even if the target saves
///    or is immune); `0` otherwise.
/// 4. If `defender_immune` is `true` -> [`StaggerOutcome::ResistedImmune`] (`staggered = false`).
/// 5. Clamp `d20_roll` to `1..=20` and compute `save_total = roll + defender_save_bonus`.
/// 6. Natural `20` ALWAYS resists, even if `20 + defender_save_bonus < dc`.
/// 7. Natural `1` ALWAYS fails (`Staggered`), even if `1 + defender_save_bonus >= dc`.
/// 8. Otherwise `save_total >= dc` resists and `save_total < dc` staggers.
pub fn resolve_stagger(
    source: StaggerSource,
    save_kind: SaveKind,
    d20_roll: u8,
    defender_save_bonus: i32,
    dc: i32,
    defender_immune: bool,
    is_echo_duelist_attacker: bool,
) -> StaggerResolution {
    let dc = dc.max(1);

    if source == StaggerSource::EchoDuelistCrit && !is_echo_duelist_attacker {
        return StaggerResolution {
            source,
            outcome: StaggerOutcome::ResistedImmune,
            staggered: false,
            save_kind,
            d20_roll: 0,
            save_total: 0,
            dc,
            clip_name: ECHO_STAGGER_CLIP_NAME,
            duration_s: 0.0,
            evade_cancel_at_s: 0.0,
            attacker_fp_refund: 0,
        };
    }

    let attacker_fp_refund = if source == StaggerSource::EchoDuelistCrit {
        echo_duelist_fp_refund(is_echo_duelist_attacker)
    } else {
        0
    };

    if defender_immune {
        return StaggerResolution {
            source,
            outcome: StaggerOutcome::ResistedImmune,
            staggered: false,
            save_kind,
            d20_roll: 0,
            save_total: 0,
            dc,
            clip_name: ECHO_STAGGER_CLIP_NAME,
            duration_s: 0.0,
            evade_cancel_at_s: 0.0,
            attacker_fp_refund,
        };
    }

    let roll = d20_roll.clamp(1, 20);
    let save_total = (roll as i32).saturating_add(defender_save_bonus);
    let (outcome, staggered) = if roll == 20 {
        (
            StaggerOutcome::Resisted {
                roll,
                total: save_total,
                dc,
                natural_twenty: true,
            },
            false,
        )
    } else if roll == 1 {
        (
            StaggerOutcome::Staggered {
                roll,
                total: save_total,
                dc,
                natural_one: true,
            },
            true,
        )
    } else if save_total >= dc {
        (
            StaggerOutcome::Resisted {
                roll,
                total: save_total,
                dc,
                natural_twenty: false,
            },
            false,
        )
    } else {
        (
            StaggerOutcome::Staggered {
                roll,
                total: save_total,
                dc,
                natural_one: false,
            },
            true,
        )
    };

    let (duration_s, evade_cancel_at_s) = if staggered {
        (ECHO_STAGGER_DURATION_S, ECHO_STAGGER_EVADE_CANCEL_AT_S)
    } else {
        (0.0, 0.0)
    };

    StaggerResolution {
        source,
        outcome,
        staggered,
        save_kind,
        d20_roll: roll,
        save_total,
        dc,
        clip_name: ECHO_STAGGER_CLIP_NAME,
        duration_s,
        evade_cancel_at_s,
        attacker_fp_refund,
    }
}

/// Resolves a structured [`StaggerRequest`] using its computed DC and selected save bonus.
#[inline]
pub fn resolve_stagger_request(request: &StaggerRequest) -> StaggerResolution {
    let (save_kind, save_bonus) = request.resolved_save();
    resolve_stagger(
        request.source,
        save_kind,
        request.d20_roll,
        save_bonus,
        request.effective_dc(),
        request.defender_immune,
        request.is_echo_duelist_attacker,
    )
}

/// Formats a crisp, strictly 7-bit ASCII combat-log line for a [`StaggerResolution`].
///
/// Examples:
/// - `"Fortitude Save Failed (11 vs DC 16) -- STAGGERED!"`
/// - `"Reflex Save Success (19 vs DC 15) -- Resisted Stagger"`
/// - `"Will Save Failed (14 vs DC 21) -- STAGGERED! (+8 FP)"`
/// - `"Fortitude Save Immune (DC 16) -- Resisted Stagger"`
pub fn format_stagger_log(res: &StaggerResolution) -> String {
    let save = res.save_kind.label();
    let mut line = match res.outcome {
        StaggerOutcome::Staggered { total, dc, natural_one: true, .. } => {
            format!("{save} Save Failed ({total} vs DC {dc}, Nat 1) -- STAGGERED!")
        }
        StaggerOutcome::Staggered { total, dc, natural_one: false, .. } => {
            format!("{save} Save Failed ({total} vs DC {dc}) -- STAGGERED!")
        }
        StaggerOutcome::Resisted { total, dc, natural_twenty: true, .. } => {
            format!("{save} Save Success ({total} vs DC {dc}, Nat 20) -- Resisted Stagger")
        }
        StaggerOutcome::Resisted { total, dc, natural_twenty: false, .. } => {
            format!("{save} Save Success ({total} vs DC {dc}) -- Resisted Stagger")
        }
        StaggerOutcome::ResistedImmune => {
            format!("{save} Save Immune (DC {}) -- Resisted Stagger", res.dc)
        }
    };
    if res.attacker_fp_refund > 0 {
        line.push_str(&format!(" (+{} FP)", res.attacker_fp_refund));
    }
    line
}

/// Per-actor anti-stunlock immunity tracker.
///
/// Once an actor is staggered, they remain immune for the active stagger duration plus the
/// post-stagger grace window (`STAGGER_IMMUNITY_GRACE_S = 2.0 s` for standard actors,
/// `BOSS_STAGGER_IMMUNITY_S = 4.0 s` for bosses) so neither the Exile, companions, nor
/// bosses can ever be trapped in an infinite stagger loop.
#[derive(Clone, Debug, Default)]
pub struct StaggerCooldownTracker {
    remaining_s: HashMap<u32, f32>,
}

impl StaggerCooldownTracker {
    /// Creates an empty stagger cooldown tracker.
    #[inline]
    pub fn new() -> Self {
        Self { remaining_s: HashMap::new() }
    }

    /// Returns the post-stagger grace duration for a standard actor (`2.0 s`) or boss (`4.0 s`).
    #[inline]
    pub const fn grace_duration_s(is_boss: bool) -> f32 {
        if is_boss {
            BOSS_STAGGER_IMMUNITY_S
        } else {
            STAGGER_IMMUNITY_GRACE_S
        }
    }

    /// Returns remaining stagger-immunity seconds for `actor_id` (`0.0` if vulnerable).
    #[inline]
    pub fn remaining_immunity_s(&self, actor_id: u32) -> f32 {
        self.remaining_s.get(&actor_id).copied().unwrap_or(0.0)
    }

    /// Returns `true` if `actor_id` is currently protected by anti-stunlock immunity.
    #[inline]
    pub fn is_immune(&self, actor_id: u32) -> bool {
        self.remaining_immunity_s(actor_id) > 0.0
    }

    /// Number of actors currently holding an active immunity timer.
    #[inline]
    pub fn tracked_count(&self) -> usize {
        self.remaining_s.len()
    }

    /// Records a newly applied stagger of `stagger_duration_s`, arming immunity across both
    /// the stagger animation itself and the post-stagger grace window (`2.0 s` or `4.0 s`).
    pub fn record_stagger(&mut self, actor_id: u32, stagger_duration_s: f32, is_boss: bool) {
        let active_s = if stagger_duration_s.is_finite() {
            stagger_duration_s.max(0.0)
        } else {
            0.0
        };
        let total_s = active_s + Self::grace_duration_s(is_boss);
        let entry = self.remaining_s.entry(actor_id).or_insert(0.0);
        if total_s > *entry {
            *entry = total_s;
        }
    }

    /// Arms strictly the post-stagger grace window (`2.0 s` standard / `4.0 s` boss) when a
    /// caller invokes cooldown arming at stagger exit rather than stagger entry. Never shortens
    /// an already-longer remaining immunity window.
    #[inline]
    pub fn arm_post_stagger_grace(&mut self, actor_id: u32, is_boss: bool) {
        self.record_stagger(actor_id, 0.0, is_boss);
    }

    /// Resets `actor_id`'s remaining immunity to the exact post-stagger grace window
    /// (`2.0 s` standard / `4.0 s` boss).
    ///
    /// Intended for early `cc:evade` recovery cancels at [`ECHO_STAGGER_EVADE_CANCEL_AT_S`]
    /// (`0.567 s`), trimming the unplayed tail of `rk_echo_stagger` (`0.200 s`) while preserving
    /// the full post-stagger grace window from the moment the actor regains control.
    #[inline]
    pub fn reset_to_post_stagger_grace(&mut self, actor_id: u32, is_boss: bool) {
        self.remaining_s.insert(actor_id, Self::grace_duration_s(is_boss));
    }

    /// Advances all tracked immunity timers by `dt_s` seconds and prunes expired entries.
    pub fn tick(&mut self, dt_s: f32) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.remaining_s.retain(|_, remaining| {
            *remaining -= dt_s;
            *remaining > 0.0
        });
    }

    /// Resolves `request` against `actor_id`'s current cooldown state and automatically arms
    /// anti-stunlock immunity whenever the actor fails the saving throw and is staggered.
    pub fn resolve_and_track(
        &mut self,
        actor_id: u32,
        request: &StaggerRequest,
    ) -> StaggerResolution {
        let effective_immune = request.defender_immune || self.is_immune(actor_id);
        let (save_kind, save_bonus) = request.resolved_save();
        let res = resolve_stagger(
            request.source,
            save_kind,
            request.d20_roll,
            save_bonus,
            request.effective_dc(),
            effective_immune,
            request.is_echo_duelist_attacker,
        );
        if res.staggered {
            self.record_stagger(actor_id, res.duration_s, request.defender_is_boss);
        }
        res
    }

    /// Clears immunity state for a single actor (for example, on respawn or removal).
    #[inline]
    pub fn clear_actor(&mut self, actor_id: u32) {
        self.remaining_s.remove(&actor_id);
    }

    /// Clears all tracked immunity timers (for example, on area load or duel reset).
    #[inline]
    pub fn clear(&mut self) {
        self.remaining_s.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_spec_contract() {
        assert_eq!(ECHO_STAGGER_CLIP_NAME, "rk_echo_stagger");
        assert!(ECHO_STAGGER_CLIP_NAME.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        assert_eq!(ECHO_STAGGER_DURATION_S, 0.767);
        assert_eq!(ECHO_STAGGER_EVADE_CANCEL_AT_S, 0.567);
        assert_eq!(ECHO_DUELIST_CRIT_PARRY_FP_BONUS, 8);
        assert_eq!(STAGGER_IMMUNITY_GRACE_S, 2.0);
        assert_eq!(BOSS_STAGGER_IMMUNITY_S, 4.0);
    }

    #[test]
    fn save_kind_round_trips_with_core_rules_save() {
        for (kind, core, label) in [
            (SaveKind::Fortitude, Save::Fort, "Fortitude"),
            (SaveKind::Reflex, Save::Reflex, "Reflex"),
            (SaveKind::Will, Save::Will, "Will"),
        ] {
            assert_eq!(kind.as_rules_save(), core);
            assert_eq!(Save::from(kind), core);
            assert_eq!(SaveKind::from(core), kind);
            assert_eq!(kind.label(), label);
            assert_eq!(kind.to_string(), label);
            assert!(label.is_ascii());
        }
    }

    #[test]
    fn dc_formulas_for_all_sources_and_level_scaling() {
        // EchoDuelistCrit: 10 + level / 2 + int_mod.max(0)
        assert_eq!(StaggerSource::EchoDuelistCrit.default_dc(15, 4), 21);
        assert_eq!(StaggerSource::EchoDuelistCrit.default_dc(20, 6), 26);

        // EnemyHeavyHit: 10 + level / 2 + str_or_power_mod.max(0)
        assert_eq!(StaggerSource::EnemyHeavyHit.default_dc(6, 2), 15);
        assert_eq!(StaggerSource::EnemyHeavyHit.default_dc(14, 5), 22);

        // EnemyCrit: 12 + level / 2 + attacker_stat_mod.max(0)
        assert_eq!(StaggerSource::EnemyCrit.default_dc(6, 2), 17);
        assert_eq!(StaggerSource::EnemyCrit.default_dc(16, 4), 24);

        // GrenadeBlast: default 15 + level / 2, or explicit item DC override
        assert_eq!(StaggerSource::GrenadeBlast.default_dc(6, 99), 18);
        assert_eq!(StaggerSource::GrenadeBlast.default_dc(12, 0), 21);
        assert_eq!(compute_stagger_dc(StaggerSource::GrenadeBlast, 6, 0, Some(20)), 20);
        assert_eq!(compute_stagger_dc(StaggerSource::GrenadeBlast, 6, 0, Some(15)), 15);
        assert_eq!(compute_stagger_dc(StaggerSource::GrenadeBlast, 6, 0, Some(-10)), 1);
        let thermal = StaggerRequest::new(
            StaggerSource::GrenadeBlast,
            6,
            0,
            DefenderSaves::new(5, 8, 4),
            11, // total 19 < override DC 20 -> Staggered
        )
        .with_dc_override(20);
        let thermal_res = resolve_stagger_request(&thermal);
        assert_eq!(thermal_res.dc, 20);
        assert!(thermal_res.staggered);

        // SwoopChargeImpact: 14 + level / 2
        assert_eq!(StaggerSource::SwoopChargeImpact.default_dc(6, 5), 17);
        assert_eq!(StaggerSource::SwoopChargeImpact.default_dc(8, 0), 18);
        assert_eq!(StaggerSource::SwoopChargeImpact.default_dc(10, 0), 19);

        // ForceWaveImpact: retail KOTOR II base 5 + caster_level + wis_or_cha_mod.max(0),
        // or explicit spell_save_dc override from cast.rs / Force Focus.
        assert_eq!(StaggerSource::ForceWaveImpact.default_dc(6, 2), 13);
        assert_eq!(StaggerSource::ForceWaveImpact.default_dc(7, 2), 14);
        assert_eq!(StaggerSource::ForceWaveImpact.default_dc(15, 5), 25);
        assert_eq!(StaggerSource::ForceWaveImpact.default_dc(20, 6), 31);
        let focused_wave = StaggerRequest::new(
            StaggerSource::ForceWaveImpact,
            7,
            2,
            DefenderSaves::new(7, 4, 4),
            10, // total 17 < Force Focus override DC 18 -> Staggered
        )
        .with_dc_override(18);
        let focused_res = resolve_stagger_request(&focused_wave);
        assert_eq!(focused_res.dc, 18);
        assert!(focused_res.staggered);
    }

    #[test]
    fn negative_stat_mods_clamped_safely_without_underflow_or_overflow() {
        for source in StaggerSource::ALL {
            let zero_mod_dc = source.default_dc(8, 0);
            assert_eq!(source.default_dc(8, -1), zero_mod_dc);
            assert_eq!(source.default_dc(8, -5), zero_mod_dc);
            assert_eq!(source.default_dc(8, i32::MIN), zero_mod_dc);
            assert!(source.default_dc(255, i32::MAX) >= zero_mod_dc);
        }
    }

    #[test]
    fn telos_surface_level_6_to_8_tuning_sanity() {
        // Level 6-8 party benchmarks on Telos Surface (231tel/233tel):
        // good save ~ +7 (base +5, stat +2), weak save ~ +3 (base +2, stat +1).
        let guardian_saves = DefenderSaves::new(7, 3, 4);
        let scout_saves = DefenderSaves::new(4, 7, 5);

        let threats = [
            (StaggerSource::EnemyHeavyHit, 6u8, 2i32),
            (StaggerSource::EnemyCrit, 6u8, 2i32),
            (StaggerSource::GrenadeBlast, 7u8, 0i32),
            (StaggerSource::SwoopChargeImpact, 7u8, 0i32),
            (StaggerSource::SwoopChargeImpact, 8u8, 0i32),
            (StaggerSource::ForceWaveImpact, 7u8, 2i32),
        ];

        for (source, lvl, stat_mod) in threats {
            for saves in [guardian_saves, scout_saves] {
                let mut resisted = 0u32;
                let mut staggered = 0u32;
                for roll in 1..=20u8 {
                    let req = StaggerRequest::new(source, lvl, stat_mod, saves, roll);
                    let res = resolve_stagger_request(&req);
                    if res.staggered {
                        staggered += 1;
                    } else {
                        resisted += 1;
                    }
                }
                // Every Telos Surface stagger threat must be meaningfully interactive:
                // neither trivial auto-resist nor hopeless auto-stagger.
                assert!(
                    resisted >= 5 && staggered >= 5,
                    "source={source:?} lvl={lvl} saves={saves:?} had resisted={resisted}, staggered={staggered}"
                );
            }
        }

        // Swoop Charge on level 8: high Reflex Scout and high Fortitude Guardian both
        // leverage their stronger save (+7 vs DC 18 => needs 11+, 10/20 = 50% resist).
        let swoop_dc = StaggerSource::SwoopChargeImpact.default_dc(8, 0);
        assert_eq!(swoop_dc, 18);
        assert_eq!(StaggerSource::SwoopChargeImpact.select_save(guardian_saves), (SaveKind::Fortitude, 7));
        assert_eq!(StaggerSource::SwoopChargeImpact.select_save(scout_saves), (SaveKind::Reflex, 7));
    }

    #[test]
    fn swoop_charge_save_selection_and_explicit_override() {
        // Reflex higher -> Reflex
        assert_eq!(
            StaggerSource::SwoopChargeImpact.select_save(DefenderSaves::new(4, 8, 2)),
            (SaveKind::Reflex, 8)
        );
        // Fortitude strictly higher -> Fortitude fallback
        assert_eq!(
            StaggerSource::SwoopChargeImpact.select_save(DefenderSaves::new(9, 3, 2)),
            (SaveKind::Fortitude, 9)
        );
        // Tie -> primary Reflex
        assert_eq!(
            StaggerSource::SwoopChargeImpact.select_save(DefenderSaves::new(6, 6, 2)),
            (SaveKind::Reflex, 6)
        );

        // Explicit override forces Reflex even when Fortitude is higher
        let req = StaggerRequest::new(
            StaggerSource::SwoopChargeImpact,
            8,
            0,
            DefenderSaves::new(12, 2, 0),
            10,
        )
        .with_save_kind_override(SaveKind::Reflex);
        let res = resolve_stagger_request(&req);
        assert_eq!(res.save_kind, SaveKind::Reflex);
        assert_eq!(res.save_total, 12);
        assert_eq!(res.dc, 18);
        assert!(res.staggered);
    }

    #[test]
    fn natural_1_always_fails_and_natural_20_always_resists() {
        // Natural 1 fails even when 1 + 25 = 26 >= DC 15.
        let nat1 = resolve_stagger(
            StaggerSource::EnemyHeavyHit,
            SaveKind::Fortitude,
            1,
            25,
            15,
            false,
            false,
        );
        assert!(nat1.staggered);
        assert_eq!(
            nat1.outcome,
            StaggerOutcome::Staggered { roll: 1, total: 26, dc: 15, natural_one: true }
        );
        assert_eq!(nat1.clip_name, ECHO_STAGGER_CLIP_NAME);
        assert_eq!(nat1.duration_s, ECHO_STAGGER_DURATION_S);
        assert_eq!(nat1.evade_cancel_at_s, ECHO_STAGGER_EVADE_CANCEL_AT_S);

        // Natural 20 resists even when 20 + (-2) = 18 < DC 30.
        let nat20 = resolve_stagger(
            StaggerSource::ForceWaveImpact,
            SaveKind::Fortitude,
            20,
            -2,
            30,
            false,
            false,
        );
        assert!(!nat20.staggered);
        assert_eq!(
            nat20.outcome,
            StaggerOutcome::Resisted { roll: 20, total: 18, dc: 30, natural_twenty: true }
        );
        assert_eq!(nat20.duration_s, 0.0);
        assert_eq!(nat20.evade_cancel_at_s, 0.0);

        // Out-of-range rolls clamp safely to 1 and 20.
        let clamped_low = resolve_stagger(
            StaggerSource::EnemyCrit,
            SaveKind::Fortitude,
            0,
            20,
            10,
            false,
            false,
        );
        assert!(clamped_low.staggered);
        assert_eq!(clamped_low.d20_roll, 1);

        let clamped_high = resolve_stagger(
            StaggerSource::EnemyCrit,
            SaveKind::Fortitude,
            99,
            -5,
            40,
            false,
            false,
        );
        assert!(!clamped_high.staggered);
        assert_eq!(clamped_high.d20_roll, 20);
    }

    #[test]
    fn exact_dc_boundary_meets_it_beats_it() {
        // total == dc -> Resisted
        let exact = resolve_stagger(
            StaggerSource::GrenadeBlast,
            SaveKind::Reflex,
            11,
            5,
            16,
            false,
            false,
        );
        assert!(!exact.staggered);
        assert_eq!(
            exact.outcome,
            StaggerOutcome::Resisted { roll: 11, total: 16, dc: 16, natural_twenty: false }
        );
        assert_eq!(exact.duration_s, 0.0);

        // total == dc - 1 -> Staggered
        let one_short = resolve_stagger(
            StaggerSource::GrenadeBlast,
            SaveKind::Reflex,
            10,
            5,
            16,
            false,
            false,
        );
        assert!(one_short.staggered);
        assert_eq!(
            one_short.outcome,
            StaggerOutcome::Staggered { roll: 10, total: 15, dc: 16, natural_one: false }
        );
        assert_eq!(one_short.duration_s, ECHO_STAGGER_DURATION_S);
        assert_eq!(one_short.evade_cancel_at_s, ECHO_STAGGER_EVADE_CANCEL_AT_S);

        // Direct resolve_stagger clamps invalid <= 0 DC to 1 consistently.
        let clamped_dc_zero = resolve_stagger(
            StaggerSource::EnemyHeavyHit,
            SaveKind::Fortitude,
            2,
            0,
            0,
            false,
            false,
        );
        assert_eq!(clamped_dc_zero.dc, 1);
        assert!(!clamped_dc_zero.staggered);
        assert_eq!(
            clamped_dc_zero.outcome,
            StaggerOutcome::Resisted { roll: 2, total: 2, dc: 1, natural_twenty: false }
        );

        let clamped_dc_neg = resolve_stagger(
            StaggerSource::EnemyHeavyHit,
            SaveKind::Fortitude,
            1,
            -5,
            -12,
            true,
            false,
        );
        assert_eq!(clamped_dc_neg.dc, 1);
        assert_eq!(clamped_dc_neg.outcome, StaggerOutcome::ResistedImmune);
    }

    #[test]
    fn defender_immunity_short_circuits_even_natural_1() {
        let immune = resolve_stagger(
            StaggerSource::EnemyHeavyHit,
            SaveKind::Fortitude,
            1,
            -10,
            30,
            true,
            false,
        );
        assert!(!immune.staggered);
        assert_eq!(immune.outcome, StaggerOutcome::ResistedImmune);
        assert_eq!(immune.d20_roll, 0);
        assert_eq!(immune.save_total, 0);
        assert_eq!(immune.dc, 30);
        assert_eq!(immune.duration_s, 0.0);
        assert_eq!(immune.evade_cancel_at_s, 0.0);
        assert_eq!(immune.attacker_fp_refund, 0);
    }

    #[test]
    fn echo_duelist_fp_refund_is_unconditional_while_stagger_is_save_gated() {
        // Explicit helper for both critical hits and perfect parries.
        assert_eq!(echo_duelist_fp_refund(true), 8);
        assert_eq!(echo_duelist_fp_refund(false), 0);

        // Target fails Will save -> staggered + 8 FP.
        let fail_req = StaggerRequest::new(
            StaggerSource::EchoDuelistCrit,
            16,
            4, // DC = 10 + 8 + 4 = 22
            DefenderSaves::new(10, 10, 6),
            10, // total 16 < 22
        );
        let fail_res = resolve_stagger_request(&fail_req);
        assert_eq!(fail_res.save_kind, SaveKind::Will);
        assert_eq!(fail_res.dc, 22);
        assert!(fail_res.staggered);
        assert_eq!(fail_res.attacker_fp_refund, 8);
        assert_eq!(fail_res.clip_name, "rk_echo_stagger");
        assert_eq!(fail_res.duration_s, 0.767);
        assert_eq!(fail_res.evade_cancel_at_s, 0.567);

        // Target resists Will save -> NOT staggered, STILL grants +8 FP on crit!
        let resist_req = StaggerRequest::new(
            StaggerSource::EchoDuelistCrit,
            16,
            4,
            DefenderSaves::new(10, 10, 12),
            15, // total 27 >= 22
        );
        let resist_res = resolve_stagger_request(&resist_req);
        assert!(!resist_res.staggered);
        assert_eq!(resist_res.attacker_fp_refund, 8);
        assert_eq!(resist_res.duration_s, 0.0);

        // Target is Mind-Affecting / Force immune -> ResistedImmune, STILL grants +8 FP on crit!
        let immune_req = fail_req.with_immunity(true);
        let immune_res = resolve_stagger_request(&immune_req);
        assert!(!immune_res.staggered);
        assert_eq!(immune_res.outcome, StaggerOutcome::ResistedImmune);
        assert_eq!(immune_res.attacker_fp_refund, 8);

        // Guard: non-Echo-Duelist attacker MUST short-circuit cleanly (cannot stagger or
        // claim +8 FP even on Natural 1).
        let non_duelist = fail_req.with_echo_duelist_attacker(false);
        let non_duelist_res = resolve_stagger_request(&non_duelist);
        assert!(!non_duelist_res.staggered);
        assert_eq!(non_duelist_res.outcome, StaggerOutcome::ResistedImmune);
        assert_eq!(non_duelist_res.duration_s, 0.0);
        assert_eq!(non_duelist_res.evade_cancel_at_s, 0.0);
        assert_eq!(non_duelist_res.attacker_fp_refund, 0);

        let non_duelist_nat1 = resolve_stagger(
            StaggerSource::EchoDuelistCrit,
            SaveKind::Will,
            1,
            -10,
            30,
            false,
            false,
        );
        assert!(!non_duelist_nat1.staggered);
        assert_eq!(non_duelist_nat1.outcome, StaggerOutcome::ResistedImmune);
        assert_eq!(non_duelist_nat1.duration_s, 0.0);
        assert_eq!(non_duelist_nat1.evade_cancel_at_s, 0.0);
        assert_eq!(non_duelist_nat1.attacker_fp_refund, 0);

        // Guard: non-EchoDuelistCrit source never grants Echo Duelist FP refund.
        let heavy_with_flag = StaggerRequest::new(
            StaggerSource::EnemyHeavyHit,
            16,
            4,
            DefenderSaves::new(4, 4, 4),
            5,
        )
        .with_echo_duelist_attacker(true);
        assert_eq!(resolve_stagger_request(&heavy_with_flag).attacker_fp_refund, 0);
    }

    #[test]
    fn anti_stunlock_tracker_enforces_standard_and_boss_grace_windows() {
        let mut tracker = StaggerCooldownTracker::new();
        let exile_id = 1u32;
        let boss_id = 99u32;

        // A resisted hit must NOT arm cooldown immunity.
        let resist_req = StaggerRequest::new(
            StaggerSource::EnemyHeavyHit,
            6,
            2, // DC 15
            DefenderSaves::new(8, 5, 5),
            10, // total 18 >= 15
        );
        let r0 = tracker.resolve_and_track(exile_id, &resist_req);
        assert!(!r0.staggered);
        assert!(!tracker.is_immune(exile_id));
        assert_eq!(tracker.tracked_count(), 0);

        // Failed save triggers stagger and arms 0.767 + 2.0 = 2.767 s immunity.
        let fail_req = StaggerRequest::new(
            StaggerSource::EnemyHeavyHit,
            6,
            2, // DC 15
            DefenderSaves::new(4, 4, 4),
            5, // total 9 < 15
        );
        let r1 = tracker.resolve_and_track(exile_id, &fail_req);
        assert!(r1.staggered);
        assert!(tracker.is_immune(exile_id));
        assert!((tracker.remaining_immunity_s(exile_id) - 2.767).abs() < 1e-5);

        // Immediate follow-up (even Natural 1!) is blocked as ResistedImmune.
        let nat1_followup = StaggerRequest::new(
            StaggerSource::EnemyCrit,
            10,
            4,
            DefenderSaves::new(0, 0, 0),
            1,
        );
        let r2 = tracker.resolve_and_track(exile_id, &nat1_followup);
        assert!(!r2.staggered);
        assert_eq!(r2.outcome, StaggerOutcome::ResistedImmune);

        // Echo Duelist crit against a cooldown-immune actor still refunds +8 FP without
        // staggering or extending the remaining immunity timer.
        let echo_followup = StaggerRequest::new(
            StaggerSource::EchoDuelistCrit,
            16,
            4,
            DefenderSaves::new(4, 4, 4),
            1,
        );
        let r2_echo = tracker.resolve_and_track(exile_id, &echo_followup);
        assert!(!r2_echo.staggered);
        assert_eq!(r2_echo.outcome, StaggerOutcome::ResistedImmune);
        assert_eq!(r2_echo.attacker_fp_refund, 8);
        assert!((tracker.remaining_immunity_s(exile_id) - 2.767).abs() < 1e-5);

        // After stagger finishes (0.767 s), full 2.0 s grace remains.
        tracker.tick(ECHO_STAGGER_DURATION_S);
        assert!(tracker.is_immune(exile_id));
        assert!((tracker.remaining_immunity_s(exile_id) - 2.0).abs() < 1e-5);

        // Non-positive, NaN, or infinite dt must never corrupt active timers.
        tracker.tick(0.0);
        tracker.tick(-1.5);
        tracker.tick(f32::NAN);
        tracker.tick(f32::INFINITY);
        tracker.tick(f32::NEG_INFINITY);
        assert!((tracker.remaining_immunity_s(exile_id) - 2.0).abs() < 1e-5);

        // Non-finite stagger durations safely clamp active_s to 0.0 (grace only, never inf/NaN).
        let mut edge_tracker = StaggerCooldownTracker::new();
        let inf_actor = 77u32;
        edge_tracker.record_stagger(inf_actor, f32::INFINITY, false);
        assert!((edge_tracker.remaining_immunity_s(inf_actor) - STAGGER_IMMUNITY_GRACE_S).abs() < 1e-5);
        edge_tracker.record_stagger(inf_actor, f32::NEG_INFINITY, false);
        assert!((edge_tracker.remaining_immunity_s(inf_actor) - STAGGER_IMMUNITY_GRACE_S).abs() < 1e-5);
        edge_tracker.record_stagger(inf_actor, f32::NAN, false);
        assert!((edge_tracker.remaining_immunity_s(inf_actor) - STAGGER_IMMUNITY_GRACE_S).abs() < 1e-5);

        // Early cc:evade cancel at 0.567 s trims unplayed stagger tail (0.200 s) to exact 2.0 s grace.
        let evade_actor = 55u32;
        let ev_res = edge_tracker.resolve_and_track(evade_actor, &fail_req);
        assert!(ev_res.staggered);
        edge_tracker.tick(ECHO_STAGGER_EVADE_CANCEL_AT_S);
        assert!((edge_tracker.remaining_immunity_s(evade_actor) - 2.20).abs() < 1e-5);
        edge_tracker.reset_to_post_stagger_grace(evade_actor, false);
        assert!((edge_tracker.remaining_immunity_s(evade_actor) - STAGGER_IMMUNITY_GRACE_S).abs() < 1e-5);
        edge_tracker.reset_to_post_stagger_grace(evade_actor, true);
        assert!((edge_tracker.remaining_immunity_s(evade_actor) - BOSS_STAGGER_IMMUNITY_S).abs() < 1e-5);

        // Still immune at 1.99 s into grace; expires and prunes once past 2.0 s.
        tracker.tick(1.99);
        assert!(tracker.is_immune(exile_id));
        tracker.tick(0.02);
        assert!(!tracker.is_immune(exile_id));
        assert_eq!(tracker.remaining_immunity_s(exile_id), 0.0);
        assert_eq!(tracker.tracked_count(), 0);

        // Once grace expires, a fresh failed save staggers and re-arms immunity.
        let r3 = tracker.resolve_and_track(exile_id, &fail_req);
        assert!(r3.staggered);
        assert!(tracker.is_immune(exile_id));

        // Boss actor gets 0.767 + 4.0 = 4.767 s immunity independently of Exile.
        let boss_req = fail_req.with_boss_defender(true);
        let b1 = tracker.resolve_and_track(boss_id, &boss_req);
        assert!(b1.staggered);
        assert!((tracker.remaining_immunity_s(boss_id) - 4.767).abs() < 1e-5);
        assert_eq!(tracker.tracked_count(), 2);

        tracker.tick(3.0);
        assert!(!tracker.is_immune(exile_id));
        assert!(tracker.is_immune(boss_id));
        assert!((tracker.remaining_immunity_s(boss_id) - 1.767).abs() < 1e-5);

        tracker.tick(1.80);
        assert!(!tracker.is_immune(boss_id));
        assert_eq!(tracker.tracked_count(), 0);

        // Direct post-stagger grace arming and clear helpers.
        tracker.arm_post_stagger_grace(exile_id, false);
        tracker.arm_post_stagger_grace(boss_id, true);
        assert!((tracker.remaining_immunity_s(exile_id) - STAGGER_IMMUNITY_GRACE_S).abs() < 1e-5);
        assert!((tracker.remaining_immunity_s(boss_id) - BOSS_STAGGER_IMMUNITY_S).abs() < 1e-5);
        tracker.clear_actor(exile_id);
        assert!(!tracker.is_immune(exile_id));
        assert!(tracker.is_immune(boss_id));
        tracker.clear();
        assert_eq!(tracker.tracked_count(), 0);
    }

    #[test]
    fn combat_log_formatting_matches_contract_and_is_pure_ascii() {
        let fail_res = resolve_stagger(
            StaggerSource::EnemyHeavyHit,
            SaveKind::Fortitude,
            7,
            4,
            16,
            false,
            false,
        );
        let fail_log = format_stagger_log(&fail_res);
        assert_eq!(fail_log, "Fortitude Save Failed (11 vs DC 16) -- STAGGERED!");
        assert!(fail_log.is_ascii());

        let resist_res = resolve_stagger(
            StaggerSource::GrenadeBlast,
            SaveKind::Reflex,
            14,
            5,
            15,
            false,
            false,
        );
        let resist_log = format_stagger_log(&resist_res);
        assert_eq!(resist_log, "Reflex Save Success (19 vs DC 15) -- Resisted Stagger");
        assert!(resist_log.is_ascii());

        let nat1_res = resolve_stagger(
            StaggerSource::EnemyCrit,
            SaveKind::Fortitude,
            1,
            20,
            16,
            false,
            false,
        );
        let nat1_log = format_stagger_log(&nat1_res);
        assert_eq!(nat1_log, "Fortitude Save Failed (21 vs DC 16, Nat 1) -- STAGGERED!");
        assert!(nat1_log.is_ascii());

        let nat20_res = resolve_stagger(
            StaggerSource::ForceWaveImpact,
            SaveKind::Fortitude,
            20,
            -2,
            30,
            false,
            false,
        );
        let nat20_log = format_stagger_log(&nat20_res);
        assert_eq!(nat20_log, "Fortitude Save Success (18 vs DC 30, Nat 20) -- Resisted Stagger");
        assert!(nat20_log.is_ascii());

        let immune_res = resolve_stagger(
            StaggerSource::SwoopChargeImpact,
            SaveKind::Reflex,
            5,
            3,
            17,
            true,
            false,
        );
        let immune_log = format_stagger_log(&immune_res);
        assert_eq!(immune_log, "Reflex Save Immune (DC 17) -- Resisted Stagger");
        assert!(immune_log.is_ascii());

        let echo_fail = resolve_stagger(
            StaggerSource::EchoDuelistCrit,
            SaveKind::Will,
            8,
            6,
            21,
            false,
            true,
        );
        let echo_fail_log = format_stagger_log(&echo_fail);
        assert_eq!(echo_fail_log, "Will Save Failed (14 vs DC 21) -- STAGGERED! (+8 FP)");
        assert!(echo_fail_log.is_ascii());

        let echo_resist = resolve_stagger(
            StaggerSource::EchoDuelistCrit,
            SaveKind::Will,
            16,
            6,
            21,
            false,
            true,
        );
        let echo_resist_log = format_stagger_log(&echo_resist);
        assert_eq!(echo_resist_log, "Will Save Success (22 vs DC 21) -- Resisted Stagger (+8 FP)");
        assert!(echo_resist_log.is_ascii());
    }

    struct MockSaveWorld {
        has_creature: bool,
        base_fort: u8,
        base_ref: u8,
        base_will: u8,
        con_mod: i8,
        dex_mod: i8,
        wis_mod: i8,
        fort_bonus: i8,
        ref_bonus: i8,
        will_bonus: i8,
        feats: Vec<u16>,
    }

    impl crate::Handles for MockSaveWorld {
        type Stats = u32;
        type Creature = u32;
        type Object = u32;
        type Item = u32;
        type Inventory = u32;
        type BaseItem = u32;
        type Class = u8;
        type Spell = i32;
        type Feat = u16;
        type Effect = usize;
        type Round = u32;
        type Attack = u32;
        type Property = u32;
        type LevelRecord = u32;
        type Visible = bool;
        type Placeable = u32;
    }

    impl crate::Tables for MockSaveWorld {
        fn rules(&self) -> Answer<()> { Ok(()) }
        fn feat_count(&self) -> Answer<u16> { Ok(300) }
        fn feat_entry(&self, id: u16) -> u16 { id }
        fn feat_defined(&self, _: u16) -> bool { true }
        fn feat_uses_per_day(&self, _: u16) -> u8 { 0xff }
        fn race_count(&self) -> Answer<u8> { Ok(10) }
        fn skill_count(&self) -> Answer<u8> { Ok(8) }
        fn class(&self, id: u8) -> Answer<Option<u8>> { Ok(Some(id)) }
        fn race_adjustment(&self, _: u16, _: crate::Ability) -> Answer<i8> { Ok(0) }
        fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
        fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
        fn spell(&self, id: i32) -> Option<i32> { Some(id) }
        fn spell_force_cost(&self, _: i32) -> u8 { 0 }
        fn spell_side(&self, _: i32) -> i8 { 0 }
        fn spell_user_type(&self, _: i32) -> u8 { 1 }
        fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
        fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
        fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
        fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
        fn class_table_byte(&self, _: u8, table: crate::ClassTable, _: u8) -> u8 {
            match table {
                crate::ClassTable::Fort => self.base_fort,
                crate::ClassTable::Reflex => self.base_ref,
                crate::ClassTable::Will => self.base_will,
                _ => 0,
            }
        }
        fn class_natural_ac(&self, _: u8, _: u8) -> Option<i8> { Some(0) }
        fn class_skill_count(&self, _: u8) -> u16 { 0 }
        fn class_skill(&self, _: u8, _: u16) -> u16 { 0 }
        fn class_skill_value(&self, _: u8, _: u16) -> u32 { 0 }
    }

    impl crate::CreatureStats for MockSaveWorld {
        fn stats_creature(&self, s: u32) -> Option<u32> {
            if self.has_creature { Some(s) } else { None }
        }
        fn is_pc(&self, _: u32) -> i32 { 1 }
        fn experience(&self, _: u32) -> u32 { 0 }
        fn class_count(&self, _: u32) -> u8 { 1 }
        fn slot_class(&self, _: u32, _: u8) -> u8 { 3 }
        fn slot_level(&self, _: u32, _: u8) -> u8 { 7 }
        fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
        fn known_count(&self, _: u32, _: u8, _: u8) -> u16 { 0 }
        fn known(&self, _: u32, _: u8, _: u8, _: u16) -> i32 { 0 }
        fn race(&self, _: u32) -> u16 { 6 }
        fn ability_base(&self, _: u32, _: crate::Ability) -> u8 { 10 }
        fn ability_modifier(&self, _: u32, ability: crate::Ability) -> i8 {
            match ability {
                crate::Ability::Con => self.con_mod,
                crate::Ability::Dex => self.dex_mod,
                crate::Ability::Wis => self.wis_mod,
                _ => 0,
            }
        }
        fn ac_part(&self, _: u32, _: crate::AcPart) -> i8 { 0 }
        fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
        fn flat_damage_bonus(&self, _: u32) -> i8 { -1 }
        fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
        fn base_max_force_points(&self, _: u32) -> i16 { 50 }
        fn force_points(&self, _: u32) -> i16 { 50 }
        fn force_points_bonus(&self, _: u32) -> u16 { 0 }
        fn first_effect(&self, _: u32, _: crate::EffectGroup) -> u16 { 0 }
        fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
        fn spell_like(&self, _: u32, _: usize) -> crate::SpellLike {
            crate::SpellLike { spell: 0, ready: 0, uses: 0 }
        }
        fn has_skill_ranks(&self, _: u32) -> bool { false }
        fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
        fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
        fn alignment(&self, _: u32) -> i16 { 50 }
        fn save_bonus(&self, _: u32, save: Save) -> i8 {
            match save {
                Save::Fort => self.fort_bonus,
                Save::Reflex => self.ref_bonus,
                Save::Will => self.will_bonus,
            }
        }
        fn feat_list_len(&self, _: u32, list: crate::FeatList) -> i32 {
            if matches!(list, crate::FeatList::Feats) { self.feats.len() as i32 } else { 0 }
        }
        fn feat_list_at(&self, _: u32, _: crate::FeatList, i: usize) -> u16 { self.feats[i] }
        fn feat_use_count(&self, _: u32) -> i32 { 0 }
        fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
        fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
        fn level_record_count(&self, _: u32) -> i32 { 0 }
        fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
        fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
        fn level_record_force_points(&self, _: u32) -> u8 { 0 }
    }

    impl crate::Creatures for MockSaveWorld {
        fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
        fn creature_id(&self, c: u32) -> u32 { c }
        fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
        fn position(&self, _: u32) -> [f32; 3] { [0.0; 3] }
        fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
        fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
        fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn own_max_hit_points(&self, _: u32) -> bool { true }
        fn effect_count(&self, _: u32) -> i32 { 0 }
        fn effect(&self, _: u32, i: usize) -> usize { i }
        fn multiplier_set(&self, _: u32) -> u8 { 0 }
        fn level_at_spawn(&self, _: u32) -> u8 { 7 }
        fn stance(&self, _: u32) -> u8 { 0 }
        fn size(&self, _: u32) -> i32 { 3 }
        fn attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn attempted_attack_target(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
        fn held_state(&self, _: u32) -> u8 { 0 }
        fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<bool>> { Ok(None) }
        fn visible_seen(&self, v: bool) -> bool { v }
        fn combat_round(&self, c: u32) -> Option<u32> { Some(c) }
        fn dying(&self, _: u32) -> i32 { 0 }
        fn state_flag(&self, _: u32) -> u8 { 2 }
        fn active_form(&self, _: u32) -> i32 { 0 }
        fn inventory(&self, c: u32) -> Option<u32> { Some(c) }
        fn party_member(&self, _: u32) -> i32 { 1 }
        fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
        fn conversation(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn object_creature(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
        fn effect_type(&self, _: usize) -> u16 { 0 }
        fn effect_creator(&self, _: usize) -> u32 { 0 }
        fn effect_spell(&self, _: usize) -> i32 { -1 }
        fn effect_int(&self, _: usize, _: usize) -> i32 { 0 }
    }

    impl crate::Items for MockSaveWorld {
        fn item_in_slot(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base(&self, item: u32) -> Answer<Option<u32>> { Ok(Some(item)) }
        fn item_base_type(&self, _: u32) -> i32 { 0 }
        fn item_id(&self, i: u32) -> u32 { i }
        fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
        fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
        fn item_upgrades(&self, _: u32) -> u32 { 0 }
        fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
        fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
        fn property_type(&self, _: u32) -> u16 { 0 }
        fn property_subtype(&self, _: u32) -> u16 { 0 }
        fn property_value(&self, _: u32) -> u16 { 0 }
        fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
        fn base_field(&self, _: u32, _: crate::BaseItemField) -> u32 { 0 }
    }

    impl crate::CombatRounds for MockSaveWorld {
        fn round_creature(&self, r: u32) -> Option<u32> { Some(r) }
        fn round_field(&self, _: u32, _: crate::RoundField) -> u32 { 0 }
        fn attack(&self, _: u32, _: u8) -> u32 { 0 }
        fn attack_kind(&self, _: u32) -> u8 { 0 }
        fn attack_ranged(&self, _: u32) -> i32 { 0 }
        fn attack_special(&self, _: u32) -> u16 { 0 }
        fn note(&self, _: u32, _: crate::Note) -> u8 { 0 }
        fn set_note(&mut self, _: u32, _: crate::Note, _: u32) {}
        fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
    }

    impl crate::Server for MockSaveWorld {
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(Some(id)) }
        fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
        fn pc_level(&self) -> Answer<i32> { Ok(7) }
        fn played_npc(&self) -> Answer<i32> { Ok(-1) }
        fn party_count(&self) -> Answer<i32> { Ok(1) }
        fn party_member_npc(&self, _: usize) -> u32 { 0 }
        fn npc_available(&self, _: u32) -> u32 { 0 }
        fn npc_object(&self, _: u32) -> u32 { 0x7f00_0000 }
        fn client_party_count(&self) -> Answer<i32> { Ok(0) }
        fn client_party_id(&self, _: usize) -> u32 { 0x7f00_0000 }
        fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(crate::Left) }
        fn max_level(&self) -> Answer<i32> { Ok(50) }
        fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
        fn combat_debug_log(&self) -> bool { false }
        fn skill_achievement_unlocked(&self) -> bool { false }
        fn rand_seed(&self) -> Answer<u32> { Ok(1) }
        fn set_rand_seed(&mut self, _: u32) {}
    }

    #[test]
    fn defender_saves_from_world_reads_totals_and_feeds_stagger_resolution() {
        // Feat 0x0d (Conditioning) adds +1 to all base saves in stats::base_save.
        let world = MockSaveWorld {
            has_creature: true,
            base_fort: 5,
            base_ref: 2,
            base_will: 4,
            con_mod: 2,
            dex_mod: 3,
            wis_mod: 1,
            fort_bonus: 1,
            ref_bonus: 2,
            will_bonus: 0,
            feats: vec![0x0d],
        };
        let saves = defender_saves_from_world(&world, 1).expect("world saves must resolve");
        // Fort = CON(2) + base(5) + feat(1) + bonus(1) = 9
        // Ref  = DEX(3) + base(2) + feat(1) + bonus(2) = 8
        // Will = WIS(1) + base(4) + feat(1) + bonus(0) = 6
        assert_eq!(saves, DefenderSaves::new(9, 8, 6));

        // Feed into SwoopChargeImpact (Lv8 -> DC 18): Fort 9 > Ref 8, so Fortitude is chosen
        // and d20 roll 9 => total 18 >= DC 18 -> Resisted!
        let swoop = StaggerRequest::new(StaggerSource::SwoopChargeImpact, 8, 0, saves, 9);
        let swoop_res = resolve_stagger_request(&swoop);
        assert_eq!(swoop_res.save_kind, SaveKind::Fortitude);
        assert_eq!(swoop_res.save_total, 18);
        assert_eq!(swoop_res.dc, 18);
        assert!(!swoop_res.staggered);

        // Feed into EchoDuelistCrit (Lv16, INT +4 -> DC 22): uses Will 6; roll 10 => 16 < 22 -> Staggered + 8 FP!
        let echo = StaggerRequest::new(StaggerSource::EchoDuelistCrit, 16, 4, saves, 10);
        let echo_res = resolve_stagger_request(&echo);
        assert_eq!(echo_res.save_kind, SaveKind::Will);
        assert_eq!(echo_res.save_total, 16);
        assert_eq!(echo_res.dc, 22);
        assert!(echo_res.staggered);
        assert_eq!(echo_res.attacker_fp_refund, 8);

        // Missing creature owner propagates Err(Left) cleanly.
        let orphan = MockSaveWorld {
            has_creature: false,
            base_fort: 0,
            base_ref: 0,
            base_will: 0,
            con_mod: 0,
            dex_mod: 0,
            wis_mod: 0,
            fort_bonus: 0,
            ref_bonus: 0,
            will_bonus: 0,
            feats: Vec::new(),
        };
        assert_eq!(defender_saves_from_world(&orphan, 1), Err(crate::Left));
    }
}
