// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.
// SPDX-License-Identifier: LicenseRef-Proprietary

//! Deterministic dialectical ideological battle engine.
//!
//! Models structured worldview duels between a protagonist's [`ThoughtCabinet`]
//! and an adversary's [`OpponentCreed`]. Callers supply explicit [`ClashRoll`]
//! inputs (such as a d20 roll or fixed test threshold) with zero hidden randomness.
//!
//! Pressing a well-matched internalized philosophy cracks the adversary's creed
//! pillars; pressing a half-formed, contradictory, or counter-resonating belief lets
//! the adversary counter-strike the player's Conviction, risking a [`ShatteredWillEffect`]
//! that makes the ensuing physical battle harder.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::cabinet::{ThoughtCabinet, ThoughtState, is_valid_ascii_text, is_valid_identifier};
use crate::shattered_will::{ShatteredWillEffect, ShatteredWillProfile, ShatteredWillSeverity};

/// Default round ceiling before an unresolved duel ends in a `Stalemate`.
pub const DEFAULT_MAX_CLASH_ROUNDS: u32 = 12;
/// Minimum allowed pillar difficulty.
pub const MIN_PILLAR_DIFFICULTY: i32 = 1;
/// Maximum allowed pillar difficulty.
pub const MAX_PILLAR_DIFFICULTY: i32 = 50;
/// Minimum allowed opponent attack pressure.
pub const MIN_ATTACK_PRESSURE: i32 = 1;
/// Maximum allowed opponent attack pressure.
pub const MAX_ATTACK_PRESSURE: i32 = 20;

/// Error returned when constructing or stepping an [`IdeologicalClash`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClashError {
    /// Creed or pillar failed validation.
    InvalidCreed(String),
    /// Registry already holds an adversary creed with this ID.
    DuplicateOpponent(String),
    /// Duel has already reached a final verdict.
    ClashAlreadyConcluded,
    /// Target pillar index is out of bounds.
    InvalidPillarIndex { pillar_idx: usize, pillar_count: usize },
    /// Target pillar is already broken (`resolve == 0`).
    PillarAlreadyBroken { pillar_idx: usize },
    /// Requested thought is unknown, undiscovered, or repudiated.
    ThoughtUnavailable(String),
}

impl fmt::Display for ClashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCreed(msg) => write!(f, "invalid opponent creed: {msg}"),
            Self::DuplicateOpponent(id) => write!(f, "duplicate opponent creed id: '{id}'"),
            Self::ClashAlreadyConcluded => write!(f, "ideological clash has already concluded"),
            Self::InvalidPillarIndex {
                pillar_idx,
                pillar_count,
            } => write!(
                f,
                "invalid pillar index {pillar_idx} (pillar count {pillar_count})"
            ),
            Self::PillarAlreadyBroken { pillar_idx } => {
                write!(f, "creed pillar {pillar_idx} is already broken")
            }
            Self::ThoughtUnavailable(id) => {
                write!(f, "thought '{id}' is not available to press in this clash")
            }
        }
    }
}

impl std::error::Error for ClashError {}

/// One ideological tenet upholding an adversary's worldview.
#[derive(Debug, Clone, PartialEq)]
pub struct CreedPillar {
    pub id: String,
    pub title: String,
    pub max_resolve: i32,
    pub weakness_tags: Vec<String>,
    pub counter_tags: Vec<String>,
    pub base_difficulty: i32,
}

