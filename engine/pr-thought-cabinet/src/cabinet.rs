// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.
// SPDX-License-Identifier: LicenseRef-Proprietary

//! Game-agnostic thought processing engine.
//!
//! Tracks philosophies from initial discovery (`Sparked`) through active mental
//! wrestling (`Internalizing`, carrying temporary trade-off modifiers) into permanent
//! conviction (`Internalized`, unlocking dialogue tags, long-term boons, synergy
//! bonuses, and ideological clash leverage) or deliberate rejection (`Repudiated`,
//! freeing a slot at a bounded mental-strain cost so players cannot trivially hot-swap
//! worldviews before every confrontation).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Maximum ASCII byte length for thought IDs and dialogue tags.
pub const MAX_ID_LEN: usize = 32;
/// Default starting thought slot capacity.
pub const DEFAULT_BASE_SLOTS: usize = 3;
/// Default maximum unlockable thought slot capacity.
pub const DEFAULT_MAX_SLOTS: usize = 6;
/// Hard ceiling on cabinet slot capacity.
pub const HARD_MAX_SLOTS: usize = 12;
/// Minimum valid required progress for internalizing a thought.
pub const MIN_REQUIRED_PROGRESS: f32 = 1.0;
/// Maximum valid required progress for internalizing a thought (keeps millipoints u32-safe).
pub const MAX_REQUIRED_PROGRESS: f32 = 1_000_000.0;

/// Minimum bound on any aggregated integer stat modifier.
pub const STAT_MOD_MIN: i32 = -20;
/// Maximum bound on any aggregated integer stat modifier.
pub const STAT_MOD_MAX: i32 = 20;
/// Minimum bound on aggregated resource regeneration delta.
pub const REGEN_DELTA_MIN: f32 = -0.50;
/// Maximum bound on aggregated resource regeneration delta.
pub const REGEN_DELTA_MAX: f32 = 0.50;
/// Maximum accumulated repudiation strain.
pub const MAX_REPUDIATION_STRAIN: i32 = 20;
/// Minimum starting conviction floor returned by [`ThoughtCabinet::clash_conviction_seed`].
pub const MIN_CLASH_CONVICTION: i32 = 4;
/// Maximum starting conviction ceiling returned by [`ThoughtCabinet::clash_conviction_seed`].
pub const MAX_CLASH_CONVICTION: i32 = 60;

/// Compact wire format version prefix.
const COMPACT_VERSION_TAG: &str = "TC1";

/// Validates that an identifier or dialogue tag is non-empty pure ASCII (`<= 32` bytes)
/// composed strictly of `[A-Za-z0-9_-]`.
pub fn is_valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Validates that display prose is pure 7-bit ASCII without control characters
/// (newlines and spaces are permitted).
pub fn is_valid_ascii_text(value: &str) -> bool {
    value
        .bytes()
        .all(|b| (0x20..=0x7E).contains(&b) || b == b'\n')
}

/// Static thought identifier wrapper for compile-time constants and lookup tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThoughtId(pub &'static str);

impl ThoughtId {
    /// Returns the underlying string slice.
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// Returns `true` if this identifier satisfies pure-ASCII and `<= 32`-byte bounds.
    pub fn is_valid(self) -> bool {
        is_valid_identifier(self.0)
    }

    /// Converts this static identifier into a validated [`OwnedThoughtId`].
    pub fn to_owned_id(self) -> Result<OwnedThoughtId, CabinetError> {
        OwnedThoughtId::new(self.0)
    }
}

impl fmt::Display for ThoughtId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Validated owned thought identifier (pure ASCII `[A-Za-z0-9_-]`, `1..=32` bytes).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnedThoughtId(String);

impl OwnedThoughtId {
    /// Constructs a validated owned identifier.
    pub fn new(raw: impl Into<String>) -> Result<Self, CabinetError> {
        let value = raw.into();
        if !is_valid_identifier(&value) {
            return Err(CabinetError::InvalidIdentifier(value));
        }
        Ok(Self(value))
    }

    /// Borrows the underlying identifier string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<ThoughtId> for OwnedThoughtId {
    type Error = CabinetError;

    fn try_from(value: ThoughtId) -> Result<Self, Self::Error> {
        value.to_owned_id()
    }
}

impl PartialEq<str> for OwnedThoughtId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for OwnedThoughtId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<ThoughtId> for OwnedThoughtId {
    fn eq(&self, other: &ThoughtId) -> bool {
        self.0 == other.0
    }
}

