//! 2004 KOTOR II Pause Menu Factions Screen (`gui_factions.rs`).
//!
//! Structured cleanly along a **generic UI core vs. KOTOR II simulation adapter** boundary:
//! - **Core types** ([`TopBarLayout`], [`FactionFilter`], [`FactionSort`], [`FactionPanelRow`],
//!   [`DockingClearance`], [`FactionsSnapshot`], [`FactionUiState`]) have zero dependency on
//!   `MemWorld` or retail `.gui` memory layouts, keeping layout math, filtering, sorting,
//!   formatting, and meter geometry directly testable and reusable.
//! - **KOTOR II adapter** ([`snapshot_from_runner`]) reads all 12 canonical `PR_REP_*` standings
//!   live from `tsl_sim::faction_bridge` / `GLOBALVARS.res` (strictly keeping G0-T0's Shadow
//!   Network locked until recruited), Citadel Station orbital docking & embargo state from
//!   `tsl_sim::citadel_orbital`, midgame faction pacts from `tsl_sim::midgame_factions`, and
//!   Force Sight x G0-T0 Resonance / Ravager Palindrome status from [`crate::faction_reputation`].
//!
//! All player-visible strings are strictly 7-bit pure ASCII (`--`, `'`, `"`).

use tsl_gui::mem::Draw;
use tsl_sim::citadel_orbital::{self, CitadelModuleId};
use tsl_sim::faction_bridge::{
    self, COURT_PENDING, COURT_RULING_CZERKA, COURT_RULING_ITHORIANS,
    COURT_RULING_THIRD_WAY_COMPROMISE, ContentUnlockTier, DISPUTE_BALANCED_COMPROMISE,
    DISPUTE_CZERKA, DISPUTE_ITHORIAN, DISPUTE_UNRESOLVED, FactionId, FactionStanding,
    GLOBAL_TEL_COURT_RULING, GLOBAL_TEL_DISPUTE_Q1, GLOBAL_TEL_DISPUTE_Q2, GLOBAL_TEL_DISPUTE_Q3,
    GOTO_ASCENDANT_MIN, REP_MAX, REP_MIN, TIER_HOSTILE_MAX, UNLOCK_TIER_FAVORED_CONTENT,
    UNLOCK_TIER_REVERED_CONTENT, UNLOCK_TIER_TRUSTED_CONTENT,
};
use tsl_sim::midgame_factions::{
    GLOBAL_MID_FAC_A, GLOBAL_MID_FAC_B, MID_A_EXCH_CONTRACT_HI, MID_A_EXCH_REVENGE_BEAT,
    MID_A_EXCH_SUMMIT_DONE, MID_A_HUTT_FUEL_PACT, MID_A_REF_BROKER_DONE, MID_A_REF_EVAC_CORRIDOR,
    MID_A_SER_MUSTER_DONE, MID_A_SER_SURPLUS_ARMS, MID_B_DAN_KHOONDA_LOG, MID_B_DAN_REPUB_APEX,
    MID_B_MANDO_BESKAR, MID_B_MANDO_MUSTER, MID_B_OND_CHARTER_ACK, MID_B_OND_ROY_BACKED,
    MID_B_OND_SEP_BACKED,
};
use tsl_sim::script::Runner;

use crate::faction_reputation::{
    self, PalindromeOutcomeTier, PlanetTheater, ResonanceStatus,
};
use crate::gui_colours;

// ====================================================================================================
// Pause Menu Top-Bar Constants & Tab Cycling Order
// ====================================================================================================

/// Custom Project Redemption flag icon texture (`pack/ui/pr_rep_flag_pos.tga`).
pub const FLAG_ICON_POS: &str = "pr_rep_flag_pos";
/// Negative reputation flag icon texture (`pack/ui/pr_rep_flag_neg.tga`).
pub const FLAG_ICON_NEG: &str = "pr_rep_flag_neg";

/// Button tag for the Factions tab injected into `top_p.gui`.
pub const TAG_BTN_FACTIONS: &str = "BTN_FAC";
/// Highlight label tag for the Factions flag icon injected into `top_p.gui`.
pub const TAG_LBLH_FACTIONS: &str = "LBLH_FAC";

/// Screen index for `ScreenId::Factions` (appended after vanilla `0..=7` so all vanilla
/// `menu_ctor` IDs `0..=7` and hotkeys `U,I,P,K,L,J,M,O` remain 100% intact).
pub const SCREEN_INDEX_FACTIONS: usize = 8;

/// Visual & LB/RB (`Q`/`E`) cycling order across the 9 pause menu tabs:
/// `Equip(0) | Inventory(1) | Character(2) | Abilities(3) | Party(4) | Journal(5) | Map(6) | Factions(8) | Options(7)`.
pub const PAUSE_TAB_CYCLE_ORDER: [usize; 9] = [0, 1, 2, 3, 4, 5, 6, SCREEN_INDEX_FACTIONS, 7];

/// Top-bar button tags shifted left by one tab slot to make room for `BTN_FAC` between `Map` and `Options`.
pub const SHIFTED_TAB_BUTTONS: [&str; 7] = [
    "BTN_EQU", "BTN_INV", "BTN_CHAR", "BTN_ABI", "BTN_MSG", "BTN_JOU", "BTN_MAP",
];

/// Top-bar highlight icon tags shifted left alongside [`SHIFTED_TAB_BUTTONS`].
pub const SHIFTED_TAB_LABELS: [&str; 7] = [
    "LBLH_EQU", "LBLH_INV", "LBLH_CHA", "LBLH_ABI", "LBLH_MSG", "LBLH_JOU", "LBLH_MAP",
];

/// Screen title label tags across vanilla pause menu `.gui` layouts that should stay centered inside
/// the shortened `LBL_SECTITLE` rounded rectangle.
pub const SCREEN_TITLE_TAGS: [&str; 3] = ["LBL_TITLE", "LBL_INV", "LBL_ABILITIES"];

/// Steps one tab forward (`RB`/`E`) or backward (`LB`/`Q`) along [`PAUSE_TAB_CYCLE_ORDER`],
/// wrapping cleanly at both ends.
pub fn step_pause_screen(current_index: usize, forward: bool) -> usize {
    let pos = PAUSE_TAB_CYCLE_ORDER
        .iter()
        .position(|&idx| idx == current_index)
        .unwrap_or(0);
    let len = PAUSE_TAB_CYCLE_ORDER.len();
    let next_pos = if forward {
        (pos + 1) % len
    } else {
        (pos + len - 1) % len
    };
    PAUSE_TAB_CYCLE_ORDER[next_pos]
}

// ====================================================================================================
// Resolution-Independent Top-Bar Layout Calculation
// ====================================================================================================

