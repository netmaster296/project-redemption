// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.
// SPDX-License-Identifier: LicenseRef-Proprietary

//! Game-agnostic combat consequence model for losing an ideological clash.
//!
//! When a protagonist loses a dialectical battle, their resolve fractures and
//! the ensuing physical encounter becomes measurably harder through finite,
//! bounded penalties on mental saves, resource regeneration, poise stability,
//! parry windows, opponent outgoing damage, and opponent aggression tempo.

use std::fmt;

/// Minimum allowed mental/will save penalty (most severe negative shift).
pub const MIN_WILL_SAVE_PENALTY: i32 = -12;
/// Maximum allowed mental/will save penalty (neutral, never a buff).
pub const MAX_WILL_SAVE_PENALTY: i32 = 0;

/// Minimum allowed player resource regeneration multiplier.
pub const MIN_RESOURCE_REGEN_MULT: f32 = 0.25;
/// Neutral player resource regeneration multiplier.
pub const MAX_RESOURCE_REGEN_MULT: f32 = 1.0;

/// Minimum allowed player poise / guard stability multiplier.
pub const MIN_POISE_STABILITY_MULT: f32 = 0.35;
/// Neutral player poise / guard stability multiplier.
pub const MAX_POISE_STABILITY_MULT: f32 = 1.0;

/// Minimum allowed player parry / deflect window multiplier.
pub const MIN_PARRY_WINDOW_MULT: f32 = 0.50;
/// Neutral player parry / deflect window multiplier.
pub const MAX_PARRY_WINDOW_MULT: f32 = 1.0;

/// Neutral opponent outgoing damage multiplier.
pub const MIN_OPPONENT_DAMAGE_MULT: f32 = 1.0;
/// Maximum allowed opponent outgoing damage multiplier.
pub const MAX_OPPONENT_DAMAGE_MULT: f32 = 1.75;

/// Neutral additive opponent aggression tempo bonus.
pub const MIN_OPPONENT_AGGRESSION_BONUS: f32 = 0.0;
/// Maximum allowed additive opponent aggression tempo bonus.
pub const MAX_OPPONENT_AGGRESSION_BONUS: f32 = 0.50;

/// Maximum ASCII byte length for labels and pillar IDs in compact codecs.
pub const MAX_EFFECT_LABEL_LEN: usize = 48;

/// Error returned when decoding or validating a shattered-will payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShatteredWillError {
    /// Input contains non-ASCII bytes or invalid field syntax.
    MalformedEncoding(String),
    /// Severity token is unrecognized.
    UnknownSeverity(String),
}

impl fmt::Display for ShatteredWillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedEncoding(msg) => write!(f, "malformed shattered-will payload: {msg}"),
            Self::UnknownSeverity(tok) => write!(f, "unknown shattered-will severity: {tok}"),
        }
    }
}

impl std::error::Error for ShatteredWillError {}

/// Severity tier of ideological defeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShatteredWillSeverity {
    /// Defeat after breaking at least half of the opponent's pillars.
    Shaken,
    /// Defeat after cracking some, but less than half, of the opponent's pillars.
    Fractured,
    /// Total ideological collapse with zero opponent pillars broken.
    Shattered,
}

impl ShatteredWillSeverity {
    /// Stable pure-ASCII wire token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shaken => "shaken",
            Self::Fractured => "fractured",
            Self::Shattered => "shattered",
        }
    }

    /// Parses a pure-ASCII wire token into a severity tier.
    pub fn from_str_token(token: &str) -> Result<Self, ShatteredWillError> {
        match token {
            "shaken" => Ok(Self::Shaken),
            "fractured" => Ok(Self::Fractured),
            "shattered" => Ok(Self::Shattered),
            other => Err(ShatteredWillError::UnknownSeverity(other.to_string())),
        }
    }

    /// Numeric tier index (`1` = Shaken, `2` = Fractured, `3` = Shattered).
    pub const fn tier_index(self) -> u8 {
        match self {
            Self::Shaken => 1,
            Self::Fractured => 2,
            Self::Shattered => 3,
        }
    }

    /// Fractional scale factor applied to a profile's full `Shattered` deviations.
    pub const fn severity_scale(self) -> f32 {
        match self {
            Self::Shaken => 0.50,
            Self::Fractured => 0.75,
            Self::Shattered => 1.00,
        }
    }
}

