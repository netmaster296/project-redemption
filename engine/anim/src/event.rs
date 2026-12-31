//! Compact MDL animation event token grammar and name/loop validation helpers.
//!
//! KotorBlender's `writer.py` allocates a fixed 32-byte slot per model, node, clip, and event
//! name without truncating strings longer than 31 bytes (which shifts every later binary offset).
//! Project Redemption therefore enforces a strict `<= 31` ASCII-byte lowercase convention on newly
//! authored assets and defines compact event tokens alongside full vanilla KOTOR II and
//! Jade Empire event parity.

use std::fmt;

/// Maximum length in ASCII bytes for MDL model, supermodel, node, clip, and event names
/// (32-byte null-terminated field minus trailing NUL).
pub const MAX_MDL_NAME_BYTES: usize = 31;

/// Default crossfade duration (seconds) when chaining a buffered combo step directly from
/// an active clip `*` into the next active clip (skipping `*tran` recovery), matching
/// Jade Empire's 40 ms (`0.040 s`) buffered transition.
pub const DEFAULT_BUFFER_CROSSFADE_S: f32 = 0.040;

/// Default crossfade duration (seconds) when returning from recovery (`*tran`) to stance idle.
pub const DEFAULT_RECOVERY_CROSSFADE_S: f32 = 0.250;

/// Cancel window category opened by `cc:<kind>` and closed by `ce:<kind>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CancelKind {
    Combo,
    Dodge,
    Parry,
    Move,
    Guard,
    Force,
    Style,
    Custom(String),
}

impl CancelKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return Err("empty cancel kind".into());
        }
        if !lower.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Err(format!("invalid cancel kind {raw:?}"));
        }
        Ok(match lower.as_str() {
            "combo" => Self::Combo,
            "dodge" | "evade" => Self::Dodge,
            "parry" => Self::Parry,
            "move" => Self::Move,
            "guard" => Self::Guard,
            "force" => Self::Force,
            "style" => Self::Style,
            _ => Self::Custom(lower),
        })
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Combo => "combo",
            Self::Dodge => "dodge",
            Self::Parry => "parry",
            Self::Move => "move",
            Self::Guard => "guard",
            Self::Force => "force",
            Self::Style => "style",
            Self::Custom(s) => s.as_str(),
        }
    }
}

impl fmt::Display for CancelKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Parsed animation event token covering Redeemed combat tokens, Jade Empire active-hitbox
/// tokens (`hit_on` / `hit_off`), and vanilla KOTOR II audio/VFX tokens.
#[derive(Clone, Debug, PartialEq)]
pub enum AnimEventToken {
    /// Discrete strike impact (`hit` -> index 1, or `hit:<n>` with `n >= 1`).
    Hit { index: u16 },
    /// Start of an active hitbox / sweep window (`hit_on` / `hiton` / `hit_on:<n>`).
    HitOn { index: u16 },
    /// End of an active hitbox / sweep window (`hit_off` / `hitoff` / `hit_off:<n>`).
    HitOff { index: u16 },
    /// Start of an evade / invulnerability window (`evade_on` / `evadeon`).
    EvadeOn,
    /// End of an evade / invulnerability window (`evade_off` / `evadeoff`).
    EvadeOff,
    /// Start of a resonant Force-echo / heavy combat stagger reaction (`echo_stagger_on`).
    EchoStaggerOn,
    /// Cancel window open (`cc:<kind>`).
    CancelOpen(CancelKind),
    /// Cancel window close (`ce:<kind>`).
    CancelEnd(CancelKind),
    /// Impact freeze / hitstop override in milliseconds (`hs:<ms>`).
    Hitstop { ms: u32 },
    /// Parametric forward lunge hint (`lg:<dist>:<dur>`).
    Lunge { distance: f32, duration_s: f32 },
    /// Vanilla sound trigger (`snd_*`, e.g. `snd_footstep`).
    Sound(String),
    /// Vanilla swing audio cue (`swing*`, e.g. `swingshort`, `swinglong`, `swingtwirl`).
    Swing(String),
    /// Vanilla projectile / VFX detonation trigger (`detonate`).
    Detonate,
    /// Weapon / motion blur toggle (`blur_*`).
    Blur(String),
    /// Boss / ranged projectile or VFX trigger (`fire_*`, `flame_*`, `vfx_*`, `vfx:<tag>`).
    VfxCue(String),
    /// Other recognized vanilla KOTOR II / Jade Empire combat event (`clash`, `hitparry`,
    /// `parry`, `draw_weapon`, `sheathe_weapon`, `equip`, `unequip`, `cast`, `castout`,
    /// `slam`, `slamfx`, `evade`, `land`, `footstep`).
    VanillaCombat(String),
    /// Unrecognized event name (accepted permissively at runtime; flagged by strict validator).
    Unknown(String),
}