/// Computed extents for inserting the Factions Flag tab cleanly into `top_p.gui` by shifting the
/// first 7 tabs left by one slot pitch and trimming the right tail of `LBL_SECTITLE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopBarLayout {
    /// Horizontal shift applied to `Equip..Map` (negative pixels, e.g. `-47` at `800x600`).
    pub shift_x: i32,
    /// Shortened extent for `LBL_SECTITLE` (preserves original left/top/height, shrinks width).
    pub sectitle_ext: [i32; 4],
    /// Exact extent for the newly injected `BTN_FAC` (occupies `BTN_MAP`'s former slot).
    pub btn_fac_ext: [i32; 4],
    /// Exact extent for the newly injected `LBLH_FAC` (occupies `LBLH_MAP`'s former slot).
    pub lblh_fac_ext: [i32; 4],
}

/// Computes resolution-scaled top-bar placement from the live extents of `LBL_SECTITLE`,
/// `BTN_EQU`, `BTN_INV`, `BTN_MAP`, and `LBLH_MAP` after `top_p.gui` has been loaded.
pub fn compute_top_bar_layout(
    sectitle: [i32; 4],
    btn_equ: [i32; 4],
    btn_inv: [i32; 4],
    btn_map: [i32; 4],
    lblh_map: [i32; 4],
) -> TopBarLayout {
    let pitch = (btn_inv[0] - btn_equ[0]).max(btn_equ[2] + 2);
    let new_equ_left = btn_equ[0] - pitch;
    // Keep the exact vanilla gap between `LBL_SECTITLE`'s right edge and `BTN_EQU`'s left edge.
    let orig_gap = (btn_equ[0] - (sectitle[0] + sectitle[2])).max(2);
    let new_sec_width = (new_equ_left - orig_gap - sectitle[0]).max(120);
    TopBarLayout {
        shift_x: -pitch,
        sectitle_ext: [sectitle[0], sectitle[1], new_sec_width, sectitle[3]],
        btn_fac_ext: btn_map,
        lblh_fac_ext: lblh_map,
    }
}

/// Clamps and recenters a screen's top-left title label (`LBL_TITLE`, `LBL_INV`, `LBL_ABILITIES`)
/// so it fits comfortably inside the shortened `LBL_SECTITLE` rounded rectangle at any resolution.
pub fn clamp_title_extent(sectitle_ext: [i32; 4], title_ext: [i32; 4]) -> [i32; 4] {
    let pad = (sectitle_ext[2] / 28).clamp(4, 14);
    let min_left = sectitle_ext[0] + pad;
    let max_width = (sectitle_ext[2] - pad * 2).max(80);
    let left = title_ext[0].max(min_left);
    let avail = (sectitle_ext[0] + sectitle_ext[2] - pad - left).max(80);
    let width = title_ext[2].min(max_width).min(avail);
    [left, title_ext[1], width, title_ext[3]]
}

// ====================================================================================================
// Faction UI Data Model & Filters
// ====================================================================================================

/// Theater filter tabs across the Factions screen header bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactionFilter {
    All,
    Telos,
    Midgame,
    Galaxy,
}

impl FactionFilter {
    pub const ALL_MODES: [FactionFilter; 4] = [
        Self::All,
        Self::Telos,
        Self::Midgame,
        Self::Galaxy,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All (12)",
            Self::Telos => "Telos IV",
            Self::Midgame => "Midgame",
            Self::Galaxy => "Galaxy",
        }
    }

    pub const fn matches(self, theater: PlanetTheater) -> bool {
        match self {
            Self::All => true,
            Self::Telos => matches!(theater, PlanetTheater::Telos),
            Self::Midgame => matches!(
                theater,
                PlanetTheater::NarShaddaa | PlanetTheater::OnderonDxun | PlanetTheater::Dantooine
            ),
            Self::Galaxy => matches!(theater, PlanetTheater::GalaxyWide),
        }
    }

    pub fn step(self, forward: bool) -> Self {
        let pos = Self::ALL_MODES.iter().position(|&m| m == self).unwrap_or(0);
        let len = Self::ALL_MODES.len();
        Self::ALL_MODES[if forward { (pos + 1) % len } else { (pos + len - 1) % len }]
    }
}

/// Sort order for the Factions left list box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactionSort {
    Canonical,
    ByStandingDesc,
}

impl FactionSort {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Canonical => Self::ByStandingDesc,
            Self::ByStandingDesc => Self::Canonical,
        }
    }

    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Canonical => "Order: Canon",
            Self::ByStandingDesc => "Order: Standing",
        }
    }
}

/// Citadel Station docking clearance & alternate port access summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CitadelDockingStatus {
    pub tsf_embargo_active: bool,
    pub tsf_hangar_unlocked: bool,
    pub orbital_prosperity: u8,
    pub discovered_modules_count: u8,
    pub alternate_ports: Vec<&'static str>,
    pub summary_badge: String,
    pub detail_line: String,
}

/// One UI-ready row representing a single canonical faction.
#[derive(Clone, Debug, PartialEq)]
pub struct FactionPanelRow {
    pub id: FactionId,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub theater: PlanetTheater,
    pub score: i8,
    pub standing: FactionStanding,
    pub standing_label: &'static str,
    pub unlock_tier: ContentUnlockTier,
    pub locked: bool,
    pub next_threshold: Option<i8>,
    pub active_resonances: usize,
    pub accent_rgb: [f32; 3],
    pub perks: Vec<String>,
    pub alliance_note: String,
    pub docking_note: String,
}

/// Full immutable snapshot powering the Factions pause menu screen.
#[derive(Clone, Debug)]
pub struct FactionsSnapshot {
    pub reputation_active: bool,
    pub goto_unlocked: bool,
    pub force_sight_unlocked: bool,
    pub rows: Vec<FactionPanelRow>,
    pub docking: CitadelDockingStatus,
    pub court_ruling_label: &'static str,
    pub surface_disputes_done: u8,
    pub fuel_secured: bool,
    pub active_resonances_count: usize,
    pub sensed_resonances_count: usize,
    pub allied_count: usize,
    pub hostile_count: usize,
    pub palindrome_tier: PalindromeOutcomeTier,
    pub citadel_defense_rating: i32,
    pub orbital_fuel_readiness: i32,
    pub goto_sabotage_factor: i32,
    pub total_convergence_score: i32,
}

/// Interactive state for the Factions screen (filter, sort, selection, overview toggle).
#[derive(Clone, Debug, Default)]
pub struct FactionUiState {
    pub filter: FactionFilter,
    pub sort: FactionSort,
    pub selected_faction: Option<FactionId>,
    pub overview_mode: bool,
}

impl Default for FactionFilter {
    fn default() -> Self {
        Self::All
    }
}

impl Default for FactionSort {
    fn default() -> Self {
        Self::Canonical
    }
}

