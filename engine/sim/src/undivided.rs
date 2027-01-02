//! Project Redemption — Undivided (Purple) Force Alignment Path:
//! 1. **Alignment State & Purple Aura Tiers (`undivided_tier`)**:
//!    Recognizes players walking the Undivided Force path—either through explicit Undivided
//!    choices (`PR_UNDIVIDED_PTS >= 1`) or disciplined mastery across both poles (`G_PC_Light_Total`
//!    and `G_PC_Dark_Total` while holding balanced alignment).
//! 2. **Kreia's Undivided Philosophy Dialogue (`pr_und_kreia`)**:
//!    Reflects her signature thesis (*"From such small acts, from such critical points, the
//!    universe and its masses may be moved..."*) adapted specifically for an Exile who refuses
//!    to be owned by either Light or Dark.
//! 3. **Party Member Reactions (`pr_und_party`)**:
//!    Companion reactions to the Exile's violet Undivided presence (parallel to vanilla's Light
//!    Side *"you're glowing"* and Dark Side corruption remarks) for Atton, Bao-Dur, Handmaiden,
//!    Visas Marr, Mira, and Disciple.
//! 4. **Visas Marr's Ravager (`851nih`, room `851nih46`) Purple Meditation Scene**:
//!    Preserves vanilla Light Side (blue smoke) and Dark Side (red smoke) 100% untouched; when
//!    Visas/Exile walks the Undivided path, tints `851nih46`'s meditation smoke royal purple
//!    (`[0.64, 0.24, 0.94]`) and delivers her serene surrender to the Force at peace with both
//!    Light and Dark.

use tsl_dialogue::model::{
    Camera, Dlg, Link, LocText, Node, Res, Stage, angle_cycle, res_from_text,
};
use tsl_nwscript::commands::globals;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::phase_a::{GLOBAL_UNDIVIDED_PTS, active_module_lower};
use crate::script::Runner;
use crate::server::Server;

/// Persistent bitmask tracking Undivided path reactions (`<= 21` ASCII bytes):
/// - bit 0 (`1`): Kreia's "small acts / critical points" Undivided philosophy scene played
/// - bit 1 (`2`): Party companion Undivided aura reaction ("violet stillness") played
/// - bit 2 (`4`): Visas Marr's Ravager (`851nih`) purple meditation completed
pub const GLOBAL_UND_REAC_MASK: &str = "PR_UND_REAC_MASK";

pub const REAC_KREIA_BIT: u8 = 1 << 0;
pub const REAC_PARTY_BIT: u8 = 1 << 1;
pub const REAC_VISAS_MEDIT_BIT: u8 = 1 << 2;

pub const DLG_UND_KREIA: &str = "pr_und_kreia";
pub const DLG_UND_PARTY: &str = "pr_und_party";

// Custom dialogue scripts (<= 16 ASCII bytes)
const S_UND_KRE_INF2: &str = "pr_und_kre_i2";
const S_UND_KRE_INF1: &str = "pr_und_kre_i1";
const S_UND_KRE_PTS: &str = "pr_und_kre_pt";

const S_UND_HAS_ATT: &str = "pr_und_has_att";
const S_UND_HAS_BAO: &str = "pr_und_has_bao";
const S_UND_HAS_HND: &str = "pr_und_has_hnd";
const S_UND_HAS_VIS: &str = "pr_und_has_vis";
const S_UND_HAS_MIR: &str = "pr_und_has_mir";
const S_UND_HAS_DIS: &str = "pr_und_has_dis";
const S_UND_PTY_END: &str = "pr_und_pty_end";

const S_VIS_UND_FX: &str = "pr_vis_und_fx";
const S_VIS_UND_END: &str = "pr_vis_und_end";

/// Royal amethyst smoke color for Visas's Ravager (`851nih46`) Undivided meditation.
pub const VISAS_PURPLE_SMOKE_RGB: [f32; 3] = [0.64, 0.24, 0.94];

/// Canonical Balance Zone and Undivided Balance Buff constants & types re-exported from `tsl-rules`.
pub use tsl_rules::stats::{
    BALANCE_BASELINE_MIN_ALIGN_TOTAL, BALANCE_MASTERY_MAX, BALANCE_MASTERY_MIN, BALANCE_ZONE_MAX,
    BALANCE_ZONE_MIN, BalanceBuffTier, balance_buff_tier_for,
};

/// Center alignment value on KOTOR II's `0..=100` Light/Dark scale (`good_evil`).
pub const ALIGNMENT_CENTER: u16 = 50;

/// Minimum cumulative alignment shift activity (`G_PC_Light_Total + G_PC_Dark_Total +
/// PR_UNDIVIDED_PTS * FORCE_SIGHT_UNDIVIDED_PT_WEIGHT`) required before ANY Undivided Balance
/// Charisma bonus unlocks -- equal to the `50` shift points required to reach full Light (`100`)
/// or full Dark (`0`) from starting alignment `50`. Zero free early-game balance buffs!
pub const UNDIVIDED_EARNED_MIN_ALIGN_TOTAL: u32 = 50;

/// Tight active Undivided Balance window around dead center `50` (`40..=60`, distance `<= 10`).
pub const UNDIVIDED_TIGHT_MIN: u16 = 40;
pub const UNDIVIDED_TIGHT_MAX: u16 = 60;
/// Outer tight equilibrium max distance from `50` (`40..=42` / `58..=60` -> `+1 CHA`).
pub const UNDIVIDED_OUTER_MAX_DIST: u16 = 10;
/// Inner mid equilibrium max distance from `50` (`43..=45` / `55..=57` -> `+2 CHA`).
pub const UNDIVIDED_INNER_MAX_DIST: u16 = 7;
/// Core center mastery max distance from `50` (`46..=54`, peaking at `50` -> `+3 CHA` Base Cap).
pub const UNDIVIDED_CENTER_MAX_DIST: u16 = 4;
/// Exact Base Jedi Undivided Mastery Charisma cap (`+3 CHA`), matching vanilla Base Mastery 1:1.
pub const UNDIVIDED_BASE_CHA_CAP: u8 = 3;

/// Proximity-scaled Undivided Balance tier inside the earned tight equilibrium window (`40..=60`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UndividedBalanceTier {
    /// Inactive (cumulative alignment activity `< 50` OR alignment outside `40..=60`).
    None,
    /// Outer tight equilibrium (`40..=42` or `58..=60`, `|align - 50| in 8..=10`): `+1 CHA`.
    OuterEquilibrium,
    /// Inner tight equilibrium (`43..=45` or `55..=57`, `|align - 50| in 5..=7`): `+2 CHA`.
    InnerEquilibrium,
    /// Tight center mastery (`46..=54`, peaking at exact `50`, `|align - 50| <= 4`): `+3 CHA` cap.
    CenterMastery,
}

impl UndividedBalanceTier {
    /// Exact Charisma score bonus granted by this proximity tier (`0`, `1`, `2`, or `3` max).
    #[inline]
    pub const fn charisma_bonus(self) -> u8 {
        match self {
            Self::None => 0,
            Self::OuterEquilibrium => 1,
            Self::InnerEquilibrium => 2,
            Self::CenterMastery => UNDIVIDED_BASE_CHA_CAP,
        }
    }

    /// Maps cleanly onto legacy 3-variant [`BalanceBuffTier`] for backwards-compatible callers.
    #[inline]
    pub const fn as_legacy_buff_tier(self) -> BalanceBuffTier {
        match self {
            Self::None => BalanceBuffTier::None,
            Self::OuterEquilibrium | Self::InnerEquilibrium => BalanceBuffTier::Baseline,
            Self::CenterMastery => BalanceBuffTier::Mastery,
        }
    }
}