impl fmt::Display for OwnedThoughtId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Error returned by [`ThoughtCabinet`] operations and compact deserialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CabinetError {
    /// Identifier or tag failed ASCII / length / character validation.
    InvalidIdentifier(String),
    /// Thought definition failed validation (non-ASCII text, bad threshold, self-conflict, etc.).
    InvalidDefinition(String),
    /// Cabinet slot configuration is invalid.
    InvalidSlotConfig { base_slots: usize, max_slots: usize },
    /// Referenced thought ID is not registered in the cabinet.
    UnknownThought(String),
    /// Attempted to register a duplicate thought definition.
    DuplicateDefinition(String),
    /// Thought is already known in the cabinet.
    AlreadyKnown(String),
    /// Thought was already repudiated and cannot be silently re-sparked.
    AlreadyRepudiated(String),
    /// Requested state transition is illegal for the thought's current state.
    InvalidStateTransition { id: String, reason: &'static str },
    /// No free cabinet slots remain.
    NoFreeSlots { used: usize, cap: usize },
    /// Cabinet has already unlocked its maximum slot capacity.
    SlotCapReached { max_slots: usize },
    /// Progress delta was negative, NaN, or infinite.
    InvalidProgressDelta,
    /// Compact save payload failed structural or semantic validation.
    MalformedEncoding(String),
}

impl fmt::Display for CabinetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentifier(v) => write!(f, "invalid thought identifier or tag: '{v}'"),
            Self::InvalidDefinition(msg) => write!(f, "invalid thought definition: {msg}"),
            Self::InvalidSlotConfig {
                base_slots,
                max_slots,
            } => write!(
                f,
                "invalid slot config: base_slots={base_slots}, max_slots={max_slots}"
            ),
            Self::UnknownThought(id) => write!(f, "unknown thought id: '{id}'"),
            Self::DuplicateDefinition(id) => write!(f, "duplicate thought definition: '{id}'"),
            Self::AlreadyKnown(id) => write!(f, "thought already known: '{id}'"),
            Self::AlreadyRepudiated(id) => write!(f, "thought already repudiated: '{id}'"),
            Self::InvalidStateTransition { id, reason } => {
                write!(f, "invalid state transition for '{id}': {reason}")
            }
            Self::NoFreeSlots { used, cap } => {
                write!(f, "no free thought slots ({used}/{cap} occupied)")
            }
            Self::SlotCapReached { max_slots } => {
                write!(f, "thought slot cap already reached ({max_slots})")
            }
            Self::InvalidProgressDelta => write!(f, "progress delta must be finite and >= 0.0"),
            Self::MalformedEncoding(msg) => write!(f, "malformed compact cabinet encoding: {msg}"),
        }
    }
}

impl std::error::Error for CabinetError {}

/// Game-agnostic RPG modifiers contributed while wrestling with or internalizing a thought.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StatModifiers {
    /// Mental fortitude / will-save adjustment.
    pub resolve_bonus: i32,
    /// Perceptive intuition / insight adjustment.
    pub insight_bonus: i32,
    /// Analytical intellect / deduction adjustment.
    pub intellect_bonus: i32,
    /// Social authority / persuasion presence adjustment.
    pub presence_bonus: i32,
    /// Combat posture / poise stability adjustment.
    pub poise_bonus: i32,
    /// Offensive strike accuracy / pressure adjustment.
    pub attack_bonus: i32,
    /// Defensive guard / evasion adjustment.
    pub defense_bonus: i32,
    /// Bonus or penalty to ideological clash conviction.
    pub clash_conviction_bonus: i32,
    /// Fractional adjustment to combat resource regeneration (e.g. `-0.10` or `+0.15`).
    pub resource_regen_delta: f32,
}

impl StatModifiers {
    /// Returns a strictly finite, bounded copy of these modifiers.
    pub fn sanitized(self) -> Self {
        let regen = if self.resource_regen_delta.is_finite() {
            self.resource_regen_delta
                .clamp(REGEN_DELTA_MIN, REGEN_DELTA_MAX)
        } else {
            0.0
        };
        Self {
            resolve_bonus: self.resolve_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            insight_bonus: self.insight_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            intellect_bonus: self.intellect_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            presence_bonus: self.presence_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            poise_bonus: self.poise_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            attack_bonus: self.attack_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            defense_bonus: self.defense_bonus.clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            clash_conviction_bonus: self
                .clash_conviction_bonus
                .clamp(STAT_MOD_MIN, STAT_MOD_MAX),
            resource_regen_delta: regen,
        }
    }

    /// Accumulates another modifier set using saturating integer addition and finite clamping.
    pub fn accumulate(&mut self, other: Self) {
        let rhs = other.sanitized();
        let lhs = self.sanitized();
        let combined_regen = lhs.resource_regen_delta + rhs.resource_regen_delta;
        *self = Self {
            resolve_bonus: lhs.resolve_bonus.saturating_add(rhs.resolve_bonus),
            insight_bonus: lhs.insight_bonus.saturating_add(rhs.insight_bonus),
            intellect_bonus: lhs.intellect_bonus.saturating_add(rhs.intellect_bonus),
            presence_bonus: lhs.presence_bonus.saturating_add(rhs.presence_bonus),
            poise_bonus: lhs.poise_bonus.saturating_add(rhs.poise_bonus),
            attack_bonus: lhs.attack_bonus.saturating_add(rhs.attack_bonus),
            defense_bonus: lhs.defense_bonus.saturating_add(rhs.defense_bonus),
            clash_conviction_bonus: lhs
                .clash_conviction_bonus
                .saturating_add(rhs.clash_conviction_bonus),
            resource_regen_delta: combined_regen,
        }
        .sanitized();
    }

    /// Returns `true` when every field is neutral (`0` / `0.0`).
    pub fn is_zero(&self) -> bool {
        self.resolve_bonus == 0
            && self.insight_bonus == 0
            && self.intellect_bonus == 0
            && self.presence_bonus == 0
            && self.poise_bonus == 0
            && self.attack_bonus == 0
            && self.defense_bonus == 0
            && self.clash_conviction_bonus == 0
            && self.resource_regen_delta == 0.0
    }
}

/// Lifecycle state of an individual thought inside the cabinet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThoughtState {
    /// Discovered through world experience; awaits a slot to begin processing.
    Sparked,
    /// Occupies a slot; actively wrestled with (wrestling modifiers apply).
    Internalizing { progress: f32, required: f32 },
    /// Permanently internalized; occupies a slot and grants conviction boons & dialogue tags.
    Internalized,
    /// Deliberately rejected; frees its slot and records repudiation strain.
    Repudiated,
}

impl ThoughtState {
    /// Returns `true` if this state currently occupies one cabinet slot.
    pub const fn occupies_slot(self) -> bool {
        matches!(self, Self::Internalizing { .. } | Self::Internalized)
    }