impl FactionUiState {
    /// Returns the filtered and sorted view of rows from `snap`.
    pub fn visible_rows<'a>(&self, snap: &'a FactionsSnapshot) -> Vec<&'a FactionPanelRow> {
        let mut out: Vec<&FactionPanelRow> = snap
            .rows
            .iter()
            .filter(|r| self.filter.matches(r.theater))
            .collect();
        if self.sort == FactionSort::ByStandingDesc {
            out.sort_by(|a, b| {
                a.locked
                    .cmp(&b.locked)
                    .then_with(|| b.score.cmp(&a.score))
                    .then_with(|| a.id.index().cmp(&b.id.index()))
            });
        }
        out
    }

    /// Resolves the currently selected row index within `visible_rows(snap)`.
    pub fn selected_visible_index(&self, snap: &FactionsSnapshot) -> usize {
        let rows = self.visible_rows(snap);
        if rows.is_empty() {
            return 0;
        }
        if let Some(id) = self.selected_faction
            && let Some(pos) = rows.iter().position(|r| r.id == id)
        {
            return pos;
        }
        0
    }

    /// Selects row `idx` from the currently visible list and exits Galaxy Overview mode.
    pub fn select_visible_index(&mut self, snap: &FactionsSnapshot, idx: usize) {
        let rows = self.visible_rows(snap);
        if let Some(row) = rows.get(idx) {
            self.selected_faction = Some(row.id);
            self.overview_mode = false;
        }
    }

    /// Moves selection up or down cleanly (clamping at list ends) and keeps detail pane in sync.
    pub fn step_selection(&mut self, snap: &FactionsSnapshot, down: bool) -> usize {
        let rows = self.visible_rows(snap);
        if rows.is_empty() {
            return 0;
        }
        let cur = self.selected_visible_index(snap);
        let next = if down {
            (cur + 1).min(rows.len() - 1)
        } else {
            cur.saturating_sub(1)
        };
        self.selected_faction = Some(rows[next].id);
        self.overview_mode = false;
        next
    }
}

// ====================================================================================================
// Authentic 2004 KOTOR II Colors & Formatting (Strictly Pure ASCII)
// ====================================================================================================

/// KOTOR II teal/cyan/gold/crimson standing tier color.
pub const fn standing_color(standing: FactionStanding) -> [f32; 3] {
    match standing {
        FactionStanding::Revered | FactionStanding::Ascendant => [0.95, 0.78, 0.28],
        FactionStanding::Trusted | FactionStanding::Active => [0.28, 0.92, 0.84],
        FactionStanding::Favored => gui_colours::NORMAL,
        FactionStanding::Neutral => [0.60, 0.76, 0.72],
        FactionStanding::Wary => gui_colours::ORANGE,
        FactionStanding::Hostile | FactionStanding::Hated => [0.88, 0.22, 0.16],
        FactionStanding::Locked => gui_colours::GREY,
    }
}

/// Formats a signed standing score (`-100..=+100`) cleanly as pure ASCII (`"+35"`, `"-20"`, `"0"`).
pub fn format_signed_score(score: i8) -> String {
    if score > 0 {
        format!("+{score}")
    } else {
        score.to_string()
    }
}

/// Formats one concise left-list row label (pure ASCII).
pub fn format_list_row(row: &FactionPanelRow) -> String {
    if row.locked {
        format!("{}  [LOCKED]", row.short_label)
    } else {
        let s = format_signed_score(row.score);
        format!("{}  {} [{}]", row.short_label, s, row.standing_label)
    }
}

/// Formats the header badge line inside the right-hand standing meter card (pure ASCII).
pub fn format_standing_badge(row: &FactionPanelRow) -> String {
    if row.locked {
        "LOCKED -- Recruit G0-T0".to_string()
    } else {
        format!(
            "Standing: {}  [{}]",
            format_signed_score(row.score),
            row.standing_label
        )
    }
}

/// Formats the scrollable right-hand dossier body for a single faction (pure ASCII).
pub fn format_faction_detail(snap: &FactionsSnapshot, row: &FactionPanelRow) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Theater: {}", row.theater.label()));
    if row.locked {
        lines.push("Status: CLASSIFIED / LOCKED".to_string());
        lines.push(String::new());
        lines.push(
            "Intel: Shadow Network channels remain sealed until G0-T0 joins the Ebon Hawk crew."
                .to_string(),
        );
        lines.push(
            "Actions taken across Telos and Nar Shaddaa are silently tracked for covert leverage."
                .to_string(),
        );
    } else {
        let tier_desc = match row.unlock_tier {
            ContentUnlockTier::ReveredContent => "Tier 3 (Revered -- Maximum Perks Active)",
            ContentUnlockTier::TrustedContent => "Tier 2 (Trusted -- Strategic Assets Active)",
            ContentUnlockTier::FavoredContent => "Tier 1 (Favored -- Field Contacts Open)",
            ContentUnlockTier::None => {
                if row.standing.is_hostile_or_worse() {
                    "Hostile Standing (Sanctions / Retaliation Risk)"
                } else {
                    "Tier 0 (Neutral -- Build Standing for Unlocks)"
                }
            }
        };
        lines.push(format!("Unlock Tier: {tier_desc}"));
        if let Some(next) = row.next_threshold {
            let needed = (i16::from(next) - i16::from(row.score)).max(1);
            lines.push(format!(
                "Next Milestone: +{} ({} pts needed)",
                next, needed
            ));
        } else {
            lines.push("Next Milestone: Peak Standing Achieved".to_string());
        }
        if row.active_resonances > 0 {
            lines.push(format!(
                "Force Sight Resonances Linked: {}",
                row.active_resonances
            ));
        }
        lines.push(String::new());
        lines.push("-- ACTIVE PERKS & REACTIVITY --".to_string());
        for perk in &row.perks {
            lines.push(format!("* {perk}"));
        }
    }

    if !row.docking_note.is_empty() {
        lines.push(String::new());
        lines.push("-- CITADEL DOCKING & ORBITAL ACCESS --".to_string());
        lines.push(row.docking_note.clone());
    }

    if !row.alliance_note.is_empty() {
        lines.push(String::new());
        lines.push("-- ALLIANCE & CAMPAIGN STATUS --".to_string());
        lines.push(row.alliance_note.clone());
    }

    if !snap.reputation_active {
        lines.push(String::new());
        lines.push(
            "Note: Galactic reputation tracking unlocks after delivering the Restoration Droid on Citadel Station."
                .to_string(),
        );
    }

    lines.join("\n")
}