const VANILLA_COMBAT_TOKENS: &[&str] = &[
    "clash",
    "hitparry",
    "parry",
    "draw_weapon",
    "sheathe_weapon",
    "equip",
    "unequip",
    "cast",
    "castout",
    "slam",
    "slamfx",
    "evade",
    "land",
    "footstep",
];

impl AnimEventToken {
    /// Strictly parses an event token. Rejects empty strings, non-ASCII, strings longer than
    /// [`MAX_MDL_NAME_BYTES`], malformed parameterized tokens (`hit:0`, `hs:abc`, `lg:1.0`,
    /// `cc:`, etc.), and unrecognized tokens.
    pub fn parse_strict(raw: &str) -> Result<Self, String> {
        if raw.is_empty() {
            return Err("event name is empty".into());
        }
        if !raw.is_ascii() {
            return Err(format!("event name {raw:?} contains non-ASCII bytes"));
        }
        if raw.len() > MAX_MDL_NAME_BYTES {
            return Err(format!("event name {raw:?} exceeds {MAX_MDL_NAME_BYTES} bytes ({})", raw.len()));
        }
        let lower = raw.to_ascii_lowercase();
        parse_lower(&lower)
    }

    /// Permissive runtime parser: returns [`AnimEventToken::Unknown`] for unrecognized or
    /// malformed tokens instead of failing.
    pub fn parse(raw: &str) -> Self {
        let lower = raw.to_ascii_lowercase();
        parse_lower(&lower).unwrap_or(Self::Unknown(lower))
    }

    /// Whether this token is a discrete hit event (`hit` or `hit:<n>`).
    pub fn is_hit(&self) -> bool {
        matches!(self, Self::Hit { .. })
    }
}

fn parse_positive_u16(s: &str, label: &str) -> Result<u16, String> {
    let n: u16 = s.parse().map_err(|_| format!("{label}: expected positive integer, got {s:?}"))?;
    if n == 0 {
        return Err(format!("{label}: index must be >= 1, got 0"));
    }
    Ok(n)
}