    /// Returns normalized completion progress in `[0.0, 1.0]`.
    pub fn completion_ratio(self) -> f32 {
        match self {
            Self::Sparked | Self::Repudiated => 0.0,
            Self::Internalized => 1.0,
            Self::Internalizing { progress, required } => {
                if !progress.is_finite() || !required.is_finite() || required <= 0.0 {
                    0.0
                } else {
                    (progress / required).clamp(0.0, 1.0)
                }
            }
        }
    }
}

/// Authoritative definition of a single philosophy or worldview.
#[derive(Debug, Clone, PartialEq)]
pub struct ThoughtDefinition {
    pub id: OwnedThoughtId,
    pub title: String,
    pub spark_summary: String,
    pub wrestling_summary: String,
    pub internalized_summary: String,
    pub required_progress: f32,
    pub wrestling_modifiers: StatModifiers,
    pub internalized_modifiers: StatModifiers,
    pub dialogue_tags: Vec<String>,
    pub contradicts: Vec<OwnedThoughtId>,
    pub synergizes_with: Vec<OwnedThoughtId>,
    pub repudiation_will_cost: i32,
}

impl ThoughtDefinition {
    /// Creates a minimal validated-ready thought definition with builder methods.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        required_progress: f32,
    ) -> Result<Self, CabinetError> {
        let owned_id = OwnedThoughtId::new(id)?;
        let def = Self {
            id: owned_id,
            title: title.into(),
            spark_summary: String::new(),
            wrestling_summary: String::new(),
            internalized_summary: String::new(),
            required_progress,
            wrestling_modifiers: StatModifiers::default(),
            internalized_modifiers: StatModifiers::default(),
            dialogue_tags: Vec::new(),
            contradicts: Vec::new(),
            synergizes_with: Vec::new(),
            repudiation_will_cost: 2,
        };
        def.validate()?;
        Ok(def)
    }

    /// Sets the pure-ASCII spark, wrestling, and internalized narrative summaries.
    pub fn with_summaries(
        mut self,
        spark: impl Into<String>,
        wrestling: impl Into<String>,
        internalized: impl Into<String>,
    ) -> Self {
        self.spark_summary = spark.into();
        self.wrestling_summary = wrestling.into();
        self.internalized_summary = internalized.into();
        self
    }

    /// Sets temporary modifiers active while wrestling with this thought.
    pub fn with_wrestling_modifiers(mut self, mods: StatModifiers) -> Self {
        self.wrestling_modifiers = mods.sanitized();
        self
    }

    /// Sets permanent modifiers granted once this thought is internalized.
    pub fn with_internalized_modifiers(mut self, mods: StatModifiers) -> Self {
        self.internalized_modifiers = mods.sanitized();
        self
    }

    /// Sets dialogue tags unlocked once this thought is internalized.
    pub fn with_dialogue_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.dialogue_tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Sets thought IDs that contradict this philosophy (triggering inner dissonance).
    pub fn with_contradicts<I, S>(mut self, ids: I) -> Result<Self, CabinetError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut parsed = Vec::new();
        for raw in ids {
            parsed.push(OwnedThoughtId::new(raw)?);
        }
        self.contradicts = parsed;
        Ok(self)
    }

    /// Sets thought IDs that synergize with this philosophy (granting cohesion bonuses).
    pub fn with_synergizes_with<I, S>(mut self, ids: I) -> Result<Self, CabinetError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut parsed = Vec::new();
        for raw in ids {
            parsed.push(OwnedThoughtId::new(raw)?);
        }
        self.synergizes_with = parsed;
        Ok(self)
    }

    /// Sets the will-strain cost paid when repudiating this thought after slotting it.
    pub fn with_repudiation_will_cost(mut self, cost: i32) -> Self {
        self.repudiation_will_cost = cost.clamp(0, MAX_REPUDIATION_STRAIN);
        self
    }

    /// Validates all ASCII, numeric, tag, and relationship invariants.
    pub fn validate(&self) -> Result<(), CabinetError> {
        if !is_valid_identifier(self.id.as_str()) {
            return Err(CabinetError::InvalidIdentifier(self.id.as_str().to_string()));
        }
        if self.title.trim().is_empty() || !is_valid_ascii_text(&self.title) {
            return Err(CabinetError::InvalidDefinition(format!(
                "title for '{}' must be non-empty pure ASCII",
                self.id
            )));
        }
        for (label, text) in [
            ("spark_summary", &self.spark_summary),
            ("wrestling_summary", &self.wrestling_summary),
            ("internalized_summary", &self.internalized_summary),
        ] {
            if !is_valid_ascii_text(text) {
                return Err(CabinetError::InvalidDefinition(format!(
                    "{label} for '{}' contains non-ASCII or control bytes",
                    self.id
                )));
            }
        }
        if !self.required_progress.is_finite()
            || self.required_progress < MIN_REQUIRED_PROGRESS
            || self.required_progress > MAX_REQUIRED_PROGRESS
        {
            return Err(CabinetError::InvalidDefinition(format!(
                "required_progress for '{}' must be finite in [{MIN_REQUIRED_PROGRESS}, {MAX_REQUIRED_PROGRESS}]",
                self.id
            )));
        }
        if self.repudiation_will_cost < 0 || self.repudiation_will_cost > MAX_REPUDIATION_STRAIN {
            return Err(CabinetError::InvalidDefinition(format!(
                "repudiation_will_cost for '{}' must be in [0, {MAX_REPUDIATION_STRAIN}]",
                self.id
            )));
        }
        for tag in &self.dialogue_tags {
            if !is_valid_identifier(tag) {
                return Err(CabinetError::InvalidIdentifier(tag.clone()));
            }
        }
        let mut contra_set = BTreeSet::new();
        for other in &self.contradicts {
            if other == &self.id {
                return Err(CabinetError::InvalidDefinition(format!(
                    "'{}' cannot contradict itself",
                    self.id
                )));
            }
            contra_set.insert(other.clone());
        }
        for other in &self.synergizes_with {
            if other == &self.id {
                return Err(CabinetError::InvalidDefinition(format!(
                    "'{}' cannot synergize with itself",
                    self.id
                )));
            }
            if contra_set.contains(other) {
                return Err(CabinetError::InvalidDefinition(format!(
                    "'{}' both contradicts and synergizes with '{}'",
                    self.id, other
                )));
            }
        }
        Ok(())
    }
}