/// Formats the Galaxy-Wide Alliance & Citadel Docking Overview shown when overview mode is toggled.
pub fn format_galaxy_overview(snap: &FactionsSnapshot) -> String {
    let mut lines = Vec::new();
    lines.push("== GALACTIC ALLIANCE & DOCKING OVERVIEW ==".to_string());
    lines.push(format!(
        "Allied Factions: {}   |   Hostile Factions: {}",
        snap.allied_count, snap.hostile_count
    ));
    lines.push(format!(
        "G0-T0 Shadow Network: {}",
        if snap.goto_unlocked {
            "UNLOCKED (Operational)"
        } else {
            "LOCKED (Awaiting Recruitment)"
        }
    ));
    lines.push(format!(
        "Force Sight Resonances: {} Active / {} Sensed",
        snap.active_resonances_count, snap.sensed_resonances_count
    ));
    lines.push(String::new());
    lines.push("-- CITADEL STATION DOCKING & ORBITAL RING --".to_string());
    lines.push(format!("Docking Clearance: {}", snap.docking.summary_badge));
    lines.push(snap.docking.detail_line.clone());
    lines.push(format!(
        "Orbital Prosperity: {}%  |  Discovered Modules: {}/8",
        snap.docking.orbital_prosperity, snap.docking.discovered_modules_count
    ));
    lines.push(format!(
        "TSF HQ Shuttle Hangar: {}",
        if snap.docking.tsf_hangar_unlocked {
            "OPEN"
        } else {
            "LOCKED"
        }
    ));
    if !snap.docking.alternate_ports.is_empty() {
        lines.push(format!(
            "Alternate Outer Ports: {}",
            snap.docking.alternate_ports.join(", ")
        ));
    }
    lines.push(String::new());
    lines.push("-- TELOS SURFACE & PALINDROME READINESS --".to_string());
    lines.push(format!(
        "Surface Disputes Resolved: {}/3  |  Land Court: {}",
        snap.surface_disputes_done, snap.court_ruling_label
    ));
    lines.push(format!(
        "Orbital Fuel Convoys: {}",
        if snap.fuel_secured {
            "SECURED (Vogga Fuel Line Active)"
        } else {
            "UNSECURED (Shortage Risk)"
        }
    ));
    lines.push(format!(
        "Telos Convergence: {} ({}/100)",
        snap.palindrome_tier.label(),
        snap.total_convergence_score
    ));
    lines.push(format!(
        "Citadel Defense: {}/100  |  Fuel: {}/100  |  Shadow Sabotage: {}/100",
        snap.citadel_defense_rating, snap.orbital_fuel_readiness, snap.goto_sabotage_factor
    ));
    lines.join("\n")
}

// ====================================================================================================
// Authentic 2004 KOTOR II Progress Meter Overlay Draws
// ====================================================================================================

/// Computed fill geometry for the bidirectional `-100 .. 0 .. +100` reputation progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterBarGeometry {
    pub track: [i32; 4],
    pub fill: [i32; 4],
    pub center_x: i32,
    pub positive: bool,
}

/// Computes pixel coordinates for the bidirectional standing meter inside `meter_rect`.
pub fn compute_meter_geometry(meter_rect: [i32; 4], score: i8, locked: bool) -> MeterBarGeometry {
    let [mx, my, mw, mh] = meter_rect;
    let center_x = mx + mw / 2;
    if locked || score == 0 || mw <= 4 {
        return MeterBarGeometry {
            track: meter_rect,
            fill: [center_x, my + 2, 0, (mh - 4).max(1)],
            center_x,
            positive: score >= 0,
        };
    }
    let clamped = score.clamp(REP_MIN, REP_MAX) as i32;
    let half_w = (mw - 4) / 2;
    let span = ((clamped.abs() * half_w) / 100).max(2).min(half_w);
    let fill = if clamped > 0 {
        [center_x + 1, my + 2, span, (mh - 4).max(1)]
    } else {
        [center_x - span, my + 2, span, (mh - 4).max(1)]
    };
    MeterBarGeometry {
        track: meter_rect,
        fill,
        center_x,
        positive: clamped >= 0,
    }
}

fn push_rect(out: &mut Vec<Draw>, x: i32, y: i32, w: i32, h: i32, color: [f32; 3], alpha: f32) {
    if w <= 0 || h <= 0 {
        return;
    }
    out.push(Draw::Viewport { x, y, w, h, color, alpha });
    out.push(Draw::CloseViewport);
}

/// Emits crisp 2004 KOTOR II teal/cyan/gold overlay draws for the Factions screen header card:
/// flag emblem (`pr_rep_flag_pos` / `pr_rep_flag_neg`) + recessed bidirectional standing bar +
/// milestone ticks at `-60`, `-25`, `0`, `+15`, `+30`, `+50`.
pub fn build_meter_overlay_draws(
    panel_origin: (i32, i32),
    header_ext: [i32; 4],
    row: Option<&FactionPanelRow>,
) -> Vec<Draw> {
    let mut out = Vec::new();
    let Some(row) = row else { return out };

    let hx = panel_origin.0 + header_ext[0];
    let hy = panel_origin.1 + header_ext[1];
    let hw = header_ext[2];
    let hh = header_ext[3];
    if hw < 40 || hh < 36 {
        return out;
    }

    let tier_color = standing_color(row.standing);

    // 1. Subtle recessed dark panel backdrop & crisp 1px KOTOR II teal/gold top/bottom trim.
    push_rect(&mut out, hx + 2, hy + 2, hw - 4, hh - 4, [0.02, 0.08, 0.09], 0.86);
    push_rect(&mut out, hx + 2, hy + 2, hw - 4, 2, tier_color, 0.85);
    push_rect(&mut out, hx + 2, hy + hh - 4, hw - 4, 1, gui_colours::NORMAL, 0.60);

    // 2. Crisp Flag Icon emblem on the left of the header card.
    let icon_side = (hh - 26).clamp(24, 42);
    let icon_x = hx + 8;
    let icon_y = hy + 7;
    let flag_tex = if !row.locked && row.score < 0 {
        FLAG_ICON_NEG
    } else {
        FLAG_ICON_POS
    };
    let icon_tint = if row.locked {
        gui_colours::GREY
    } else if row.score < 0 {
        [1.0, 0.88, 0.88]
    } else {
        tier_color
    };
    out.push(Draw::Image {
        name: flag_tex.as_bytes().to_vec(),
        x: icon_x,
        y: icon_y,
        w: icon_side,
        h: icon_side,
        flip: 0,
        angle: 0.0,
        color: icon_tint,
        alpha: 1.0,
    });

    // 3. Bidirectional `-100 .. 0 .. +100` visual progress bar along the bottom strip of the header card.
    let bar_h = (hh / 5).clamp(11, 16);
    let bar_x = hx + 10;
    let bar_y = hy + hh - bar_h - 8;
    let bar_w = (hw - 20).max(24);
    let geom = compute_meter_geometry([bar_x, bar_y, bar_w, bar_h], row.score, row.locked);

    // Outer frame & recessed dark track.
    push_rect(&mut out, bar_x - 1, bar_y - 1, bar_w + 2, bar_h + 2, gui_colours::NORMAL, 0.78);
    push_rect(&mut out, bar_x, bar_y, bar_w, bar_h, [0.01, 0.04, 0.05], 0.96);

    // Fill segment expanding from center 0 right (positive) or left (negative).
    if geom.fill[2] > 0 {
        push_rect(
            &mut out,
            geom.fill[0],
            geom.fill[1],
            geom.fill[2],
            geom.fill[3],
            tier_color,
            0.94,
        );
        // Subtle 2004 top specular sheen stripe along upper third of filled bar.
        push_rect(
            &mut out,
            geom.fill[0],
            geom.fill[1],
            geom.fill[2],
            (geom.fill[3] / 3).max(2),
            [0.95, 1.0, 0.96],
            0.28,
        );
    }

    // Milestone tick marks (-60, -25, +15, +30, +50) and bright center 0 neutral axis.
    for tick_score in [-60i32, -25, 15, 30, 50] {
        let tx = bar_x + ((tick_score + 100) * bar_w) / 200;
        push_rect(&mut out, tx, bar_y + 1, 1, bar_h - 2, [0.55, 0.85, 0.80], 0.55);
    }
    push_rect(&mut out, geom.center_x, bar_y - 1, 2, bar_h + 2, gui_colours::HIGHLIGHT, 0.92);

    out
}