/// Evaluates the earned, tight, proximity-scaled [`UndividedBalanceTier`] from live `good_evil`
/// (`0..=100`) and `cumulative_alignment_total` (`LS + DS + weighted Purple`):
/// - Requires `cumulative_alignment_total >= 50` (enough alignment activity to reach full Light or
///   full Dark; zero free early-game balance buffs!).
/// - Active strictly inside `40..=60` around dead center `50`, scaling smoothly with closeness:
///   - `46..=54` (exact `50` peak, dist `0..=4`) -> `CenterMastery` (`+3 CHA` cap)
///   - `43..=45` / `55..=57` (dist `5..=7`) -> `InnerEquilibrium` (`+2 CHA`)
///   - `40..=42` / `58..=60` (dist `8..=10`) -> `OuterEquilibrium` (`+1 CHA`)
///   - Outside `40..=60` -> `None` (`0 CHA`)
#[inline]
pub const fn proximity_balance_tier_for(
    good_evil: u16,
    cumulative_alignment_total: u32,
) -> UndividedBalanceTier {
    if cumulative_alignment_total < UNDIVIDED_EARNED_MIN_ALIGN_TOTAL {
        return UndividedBalanceTier::None;
    }
    if good_evil < UNDIVIDED_TIGHT_MIN || good_evil > UNDIVIDED_TIGHT_MAX {
        return UndividedBalanceTier::None;
    }
    let dist = good_evil.abs_diff(ALIGNMENT_CENTER);
    if dist <= UNDIVIDED_CENTER_MAX_DIST {
        UndividedBalanceTier::CenterMastery
    } else if dist <= UNDIVIDED_INNER_MAX_DIST {
        UndividedBalanceTier::InnerEquilibrium
    } else if dist <= UNDIVIDED_OUTER_MAX_DIST {
        UndividedBalanceTier::OuterEquilibrium
    } else {
        UndividedBalanceTier::None
    }
}

/// Returns `true` when `good_evil` lies inside the tight earned Undivided Balance window (`40..=60`).
#[inline]
pub const fn in_tight_balance_window(good_evil: u16) -> bool {
    good_evil >= UNDIVIDED_TIGHT_MIN && good_evil <= UNDIVIDED_TIGHT_MAX
}

/// Total alignment experience at which Balance Zone Force Sight purple reaches peak saturation
/// and full glow intensity (`alpha = 1.0`, matching vanilla 100 LS / 0 DS peak luminosity).
pub const FORCE_SIGHT_PURPLE_FULL_POINTS: u32 = 100;

/// Weight applied to each `PR_UNDIVIDED_PTS` choice so pure Undivided decisions grow the purple
/// Force Sight aura smoothly alongside `G_PC_Light_Total + G_PC_Dark_Total`.
pub const FORCE_SIGHT_UNDIVIDED_PT_WEIGHT: u32 = 8;

/// Pulls `good_evil` (`0..=100`, center `50`) closer to center `50` whenever `amount` Undivided
/// (Purple) points are awarded, using `pull = (amount as u16).saturating_mul(4).max(3)` and
/// never overshooting `50`:
/// - `amount == 0`: unchanged
/// - `good_evil > 50`: decreases toward `50` (clamped at `>= 50`)
/// - `good_evil < 50`: increases toward `50` (clamped at `<= 50`)
/// - `good_evil == 50`: stays `50`
#[inline]
pub fn pull_alignment_toward_center(good_evil: u16, amount: u8) -> u16 {
    if amount == 0 {
        return good_evil;
    }
    let pull = u16::from(amount).saturating_mul(4).max(3);
    if good_evil > ALIGNMENT_CENTER {
        good_evil.saturating_sub(pull).max(ALIGNMENT_CENTER)
    } else if good_evil < ALIGNMENT_CENTER {
        good_evil.saturating_add(pull).min(ALIGNMENT_CENTER)
    } else {
        ALIGNMENT_CENTER
    }
}

/// Returns `true` when `good_evil` (`0..=100`) lies inside the canonical Balance Zone (`30..=70`).
#[inline]
pub fn in_balance_zone(good_evil: u16) -> bool {
    (BALANCE_ZONE_MIN..=BALANCE_ZONE_MAX).contains(&good_evil)
}

/// Identifies the Exile PC's object id independent of which party member is currently controlled
/// (e.g. when Kreia is the controlled leader viewing the Exile through Force Sight).
pub fn exile_id(server: &Server) -> Option<u32> {
    let area = server.area.as_ref()?;
    for &id in &server.party.creatures {
        if area.creature(ObjectId(id)).is_some_and(|c| c.data.player_created != 0) {
            return Some(id);
        }
    }
    for &oid in &area.list {
        if area.creature(oid).is_some_and(|c| c.data.player_created != 0) {
            return Some(oid.0);
        }
    }
    server.party.creatures.first().copied().filter(|&id| {
        server.party.npc_of(id).is_none_or(|n| n < 0)
            || area.creature(ObjectId(id)).is_some_and(|c| c.data.stats.is_pc != 0)
    })
}

/// Computes total accumulated alignment experience from `G_PC_Light_Total + G_PC_Dark_Total` plus
/// weighted `PR_UNDIVIDED_PTS` so Light, Dark, and pure Undivided choices all deepen the Exile's
/// Balance Zone purple Force Sight aura.
pub fn total_alignment_points(server: &Server) -> u32 {
    let ls_tot = u32::from(get_global(server, "G_PC_Light_Total"));
    let ds_tot = u32::from(get_global(server, "G_PC_Dark_Total"));
    let und_pts = u32::from(get_global(server, GLOBAL_UNDIVIDED_PTS));
    ls_tot
        .saturating_add(ds_tot)
        .saturating_add(und_pts.saturating_mul(FORCE_SIGHT_UNDIVIDED_PT_WEIGHT))
}

/// Progressive Balance Zone purple Force Sight colour `[r, g, b, a]` for `total_points`:
/// - At `0` points: clearly recognizable soft lavender-amethyst tint (`[0.56, 0.38, 0.78]`) with
///   minimal additive glow (`alpha = 0.10`, never blasting neon at game start).
/// - Ramps smoothly across `0..=100` total alignment points into vivid royal amethyst-violet
///   (`[0.48, 0.07, 1.00]`) at peak glow (`alpha = 1.00`), matching vanilla pure LS/DS intensity
///   without clipping bright skin/robes into pink/magenta.
pub fn balance_zone_purple_colour(total_points: u32) -> [f32; 4] {
    let t = (total_points as f32 / FORCE_SIGHT_PURPLE_FULL_POINTS as f32).clamp(0.0, 1.0);
    // Gentle power curve on glow alpha (`0.10 -> 0.48 @ 50pts -> 1.00 @ 100pts`) so 0, mid, and
    // high alignment tiers remain visually distinct across both dark robes and bright skin.
    let t_glow = t.powf(1.25);
    let r = 0.56 + (0.48 - 0.56) * t;
    let g = 0.38 + (0.07 - 0.38) * t;
    let b = 0.78 + (1.00 - 0.78) * t;
    let a = 0.10 + (1.00 - 0.10) * t_glow;
    [r, g, b, a]
}

/// Subtle muted twilight-violet Force Sight undertone for Atton Rand when his `good_evil` lies
/// in the morally-grey/conflicted range (`30..=70`). Clearly fainter (`alpha` capped to
/// `0.06..=0.22`) and less saturated (`[0.54, 0.42, 0.66]`) than a balanced Exile's
/// [`balance_zone_purple_colour`] (`alpha` `0.10..=1.00`), reflecting Atton's conflicted grey
/// nature and Force-bond bleed without granting him true Undivided Balance status.
pub fn atton_subtle_purple_colour(total_points: u32) -> [f32; 4] {
    let t = (total_points as f32 / FORCE_SIGHT_PURPLE_FULL_POINTS as f32).clamp(0.0, 1.0);
    let a = 0.06 + (0.22 - 0.06) * t;
    [0.54, 0.42, 0.66, a]
}