/// Structured transition event emitted by [`ThoughtCabinet`] mutators.
#[derive(Debug, Clone, PartialEq)]
pub enum CabinetEvent {
    ThoughtSparked {
        id: OwnedThoughtId,
    },
    InternalizationStarted {
        id: OwnedThoughtId,
        required: f32,
    },
    InternalizationProgressed {
        id: OwnedThoughtId,
        progress: f32,
        required: f32,
    },
    ThoughtInternalized {
        id: OwnedThoughtId,
    },
    ThoughtRepudiated {
        id: OwnedThoughtId,
        will_cost_applied: i32,
        repudiation_strain_total: i32,
    },
    SlotUnlocked {
        new_slot_cap: usize,
    },
}

/// Single conflicting pair of active or internalized thoughts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DissonancePair {
    pub first: OwnedThoughtId,
    pub second: OwnedThoughtId,
    /// `true` when both thoughts are `Internalized`; `false` when at least one is `Internalizing`.
    pub both_internalized: bool,
}

/// Aggregated ideological dissonance telemetry across the cabinet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DissonanceReport {
    pub pairs: Vec<DissonancePair>,
    /// Negative conviction adjustment applied to ideological clashes (`<= 0`).
    pub clash_conviction_penalty: i32,
    /// Stat modifier penalties caused by carrying contradictory active beliefs.
    pub modifier_penalty: StatModifiers,
    /// Number of distinct hypocrisy vulnerabilities an opponent can exploit.
    pub vulnerability_count: usize,
}

impl DissonanceReport {
    /// Returns `true` when at least one contradictory pair is active.
    pub fn has_dissonance(&self) -> bool {
        !self.pairs.is_empty()
    }

    /// Returns `true` if `thought_id` participates in any active dissonance pair.
    pub fn involves_thought(&self, thought_id: &str) -> bool {
        self.pairs
            .iter()
            .any(|p| p.first == thought_id || p.second == thought_id)
    }
}

/// Core thought-processing cabinet managing slots, progression, synergies, dissonance,
/// dialogue tags, repudiation scars, and deterministic pure-ASCII save encoding.
#[derive(Debug, Clone, PartialEq)]
pub struct ThoughtCabinet {
    base_slots: usize,
    max_slots: usize,
    unlocked_slots: usize,
    definitions: BTreeMap<OwnedThoughtId, ThoughtDefinition>,
    states: BTreeMap<OwnedThoughtId, ThoughtState>,
    repudiation_strain: i32,
    repudiation_count: u32,
}

impl Default for ThoughtCabinet {
    fn default() -> Self {
        Self::with_default_slots()
    }
}

impl ThoughtCabinet {
    /// Creates a new cabinet with explicit base and maximum slot bounds.
    pub fn new(base_slots: usize, max_slots: usize) -> Result<Self, CabinetError> {
        if base_slots == 0 || max_slots < base_slots || max_slots > HARD_MAX_SLOTS {
            return Err(CabinetError::InvalidSlotConfig {
                base_slots,
                max_slots,
            });
        }
        Ok(Self {
            base_slots,
            max_slots,
            unlocked_slots: base_slots,
            definitions: BTreeMap::new(),
            states: BTreeMap::new(),
            repudiation_strain: 0,
            repudiation_count: 0,
        })
    }

    /// Creates a cabinet with the default 3 starting slots scaling up to 6 slots.
    pub fn with_default_slots() -> Self {
        Self {
            base_slots: DEFAULT_BASE_SLOTS,
            max_slots: DEFAULT_MAX_SLOTS,
            unlocked_slots: DEFAULT_BASE_SLOTS,
            definitions: BTreeMap::new(),
            states: BTreeMap::new(),
            repudiation_strain: 0,
            repudiation_count: 0,
        }
    }

    /// Registers a validated thought definition into the cabinet catalog.
    pub fn register_definition(&mut self, mut def: ThoughtDefinition) -> Result<(), CabinetError> {
        def.validate()?;
        def.wrestling_modifiers = def.wrestling_modifiers.sanitized();
        def.internalized_modifiers = def.internalized_modifiers.sanitized();
        if self.definitions.contains_key(&def.id) {
            return Err(CabinetError::DuplicateDefinition(def.id.as_str().to_string()));
        }
        self.definitions.insert(def.id.clone(), def);
        Ok(())
    }

    /// Returns a registered thought definition by ID.
    pub fn definition(&self, id: &str) -> Option<&ThoughtDefinition> {
        let key = OwnedThoughtId::new(id).ok()?;
        self.definitions.get(&key)
    }

    /// Iterates over all registered thought definitions in deterministic ID order.
    pub fn definitions(&self) -> impl Iterator<Item = &ThoughtDefinition> {
        self.definitions.values()
    }

    /// Returns the current lifecycle state of a thought, if discovered.
    pub fn state(&self, id: &str) -> Option<ThoughtState> {
        let key = OwnedThoughtId::new(id).ok()?;
        self.states.get(&key).copied()
    }

    /// Iterates over all discovered thought states in deterministic ID order.
    pub fn states(&self) -> impl Iterator<Item = (&OwnedThoughtId, ThoughtState)> {
        self.states.iter().map(|(id, st)| (id, *st))
    }

    /// Returns `true` if the thought is currently `Internalized`.
    pub fn is_internalized(&self, id: &str) -> bool {
        matches!(self.state(id), Some(ThoughtState::Internalized))
    }