// ====================================================================================================
// KOTOR II Simulation Adapter (`tsl_sim::faction_bridge` + `citadel_orbital` + `faction_reputation`)
// ====================================================================================================

fn bridge_to_rep_id(id: FactionId) -> faction_reputation::FactionId {
    faction_reputation::FactionId::from_index(id.index())
        .unwrap_or(faction_reputation::FactionId::Tsf)
}

fn build_docking_status(runner: &Runner, tsf: i8, czerka: i8, exch: i8, ithor: i8) -> CitadelDockingStatus {
    let orbital = citadel_orbital::read_orbital_state(runner);
    let tsf_embargo_active = tsf <= TIER_HOSTILE_MAX;
    let discovered_modules_count = orbital.discovered_mask.count_ones() as u8;

    let mut alternate_ports = Vec::new();
    if czerka >= 10 || (orbital.discovered_mask & CitadelModuleId::CzerkaVault063.bit()) != 0 {
        alternate_ports.push("Module 063 (Czerka Cargo Vault)");
    }
    if exch >= 10 || (orbital.discovered_mask & CitadelModuleId::UndercitySalvage099.bit()) != 0 {
        alternate_ports.push("Module 099 (Exchange Salvage Slip)");
    }
    if ithor >= 10 || (orbital.discovered_mask & CitadelModuleId::IthorianRelay118.bit()) != 0 {
        alternate_ports.push("Module 118 (Ithorian Relay Pod)");
    }

    let (summary_badge, detail_line) = if tsf_embargo_active {
        let port_hint = if alternate_ports.is_empty() {
            "No alternate outer docking bays unlocked yet -- build Czerka, Exchange, or Ithorian standing."
        } else {
            "Core Module 126 bay sealed by TSF; use alternate outer port clearance."
        };
        ("EMBARGOED (TSF Hostile)".to_string(), port_hint.to_string())
    } else if orbital.tsf_hangar_unlocked {
        (
            "PRIORITY CLEAR (TSF Hangar Open)".to_string(),
            "Core Docking Module 126, Entertainment 081 TSF Shuttle Hangar, and Residential 082 open."
                .to_string(),
        )
    } else {
        (
            "CLEAR (Standard Transit)".to_string(),
            "Public rapid transit and Citadel Docking Module 126 operate normally.".to_string(),
        )
    };

    CitadelDockingStatus {
        tsf_embargo_active,
        tsf_hangar_unlocked: orbital.tsf_hangar_unlocked,
        orbital_prosperity: orbital.prosperity,
        discovered_modules_count,
        alternate_ports,
        summary_badge,
        detail_line,
    }
}

fn court_ruling_text(ruling: u8) -> &'static str {
    match ruling {
        COURT_RULING_ITHORIANS => "Ruled for Ithorians",
        COURT_RULING_CZERKA => "Ruled for Czerka",
        COURT_RULING_THIRD_WAY_COMPROMISE => "Third-Way Republic Compromise",
        _ => "Pending",
    }
}

fn dispute_short(code: u8) -> &'static str {
    match code {
        DISPUTE_ITHORIAN => "Ithorians",
        DISPUTE_CZERKA => "Czerka",
        DISPUTE_BALANCED_COMPROMISE => "Republic Split",
        _ => "Pending",
    }
}