impl CreedPillar {
    /// Constructs a creed pillar with empty tag lists.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        max_resolve: i32,
        base_difficulty: i32,
    ) -> Result<Self, ClashError> {
        let pillar = Self {
            id: id.into(),
            title: title.into(),
            max_resolve,
            weakness_tags: Vec::new(),
            counter_tags: Vec::new(),
            base_difficulty,
        };
        pillar.validate()?;
        Ok(pillar)
    }

    /// Assigns philosophy or evidence tags that crack this pillar.
    pub fn with_weakness_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.weakness_tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Assigns tags that resonate with the adversary's dogma and trigger a backfire.
    pub fn with_counter_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.counter_tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Validates pure-ASCII bounds, positive resolve, and non-overlapping tags.
    pub fn validate(&self) -> Result<(), ClashError> {
        if !is_valid_identifier(&self.id) {
            return Err(ClashError::InvalidCreed(format!(
                "invalid pillar id '{}'",
                self.id
            )));
        }
        if self.title.trim().is_empty() || !is_valid_ascii_text(&self.title) {
            return Err(ClashError::InvalidCreed(format!(
                "pillar '{}' title must be non-empty pure ASCII",
                self.id
            )));
        }
        if self.max_resolve <= 0 || self.max_resolve > 200 {
            return Err(ClashError::InvalidCreed(format!(
                "pillar '{}' max_resolve must be in 1..=200",
                self.id
            )));
        }
        if !(MIN_PILLAR_DIFFICULTY..=MAX_PILLAR_DIFFICULTY).contains(&self.base_difficulty) {
            return Err(ClashError::InvalidCreed(format!(
                "pillar '{}' base_difficulty must be in {MIN_PILLAR_DIFFICULTY}..={MAX_PILLAR_DIFFICULTY}",
                self.id
            )));
        }
        let mut weak_lower = BTreeSet::new();
        for tag in &self.weakness_tags {
            if !is_valid_identifier(tag) {
                return Err(ClashError::InvalidCreed(format!(
                    "pillar '{}' has invalid weakness tag '{tag}'",
                    self.id
                )));
            }
            weak_lower.insert(tag.to_ascii_lowercase());
        }
        for tag in &self.counter_tags {
            if !is_valid_identifier(tag) {
                return Err(ClashError::InvalidCreed(format!(
                    "pillar '{}' has invalid counter tag '{tag}'",
                    self.id
                )));
            }
            if weak_lower.contains(&tag.to_ascii_lowercase()) {
                return Err(ClashError::InvalidCreed(format!(
                    "pillar '{}' lists '{tag}' as both weakness and counter",
                    self.id
                )));
            }
        }
        Ok(())
    }
}

/// Complete ideological profile of an adversary.
#[derive(Debug, Clone, PartialEq)]
pub struct OpponentCreed {
    pub opponent_id: String,
    pub creed_name: String,
    pub pillars: Vec<CreedPillar>,
    pub base_attack_pressure: i32,
    pub shattered_will_profile: ShatteredWillProfile,
}

impl OpponentCreed {
    /// Constructs and validates an adversary creed.
    pub fn new(
        opponent_id: impl Into<String>,
        creed_name: impl Into<String>,
        pillars: Vec<CreedPillar>,
        base_attack_pressure: i32,
        shattered_will_profile: ShatteredWillProfile,
    ) -> Result<Self, ClashError> {
        let creed = Self {
            opponent_id: opponent_id.into(),
            creed_name: creed_name.into(),
            pillars,
            base_attack_pressure,
            shattered_will_profile: shattered_will_profile.sanitized(),
        };
        creed.validate()?;
        Ok(creed)
    }

    /// Validates all identifiers, pillar definitions, uniqueness, and bounds.
    pub fn validate(&self) -> Result<(), ClashError> {
        if !is_valid_identifier(&self.opponent_id) {
            return Err(ClashError::InvalidCreed(format!(
                "invalid opponent_id '{}'",
                self.opponent_id
            )));
        }
        if self.creed_name.trim().is_empty() || !is_valid_ascii_text(&self.creed_name) {
            return Err(ClashError::InvalidCreed(format!(
                "creed_name for '{}' must be non-empty pure ASCII",
                self.opponent_id
            )));
        }
        if self.pillars.is_empty() {
            return Err(ClashError::InvalidCreed(format!(
                "opponent '{}' must declare at least one pillar",
                self.opponent_id
            )));
        }
        if !(MIN_ATTACK_PRESSURE..=MAX_ATTACK_PRESSURE).contains(&self.base_attack_pressure) {
            return Err(ClashError::InvalidCreed(format!(
                "opponent '{}' base_attack_pressure must be in {MIN_ATTACK_PRESSURE}..={MAX_ATTACK_PRESSURE}",
                self.opponent_id
            )));
        }
        let mut seen_ids = BTreeSet::new();
        for pillar in &self.pillars {
            pillar.validate()?;
            if !seen_ids.insert(pillar.id.clone()) {
                return Err(ClashError::InvalidCreed(format!(
                    "duplicate pillar id '{}' on opponent '{}'",
                    pillar.id, self.opponent_id
                )));
            }
        }
        Ok(())
    }
}

/// Deterministic registry of campaign and postgame adversary creeds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpponentCreedRegistry {
    creeds: BTreeMap<String, OpponentCreed>,
}

