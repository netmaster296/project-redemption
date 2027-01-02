//! Baldur's Gate 3-Style Combat Ledger (`gui_combat_ledger.rs`).
//!
//! Designed along a **generic game-engine core vs. KOTOR II adapter** boundary:
//! - **Core types & thread-safe ring buffer** ([`CombatLedgerEntry`], [`ModifierBreakdown`],
//!   [`ModifierCategory`], [`ModifierTarget`], [`AttackOutcome`], [`LedgerFilter`],
//!   [`LedgerUiState`], [`record_combat_entry`], [`recent_entries`]) store and inspect combat
//!   attacks, d20 rolls, target defense, hit/miss/crit outcomes, damage totals, and interactive
//!   hoverable/selectable modifier chips that trace every modifier directly to its exact source.
//! - **KOTOR II adapter** ([`sync_entries_for_character`], [`record_from_vanilla_combat_line`],
//!   [`black_square_icon_rect`], [`build_ledger_icon_overlay_draws`],
//!   [`build_ledger_chip_accent_draws`]) hydrates vanilla `party.table.combat_log` entries,
//!   combines them with live combat hits pushed via [`record_combat_entry`], and synthesizes a
//!   truthful live `[PREVIEW]` breakdown directly from the inspected party member's real stats,
//!   equipped weapon, active lightsaber/unarmed form, INT Critical Threat scaling, Flank bonus,
//!   and Mikal's Tactical Precognition (`0x10f`).
//!
//! Strictly 7-bit pure ASCII player-visible text (`--`, `'`, `"`). Zero retail files modified.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use tsl_gui::mem::Draw;
use tsl_rules::combat::{
    FEAT_CANTINA_BRAWLER, FEAT_TACTICAL_INSIGHT, cantina_brawler_extra_str_damage,
    int_critical_threat_bonus, tactical_insight_attack_bonus,
};
use tsl_sim::area::Thing;
use tsl_sim::script::Runner;
use tsl_world::rules_view::{RulesServer, RulesView};
use tsl_world::{Creature, ObjectId};

use crate::gui_colours;

// ====================================================================================================
// Public Constants & Core Data Types (Engine-Agnostic BG3 Combat Ledger Core)
// ====================================================================================================

/// Maximum combat entries retained in the thread-safe ring buffer (newest kept).
pub const DEFAULT_LEDGER_CAPACITY: usize = 128;

/// Maximum interactive modifier chip buttons displayed simultaneously per attack entry (`2 x 4`).
pub const MAX_VISIBLE_MOD_CHIPS: usize = 8;

/// Button tag for the clickable Combat Ledger icon placed inside the Character Screen black square.
pub const TAG_BTN_COMBAT_LEDGER: &str = "BTN_COMBAT_LEDGER";

/// Source category for a combat modifier chip (controls badge label and KOTOR II color accent).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModifierCategory {
    Attribute,
    BaseAttack,
    Form,
    Feat,
    Weapon,
    Flank,
    Crit,
    Tactical,
    Buff,
    Debuff,
    Defense,
    Force,
    Item,
    Other,
}

impl ModifierCategory {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Attribute => "Attribute",
            Self::BaseAttack => "Class BAB",
            Self::Form => "Form",
            Self::Feat => "Feat",
            Self::Weapon => "Weapon",
            Self::Flank => "Flank",
            Self::Crit => "Crit",
            Self::Tactical => "Tactical",
            Self::Buff => "Buff",
            Self::Debuff => "Debuff",
            Self::Defense => "Defense",
            Self::Force => "Force",
            Self::Item => "Item",
            Self::Other => "Modifier",
        }
    }

    pub const fn accent_rgb(self) -> [f32; 3] {
        match self {
            Self::Attribute => [0.24, 0.86, 0.80],
            Self::BaseAttack => gui_colours::NORMAL,
            Self::Form => [0.95, 0.78, 0.26],
            Self::Feat => [0.46, 0.84, 1.00],
            Self::Weapon => [0.76, 0.80, 0.84],
            Self::Flank => gui_colours::ORANGE,
            Self::Crit => [1.00, 0.74, 0.22],
            Self::Tactical => [0.42, 0.94, 0.96],
            Self::Buff => [0.34, 0.88, 0.50],
            Self::Debuff => [0.88, 0.22, 0.16],
            Self::Defense => [0.38, 0.72, 0.96],
            Self::Force => [0.78, 0.46, 1.00],
            Self::Item => [0.82, 0.68, 0.34],
            Self::Other => gui_colours::HIGHLIGHT,
        }
    }
}

/// Which combat statistic a modifier chip applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModifierTarget {
    AttackRoll,
    Damage,
    CritThreat,
    CritMultiplier,
    TargetDefense,
    Save,
}

impl ModifierTarget {
    pub const fn label(self) -> &'static str {
        match self {
            Self::AttackRoll => "Attack Roll (AB)",
            Self::Damage => "Damage Roll",
            Self::CritThreat => "Critical Threat Range",
            Self::CritMultiplier => "Critical Damage Multiplier",
            Self::TargetDefense => "Target Defense (AC)",
            Self::Save => "Saving Throw",
        }
    }
}

/// One interactive hoverable/selectable BG3-style modifier chip with full source trace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModifierBreakdown {
    /// Short chip header, e.g. `"STR +3"`, `"Form V Shien"`, `"INT +2"`, `"Flank"`.
    pub label: String,
    /// Concise value or effect tag, e.g. `"Attribute"`, `"3.0x Crit"`, `"+2 AB / +20% Dmg"`.
    pub value_text: String,
    /// Full source title shown in the inspector, e.g. `"Strength Attribute (16)"`.
    pub source_title: String,
    /// Exact rules explanation tracing how this modifier was derived.
    pub source_detail: String,
    pub category: ModifierCategory,
    pub applies_to: ModifierTarget,
    pub signed_delta: i32,
}

impl ModifierBreakdown {
    pub fn new(
        label: impl Into<String>,
        value_text: impl Into<String>,
        source_title: impl Into<String>,
        source_detail: impl Into<String>,
        category: ModifierCategory,
        applies_to: ModifierTarget,
        signed_delta: i32,
    ) -> Self {
        Self {
            label: label.into(),
            value_text: value_text.into(),
            source_title: source_title.into(),
            source_detail: source_detail.into(),
            category,
            applies_to,
            signed_delta,
        }
    }

    /// Compact pure-ASCII chip button text (e.g. `"STR +3 (Attribute)"`).
    pub fn chip_caption(&self) -> String {
        if self.value_text.is_empty() {
            self.label.clone()
        } else {
            format!("{} ({})", self.label, self.value_text)
        }
    }

    /// Full BG3-style hover/select source trace formatted for the inspector panel (pure ASCII).
    pub fn format_source_trace(&self) -> String {
        let delta_line = if self.signed_delta != 0 {
            let sign = if self.signed_delta > 0 { "+" } else { "" };
            format!(" | Numeric Delta: {sign}{}", self.signed_delta)
        } else {
            String::new()
        };
        format!(
            "[{}] {}\nSource: {}\nApplies To: {}{}\nDetail: {}",
            self.category.badge().to_ascii_uppercase(),
            self.chip_caption(),
            self.source_title,
            self.applies_to.label(),
            delta_line,
            self.source_detail,
        )
    }
}

/// Resolution outcome of one attack entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackOutcome {
    Hit,
    Miss,
    CriticalHit,
    CriticalThreatMissed,
    AutomaticHit,
    AutomaticMiss,
    Deflected,
    BuildPreview,
}