fn build_faction_perks(
    faction: FactionId,
    score: i8,
    standing: FactionStanding,
    goto_unlocked: bool,
    mid_a: u8,
    mid_b: u8,
    fuel_secured: bool,
    tsf_hangar_open: bool,
) -> Vec<String> {
    let mut perks = Vec::new();
    match faction {
        FactionId::Tsf => {
            if score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("TSF Heavy Security Battalions pledged for Citadel defense.".to_string());
                perks.push("Lt. Grenn's encrypted arms-smuggling dossier unlocked.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("TSF Patrol Reserve backing & smooth Citadel customs clearance.".to_string());
            }
            if tsf_hangar_open {
                perks.push("TSF HQ Shuttle Hangar & orbital patrol requisitions open.".to_string());
            }
            if standing.is_hostile_or_worse() {
                perks.push("PENALTY: TSF Core Docking Embargo active at Module 126!".to_string());
            }
        }
        FactionId::Exchange => {
            if (mid_a & MID_A_EXCH_CONTRACT_HI) != 0 || score >= UNLOCK_TIER_REVERED_CONTENT {
                perks.push("Revered Syndicate Dock-Asset compact & privateer ordnance.".to_string());
            } else if (mid_a & MID_A_EXCH_SUMMIT_DONE) != 0 || score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Nar Shaddaa Exchange Power-Vacuum Summit & smuggling handler open.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Black-market munitions cache & Module 099 slip access.".to_string());
            }
            if standing.is_hostile_or_worse() {
                let beaten = if (mid_a & MID_A_EXCH_REVENGE_BEAT) != 0 {
                    " (Citadel Revenge Squad defeated)"
                } else {
                    " (Syndicate bounty hunters active on Nar Shaddaa!)"
                };
                perks.push(format!("PENALTY: Exchange blood feud{beaten}."));
            }
        }
        FactionId::Ithorians => {
            if score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Ithorian Surface Shield Pylons boost Citadel orbital shields.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Ithorian med-bay restoration support & Module 118 relay access.".to_string());
            }
            if standing.is_hostile_or_worse() {
                perks.push("PENALTY: Restoration engineers withdraw planetary shield support.".to_string());
            }
        }
        FactionId::Czerka => {
            if score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Czerka automated turret grid & mercenary dock security online.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Corporate salvage discounts & Module 063 Bonded Cargo Vault access.".to_string());
            }
            if standing.is_hostile_or_worse() {
                perks.push("PENALTY: Czerka executives strip auxiliary dock cranes and relays.".to_string());
            }
        }
        FactionId::Republic => {
            if (mid_b & MID_B_DAN_REPUB_APEX) != 0 || score >= UNLOCK_TIER_REVERED_CONTENT {
                perks.push("Admiral Onasi's Hammerhead Vanguard cipher synchronized for Telos.".to_string());
            } else if (mid_b & MID_B_DAN_KHOONDA_LOG) != 0 || score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Khoonda Defense Logistics & Outer Rim fleet supply relay active.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Republic defense frigate escort & Senate arbitration credit.".to_string());
            }
        }
        FactionId::OnderonRoyalists => {
            if (mid_b & MID_B_OND_ROY_BACKED) != 0 || score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Queen Talia's Iziz Cruiser Wing pledged to reinforce Telos.".to_string());
            } else if (mid_b & MID_B_OND_CHARTER_ACK) != 0 || score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Iziz Ecological Charter continuity & Royalist quartermaster access.".to_string());
            }
        }
        FactionId::OnderonSeparatists => {
            if (mid_b & MID_B_OND_SEP_BACKED) != 0 || score >= UNLOCK_TIER_TRUSTED_CONTENT {
                perks.push("Vaklu blockade-runner salvage compact & insurgent contacts open.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Separatist arms dealers open in Iziz Merchant Quarter.".to_string());
            }
        }
        FactionId::Mandalorians => {
            if (mid_b & MID_B_MANDO_BESKAR) != 0 || score >= UNLOCK_TIER_REVERED_CONTENT {
                perks.push("Clan Ordo Revered Honor-Guard armory & Basilisk fire support.".to_string());
            } else if (mid_b & MID_B_MANDO_MUSTER) != 0 || score >= 20 {
                perks.push("Clan Ordo Ravager Boarding Wing & veteran breacher squads.".to_string());
            } else if score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Dxun camp respect & Mandalorian war-supply bartering.".to_string());
            }
        }
        FactionId::NarShaddaaRefugees => {
            if (mid_a & MID_A_REF_EVAC_CORRIDOR) != 0 || score >= UNLOCK_TIER_REVERED_CONTENT {
                perks.push("Citadel evacuation corridors & relocated militia volunteers active.".to_string());
            } else if (mid_a & MID_A_REF_BROKER_DONE) != 0 || score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Underground Refugee intel broker Sera-Lin network open.".to_string());
            }
        }
        FactionId::Serroco => {
            if (mid_a & MID_A_SER_SURPLUS_ARMS) != 0 || score >= UNLOCK_TIER_REVERED_CONTENT {
                perks.push("Mandalorian-Wars heavy surplus arms cache unlocked.".to_string());
            } else if (mid_a & MID_A_SER_MUSTER_DONE) != 0 || score >= UNLOCK_TIER_FAVORED_CONTENT {
                perks.push("Serocco Veteran Muster & Quartermaster Brenn Tor supplies open.".to_string());
            }
        }
        FactionId::Hutts => {
            if (mid_a & MID_A_HUTT_FUEL_PACT) != 0 || fuel_secured {
                perks.push("Vogga's Reserve Fuel Convoys stabilize Citadel Station reactors.".to_string());
            }
            if score >= 20 {
                perks.push("Armed Cartel Blockade-Breaker haulers screen Telos lanes.".to_string());
            } else if standing.is_hostile_or_worse() {
                perks.push("PENALTY: Hutt Cartel fuel price-gouging & supply embargo.".to_string());
            }
        }
        FactionId::GotoShadowNetwork => {
            if goto_unlocked {
                if score >= GOTO_ASCENDANT_MIN {
                    perks.push("ASCENDANT: Shadow Hand transponder sabotage ready against Ravager.".to_string());
                    perks.push("Covert galactic stabilization dividends at maximum yield.".to_string());
                } else {
                    perks.push("ACTIVE: Covert transit laundering & galactic economy relays online.".to_string());
                }
            }
        }
    }

    if perks.is_empty() && !faction.is_shadow_network() {
        perks.push(
            "No active perks yet -- complete faction contracts or reach +15 Favored to unlock."
                .to_string(),
        );
    }
    perks
}