    /// Returns the starting slot baseline.
    pub const fn base_slots(&self) -> usize {
        self.base_slots
    }

    /// Returns the currently unlocked slot cap.
    pub const fn slot_cap(&self) -> usize {
        self.unlocked_slots
    }

    /// Returns the maximum unlockable slot cap.
    pub const fn max_slots(&self) -> usize {
        self.max_slots
    }

    /// Returns the number of slots currently occupied (`Internalizing` + `Internalized`).
    pub fn used_slots(&self) -> usize {
        self.states
            .values()
            .filter(|st| st.occupies_slot())
            .count()
    }

    /// Returns the number of open slots available for new thoughts.
    pub fn free_slots(&self) -> usize {
        self.unlocked_slots.saturating_sub(self.used_slots())
    }

    /// Unlocks one additional cabinet slot up to `max_slots`.
    pub fn unlock_slot(&mut self) -> Result<CabinetEvent, CabinetError> {
        if self.unlocked_slots >= self.max_slots {
            return Err(CabinetError::SlotCapReached {
                max_slots: self.max_slots,
            });
        }
        self.unlocked_slots += 1;
        Ok(CabinetEvent::SlotUnlocked {
            new_slot_cap: self.unlocked_slots,
        })
    }

    /// Records discovery of a registered thought in the `Sparked` state.
    pub fn spark(&mut self, id: &str) -> Result<CabinetEvent, CabinetError> {
        let key = self.lookup_registered_id(id)?;
        match self.states.get(&key) {
            None => {
                self.states.insert(key.clone(), ThoughtState::Sparked);
                Ok(CabinetEvent::ThoughtSparked { id: key })
            }
            Some(ThoughtState::Repudiated) => Err(CabinetError::AlreadyRepudiated(id.to_string())),
            Some(_) => Err(CabinetError::AlreadyKnown(id.to_string())),
        }
    }

    /// Idempotent world-trigger helper: sparks a thought if undiscovered, or returns
    /// `Ok(None)` if it is already sparked, internalizing, internalized, or repudiated.
    pub fn spark_if_new(&mut self, id: &str) -> Result<Option<CabinetEvent>, CabinetError> {
        let key = self.lookup_registered_id(id)?;
        if self.states.contains_key(&key) {
            return Ok(None);
        }
        self.states.insert(key.clone(), ThoughtState::Sparked);
        Ok(Some(CabinetEvent::ThoughtSparked { id: key }))
    }

    /// Moves a `Sparked` thought into an open slot, entering `Internalizing`.
    pub fn begin_internalizing(&mut self, id: &str) -> Result<CabinetEvent, CabinetError> {
        let key = self.lookup_registered_id(id)?;
        match self.states.get(&key) {
            Some(ThoughtState::Sparked) => {}
            Some(ThoughtState::Internalizing { .. }) => {
                return Err(CabinetError::InvalidStateTransition {
                    id: id.to_string(),
                    reason: "thought is already internalizing",
                });
            }
            Some(ThoughtState::Internalized) => {
                return Err(CabinetError::InvalidStateTransition {
                    id: id.to_string(),
                    reason: "thought is already internalized",
                });
            }
            Some(ThoughtState::Repudiated) => {
                return Err(CabinetError::AlreadyRepudiated(id.to_string()));
            }
            None => {
                return Err(CabinetError::InvalidStateTransition {
                    id: id.to_string(),
                    reason: "thought has not been sparked yet",
                });
            }
        }
        let used = self.used_slots();
        if used >= self.unlocked_slots {
            return Err(CabinetError::NoFreeSlots {
                used,
                cap: self.unlocked_slots,
            });
        }
        let required = self.definitions[&key].required_progress;
        self.states.insert(
            key.clone(),
            ThoughtState::Internalizing {
                progress: 0.0,
                required,
            },
        );
        Ok(CabinetEvent::InternalizationStarted { id: key, required })
    }