impl AttackOutcome {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Hit => "HIT",
            Self::Miss => "MISS",
            Self::CriticalHit => "CRIT",
            Self::CriticalThreatMissed => "HIT*",
            Self::AutomaticHit => "NAT 20",
            Self::AutomaticMiss => "NAT 1",
            Self::Deflected => "DEFL",
            Self::BuildPreview => "PREVIEW",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hit => "HIT",
            Self::Miss => "MISS",
            Self::CriticalHit => "CRITICAL HIT",
            Self::CriticalThreatMissed => "HIT (CRIT UNCONFIRMED)",
            Self::AutomaticHit => "AUTOMATIC HIT (NAT 20)",
            Self::AutomaticMiss => "AUTOMATIC MISS (NAT 1)",
            Self::Deflected => "DEFLECTED",
            Self::BuildPreview => "ACTIVE BUILD BREAKDOWN",
        }
    }

    pub const fn color_rgb(self) -> [f32; 3] {
        match self {
            Self::CriticalHit | Self::AutomaticHit => [0.98, 0.78, 0.24],
            Self::Hit | Self::CriticalThreatMissed => [0.26, 0.90, 0.76],
            Self::Miss | Self::AutomaticMiss | Self::Deflected => [0.88, 0.22, 0.16],
            Self::BuildPreview => [0.44, 0.84, 1.00],
        }
    }

    pub const fn is_hit(self) -> bool {
        matches!(
            self,
            Self::Hit | Self::CriticalHit | Self::CriticalThreatMissed | Self::AutomaticHit
        )
    }

    pub const fn is_crit(self) -> bool {
        matches!(self, Self::CriticalHit)
    }

    pub const fn is_miss(self) -> bool {
        matches!(self, Self::Miss | Self::AutomaticMiss | Self::Deflected)
    }
}

/// One complete combat attack record stored in the BG3-style Combat Ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatLedgerEntry {
    pub seq: u64,
    pub round_label: String,
    pub attacker: String,
    pub target: String,
    pub action_name: String,
    pub d20_roll: u8,
    pub attack_bonus: i32,
    pub attack_total: i32,
    pub target_ac: i32,
    pub crit_threat_min: u8,
    pub crit_confirm_roll: Option<u8>,
    pub crit_multiplier: f32,
    pub outcome: AttackOutcome,
    pub damage_total: i32,
    pub damage_type: String,
    pub modifiers: Vec<ModifierBreakdown>,
    pub is_preview: bool,
}

impl CombatLedgerEntry {
    /// Concise pure-ASCII left-pane row line (`"[CRIT] Exile -> Droid | d20(19)+8=27 vs 19 | 42 DMG"`).
    pub fn format_list_row(&self) -> String {
        let sign = if self.attack_bonus >= 0 { "+" } else { "" };
        if self.is_preview {
            format!(
                "[PREVIEW] {} -- {} (AB {}{}, Threat {}-20)",
                self.attacker,
                self.action_name,
                sign,
                self.attack_bonus,
                self.crit_threat_min.clamp(2, 20)
            )
        } else if self.outcome.is_hit() {
            format!(
                "[{}] {} -> {} | d20({}){}{}={} vs {} | {} DMG",
                self.outcome.badge(),
                self.attacker,
                self.target,
                self.d20_roll,
                sign,
                self.attack_bonus,
                self.attack_total,
                self.target_ac,
                self.damage_total,
            )
        } else {
            format!(
                "[{}] {} -> {} | d20({}){}{}={} vs {}",
                self.outcome.badge(),
                self.attacker,
                self.target,
                self.d20_roll,
                sign,
                self.attack_bonus,
                self.attack_total,
                self.target_ac,
            )
        }
    }

    /// Multi-line pure-ASCII roll equation header shown above the interactive modifier chips.
    pub fn format_equation_header(&self) -> String {
        let sign = if self.attack_bonus >= 0 { "+" } else { "" };
        let threat_str = if self.crit_threat_min >= 20 {
            "20".to_string()
        } else {
            format!("{}-20", self.crit_threat_min.clamp(2, 20))
        };
        if self.is_preview {
            format!(
                "{} -- {} [ACTIVE BUILD BREAKDOWN]\n\
                 Attack Bonus: {}{}  |  Threat: {}  |  Crit Mult: {:.1}x  |  Est. Dmg: {}\n\
                 Hover or select any modifier chip below to trace its exact source.",
                self.attacker,
                self.action_name,
                sign,
                self.attack_bonus,
                threat_str,
                self.crit_multiplier,
                self.damage_total,
            )
        } else {
            let confirm = match self.crit_confirm_roll {
                Some(r) => format!("  |  Confirm: d20({r}){sign}{}={}", self.attack_bonus, i32::from(r) + self.attack_bonus),
                None => String::new(),
            };
            let dmg = if self.outcome.is_hit() {
                format!("  ->  {} {} DMG", self.damage_total, self.damage_type)
            } else {
                "  ->  0 DMG".to_string()
            };
            format!(
                "{} -> {}  ({})\n\
                 d20({}) {} {} = {}  vs  AC {}  |  {}{}\n\
                 Threat: {}  |  Crit Mult: {:.1}x{}",
                self.attacker,
                self.target,
                self.action_name,
                self.d20_roll,
                if self.attack_bonus >= 0 { "+" } else { "-" },
                self.attack_bonus.abs(),
                self.attack_total,
                self.target_ac,
                self.outcome.label(),
                dmg,
                threat_str,
                self.crit_multiplier,
                confirm,
            )
        }
    }
}

// ====================================================================================================
// Thread-Safe Global Combat Ledger Ring Buffer
// ====================================================================================================

struct CombatLedgerRing {
    capacity: usize,
    next_seq: u64,
    entries: VecDeque<CombatLedgerEntry>,
    seen_vanilla_lines: VecDeque<String>,
}

impl CombatLedgerRing {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(8),
            next_seq: 1,
            entries: VecDeque::with_capacity(capacity.max(8)),
            seen_vanilla_lines: VecDeque::with_capacity(64),
        }
    }

    fn push(&mut self, mut entry: CombatLedgerEntry) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        entry.seq = seq;
        if entry.round_label.is_empty() {
            entry.round_label = format!("#{seq}");
        }
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        seq
    }

    fn mark_vanilla_line_seen(&mut self, line: &str) -> bool {
        if self.seen_vanilla_lines.iter().any(|s| s == line) {
            return false;
        }
        if self.seen_vanilla_lines.len() >= 128 {
            self.seen_vanilla_lines.pop_front();
        }
        self.seen_vanilla_lines.push_back(line.to_string());
        true
    }
}

fn global_ring() -> &'static Mutex<CombatLedgerRing> {
    static RING: OnceLock<Mutex<CombatLedgerRing>> = OnceLock::new();
    RING.get_or_init(|| Mutex::new(CombatLedgerRing::new(DEFAULT_LEDGER_CAPACITY)))
}

/// Thread-safely pushes a combat attack entry into the global ring buffer and returns its assigned
/// monotonically increasing sequence ID. Ready for direct calls from live combat systems.
pub fn record_combat_entry(entry: CombatLedgerEntry) -> u64 {
    let mut ring = global_ring().lock().unwrap_or_else(|e| e.into_inner());
    ring.push(entry)
}

/// Ergonomic helper for live combat callers to push an attack hit/miss/crit with modifier chips.
#[allow(clippy::too_many_arguments)]
pub fn record_attack_summary(
    attacker: impl Into<String>,
    target: impl Into<String>,
    action_name: impl Into<String>,
    d20_roll: u8,
    attack_bonus: i32,
    target_ac: i32,
    crit_threat_min: u8,
    crit_confirm_roll: Option<u8>,
    crit_multiplier: f32,
    outcome: AttackOutcome,
    damage_total: i32,
    damage_type: impl Into<String>,
    modifiers: Vec<ModifierBreakdown>,
) -> u64 {
    let roll = d20_roll.clamp(1, 20);
    record_combat_entry(CombatLedgerEntry {
        seq: 0,
        round_label: String::new(),
        attacker: attacker.into(),
        target: target.into(),
        action_name: action_name.into(),
        d20_roll: roll,
        attack_bonus,
        attack_total: i32::from(roll) + attack_bonus,
        target_ac,
        crit_threat_min: crit_threat_min.clamp(2, 20),
        crit_confirm_roll,
        crit_multiplier: crit_multiplier.max(1.0),
        outcome,
        damage_total: damage_total.max(0),
        damage_type: damage_type.into(),
        modifiers,
        is_preview: false,
    })
}