/// Returns the Balance Zone progressive purple Force Sight highlight colour `[r, g, b, a]` for
/// `creature_id`, or `None` when vanilla KOTOR II alignment colours (`alignment_colour(good_evil)`)
/// apply untouched:
/// - Droids (`race == 5`): always `None` (never Force Sight highlighted).
/// - **Exile:** Whenever `good_evil` is in the Balance Zone (`30..=70`), ALWAYS returns progressive
///   purple scaled by [`total_alignment_points`] -- even at `0` total points! Outside `30..=70`
///   (pure Light Side `> 70` or pure Dark Side `< 30`), returns `None` (vanilla blue / red).
/// - **Force-bonded Visas Marr:** When Visas is in the party (or `undivided_tier >= 1`) and BOTH
///   Visas and the Exile are in the Balance Zone (`30..=70`), shares the Exile's progressive purple
///   aura; outside `30..=70`, returns `None` (vanilla blue / red).
/// - **Atton Rand:** When Atton is in the morally-grey/conflicted range (`30..=70`), returns a
///   subtle muted twilight-violet undertone ([`atton_subtle_purple_colour`], `alpha` `0.06..=0.22`,
///   strictly below a balanced Exile's intensity while `undivided_tier` remains `0`). Pushed fully
///   Light (`> 70`) or Dark (`< 30`), returns `None` (vanilla blue / red).
/// - **All other NPCs** (Kreia, Bao-Dur, neutral citizens, enemies): always `None`.
pub fn force_sight_override_colour(server: &Server, creature_id: u32) -> Option<[f32; 4]> {
    let area = server.area.as_ref()?;
    let cr = area.creature(ObjectId(creature_id))?;
    if cr.data.stats.race == 5 {
        return None;
    }
    let pc_id = exile_id(server);
    let is_exile = pc_id == Some(creature_id)
        || cr.data.player_created != 0
        || (cr.data.stats.is_pc != 0 && server.party.npc_of_creature(creature_id).is_none());
    let ge = cr.data.stats.good_evil;

    if is_exile {
        if in_balance_zone(ge) {
            return Some(balance_zone_purple_colour(total_alignment_points(server)));
        }
        return None;
    }

    if cr.data.object.tag.eq_ignore_ascii_case(b"visasmarr") && in_balance_zone(ge) {
        let in_party =
            server.party.creatures.contains(&creature_id) || cr.data.party_member != 0;
        let pc_in_balance = pc_id
            .and_then(|id| area.creature(ObjectId(id)))
            .is_some_and(|pc| in_balance_zone(pc.data.stats.good_evil));
        if (in_party && pc_in_balance) || undivided_tier(server, creature_id) >= 1 {
            return Some(balance_zone_purple_colour(total_alignment_points(server)));
        }
    }

    if cr.data.object.tag.eq_ignore_ascii_case(b"atton") && in_balance_zone(ge) {
        return Some(atton_subtle_purple_colour(total_alignment_points(server)));
    }

    None
}

/// Evaluates the live earned, proximity-scaled [`UndividedBalanceTier`] for `creature_id`:
/// - Applies strictly to the Exile PC (never droids, Atton, or other NPCs).
/// - Requires `total_alignment_points(server) >= 50` (enough cumulative alignment activity to have
///   reached full Light `100` or full Dark `0` -- zero free early-game balance buffs!).
/// - Active strictly inside `40..=60`, scaling `+1 CHA` (`40..=42`/`58..=60`) -> `+2 CHA`
///   (`43..=45`/`55..=57`) -> `+3 CHA` Base Mastery cap (`46..=54`, peaking at dead center `50`).
pub fn proximity_balance_tier(server: &Server, creature_id: u32) -> UndividedBalanceTier {
    let Some(area) = server.area.as_ref() else {
        return UndividedBalanceTier::None;
    };
    let Some(cr) = area.creature(ObjectId(creature_id)) else {
        return UndividedBalanceTier::None;
    };
    if cr.data.stats.race == 5 {
        return UndividedBalanceTier::None;
    }
    let pc_id = exile_id(server);
    let is_exile = pc_id == Some(creature_id)
        || cr.data.player_created != 0
        || (cr.data.stats.is_pc != 0 && server.party.npc_of_creature(creature_id).is_none());
    if !is_exile {
        return UndividedBalanceTier::None;
    }
    let ge = cr.data.stats.good_evil;
    let total_pts = total_alignment_points(server);
    proximity_balance_tier_for(ge, total_pts)
}

/// Evaluates the live Undivided Balance buff tier for `creature_id` (mapped onto legacy
/// [`BalanceBuffTier`] for backwards compatibility while enforcing the earned `>= 50` gate and
/// tight `40..=60` proximity window).
pub fn balance_buff_tier(server: &Server, creature_id: u32) -> BalanceBuffTier {
    proximity_balance_tier(server, creature_id).as_legacy_buff_tier()
}

/// Returns `Some((exile_id, cha_bonus))` (`1` outer `40..=42`/`58..=60`, `2` mid `43..=45`/`55..=57`,
/// or `3` tight center `46..=54` Base Mastery cap) when the Exile has earned `>= 50` cumulative
/// alignment activity inside `40..=60`, or `None` when inactive.
pub fn active_exile_balance_cha_bonus(server: &Server) -> Option<(u32, u8)> {
    let id = exile_id(server)?;
    let bonus = proximity_balance_tier(server, id).charisma_bonus();
    (bonus > 0).then_some((id, bonus))
}

/// Pure-ASCII Character Sheet `LBL_FORCEMASTERY` label for proximity-scaled Undivided Balance.
pub fn proximity_balance_mastery_label(
    tier: UndividedBalanceTier,
    und_tier: u8,
    good_evil: u16,
) -> Option<&'static str> {
    match tier {
        UndividedBalanceTier::CenterMastery => Some("UNDIVIDED MASTERY (+3 CHA)"),
        UndividedBalanceTier::InnerEquilibrium => Some("UNDIVIDED EQUILIBRIUM (+2 CHA)"),
        UndividedBalanceTier::OuterEquilibrium => Some("UNDIVIDED BALANCE (+1 CHA)"),
        UndividedBalanceTier::None if und_tier >= 1 && in_tight_balance_window(good_evil) => Some(
            if und_tier >= 2 {
                "UNDIVIDED MASTERY"
            } else {
                "UNDIVIDED BALANCE"
            },
        ),
        UndividedBalanceTier::None => None,
    }
}

/// Pure-ASCII Character Sheet `LBL_FORCEMASTERY` label for active Undivided Balance / Mastery.
pub fn balance_mastery_label(
    buff: BalanceBuffTier,
    und_tier: u8,
    good_evil: u16,
) -> Option<&'static str> {
    match buff {
        BalanceBuffTier::Mastery => Some("UNDIVIDED MASTERY (+3 CHA)"),
        BalanceBuffTier::Baseline => Some("UNDIVIDED BALANCE (+1 CHA)"),
        BalanceBuffTier::None if und_tier >= 1 && in_tight_balance_window(good_evil) => Some(
            if und_tier >= 2 {
                "UNDIVIDED MASTERY"
            } else {
                "UNDIVIDED BALANCE"
            },
        ),
        BalanceBuffTier::None => None,
    }
}

fn ensure_number_global(server: &mut Server, name: &str) {
    let bytes = name.as_bytes();
    if globals::find(&server.globals, bytes).is_none() {
        let _ = globals::add(&mut server.globals, bytes, globals::KIND_NUMBER);
    }
}

pub fn ensure_globals(server: &mut Server) {
    ensure_number_global(server, GLOBAL_UNDIVIDED_PTS);
    ensure_number_global(server, GLOBAL_UND_REAC_MASK);
}

pub fn get_global(server: &Server, name: &str) -> u8 {
    globals::get_value_number(&server.globals, name.as_bytes()).1
}

pub fn set_global(server: &mut Server, name: &str, value: u8) {
    ensure_number_global(server, name);
    globals::set_value_number(&mut server.globals, name.as_bytes(), value);
}