/// Captures a live 12-faction UI snapshot directly from `tsl_sim::script::Runner`.
pub fn snapshot_from_runner(runner: &Runner) -> FactionsSnapshot {
    let reputation_active = faction_bridge::is_reputation_active(runner);
    let goto_unlocked = faction_bridge::is_goto_unlocked(runner);

    let rep_snap = faction_reputation::snapshot_from_runner(runner);
    let resonances = faction_reputation::evaluate_resonances(&rep_snap);
    let convergence = faction_reputation::evaluate_ravager_convergence(&rep_snap, &resonances);

    let tsf = faction_bridge::get_rep(runner, FactionId::Tsf);
    let czerka = faction_bridge::get_rep(runner, FactionId::Czerka);
    let exch = faction_bridge::get_rep(runner, FactionId::Exchange);
    let ithor = faction_bridge::get_rep(runner, FactionId::Ithorians);

    let docking = build_docking_status(runner, tsf, czerka, exch, ithor);

    let mid_a = faction_bridge::read_raw_u8(runner, GLOBAL_MID_FAC_A);
    let mid_b = faction_bridge::read_raw_u8(runner, GLOBAL_MID_FAC_B);
    let q1 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q1);
    let q2 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q2);
    let q3 = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_DISPUTE_Q3);
    let court = faction_bridge::read_raw_u8(runner, GLOBAL_TEL_COURT_RULING);
    let surface_disputes_done = u8::from(q1 != DISPUTE_UNRESOLVED)
        + u8::from(q2 != DISPUTE_UNRESOLVED)
        + u8::from(q3 != DISPUTE_UNRESOLVED);
    let fuel_secured = rep_snap.fuel_secured
        || faction_bridge::read_global_any(runner, "200TEL_Fuel") >= 4
        || (mid_a & MID_A_HUTT_FUEL_PACT) != 0;

    let mut rows = Vec::with_capacity(FactionId::COUNT);
    let mut allied_count = 0usize;
    let mut hostile_count = 0usize;

    for id in FactionId::ALL {
        let locked = id.is_shadow_network() && !goto_unlocked;
        let score = if locked { 0 } else { faction_bridge::get_rep(runner, id) };
        let standing = FactionStanding::from_score(id, score, goto_unlocked);
        let unlock_tier = if locked {
            ContentUnlockTier::None
        } else {
            ContentUnlockTier::from_score(score)
        };
        if !locked && standing.is_positive() {
            allied_count += 1;
        }
        if !locked && standing.is_hostile_or_worse() {
            hostile_count += 1;
        }
        let rep_id = bridge_to_rep_id(id);
        let theater = rep_id.home_theater();
        let active_resonances = resonances
            .iter()
            .filter(|r| r.status == ResonanceStatus::Active && r.def.involves_faction(rep_id))
            .count();
        let next_threshold = if locked {
            None
        } else if id.is_shadow_network() {
            (score < GOTO_ASCENDANT_MIN).then_some(GOTO_ASCENDANT_MIN)
        } else if score < UNLOCK_TIER_FAVORED_CONTENT {
            Some(UNLOCK_TIER_FAVORED_CONTENT)
        } else if score < UNLOCK_TIER_TRUSTED_CONTENT {
            Some(UNLOCK_TIER_TRUSTED_CONTENT)
        } else if score < UNLOCK_TIER_REVERED_CONTENT {
            Some(UNLOCK_TIER_REVERED_CONTENT)
        } else {
            None
        };

        let perks = build_faction_perks(
            id,
            score,
            standing,
            goto_unlocked,
            mid_a,
            mid_b,
            fuel_secured,
            docking.tsf_hangar_unlocked,
        );

        let docking_note = match id {
            FactionId::Tsf => format!(
                "Citadel Core Docking: {}. {}",
                docking.summary_badge, docking.detail_line
            ),
            FactionId::Ithorians => {
                let port = if score >= 10 { "OPEN" } else { "Requires +10 Favored" };
                format!(
                    "Alternate Port Module 118 (Ithorian Relay): {port}. Surface Disputes: Q1={}, Q2={}, Q3={}.",
                    dispute_short(q1),
                    dispute_short(q2),
                    dispute_short(q3)
                )
            }
            FactionId::Czerka => {
                let port = if score >= 10 { "OPEN" } else { "Requires +10 Favored" };
                format!(
                    "Alternate Port Module 063 (Czerka Cargo Vault): {port}. Land Court: {}.",
                    court_ruling_text(court)
                )
            }
            FactionId::Exchange => {
                let port = if score >= 10 { "OPEN" } else { "Requires +10 Favored" };
                format!("Alternate Port Module 099 (Undercity Salvage Slip): {port}.")
            }
            _ => String::new(),
        };

        let alliance_note = match id {
            FactionId::Ithorians | FactionId::Czerka if court != COURT_PENDING => {
                format!("Telos Land Court Verdict: {}.", court_ruling_text(court))
            }
            FactionId::GotoShadowNetwork if goto_unlocked => format!(
                "Ravager Covert Sabotage Rating: {}/100 ({}).",
                convergence.goto_sabotage_factor,
                convergence.palindrome_tier.label()
            ),
            _ if !locked => format!(
                "Telos Palindrome Readiness: {} ({}/100).",
                convergence.palindrome_tier.label(),
                convergence.total_convergence_score
            ),
            _ => String::new(),
        };

        rows.push(FactionPanelRow {
            id,
            display_name: id.display_name(),
            short_label: id.short_label(),
            theater,
            score,
            standing,
            standing_label: standing.label(),
            unlock_tier,
            locked,
            next_threshold,
            active_resonances,
            accent_rgb: rep_id.accent_rgb(),
            perks,
            alliance_note,
            docking_note,
        });
    }

    let active_resonances_count = resonances
        .iter()
        .filter(|r| r.status == ResonanceStatus::Active)
        .count();
    let sensed_resonances_count = resonances
        .iter()
        .filter(|r| r.status == ResonanceStatus::Sensed)
        .count();

    FactionsSnapshot {
        reputation_active,
        goto_unlocked,
        force_sight_unlocked: rep_snap.force_sight_unlocked,
        rows,
        docking,
        court_ruling_label: court_ruling_text(court),
        surface_disputes_done,
        fuel_secured,
        active_resonances_count,
        sensed_resonances_count,
        allied_count,
        hostile_count,
        palindrome_tier: convergence.palindrome_tier,
        citadel_defense_rating: convergence.citadel_defense_rating,
        orbital_fuel_readiness: convergence.orbital_fuel_readiness,
        goto_sabotage_factor: convergence.goto_sabotage_factor,
        total_convergence_score: convergence.total_convergence_score,
    }
}