/// Returns all live entries from the ring buffer, newest first.
pub fn recent_entries() -> Vec<CombatLedgerEntry> {
    let ring = global_ring().lock().unwrap_or_else(|e| e.into_inner());
    ring.entries.iter().rev().cloned().collect()
}

/// Returns how many live combat entries are currently stored in the ring buffer.
pub fn entry_count() -> usize {
    let ring = global_ring().lock().unwrap_or_else(|e| e.into_inner());
    ring.entries.len()
}

/// Clears all entries from the global ring buffer (useful on new-game reset or tests).
pub fn clear_entries() {
    let mut ring = global_ring().lock().unwrap_or_else(|e| e.into_inner());
    ring.entries.clear();
    ring.seen_vanilla_lines.clear();
}

// ====================================================================================================
// Vanilla KOTOR II Combat Log Parser + Live Character Build Breakdown Adapter
// ====================================================================================================

fn parse_first_int(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let sign = if bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            i += 1;
            -1
        } else if bytes[i] == b'+' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            i += 1;
            1
        } else if bytes[i].is_ascii_digit() {
            1
        } else {
            i += 1;
            continue;
        };
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if let Ok(v) = text[start..i].parse::<i32>() {
            return Some(sign * v);
        }
    }
    None
}

/// Parses a vanilla KOTOR II combat feedback line (e.g.
/// `"Meetra Surik attacks Mining Droid: Hit (15 + 7 = 22 vs 18) for 19 damage"`) into a
/// [`CombatLedgerEntry`] and records it into the ring buffer if not already ingested.
pub fn record_from_vanilla_combat_line(line: &str) -> Option<u64> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (attacker, rest) = if let Some(pos) = lower.find(" attacks ") {
        (trimmed[..pos].trim(), trimmed[pos + 9..].trim())
    } else if let Some(pos) = lower.find(" hits ") {
        (trimmed[..pos].trim(), trimmed[pos + 6..].trim())
    } else if let Some(pos) = lower.find(" misses ") {
        (trimmed[..pos].trim(), trimmed[pos + 8..].trim())
    } else {
        return None;
    };

    {
        let mut ring = global_ring().lock().unwrap_or_else(|e| e.into_inner());
        if !ring.mark_vanilla_line_seen(trimmed) {
            return None;
        }
    }

    let (target, detail) = rest
        .split_once(':')
        .map(|(t, d)| (t.trim(), d.trim()))
        .unwrap_or((rest, ""));

    let detail_lower = detail.to_ascii_lowercase();
    let outcome = if detail_lower.contains("critical") || detail_lower.contains("crit") {
        AttackOutcome::CriticalHit
    } else if detail_lower.contains("miss") || lower.contains(" misses ") {
        AttackOutcome::Miss
    } else if detail_lower.contains("deflect") {
        AttackOutcome::Deflected
    } else {
        AttackOutcome::Hit
    };

    let d20_roll = detail
        .find('(')
        .and_then(|s| parse_first_int(&detail[s + 1..]))
        .unwrap_or(if outcome.is_crit() { 20 } else { 11 })
        .clamp(1, 20) as u8;
    let attack_bonus = detail
        .find('+')
        .and_then(|s| parse_first_int(&detail[s + 1..]))
        .unwrap_or(0);
    let target_ac = detail_lower
        .find("vs")
        .and_then(|s| parse_first_int(&detail[s + 2..]))
        .unwrap_or(14);
    let damage_total = detail_lower
        .find("for ")
        .and_then(|s| parse_first_int(&detail[s + 4..]))
        .unwrap_or(0)
        .max(0);

    let mut modifiers = Vec::new();
    if attack_bonus != 0 {
        modifiers.push(ModifierBreakdown::new(
            format!("Combat AB +{attack_bonus}"),
            "Attack Bonus",
            "Combat Log Attack Bonus",
            format!("Parsed from combat log line: {trimmed}"),
            ModifierCategory::BaseAttack,
            ModifierTarget::AttackRoll,
            attack_bonus,
        ));
    }
    if outcome.is_crit() {
        modifiers.push(ModifierBreakdown::new(
            "Critical Strike",
            "2.0x Crit",
            "Critical Threat Confirmed",
            "Attack roll threatened and confirmed a critical hit.",
            ModifierCategory::Crit,
            ModifierTarget::CritMultiplier,
            0,
        ));
    }
    if modifiers.is_empty() {
        modifiers.push(ModifierBreakdown::new(
            "Standard Attack",
            "Base Roll",
            "Base d20 Combat Resolution",
            format!("Combat log event: {trimmed}"),
            ModifierCategory::Other,
            ModifierTarget::AttackRoll,
            0,
        ));
    }

    Some(record_attack_summary(
        attacker,
        if target.is_empty() { "Target" } else { target },
        "Combat Strike",
        d20_roll,
        attack_bonus,
        target_ac,
        19,
        outcome.is_crit().then_some(d20_roll),
        if outcome.is_crit() { 2.0 } else { 1.0 },
        outcome,
        damage_total,
        "Energy",
        modifiers,
    ))
}

/// Retail KOTOR II `feat.2da` row `0xc1` (`FINESSE_LIGHTSABERS`).
const FEAT_FINESSE_LIGHTSABERS: u16 = 0xc1;
/// Retail KOTOR II `feat.2da` row `0xc2` (`FINESSE_MELEE_WEAPONS`).
const FEAT_FINESSE_MELEE: u16 = 0xc2;

fn ability_mod(score: u8) -> i32 {
    (i32::from(score) - 10).div_euclid(2)
}

/// Checks retail `baseitems.2da` `ranged` column when available, falling back to `12..=24`
/// (strictly excluding `25 = Fragmentation_Grenades` which has `ranged = 0`).
fn is_ranged_base_item(runner: &Runner, base_item: u32) -> bool {
    runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .and_then(|t| t.base_items.get(base_item as usize))
        .map_or(matches!(base_item, 12..=24), |b| b.ranged != 0)
}

/// Matches `tsl_rules::combat::weapon_finesse` (`0xc1` Finesse: Lightsabers, `0xc2` Finesse: Melee Weapons
/// for wield types `1..=3`). Never conflates `0x83`/`0x84` (`TARGETING_6/7`).
fn has_weapon_finesse(runner: &Runner, feats: &[u16], base_item: Option<u32>, is_saber: bool, is_ranged: bool) -> bool {
    let Some(base_item) = base_item else {
        return false;
    };
    if is_saber && feats.contains(&FEAT_FINESSE_LIGHTSABERS) {
        return true;
    }
    let is_light_wield = runner
        .server
        .rules
        .rule_tables
        .as_ref()
        .and_then(|t| t.base_items.get(base_item as usize))
        .map_or(!is_ranged, |b| matches!(b.wield, 1..=3));
    is_light_wield && feats.contains(&FEAT_FINESSE_MELEE)
}

/// Resolved combat stance metadata for Lightsaber Forms (`0x102..=0x108`) and Force Forms (`0x109..=0x10c`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct FormInfo {
    label: &'static str,
    value_text: &'static str,
    detail: &'static str,
    crit_mult: f32,
    ab_bonus: i32,
    threat_bonus: u8,
}

/// Computes canonical class Base Attack Bonus using `tsl_rules::stats::base_attack_bonus` over
/// retail `classes.2da` tables whenever available (matching the Character/Equip sheets 1:1),
/// falling back to standard KOTOR II full-BAB vs 3/4-BAB class progressions only when `rule_tables`
/// are absent in standalone unit tests.
fn compute_creature_bab(runner: &Runner, creature: &Creature, member_id: u32) -> i32 {
    if let Some(tables) = runner.server.rules.rule_tables.as_ref() {
        let mut view = RulesView::new(tables, vec![creature], RulesServer::default());
        view.answer_unmodelled = true;
        if let Ok(bab) = tsl_rules::stats::base_attack_bonus(&view, ObjectId(member_id)) {
            return bab as i32;
        }
    }
    let rules = &creature.stats.rules;
    if rules.fixed_attack_bonus != 0 {
        return i32::from(rules.fixed_attack_bonus);
    }
    let mut sum = 0i32;
    for i in 0..rules.class_count as usize {
        if let Some(cl) = rules.classes.get(i) {
            let lvl = i32::from(cl.level);
            // Full-BAB 1/1 classes in retail classes.2da:
            // 0=Soldier, 3=Jedi Guardian, 6=Combat Droid, 11=Jedi Weapon Master, 14=Sith Marauder.
            let class_bab = if matches!(cl.class, 0 | 3 | 6 | 11 | 14) {
                lvl
            } else {
                (lvl * 3) / 4
            };
            sum += class_bab;
        }
    }
    sum
}