fn parse_lower(lower: &str) -> Result<AnimEventToken, String> {
    if lower == "hit" {
        return Ok(AnimEventToken::Hit { index: 1 });
    }
    if let Some(rest) = lower.strip_prefix("hit:") {
        return Ok(AnimEventToken::Hit { index: parse_positive_u16(rest, "hit")? });
    }
    if lower == "hit_on" || lower == "hiton" {
        return Ok(AnimEventToken::HitOn { index: 1 });
    }
    if let Some(rest) = lower.strip_prefix("hit_on:").or_else(|| lower.strip_prefix("hiton:")) {
        return Ok(AnimEventToken::HitOn { index: parse_positive_u16(rest, "hit_on")? });
    }
    if lower == "hit_off" || lower == "hitoff" {
        return Ok(AnimEventToken::HitOff { index: 1 });
    }
    if let Some(rest) = lower.strip_prefix("hit_off:").or_else(|| lower.strip_prefix("hitoff:")) {
        return Ok(AnimEventToken::HitOff { index: parse_positive_u16(rest, "hit_off")? });
    }
    if lower == "evade_on" || lower == "evadeon" {
        return Ok(AnimEventToken::EvadeOn);
    }
    if lower == "evade_off" || lower == "evadeoff" {
        return Ok(AnimEventToken::EvadeOff);
    }
    if lower == "echo_stagger_on" {
        return Ok(AnimEventToken::EchoStaggerOn);
    }
    if let Some(rest) = lower.strip_prefix("cc:") {
        return Ok(AnimEventToken::CancelOpen(CancelKind::parse(rest)?));
    }
    if let Some(rest) = lower.strip_prefix("ce:") {
        return Ok(AnimEventToken::CancelEnd(CancelKind::parse(rest)?));
    }
    if let Some(rest) = lower.strip_prefix("hs:") {
        let ms: u32 = rest.parse().map_err(|_| format!("hs: expected integer ms, got {rest:?}"))?;
        if ms == 0 {
            return Err("hs: hitstop ms must be > 0".into());
        }
        return Ok(AnimEventToken::Hitstop { ms });
    }
    if let Some(rest) = lower.strip_prefix("lg:") {
        let mut parts = rest.split(':');
        let dist_s = parts.next().ok_or_else(|| format!("lg: missing distance in {lower:?}"))?;
        let dur_s = parts.next().ok_or_else(|| format!("lg: missing duration in {lower:?}"))?;
        if parts.next().is_some() {
            return Err(format!("lg: too many fields in {lower:?} (expected lg:<dist>:<dur>)"));
        }
        let distance: f32 = dist_s.parse().map_err(|_| format!("lg: invalid distance {dist_s:?}"))?;
        let duration_s: f32 = dur_s.parse().map_err(|_| format!("lg: invalid duration {dur_s:?}"))?;
        if !distance.is_finite() {
            return Err(format!("lg: non-finite distance {dist_s:?}"));
        }
        if !duration_s.is_finite() || duration_s <= 0.0 {
            return Err(format!("lg: duration must be finite and > 0, got {dur_s:?}"));
        }
        return Ok(AnimEventToken::Lunge { distance, duration_s });
    }
    if lower == "detonate" {
        return Ok(AnimEventToken::Detonate);
    }
    if let Some(rest) = lower.strip_prefix("snd_") {
        if rest.is_empty() || !is_ident(rest) {
            return Err(format!("snd_: invalid sound suffix in {lower:?}"));
        }
        return Ok(AnimEventToken::Sound(lower.to_string()));
    }
    if let Some(rest) = lower.strip_prefix("blur_") {
        if rest.is_empty() || !is_ident(rest) {
            return Err(format!("blur_: invalid blur suffix in {lower:?}"));
        }
        return Ok(AnimEventToken::Blur(lower.to_string()));
    }
    if let Some(rest) = lower.strip_prefix("fire_") {
        if rest.is_empty() || !is_ident(rest) {
            return Err(format!("fire_: invalid projectile/VFX suffix in {lower:?}"));
        }
        return Ok(AnimEventToken::VfxCue(lower.to_string()));
    }
    if let Some(rest) = lower.strip_prefix("flame_") {
        if rest.is_empty() || !is_ident(rest) {
            return Err(format!("flame_: invalid flame VFX suffix in {lower:?}"));
        }
        return Ok(AnimEventToken::VfxCue(lower.to_string()));
    }
    if let Some(rest) = lower.strip_prefix("vfx_").or_else(|| lower.strip_prefix("vfx:")) {
        if rest.is_empty() || !is_ident(rest) {
            return Err(format!("vfx: invalid VFX suffix in {lower:?}"));
        }
        return Ok(AnimEventToken::VfxCue(lower.to_string()));
    }
    if lower.starts_with("swing") && is_ident(lower) {
        return Ok(AnimEventToken::Swing(lower.to_string()));
    }
    if VANILLA_COMBAT_TOKENS.contains(&lower) {
        return Ok(AnimEventToken::VanillaCombat(lower.to_string()));
    }
    Err(format!("unrecognized animation event token {lower:?}"))
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// An animation event paired with its timestamp (seconds) and parsed token.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedEvent {
    pub time: f32,
    pub raw: String,
    pub token: AnimEventToken,
}

/// An active hitbox / sweep interval `[start_s, end_s]` derived from `hit_on` / `hit_off`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitWindow {
    pub index: u16,
    pub start_s: f32,
    pub end_s: f32,
}

impl HitWindow {
    pub fn contains(&self, t: f32) -> bool {
        t >= self.start_s && t <= self.end_s
    }
}

/// A cancel window `[start_s, end_s]` for a given [`CancelKind`].
#[derive(Clone, Debug, PartialEq)]
pub struct CancelWindow {
    pub kind: CancelKind,
    pub start_s: f32,
    pub end_s: f32,
}