/// Returns the creature's Undivided (Purple) Force alignment tier:
/// - `0`: Pure Light / Pure Dark / Unawakened Neutral
/// - `1`: Awakened Undivided (amethyst balance aura)
/// - `2`: Deep Undivided Mastery (sovereign stillness)
///
/// Applies to the Exile (`party.creatures[0]` / `is_pc != 0`) and Visas Marr (through the Force
/// bond when her own alignment is balanced or the Exile reaches Tier 2).
pub fn undivided_tier(server: &Server, creature_id: u32) -> u8 {
    let und_pts = get_global(server, GLOBAL_UNDIVIDED_PTS);
    let ls_tot = get_global(server, "G_PC_Light_Total");
    let ds_tot = get_global(server, "G_PC_Dark_Total");

    let pc_id = server.party.creatures.first().copied();
    let Some(area) = server.area.as_ref() else {
        return 0;
    };
    let Some(cr) = area.creature(ObjectId(creature_id)) else {
        return 0;
    };
    let tag = &cr.data.object.tag;
    if tag.eq_ignore_ascii_case(b"atton") {
        return 0;
    }
    let is_pc = pc_id == Some(creature_id) || cr.data.stats.is_pc != 0;
    let is_visas = tag.eq_ignore_ascii_case(b"visasmarr");

    if is_pc {
        let ge = cr.data.stats.good_evil;
        let balanced = (30..=70).contains(&ge);
        if und_pts >= 3
            || (und_pts >= 1 && ls_tot >= 20 && ds_tot >= 20 && balanced)
            || (ls_tot >= 35 && ds_tot >= 35 && (40..=60).contains(&ge))
        {
            return 2;
        }
        if und_pts >= 1 || (ls_tot >= 12 && ds_tot >= 12 && (35..=65).contains(&ge)) {
            return 1;
        }
        return 0;
    }

    if is_visas {
        let pc_tier = pc_id.map_or(0, |id| undivided_tier(server, id));
        let ge = cr.data.stats.good_evil;
        if pc_tier >= 2 {
            return 2;
        }
        if (pc_tier >= 1 || und_pts >= 1) && (30..=70).contains(&ge) {
            return 1;
        }
    }
    0
}

/// Returns `true` when Visas Marr's Ravager (`851nih`) meditation scene should play the Undivided
/// Purple branch instead of vanilla Light Side (blue smoke) or Dark Side (red smoke).
pub fn is_visas_undivided(server: &Server) -> bool {
    let pc_id = server.party.creatures.first().copied();
    let pc_tier = pc_id.map_or(0, |id| undivided_tier(server, id));
    if pc_tier >= 2 {
        return true;
    }
    let visas_ge = server.area.as_ref().and_then(|area| {
        area.objects.values().find_map(|t| match t {
            Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(b"visasmarr") => {
                Some(c.data.stats.good_evil)
            }
            _ => None,
        })
    });
    if let Some(ge) = visas_ge {
        // Explicit Light Side (>70) or Dark Side (<30) Visas stays vanilla blue/red unless PC
        // reached Tier 2 Deep Undivided mastery; balanced Visas (30..=70) + Undivided PC enters Purple!
        return pc_tier >= 1 && (30..=70).contains(&ge);
    }
    pc_tier >= 1
}

/// Registers Undivided custom dialogues (`pr_und_kreia`, `pr_und_party`), Kreia telepathy
/// globals (`PR_KREIA_TELE_A/B`), and Undivided globals.
pub fn ensure_module_hooks(runner: &mut Runner) {
    ensure_globals(&mut runner.server);
    crate::kreia_telepathy::ensure_module_hooks(runner);
    let d = &mut runner.server.dialogue;
    d.register_custom_dlg(DLG_UND_KREIA, build_kreia_undivided_dlg());
    d.register_custom_dlg(DLG_UND_PARTY, build_party_undivided_dlg());
}

fn find_companion(runner: &Runner, tag: &[u8]) -> Option<u32> {
    let area = runner.server.area.as_ref()?;
    area.objects.iter().find_map(|(&oid, thing)| match thing {
        Thing::Creature(c)
            if c.data.object.tag.eq_ignore_ascii_case(tag) && c.data.object.current_hp > 0 =>
        {
            Some(oid.0)
        }
        _ => None,
    })
}

fn is_safe_reaction_hub(module: &str) -> bool {
    matches!(
        module,
        "003ebo" | "202tel" | "203tel" | "207tel" | "301nar" | "601dan" | "502ond"
    )
}

/// Polled during calm hub exploration (non-combat, no active dialogue/cutscene): triggers Kreia's
/// Undivided philosophy conversation and a party companion's reaction once the Exile enters
/// Undivided (Purple) alignment.
pub fn poll_undivided_reactions(runner: &mut Runner) -> bool {
    if runner.server.dialogue.gui_state != 0 || crate::dialogue::running(runner).is_some() {
        return false;
    }
    let _ = crate::faction_bridge::poll_and_sync(runner);
    if crate::faction_bridge::poll_reputation_intro(runner) {
        return true;
    }
    if crate::telos_tsf_dispatch::poll_tsf_orbital_hail(runner) {
        return true;
    }
    if crate::kreia_telepathy::poll_kreia_telepathy(runner) {
        return true;
    }
    let module = active_module_lower(runner);
    if !is_safe_reaction_hub(&module) {
        return false;
    }
    let Some(&pc) = runner.server.party.creatures.first() else {
        return false;
    };
    if undivided_tier(&runner.server, pc) == 0 {
        return false;
    }
    // Never interrupt combat or active 1v1 fighting bouts.
    if crate::phase_a::active_solo_ring_bout_in_server(&runner.server) {
        return false;
    }
    let in_combat = runner.server.area.as_ref().is_some_and(|a| {
        a.objects.values().any(|t| match t {
            Thing::Creature(c) => {
                c.data.object.current_hp > 0
                    && c.data.stats.faction == 1
                    && c.data.party_member == 0
            }
            _ => false,
        })
    });
    if in_combat {
        return false;
    }

    ensure_module_hooks(runner);
    let mask = get_global(&runner.server, GLOBAL_UND_REAC_MASK);

    // 1. Kreia's "from such small acts, from such critical points" Undivided dialogue.
    if (mask & REAC_KREIA_BIT) == 0
        && let Some(kreia) = find_companion(runner, b"kreia")
    {
        set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_KREIA_BIT);
        queue_conversation(runner, kreia, pc, DLG_UND_KREIA);
        println!("undivided: triggered Kreia Undivided philosophy scene ({DLG_UND_KREIA})");
        return true;
    }

    // 2. Party companion Undivided aura reaction (Atton / Bao-Dur / Handmaiden / Visas / Mira / Disciple).
    if (mask & REAC_PARTY_BIT) == 0 {
        for tag in [
            &b"atton"[..],
            b"baodur",
            b"handmaiden",
            b"visasmarr",
            b"mira",
            b"disciple",
        ] {
            if let Some(comp) = find_companion(runner, tag) {
                set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_PARTY_BIT);
                queue_conversation(runner, comp, pc, DLG_UND_PARTY);
                println!(
                    "undivided: triggered companion reaction ({}) via {DLG_UND_PARTY}",
                    String::from_utf8_lossy(tag)
                );
                return true;
            }
        }
    }

    false
}

fn queue_conversation(runner: &mut Runner, owner: u32, pc: u32, dlg_resref: &str) {
    let mut args = vec![
        Value::Object(pc),
        Value::String(dlg_resref.to_string()),
        Value::Int(0),
        Value::Int(0),
        Value::Int(0),
    ];
    args.extend((0..6).map(|_| Value::String(String::new())));
    args.extend([Value::Int(0), Value::Int(-1), Value::Int(-1), Value::Int(0)]);
    let _ = runner.action_call(owner, "ActionStartConversation", &args, None);
}

// --- Custom Dialogue Script Dispatcher --------------------------------------------------------------

fn award_xp(runner: &mut Runner, owner: u32, xp: i32) {
    let Some(exile) = crate::disturbances::exile_pc(runner) else {
        return;
    };
    let _ = runner.engine_call("GiveXPToCreature", &[Value::Object(exile), Value::Int(xp)], owner);
}

fn adjust_kreia_influence(runner: &mut Runner, delta: i64) {
    // NPC_KREIA == 6 in PARTYTABLE.res `influence` array.
    let prev_raw = if let Some(table) = runner.server.party.table.as_mut()
        && let Some(slot) = table.influence.get_mut(6)
    {
        let prev = *slot as i32;
        let cur = if prev < 0 { 50 } else { prev as i64 };
        *slot = (cur + delta).clamp(0, 100);
        // Push Influence Gained summary notice (`event::INFLUENCE_GAINED = 9`, npc bit 6).
        if delta > 0 {
            runner.server.summary_events.push((9, 6));
        }
        Some(prev)
    } else {
        None
    };
    if let Some(prev) = prev_raw {
        crate::party_world::record_kreia_influence_delta(runner, prev, delta as i32);
    }
}