/// Resolves active `spells.2da` Lightsaber Forms (`0x102..=0x108`) and Force Forms (`0x109..=0x10c`)
/// from `creature.current_form`. ALL lightsaber forms `0x102..=0x108` are strictly gated on
/// `is_saber` (zero AB/threat/multiplier bonus when unarmed or holding non-saber weapons).
fn form_info(form_id: u32, is_saber: bool) -> FormInfo {
    match form_id {
        0x102 if is_saber => FormInfo {
            label: "Form I Shii-Cho",
            value_text: "+1 AB / +1 Def",
            detail: "Balanced introductory lightsaber form (+1 Attack, +1 Defense).",
            crit_mult: 2.0,
            ab_bonus: 1,
            threat_bonus: 0,
        },
        0x102 => FormInfo {
            label: "Form I Shii-Cho",
            value_text: "Saber Only",
            detail: "Form I Shii-Cho active -- equip a lightsaber to apply its stance bonuses.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x103 if is_saber => FormInfo {
            label: "Form II Makashi",
            value_text: "+2 AB / Duelist",
            detail: "Precision saber-to-saber dueling form (+2 Attack vs melee).",
            crit_mult: 2.0,
            ab_bonus: 2,
            threat_bonus: 0,
        },
        0x103 => FormInfo {
            label: "Form II Makashi",
            value_text: "Saber Only",
            detail: "Form II Makashi active -- equip a lightsaber to apply its stance bonuses.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x104 if is_saber => FormInfo {
            label: "Form III Soresu",
            value_text: "+3 Deflect",
            detail: "Tight defensive blade posture (+3 Blaster Bolt Deflection).",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x104 => FormInfo {
            label: "Form III Soresu",
            value_text: "Saber Only",
            detail: "Form III Soresu active -- equip a lightsaber to apply its stance bonuses.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x105 if is_saber => FormInfo {
            label: "Form IV Ataru",
            value_text: "+1 Threat",
            detail: "Acrobatic assault lightsaber form (+1 Critical Threat range).",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 1,
        },
        0x105 => FormInfo {
            label: "Form IV Ataru",
            value_text: "Saber Only",
            detail: "Form IV Ataru active -- equip a lightsaber to widen Critical Threat range.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x106 if is_saber => FormInfo {
            label: "Form V Shien",
            value_text: "3.0x Crit",
            detail: "Shien / Djem So lightsaber form elevates Critical Multiplier from 2.0x to 3.0x and adds +2 bolt deflection.",
            crit_mult: 3.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x106 => FormInfo {
            label: "Form V Shien",
            value_text: "Saber Only",
            detail: "Form V Shien active -- equip a lightsaber to unlock its 3.0x Critical Multiplier.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x107 if is_saber => FormInfo {
            label: "Form VI Niman",
            value_text: "+1 All",
            detail: "Balanced diplomatic lightsaber discipline (+1 Attack, +1 Defense, +1 Saves).",
            crit_mult: 2.0,
            ab_bonus: 1,
            threat_bonus: 0,
        },
        0x107 => FormInfo {
            label: "Form VI Niman",
            value_text: "Saber Only",
            detail: "Form VI Niman active -- equip a lightsaber to apply its stance bonuses.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x108 if is_saber => FormInfo {
            label: "Form VII Juyo",
            value_text: "+1 Atk / Crit",
            detail: "Ferocious Vaapad/Juyo lightsaber stance adding extra attacks and heightened crit pressure.",
            crit_mult: 2.0,
            ab_bonus: 1,
            threat_bonus: 0,
        },
        0x108 => FormInfo {
            label: "Form VII Juyo",
            value_text: "Saber Only",
            detail: "Form VII Juyo active -- equip a lightsaber to apply its stance bonuses.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x109 => FormInfo {
            label: "Force Channel",
            value_text: "+30% Force Dmg",
            detail: "Force Form I: heightens Force power damage output at the cost of melee defense.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x10a => FormInfo {
            label: "Force Potency",
            value_text: "+Force DC / Dmg",
            detail: "Force Form II: intensifies Force power damage and offensive potency.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x10b => FormInfo {
            label: "Force Affinity",
            value_text: "+Force Regen",
            detail: "Force Form III: accelerates Force Point regeneration during sustained combat.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        0x10c => FormInfo {
            label: "Force Mastery",
            value_text: "+2 DC / Dur",
            detail: "Force Form IV: increases Force power Save DCs (+2) and effect durations.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
        _ => FormInfo {
            label: "Standard Stance",
            value_text: "2.0x Crit",
            detail: "Default 2.0x critical strike multiplier.",
            crit_mult: 2.0,
            ab_bonus: 0,
            threat_bonus: 0,
        },
    }
}

/// Builds a live, truthful `[PREVIEW]` BG3-style combat breakdown directly from a party member's
/// real simulation stats (`STR`, `DEX`, `INT`, BAB, active form, feats including `0x10f` Tactical
/// Precognition and `0x10e` Cantina Brawler, and Flank tactical preview).
pub fn build_character_preview_entry(runner: &Runner, member_id: u32, member_name: &str) -> CombatLedgerEntry {
    let mut modifiers = Vec::new();
    let mut total_ab = 0i32;
    let mut est_dmg = 8i32;
    let mut crit_threat_min = 20u8;
    let mut crit_mult = 2.0f32;
    let mut action_name = "Main-Hand Strike".to_string();
    let mut dmg_type = "Physical".to_string();

    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.objects.get(&ObjectId(member_id)))
    {
        let rules = &c.data.stats.rules;
        // CreatureStats::abilities is in ["Str", "Dex", "Int", "Wis", "Con", "Cha"] order.
        let str_score = c.data.stats.abilities[0];
        let dex_score = c.data.stats.abilities[1];
        let int_score = c.data.stats.abilities[2];
        let str_mod = ability_mod(str_score);
        let dex_mod = ability_mod(dex_score);
        let int_mod = ability_mod(int_score);

        let total_level: i32 = (0..rules.class_count as usize)
            .filter_map(|i| rules.classes.get(i))
            .map(|cl| i32::from(cl.level))
            .sum();
        let bab = compute_creature_bab(runner, &c.data, member_id);
        total_ab += bab;
        modifiers.push(ModifierBreakdown::new(
            format!("BAB +{bab}"),
            "Class Level",
            format!("Base Attack Bonus (Level {total_level})"),
            format!("Class Base Attack Bonus from classes.2da across {total_level} combined levels (+{bab} Attack Bonus)."),
            ModifierCategory::BaseAttack,
            ModifierTarget::AttackRoll,
            bab,
        ));

        let right_weapon = c.data.equipment.iter().find(|(slot, _)| *slot == 0x10).map(|(_, item)| item);
        let right_base_item = right_weapon.map(|w| w.base_item);
        let is_ranged = right_base_item.is_some_and(|bi| is_ranged_base_item(runner, bi));
        let is_saber = right_base_item.is_some_and(|bi| matches!(bi, 8..=10));
        if is_saber {
            action_name = "Lightsaber Strike".to_string();
            dmg_type = "Energy".to_string();
            crit_threat_min = 19;
            est_dmg = 14;
        } else if is_ranged {
            action_name = "Blaster Shot".to_string();
            dmg_type = "Energy".to_string();
            crit_threat_min = 20;
            est_dmg = 10;
        } else if right_weapon.is_none() {
            action_name = "Unarmed Strike".to_string();
            dmg_type = "Bludgeoning".to_string();
            crit_threat_min = 20;
            est_dmg = 6;
        } else {
            action_name = "Melee Strike".to_string();
            dmg_type = "Slashing".to_string();
            crit_threat_min = 19;
            est_dmg = 10;
        }

        // Primary Attribute Modifier (STR for melee, DEX for ranged or real Finesse 0xc1/0xc2 when higher).
        let has_finesse = has_weapon_finesse(runner, &rules.feats, right_base_item, is_saber, is_ranged);
        if is_ranged || (has_finesse && dex_mod > str_mod) {
            total_ab += dex_mod;
            let sign = if dex_mod >= 0 { "+" } else { "" };
            modifiers.push(ModifierBreakdown::new(
                format!("DEX {sign}{dex_mod}"),
                "Attribute",
                format!("Dexterity Attribute ({dex_score})"),
                if is_ranged {
                    format!("DEX {dex_score} adds {sign}{dex_mod} to Ranged Attack rolls.")
                } else {
                    format!("Weapon Finesse substitutes DEX {dex_score} ({sign}{dex_mod} AB) for melee attacks.")
                },
                ModifierCategory::Attribute,
                ModifierTarget::AttackRoll,
                dex_mod,
            ));
        } else {
            total_ab += str_mod;
            est_dmg = (est_dmg + str_mod).max(1);
            let sign = if str_mod >= 0 { "+" } else { "" };
            modifiers.push(ModifierBreakdown::new(
                format!("STR {sign}{str_mod}"),
                "Attribute",
                format!("Strength Attribute ({str_score})"),
                format!("STR {str_score} grants {sign}{str_mod} Melee Attack Bonus and {sign}{str_mod} Melee Damage."),
                ModifierCategory::Attribute,
                ModifierTarget::AttackRoll,
                str_mod,
            ));
        }

        // Project Redemption INT -> Critical Threat Rate Scaling!
        let int_crit = int_critical_threat_bonus(int_mod);
        if int_crit > 0 {
            crit_threat_min = crit_threat_min.saturating_sub(int_crit as u8).max(2);
            modifiers.push(ModifierBreakdown::new(
                format!("INT +{int_crit}"),
                "Critical Threat",
                format!("Intelligence Critical Threat (INT {int_score})"),
                format!(
                    "INT {int_score} (mod +{int_mod}) widens weapon Critical Threat range by +{int_crit} (now {crit_threat_min}-20)."
                ),
                ModifierCategory::Crit,
                ModifierTarget::CritThreat,
                int_crit,
            ));
        }

        // Mikal's Tactical Precognition (0x10f): +INT mod to Attack Bonus!
        let has_tactical = rules.feats.contains(&FEAT_TACTICAL_INSIGHT);
        let tact_bonus = tactical_insight_attack_bonus(has_tactical, int_mod);
        if has_tactical {
            total_ab += tact_bonus;
            modifiers.push(ModifierBreakdown::new(
                "Tactical Precognition",
                format!("+{tact_bonus} AB"),
                "Feat: Tactical Precognition (0x10f -- Mikal)",
                format!(
                    "Adds positive Intelligence modifier (+{tact_bonus} AB from INT {int_score}) to all Melee and Ranged attacks, even in armor."
                ),
                ModifierCategory::Tactical,
                ModifierTarget::AttackRoll,
                tact_bonus,
            ));
        }

        // Active Lightsaber Form (`0x102..=0x108`, gated on `is_saber`) or Force Form (`0x109..=0x10c`).
        let form = form_info(c.data.current_form, is_saber);
        crit_mult = form.crit_mult;
        total_ab += form.ab_bonus;
        if form.threat_bonus > 0 {
            crit_threat_min = crit_threat_min.saturating_sub(form.threat_bonus).max(2);
        }
        if c.data.current_form != 0 || is_saber {
            let (target, delta) = if form.crit_mult > 2.0 {
                (ModifierTarget::CritMultiplier, 0)
            } else if form.threat_bonus > 0 {
                (ModifierTarget::CritThreat, i32::from(form.threat_bonus))
            } else {
                (ModifierTarget::AttackRoll, form.ab_bonus)
            };
            modifiers.push(ModifierBreakdown::new(
                form.label,
                form.value_text,
                format!("Combat Stance: {}", form.label),
                form.detail,
                ModifierCategory::Form,
                target,
                delta,
            ));
        }

        // Cantina Brawler feat (0x10e): strictly +STR_mod bonus damage on UNARMED strikes only (combat.rs:23-26).
        let is_unarmed = right_weapon.is_none();
        let brawler_dmg = cantina_brawler_extra_str_damage(
            rules.feats.contains(&FEAT_CANTINA_BRAWLER),
            is_unarmed,
            str_mod,
        );
        if rules.feats.contains(&FEAT_CANTINA_BRAWLER) && is_unarmed {
            est_dmg += brawler_dmg;
            let val_txt = if brawler_dmg > 0 {
                format!("+{brawler_dmg} Unarmed Dmg")
            } else {
                "+0 (STR <= 0)".to_string()
            };
            modifiers.push(ModifierBreakdown::new(
                "Cantina Brawler",
                val_txt,
                "Feat: Cantina Brawler (0x10e)",
                format!(
                    "Adds your positive Strength modifier (+{brawler_dmg}) to unarmed attack damage a second time (2x STR modifier total on unarmed strikes). No other effects."
                ),
                ModifierCategory::Feat,
                ModifierTarget::Damage,
                brawler_dmg,
            ));
        }

        // Positional Flank Tactical Reference Chip (reference only; signed_delta = 0 since not active in baseline preview).
        modifiers.push(ModifierBreakdown::new(
            "Flank",
            "+2 AB / +20% Dmg",
            "Positional Flanking Advantage (Reference)",
            "When striking behind a target's guard, grants +2 Attack Bonus, +20% Damage, and enables Sneak Attack / Vault Crit windows (not applied in baseline preview).",
            ModifierCategory::Flank,
            ModifierTarget::Damage,
            0,
        ));
    } else {
        modifiers.push(ModifierBreakdown::new(
            "Base Combat Profile",
            "d20 + AB",
            "Character Combat Resolution",
            "Select a live party member or engage in combat to trace live attack modifiers.",
            ModifierCategory::BaseAttack,
            ModifierTarget::AttackRoll,
            0,
        ));
    }

    CombatLedgerEntry {
        seq: 0,
        round_label: "LIVE".to_string(),
        attacker: member_name.to_string(),
        target: "Target Dummy".to_string(),
        action_name,
        d20_roll: 15,
        attack_bonus: total_ab,
        attack_total: 15 + total_ab,
        target_ac: 16,
        crit_threat_min,
        crit_confirm_roll: None,
        crit_multiplier: crit_mult,
        outcome: AttackOutcome::BuildPreview,
        damage_total: est_dmg,
        damage_type: dmg_type,
        modifiers,
        is_preview: true,
    }
}

/// Synchronizes any persisted `party.table.combat_log` lines into the ring buffer and returns the
/// combined list of entries (newest live hits first, plus the inspected character's live
/// `[PREVIEW]` breakdown at the end so the ledger always traces real character modifiers!).
pub fn sync_entries_for_character(
    runner: &Runner,
    member_id: u32,
    member_name: &str,
) -> Vec<CombatLedgerEntry> {
    if let Some(table) = runner.server.party.table.as_ref() {
        for line in &table.combat_log {
            let _ = record_from_vanilla_combat_line(line);
        }
    }
    let mut entries = recent_entries();
    entries.push(build_character_preview_entry(runner, member_id, member_name));
    entries
}

// ====================================================================================================
// Interactive BG3 Ledger UI State & Filtering
// ====================================================================================================

/// Attack outcome filters in the Combat Ledger header bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LedgerFilter {
    #[default]
    All,
    Hits,
    Crits,
    Misses,
}

impl LedgerFilter {
    pub const ALL_MODES: [LedgerFilter; 4] = [Self::All, Self::Hits, Self::Crits, Self::Misses];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Hits => "Hits",
            Self::Crits => "Crits",
            Self::Misses => "Misses",
        }
    }

    pub const fn matches(self, entry: &CombatLedgerEntry) -> bool {
        match self {
            Self::All => true,
            Self::Hits => entry.outcome.is_hit() || entry.is_preview,
            Self::Crits => entry.outcome.is_crit() || entry.is_preview,
            Self::Misses => entry.outcome.is_miss(),
        }
    }

    pub fn cycle(self) -> Self {
        let pos = Self::ALL_MODES.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL_MODES[(pos + 1) % Self::ALL_MODES.len()]
    }
}