impl OpponentCreedRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates and registers a new adversary creed.
    pub fn register(&mut self, mut creed: OpponentCreed) -> Result<(), ClashError> {
        creed.validate()?;
        creed.shattered_will_profile = creed.shattered_will_profile.sanitized();
        if self.creeds.contains_key(&creed.opponent_id) {
            return Err(ClashError::DuplicateOpponent(creed.opponent_id));
        }
        self.creeds.insert(creed.opponent_id.clone(), creed);
        Ok(())
    }

    /// Looks up a registered creed by `opponent_id`.
    pub fn get(&self, opponent_id: &str) -> Option<&OpponentCreed> {
        self.creeds.get(opponent_id)
    }

    /// Returns the number of registered adversary creeds.
    pub fn len(&self) -> usize {
        self.creeds.len()
    }

    /// Returns `true` when no creeds are registered.
    pub fn is_empty(&self) -> bool {
        self.creeds.is_empty()
    }

    /// Iterates over registered creeds in deterministic ID order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &OpponentCreed)> {
        self.creeds.iter().map(|(k, v)| (k.as_str(), v))
    }
}

/// Player tactical action during a single round of an ideological clash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClashMove {
    /// Press a thought from the cabinet against one intact opponent pillar.
    PressPhilosophy {
        thought_id: String,
        pillar_idx: usize,
        skill_bonus: i32,
        evidence_tags: Vec<String>,
    },
    /// Cross-examine one intact pillar directly with world-gathered evidence tags.
    ExposeContradiction {
        pillar_idx: usize,
        evidence_tags: Vec<String>,
        skill_bonus: i32,
    },
    /// Brace mentally to steady Conviction and blunt the next counter-strike.
    HoldFast { will_bonus: i32 },
    /// Voluntarily concede the ideological argument.
    Concede,
}

/// Explicit caller-provided roll inputs for deterministic resolution (zero hidden RNG).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClashRoll {
    /// Player check roll (for example, a d20 value in `1..=20` or deterministic test value).
    pub roll_value: i32,
    /// Opponent rebuttal roll (neutral midpoint is `10`).
    pub opponent_rebuttal_roll: i32,
}

impl ClashRoll {
    /// Constructs explicit player and opponent roll values (clamped to `-100..=100`).
    pub const fn new(roll_value: i32, opponent_rebuttal_roll: i32) -> Self {
        Self {
            roll_value,
            opponent_rebuttal_roll,
        }
    }

    /// Constructs a deterministic roll with neutral (`10`) opponent rebuttal variance.
    pub const fn deterministic(roll_value: i32) -> Self {
        Self {
            roll_value,
            opponent_rebuttal_roll: 10,
        }
    }
}

/// Audit record of one resolved round in an ideological clash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClashRoundRecord {
    pub round: u32,
    pub action_summary: String,
    pub pillar_idx: Option<usize>,
    pub pillar_damage: i32,
    pub pillar_broken: bool,
    pub player_conviction_delta: i32,
    pub backfired: bool,
    pub dissonance_exploited: bool,
    pub player_conviction_after: i32,
    pub pillars_remaining_after: usize,
}

/// Final outcome of an [`IdeologicalClash`].
#[derive(Debug, Clone, PartialEq)]
pub enum ClashVerdict {
    /// Every opponent pillar was broken while the player's Conviction held.
    IdeologicalVictory {
        pillars_broken: usize,
        redemption_eligible: bool,
        conviction_remaining: i32,
    },
    /// Duel ended without shattering all pillars or collapsing player Conviction.
    Stalemate {
        pillars_broken: usize,
        conviction_remaining: i32,
    },
    /// Player Conviction collapsed or conceded, inflicting a combat-hardening debuff.
    ShatteredWill {
        effect: ShatteredWillEffect,
        shattered_pillar_id: String,
    },
}

/// Stateful, deterministic ideological clash runner.
#[derive(Debug, Clone, PartialEq)]
pub struct IdeologicalClash {
    creed: OpponentCreed,
    pillar_resolve: Vec<i32>,
    max_conviction: i32,
    player_conviction: i32,
    dissonance_vulnerability: usize,
    round: u32,
    max_rounds: u32,
    guard_bonus_next_turn: i32,
    last_countering_pillar_idx: usize,
    history: Vec<ClashRoundRecord>,
    verdict: Option<ClashVerdict>,
}