    /// Advances progress across all currently `Internalizing` thoughts in deterministic order.
    ///
    /// Transitions any thought whose progress reaches or exceeds `required` cleanly into
    /// `ThoughtState::Internalized` and emits structured [`CabinetEvent`] notifications.
    pub fn advance_progress(&mut self, delta_units: f32) -> Result<Vec<CabinetEvent>, CabinetError> {
        if !delta_units.is_finite() || delta_units < 0.0 {
            return Err(CabinetError::InvalidProgressDelta);
        }
        if delta_units == 0.0 {
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        for (id, state) in &mut self.states {
            if let ThoughtState::Internalizing { progress, required } = *state {
                let next = (progress + delta_units).min(required);
                if next >= required {
                    *state = ThoughtState::Internalized;
                    events.push(CabinetEvent::ThoughtInternalized { id: id.clone() });
                } else {
                    *state = ThoughtState::Internalizing {
                        progress: next,
                        required,
                    };
                    events.push(CabinetEvent::InternalizationProgressed {
                        id: id.clone(),
                        progress: next,
                        required,
                    });
                }
            }
        }
        Ok(events)
    }

    /// Advances progress on a single `Internalizing` thought (e.g. focused meditation).
    pub fn advance_thought_progress(
        &mut self,
        id: &str,
        delta_units: f32,
    ) -> Result<CabinetEvent, CabinetError> {
        if !delta_units.is_finite() || delta_units < 0.0 {
            return Err(CabinetError::InvalidProgressDelta);
        }
        let key = self.lookup_registered_id(id)?;
        let Some(state) = self.states.get_mut(&key) else {
            return Err(CabinetError::InvalidStateTransition {
                id: id.to_string(),
                reason: "thought is not active",
            });
        };
        let ThoughtState::Internalizing { progress, required } = *state else {
            return Err(CabinetError::InvalidStateTransition {
                id: id.to_string(),
                reason: "thought is not currently internalizing",
            });
        };
        let next = (progress + delta_units).min(required);
        if next >= required {
            *state = ThoughtState::Internalized;
            Ok(CabinetEvent::ThoughtInternalized { id: key })
        } else {
            *state = ThoughtState::Internalizing {
                progress: next,
                required,
            };
            Ok(CabinetEvent::InternalizationProgressed {
                id: key,
                progress: next,
                required,
            })
        }
    }

    /// Repudiates a thought, freeing its slot if occupied and applying its repudiation
    /// will-strain cost so slotted beliefs cannot be trivially hot-swapped for free.
    ///
    /// Dismissing an unslotted `Sparked` thought marks it `Repudiated` with zero strain.
    pub fn repudiate(&mut self, id: &str) -> Result<CabinetEvent, CabinetError> {
        let key = self.lookup_registered_id(id)?;
        let current = match self.states.get(&key).copied() {
            Some(ThoughtState::Repudiated) => {
                return Err(CabinetError::AlreadyRepudiated(id.to_string()));
            }
            Some(st) => st,
            None => {
                return Err(CabinetError::InvalidStateTransition {
                    id: id.to_string(),
                    reason: "cannot repudiate an undiscovered thought",
                });
            }
        };
        let will_cost_applied = if current.occupies_slot() {
            self.definitions[&key]
                .repudiation_will_cost
                .clamp(0, MAX_REPUDIATION_STRAIN)
        } else {
            0
        };
        self.states.insert(key.clone(), ThoughtState::Repudiated);
        if will_cost_applied > 0 {
            self.repudiation_strain = self
                .repudiation_strain
                .saturating_add(will_cost_applied)
                .clamp(0, MAX_REPUDIATION_STRAIN);
            self.repudiation_count = self.repudiation_count.saturating_add(1);
        }
        Ok(CabinetEvent::ThoughtRepudiated {
            id: key,
            will_cost_applied,
            repudiation_strain_total: self.repudiation_strain,
        })
    }

    /// Heals accumulated repudiation strain (for example during long rest or level-up).
    pub fn recover_repudiation_strain(&mut self, amount: i32) {
        if amount > 0 {
            self.repudiation_strain = self.repudiation_strain.saturating_sub(amount).max(0);
        }
    }

    /// Returns current accumulated repudiation strain (`0..=20`).
    pub const fn repudiation_strain(&self) -> i32 {
        self.repudiation_strain
    }

    /// Returns total lifetime count of slotted thoughts repudiated.
    pub const fn repudiation_count(&self) -> u32 {
        self.repudiation_count
    }

    /// Detects every contradictory pair among currently `Internalizing` and `Internalized`
    /// thoughts and computes the resulting stat penalties and clash vulnerabilities.
    pub fn active_dissonance(&self) -> DissonanceReport {
        let active: Vec<(&OwnedThoughtId, ThoughtState)> = self
            .states
            .iter()
            .filter(|(_, st)| st.occupies_slot())
            .map(|(id, st)| (id, *st))
            .collect();

        let mut pairs = Vec::new();
        let mut penalty = StatModifiers::default();
        let mut clash_conviction_penalty: i32 = 0;

        for (i, &(id_a, st_a)) in active.iter().enumerate() {
            let Some(def_a) = self.definitions.get(id_a) else {
                continue;
            };
            for &(id_b, st_b) in active.iter().skip(i + 1) {
                let Some(def_b) = self.definitions.get(id_b) else {
                    continue;
                };
                let conflicts = def_a.contradicts.iter().any(|c| c == id_b)
                    || def_b.contradicts.iter().any(|c| c == id_a);
                if conflicts {
                    let both_internalized = matches!(
                        (st_a, st_b),
                        (ThoughtState::Internalized, ThoughtState::Internalized)
                    );
                    pairs.push(DissonancePair {
                        first: id_a.clone(),
                        second: id_b.clone(),
                        both_internalized,
                    });
                    if both_internalized {
                        penalty.accumulate(StatModifiers {
                            resolve_bonus: -2,
                            insight_bonus: -1,
                            clash_conviction_bonus: -4,
                            ..StatModifiers::default()
                        });
                        clash_conviction_penalty = clash_conviction_penalty.saturating_sub(4);
                    } else {
                        penalty.accumulate(StatModifiers {
                            resolve_bonus: -1,
                            clash_conviction_bonus: -2,
                            ..StatModifiers::default()
                        });
                        clash_conviction_penalty = clash_conviction_penalty.saturating_sub(2);
                    }
                }
            }
        }

        let vulnerability_count = pairs.len();
        DissonanceReport {
            pairs,
            clash_conviction_penalty: clash_conviction_penalty.clamp(STAT_MOD_MIN, 0),
            modifier_penalty: penalty.sanitized(),
            vulnerability_count,
        }
    }

    /// Returns all unique active synergy pairs among currently `Internalized` thoughts.
    pub fn active_synergy_pairs(&self) -> Vec<(OwnedThoughtId, OwnedThoughtId)> {
        let internalized: Vec<&OwnedThoughtId> = self
            .states
            .iter()
            .filter_map(|(id, st)| matches!(st, ThoughtState::Internalized).then_some(id))
            .collect();

        let mut pairs = Vec::new();
        for (i, &id_a) in internalized.iter().enumerate() {
            let Some(def_a) = self.definitions.get(id_a) else {
                continue;
            };
            for &id_b in internalized.iter().skip(i + 1) {
                let Some(def_b) = self.definitions.get(id_b) else {
                    continue;
                };
                let aligns = def_a.synergizes_with.iter().any(|s| s == id_b)
                    || def_b.synergizes_with.iter().any(|s| s == id_a);
                if aligns {
                    pairs.push((id_a.clone(), id_b.clone()));
                }
            }
        }
        pairs
    }

    /// Aggregates all currently active modifiers: wrestling penalties, internalized boons,
    /// synergy cohesion bonuses, dissonance penalties, and repudiation strain.
    pub fn effective_modifiers(&self) -> StatModifiers {
        let mut total = StatModifiers::default();

        for (id, st) in &self.states {
            let Some(def) = self.definitions.get(id) else {
                continue;
            };
            match st {
                ThoughtState::Internalizing { .. } => {
                    total.accumulate(def.wrestling_modifiers);
                }
                ThoughtState::Internalized => {
                    total.accumulate(def.internalized_modifiers);
                }
                ThoughtState::Sparked | ThoughtState::Repudiated => {}
            }
        }

        let synergy_count = self.active_synergy_pairs().len().min(6) as i32;
        if synergy_count > 0 {
            total.accumulate(StatModifiers {
                resolve_bonus: synergy_count,
                clash_conviction_bonus: synergy_count.saturating_mul(2),
                ..StatModifiers::default()
            });
        }

        let dissonance = self.active_dissonance();
        total.accumulate(dissonance.modifier_penalty);

        if self.repudiation_strain > 0 {
            total.accumulate(StatModifiers {
                resolve_bonus: -self.repudiation_strain.min(6),
                clash_conviction_bonus: -self.repudiation_strain.min(10),
                ..StatModifiers::default()
            });
        }

        total.sanitized()
    }

    /// Returns `true` if any `Internalized` thought unlocks the given dialogue tag
    /// (ASCII case-insensitive match).
    pub fn has_dialogue_tag(&self, tag: &str) -> bool {
        if !is_valid_identifier(tag) {
            return false;
        }
        self.states.iter().any(|(id, st)| {
            matches!(st, ThoughtState::Internalized)
                && self.definitions.get(id).is_some_and(|def| {
                    def.dialogue_tags
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(tag))
                })
        })
    }