/// Interactive UI state for the BG3-style Combat Ledger overlay.
#[derive(Clone, Debug, Default)]
pub struct LedgerUiState {
    pub open: bool,
    pub filter: LedgerFilter,
    pub entries: Vec<CombatLedgerEntry>,
    pub selected_entry: usize,
    pub selected_chip: usize,
    pub hovered_chip: Option<usize>,
}

impl LedgerUiState {
    /// Returns indices into `self.entries` matching the active [`LedgerFilter`].
    pub fn visible_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.filter.matches(e))
            .map(|(i, _)| i)
            .collect()
    }

    /// Returns the currently selected visible entry (clamping cleanly if filters changed).
    pub fn current_entry(&self) -> Option<&CombatLedgerEntry> {
        let vis = self.visible_indices();
        let idx = *vis.get(self.selected_entry).or_else(|| vis.first())?;
        self.entries.get(idx)
    }

    /// Returns the modifier chip index currently inspected (mouse hover takes priority over pinned click/pad selection).
    pub fn active_chip_index(&self) -> Option<usize> {
        let entry = self.current_entry()?;
        let count = entry.modifiers.len().min(MAX_VISIBLE_MOD_CHIPS);
        if count == 0 {
            return None;
        }
        if let Some(h) = self.hovered_chip
            && h < count
        {
            return Some(h);
        }
        Some(self.selected_chip.min(count - 1))
    }

    /// Returns the active [`ModifierBreakdown`] currently shown in the BG3 source inspector.
    pub fn active_modifier(&self) -> Option<&ModifierBreakdown> {
        let entry = self.current_entry()?;
        let idx = self.active_chip_index()?;
        entry.modifiers.get(idx)
    }

    pub fn set_entries(&mut self, entries: Vec<CombatLedgerEntry>) {
        self.entries = entries;
        let vis_len = self.visible_indices().len();
        if vis_len == 0 {
            self.selected_entry = 0;
        } else if self.selected_entry >= vis_len {
            self.selected_entry = 0;
        }
        self.hovered_chip = None;
        self.clamp_chip();
    }

    pub fn select_visible_entry(&mut self, visible_idx: usize) {
        let vis_len = self.visible_indices().len();
        if vis_len == 0 {
            self.selected_entry = 0;
        } else {
            self.selected_entry = visible_idx.min(vis_len - 1);
        }
        self.selected_chip = 0;
        self.hovered_chip = None;
    }

    pub fn step_entry(&mut self, down: bool) {
        let vis_len = self.visible_indices().len();
        if vis_len == 0 {
            return;
        }
        let next = if down {
            (self.selected_entry + 1).min(vis_len - 1)
        } else {
            self.selected_entry.saturating_sub(1)
        };
        self.select_visible_entry(next);
    }

    pub fn step_chip(&mut self, right: bool) {
        let Some(entry) = self.current_entry() else { return };
        let count = entry.modifiers.len().min(MAX_VISIBLE_MOD_CHIPS);
        if count == 0 {
            return;
        }
        let base = self.hovered_chip.unwrap_or(self.selected_chip).min(count - 1);
        self.selected_chip = if right {
            (base + 1) % count
        } else {
            (base + count - 1) % count
        };
        self.hovered_chip = None;
    }

    pub fn hover_chip(&mut self, chip_idx: Option<usize>) {
        self.hovered_chip = chip_idx;
    }

    pub fn click_chip(&mut self, chip_idx: usize) {
        self.selected_chip = chip_idx;
        self.hovered_chip = None;
        self.clamp_chip();
    }

    pub fn set_filter(&mut self, filter: LedgerFilter) {
        self.filter = filter;
        self.selected_entry = 0;
        self.selected_chip = 0;
        self.hovered_chip = None;
    }

    fn clamp_chip(&mut self) {
        let count = self
            .current_entry()
            .map_or(0, |e| e.modifiers.len().min(MAX_VISIBLE_MOD_CHIPS));
        if count == 0 {
            self.selected_chip = 0;
        } else {
            self.selected_chip = self.selected_chip.min(count - 1);
        }
    }

    /// Formats the BG3 Source Trace Inspector text for the active modifier chip (pure ASCII).
    pub fn format_inspector_text(&self) -> String {
        if let Some(m) = self.active_modifier() {
            m.format_source_trace()
        } else if self.current_entry().is_some() {
            "No modifier chips on this attack entry.".to_string()
        } else {
            "No combat entries match the active filter.\nSwitch filter to [All] or engage in combat to log rolls."
                .to_string()
        }
    }
}