/// Opponent-authored combat consequence blueprint resolved upon ideological defeat.
///
/// All numeric fields represent the full (`Shattered`) consequence intensity; lower
/// severities (`Shaken`, `Fractured`) scale linearly from neutral toward these values.
#[derive(Debug, Clone, PartialEq)]
pub struct ShatteredWillProfile {
    pub label: String,
    pub base_will_save_penalty: i32,
    pub base_resource_regen_mult: f32,
    pub base_poise_stability_mult: f32,
    pub base_parry_window_mult: f32,
    pub base_opponent_damage_mult: f32,
    pub base_opponent_aggression_bonus: f32,
}

impl ShatteredWillProfile {
    /// Constructs a severe default profile suitable for capstone adversaries.
    pub fn severe(label: impl Into<String>) -> Self {
        Self {
            label: sanitize_ascii_label(&label.into(), "Shattered Resolve"),
            base_will_save_penalty: -5,
            base_resource_regen_mult: 0.55,
            base_poise_stability_mult: 0.65,
            base_parry_window_mult: 0.75,
            base_opponent_damage_mult: 1.25,
            base_opponent_aggression_bonus: 0.25,
        }
    }

    /// Constructs a moderate default profile suitable for mid-campaign adversaries.
    pub fn moderate(label: impl Into<String>) -> Self {
        Self {
            label: sanitize_ascii_label(&label.into(), "Shaken Resolve"),
            base_will_save_penalty: -3,
            base_resource_regen_mult: 0.75,
            base_poise_stability_mult: 0.80,
            base_parry_window_mult: 0.85,
            base_opponent_damage_mult: 1.15,
            base_opponent_aggression_bonus: 0.15,
        }
    }

    /// Returns a finite, strictly clamped copy of this profile.
    pub fn sanitized(&self) -> Self {
        Self {
            label: sanitize_ascii_label(&self.label, "Shattered Resolve"),
            base_will_save_penalty: self
                .base_will_save_penalty
                .clamp(MIN_WILL_SAVE_PENALTY, MAX_WILL_SAVE_PENALTY),
            base_resource_regen_mult: clamp_finite(
                self.base_resource_regen_mult,
                MIN_RESOURCE_REGEN_MULT,
                MAX_RESOURCE_REGEN_MULT,
                MAX_RESOURCE_REGEN_MULT,
            ),
            base_poise_stability_mult: clamp_finite(
                self.base_poise_stability_mult,
                MIN_POISE_STABILITY_MULT,
                MAX_POISE_STABILITY_MULT,
                MAX_POISE_STABILITY_MULT,
            ),
            base_parry_window_mult: clamp_finite(
                self.base_parry_window_mult,
                MIN_PARRY_WINDOW_MULT,
                MAX_PARRY_WINDOW_MULT,
                MAX_PARRY_WINDOW_MULT,
            ),
            base_opponent_damage_mult: clamp_finite(
                self.base_opponent_damage_mult,
                MIN_OPPONENT_DAMAGE_MULT,
                MAX_OPPONENT_DAMAGE_MULT,
                MIN_OPPONENT_DAMAGE_MULT,
            ),
            base_opponent_aggression_bonus: clamp_finite(
                self.base_opponent_aggression_bonus,
                MIN_OPPONENT_AGGRESSION_BONUS,
                MAX_OPPONENT_AGGRESSION_BONUS,
                MIN_OPPONENT_AGGRESSION_BONUS,
            ),
        }
    }

    /// Resolves this profile into a concrete, clamped [`ShatteredWillEffect`] for a
    /// given defeat severity and the opponent pillar that delivered the breaking blow.
    pub fn resolve_effect(
        &self,
        severity: ShatteredWillSeverity,
        source_pillar_id: impl Into<String>,
    ) -> ShatteredWillEffect {
        let clean = self.sanitized();
        let scale = severity.severity_scale();

        let scaled_will = if clean.base_will_save_penalty < 0 {
            let scaled = (clean.base_will_save_penalty as f32 * scale).round() as i32;
            scaled.min(-1)
        } else {
            0
        };

        let resource_regen_mult = lerp_from_neutral(1.0, clean.base_resource_regen_mult, scale);
        let poise_stability_mult = lerp_from_neutral(1.0, clean.base_poise_stability_mult, scale);
        let parry_window_mult = lerp_from_neutral(1.0, clean.base_parry_window_mult, scale);
        let opponent_damage_mult = lerp_from_neutral(1.0, clean.base_opponent_damage_mult, scale);
        let opponent_aggression_bonus =
            lerp_from_neutral(0.0, clean.base_opponent_aggression_bonus, scale);

        ShatteredWillEffect {
            label: clean.label,
            source_pillar_id: sanitize_ascii_label(&source_pillar_id.into(), "unknown_pillar"),
            severity,
            will_save_penalty: scaled_will,
            resource_regen_mult,
            poise_stability_mult,
            parry_window_mult,
            opponent_damage_mult,
            opponent_aggression_bonus,
        }
        .sanitized()
    }
}