    /// Returns sorted unique dialogue tags unlocked by all currently `Internalized` thoughts.
    pub fn dialogue_tags(&self) -> Vec<String> {
        let mut tags = BTreeSet::new();
        for (id, st) in &self.states {
            if matches!(st, ThoughtState::Internalized)
                && let Some(def) = self.definitions.get(id)
            {
                for tag in &def.dialogue_tags {
                    tags.insert(tag.clone());
                }
            }
        }
        tags.into_iter().collect()
    }

    /// Computes starting conviction for an ideological clash from the character's
    /// Will/Wisdom baseline, internalized slot cohesion, synergies, dissonance penalties,
    /// and repudiation strain.
    pub fn clash_conviction_seed(&self, base_will_wisdom: i32) -> i32 {
        let clamped_base = base_will_wisdom.clamp(0, 40);
        let internalized_count = self
            .states
            .values()
            .filter(|st| matches!(st, ThoughtState::Internalized))
            .count() as i32;
        let slot_cohesion = internalized_count.saturating_mul(2);
        let mods = self.effective_modifiers();
        clamped_base
            .saturating_add(slot_cohesion)
            .saturating_add(mods.clash_conviction_bonus)
            .clamp(MIN_CLASH_CONVICTION, MAX_CLASH_CONVICTION)
    }

    /// Serializes the cabinet state into a compact, deterministic pure-ASCII string
    /// (`TC1|<unlocked>/<max>|<strain>|<rep_count>|<entries>`) suitable for save persistence.
    pub fn encode_compact(&self) -> String {
        let mut entries = Vec::with_capacity(self.states.len());
        for (id, st) in &self.states {
            match *st {
                ThoughtState::Sparked => entries.push(format!("S:{id}")),
                ThoughtState::Internalizing { progress, required } => {
                    let req_milli = to_millipoints(required).max(1000);
                    let prog_milli = to_millipoints(progress).min(req_milli.saturating_sub(1));
                    entries.push(format!("W:{id}:{prog_milli}/{req_milli}"));
                }
                ThoughtState::Internalized => entries.push(format!("I:{id}")),
                ThoughtState::Repudiated => entries.push(format!("R:{id}")),
            }
        }
        format!(
            "{}|{}/{}|{}|{}|{}",
            COMPACT_VERSION_TAG,
            self.unlocked_slots,
            self.max_slots,
            self.repudiation_strain,
            self.repudiation_count,
            entries.join(",")
        )
    }