// ====================================================================================================
// Character Screen Black-Square Geometry & Crisp 2004 KOTOR II Icon/Chip Overlay Draws
// ====================================================================================================

/// Computes the exact clickable icon button rect sitting cleanly inside the empty black square
/// next to Fortitude / Reflex / Will in `character_p.gui`'s `LBL_STATSBORDER` (`uibit_stf_chr3_p`,
/// where the white dividers sit at `x = 411/512` and `y = 382/512`).
///
/// Works pixel-accurately at every resolution (`800x600`, `1280x720`, `1920x1080`, `2560x1440`)!
pub fn black_square_icon_rect(stats_border_ext: [i32; 4]) -> [i32; 4] {
    let [sl, st, sw, sh] = stats_border_ext;
    let div_x = sl + (sw * 412) / 512;
    let div_y = st + (sh * 383) / 512;
    let pad_x = (sw / 90).clamp(2, 6);
    let pad_y = (sh / 70).clamp(3, 7);
    let left = div_x + pad_x;
    let top = div_y + pad_y;
    let right = sl + sw - pad_x - 2;
    let bottom = st + sh - pad_y - 2;
    let width = (right - left).max(24);
    let height = (bottom - top).max(28);
    [left, top, width, height]
}

fn push_rect(out: &mut Vec<Draw>, x: i32, y: i32, w: i32, h: i32, color: [f32; 3], alpha: f32) {
    if w <= 0 || h <= 0 {
        return;
    }
    out.push(Draw::Viewport { x, y, w, h, color, alpha });
    out.push(Draw::CloseViewport);
}