/// Active combat debuff produced by losing an ideological clash.
///
/// Consumed directly by combat engines and encounter adapters to make the ensuing
/// physical fight tangibly harder while staying strictly finite and within safe bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct ShatteredWillEffect {
    pub label: String,
    pub source_pillar_id: String,
    pub severity: ShatteredWillSeverity,
    pub will_save_penalty: i32,
    pub resource_regen_mult: f32,
    pub poise_stability_mult: f32,
    pub parry_window_mult: f32,
    pub opponent_damage_mult: f32,
    pub opponent_aggression_bonus: f32,
}

impl ShatteredWillEffect {
    /// Returns a neutral (inactive) effect with zero combat penalties.
    pub fn neutral() -> Self {
        Self {
            label: "Unshaken".to_string(),
            source_pillar_id: String::new(),
            severity: ShatteredWillSeverity::Shaken,
            will_save_penalty: 0,
            resource_regen_mult: 1.0,
            poise_stability_mult: 1.0,
            parry_window_mult: 1.0,
            opponent_damage_mult: 1.0,
            opponent_aggression_bonus: 0.0,
        }
    }

    /// Consumes and returns a strictly finite, bounds-clamped effect.
    ///
    /// Any `NaN` or infinite value is replaced with its neutral fallback before clamping.
    pub fn sanitized(mut self) -> Self {
        self.label = sanitize_ascii_label(&self.label, "Shattered Resolve");
        self.source_pillar_id = sanitize_ascii_label(&self.source_pillar_id, "");
        self.will_save_penalty = self
            .will_save_penalty
            .clamp(MIN_WILL_SAVE_PENALTY, MAX_WILL_SAVE_PENALTY);
        self.resource_regen_mult = clamp_finite(
            self.resource_regen_mult,
            MIN_RESOURCE_REGEN_MULT,
            MAX_RESOURCE_REGEN_MULT,
            MAX_RESOURCE_REGEN_MULT,
        );
        self.poise_stability_mult = clamp_finite(
            self.poise_stability_mult,
            MIN_POISE_STABILITY_MULT,
            MAX_POISE_STABILITY_MULT,
            MAX_POISE_STABILITY_MULT,
        );
        self.parry_window_mult = clamp_finite(
            self.parry_window_mult,
            MIN_PARRY_WINDOW_MULT,
            MAX_PARRY_WINDOW_MULT,
            MAX_PARRY_WINDOW_MULT,
        );
        self.opponent_damage_mult = clamp_finite(
            self.opponent_damage_mult,
            MIN_OPPONENT_DAMAGE_MULT,
            MAX_OPPONENT_DAMAGE_MULT,
            MIN_OPPONENT_DAMAGE_MULT,
        );
        self.opponent_aggression_bonus = clamp_finite(
            self.opponent_aggression_bonus,
            MIN_OPPONENT_AGGRESSION_BONUS,
            MAX_OPPONENT_AGGRESSION_BONUS,
            MIN_OPPONENT_AGGRESSION_BONUS,
        );
        self
    }

    /// Returns `true` if any combat or save penalty deviates from neutral.
    pub fn is_active(&self) -> bool {
        self.will_save_penalty < 0
            || self.resource_regen_mult < 1.0
            || self.poise_stability_mult < 1.0
            || self.parry_window_mult < 1.0
            || self.opponent_damage_mult > 1.0
            || self.opponent_aggression_bonus > 0.0
    }