impl IdeologicalClash {
    /// Starts a new ideological clash seeded from `cabinet` and `base_will_wisdom`.
    pub fn start(
        creed: OpponentCreed,
        cabinet: &ThoughtCabinet,
        base_will_wisdom: i32,
    ) -> Result<Self, ClashError> {
        Self::start_with_round_limit(creed, cabinet, base_will_wisdom, DEFAULT_MAX_CLASH_ROUNDS)
    }

    /// Starts a new ideological clash with an explicit round limit before `Stalemate`.
    pub fn start_with_round_limit(
        mut creed: OpponentCreed,
        cabinet: &ThoughtCabinet,
        base_will_wisdom: i32,
        max_rounds: u32,
    ) -> Result<Self, ClashError> {
        creed.validate()?;
        creed.shattered_will_profile = creed.shattered_will_profile.sanitized();
        let seed_conviction = cabinet.clash_conviction_seed(base_will_wisdom);
        let pillar_resolve: Vec<i32> = creed.pillars.iter().map(|p| p.max_resolve).collect();
        let dissonance_vulnerability = cabinet.active_dissonance().vulnerability_count;

        Ok(Self {
            creed,
            pillar_resolve,
            max_conviction: seed_conviction,
            player_conviction: seed_conviction,
            dissonance_vulnerability,
            round: 0,
            max_rounds: max_rounds.max(1),
            guard_bonus_next_turn: 0,
            last_countering_pillar_idx: 0,
            history: Vec::new(),
            verdict: None,
        })
    }

    /// Returns the adversary creed for this duel.
    pub fn creed(&self) -> &OpponentCreed {
        &self.creed
    }

    /// Returns the player's current Conviction.
    pub const fn player_conviction(&self) -> i32 {
        self.player_conviction
    }

    /// Returns the player's starting/maximum Conviction for this duel.
    pub const fn max_conviction(&self) -> i32 {
        self.max_conviction
    }

    /// Returns current remaining resolve for each opponent pillar.
    pub fn pillar_resolve(&self) -> &[i32] {
        &self.pillar_resolve
    }

    /// Returns the number of opponent pillars still standing (`resolve > 0`).
    pub fn pillars_remaining(&self) -> usize {
        self.pillar_resolve.iter().filter(|&&r| r > 0).count()
    }

    /// Returns the number of opponent pillars shattered so far.
    pub fn pillars_broken(&self) -> usize {
        self.pillar_resolve.len().saturating_sub(self.pillars_remaining())
    }

    /// Returns the number of rounds resolved so far.
    pub const fn round(&self) -> u32 {
        self.round
    }

    /// Returns the full round-by-round history.
    pub fn history(&self) -> &[ClashRoundRecord] {
        &self.history
    }

    /// Returns the final verdict once concluded, or `None` while still active.
    pub fn verdict(&self) -> Option<&ClashVerdict> {
        self.verdict.as_ref()
    }