/// Renders a crisp 2004 KOTOR II Combat Ledger tablet/scroll icon inside the black square next to
/// the Saves on the Character Screen (`BTN_COMBAT_LEDGER`).
pub fn build_ledger_icon_overlay_draws(
    panel_origin: (i32, i32),
    btn_ext: [i32; 4],
    highlighted: bool,
    live_entry_count: usize,
) -> Vec<Draw> {
    let mut out = Vec::new();
    let x = panel_origin.0 + btn_ext[0];
    let y = panel_origin.1 + btn_ext[1];
    let w = btn_ext[2];
    let h = btn_ext[3];
    if w < 20 || h < 20 {
        return out;
    }

    let frame_col = if highlighted {
        [0.98, 0.80, 0.30]
    } else {
        gui_colours::NORMAL
    };
    let accent_col = if highlighted {
        [1.0, 0.92, 0.52]
    } else {
        [0.32, 0.92, 0.86]
    };

    // Dark recessed interior plate inside the black square.
    push_rect(&mut out, x + 2, y + 2, w - 4, h - 4, [0.02, 0.09, 0.10], 0.92);
    // Crisp 1px top/bottom/side accent rails when hovered/focused.
    let rail = if highlighted { 2 } else { 1 };
    push_rect(&mut out, x + 2, y + 2, w - 4, rail, frame_col, 0.95);
    push_rect(&mut out, x + 2, y + h - 2 - rail, w - 4, rail, frame_col, 0.95);
    push_rect(&mut out, x + 2, y + 2, rail, h - 4, frame_col, 0.95);
    push_rect(&mut out, x + w - 2 - rail, y + 2, rail, h - 4, frame_col, 0.95);

    // Stylized KOTOR II Datapad / Combat Ledger icon centered in the upper 70% of the square:
    let pad_w = (w * 56) / 100;
    let pad_h = (h * 52) / 100;
    let pad_x = x + (w - pad_w) / 2;
    let pad_y = y + (h * 14) / 100;

    // Outer datapad slate frame + gold clasp notch at top.
    push_rect(&mut out, pad_x, pad_y, pad_w, pad_h, frame_col, 0.92);
    push_rect(&mut out, pad_x + 2, pad_y + 2, pad_w - 4, pad_h - 4, [0.01, 0.05, 0.06], 0.96);
    let clasp_w = (pad_w / 3).max(6);
    push_rect(
        &mut out,
        pad_x + (pad_w - clasp_w) / 2,
        pad_y - 2,
        clasp_w,
        3,
        [0.95, 0.78, 0.28],
        0.95,
    );

    // Three crisp horizontal ledger log bars + small gold/cyan roll pips on the left.
    let line_x = pad_x + 4;
    let line_w = (pad_w - 8).max(6);
    let step_y = (pad_h - 8).max(9) / 3;
    for row in 0..3 {
        let ly = pad_y + 5 + row * step_y;
        let pip_col = if row == 0 { [0.98, 0.78, 0.26] } else { accent_col };
        push_rect(&mut out, line_x, ly, 3, 2, pip_col, 0.95);
        let bar_len = if row == 2 { (line_w * 65) / 100 } else { line_w - 5 };
        push_rect(&mut out, line_x + 5, ly, bar_len.max(3), 2, accent_col, 0.85);
    }

    // Small live-activity pip in top-right corner whenever live combat hits are logged.
    if live_entry_count > 0 {
        push_rect(&mut out, x + w - 8, y + 5, 4, 4, [0.98, 0.78, 0.24], 0.96);
    }

    out
}

/// Renders crisp BG3-style category accent bars and active hover/selection highlights onto the
/// visible modifier chip buttons and roll-vs-AC comparison bar on the Combat Ledger overlay.
pub fn build_ledger_chip_accent_draws(
    panel_origin: (i32, i32),
    summary_ext: Option<[i32; 4]>,
    chip_exts: &[[i32; 4]],
    state: &LedgerUiState,
) -> Vec<Draw> {
    let mut out = Vec::new();
    let Some(entry) = state.current_entry() else { return out };

    // 1. Outcome accent rail on the top roll equation banner.
    if let Some([sx, sy, sw, sh]) = summary_ext
        && sw > 20
        && sh > 16
    {
        let ox = panel_origin.0 + sx;
        let oy = panel_origin.1 + sy;
        push_rect(&mut out, ox + 2, oy + 2, sw - 4, 2, entry.outcome.color_rgb(), 0.92);
    }

    // 2. Category color stripes and glowing gold active border on every visible modifier chip.
    let active_idx = state.active_chip_index();
    for (i, (&ext, modifier)) in chip_exts.iter().zip(entry.modifiers.iter()).enumerate() {
        let cx = panel_origin.0 + ext[0];
        let cy = panel_origin.1 + ext[1];
        let cw = ext[2];
        let ch = ext[3];
        if cw < 12 || ch < 10 {
            continue;
        }
        let cat_col = modifier.category.accent_rgb();
        // Left-edge 3px category color bar.
        push_rect(&mut out, cx + 2, cy + 2, 3, ch - 4, cat_col, 0.95);
        // Active (hovered or selected) glowing gold underline + top glint.
        if active_idx == Some(i) {
            push_rect(&mut out, cx + 2, cy + ch - 3, cw - 4, 2, [0.98, 0.80, 0.28], 0.96);
            push_rect(&mut out, cx + 2, cy + 1, cw - 4, 1, [0.98, 0.88, 0.45], 0.85);
        }
    }

    out
}