impl CancelWindow {
    pub fn contains(&self, t: f32) -> bool {
        t >= self.start_s && t <= self.end_s
    }
}

/// Checks that an MDL identifier (model, supermodel, clip, or event name) is non-empty,
/// ASCII, lowercase, and at most [`MAX_MDL_NAME_BYTES`] (31) bytes long.
pub fn validate_mdl_name(name: &str) -> Result<(), String> {
    validate_mdl_ascii_31(name)?;
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(format!("name {name:?} is not lowercase"));
    }
    Ok(())
}

/// Checks that an MDL skeleton/animation node name is non-empty, ASCII, and at most
/// [`MAX_MDL_NAME_BYTES`] (31) bytes long. Stock KOTOR II skeletons (`s_female02`, `pmbam`)
/// preserve canonical CamelCase bone names such as `torsoUpr_g` and `Hturn_g`, which
/// `the game` and `tsl-formats` match case-insensitively.
pub fn validate_mdl_ascii_31(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("name is empty".into());
    }
    if !name.is_ascii() {
        return Err(format!("non-ASCII name {name:?}"));
    }
    if name.len() > MAX_MDL_NAME_BYTES {
        return Err(format!("name {name:?} is {} bytes (max {MAX_MDL_NAME_BYTES})", name.len()));
    }
    Ok(())
}