    /// Restores cabinet state atomically from a compact pure-ASCII string produced by
    /// [`Self::encode_compact`].
    ///
    /// On any malformed field, unknown thought ID, duplicate entry, or slot-limit
    /// violation, returns `Err` and leaves `self` completely unmodified.
    pub fn decode_compact(&mut self, encoded: &str) -> Result<(), CabinetError> {
        if !encoded.is_ascii() {
            return Err(CabinetError::MalformedEncoding(
                "payload contains non-ASCII bytes".to_string(),
            ));
        }
        let fields: Vec<&str> = encoded.split('|').collect();
        if fields.len() != 5 || fields[0] != COMPACT_VERSION_TAG {
            return Err(CabinetError::MalformedEncoding(
                "expected TC1 header with 5 pipe-delimited fields".to_string(),
            ));
        }

        let (unlocked_slots, encoded_max_slots) = parse_slash_pair_usize(fields[1], "slots")?;
        if encoded_max_slots == 0
            || encoded_max_slots > HARD_MAX_SLOTS
            || unlocked_slots < self.base_slots
            || unlocked_slots > encoded_max_slots
            || unlocked_slots > self.max_slots
        {
            return Err(CabinetError::MalformedEncoding(format!(
                "slot bounds {unlocked_slots}/{encoded_max_slots} incompatible with cabinet ({}..={})",
                self.base_slots, self.max_slots
            )));
        }

        let repudiation_strain = fields[2].parse::<i32>().map_err(|_| {
            CabinetError::MalformedEncoding("invalid repudiation_strain".to_string())
        })?;
        if !(0..=MAX_REPUDIATION_STRAIN).contains(&repudiation_strain) {
            return Err(CabinetError::MalformedEncoding(format!(
                "repudiation_strain {repudiation_strain} out of range 0..={MAX_REPUDIATION_STRAIN}"
            )));
        }

        let repudiation_count = fields[3].parse::<u32>().map_err(|_| {
            CabinetError::MalformedEncoding("invalid repudiation_count".to_string())
        })?;

        let mut next_states: BTreeMap<OwnedThoughtId, ThoughtState> = BTreeMap::new();
        let mut occupied_count: usize = 0;

        if !fields[4].is_empty() {
            for raw_entry in fields[4].split(',') {
                let parts: Vec<&str> = raw_entry.split(':').collect();
                if parts.len() < 2 {
                    return Err(CabinetError::MalformedEncoding(format!(
                        "entry '{raw_entry}' missing state/id"
                    )));
                }
                let kind = parts[0];
                let key = self.lookup_registered_id(parts[1])?;
                if next_states.contains_key(&key) {
                    return Err(CabinetError::MalformedEncoding(format!(
                        "duplicate thought entry '{key}'"
                    )));
                }
                let state = match kind {
                    "S" => {
                        if parts.len() != 2 {
                            return Err(CabinetError::MalformedEncoding(format!(
                                "unexpected extra fields in '{raw_entry}'"
                            )));
                        }
                        ThoughtState::Sparked
                    }
                    "I" => {
                        if parts.len() != 2 {
                            return Err(CabinetError::MalformedEncoding(format!(
                                "unexpected extra fields in '{raw_entry}'"
                            )));
                        }
                        ThoughtState::Internalized
                    }
                    "R" => {
                        if parts.len() != 2 {
                            return Err(CabinetError::MalformedEncoding(format!(
                                "unexpected extra fields in '{raw_entry}'"
                            )));
                        }
                        ThoughtState::Repudiated
                    }
                    "W" => {
                        if parts.len() != 3 {
                            return Err(CabinetError::MalformedEncoding(format!(
                                "expected progress pair in '{raw_entry}'"
                            )));
                        }
                        let (prog_milli, req_milli) =
                            parse_slash_pair_u64(parts[2], "progress")?;
                        if req_milli < 1000
                            || req_milli > (MAX_REQUIRED_PROGRESS as u64) * 1000
                            || prog_milli >= req_milli
                        {
                            return Err(CabinetError::MalformedEncoding(format!(
                                "invalid progress range {prog_milli}/{req_milli} for '{key}'"
                            )));
                        }
                        ThoughtState::Internalizing {
                            progress: prog_milli as f32 / 1000.0,
                            required: req_milli as f32 / 1000.0,
                        }
                    }
                    other => {
                        return Err(CabinetError::MalformedEncoding(format!(
                            "unknown state tag '{other}'"
                        )));
                    }
                };
                if state.occupies_slot() {
                    occupied_count += 1;
                }
                next_states.insert(key, state);
            }
        }

        if occupied_count > unlocked_slots {
            return Err(CabinetError::MalformedEncoding(format!(
                "occupied slots {occupied_count} exceed unlocked cap {unlocked_slots}"
            )));
        }

        self.unlocked_slots = unlocked_slots;
        self.repudiation_strain = repudiation_strain;
        self.repudiation_count = repudiation_count;
        self.states = next_states;
        Ok(())
    }

    fn lookup_registered_id(&self, id: &str) -> Result<OwnedThoughtId, CabinetError> {
        let key = OwnedThoughtId::new(id)?;
        if !self.definitions.contains_key(&key) {
            return Err(CabinetError::UnknownThought(id.to_string()));
        }
        Ok(key)
    }
}

fn to_millipoints(value: f32) -> u64 {
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        (value.clamp(0.0, MAX_REQUIRED_PROGRESS) * 1000.0).round() as u64
    }
}

fn parse_slash_pair_usize(raw: &str, label: &str) -> Result<(usize, usize), CabinetError> {
    let mut iter = raw.split('/');
    let Some(a_str) = iter.next() else {
        return Err(CabinetError::MalformedEncoding(format!("missing {label}")));
    };
    let Some(b_str) = iter.next() else {
        return Err(CabinetError::MalformedEncoding(format!(
            "missing second part of {label}"
        )));
    };
    if iter.next().is_some() {
        return Err(CabinetError::MalformedEncoding(format!(
            "extra slash in {label}"
        )));
    }
    let a = a_str
        .parse::<usize>()
        .map_err(|_| CabinetError::MalformedEncoding(format!("bad integer in {label}")))?;
    let b = b_str
        .parse::<usize>()
        .map_err(|_| CabinetError::MalformedEncoding(format!("bad integer in {label}")))?;
    Ok((a, b))
}

fn parse_slash_pair_u64(raw: &str, label: &str) -> Result<(u64, u64), CabinetError> {
    let mut iter = raw.split('/');
    let Some(a_str) = iter.next() else {
        return Err(CabinetError::MalformedEncoding(format!("missing {label}")));
    };
    let Some(b_str) = iter.next() else {
        return Err(CabinetError::MalformedEncoding(format!(
            "missing second part of {label}"
        )));
    };
    if iter.next().is_some() {
        return Err(CabinetError::MalformedEncoding(format!(
            "extra slash in {label}"
        )));
    }
    let a = a_str
        .parse::<u64>()
        .map_err(|_| CabinetError::MalformedEncoding(format!("bad integer in {label}")))?;
    let b = b_str
        .parse::<u64>()
        .map_err(|_| CabinetError::MalformedEncoding(format!("bad integer in {label}")))?;
    Ok((a, b))
}