// ====================================================================================================
// Focused Unit Tests (Ring Buffer, Source Tracing, Filters, Geometry, Overlay Draws, Pure ASCII)
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_crit_entry() -> CombatLedgerEntry {
        CombatLedgerEntry {
            seq: 0,
            round_label: "R1".to_string(),
            attacker: "Meetra Surik".to_string(),
            target: "Sith Assassin".to_string(),
            action_name: "Lightsaber Strike".to_string(),
            d20_roll: 18,
            attack_bonus: 11,
            attack_total: 29,
            target_ac: 21,
            crit_threat_min: 17,
            crit_confirm_roll: Some(14),
            crit_multiplier: 3.0,
            outcome: AttackOutcome::CriticalHit,
            damage_total: 54,
            damage_type: "Energy".to_string(),
            modifiers: vec![
                ModifierBreakdown::new(
                    "STR +3",
                    "Attribute",
                    "Strength Attribute (16)",
                    "STR 16 grants +3 melee Attack Bonus and +3 melee Damage.",
                    ModifierCategory::Attribute,
                    ModifierTarget::AttackRoll,
                    3,
                ),
                ModifierBreakdown::new(
                    "Form V Shien",
                    "3.0x Crit",
                    "Lightsaber Form V: Shien / Djem So",
                    "Active Form V raises critical damage multiplier from 2.0x to 3.0x.",
                    ModifierCategory::Form,
                    ModifierTarget::CritMultiplier,
                    0,
                ),
                ModifierBreakdown::new(
                    "INT +2",
                    "Critical Threat",
                    "Intelligence Critical Threat Scaling (INT 16)",
                    "INT +3 widens weapon threat range by +2 (19-20 -> 17-20).",
                    ModifierCategory::Crit,
                    ModifierTarget::CritThreat,
                    2,
                ),
                ModifierBreakdown::new(
                    "Flank",
                    "+2 AB / +20% Dmg",
                    "Positional Flanking Advantage",
                    "Striking behind target guard grants +2 AB and +20% damage.",
                    ModifierCategory::Flank,
                    ModifierTarget::Damage,
                    2,
                ),
                ModifierBreakdown::new(
                    "Tactical Precognition",
                    "+3 AB",
                    "Feat: Tactical Precognition (0x10f -- Mikal)",
                    "Adds +INT modifier (+3 AB) to melee and ranged attacks.",
                    ModifierCategory::Tactical,
                    ModifierTarget::AttackRoll,
                    3,
                ),
            ],
            is_preview: false,
        }
    }

    #[test]
    fn ring_buffer_is_thread_safe_orders_newest_first_and_evicts_past_capacity() {
        let mut ring = CombatLedgerRing::new(16);
        for i in 0..24u8 {
            let mut e = sample_crit_entry();
            e.d20_roll = (i % 20) + 1;
            e.damage_total = i32::from(i) * 3;
            ring.push(e);
        }
        assert_eq!(ring.entries.len(), 16);
        assert_eq!(ring.entries.back().unwrap().damage_total, 23 * 3);
        assert_eq!(ring.entries.front().unwrap().damage_total, 8 * 3);

        // Exercise the global thread-safe API concurrently across threads.
        let before = entry_count();
        let handles: Vec<_> = (0..4)
            .map(|t| {
                std::thread::spawn(move || {
                    record_attack_summary(
                        format!("Tester-{t}"),
                        "Droid",
                        "Strike",
                        16,
                        5,
                        18,
                        19,
                        None,
                        2.0,
                        AttackOutcome::Hit,
                        14,
                        "Energy",
                        Vec::new(),
                    )
                })
            })
            .collect();
        for h in handles {
            assert!(h.join().unwrap() > 0);
        }
        assert!(entry_count() >= before.min(DEFAULT_LEDGER_CAPACITY - 4));
    }

    #[test]
    fn modifier_chips_hover_click_and_gamepad_step_trace_exact_sources_in_pure_ascii() {
        let crit = sample_crit_entry();
        let mut miss = sample_crit_entry();
        miss.outcome = AttackOutcome::Miss;
        miss.d20_roll = 4;
        miss.attack_total = 15;
        miss.damage_total = 0;

        let mut ui = LedgerUiState::default();
        ui.set_entries(vec![crit, miss]);
        assert_eq!(ui.visible_indices().len(), 2);

        // Default chip 0 = STR +3 (Attribute).
        let t0 = ui.format_inspector_text();
        assert!(t0.contains("STR +3 (Attribute)") && t0.contains("Strength Attribute (16)"), "{t0}");
        assert!(t0.is_ascii());

        // Hover chip 1 -> immediately traces Form V Shien (3.0x Crit) without losing pinned selection!
        ui.hover_chip(Some(1));
        let t1 = ui.format_inspector_text();
        assert!(t1.contains("Form V Shien (3.0x Crit)") && t1.contains("3.0x"), "{t1}");
        assert!(t1.is_ascii());

        // Leaving hover returns to pinned chip 0; stepping right moves through INT +2, Flank, Tactical Precognition.
        ui.hover_chip(None);
        assert_eq!(ui.active_chip_index(), Some(0));
        ui.step_chip(true);
        assert_eq!(ui.active_chip_index(), Some(1));
        ui.step_chip(true);
        assert!(ui.format_inspector_text().contains("INT +2 (Critical Threat)"));
        ui.step_chip(true);
        assert!(ui.format_inspector_text().contains("Flank (+2 AB / +20% Dmg)"));
        ui.step_chip(true);
        assert!(ui.format_inspector_text().contains("Tactical Precognition (+3 AB)"));
        ui.step_chip(true);
        assert_eq!(ui.active_chip_index(), Some(0), "wraps cleanly around chips");

        // Filter Crits vs Misses.
        ui.set_filter(LedgerFilter::Crits);
        assert_eq!(ui.visible_indices().len(), 1);
        assert_eq!(ui.current_entry().unwrap().outcome, AttackOutcome::CriticalHit);
        ui.set_filter(LedgerFilter::Misses);
        assert_eq!(ui.visible_indices().len(), 1);
        assert_eq!(ui.current_entry().unwrap().outcome, AttackOutcome::Miss);

        // Header and list row formatting are pure ASCII.
        ui.set_filter(LedgerFilter::All);
        for e in &ui.entries {
            assert!(e.format_list_row().is_ascii());
            assert!(e.format_equation_header().is_ascii());
            for m in &e.modifiers {
                assert!(m.chip_caption().is_ascii());
                assert!(m.format_source_trace().is_ascii());
            }
        }
    }

    #[test]
    fn black_square_icon_rect_stays_strictly_inside_saves_empty_box_at_all_resolutions() {
        for (scale_num, scale_den) in [(1, 1), (8, 5), (12, 5)] {
            let s = |v: i32| (v * scale_num) / scale_den;
            let stats_border = [s(410), s(134), s(300), s(289)];
            let saves_right = s(646); // LBL_FORTITUDE_STAT right edge (596 + 50)
            let saves_top = s(350);
            let rect = black_square_icon_rect(stats_border);

            assert!(rect[0] > saves_right, "icon left ({}) must sit right of saves ({saves_right})", rect[0]);
            assert!(rect[1] >= saves_top, "icon top ({}) must sit aligned with saves ({saves_top})", rect[1]);
            assert!(
                rect[0] + rect[2] < stats_border[0] + stats_border[2],
                "icon right must stay inside LBL_STATSBORDER"
            );
            assert!(
                rect[1] + rect[3] < stats_border[1] + stats_border[3],
                "icon bottom must stay inside LBL_STATSBORDER"
            );

            let draws = build_ledger_icon_overlay_draws((0, 0), rect, true, 3);
            assert!(!draws.is_empty());
        }
    }

    #[test]
    fn vanilla_combat_log_parser_extracts_attack_roll_ac_and_damage() {
        let runner = Runner::new(
            tsl_sim::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions::parse("").expect("empty nwscript defs"),
        );
        let preview = build_character_preview_entry(&runner, 0x7f00_0000, "Exile");
        assert!(preview.is_preview);
        assert!(!preview.modifiers.is_empty());

        let parsed = record_from_vanilla_combat_line(
            "Meetra Surik attacks Peragus Mining Droid: Critical Hit (19 + 8 = 27 vs 16) for 38 damage",
        );
        assert!(parsed.is_some());
        let latest = recent_entries();
        let hit = latest.iter().find(|e| e.target.contains("Peragus Mining Droid")).unwrap();
        assert_eq!(hit.d20_roll, 19);
        assert_eq!(hit.attack_bonus, 8);
        assert_eq!(hit.target_ac, 16);
        assert_eq!(hit.damage_total, 38);
        assert_eq!(hit.outcome, AttackOutcome::CriticalHit);

        let synced = sync_entries_for_character(&runner, 0x7f00_0000, "Exile");
        assert!(synced.len() >= 2);
    }

    #[test]
    fn retail_2da_ids_match_finesse_forms_and_ranged_baseitems() {
        let runner = Runner::new(
            tsl_sim::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions::parse("").expect("empty nwscript defs"),
        );

        // 0x83 / 0x84 are TARGETING_6 / TARGETING_7, NEVER Weapon Finesse!
        assert!(!has_weapon_finesse(&runner, &[0x83, 0x84], Some(8), true, false));
        assert!(!has_weapon_finesse(&runner, &[0x83, 0x84], Some(1), false, false));
        // Real retail feats: 0xc1 = FINESSE_LIGHTSABERS, 0xc2 = FINESSE_MELEE_WEAPONS.
        assert!(has_weapon_finesse(&runner, &[FEAT_FINESSE_LIGHTSABERS], Some(8), true, false));
        assert!(!has_weapon_finesse(&runner, &[FEAT_FINESSE_LIGHTSABERS], Some(1), false, false));
        assert!(has_weapon_finesse(&runner, &[FEAT_FINESSE_MELEE], Some(1), false, false));

        // ALL Lightsaber Forms 0x102..=0x108 are strictly gated on `is_saber`!
        let shien = form_info(0x106, true);
        assert_eq!((shien.label, shien.value_text, shien.crit_mult, shien.ab_bonus, shien.threat_bonus), ("Form V Shien", "3.0x Crit", 3.0, 0, 0));
        let ataru = form_info(0x105, true);
        assert_eq!((ataru.label, ataru.value_text, ataru.threat_bonus, ataru.ab_bonus), ("Form IV Ataru", "+1 Threat", 1, 0));
        for saber_form in 0x102..=0x108u32 {
            let no_saber = form_info(saber_form, false);
            assert_eq!(no_saber.value_text, "Saber Only", "form {saber_form:#x} without saber");
            assert_eq!(no_saber.ab_bonus, 0, "form {saber_form:#x} must not add AB without saber");
            assert_eq!(no_saber.threat_bonus, 0, "form {saber_form:#x} must not add threat without saber");
            assert_eq!(no_saber.crit_mult, 2.0, "form {saber_form:#x} must stay 2.0x without saber");
        }
        for (id, expected) in [
            (0x109, "Force Channel"),
            (0x10a, "Force Potency"),
            (0x10b, "Force Affinity"),
            (0x10c, "Force Mastery"),
        ] {
            assert_eq!(form_info(id, false).label, expected);
        }

        // base_item 25 (Fragmentation_Grenades) must NOT be misclassified as a ranged blaster.
        assert!(is_ranged_base_item(&runner, 12));
        assert!(!is_ranged_base_item(&runner, 25));

        // Full-BAB class (Lv 10 Jedi Guardian, class=3) reports +10 BAB, NOT hardcoded 3/4 (+7)!
        let mut guardian = Creature::new(ObjectId(0x7f00_0001));
        guardian.stats.rules.class_count = 1;
        guardian.stats.rules.classes[0].class = 3;
        guardian.stats.rules.classes[0].level = 10;
        assert_eq!(compute_creature_bab(&runner, &guardian, 0x7f00_0001), 10);

        // Cantina Brawler (0x10e): strictly +STR_mod on unarmed strikes only (0 when armed).
        assert_eq!(cantina_brawler_extra_str_damage(true, true, 3), 3);
        assert_eq!(cantina_brawler_extra_str_damage(true, false, 3), 0);
        assert_eq!(cantina_brawler_extra_str_damage(true, true, -1), 0);
    }
}