    /// Computes a normalized `[0.0, 1.0]` encounter-difficulty pressure index
    /// across all six combat penalty axes for HUD meters and telemetry.
    pub fn difficulty_index(&self) -> f32 {
        let clean = self.clone().sanitized();
        let will_norm = (-clean.will_save_penalty) as f32 / (-MIN_WILL_SAVE_PENALTY) as f32;
        let regen_norm = (1.0 - clean.resource_regen_mult) / (1.0 - MIN_RESOURCE_REGEN_MULT);
        let poise_norm = (1.0 - clean.poise_stability_mult) / (1.0 - MIN_POISE_STABILITY_MULT);
        let parry_norm = (1.0 - clean.parry_window_mult) / (1.0 - MIN_PARRY_WINDOW_MULT);
        let dmg_norm = (clean.opponent_damage_mult - 1.0) / (MAX_OPPONENT_DAMAGE_MULT - 1.0);
        let aggro_norm = clean.opponent_aggression_bonus / MAX_OPPONENT_AGGRESSION_BONUS;

        ((will_norm + regen_norm + poise_norm + parry_norm + dmg_norm + aggro_norm) / 6.0)
            .clamp(0.0, 1.0)
    }

    /// Encodes this effect as a deterministic pure-ASCII string (`SW1|...`) suitable
    /// for compact save persistence.
    pub fn encode_compact(&self) -> String {
        let clean = self.clone().sanitized();
        let regen_bp = (clean.resource_regen_mult * 1000.0).round() as i32;
        let poise_bp = (clean.poise_stability_mult * 1000.0).round() as i32;
        let parry_bp = (clean.parry_window_mult * 1000.0).round() as i32;
        let dmg_bp = (clean.opponent_damage_mult * 1000.0).round() as i32;
        let aggro_bp = (clean.opponent_aggression_bonus * 1000.0).round() as i32;
        format!(
            "SW1|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            clean.severity.as_str(),
            clean.label,
            clean.source_pillar_id,
            clean.will_save_penalty,
            regen_bp,
            poise_bp,
            parry_bp,
            dmg_bp,
            aggro_bp
        )
    }

    /// Decodes a deterministic pure-ASCII `SW1|...` string into a clamped effect.
    pub fn decode_compact(encoded: &str) -> Result<Self, ShatteredWillError> {
        if !encoded.is_ascii() {
            return Err(ShatteredWillError::MalformedEncoding(
                "non-ASCII bytes".to_string(),
            ));
        }
        let parts: Vec<&str> = encoded.split('|').collect();
        if parts.len() != 10 || parts[0] != "SW1" {
            return Err(ShatteredWillError::MalformedEncoding(
                "expected SW1 with 10 pipe-delimited fields".to_string(),
            ));
        }
        let severity = ShatteredWillSeverity::from_str_token(parts[1])?;
        let label = parts[2].to_string();
        let source_pillar_id = parts[3].to_string();
        let parse_i32 = |s: &str, field: &str| -> Result<i32, ShatteredWillError> {
            s.parse::<i32>().map_err(|_| {
                ShatteredWillError::MalformedEncoding(format!("invalid integer in {field}"))
            })
        };
        let will_save_penalty = parse_i32(parts[4], "will_save_penalty")?;
        let regen_bp = parse_i32(parts[5], "resource_regen_mult")?;
        let poise_bp = parse_i32(parts[6], "poise_stability_mult")?;
        let parry_bp = parse_i32(parts[7], "parry_window_mult")?;
        let dmg_bp = parse_i32(parts[8], "opponent_damage_mult")?;
        let aggro_bp = parse_i32(parts[9], "opponent_aggression_bonus")?;

        Ok(Self {
            label,
            source_pillar_id,
            severity,
            will_save_penalty,
            resource_regen_mult: regen_bp as f32 / 1000.0,
            poise_stability_mult: poise_bp as f32 / 1000.0,
            parry_window_mult: parry_bp as f32 / 1000.0,
            opponent_damage_mult: dmg_bp as f32 / 1000.0,
            opponent_aggression_bonus: aggro_bp as f32 / 1000.0,
        }
        .sanitized())
    }
}

fn clamp_finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback.clamp(min, max)
    }
}

fn lerp_from_neutral(neutral: f32, target: f32, scale: f32) -> f32 {
    let s = scale.clamp(0.0, 1.0);
    if s == 0.0 {
        neutral
    } else if s == 1.0 {
        target
    } else {
        neutral + (target - neutral) * s
    }
}

fn sanitize_ascii_label(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c.is_ascii() && !c.is_ascii_control() && c != '|')
        .take(MAX_EFFECT_LABEL_LEN)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}