    /// Resolves one player move deterministically against the adversary creed.
    ///
    /// Returns the round audit record and `Some(ClashVerdict)` if this round ended the duel.
    pub fn apply_move(
        &mut self,
        mv: ClashMove,
        cabinet: &ThoughtCabinet,
        roll: ClashRoll,
    ) -> Result<(ClashRoundRecord, Option<ClashVerdict>), ClashError> {
        if self.verdict.is_some() {
            return Err(ClashError::ClashAlreadyConcluded);
        }

        let clean_roll = ClashRoll::new(
            roll.roll_value.clamp(-100, 100),
            roll.opponent_rebuttal_roll.clamp(-100, 100),
        );

        let guard = self.guard_bonus_next_turn;
        self.guard_bonus_next_turn = 0;

        let next_round = self.round.saturating_add(1);
        let cabinet_mods = cabinet.effective_modifiers();
        let dissonance = cabinet.active_dissonance();
        self.dissonance_vulnerability = dissonance.vulnerability_count;

        let mut pillar_idx_opt: Option<usize> = None;
        let mut pillar_damage: i32 = 0;
        let mut pillar_broken = false;
        let mut conviction_delta: i32 = 0;
        let mut backfired = false;
        let mut dissonance_exploited = false;
        let action_summary: String;

        match mv {
            ClashMove::PressPhilosophy {
                thought_id,
                pillar_idx,
                skill_bonus,
                evidence_tags,
            } => {
                self.validate_intact_pillar(pillar_idx)?;
                pillar_idx_opt = Some(pillar_idx);

                let thought_state = cabinet.state(&thought_id);
                let Some(def) = cabinet.definition(&thought_id) else {
                    return Err(ClashError::ThoughtUnavailable(thought_id));
                };
                let internalized = match thought_state {
                    Some(ThoughtState::Internalized) => true,
                    Some(ThoughtState::Sparked | ThoughtState::Internalizing { .. }) => false,
                    Some(ThoughtState::Repudiated) | None => {
                        return Err(ClashError::ThoughtUnavailable(thought_id));
                    }
                };

                let pillar = &self.creed.pillars[pillar_idx];
                // Weakness leverage from a philosophy's tags requires full internalization;
                // counter-tag backfire applies even if the philosophy is only half-formed.
                let mut weakness_source_tags: Vec<&str> = Vec::new();
                let mut counter_source_tags: Vec<&str> = Vec::new();
                for tag in &def.dialogue_tags {
                    counter_source_tags.push(tag.as_str());
                    if internalized {
                        weakness_source_tags.push(tag.as_str());
                    }
                }
                for tag in &evidence_tags {
                    weakness_source_tags.push(tag.as_str());
                    counter_source_tags.push(tag.as_str());
                }
                counter_source_tags.push(def.id.as_str());
                if internalized {
                    weakness_source_tags.push(def.id.as_str());
                }

                let weak_matches = count_tag_matches(&weakness_source_tags, &pillar.weakness_tags);
                let counter_matches = count_tag_matches(&counter_source_tags, &pillar.counter_tags);
                backfired = counter_matches > 0;
                dissonance_exploited = dissonance.involves_thought(def.id.as_str());

                let clamped_skill = skill_bonus.clamp(-20, 20);
                let mental_edge = cabinet_mods
                    .insight_bonus
                    .max(cabinet_mods.presence_bonus)
                    .clamp(-6, 6);
                let weak_bonus = weak_matches.saturating_mul(4);
                let counter_penalty = counter_matches.saturating_mul(5);
                let half_formed_penalty = if internalized { 0 } else { 4 };
                let dissonance_penalty = if dissonance_exploited { 3 } else { 0 };

                let total_check = clean_roll
                    .roll_value
                    .saturating_add(clamped_skill)
                    .saturating_add(mental_edge)
                    .saturating_add(weak_bonus)
                    .saturating_sub(counter_penalty)
                    .saturating_sub(half_formed_penalty)
                    .saturating_sub(dissonance_penalty);

                let rebuttal_shift = (clean_roll.opponent_rebuttal_roll - 10) / 3;
                let threshold = pillar
                    .base_difficulty
                    .saturating_add(rebuttal_shift)
                    .clamp(1, 60);

                if !backfired && total_check >= threshold {
                    let margin = total_check.saturating_sub(threshold);
                    let raw_dmg = 3i32
                        .saturating_add(margin / 3)
                        .clamp(2, 12)
                        .saturating_add(weak_matches.saturating_mul(3));
                    pillar_damage = if internalized {
                        raw_dmg
                    } else {
                        (raw_dmg / 2).max(1)
                    };
                    let rem = self.pillar_resolve[pillar_idx].saturating_sub(pillar_damage).max(0);
                    self.pillar_resolve[pillar_idx] = rem;
                    pillar_broken = rem == 0;

                    if !pillar_broken && (!internalized || dissonance_exploited) {
                        let chip = (if !internalized { 2 } else { 0 }
                            + if dissonance_exploited { 2 } else { 0 }
                            - guard.min(2))
                        .max(1);
                        conviction_delta = -chip;
                        self.last_countering_pillar_idx = pillar_idx;
                    }
                    action_summary = format!(
                        "Press '{}' vs '{}' ({} vs DC {})",
                        def.id, pillar.id, total_check, threshold
                    );
                } else {
                    let deficit = threshold.saturating_sub(total_check).max(0);
                    let counter_strike = self
                        .creed
                        .base_attack_pressure
                        .saturating_add((deficit / 4).min(4))
                        .saturating_add(if backfired {
                            3 + counter_matches.saturating_mul(2)
                        } else {
                            0
                        })
                        .saturating_add(if !internalized { 2 } else { 0 })
                        .saturating_add(if dissonance_exploited { 2 } else { 0 })
                        .saturating_sub(guard)
                        .max(1);
                    conviction_delta = -counter_strike;
                    self.last_countering_pillar_idx = pillar_idx;
                    action_summary = format!(
                        "Rebutted '{}' vs '{}' ({} vs DC {})",
                        def.id, pillar.id, total_check, threshold
                    );
                }
            }
            ClashMove::ExposeContradiction {
                pillar_idx,
                evidence_tags,
                skill_bonus,
            } => {
                self.validate_intact_pillar(pillar_idx)?;
                pillar_idx_opt = Some(pillar_idx);

                let pillar = &self.creed.pillars[pillar_idx];
                let internalized_tags = cabinet.dialogue_tags();
                let mut combined_tags: Vec<&str> =
                    evidence_tags.iter().map(String::as_str).collect();
                for tag in &internalized_tags {
                    combined_tags.push(tag.as_str());
                }

                let weak_matches = count_tag_matches(&combined_tags, &pillar.weakness_tags);
                let counter_matches = count_tag_matches(&combined_tags, &pillar.counter_tags);
                backfired = counter_matches > 0 && weak_matches == 0;
                dissonance_exploited = dissonance.has_dissonance();

                let clamped_skill = skill_bonus.clamp(-20, 20);
                let intellect_edge = cabinet_mods.intellect_bonus.clamp(-6, 6);
                let weak_bonus = weak_matches.saturating_mul(3);
                let counter_penalty = if backfired { 3 } else { 0 };
                let dissonance_penalty = if dissonance_exploited { 1 } else { 0 };

                let total_check = clean_roll
                    .roll_value
                    .saturating_add(clamped_skill)
                    .saturating_add(intellect_edge)
                    .saturating_add(weak_bonus)
                    .saturating_sub(counter_penalty)
                    .saturating_sub(dissonance_penalty);

                let rebuttal_shift = (clean_roll.opponent_rebuttal_roll - 10) / 3;
                let threshold = pillar
                    .base_difficulty
                    .saturating_add(rebuttal_shift)
                    .clamp(1, 60);

                if !backfired && total_check >= threshold {
                    let margin = total_check.saturating_sub(threshold);
                    let base_dmg = if weak_matches > 0 || margin >= 4 {
                        3i32.saturating_add(margin / 3).clamp(2, 10)
                    } else {
                        1
                    };
                    pillar_damage = base_dmg.saturating_add(weak_matches.saturating_mul(2));
                    let rem = self.pillar_resolve[pillar_idx].saturating_sub(pillar_damage).max(0);
                    self.pillar_resolve[pillar_idx] = rem;
                    pillar_broken = rem == 0;
                    action_summary = format!(
                        "Expose '{}' ({} vs DC {})",
                        pillar.id, total_check, threshold
                    );
                } else {
                    let deficit = threshold.saturating_sub(total_check).max(0);
                    let counter_strike = self
                        .creed
                        .base_attack_pressure
                        .saturating_add((deficit / 5).min(3))
                        .saturating_add(if backfired { 2 } else { 0 })
                        .saturating_add(if dissonance_exploited { 1 } else { 0 })
                        .saturating_sub(guard)
                        .max(1);
                    conviction_delta = -counter_strike;
                    self.last_countering_pillar_idx = pillar_idx;
                    action_summary = format!(
                        "Exposure failed on '{}' ({} vs DC {})",
                        pillar.id, total_check, threshold
                    );
                }
            }
            ClashMove::HoldFast { will_bonus } => {
                let clamped_will = will_bonus.clamp(-10, 20);
                let base_recover = 2i32
                    .saturating_add(clamped_will.max(0) / 2)
                    .saturating_add(cabinet_mods.resolve_bonus.max(0) / 2)
                    .clamp(1, 6);
                let dampened = base_recover
                    .saturating_sub(self.dissonance_vulnerability.min(4) as i32)
                    .max(1);
                // Ambient opponent pressure prevents infinite zero-risk stalling on low rolls.
                let attrition = if clean_roll.roll_value < 8 { 2 } else { 0 };
                let net_gain = dampened.saturating_sub(attrition);
                let headroom = self.max_conviction.saturating_sub(self.player_conviction);
                conviction_delta = net_gain.min(headroom);
                self.guard_bonus_next_turn = 3;
                if attrition > 0 {
                    self.last_countering_pillar_idx = self.first_intact_pillar_idx();
                }
                action_summary = format!("Hold fast (delta {conviction_delta:+}, guard +3)");
            }
            ClashMove::Concede => {
                let drop = self.player_conviction;
                conviction_delta = -drop;
                self.last_countering_pillar_idx = self.first_intact_pillar_idx();
                action_summary = "Conceded ideological clash".to_string();
            }
        }

        self.round = next_round;
        self.player_conviction = self
            .player_conviction
            .saturating_add(conviction_delta)
            .clamp(0, self.max_conviction);

        let pillars_remaining_after = self.pillars_remaining();
        let record = ClashRoundRecord {
            round: self.round,
            action_summary,
            pillar_idx: pillar_idx_opt,
            pillar_damage,
            pillar_broken,
            player_conviction_delta: conviction_delta,
            backfired,
            dissonance_exploited,
            player_conviction_after: self.player_conviction,
            pillars_remaining_after,
        };
        self.history.push(record.clone());

        let concluded = self.evaluate_verdict();
        Ok((record, concluded))
    }