/// Dispatches Undivided custom dialogue conditionals & action scripts (`dialogue::run_vm`).
pub fn run_custom_dialogue_script(runner: &mut Runner, name: &str, owner: u32) -> Option<Option<i32>> {
    match name {
        S_UND_KRE_INF2 => {
            adjust_kreia_influence(runner, 8);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_KRE_INF1 => {
            adjust_kreia_influence(runner, 4);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_KRE_PTS => {
            crate::disturbances::award_undivided_alignment(runner, 1);
            adjust_kreia_influence(runner, 4);
            award_xp(runner, owner, 500);
            Some(None)
        }
        S_UND_HAS_ATT => Some(Some(i32::from(find_companion(runner, b"atton").is_some()))),
        S_UND_HAS_BAO => Some(Some(i32::from(find_companion(runner, b"baodur").is_some()))),
        S_UND_HAS_HND => Some(Some(i32::from(find_companion(runner, b"handmaiden").is_some()))),
        S_UND_HAS_VIS => Some(Some(i32::from(find_companion(runner, b"visasmarr").is_some()))),
        S_UND_HAS_MIR => Some(Some(i32::from(find_companion(runner, b"mira").is_some()))),
        S_UND_HAS_DIS => Some(Some(i32::from(find_companion(runner, b"disciple").is_some()))),
        S_UND_PTY_END => {
            award_xp(runner, owner, 250);
            Some(None)
        }
        S_VIS_UND_FX => {
            // Set royal purple smoke emitter tint on room `851nih46` and invoke vanilla calm
            // meditation animation `a_visas_cs2(5)` (peaceful Force resonance, NOT dark scream!).
            runner.server.cutscene.room_emitter_tint =
                Some(("851nih46".to_string(), VISAS_PURPLE_SMOKE_RGB));
            runner.server.script_params = [5, 0, 0, 0, 0];
            runner.server.script_params_unknown = false;
            let mut quiet = crate::script::Quiet;
            let _ = runner.run_script(b"a_visas_cs2", owner, &mut quiet);
            println!("undivided: 851nih46 Visas meditation tinted PURPLE smoke [0.64, 0.24, 0.94]");
            Some(None)
        }
        S_VIS_UND_END => {
            // Clear custom purple smoke override cleanly as Visas exits the meditation chamber,
            // fire vanilla `a_visas_cs2(2)` cleanup, and award serene Force mastery (+50 Max FP).
            runner.server.cutscene.room_emitter_tint = None;
            let mask = get_global(&runner.server, GLOBAL_UND_REAC_MASK);
            set_global(&mut runner.server, GLOBAL_UND_REAC_MASK, mask | REAC_VISAS_MEDIT_BIT);
            crate::disturbances::award_undivided_alignment(runner, 1);
            // Grant +50 bonus Max Force Points to Visas and Exile (matching vanilla meditation reward).
            if let Some(area) = runner.server.area.as_mut() {
                for thing in area.objects.values_mut() {
                    if let Thing::Creature(c) = thing
                        && (c.data.object.tag.eq_ignore_ascii_case(b"visasmarr")
                            || c.data.stats.is_pc != 0)
                    {
                        c.data.bonus_force_points = c.data.bonus_force_points.saturating_add(50);
                    }
                }
            }
            runner.server.summary_events.push((0xb, 50)); // event::FP_GAINED
            runner.server.script_params = [2, 0, 0, 0, 0];
            runner.server.script_params_unknown = false;
            let mut quiet = crate::script::Quiet;
            let _ = runner.run_script(b"a_visas_cs2", owner, &mut quiet);
            println!("undivided: Visas Ravager purple meditation completed (+50 Max FP)");
            Some(None)
        }
        _ => None,
    }
}

// --- Programmatic DLG Builders ----------------------------------------------------------------------

fn default_camera() -> Camera {
    Camera {
        listener: Vec::new(),
        angle: 0,
        id: -1,
        cam_height: 0,
        target_height: 0,
        animation: 0,
        fov: (-1.0f32).to_bits(),
        video_effect: -1,
    }
}

fn loc(text: &str) -> Option<LocText> {
    Some(LocText {
        strref: u32::MAX,
        strings: vec![(0, text.as_bytes().to_vec())],
    })
}

fn res(s: &str) -> Res {
    if s.is_empty() { [0; 16] } else { res_from_text(s.as_bytes()) }
}

fn link(index: u32, active: &str) -> Link {
    Link {
        active: res(active),
        index,
        params: [0; 5],
        active2: [0; 16],
        params2: [0; 5],
        not: 0,
        not2: 0,
        logic: 0,
        param_str: Vec::new(),
        param_str2: Vec::new(),
        display_inactive: Some(false),
    }
}

fn rlink(index: u32) -> Link {
    link(index, "")
}

fn entry_node(speaker: &str, text: &str, script: &str, links: Vec<Link>) -> Node {
    let link_count = links.len() as u32;
    Node {
        speaker: speaker.as_bytes().to_vec(),
        text: loc(text),
        script: res(script),
        params: [0; 5],
        script2: [0; 16],
        params2: [0; 5],
        param_str: Vec::new(),
        param_str2: Vec::new(),
        unskippable: 0,
        wait_flags: 0,
        delay: 0,
        delay_source: 0,
        no_vo: 1,
        sound: [0; 16],
        quest: Vec::new(),
        quest_entry: 0,
        plot_index: -1,
        plot_xp: 0,
        fade_type: 0,
        fade_color: [0; 3],
        fade_length: 0,
        fade_delay: 0,
        sound_exists: 0,
        alien_race: 0,
        emotion: 4,
        facial_anim: 0,
        anims: Vec::new(),
        camera: default_camera(),
        links,
        link_count,
        source: 0,
    }
}

fn reply_node(text: &str, script: &str, links: Vec<Link>) -> Node {
    entry_node("", text, script, links)
}

fn make_dlg(resref: &str, starting: Vec<Link>, entries: Vec<Node>, replies: Vec<Node>) -> Dlg {
    let r = res(resref);
    let cycle = angle_cycle(&r);
    Dlg {
        ok: true,
        stage: Stage::Done,
        links_loaded: true,
        camera_model: [0; 16],
        end_conversation: [0; 16],
        end_abort: [0; 16],
        skippable: 1,
        conversation_type: 0,
        computer_type: 0,
        ambient_track: [0; 16],
        unequip_items: 0,
        unequip_head_item: 0,
        animated_cut: 0,
        old_hit_check: 0,
        alien_race_owner: 0,
        delay_entry: 0,
        entry_count: entries.len() as u32,
        entries,
        entries_allocated: true,
        reply_count: replies.len() as u32,
        replies,
        replies_allocated: true,
        starting_count: starting.len() as u32,
        starting,
        starting_allocated: true,
        stunts: Vec::new(),
        stunt_count: 0,
        angle_cycle: cycle,
        second_cycle: cycle,
    }
}

/// Patches vanilla `851medit.dlg` IN MEMORY when Visas/Exile walks the Undivided (Purple) path:
/// keeps E00..E03 (authentic retail Visas voice-over & Force Sight wall runes!) completely intact,
/// then branches into the royal-purple smoke meditation delivering Jack's exact serenity monologue.
pub fn patch_visas_meditation_dlg(vanilla: &Dlg) -> Dlg {
    let mut patched = vanilla.clone();
    if patched.entries.len() < 14 {
        return patched;
    }
    let e_u0_idx = patched.entries.len() as u32;
    let e_u1_idx = e_u0_idx + 1;
    let e_u2_idx = e_u0_idx + 2;
    let e_u3_idx = e_u0_idx + 3;

    // Copy authentic retail E13 VO_ResRef ("Where once there was a world that was strong in the Force...")
    let mut e_u0 = patched.entries[13].clone();
    e_u0.script = res(S_VIS_UND_FX);
    e_u0.script2 = [0; 16];

    let r_u0_idx = patched.replies.len() as u32;
    let r_u1_idx = r_u0_idx + 1;
    let r_u2_idx = r_u0_idx + 2;

    e_u0.links = vec![rlink(r_u0_idx)];
    e_u0.link_count = 1;

    let e_u1 = entry_node(
        "VisasMarr",
        "The will we have is limited. Katarr brought me sorrow and pain; can I ever forgive the universe for destroying my people?",
        "",
        vec![rlink(r_u1_idx)],
    );
    let e_u2 = entry_node(
        "VisasMarr",
        "Whether I do or not is irrelevant; the Force had willed it to be so, and I surrender my will to the Force.",
        "",
        vec![rlink(r_u2_idx)],
    );
    let e_u3 = entry_node(
        "VisasMarr",
        "In stillness between light and shadow, Katarr is at rest -- and this body is a prison no longer.",
        S_VIS_UND_END,
        vec![],
    );

    patched.entries.push(e_u0);
    patched.entries.push(e_u1);
    patched.entries.push(e_u2);
    patched.entries.push(e_u3);
    patched.entry_count = patched.entries.len() as u32;

    // Silent cutscene continuation reply links between E_U0 -> E_U1 -> E_U2 -> E_U3
    patched.replies.push(reply_node("", "", vec![rlink(e_u1_idx)]));
    patched.replies.push(reply_node("", "", vec![rlink(e_u2_idx)]));
    patched.replies.push(reply_node("", "", vec![rlink(e_u3_idx)]));

    // Re-point E03's continuation reply so after the shared chamber glow (`E00..E03`), Visas enters E_U0.
    let r_from_e3_idx = patched.replies.len() as u32;
    patched.replies.push(reply_node("", "", vec![rlink(e_u0_idx)]));
    patched.reply_count = patched.replies.len() as u32;
    patched.entries[3].links = vec![rlink(r_from_e3_idx)];
    patched.entries[3].link_count = 1;
    patched
}

/// Kreia's signature Undivided philosophy conversation (`pr_und_kreia`).
pub fn build_kreia_undivided_dlg() -> Dlg {
    let entries = vec![
        // E0: Opening observation
        entry_node(
            "kreia",
            "Do you feel it now, Exile? Neither the blinding charity of the Jedi nor the frantic, gnawing hunger of the Sith...",
            "",
            vec![rlink(0)],
        ),
        // E1: Kreia's signature thesis adapted for the Undivided path
        entry_node(
            "kreia",
            "From such small acts -- from such critical points -- the universe and its masses may be moved. Cast too fiercely into the Light, and you breed weakness and dependence; plunge too recklessly into the Dark, and you become a slave to your own passions.",
            "",
            vec![rlink(1)],
        ),
        // E2: Recognition of the Purple / Undivided stillness
        entry_node(
            "kreia",
            "Yet you have stood upon the narrow ridge between them, refusing to yield your will to either echo. Even the Force bends strangely around you now -- neither golden nor crimson, but a quiet violet stillness.",
            "",
            vec![rlink(2), rlink(3), rlink(4)],
        ),
        // E3: Sovereign Will reply
        entry_node(
            "kreia",
            "Good. A Jedi kneels to an abstract code; a Sith kneels to rage. Only one who sees the whole board without flinching can ever hope to stand unbroken when the echoes converge.",
            S_UND_KRE_INF2,
            vec![],
        ),
        // E4: Clear-eyed balance reply
        entry_node(
            "kreia",
            "Then hold fast to that clarity. Compassion without discipline destroys as surely as cruelty without purpose. Walk the center, and let both Orders wonder what you have become.",
            S_UND_KRE_INF1,
            vec![],
        ),
        // E5: Surrender to the Whole reply
        entry_node(
            "kreia",
            "Curious... to surrender not to Light nor Dark, but to the undivided current beneath them both. Perhaps there is still something you may teach even me. We shall see what comes of it.",
            S_UND_KRE_PTS,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("[Continue]", "", vec![rlink(1)]),
        reply_node("[Continue]", "", vec![rlink(2)]),
        reply_node(
            "I refuse to be owned by either the Jedi or the Sith. Every choice has to be weighed on its own consequences.",
            "",
            vec![rlink(3)],
        ),
        reply_node(
            "Balance isn't indifference, Kreia -- it's acting with clear eyes instead of blind dogma or rage.",
            "",
            vec![rlink(4)],
        ),
        reply_node(
            "Light and Dark are halves of one current. I won't tear the Force apart to satisfy either side.",
            "",
            vec![rlink(5)],
        ),
    ];
    make_dlg(DLG_UND_KREIA, vec![rlink(0)], entries, replies)
}

/// Party member reactions to the Exile's Purple / Undivided aura (`pr_und_party`).
pub fn build_party_undivided_dlg() -> Dlg {
    let entries = vec![
        // E0: Atton
        entry_node(
            "atton",
            "Whoa -- hold on a second. Did you just... no, seriously, look at yourself. Usually when Jedi go off the deep end they either start glowing like a Corellian sunlamp or looking like they haven't slept since the Mandalorian Wars. You? It's like violet static before a storm. Kinda unnerving... in a good way.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E1: Bao-Dur
        entry_node(
            "baodur",
            "General... my sensors aren't reading anything wrong with your vitals, yet the air around you feels completely still. Like the eye of an ion storm on Malachor, without the screaming. Neither light nor shadow -- just whole.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E2: Handmaiden
        entry_node(
            "handmaiden",
            "My sisters taught that any path outside the Light leads inevitably to rot and corruption. Yet I watch you move, and there is no taint in you -- only a centered violet calm I have never seen in Atris's records.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E3: Visas Marr
        entry_node(
            "visasmarr",
            "Through the Force, most beings burn stark white or jagged crimson. When I look upon you now, I see neither flame -- only deep twilight amethyst, unshaken by fear or desire. It is... quiet.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E4: Mira
        entry_node(
            "mira",
            "Hey, don't look now, but you're giving off a weird purple sheen -- not the blinding Jedi halo and not the Sith-creepiness either. Whatever you're doing with the Force, at least it doesn't make you preach at me.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E5: Disciple
        entry_node(
            "disciple",
            "Remarkable... the ancient archives spoke of rare Force-sensitives who harmonized both poles without fracturing their minds. There is a violet resonance around you that defies every Jedi classification.",
            "",
            vec![rlink(0), rlink(1)],
        ),
        // E6: Closing acknowledgment
        entry_node(
            "",
            "Whatever path you're carving out there, I'm with you. Just try not to let Kreia turn it into another three-hour lecture.",
            S_UND_PTY_END,
            vec![],
        ),
    ];
    let replies = vec![
        reply_node("I feel clearer than I have since before Malachor. Neither pulled by anger nor blinded by rigid rules.", "", vec![rlink(6)]),
        reply_node("Don't worry about the color of the aura -- just stay sharp.", "", vec![rlink(6)]),
    ];
    let starts = vec![
        link(0, S_UND_HAS_ATT),
        link(1, S_UND_HAS_BAO),
        link(2, S_UND_HAS_HND),
        link(3, S_UND_HAS_VIS),
        link(4, S_UND_HAS_MIR),
        link(5, S_UND_HAS_DIS),
    ];
    make_dlg(DLG_UND_PARTY, starts, entries, replies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undivided_tier_distinguishes_pure_light_dark_and_purple() {
        let mut s = Server::blank_for_test();
        let pc_id = ObjectId(0x8000_0000);
        let mut pc = tsl_world::Creature::new(pc_id);
        pc.stats.is_pc = 1;
        pc.stats.good_evil = 50;
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        area.objects.insert(
            pc_id,
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id.0, 0.4, 0.4, 1.8),
            })),
        );
        s.area = Some(area);
        s.party.creatures.push(pc_id.0);

        // Fresh neutral character: tier 0
        assert_eq!(undivided_tier(&s, pc_id.0), 0);

        // 1 Undivided point -> Tier 1 Purple
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 1);
        assert_eq!(undivided_tier(&s, pc_id.0), 1);

        // 3 Undivided points -> Tier 2 Deep Undivided Mastery
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 3);
        assert_eq!(undivided_tier(&s, pc_id.0), 2);
    }

    #[test]
    fn kreia_and_party_dlgs_contain_expected_lines() {
        let k = build_kreia_undivided_dlg();
        assert!(k.entries.iter().any(|e| {
            e.text
                .as_ref()
                .and_then(|t| t.strings.first())
                .is_some_and(|(_, b)| String::from_utf8_lossy(b).contains("From such small acts"))
        }));
        let p = build_party_undivided_dlg();
        assert_eq!(p.starting.len(), 6);
    }

    fn test_server_with_party() -> (Server, u32, u32, u32, u32, u32) {
        let mut s = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let wm = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), wm);
        let mut insert_cr = |raw_id: u32, tag: &[u8], ge: u16, race: u16, player_created: u32, party_member: u32| {
            let oid = ObjectId(raw_id);
            let mut c = tsl_world::Creature::new(oid);
            c.object.tag = tag.to_vec();
            c.stats.good_evil = ge;
            c.stats.race = race;
            c.player_created = player_created;
            c.stats.is_pc = player_created;
            c.party_member = party_member;
            area.list.push(oid);
            area.objects.insert(
                oid,
                Thing::Creature(Box::new(crate::area::Creature {
                    data: c,
                    pathfind: tsl_walkmesh::Walker::new(raw_id, 0.4, 0.4, 1.8),
                })),
            );
            raw_id
        };
        let exile = insert_cr(0x8000_0001, b"exile", 50, 6, 1, 1);
        let kreia = insert_cr(0x8000_0002, b"kreia", 50, 6, 0, 1);
        let visas = insert_cr(0x8000_0003, b"visasmarr", 50, 6, 0, 1);
        let atton = insert_cr(0x8000_0004, b"atton", 50, 6, 0, 1);
        let t3m4 = insert_cr(0x8000_0005, b"t3m4", 50, 5, 0, 1);
        s.area = Some(area);
        s.party.creatures = vec![exile, kreia, visas, atton, t3m4];
        s.party.npcs = vec![-1, 6, 9, 0, 7];
        (s, exile, kreia, visas, atton, t3m4)
    }

    #[test]
    fn force_sight_balance_zone_purple_even_at_zero_and_scales_progressively() {
        let (mut s, exile, kreia, visas, atton, t3m4) = test_server_with_party();

        // 1. Even at 0 total alignment points, Exile in Balance Zone (30..=70) renders soft lavender purple
        //    with minimal glow intensity (alpha in 0.08..=0.14).
        for ge in [BALANCE_ZONE_MIN, 40, 50, 60, BALANCE_ZONE_MAX] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = ge;
            }
            let c0 = force_sight_override_colour(&s, exile)
                .expect("Exile in Balance Zone must be purple even at 0 total alignment points");
            assert!(c0[2] > c0[0] && c0[0] > c0[1], "0-pt Balance Zone must be purple hue (B>R>G), got {c0:?}");
            assert!(
                (0.08..=0.14).contains(&c0[3]),
                "0-pt Balance Zone glow alpha must be subtle (0.08..=0.14), got {}",
                c0[3]
            );
        }
        if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.stats.good_evil = 50;
        }
        let c0 = force_sight_override_colour(&s, exile).unwrap();

        // 2. Pure Undivided choices (`PR_UNDIVIDED_PTS`) grow the purple aura even with 0 LS/DS totals.
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 3);
        let c_und = force_sight_override_colour(&s, exile).unwrap();
        assert!(c_und[3] > c0[3], "PR_UNDIVIDED_PTS must increase glow alpha ({} -> {})", c0[3], c_und[3]);
        assert!(c_und[1] < c0[1] && c_und[2] > c0[2], "PR_UNDIVIDED_PTS must deepen purple saturation");

        // 3. Mid total alignment (ls=25, ds=25, und=0 -> total=50) vs High total alignment (ls=50, ds=50 -> total=100).
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 0);
        set_global(&mut s, "G_PC_Light_Total", 25);
        set_global(&mut s, "G_PC_Dark_Total", 25);
        let c_mid = force_sight_override_colour(&s, exile).unwrap();

        set_global(&mut s, "G_PC_Light_Total", 50);
        set_global(&mut s, "G_PC_Dark_Total", 50);
        let c_high = force_sight_override_colour(&s, exile).unwrap();

        assert!(c0[3] < c_mid[3] && c_mid[3] < c_high[3], "alpha must ramp strictly: 0={} < mid={} < high={}", c0[3], c_mid[3], c_high[3]);
        assert!((c_high[3] - 1.0).abs() < 1e-5, "peak purple alpha must reach 1.0 (got {})", c_high[3]);
        assert!(c0[1] > c_mid[1] && c_mid[1] > c_high[1], "green must drop for richer royal violet saturation");
        assert!(c0[2] < c_mid[2] && c_mid[2] < c_high[2], "blue channel must climb toward 1.0");
        assert!(c_high[2] > c_high[0] && c_high[0] > c_high[1], "peak purple must stay true royal amethyst (B>R>G)");

        // 4. Switching controlled party leader to Kreia (Kreia looking at Exile in Force Sight!):
        //    Exile & Force-bonded balanced Visas stay vivid purple; Atton shows subtle twilight-violet
        //    strictly below Exile's balanced intensity (while remaining undivided_tier == 0);
        //    Kreia and droid T3-M4 stay vanilla (None).
        s.party.controlled = Some(kreia);
        assert_eq!(force_sight_override_colour(&s, exile), Some(c_high));
        assert_eq!(force_sight_override_colour(&s, visas), Some(c_high));
        let c_atton = force_sight_override_colour(&s, atton)
            .expect("Atton in grey range (30..=70) must show subtle twilight-violet undertone");
        assert!(c_atton[2] > c_atton[0] && c_atton[0] > c_atton[1], "Atton undertone must be muted violet (B>R>G), got {c_atton:?}");
        assert!(
            (0.06..=0.22).contains(&c_atton[3]) && c_atton[3] < c_high[3],
            "Atton alpha must stay capped in 0.06..=0.22 and below Exile: atton={} exile={}",
            c_atton[3],
            c_high[3]
        );
        assert_eq!(undivided_tier(&s, atton), 0, "Atton must remain undivided_tier == 0");
        assert_eq!(force_sight_override_colour(&s, kreia), None, "Kreia must keep vanilla Force Sight colour");
        assert_eq!(force_sight_override_colour(&s, t3m4), None, "Droid T3-M4 must never get purple override");

        // 5. Pure Light Side (>70) or Pure Dark Side (<30) preserves vanilla blue / red 100% untouched.
        for pure_ge in [0u16, 15, 29, 71, 85, 100] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = pure_ge;
            }
            assert_eq!(
                force_sight_override_colour(&s, exile),
                None,
                "Exile outside Balance Zone (good_evil={pure_ge}) must preserve vanilla LS blue / DS red"
            );
        }

        // 6. Pure LS/DS Visas outside Balance Zone stays vanilla blue/red even when Exile is balanced.
        if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.stats.good_evil = 50;
        }
        for visas_ge in [15u16, 85] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(visas)) {
                c.data.stats.good_evil = visas_ge;
            }
            assert_eq!(
                force_sight_override_colour(&s, visas),
                None,
                "Visas outside Balance Zone (good_evil={visas_ge}) must preserve vanilla blue/red"
            );
        }
    }

    #[test]
    fn pull_alignment_toward_center_draws_towards_50_without_overshoot() {
        assert_eq!(pull_alignment_toward_center(68, 2), 60);
        assert_eq!(pull_alignment_toward_center(26, 2), 34);
        assert_eq!(pull_alignment_toward_center(52, 2), 50);
        assert_eq!(pull_alignment_toward_center(48, 2), 50);
        assert_eq!(pull_alignment_toward_center(50, 2), 50);
        assert_eq!(pull_alignment_toward_center(100, 15), 50);
        assert_eq!(pull_alignment_toward_center(0, 15), 50);
        assert_eq!(pull_alignment_toward_center(68, 0), 68);
        assert_eq!(pull_alignment_toward_center(26, 0), 26);
        assert_eq!(pull_alignment_toward_center(56, 1), 52);
        assert_eq!(pull_alignment_toward_center(44, 1), 48);
    }

    #[test]
    fn atton_gets_subtle_purple_below_exile_and_stays_tier_zero() {
        let (mut s, exile, _kreia, _visas, atton, _t3m4) = test_server_with_party();

        // Across 0, 25, 50, and 100 total alignment points, Atton's muted violet stays strictly
        // fainter (alpha 0.06..=0.22) and less saturated (B-G) than a balanced Exile.
        for (ls, ds, und) in [(0u8, 0u8, 0u8), (12, 13, 0), (25, 25, 0), (50, 50, 3)] {
            set_global(&mut s, "G_PC_Light_Total", ls);
            set_global(&mut s, "G_PC_Dark_Total", ds);
            set_global(&mut s, GLOBAL_UNDIVIDED_PTS, und);

            let ex_col = force_sight_override_colour(&s, exile).expect("balanced Exile purple");
            let at_col = force_sight_override_colour(&s, atton).expect("grey Atton subtle purple");
            assert!(at_col[2] > at_col[0] && at_col[0] > at_col[1], "Atton must be purple hue: {at_col:?}");
            assert!((0.06..=0.22).contains(&at_col[3]), "Atton alpha out of subtle range: {}", at_col[3]);
            assert!(
                at_col[3] < ex_col[3],
                "Atton alpha ({}) must stay strictly below Exile ({}) at ({ls},{ds},{und})",
                at_col[3],
                ex_col[3]
            );
            assert!(
                (at_col[2] - at_col[1]) < (ex_col[2] - ex_col[1]),
                "Atton saturation must stay strictly below Exile"
            );
            assert_eq!(undivided_tier(&s, atton), 0, "Atton must NEVER enter Undivided tier >= 1");
            assert_eq!(balance_buff_tier(&s, atton), BalanceBuffTier::None, "Atton must NEVER get Balance buff");
        }

        // Atton inside grey edge bounds (30 and 70) stays subtle purple.
        for grey_ge in [BALANCE_ZONE_MIN, 45, 50, 60, BALANCE_ZONE_MAX] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton)) {
                c.data.stats.good_evil = grey_ge;
            }
            assert!(
                force_sight_override_colour(&s, atton).is_some(),
                "Atton at good_evil={grey_ge} must show subtle twilight-violet"
            );
        }

        // Atton pushed fully Light (>70) or fully Dark (<30) reverts to vanilla blue/red (None).
        for extreme_ge in [0u16, 15, 29, 71, 85, 100] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(atton)) {
                c.data.stats.good_evil = extreme_ge;
            }
            assert_eq!(
                force_sight_override_colour(&s, atton),
                None,
                "Atton outside 30..=70 (good_evil={extreme_ge}) must revert to vanilla Force Sight"
            );
        }
    }

    #[test]
    fn balance_buff_tier_server_applies_only_to_exile_with_exact_cha_bonuses() {
        let (mut s, exile, kreia, visas, atton, t3m4) = test_server_with_party();

        // 1. Fresh Exile (0 pts) & early-game alignment totals (< 50): strictly ZERO free buffs!
        assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::None);
        assert_eq!(balance_buff_tier(&s, exile), BalanceBuffTier::None);
        assert_eq!(active_exile_balance_cha_bonus(&s), None);

        set_global(&mut s, "G_PC_Light_Total", 25);
        set_global(&mut s, "G_PC_Dark_Total", 24); // total = 49 < 50!
        assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::None);
        assert_eq!(active_exile_balance_cha_bonus(&s), None);

        // Even 3 Purple choices alone (3 * 8 = 24 < 50) do NOT unlock free early-game buffs!
        set_global(&mut s, "G_PC_Light_Total", 0);
        set_global(&mut s, "G_PC_Dark_Total", 0);
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 3);
        assert_eq!(active_exile_balance_cha_bonus(&s), None);

        // 2. Earned threshold (>= 50 cumulative shifts: e.g. LS 25 + DS 25 = 50):
        //    Dead center 50 (and tight core 46..=54) grants exact +3 CHA Base Mastery cap!
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 0);
        set_global(&mut s, "G_PC_Light_Total", 25);
        set_global(&mut s, "G_PC_Dark_Total", 25);
        for core_ge in [46u16, 48, 50, 52, 54] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = core_ge;
            }
            assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::CenterMastery);
            assert_eq!(balance_buff_tier(&s, exile), BalanceBuffTier::Mastery);
            assert_eq!(active_exile_balance_cha_bonus(&s), Some((exile, 3)));
            assert_eq!(
                proximity_balance_mastery_label(UndividedBalanceTier::CenterMastery, 2, core_ge),
                Some("UNDIVIDED MASTERY (+3 CHA)")
            );
        }

        // 3. Mid tight equilibrium (43..=45 and 55..=57) scales cleanly to +2 CHA!
        for mid_ge in [43u16, 44, 45, 55, 56, 57] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = mid_ge;
            }
            assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::InnerEquilibrium);
            assert_eq!(balance_buff_tier(&s, exile), BalanceBuffTier::Baseline);
            assert_eq!(active_exile_balance_cha_bonus(&s), Some((exile, 2)));
            assert_eq!(
                proximity_balance_mastery_label(UndividedBalanceTier::InnerEquilibrium, 1, mid_ge),
                Some("UNDIVIDED EQUILIBRIUM (+2 CHA)")
            );
        }

        // 4. Outer tight equilibrium (40..=42 and 58..=60) scales cleanly to +1 CHA!
        for outer_ge in [40u16, 41, 42, 58, 59, 60] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = outer_ge;
            }
            assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::OuterEquilibrium);
            assert_eq!(balance_buff_tier(&s, exile), BalanceBuffTier::Baseline);
            assert_eq!(active_exile_balance_cha_bonus(&s), Some((exile, 1)));
            assert_eq!(
                proximity_balance_mastery_label(UndividedBalanceTier::OuterEquilibrium, 1, outer_ge),
                Some("UNDIVIDED BALANCE (+1 CHA)")
            );
        }

        // 5. Outside tight window (39 or 61, plus old loose 30..39 / 61..70): strictly 0 CHA!
        for out_ge in [0u16, 30, 35, 39, 61, 65, 70, 75, 100] {
            if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
                c.data.stats.good_evil = out_ge;
            }
            assert_eq!(proximity_balance_tier(&s, exile), UndividedBalanceTier::None);
            assert_eq!(balance_buff_tier(&s, exile), BalanceBuffTier::None);
            assert_eq!(active_exile_balance_cha_bonus(&s), None);
            assert_eq!(balance_mastery_label(BalanceBuffTier::None, 2, out_ge), None);
        }

        // 6. Earned via Purple choices + LS/DS (e.g. 3 Purple = 24 + LS 13 + DS 13 = 50) unlocks +3 at 50,
        //    and extreme cumulative totals (LS 100 + DS 100 + 10 Purple) NEVER exceed the +3 CHA Base cap!
        if let Some(Thing::Creature(c)) = s.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.stats.good_evil = 50;
        }
        set_global(&mut s, "G_PC_Light_Total", 13);
        set_global(&mut s, "G_PC_Dark_Total", 13);
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 3);
        assert_eq!(active_exile_balance_cha_bonus(&s), Some((exile, 3)));

        set_global(&mut s, "G_PC_Light_Total", 100);
        set_global(&mut s, "G_PC_Dark_Total", 100);
        set_global(&mut s, GLOBAL_UNDIVIDED_PTS, 10);
        assert_eq!(active_exile_balance_cha_bonus(&s), Some((exile, 3)));

        // 7. Companions and droids NEVER receive the Exile Balance CHA buff.
        for npc in [kreia, visas, atton, t3m4] {
            assert_eq!(proximity_balance_tier(&s, npc), UndividedBalanceTier::None);
            assert_eq!(balance_buff_tier(&s, npc), BalanceBuffTier::None);
        }
    }

    #[test]
    fn kreia_and_visas_undivided_scripts_pull_alignment_toward_center() {
        let (s, exile, _kreia, visas, _atton, _t3m4) = test_server_with_party();
        let mut runner = Runner::new(
            s,
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.stats.good_evil = 64;
        }
        assert_eq!(run_custom_dialogue_script(&mut runner, S_UND_KRE_PTS, exile), Some(None));
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.good_evil,
            60,
            "S_UND_KRE_PTS (+1 purple) must pull 64 -> 60 toward center 50"
        );
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 1);

        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile)) {
            c.data.stats.good_evil = 36;
        }
        assert_eq!(run_custom_dialogue_script(&mut runner, S_VIS_UND_END, visas), Some(None));
        assert_eq!(
            runner.creature_of(exile).unwrap().data.stats.good_evil,
            40,
            "S_VIS_UND_END (+1 purple) must pull 36 -> 40 toward center 50"
        );
        assert_eq!(get_global(&runner.server, GLOBAL_UNDIVIDED_PTS), 2);
    }
}