// ====================================================================================================
// Focused Unit Tests (Core Layout, 9-Tab Cycling, All 12 Factions, G0-T0 Lock, Docking & Pure ASCII)
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bar_layout_shifts_tabs_cleanly_without_overlap_at_every_resolution() {
        for (scale_num, scale_den) in [(1, 1), (8, 5), (12, 5)] {
            let s = |v: i32| (v * scale_num) / scale_den;
            let sectitle = [s(76), s(56), s(277), s(28)];
            let btn_equ = [s(356), s(56), s(44), s(44)];
            let btn_inv = [s(403), s(56), s(44), s(44)];
            let btn_map = [s(638), s(56), s(44), s(44)];
            let lblh_map = [s(642), s(60), s(36), s(36)];
            let btn_opt = [s(685), s(56), s(44), s(44)];

            let layout = compute_top_bar_layout(sectitle, btn_equ, btn_inv, btn_map, lblh_map);
            let shifted_equ_left = btn_equ[0] + layout.shift_x;
            let shifted_map_right = btn_map[0] + layout.shift_x + btn_map[2];
            let sec_right = layout.sectitle_ext[0] + layout.sectitle_ext[2];

            assert!(
                sec_right < shifted_equ_left,
                "LBL_SECTITLE right ({sec_right}) must stay clear of shifted BTN_EQU ({shifted_equ_left})"
            );
            assert!(
                shifted_map_right < layout.btn_fac_ext[0],
                "shifted BTN_MAP right ({shifted_map_right}) must not overlap BTN_FAC ({})",
                layout.btn_fac_ext[0]
            );
            assert!(
                layout.btn_fac_ext[0] + layout.btn_fac_ext[2] < btn_opt[0],
                "BTN_FAC right must stay clear of BTN_OPT left ({})",
                btn_opt[0]
            );
            assert_eq!(layout.btn_fac_ext, btn_map);
            assert_eq!(layout.lblh_fac_ext, lblh_map);

            let title = clamp_title_extent(layout.sectitle_ext, [s(90), s(57), s(252), s(24)]);
            assert!(title[0] >= layout.sectitle_ext[0]);
            assert!(title[0] + title[2] <= layout.sectitle_ext[0] + layout.sectitle_ext[2]);
        }
    }

    #[test]
    fn nine_tab_lb_rb_cycle_order_places_factions_between_map_and_options() {
        let mut forward_walk = Vec::new();
        let mut cur = 0usize; // Equip
        for _ in 0..9 {
            forward_walk.push(cur);
            cur = step_pause_screen(cur, true);
        }
        assert_eq!(forward_walk, [0, 1, 2, 3, 4, 5, 6, 8, 7]);
        assert_eq!(cur, 0, "wraps from Options back to Equip");

        // Backward (LB / Q): Equip -> Options -> Factions -> Map
        assert_eq!(step_pause_screen(0, false), 7);
        assert_eq!(step_pause_screen(7, false), 8);
        assert_eq!(step_pause_screen(8, false), 6);
    }

    fn bare_runner() -> Runner {
        Runner::new(
            tsl_sim::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions::parse("").expect("empty nwscript defs"),
        )
    }

    #[test]
    fn snapshot_tracks_all_12_factions_keeps_goto_locked_until_recruited_and_reports_embargo() {
        let mut runner = bare_runner();
        faction_bridge::ensure_globals(&mut runner);
        faction_bridge::write_raw_u8(&mut runner, faction_bridge::GLOBAL_REP_UNLOCKED, 1);
        faction_bridge::set_rep(&mut runner, FactionId::Tsf, -35);
        faction_bridge::set_rep(&mut runner, FactionId::Ithorians, 55);
        faction_bridge::set_rep(&mut runner, FactionId::Czerka, -65);
        faction_bridge::set_rep(&mut runner, FactionId::Exchange, 18);
        faction_bridge::set_rep(&mut runner, FactionId::GotoShadowNetwork, 42);
        faction_bridge::write_raw_u8(&mut runner, GLOBAL_TEL_COURT_RULING, COURT_RULING_ITHORIANS);

        let locked_snap = snapshot_from_runner(&runner);
        assert_eq!(locked_snap.rows.len(), 12);
        assert!(!locked_snap.goto_unlocked);
        let goto_locked = locked_snap
            .rows
            .iter()
            .find(|r| r.id == FactionId::GotoShadowNetwork)
            .expect("G0-T0 row");
        assert!(goto_locked.locked);
        assert_eq!(goto_locked.standing, FactionStanding::Locked);
        assert_eq!(goto_locked.score, 0, "locked G0-T0 must not leak raw score");
        assert!(format_list_row(goto_locked).contains("[LOCKED]"));

        // TSF <= -25 triggers Citadel docking embargo + shows alternate ports for Ithorians & Exchange.
        assert!(locked_snap.docking.tsf_embargo_active);
        assert!(locked_snap.docking.summary_badge.contains("EMBARGOED"));
        assert!(locked_snap.docking.alternate_ports.iter().any(|p| p.contains("118")));
        assert!(locked_snap.docking.alternate_ports.iter().any(|p| p.contains("099")));

        // Verify standing tiers: Ithorians +55 -> Revered, Czerka -65 -> Hated, TSF -35 -> Hostile.
        let ith = locked_snap.rows.iter().find(|r| r.id == FactionId::Ithorians).unwrap();
        let czk = locked_snap.rows.iter().find(|r| r.id == FactionId::Czerka).unwrap();
        let tsf = locked_snap.rows.iter().find(|r| r.id == FactionId::Tsf).unwrap();
        assert_eq!(ith.standing, FactionStanding::Revered);
        assert_eq!(czk.standing, FactionStanding::Hated);
        assert_eq!(tsf.standing, FactionStanding::Hostile);

        // Unlock G0-T0 -> standing switches cleanly to Ascendant (+42).
        faction_bridge::write_raw_u8(&mut runner, faction_bridge::GLOBAL_GOTO_UNLOCKED, 1);
        let unlocked_snap = snapshot_from_runner(&runner);
        assert!(unlocked_snap.goto_unlocked);
        let goto_open = unlocked_snap
            .rows
            .iter()
            .find(|r| r.id == FactionId::GotoShadowNetwork)
            .unwrap();
        assert!(!goto_open.locked);
        assert_eq!(goto_open.score, 42);
        assert_eq!(goto_open.standing, FactionStanding::Ascendant);

        // Verify every player-visible string is strictly pure 7-bit ASCII.
        for row in &unlocked_snap.rows {
            let line = format_list_row(row);
            let badge = format_standing_badge(row);
            let detail = format_faction_detail(&unlocked_snap, row);
            assert!(line.is_ascii(), "non-ASCII in list row: {line}");
            assert!(badge.is_ascii(), "non-ASCII in badge: {badge}");
            assert!(detail.is_ascii(), "non-ASCII in detail: {detail}");
        }
        let overview = format_galaxy_overview(&unlocked_snap);
        assert!(overview.is_ascii(), "non-ASCII in galaxy overview: {overview}");
    }

    #[test]
    fn filter_sort_and_meter_draws_behave_cleanly() {
        let mut runner = bare_runner();
        faction_bridge::ensure_globals(&mut runner);
        faction_bridge::set_rep(&mut runner, FactionId::Tsf, 30);
        faction_bridge::set_rep(&mut runner, FactionId::Mandalorians, 50);
        faction_bridge::set_rep(&mut runner, FactionId::Exchange, -40);
        let snap = snapshot_from_runner(&runner);

        let mut ui = FactionUiState::default();
        assert_eq!(ui.visible_rows(&snap).len(), 12);

        ui.filter = FactionFilter::Telos;
        assert_eq!(ui.visible_rows(&snap).len(), 3);
        ui.filter = FactionFilter::All;
        ui.sort = FactionSort::ByStandingDesc;
        let sorted = ui.visible_rows(&snap);
        assert_eq!(sorted[0].id, FactionId::Mandalorians);
        assert_eq!(sorted[1].id, FactionId::Tsf);

        let neg_geom = compute_meter_geometry([100, 200, 200, 14], -40, false);
        assert!(!neg_geom.positive && neg_geom.fill[0] < neg_geom.center_x && neg_geom.fill[2] > 0);
        let pos_geom = compute_meter_geometry([100, 200, 200, 14], 50, false);
        assert!(pos_geom.positive && pos_geom.fill[0] >= pos_geom.center_x && pos_geom.fill[2] > 0);

        let draws = build_meter_overlay_draws((240, 60), [410, 134, 313, 80], Some(sorted[0]));
        assert!(
            draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == FLAG_ICON_POS.as_bytes())),
            "positive faction header draws pr_rep_flag_pos"
        );
        let exch_row = snap.rows.iter().find(|r| r.id == FactionId::Exchange).unwrap();
        let neg_draws = build_meter_overlay_draws((240, 60), [410, 134, 313, 80], Some(exch_row));
        assert!(
            neg_draws.iter().any(|d| matches!(d, Draw::Image { name, .. } if name == FLAG_ICON_NEG.as_bytes())),
            "negative faction header draws pr_rep_flag_neg"
        );
    }
}