/// Whether `name` is a looping combat stance clip subject to loop-seam continuity validation
/// (`g2r2`..`g2r7`, `g3r2`..`g3r7`, `g4r2`..`g4r7`, or `rk_stance_*`).
pub fn is_stance_loop_clip(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("rk_stance_") || lower.ends_with("_stance") {
        return true;
    }
    matches!(
        lower.as_str(),
        "g2r2"
            | "g2r3"
            | "g2r4"
            | "g2r5"
            | "g2r6"
            | "g2r7"
            | "g3r2"
            | "g3r3"
            | "g3r4"
            | "g3r5"
            | "g3r6"
            | "g3r7"
            | "g4r2"
            | "g4r3"
            | "g4r4"
            | "g4r5"
            | "g4r6"
            | "g4r7"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_redeemed_and_jade_and_vanilla_tokens() {
        assert_eq!(AnimEventToken::parse_strict("hit").unwrap(), AnimEventToken::Hit { index: 1 });
        assert_eq!(AnimEventToken::parse_strict("hit:2").unwrap(), AnimEventToken::Hit { index: 2 });
        assert_eq!(AnimEventToken::parse_strict("hit_on").unwrap(), AnimEventToken::HitOn { index: 1 });
        assert_eq!(AnimEventToken::parse_strict("HitOn:3").unwrap(), AnimEventToken::HitOn { index: 3 });
        assert_eq!(AnimEventToken::parse_strict("hit_off").unwrap(), AnimEventToken::HitOff { index: 1 });
        assert_eq!(AnimEventToken::parse_strict("HitOff:3").unwrap(), AnimEventToken::HitOff { index: 3 });
        assert_eq!(
            AnimEventToken::parse_strict("cc:combo").unwrap(),
            AnimEventToken::CancelOpen(CancelKind::Combo)
        );
        assert_eq!(
            AnimEventToken::parse_strict("ce:dodge").unwrap(),
            AnimEventToken::CancelEnd(CancelKind::Dodge)
        );
        assert_eq!(
            AnimEventToken::parse_strict("cc:evade").unwrap(),
            AnimEventToken::CancelOpen(CancelKind::Dodge)
        );
        assert_eq!(
            AnimEventToken::parse_strict("ce:evade").unwrap(),
            AnimEventToken::CancelEnd(CancelKind::Dodge)
        );
        assert_eq!(
            AnimEventToken::parse_strict("echo_stagger_on").unwrap(),
            AnimEventToken::EchoStaggerOn
        );
        assert_eq!(
            AnimEventToken::parse_strict("cc:parry").unwrap(),
            AnimEventToken::CancelOpen(CancelKind::Parry)
        );
        assert_eq!(
            AnimEventToken::parse_strict("cc:move").unwrap(),
            AnimEventToken::CancelOpen(CancelKind::Move)
        );
        assert_eq!(AnimEventToken::parse_strict("hs:60").unwrap(), AnimEventToken::Hitstop { ms: 60 });
        assert_eq!(
            AnimEventToken::parse_strict("lg:1.4:0.25").unwrap(),
            AnimEventToken::Lunge { distance: 1.4, duration_s: 0.25 }
        );
        assert_eq!(
            AnimEventToken::parse_strict("snd_footstep").unwrap(),
            AnimEventToken::Sound("snd_footstep".into())
        );
        assert_eq!(
            AnimEventToken::parse_strict("swingshort").unwrap(),
            AnimEventToken::Swing("swingshort".into())
        );
        assert_eq!(
            AnimEventToken::parse_strict("swingtwirl").unwrap(),
            AnimEventToken::Swing("swingtwirl".into())
        );
        assert_eq!(AnimEventToken::parse_strict("detonate").unwrap(), AnimEventToken::Detonate);
        assert_eq!(
            AnimEventToken::parse_strict("blur_start").unwrap(),
            AnimEventToken::Blur("blur_start".into())
        );
        assert_eq!(
            AnimEventToken::parse_strict("clash").unwrap(),
            AnimEventToken::VanillaCombat("clash".into())
        );
        for tok in ["fire_1", "fire_2", "fire_3", "flame_1", "flame_2", "flame_3", "flame_4", "vfx_spark", "vfx:spark"] {
            assert_eq!(
                AnimEventToken::parse_strict(tok).unwrap(),
                AnimEventToken::VfxCue(tok.into()),
                "boss projectile/VFX event {tok:?} must parse strictly"
            );
        }
    }

    #[test]
    fn rejects_malformed_and_overlong_tokens() {
        assert!(AnimEventToken::parse_strict("").is_err());
        assert!(AnimEventToken::parse_strict("hit:0").is_err());
        assert!(AnimEventToken::parse_strict("hit:abc").is_err());
        assert!(AnimEventToken::parse_strict("hs:0").is_err());
        assert!(AnimEventToken::parse_strict("hs:-5").is_err());
        assert!(AnimEventToken::parse_strict("lg:1.5").is_err());
        assert!(AnimEventToken::parse_strict("lg:1.5:0.0").is_err());
        assert!(AnimEventToken::parse_strict("lg:1.5:-0.1").is_err());
        assert!(AnimEventToken::parse_strict("cc:").is_err());
        assert!(AnimEventToken::parse_strict("ce:bad!kind").is_err());
        assert!(AnimEventToken::parse_strict("snd_").is_err());
        assert!(AnimEventToken::parse_strict("blur_").is_err());
        assert!(AnimEventToken::parse_strict("fire_").is_err());
        assert!(AnimEventToken::parse_strict("flame_").is_err());
        assert!(AnimEventToken::parse_strict("vfx_").is_err());
        assert!(AnimEventToken::parse_strict("vfx:").is_err());
        assert!(AnimEventToken::parse_strict("totally_bogus").is_err());
        assert!(AnimEventToken::parse_strict(&"a".repeat(32)).is_err());
        // Permissive parse wraps unknown cleanly.
        assert_eq!(AnimEventToken::parse("totally_bogus"), AnimEventToken::Unknown("totally_bogus".into()));
    }

    #[test]
    fn validates_mdl_names_and_stance_loops() {
        assert!(validate_mdl_name("s_redeemed_combat").is_ok());
        assert!(validate_mdl_name(&"a".repeat(31)).is_ok());
        assert!(validate_mdl_name(&"a".repeat(32)).is_err());
        assert!(validate_mdl_name("UpperCase").is_err());
        assert!(validate_mdl_name("").is_err());
        assert!(validate_mdl_name("non_ascii_\u{00e9}").is_err());

        for name in ["g2r2", "g2r7", "g3r4", "g4r6", "rk_stance_makashi_1h"] {
            assert!(is_stance_loop_clip(name), "{name} should be stance loop");
        }
        for name in ["g2r1", "rk_jab", "rk_elbow", "rk_sor_hvy", "rk_juyo_spin", "pause1"] {
            assert!(!is_stance_loop_clip(name), "{name} should not be stance loop");
        }
    }
}