    /// Ends an active duel prematurely in a [`ClashVerdict::Stalemate`] (for example,
    /// when external combat interrupts the exchange).
    pub fn conclude_stalemate(&mut self) -> Result<ClashVerdict, ClashError> {
        if self.verdict.is_some() {
            return Err(ClashError::ClashAlreadyConcluded);
        }
        let verdict = ClashVerdict::Stalemate {
            pillars_broken: self.pillars_broken(),
            conviction_remaining: self.player_conviction,
        };
        self.verdict = Some(verdict.clone());
        Ok(verdict)
    }

    fn validate_intact_pillar(&self, pillar_idx: usize) -> Result<(), ClashError> {
        if pillar_idx >= self.pillar_resolve.len() {
            return Err(ClashError::InvalidPillarIndex {
                pillar_idx,
                pillar_count: self.pillar_resolve.len(),
            });
        }
        if self.pillar_resolve[pillar_idx] <= 0 {
            return Err(ClashError::PillarAlreadyBroken { pillar_idx });
        }
        Ok(())
    }

    fn first_intact_pillar_idx(&self) -> usize {
        self.pillar_resolve
            .iter()
            .position(|&r| r > 0)
            .unwrap_or(0)
    }

    fn evaluate_verdict(&mut self) -> Option<ClashVerdict> {
        let total = self.pillar_resolve.len();
        let broken = self.pillars_broken();

        let verdict = if broken == total {
            Some(ClashVerdict::IdeologicalVictory {
                pillars_broken: broken,
                redemption_eligible: true,
                conviction_remaining: self.player_conviction,
            })
        } else if self.player_conviction <= 0 {
            let severity = severity_for_progress(broken, total);
            let pillar_idx = self
                .last_countering_pillar_idx
                .min(self.creed.pillars.len().saturating_sub(1));
            let shattered_pillar_id = self.creed.pillars[pillar_idx].id.clone();
            let effect = self
                .creed
                .shattered_will_profile
                .resolve_effect(severity, shattered_pillar_id.clone());
            Some(ClashVerdict::ShatteredWill {
                effect,
                shattered_pillar_id,
            })
        } else if self.round >= self.max_rounds {
            Some(ClashVerdict::Stalemate {
                pillars_broken: broken,
                conviction_remaining: self.player_conviction,
            })
        } else {
            None
        };

        if let Some(v) = verdict {
            self.verdict = Some(v.clone());
            Some(v)
        } else {
            None
        }
    }
}

fn severity_for_progress(pillars_broken: usize, total_pillars: usize) -> ShatteredWillSeverity {
    if pillars_broken == 0 {
        ShatteredWillSeverity::Shattered
    } else if pillars_broken.saturating_mul(2) >= total_pillars {
        ShatteredWillSeverity::Shaken
    } else {
        ShatteredWillSeverity::Fractured
    }
}

fn count_tag_matches(provided: &[&str], target_tags: &[String]) -> i32 {
    let mut matched = BTreeSet::new();
    for target in target_tags {
        if provided.iter().any(|p| p.eq_ignore_ascii_case(target)) {
            matched.insert(target.to_ascii_lowercase());
        }
    }
    matched.len().min(4) as i32
}
