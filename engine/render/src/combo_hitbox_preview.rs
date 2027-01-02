//! Live Swept-Hitbox Preview Solver & Combat Move Catalog for the Custom Combo Builder UI.
//!
//! Reads real clip durations, hit windows, cancel windows, hitstop, split-clip crossfades, and
//! root-motion curves from [`tsl_anim::ClipMetadataCatalog`] and `pack/movesets/redeemed_combat.toml`,
//! then solves:
//! 1. Exact playback phase (`Windup`, `ActiveHitbox`, `CancelWindow`, `Recovery`) at any time `t`
//!    with slow-mo (`0.25x / 0.5x / 1.0x`), pause, and 60 Hz frame-stepping.
//! 2. Exact 3D swept hitbox geometry (`HitboxPreviewShape`: capsule `[origin -> tip]`, optional
//!    off-hand / double-blade secondary capsule, sweep arc wedges across `[t_active_start..t_active_end]`,
//!    reach in meters, sweep angle in degrees, vertical height band `Low / Mid / High / Aerial`, and
//!    GPU-ready wireframe + glowing ribbon overlay vertices).
//! 3. Full 5-slot custom combo chain timing, DPS, stamina cost, tactical tags, and seamless
//!    clip-to-clip playback sampling across `L1 -> L2 -> L3 -> L4 -> HVY`.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fs;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};
use toml_edit::{Document, Item, TableLike};
use tsl_anim::combo::UnarmedStyle;
use tsl_anim::{
    CancelKind, ClipMeta, ClipMetadataCatalog, DEFAULT_BUFFER_CROSSFADE_S, HitWindow,
    LightsaberForm, MeleeDiscipline, REDEEMED_COMBO_CROSSFADE_S, RootMotionSpec, WeaponWield,
};
use tsl_formats::mdl::Model;
use tsl_nwscript::commands::globals as nw_globals;

/// Number of Light combo slots (`L1..=L4`).
pub const COMBO_LIGHT_SLOTS: usize = 4;
/// Index of the Heavy / Finisher slot (`Slot 5`).
pub const COMBO_HEAVY_SLOT: usize = 4;
/// Total slots per custom combo chain (`4 Light + 1 Heavy/Finisher = 5`).
pub const COMBO_TOTAL_SLOTS: usize = 5;
/// Reference animation step rate used for frame display and frame-stepping.
pub const PREVIEW_FRAME_HZ: f32 = 60.0;

// ============================================================================
// 1. Style Categories, Unlock Flags & Height Bands
// ============================================================================

/// Top-level weapon/combat style tabs in the 2004 Grid Combo Builder (`LB` / `RB`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ComboStyleCategory {
    #[default]
    Unarmed,
    SingleBlade,
    DualWield,
    DoubleBlade,
}

impl ComboStyleCategory {
    pub const ALL: [Self; 4] = [
        Self::Unarmed,
        Self::SingleBlade,
        Self::DualWield,
        Self::DoubleBlade,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::Unarmed => 0,
            Self::SingleBlade => 1,
            Self::DualWield => 2,
            Self::DoubleBlade => 3,
        }
    }

    #[inline]
    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Unarmed),
            1 => Some(Self::SingleBlade),
            2 => Some(Self::DualWield),
            3 => Some(Self::DoubleBlade),
            _ => None,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unarmed => "UNARMED",
            Self::SingleBlade => "SINGLE BLADE",
            Self::DualWield => "DUAL WIELD",
            Self::DoubleBlade => "DOUBLE BLADE",
        }
    }

    #[inline]
    pub const fn short_code(self) -> &'static str {
        match self {
            Self::Unarmed => "U",
            Self::SingleBlade => "S",
            Self::DualWield => "D",
            Self::DoubleBlade => "B",
        }
    }

    pub fn from_short_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_uppercase().as_str() {
            "U" | "UNARMED" => Some(Self::Unarmed),
            "S" | "SINGLE" | "SINGLE_BLADE" => Some(Self::SingleBlade),
            "D" | "DUAL" | "DUAL_WIELD" => Some(Self::DualWield),
            "B" | "DOUBLE" | "DOUBLE_BLADE" => Some(Self::DoubleBlade),
            _ => None,
        }
    }

    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Unarmed => Self::SingleBlade,
            Self::SingleBlade => Self::DualWield,
            Self::DualWield => Self::DoubleBlade,
            Self::DoubleBlade => Self::Unarmed,
        }
    }

    #[inline]
    pub const fn prev(self) -> Self {
        match self {
            Self::Unarmed => Self::DoubleBlade,
            Self::SingleBlade => Self::Unarmed,
            Self::DualWield => Self::SingleBlade,
            Self::DoubleBlade => Self::DualWield,
        }
    }

    #[inline]
    pub const fn to_weapon_wield(self) -> WeaponWield {
        match self {
            Self::Unarmed => WeaponWield::UnarmedStyle,
            Self::SingleBlade => WeaponWield::OneHand,
            Self::DualWield => WeaponWield::DualWield,
            Self::DoubleBlade => WeaponWield::TwoHand,
        }
    }
}

/// Unarmed martial discipline sub-style mapped 1-to-1 with [`tsl_anim::combo::UnarmedStyle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnarmedSubStyle {
    EchaniBoxing,
    WingChunCenterline,
    TempestCapoeira,
    TerasKasiEightLimbs,
}

impl UnarmedSubStyle {
    pub const ALL: [Self; 4] = [
        Self::EchaniBoxing,
        Self::WingChunCenterline,
        Self::TempestCapoeira,
        Self::TerasKasiEightLimbs,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::EchaniBoxing => "Echani Boxing",
            Self::WingChunCenterline => "Wing Chun Centerline",
            Self::TempestCapoeira => "Tempest Capoeira",
            Self::TerasKasiEightLimbs => "Teras Kasi Eight Limbs",
        }
    }

    #[inline]
    pub const fn to_anim_style(self) -> UnarmedStyle {
        match self {
            Self::EchaniBoxing => UnarmedStyle::EchaniBoxing,
            Self::WingChunCenterline => UnarmedStyle::WingChunCenterline,
            Self::TempestCapoeira => UnarmedStyle::TempestCapoeira,
            Self::TerasKasiEightLimbs => UnarmedStyle::TerasKasiEightLimbs,
        }
    }

    #[inline]
    pub const fn unlock_hint(self) -> &'static str {
        match self {
            Self::EchaniBoxing => "Unlocked by default",
            Self::WingChunCenterline => "Unlock: Spar with Brianna / 207tel Ring",
            Self::TempestCapoeira => "Unlock: Win 207tel Cantina Fight Ring",
            Self::TerasKasiEightLimbs => "Unlock: Spar with Brianna / 207tel Ring",
        }
    }
}

/// Requirement gating whether a specific move is currently unlocked for custom combo assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveStyleRequirement {
    AlwaysUnlocked,
    Unarmed(UnarmedSubStyle),
    LightsaberForm(LightsaberForm),
    MeleeDiscipline(MeleeDiscipline),
    PolearmMastery,
}

impl MoveStyleRequirement {
    pub const fn default_unlock_hint(self) -> &'static str {
        match self {
            Self::AlwaysUnlocked => "Unlocked",
            Self::Unarmed(sub) => sub.unlock_hint(),
            Self::LightsaberForm(LightsaberForm::ShiiCho) => "Unlocked by default",
            Self::LightsaberForm(LightsaberForm::Makashi) => "Unlock: Learn Form II Makashi",
            Self::LightsaberForm(LightsaberForm::Soresu) => "Unlock: Learn Form III Soresu",
            Self::LightsaberForm(LightsaberForm::Ataru) => "Unlock: Learn Form IV Ataru",
            Self::LightsaberForm(LightsaberForm::Shien) => "Unlock: Learn Form V Djem So",
            Self::LightsaberForm(LightsaberForm::Niman) => "Unlock: Learn Form VI Niman",
            Self::LightsaberForm(LightsaberForm::Juyo) => "Unlock: Learn Form VII Juyo",
            Self::MeleeDiscipline(MeleeDiscipline::CriticalStrike) => {
                "Unlock: Master Critical Strike / Form VII Juyo"
            }
            Self::MeleeDiscipline(MeleeDiscipline::Power) => "Unlock: Improved Power Attack",
            Self::MeleeDiscipline(MeleeDiscipline::Flurry) => "Unlock: Improved Flurry",
            Self::MeleeDiscipline(MeleeDiscipline::Balanced) => "Unlocked by default",
            Self::PolearmMastery => "Unlock: Two-Handed Polearm Proficiency",
        }
    }
}

/// Extended `PR_*` global keys (`<= 21` ASCII bytes) queried for martial style unlocks.
pub const GLOBAL_UNLOCK_WING_CHUN: &str = "PR_STYLE_WING_CHUN";
pub const GLOBAL_UNLOCK_CAPOEIRA: &str = "PR_STYLE_CAPOEIRA";
pub const GLOBAL_UNLOCK_TERAS_KASI: &str = "PR_STYLE_TERAS_KASI";
pub const GLOBAL_RING_CHAMPION: &str = "PR_207TEL_RING_WIN";

const _: () = assert!(GLOBAL_UNLOCK_WING_CHUN.len() <= 21);
const _: () = assert!(GLOBAL_UNLOCK_CAPOEIRA.len() <= 21);
const _: () = assert!(GLOBAL_UNLOCK_TERAS_KASI.len() <= 21);
const _: () = assert!(GLOBAL_RING_CHAMPION.len() <= 21);

/// Tracks which martial arts disciplines, lightsaber forms, and weapon techniques the Exile has unlocked.
///
/// By default, **Echani Boxing** and baseline Form I Shii-Cho / Jar'Kai / Saberstaff moves are unlocked,
/// while Wing Chun, Tempest Capoeira, Teras Kasi, and advanced lightsaber forms require earned progression!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatUnlockFlags {
    pub echani_boxing: bool,
    pub wing_chun: bool,
    pub tempest_capoeira: bool,
    pub teras_kasi: bool,
    /// Per-form unlock flags ordered by [`LightsaberForm::ALL`] (`[ShiiCho, Makashi, Soresu, Ataru, Shien, Niman, Juyo]`).
    pub lightsaber_forms: [bool; 7],
    pub critical_strike_mastery: bool,
    pub polearm_mastery: bool,
}

impl Default for CombatUnlockFlags {
    fn default() -> Self {
        Self::starter_default()
    }
}

impl CombatUnlockFlags {
    /// Fresh-save / starter unlocks: Echani Boxing unlocked by default, Wing Chun / Tempest Capoeira /
    /// Teras Kasi LOCKED, Form I Shii-Cho unlocked, Forms II..VII LOCKED.
    pub const fn starter_default() -> Self {
        Self {
            echani_boxing: true,
            wing_chun: false,
            tempest_capoeira: false,
            teras_kasi: false,
            lightsaber_forms: [true, false, false, false, false, false, false],
            critical_strike_mastery: false,
            polearm_mastery: false,
        }
    }

    /// Sandbox / endgame unlocks: every martial discipline and lightsaber form unlocked.
    pub const fn all_unlocked() -> Self {
        Self {
            echani_boxing: true,
            wing_chun: true,
            tempest_capoeira: true,
            teras_kasi: true,
            lightsaber_forms: [true; 7],
            critical_strike_mastery: true,
            polearm_mastery: true,
        }
    }

    /// Reads earned martial-style unlock globals from `GLOBALVARS.res` (`Image::extended` / vanilla).
    /// Always guarantees `echani_boxing = true` and `ShiiCho = true`.
    pub fn from_globals(globals: &nw_globals::Image) -> Self {
        let mut flags = Self::starter_default();
        let read_flag = |key: &str| -> bool {
            let b = key.as_bytes();
            let Some(slot) = nw_globals::find(globals, b) else {
                return false;
            };
            let (kind, _) = nw_globals::kind_and_index(globals, slot);
            match kind {
                nw_globals::KIND_BOOLEAN => nw_globals::get_value_boolean(globals, b).1 != 0,
                nw_globals::KIND_NUMBER => nw_globals::get_value_number(globals, b).1 != 0,
                _ => false,
            }
        };
        if read_flag(GLOBAL_UNLOCK_WING_CHUN) {
            flags.wing_chun = true;
        }
        if read_flag(GLOBAL_UNLOCK_CAPOEIRA) || read_flag(GLOBAL_RING_CHAMPION) {
            flags.tempest_capoeira = true;
        }
        if read_flag(GLOBAL_UNLOCK_TERAS_KASI) {
            flags.teras_kasi = true;
        }
        flags
    }

    /// Grants a specific [`LightsaberForm`] unlock.
    pub fn unlock_form(&mut self, form: LightsaberForm) {
        if let Some(idx) = LightsaberForm::ALL.iter().position(|&f| f == form) {
            self.lightsaber_forms[idx] = true;
        }
    }

    /// Checks whether a [`LightsaberForm`] is unlocked.
    pub fn has_form(&self, form: LightsaberForm) -> bool {
        LightsaberForm::ALL
            .iter()
            .position(|&f| f == form)
            .is_some_and(|idx| self.lightsaber_forms[idx])
    }

    /// Grants a specific [`UnarmedSubStyle`] unlock.
    pub fn unlock_unarmed(&mut self, style: UnarmedSubStyle) {
        match style {
            UnarmedSubStyle::EchaniBoxing => self.echani_boxing = true,
            UnarmedSubStyle::WingChunCenterline => self.wing_chun = true,
            UnarmedSubStyle::TempestCapoeira => self.tempest_capoeira = true,
            UnarmedSubStyle::TerasKasiEightLimbs => self.teras_kasi = true,
        }
    }

    /// Evaluates whether `req` is satisfied by the player's current unlocks.
    pub fn is_requirement_met(&self, req: MoveStyleRequirement) -> bool {
        match req {
            MoveStyleRequirement::AlwaysUnlocked => true,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::EchaniBoxing) => self.echani_boxing,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::WingChunCenterline) => self.wing_chun,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TempestCapoeira) => self.tempest_capoeira,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TerasKasiEightLimbs) => self.teras_kasi,
            MoveStyleRequirement::LightsaberForm(form) => self.has_form(form),
            MoveStyleRequirement::MeleeDiscipline(MeleeDiscipline::CriticalStrike) => {
                self.critical_strike_mastery || self.has_form(LightsaberForm::Juyo)
            }
            MoveStyleRequirement::MeleeDiscipline(_) => true,
            MoveStyleRequirement::PolearmMastery => self.polearm_mastery,
        }
    }
}

/// Vertical strike elevation band for hitbox visualization and tactical readability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitHeightBand {
    Low,
    Mid,
    High,
    Aerial,
}

impl HitHeightBand {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Mid => "MID",
            Self::High => "HIGH",
            Self::Aerial => "AERIAL",
        }
    }

    /// Vertical `[z_low, z_high]` bounds in meters above the character's feet (`z = 0`).
    #[inline]
    pub const fn z_range_m(self) -> (f32, f32) {
        match self {
            Self::Low => (0.10, 0.62),
            Self::Mid => (0.72, 1.38),
            Self::High => (1.30, 1.92),
            Self::Aerial => (1.28, 2.32),
        }
    }

    #[inline]
    pub const fn center_z_m(self) -> f32 {
        let (lo, hi) = self.z_range_m();
        (lo + hi) * 0.5
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "mid" | "medium" | "torso" => Some(Self::Mid),
            "high" | "head" => Some(Self::High),
            "aerial" | "air" | "leap" => Some(Self::Aerial),
            _ => None,
        }
    }
}

/// Tactical combat property flags attached to a move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveFlags {
    pub is_heavy: bool,
    pub is_finisher: bool,
    pub stagger: bool,
    pub interrupt: bool,
    pub aoe_cleave: bool,
    pub guard_break: bool,
    pub multi_hit: bool,
    pub evade_cancelable: bool,
}

impl MoveFlags {
    /// Concise pure-ASCII tag summary for UI cards and telemetry strips.
    pub fn badge_summary(&self) -> String {
        let mut tags: Vec<&'static str> = Vec::with_capacity(6);
        if self.is_finisher {
            tags.push("FIN");
        } else if self.is_heavy {
            tags.push("HVY");
        } else {
            tags.push("LGT");
        }
        if self.guard_break {
            tags.push("GBR");
        }
        if self.stagger {
            tags.push("STG");
        }
        if self.interrupt {
            tags.push("INT");
        }
        if self.aoe_cleave {
            tags.push("AOE");
        }
        if self.multi_hit {
            tags.push("MULTI");
        }
        tags.join(" | ")
    }
}

// ============================================================================
// 2. MoveSpec & Real Catalog / Moveset TOML Ingestion
// ============================================================================

/// Complete combat move specification hydrated from [`ClipMetadataCatalog`] and `redeemed_combat.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveSpec {
    pub clip_id: String,
    pub display_name: String,
    pub short_name: String,
    pub category: ComboStyleCategory,
    pub sub_style_label: String,
    pub requirement: MoveStyleRequirement,
    pub unlock_hint: String,
    /// Effective playback duration in seconds (`length_s / tempo`).
    pub duration_s: f32,
    pub tempo: f32,
    /// Active hitbox sweep windows in effective playback seconds.
    pub hit_windows: Vec<HitWindow>,
    /// Combo cancel window `[start_s, end_s]` in effective playback seconds.
    pub cancel_combo_window: (f32, f32),
    /// Dodge/evade cancel window `[start_s, end_s]` in effective playback seconds.
    pub cancel_dodge_window: (f32, f32),
    pub hitstop_ms: u32,
    pub buffer_crossfade_s: f32,
    pub reach_m: f32,
    pub capsule_radius_m: f32,
    pub sweep_arc_deg: f32,
    /// Starting sweep yaw (degrees, relative to actor forward `+Y`, positive counter-clockwise).
    pub sweep_start_yaw_deg: f32,
    pub height_band: HitHeightBand,
    pub damage_mult: f32,
    pub base_damage: f32,
    pub stamina_cost: f32,
    pub lunge_m: f32,
    pub flags: MoveFlags,
    /// True when two simultaneous segments sweep (Dual Wield twin blades or Double Blade opposite ends).
    pub dual_segment: bool,
    /// True if hydrated from a real loaded clip or `redeemed_combat.toml` override.
    pub from_catalog: bool,
}

impl MoveSpec {
    /// Primary active hitbox span `(first_start_s, last_end_s)`.
    pub fn primary_active_span_s(&self) -> (f32, f32) {
        if let (Some(first), Some(last)) = (self.hit_windows.first(), self.hit_windows.last()) {
            (first.start_s, last.end_s.max(first.start_s))
        } else {
            let s = self.duration_s * 0.28;
            let e = self.duration_s * 0.56;
            (s, e)
        }
    }

    /// Expected damage output of this strike (`base_damage * damage_mult`).
    #[inline]
    pub fn effective_damage(&self) -> f32 {
        self.base_damage * self.damage_mult
    }

    /// Total frames at 60 Hz (`round(duration_s * 60)`).
    #[inline]
    pub fn total_frames_60hz(&self) -> u32 {
        (self.duration_s * PREVIEW_FRAME_HZ).round().max(1.0) as u32
    }

    /// Active hitbox frame count at 60 Hz across all hit windows.
    pub fn active_frames_60hz(&self) -> u32 {
        let active_s: f32 = self
            .hit_windows
            .iter()
            .map(|w| (w.end_s - w.start_s).max(0.0))
            .sum();
        (active_s * PREVIEW_FRAME_HZ).round().max(1.0) as u32
    }
}

/// Indexed catalog of all browsable combat moves across all 4 weapon style tabs.
#[derive(Clone, Debug)]
pub struct MoveCatalog {
    moves: Vec<MoveSpec>,
    by_clip: HashMap<String, usize>,
}

impl Default for MoveCatalog {
    fn default() -> Self {
        Self::from_catalog_and_toml(None, None)
    }
}

impl MoveCatalog {
    /// Builds a [`MoveCatalog`] by starting from Project Redemption's authentic combat move table,
    /// applying any live [`ClipMetadataCatalog`] timing/event/root-motion metadata, and overlaying
    /// any `redeemed_combat.toml` moveset declarations (including newly authored clips!).
    pub fn from_catalog_and_toml(
        anim_catalog: Option<&ClipMetadataCatalog>,
        moveset_toml: Option<&str>,
    ) -> Self {
        let mut merged_anim = anim_catalog.cloned().unwrap_or_default();
        if let Some(toml_str) = moveset_toml {
            let _ = merged_anim.apply_moveset_toml(toml_str);
        }

        let mut moves = builtin_redeemed_moves();
        let mut by_clip: HashMap<String, usize> = moves
            .iter()
            .enumerate()
            .map(|(i, m)| (m.clip_id.clone(), i))
            .collect();

        // 1. Hydrate all built-in moves with real ClipMeta timings, windows, hitstop, and root motion.
        for mv in &mut moves {
            if let Some(meta) = merged_anim.get(&mv.clip_id) {
                hydrate_move_from_clip_meta(mv, meta);
            }
        }

        // 2. Apply optional extended combat attributes from `redeemed_combat.toml`, and ingest any
        //    newly declared `[clip."..."]` combat strikes (e.g. new Teras Kasi animations!).
        if let Some(toml_str) = moveset_toml
            && let Ok(doc) = Document::parse(toml_str)
            && let Some(clip_tbl) = doc.as_table().get("clip").and_then(Item::as_table_like)
        {
            for (raw_name, item) in clip_tbl.iter() {
                let Some(spec_tbl) = item.as_table_like() else {
                    continue;
                };
                let key = raw_name.trim().to_ascii_lowercase();
                if key.is_empty() || is_non_attack_clip(&key) {
                    continue;
                }
                if let Some(&idx) = by_clip.get(&key) {
                    apply_extended_toml_fields(&mut moves[idx], spec_tbl);
                    if let Some(meta) = merged_anim.get(&key) {
                        hydrate_move_from_clip_meta(&mut moves[idx], meta);
                    }
                } else {
                    let mut extra = synthesize_move_from_toml(&key, spec_tbl);
                    if let Some(meta) = merged_anim.get(&key) {
                        hydrate_move_from_clip_meta(&mut extra, meta);
                    }
                    let idx = moves.len();
                    moves.push(extra);
                    by_clip.insert(key, idx);
                }
            }
        }

        // 3. Also auto-ingest any additional attack clips present in a loaded MDL `ClipMetadataCatalog`
        //    (e.g. future `rk_tk_*` Teras Kasi clips added on sibling animation branches!).
        for clip_name in merged_anim.clip_names() {
            let key = clip_name.to_ascii_lowercase();
            if by_clip.contains_key(&key) || is_non_attack_clip(&key) {
                continue;
            }
            let Some(meta) = merged_anim.get(&key) else {
                continue;
            };
            if meta.hit_windows.is_empty() && meta.hit_times_s.is_empty() {
                continue;
            }
            if let Some(mut extra) = synthesize_move_from_clip_meta(&key, meta) {
                hydrate_move_from_clip_meta(&mut extra, meta);
                let idx = moves.len();
                moves.push(extra);
                by_clip.insert(key, idx);
            }
        }

        Self { moves, by_clip }
    }

    /// Discovers `pack/movesets/redeemed_combat.toml` and `pack/s_redeemed_combat.mdl` if present on disk
    /// (gracefully falling back to the built-in catalog when absent in CI/minimal environments).
    pub fn load_default_from_pack(pack_dir: Option<&Path>) -> Self {
        let resolved_dir = pack_dir
            .map(Path::to_path_buf)
            .or_else(crate::discover_pack_dir);
        let mut anim_cat = ClipMetadataCatalog::new();
        let mut toml_content: Option<String> = None;

        if let Some(dir) = resolved_dir {
            let mdl_path = dir.join("s_redeemed_combat.mdl");
            if mdl_path.is_file()
                && let Ok(mdl_bytes) = fs::read(&mdl_path)
            {
                let mdx_bytes = fs::read(mdl_path.with_extension("mdx")).unwrap_or_default();
                if let Ok(model) = Model::load(&mdl_bytes, &mdx_bytes) {
                    anim_cat.ingest_model(&model);
                }
            }
            let toml_path = dir.join("movesets").join("redeemed_combat.toml");
            if toml_path.is_file()
                && let Ok(text) = fs::read_to_string(&toml_path)
            {
                toml_content = Some(text);
            }
        }

        let cat_opt = (!anim_cat.is_empty()).then_some(&anim_cat);
        Self::from_catalog_and_toml(cat_opt, toml_content.as_deref())
    }

    pub fn all_moves(&self) -> &[MoveSpec] {
        &self.moves
    }

    pub fn len(&self) -> usize {
        self.moves.len()
    }

    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    pub fn get(&self, clip_id: &str) -> Option<&MoveSpec> {
        let key = clip_id.trim().to_ascii_lowercase();
        self.by_clip.get(&key).and_then(|&i| self.moves.get(i))
    }

    /// Returns all moves belonging to `category` (both unlocked and locked, unlocked ordered first
    /// within each discipline so players immediately see usable moves while locked disciplines stay visible).
    pub fn moves_for_category(&self, category: ComboStyleCategory) -> Vec<&MoveSpec> {
        self.moves
            .iter()
            .filter(|m| m.category == category)
            .collect()
    }

    /// Returns only unlocked moves in `category` under `unlocks`.
    pub fn unlocked_moves_for_category(
        &self,
        category: ComboStyleCategory,
        unlocks: &CombatUnlockFlags,
    ) -> Vec<&MoveSpec> {
        self.moves
            .iter()
            .filter(|m| m.category == category && unlocks.is_requirement_met(m.requirement))
            .collect()
    }

    /// Default valid 5-slot starter combo (`4 Light + 1 Heavy/Finisher`) for `category`
    /// using strictly moves unlocked under `unlocks`.
    pub fn default_chain_for(
        &self,
        category: ComboStyleCategory,
        unlocks: &CombatUnlockFlags,
    ) -> ComboChainSpec {
        let preferred: [&str; COMBO_TOTAL_SLOTS] = match category {
            ComboStyleCategory::Unarmed => [
                "rk_jab",
                "rk_cross",
                "rk_ua_hook",
                "rk_ua_upper",
                "rk_roundhouse",
            ],
            ComboStyleCategory::SingleBlade => [
                "rk_ls_l1",
                "rk_ls_l2",
                "rk_ls_l3",
                "rk_ls_l4",
                "rk_ls_hvy_cleave",
            ],
            ComboStyleCategory::DualWield => [
                "rk_dw_l1",
                "rk_dw_l2",
                "rk_dw_l3",
                "rk_dw_l4",
                "rk_dw_spin",
            ],
            ComboStyleCategory::DoubleBlade => [
                "rk_st_l1",
                "rk_st_l2",
                "rk_st_l3",
                "rk_st_l4",
                "rk_st_spin",
            ],
        };
        let mut slots: [Option<String>; COMBO_TOTAL_SLOTS] = Default::default();
        let fallback = self.unlocked_moves_for_category(category, unlocks);
        for (idx, clip) in preferred.iter().enumerate() {
            if let Some(m) = self.get(clip)
                && unlocks.is_requirement_met(m.requirement)
            {
                slots[idx] = Some(m.clip_id.clone());
            } else if let Some(fb) = fallback.get(idx % fallback.len().max(1)) {
                slots[idx] = Some(fb.clip_id.clone());
            }
        }
        ComboChainSpec { category, slots }
    }
}

fn is_non_attack_clip(lower: &str) -> bool {
    lower.ends_with("tran")
        || lower.starts_with("rk_stance")
        || lower.ends_with("_stance")
        || lower.ends_with("_guard")
        || lower.ends_with("_run")
        || lower.starts_with("rk_run_")
        || lower.starts_with("rk_evade")
        || lower.contains("stagger")
        || lower.starts_with("rk_blaster_")
        || lower.starts_with("rk_gunkata_")
        || matches!(
            lower,
            "g2r1" | "g2r2" | "g2r3" | "g2r4" | "g2r5" | "g2r6" | "g2r7"
                | "g3r1" | "g4r1" | "g8r1" | "g10r1" | "walk" | "run" | "pause1"
        )
}

fn hydrate_move_from_clip_meta(mv: &mut MoveSpec, meta: &ClipMeta) {
    let tempo = if meta.tempo.is_finite() && meta.tempo > 0.05 {
        meta.tempo
    } else {
        mv.tempo.max(0.25)
    };
    mv.tempo = tempo;
    if meta.length_s.is_finite() && meta.length_s > 0.05 {
        mv.duration_s = (meta.length_s / tempo).clamp(0.18, 4.0);
    } else if (tempo - 1.0).abs() > 1e-4 {
        // TOML override without MDL clip length: scale authored base duration by tempo.
        mv.duration_s = (mv.duration_s / tempo).clamp(0.18, 4.0);
    }

    let scale_window = |start_s: f32, end_s: f32| -> (f32, f32) {
        if meta.length_s > 0.05 {
            let s = (start_s / tempo).clamp(0.0, mv.duration_s);
            let e = (end_s / tempo).clamp(s, mv.duration_s);
            (s, e)
        } else if start_s >= 0.0 && end_s <= 1.0 && end_s >= start_s {
            (start_s * mv.duration_s, end_s * mv.duration_s)
        } else {
            let s = start_s.clamp(0.0, mv.duration_s);
            let e = end_s.clamp(s, mv.duration_s);
            (s, e)
        }
    };

    if !meta.hit_windows.is_empty() {
        mv.hit_windows = meta
            .hit_windows
            .iter()
            .map(|w| {
                let (s, e) = scale_window(w.start_s, w.end_s);
                HitWindow { index: w.index, start_s: s, end_s: e.max(s + 0.016) }
            })
            .collect();
        if mv.hit_windows.len() > 1 {
            mv.flags.multi_hit = true;
        }
    } else if !meta.hit_times_s.is_empty() {
        let half = (mv.duration_s * 0.09).clamp(0.04, 0.11);
        mv.hit_windows = meta
            .hit_times_s
            .iter()
            .enumerate()
            .map(|(idx, &t)| {
                let center = if meta.length_s > 0.05 { t / tempo } else { t };
                let s = (center - half * 0.6).clamp(0.0, mv.duration_s);
                let e = (center + half * 1.1).clamp(s + 0.02, mv.duration_s);
                HitWindow { index: (idx + 1) as u16, start_s: s, end_s: e }
            })
            .collect();
        if mv.hit_windows.len() > 1 {
            mv.flags.multi_hit = true;
        }
    }

    if let Some(cw) = meta.cancel_windows.iter().find(|w| w.kind == CancelKind::Combo) {
        mv.cancel_combo_window = scale_window(cw.start_s, cw.end_s);
    }
    if let Some(dw) = meta.cancel_windows.iter().find(|w| w.kind == CancelKind::Dodge) {
        mv.cancel_dodge_window = scale_window(dw.start_s, dw.end_s);
        mv.flags.evade_cancelable = true;
    }
    if let Some(hs) = meta.hitstop_ms {
        mv.hitstop_ms = hs;
    }
    if meta.split_chain.buffer_crossfade_s > 0.0 {
        mv.buffer_crossfade_s = meta.split_chain.buffer_crossfade_s;
    }
    match &meta.root_motion {
        RootMotionSpec::RootDummy(curve) => {
            mv.lunge_m = curve.max_xy_reach.clamp(0.0, 2.5);
        }
        RootMotionSpec::ParametricCurve { distance, .. } => {
            mv.lunge_m = distance.abs().clamp(0.0, 2.5);
        }
        RootMotionSpec::None => {}
    }
    mv.from_catalog = true;
}

fn opt_toml_f32(table: &dyn TableLike, key: &str) -> Option<f32> {
    table
        .get(key)
        .and_then(|i| i.as_float().or_else(|| i.as_integer().map(|v| v as f64)))
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
}

fn opt_toml_bool(table: &dyn TableLike, key: &str) -> Option<bool> {
    table.get(key).and_then(Item::as_bool)
}

fn apply_extended_toml_fields(mv: &mut MoveSpec, spec: &dyn TableLike) {
    if let Some(name) = spec.get("display_name").and_then(Item::as_str)
        && name.is_ascii()
        && !name.trim().is_empty()
    {
        mv.display_name = name.trim().to_string();
    }
    if let Some(short) = spec.get("short_name").and_then(Item::as_str)
        && short.is_ascii()
        && !short.trim().is_empty()
    {
        mv.short_name = short.trim().to_ascii_uppercase();
    }
    if let Some(hint) = spec.get("unlock_hint").and_then(Item::as_str)
        && hint.is_ascii()
        && !hint.trim().is_empty()
    {
        mv.unlock_hint = hint.trim().to_string();
    }
    if let Some(len) = opt_toml_f32(spec, "length_s")
        && len > 0.05
    {
        mv.duration_s = (len / mv.tempo.max(0.25)).clamp(0.18, 4.0);
    }
    if let Some(r) = opt_toml_f32(spec, "reach_m")
        && r > 0.2
    {
        mv.reach_m = r.clamp(0.4, 3.0);
    }
    if let Some(arc) = opt_toml_f32(spec, "sweep_arc_deg")
        && arc > 5.0
    {
        mv.sweep_arc_deg = arc.clamp(15.0, 360.0);
    }
    if let Some(dm) = opt_toml_f32(spec, "damage_mult")
        && dm > 0.1
    {
        mv.damage_mult = dm.clamp(0.25, 4.0);
    }
    if let Some(st) = opt_toml_f32(spec, "stamina_cost")
        && st >= 0.0
    {
        mv.stamina_cost = st.clamp(0.0, 100.0);
    }
    if let Some(hb) = spec
        .get("height_band")
        .and_then(Item::as_str)
        .and_then(HitHeightBand::parse)
    {
        mv.height_band = hb;
    }
    if let Some(b) = opt_toml_bool(spec, "is_heavy") {
        mv.flags.is_heavy = b;
    }
    if let Some(b) = opt_toml_bool(spec, "is_finisher") {
        mv.flags.is_finisher = b;
    }
    if let Some(b) = opt_toml_bool(spec, "stagger") {
        mv.flags.stagger = b;
    }
    if let Some(b) = opt_toml_bool(spec, "interrupt") {
        mv.flags.interrupt = b;
    }
    if let Some(b) = opt_toml_bool(spec, "aoe") {
        mv.flags.aoe_cleave = b;
    }
    if let Some(b) = opt_toml_bool(spec, "guard_break") {
        mv.flags.guard_break = b;
    }
}

fn classify_extra_clip(clip_id: &str) -> (ComboStyleCategory, &'static str, MoveStyleRequirement, bool) {
    if clip_id.starts_with("rk_tk_") || clip_id.contains("teras") {
        (
            ComboStyleCategory::Unarmed,
            "Teras Kasi Eight Limbs",
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TerasKasiEightLimbs),
            false,
        )
    } else if clip_id.starts_with("rk_wc_") {
        (
            ComboStyleCategory::Unarmed,
            "Wing Chun Centerline",
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::WingChunCenterline),
            false,
        )
    } else if clip_id.starts_with("rk_cap_") {
        (
            ComboStyleCategory::Unarmed,
            "Tempest Capoeira",
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TempestCapoeira),
            false,
        )
    } else if clip_id.starts_with("rk_ua_") {
        (
            ComboStyleCategory::Unarmed,
            "Echani Boxing",
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::EchaniBoxing),
            false,
        )
    } else if clip_id.starts_with("rk_dw_crit_") {
        (
            ComboStyleCategory::DualWield,
            "Jar'Kai Assassin Crit",
            MoveStyleRequirement::MeleeDiscipline(MeleeDiscipline::CriticalStrike),
            true,
        )
    } else if clip_id.starts_with("rk_dw") || clip_id.starts_with("f4a") || clip_id.starts_with("g4a") {
        (
            ComboStyleCategory::DualWield,
            "Jar'Kai Dual",
            MoveStyleRequirement::AlwaysUnlocked,
            true,
        )
    } else if clip_id.starts_with("rk_pole_") {
        (
            ComboStyleCategory::DoubleBlade,
            "Polearm Mastery",
            MoveStyleRequirement::PolearmMastery,
            false,
        )
    } else if clip_id.starts_with("rk_st_") || clip_id.starts_with("f3a") || clip_id.starts_with("g3a") {
        (
            ComboStyleCategory::DoubleBlade,
            "Saberstaff",
            MoveStyleRequirement::AlwaysUnlocked,
            true,
        )
    } else {
        (
            ComboStyleCategory::SingleBlade,
            "Form I Shii-Cho",
            MoveStyleRequirement::LightsaberForm(LightsaberForm::ShiiCho),
            false,
        )
    }
}

fn prettify_clip_id(clip_id: &str) -> (String, String) {
    let trimmed = clip_id
        .trim_start_matches("rk_")
        .trim_start_matches("ua_")
        .trim_start_matches("tk_");
    let words: Vec<String> = trimmed
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), cs.as_str()),
                None => String::new(),
            }
        })
        .collect();
    let display = if words.is_empty() {
        clip_id.to_ascii_uppercase()
    } else {
        words.join(" ")
    };
    let mut short = display.to_ascii_uppercase();
    if short.len() > 11 {
        short.truncate(11);
    }
    (display, short)
}

fn synthesize_move_from_toml(clip_id: &str, spec: &dyn TableLike) -> MoveSpec {
    let (category, sub_style, req, dual_segment) = classify_extra_clip(clip_id);
    let (display_name, short_name) = prettify_clip_id(clip_id);
    let is_heavy = clip_id.contains("hvy") || clip_id.contains("spin") || clip_id.contains("crush");
    let reach_m = match category {
        ComboStyleCategory::Unarmed => 0.92,
        ComboStyleCategory::SingleBlade => 1.22,
        ComboStyleCategory::DualWield => 1.16,
        ComboStyleCategory::DoubleBlade => 1.32,
    };
    let mut mv = MoveSpec {
        clip_id: clip_id.to_string(),
        display_name,
        short_name,
        category,
        sub_style_label: sub_style.to_string(),
        requirement: req,
        unlock_hint: req.default_unlock_hint().to_string(),
        duration_s: if is_heavy { 0.72 } else { 0.56 },
        tempo: 1.0,
        hit_windows: vec![HitWindow { index: 1, start_s: 0.16, end_s: 0.34 }],
        cancel_combo_window: (0.35, 0.52),
        cancel_dodge_window: (0.0, 0.14),
        hitstop_ms: if is_heavy { 65 } else { 42 },
        buffer_crossfade_s: REDEEMED_COMBO_CROSSFADE_S,
        reach_m,
        capsule_radius_m: if category == ComboStyleCategory::Unarmed { 0.23 } else { 0.19 },
        sweep_arc_deg: if clip_id.contains("spin") { 310.0 } else { 110.0 },
        sweep_start_yaw_deg: -55.0,
        height_band: if clip_id.contains("low") {
            HitHeightBand::Low
        } else if clip_id.contains("high") || clip_id.contains("upper") {
            HitHeightBand::High
        } else {
            HitHeightBand::Mid
        },
        damage_mult: if is_heavy { 1.48 } else { 1.08 },
        base_damage: 24.0,
        stamina_cost: if is_heavy { 16.0 } else { 9.0 },
        lunge_m: 0.35,
        flags: MoveFlags {
            is_heavy,
            is_finisher: clip_id.contains("spin") || clip_id.contains("fin"),
            stagger: is_heavy,
            interrupt: false,
            aoe_cleave: clip_id.contains("spin") || clip_id.contains("sweep"),
            guard_break: is_heavy,
            multi_hit: false,
            evade_cancelable: true,
        },
        dual_segment,
        from_catalog: true,
    };
    apply_extended_toml_fields(&mut mv, spec);
    mv
}

fn synthesize_move_from_clip_meta(clip_id: &str, meta: &ClipMeta) -> Option<MoveSpec> {
    if !clip_id.starts_with("rk_") {
        return None;
    }
    let (category, sub_style, req, dual_segment) = classify_extra_clip(clip_id);
    let (display_name, short_name) = prettify_clip_id(clip_id);
    let is_heavy = clip_id.contains("hvy") || clip_id.contains("spin") || clip_id.contains("crush");
    let dur = meta.effective_duration_s().clamp(0.25, 3.0);
    Some(MoveSpec {
        clip_id: clip_id.to_string(),
        display_name,
        short_name,
        category,
        sub_style_label: sub_style.to_string(),
        requirement: req,
        unlock_hint: req.default_unlock_hint().to_string(),
        duration_s: dur,
        tempo: meta.tempo,
        hit_windows: vec![HitWindow { index: 1, start_s: dur * 0.25, end_s: dur * 0.52 }],
        cancel_combo_window: (dur * 0.54, dur * 0.92),
        cancel_dodge_window: (0.0, dur * 0.22),
        hitstop_ms: meta.hitstop_ms.unwrap_or(if is_heavy { 65 } else { 42 }),
        buffer_crossfade_s: meta.split_chain.buffer_crossfade_s,
        reach_m: match category {
            ComboStyleCategory::Unarmed => 0.94,
            ComboStyleCategory::SingleBlade => 1.24,
            ComboStyleCategory::DualWield => 1.18,
            ComboStyleCategory::DoubleBlade => 1.34,
        },
        capsule_radius_m: if category == ComboStyleCategory::Unarmed { 0.23 } else { 0.19 },
        sweep_arc_deg: if clip_id.contains("spin") { 320.0 } else { 115.0 },
        sweep_start_yaw_deg: -58.0,
        height_band: if clip_id.contains("low") {
            HitHeightBand::Low
        } else if clip_id.contains("leap") || clip_id.contains("air") {
            HitHeightBand::Aerial
        } else {
            HitHeightBand::Mid
        },
        damage_mult: if is_heavy { 1.50 } else { 1.10 },
        base_damage: 25.0,
        stamina_cost: if is_heavy { 16.0 } else { 9.0 },
        lunge_m: 0.35,
        flags: MoveFlags {
            is_heavy,
            is_finisher: clip_id.contains("spin"),
            stagger: is_heavy,
            interrupt: false,
            aoe_cleave: clip_id.contains("spin") || clip_id.contains("sweep"),
            guard_break: is_heavy,
            multi_hit: meta.hit_windows.len() > 1 || meta.hit_times_s.len() > 1,
            evade_cancelable: true,
        },
        dual_segment,
        from_catalog: true,
    })
}

#[allow(clippy::too_many_arguments)]
fn mv(
    clip_id: &str,
    display_name: &str,
    short_name: &str,
    category: ComboStyleCategory,
    sub_style_label: &str,
    requirement: MoveStyleRequirement,
    duration_s: f32,
    active_window: (f32, f32),
    cancel_combo: (f32, f32),
    reach_m: f32,
    sweep_arc_deg: f32,
    sweep_start_yaw_deg: f32,
    height_band: HitHeightBand,
    damage_mult: f32,
    base_damage: f32,
    stamina_cost: f32,
    lunge_m: f32,
    flags: MoveFlags,
    dual_segment: bool,
) -> MoveSpec {
    MoveSpec {
        clip_id: clip_id.to_string(),
        display_name: display_name.to_string(),
        short_name: short_name.to_string(),
        category,
        sub_style_label: sub_style_label.to_string(),
        requirement,
        unlock_hint: requirement.default_unlock_hint().to_string(),
        duration_s,
        tempo: 1.0,
        hit_windows: vec![HitWindow {
            index: 1,
            start_s: active_window.0,
            end_s: active_window.1,
        }],
        cancel_combo_window: cancel_combo,
        cancel_dodge_window: (0.0, (active_window.0 * 0.85).max(0.06)),
        hitstop_ms: if flags.is_finisher {
            78
        } else if flags.is_heavy {
            64
        } else {
            40
        },
        buffer_crossfade_s: if flags.is_heavy {
            REDEEMED_COMBO_CROSSFADE_S
        } else {
            DEFAULT_BUFFER_CROSSFADE_S
        },
        reach_m,
        capsule_radius_m: if category == ComboStyleCategory::Unarmed { 0.23 } else { 0.19 },
        sweep_arc_deg,
        sweep_start_yaw_deg,
        height_band,
        damage_mult,
        base_damage,
        stamina_cost,
        lunge_m,
        flags,
        dual_segment,
        from_catalog: false,
    }
}

fn builtin_redeemed_moves() -> Vec<MoveSpec> {
    use ComboStyleCategory::{DoubleBlade, DualWield, SingleBlade, Unarmed};
    use HitHeightBand::{Aerial, High, Low, Mid};
    use LightsaberForm::{Ataru, Juyo, Makashi, Niman, Shien, ShiiCho, Soresu};
    use MoveStyleRequirement as Req;
    use UnarmedSubStyle::{
        EchaniBoxing, TempestCapoeira, TerasKasiEightLimbs, WingChunCenterline,
    };

    let lgt = MoveFlags { evade_cancelable: true, ..MoveFlags::default() };
    let lgt_int = MoveFlags { interrupt: true, evade_cancelable: true, ..MoveFlags::default() };
    let lgt_stg = MoveFlags { stagger: true, evade_cancelable: true, ..MoveFlags::default() };
    let lgt_multi = MoveFlags { multi_hit: true, evade_cancelable: true, ..MoveFlags::default() };
    let lgt_aoe = MoveFlags { stagger: true, aoe_cleave: true, evade_cancelable: true, ..MoveFlags::default() };
    let hvy_gbr = MoveFlags {
        is_heavy: true,
        stagger: true,
        guard_break: true,
        evade_cancelable: true,
        ..MoveFlags::default()
    };
    let hvy_int = MoveFlags {
        is_heavy: true,
        interrupt: true,
        guard_break: true,
        evade_cancelable: true,
        ..MoveFlags::default()
    };
    let fin_aoe = MoveFlags {
        is_heavy: true,
        is_finisher: true,
        stagger: true,
        aoe_cleave: true,
        guard_break: true,
        evade_cancelable: false,
        ..MoveFlags::default()
    };
    let fin_crush = MoveFlags {
        is_heavy: true,
        is_finisher: true,
        stagger: true,
        interrupt: true,
        guard_break: true,
        evade_cancelable: false,
        ..MoveFlags::default()
    };

    vec![
        // ==================== UNARMED: ECHANI BOXING (UNLOCKED DEFAULT) ====================
        mv("rk_jab", "Echani Snap Jab", "SNAP JAB", Unarmed, "Echani Boxing", Req::Unarmed(EchaniBoxing), 0.46, (0.12, 0.23), (0.24, 0.43), 0.86, 36.0, -18.0, Mid, 0.90, 18.0, 6.0, 0.26, lgt_int, false),
        mv("rk_cross", "Straight Power Cross", "PWR CROSS", Unarmed, "Echani Boxing", Req::Unarmed(EchaniBoxing), 0.52, (0.15, 0.28), (0.29, 0.48), 0.94, 46.0, -20.0, Mid, 1.08, 21.0, 8.0, 0.34, lgt, false),
        mv("rk_ua_hook", "Echani Lead Hook", "LEAD HOOK", Unarmed, "Echani Boxing", Req::Unarmed(EchaniBoxing), 0.56, (0.17, 0.31), (0.33, 0.52), 0.84, 102.0, -56.0, Mid, 1.18, 23.0, 9.0, 0.28, lgt_stg, false),
        mv("rk_ua_upper", "Rising Uppercut", "UPPERCUT", Unarmed, "Echani Boxing", Req::Unarmed(EchaniBoxing), 0.64, (0.19, 0.35), (0.37, 0.59), 0.82, 64.0, -32.0, High, 1.38, 26.0, 13.0, 0.32, hvy_gbr, false),
        mv("rk_roundhouse", "Echani Roundhouse", "ROUNDHOUSE", Unarmed, "Echani Boxing", Req::Unarmed(EchaniBoxing), 0.74, (0.23, 0.42), (0.44, 0.68), 1.14, 152.0, -76.0, High, 1.56, 28.0, 16.0, 0.42, fin_aoe, false),

        // ==================== UNARMED: WING CHUN CENTERLINE ====================
        mv("rk_ua_palm", "Centerline Palm", "CNTR PALM", Unarmed, "Wing Chun Centerline", Req::Unarmed(WingChunCenterline), 0.44, (0.11, 0.22), (0.23, 0.41), 0.84, 38.0, -19.0, Mid, 0.96, 19.0, 6.0, 0.25, lgt_int, false),
        mv("rk_ua_teep", "Centerline Stop-Kick", "STOP TEEP", Unarmed, "Wing Chun Centerline", Req::Unarmed(WingChunCenterline), 0.58, (0.17, 0.31), (0.33, 0.53), 1.12, 42.0, -21.0, Mid, 1.30, 24.0, 11.0, 0.30, hvy_int, false),
        mv("rk_backfist", "Whip Backfist", "BACKFIST", Unarmed, "Wing Chun Centerline", Req::Unarmed(WingChunCenterline), 0.50, (0.14, 0.27), (0.28, 0.46), 0.90, 118.0, 52.0, High, 1.10, 21.0, 8.0, 0.32, lgt, false),

        // ==================== UNARMED: TEMPEST CAPOEIRA ====================
        mv("rk_low_sweep", "Rasteira Low Sweep", "LOW SWEEP", Unarmed, "Tempest Capoeira", Req::Unarmed(TempestCapoeira), 0.62, (0.19, 0.37), (0.39, 0.57), 1.16, 176.0, -88.0, Low, 1.20, 22.0, 11.0, 0.40, lgt_aoe, false),
        mv("rk_ua_sidekick", "Chapa Side Kick", "SIDE KICK", Unarmed, "Tempest Capoeira", Req::Unarmed(TempestCapoeira), 0.60, (0.18, 0.34), (0.36, 0.56), 1.18, 54.0, -27.0, Mid, 1.28, 24.0, 11.0, 0.45, lgt_stg, false),
        mv("rk_spin_heel", "Meia Lua Spin Heel", "SPIN HEEL", Unarmed, "Tempest Capoeira", Req::Unarmed(TempestCapoeira), 0.78, (0.25, 0.47), (0.49, 0.72), 1.20, 215.0, -108.0, High, 1.68, 30.0, 18.0, 0.50, fin_aoe, false),

        // ==================== UNARMED: TERAS KASI EIGHT LIMBS ====================
        mv("rk_elbow", "Slashing Sok Elbow", "SOK ELBOW", Unarmed, "Teras Kasi Eight Limbs", Req::Unarmed(TerasKasiEightLimbs), 0.48, (0.13, 0.25), (0.27, 0.45), 0.74, 108.0, -54.0, Mid, 1.24, 24.0, 9.0, 0.30, lgt_int, false),
        mv("rk_knee", "Clinch Spear Knee", "SPEAR KNEE", Unarmed, "Teras Kasi Eight Limbs", Req::Unarmed(TerasKasiEightLimbs), 0.56, (0.16, 0.31), (0.33, 0.52), 0.76, 48.0, -24.0, Mid, 1.38, 26.0, 12.0, 0.38, hvy_gbr, false),
        mv("rk_ua_low_punish", "Teras Kasi Crush", "TK CRUSH", Unarmed, "Teras Kasi Eight Limbs", Req::Unarmed(TerasKasiEightLimbs), 0.72, (0.22, 0.42), (0.44, 0.66), 0.88, 92.0, -46.0, Low, 1.82, 30.0, 19.0, 0.44, fin_crush, false),

        // ==================== SINGLE BLADE (FORMS I..VII) ====================
        mv("rk_ls_l1", "Shii-Cho Diagonal Cut", "DIAG CUT", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.58, (0.16, 0.32), (0.34, 0.54), 1.22, 118.0, -59.0, Mid, 1.00, 26.0, 8.0, 0.36, lgt, false),
        mv("rk_ls_l2", "Reverse Cross-Slash", "REV SLASH", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.56, (0.15, 0.31), (0.33, 0.52), 1.22, 124.0, 62.0, Mid, 1.06, 26.0, 8.0, 0.34, lgt, false),
        mv("rk_ls_l3", "Obi-Ani Flourish Cut", "OBI-ANI", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.64, (0.18, 0.38), (0.40, 0.59), 1.25, 148.0, -74.0, Mid, 1.14, 27.0, 10.0, 0.42, lgt_multi, false),
        mv("rk_ls_l4", "Rising Sarlacc Arc", "RISING ARC", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.62, (0.18, 0.36), (0.38, 0.58), 1.24, 132.0, -66.0, High, 1.22, 28.0, 11.0, 0.38, lgt_stg, false),
        mv("rk_ls_hvy_cleave", "Sundering Overhead", "HVY CLEAVE", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.78, (0.25, 0.45), (0.47, 0.72), 1.32, 130.0, -65.0, High, 1.64, 32.0, 16.0, 0.48, fin_crush, false),
        mv("rk_ls_hvy_thrust", "Centerline Piercer", "PIERCER", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.68, (0.20, 0.37), (0.39, 0.63), 1.38, 34.0, -17.0, Mid, 1.46, 30.0, 14.0, 0.56, hvy_int, false),
        mv("rk_ls_hvy_spin", "Cyclone Blade Sweep", "SPIN CLEAVE", SingleBlade, "Form I Shii-Cho", Req::LightsaberForm(ShiiCho), 0.80, (0.24, 0.50), (0.52, 0.74), 1.34, 315.0, -158.0, Mid, 1.60, 31.0, 18.0, 0.44, fin_aoe, false),

        mv("rk_mak_l1", "Makashi Fencing Flick", "MAK FLICK", SingleBlade, "Form II Makashi", Req::LightsaberForm(Makashi), 0.50, (0.13, 0.26), (0.28, 0.46), 1.28, 68.0, -34.0, Mid, 1.12, 27.0, 8.0, 0.40, lgt_int, false),
        mv("rk_mak_lunge", "Makashi Needle Lunge", "NEEDLE LUNG", SingleBlade, "Form II Makashi", Req::LightsaberForm(Makashi), 0.60, (0.17, 0.33), (0.35, 0.55), 1.42, 28.0, -14.0, Mid, 1.42, 29.0, 12.0, 0.68, hvy_int, false),
        mv("rk_mak_heartpiercer", "Heart Piercer", "HRT PIERCE", SingleBlade, "Form II Makashi", Req::LightsaberForm(Makashi), 0.74, (0.22, 0.43), (0.45, 0.69), 1.44, 32.0, -16.0, Mid, 1.80, 34.0, 18.0, 0.72, fin_crush, false),

        mv("rk_sor_l1", "Soresu Ward Cut", "WARD CUT", SingleBlade, "Form III Soresu", Req::LightsaberForm(Soresu), 0.58, (0.17, 0.33), (0.35, 0.54), 1.18, 108.0, -54.0, Mid, 0.98, 25.0, 7.0, 0.24, lgt_int, false),
        mv("rk_sor_l2", "Soresu Orbit Riposte", "ORBIT CUT", SingleBlade, "Form III Soresu", Req::LightsaberForm(Soresu), 0.62, (0.18, 0.36), (0.38, 0.57), 1.20, 140.0, -70.0, Mid, 1.08, 26.0, 8.0, 0.26, lgt_stg, false),
        mv("rk_sor_hvy", "Resilient Counter Hew", "CNTR HEW", SingleBlade, "Form III Soresu", Req::LightsaberForm(Soresu), 0.74, (0.23, 0.43), (0.45, 0.68), 1.26, 136.0, -68.0, High, 1.48, 30.0, 14.0, 0.34, hvy_int, false),

        mv("rk_ata_leap", "Hawk-Bat Aerial Leap", "HAWK LEAP", SingleBlade, "Form IV Ataru", Req::LightsaberForm(Ataru), 0.70, (0.22, 0.43), (0.45, 0.65), 1.28, 165.0, -82.0, Aerial, 1.44, 29.0, 15.0, 0.76, lgt_aoe, false),
        mv("rk_ata_somersault", "Hawk-Bat Somersault", "HAWK FLIP", SingleBlade, "Form IV Ataru", Req::LightsaberForm(Ataru), 0.82, (0.26, 0.52), (0.54, 0.76), 1.32, 220.0, -110.0, Aerial, 1.84, 34.0, 20.0, 0.82, fin_aoe, false),

        mv("rk_djm_l1", "Djem So Shoulder Hew", "KRAYT HEW", SingleBlade, "Form V Djem So", Req::LightsaberForm(Shien), 0.66, (0.21, 0.39), (0.41, 0.61), 1.28, 128.0, -64.0, High, 1.32, 30.0, 12.0, 0.40, lgt_stg, false),
        mv("rk_djm_avalanche", "Falling Avalanche", "AVALANCHE", SingleBlade, "Form V Djem So", Req::LightsaberForm(Shien), 0.88, (0.30, 0.54), (0.56, 0.81), 1.36, 118.0, -59.0, High, 1.95, 36.0, 22.0, 0.58, fin_crush, false),

        mv("rk_nim_l1", "Niman Weave Cut", "WEAVE CUT", SingleBlade, "Form VI Niman", Req::LightsaberForm(Niman), 0.56, (0.16, 0.31), (0.33, 0.52), 1.22, 126.0, -63.0, Mid, 1.06, 26.0, 8.0, 0.34, lgt, false),
        mv("rk_nim_hvy", "Draw Closer Cleave", "DRAW CLOSE", SingleBlade, "Form VI Niman", Req::LightsaberForm(Niman), 0.72, (0.21, 0.42), (0.44, 0.66), 1.30, 168.0, -84.0, Mid, 1.54, 30.0, 14.0, 0.46, fin_aoe, false),

        mv("rk_juyo_l1", "Vaapad Savage Slash", "SAVAGE RIP", SingleBlade, "Form VII Juyo", Req::LightsaberForm(Juyo), 0.52, (0.14, 0.29), (0.31, 0.48), 1.26, 142.0, -71.0, Mid, 1.20, 28.0, 10.0, 0.44, lgt_stg, false),
        mv("rk_juyo_flurry", "Juyo Double-Rend", "DBL REND", SingleBlade, "Form VII Juyo", Req::LightsaberForm(Juyo), 0.64, (0.16, 0.42), (0.44, 0.60), 1.26, 175.0, -88.0, Mid, 1.44, 30.0, 13.0, 0.48, lgt_multi, false),
        mv("rk_juyo_hvy", "Vornskr Overhead", "VORNSKR", SingleBlade, "Form VII Juyo", Req::LightsaberForm(Juyo), 0.74, (0.22, 0.44), (0.46, 0.68), 1.34, 150.0, -75.0, High, 1.72, 33.0, 17.0, 0.54, hvy_gbr, false),
        mv("rk_juyo_spin", "Vaapad Vortex", "VAAPAD SPN", SingleBlade, "Form VII Juyo", Req::LightsaberForm(Juyo), 0.82, (0.22, 0.56), (0.58, 0.76), 1.36, 360.0, -180.0, Mid, 1.88, 35.0, 21.0, 0.52, fin_aoe, false),

        // ==================== DUAL WIELD (JAR'KAI / TWIN STEEL / ASSASSIN CRIT) ====================
        mv("rk_dw_l1", "Jar'Kai Twin Slash", "TWIN SLASH", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.54, (0.14, 0.30), (0.32, 0.50), 1.18, 128.0, -64.0, Mid, 1.08, 25.0, 9.0, 0.36, lgt_multi, true),
        mv("rk_dw_l2", "Cross-Scissor Rend", "SCISSOR", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.56, (0.15, 0.32), (0.34, 0.52), 1.18, 136.0, -68.0, Mid, 1.16, 26.0, 10.0, 0.38, lgt_multi, true),
        mv("rk_dw_l3", "Twin-Arc Flurry", "TWIN ARC", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.62, (0.16, 0.38), (0.40, 0.58), 1.20, 162.0, -81.0, Mid, 1.28, 27.0, 12.0, 0.42, lgt_multi, true),
        mv("rk_dw_l4", "Jar'Kai Rising Cross", "RISING X", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.60, (0.17, 0.35), (0.37, 0.56), 1.20, 140.0, -70.0, High, 1.32, 28.0, 12.0, 0.40, lgt_stg, true),
        mv("rk_dw_hvy", "Twin X-Cleave", "X-CLEAVE", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.72, (0.22, 0.42), (0.44, 0.67), 1.24, 150.0, -75.0, High, 1.62, 31.0, 16.0, 0.46, hvy_gbr, true),
        mv("rk_dw_spin", "Jar'Kai Vortex", "TWIN VORTX", DualWield, "Jar'Kai Dual", Req::AlwaysUnlocked, 0.78, (0.22, 0.52), (0.54, 0.72), 1.26, 345.0, -172.0, Mid, 1.76, 33.0, 19.0, 0.48, fin_aoe, true),
        mv("rk_dwm_l1", "Twin-Steel Cleave", "STEEL CUT", DualWield, "Twin Vibroblade", Req::AlwaysUnlocked, 0.58, (0.17, 0.33), (0.35, 0.54), 1.12, 118.0, -59.0, Mid, 1.14, 26.0, 10.0, 0.34, lgt_stg, true),
        mv("rk_dwm_hvy", "Twin-Steel Executioner", "STEEL EXEC", DualWield, "Twin Vibroblade", Req::AlwaysUnlocked, 0.76, (0.24, 0.45), (0.47, 0.70), 1.16, 134.0, -67.0, High, 1.70, 32.0, 17.0, 0.44, fin_crush, true),
        mv("rk_dw_crit_l1", "Viper Throat Slash", "VIPER CUT", DualWield, "Assassin Crit", Req::MeleeDiscipline(MeleeDiscipline::CriticalStrike), 0.50, (0.13, 0.27), (0.29, 0.46), 1.16, 106.0, -53.0, High, 1.28, 28.0, 10.0, 0.44, lgt_int, true),
        mv("rk_dw_crit_hvy", "Predator X-Execution", "PREDATOR X", DualWield, "Assassin Crit", Req::MeleeDiscipline(MeleeDiscipline::CriticalStrike), 0.70, (0.20, 0.40), (0.42, 0.64), 1.22, 146.0, -73.0, High, 1.82, 34.0, 18.0, 0.52, fin_crush, true),
        mv("rk_dw_crit_spin", "Corkscrew Assassination", "CRIT SPIN", DualWield, "Assassin Crit", Req::MeleeDiscipline(MeleeDiscipline::CriticalStrike), 0.78, (0.21, 0.52), (0.54, 0.73), 1.26, 360.0, -180.0, Mid, 1.92, 35.0, 20.0, 0.56, fin_aoe, true),

        // ==================== DOUBLE BLADE (SABERSTAFF / POLEARM) ====================
        mv("rk_st_l1", "Saberstaff Sweep", "STF SWEEP", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.58, (0.16, 0.34), (0.36, 0.54), 1.34, 152.0, -76.0, Mid, 1.08, 27.0, 10.0, 0.36, lgt_aoe, true),
        mv("rk_st_l2", "Reverse Pinwheel", "PINWHEEL", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.60, (0.17, 0.36), (0.38, 0.56), 1.34, 168.0, 84.0, Mid, 1.16, 27.0, 10.0, 0.38, lgt_multi, true),
        mv("rk_st_l3", "Figure-8 Twin Orbit", "FIGURE-8", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.66, (0.18, 0.42), (0.44, 0.61), 1.36, 210.0, -105.0, Mid, 1.28, 28.0, 12.0, 0.40, lgt_multi, true),
        mv("rk_st_l4", "Rising Pole Vault Cut", "VAULT CUT", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.64, (0.19, 0.38), (0.40, 0.59), 1.34, 142.0, -71.0, High, 1.32, 29.0, 13.0, 0.44, lgt_stg, true),
        mv("rk_st_hvy", "Staff Guard-Crush", "STF CRUSH", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.76, (0.24, 0.46), (0.48, 0.70), 1.38, 156.0, -78.0, High, 1.66, 32.0, 17.0, 0.48, hvy_gbr, true),
        mv("rk_st_spin", "Maul Whirlwind", "WHIRLWIND", DoubleBlade, "Saberstaff", Req::AlwaysUnlocked, 0.84, (0.24, 0.58), (0.60, 0.78), 1.40, 360.0, -180.0, Mid, 1.84, 34.0, 21.0, 0.50, fin_aoe, true),
        mv("rk_pole_l1", "Force Pike Thrust", "PIKE THRUST", DoubleBlade, "Polearm Mastery", Req::PolearmMastery, 0.56, (0.15, 0.31), (0.33, 0.52), 1.44, 32.0, -16.0, Mid, 1.24, 29.0, 10.0, 0.56, lgt_int, false),
        mv("rk_pole_l2", "Glaive Halberd Sweep", "GLAIVE SWP", DoubleBlade, "Polearm Mastery", Req::PolearmMastery, 0.66, (0.20, 0.40), (0.42, 0.61), 1.42, 165.0, -82.0, Mid, 1.34, 30.0, 13.0, 0.42, lgt_aoe, false),
        mv("rk_pole_hvy", "Halberd Execution", "HALB EXEC", DoubleBlade, "Polearm Mastery", Req::PolearmMastery, 0.82, (0.27, 0.50), (0.52, 0.76), 1.46, 148.0, -74.0, High, 1.86, 35.0, 20.0, 0.54, fin_crush, false),
    ]
}

// ============================================================================
// 3. Playback Phase, Slow-Mo Clock & 3D Swept Hitbox Geometry Solver
// ============================================================================

/// Color-coded combat animation timing phase visualized over the 3D Exile preview and timeline bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaybackPhase {
    /// Anticipation / telegraph before active hitbox frames (cool cyan/blue).
    Windup,
    /// Live swept damage window (vivid amber/crimson glowing volume).
    ActiveHitbox,
    /// Combo cancel window open for seamless follow-up (soft emerald).
    CancelWindow,
    /// Post-cancel follow-through / return to stance (muted slate).
    Recovery,
}

impl PlaybackPhase {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Windup => "WINDUP",
            Self::ActiveHitbox => "ACTIVE HITBOX",
            Self::CancelWindow => "CANCEL WINDOW",
            Self::Recovery => "RECOVERY",
        }
    }

    #[inline]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Windup => "WIND",
            Self::ActiveHitbox => "ACTV",
            Self::CancelWindow => "CNCL",
            Self::Recovery => "RECV",
        }
    }

    #[inline]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::ActiveHitbox)
    }

    /// Signature RGBA phase color matching the Combo Builder visual language:
    /// - `Windup`: cool cyan/blue
    /// - `ActiveHitbox`: vivid amber/crimson
    /// - `CancelWindow`: soft emerald
    /// - `Recovery`: muted slate
    #[inline]
    pub const fn color_rgba(self) -> [f32; 4] {
        match self {
            Self::Windup => [0.22, 0.76, 0.98, 0.88],
            Self::ActiveHitbox => [0.98, 0.34, 0.14, 0.94],
            Self::CancelWindow => [0.26, 0.90, 0.56, 0.88],
            Self::Recovery => [0.46, 0.56, 0.64, 0.78],
        }
    }
}

/// Smooth slow-motion playback speeds (`0.25x / 0.5x / 1.0x`) controlled by `LT` / `RT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewSpeed {
    Quarter,
    Half,
    #[default]
    Normal,
}

impl PreviewSpeed {
    pub const ALL: [Self; 3] = [Self::Quarter, Self::Half, Self::Normal];

    #[inline]
    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Quarter => 0.25,
            Self::Half => 0.50,
            Self::Normal => 1.00,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quarter => "0.25X",
            Self::Half => "0.50X",
            Self::Normal => "1.00X",
        }
    }

    #[inline]
    pub const fn slower(self) -> Self {
        match self {
            Self::Normal => Self::Half,
            Self::Half | Self::Quarter => Self::Quarter,
        }
    }

    #[inline]
    pub const fn faster(self) -> Self {
        match self {
            Self::Quarter => Self::Half,
            Self::Half | Self::Normal => Self::Normal,
        }
    }

    #[inline]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Normal => Self::Half,
            Self::Half => Self::Quarter,
            Self::Quarter => Self::Normal,
        }
    }
}

/// Whether the 3D Exile preview plays the single focused move or the full assembled combo chain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewPlaybackMode {
    #[default]
    SingleMove,
    FullChain,
}

impl PreviewPlaybackMode {
    #[inline]
    pub const fn toggle(self) -> Self {
        match self {
            Self::SingleMove => Self::FullChain,
            Self::FullChain => Self::SingleMove,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SingleMove => "SINGLE MOVE",
            Self::FullChain => "FULL CHAIN",
        }
    }
}

/// Scrubbable animation preview clock with smooth slow-mo, pause, and exact 60 Hz frame-stepping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewClock {
    pub time_s: f32,
    pub speed: PreviewSpeed,
    pub paused: bool,
    pub looping: bool,
    pub frame_hz: f32,
}

impl Default for PreviewClock {
    fn default() -> Self {
        Self {
            time_s: 0.0,
            speed: PreviewSpeed::Normal,
            paused: false,
            looping: true,
            frame_hz: PREVIEW_FRAME_HZ,
        }
    }
}

impl PreviewClock {
    pub fn reset(&mut self) {
        self.time_s = 0.0;
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    pub fn advance(&mut self, dt_s: f32, total_duration_s: f32) {
        let total = total_duration_s.max(1e-4);
        if self.paused || !dt_s.is_finite() || dt_s <= 0.0 {
            self.time_s = self.time_s.clamp(0.0, total);
            return;
        }
        let next = self.time_s + dt_s * self.speed.multiplier();
        if self.looping {
            self.time_s = next.rem_euclid(total);
        } else {
            self.time_s = next.clamp(0.0, total);
        }
    }

    /// Pauses playback and steps forward or backward by `delta_frames` at `frame_hz` (60 Hz).
    pub fn step_frame(&mut self, delta_frames: i32, total_duration_s: f32) {
        let total = total_duration_s.max(1e-4);
        self.paused = true;
        let step_s = delta_frames as f32 / self.frame_hz.max(1.0);
        if self.looping {
            self.time_s = (self.time_s + step_s).rem_euclid(total);
        } else {
            self.time_s = (self.time_s + step_s).clamp(0.0, total);
        }
    }

    /// Scrubs directly to normalized progress `u01` in `[0.0, 1.0]`.
    pub fn scrub_normalized(&mut self, u01: f32, total_duration_s: f32) {
        let total = total_duration_s.max(1e-4);
        self.time_s = u01.clamp(0.0, 1.0) * total;
    }

    #[inline]
    pub fn current_frame(&self) -> u32 {
        (self.time_s * self.frame_hz.max(1.0)).round().max(0.0) as u32
    }
}

/// World-space swept capsule segment `[origin -> tip]` with physical radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitboxSegment3D {
    pub origin: Vec3,
    pub tip: Vec3,
    pub radius_m: f32,
}

impl HitboxSegment3D {
    #[inline]
    pub fn length_m(&self) -> f32 {
        self.origin.distance(self.tip)
    }
}

/// Horizontal swept arc wedge spanning `[start_angle_rad..end_angle_rad]` and `[z_low_m..z_high_m]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepArcWedge {
    pub center: Vec3,
    pub inner_radius_m: f32,
    pub outer_radius_m: f32,
    /// Angle in radians in the world XY plane (`0` = `+X`, `FRAC_PI_2` = `+Y` forward).
    pub start_angle_rad: f32,
    pub end_angle_rad: f32,
    pub z_low_m: f32,
    pub z_high_m: f32,
    /// Normalized progression `[0..1]` along this active sweep window at the sampled time `t`.
    pub active_progress_01: f32,
}

/// Complete solved swept hitbox geometry for one move at playback time `t`.
#[derive(Clone, Debug, PartialEq)]
pub struct HitboxPreviewShape {
    pub clip_id: String,
    pub clip_time_s: f32,
    pub clip_duration_s: f32,
    pub phase: PlaybackPhase,
    pub active_window_index: Option<u16>,
    pub active_window_s: (f32, f32),
    pub primary_capsule: HitboxSegment3D,
    pub secondary_capsule: Option<HitboxSegment3D>,
    pub sweep_wedges: Vec<SweepArcWedge>,
    pub reach_m: f32,
    pub sweep_angle_deg: f32,
    pub height_band: HitHeightBand,
    pub phase_color_rgba: [f32; 4],
}

/// GPU-ready 3D overlay vertex (`pos` in world meters, linear `color` RGBA).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct HitboxPreviewVertex3D {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

/// World-space GPU overlay geometry ready for alpha-blended ribbon and wireframe line passes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitboxRenderMesh3D {
    /// Triangle-list vertices (`len % 3 == 0`) for translucent swept arc fans, height ribbons, and capsules.
    pub ribbon_triangles: Vec<HitboxPreviewVertex3D>,
    /// Line-list vertices (`len % 2 == 0`) for crisp capsule rings, reach footprint, and arc boundaries.
    pub wireframe_lines: Vec<HitboxPreviewVertex3D>,
}

/// Classifies the exact [`PlaybackPhase`] and optional active [`HitWindow`] index at `clip_time_s`.
pub fn classify_move_phase(mv: &MoveSpec, clip_time_s: f32) -> (PlaybackPhase, Option<u16>) {
    let t = clip_time_s.clamp(0.0, mv.duration_s.max(1e-4));
    for w in &mv.hit_windows {
        if t >= w.start_s && t <= w.end_s {
            return (PlaybackPhase::ActiveHitbox, Some(w.index));
        }
    }
    let (first_start, _) = mv.primary_active_span_s();
    if t < first_start {
        return (PlaybackPhase::Windup, None);
    }
    // Between multi-hit active windows before cancel window opens -> brief re-chamber windup.
    if mv.hit_windows.iter().any(|w| t < w.start_s) {
        return (PlaybackPhase::Windup, None);
    }
    let (c0, c1) = mv.cancel_combo_window;
    if c1 > c0 && t >= c0 && t <= c1 {
        return (PlaybackPhase::CancelWindow, None);
    }
    (PlaybackPhase::Recovery, None)
}

/// Solves exact 3D swept hitbox geometry for `mv` at playback time `clip_time_s`, positioned at
/// `actor_origin` facing `actor_yaw_rad` (`0` faces `+Y` forward in KOTOR world space).
pub fn solve_move_hitbox(
    mv: &MoveSpec,
    clip_time_s: f32,
    actor_origin: Vec3,
    actor_yaw_rad: f32,
) -> HitboxPreviewShape {
    let dur = mv.duration_s.max(1e-4);
    let t = clip_time_s.clamp(0.0, dur);
    let (phase, active_window_index) = classify_move_phase(mv, t);
    let active_window_s = mv.primary_active_span_s();

    // Smooth forward lunge translation along actor forward (`+Y` rotated by `actor_yaw_rad`).
    let forward_angle = FRAC_PI_2 + actor_yaw_rad;
    let forward_dir = Vec3::new(forward_angle.cos(), forward_angle.sin(), 0.0);
    let lunge_u = smoothstep01((t / active_window_s.1.max(0.08)).clamp(0.0, 1.0));
    let actor_pos = actor_origin + forward_dir * (mv.lunge_m * lunge_u);

    let (z_low_rel, z_high_rel) = mv.height_band.z_range_m();
    let z_low_m = actor_pos.z + z_low_rel;
    let z_high_m = actor_pos.z + z_high_rel;
    let z_mid_m = actor_pos.z + mv.height_band.center_z_m();

    let sweep_start_rad = forward_angle + mv.sweep_start_yaw_deg.to_radians();
    let sweep_span_rad = mv.sweep_arc_deg.to_radians();
    let sweep_end_rad = sweep_start_rad + sweep_span_rad;

    let active_dur = (active_window_s.1 - active_window_s.0).max(1e-4);
    let sweep_u = ((t - active_window_s.0) / active_dur).clamp(0.0, 1.0);
    let cur_angle = sweep_start_rad + sweep_span_rad * sweep_u;

    // Extension factor: coiled back slightly in Windup, 100% reach in ActiveHitbox, relaxing in Recovery.
    let ext_scale = match phase {
        PlaybackPhase::Windup => {
            let wu = (t / active_window_s.0.max(0.04)).clamp(0.0, 1.0);
            0.70 + 0.25 * wu
        }
        PlaybackPhase::ActiveHitbox => 1.0,
        PlaybackPhase::CancelWindow => 0.94,
        PlaybackPhase::Recovery => {
            let ru = ((t - active_window_s.1) / (dur - active_window_s.1).max(0.05)).clamp(0.0, 1.0);
            0.90 - 0.18 * ru
        }
    };

    // Slight vertical arc pitch across the band so overhead/uppercut sweeps read clearly in 3D.
    let tip_z = match mv.height_band {
        HitHeightBand::High => z_low_m + (z_high_m - z_low_m) * (0.25 + 0.70 * sweep_u),
        HitHeightBand::Low => z_high_m - (z_high_m - z_low_m) * (0.35 + 0.55 * sweep_u),
        HitHeightBand::Aerial => z_mid_m + 0.22 * (sweep_u * PI).sin(),
        HitHeightBand::Mid => z_mid_m,
    };

    let dir_xy = Vec3::new(cur_angle.cos(), cur_angle.sin(), 0.0);
    let inner_r = (mv.reach_m * 0.24).clamp(0.16, 0.36);
    let origin = Vec3::new(actor_pos.x, actor_pos.y, z_mid_m) + dir_xy * (inner_r * 0.65);
    let tip = Vec3::new(
        actor_pos.x + dir_xy.x * (mv.reach_m * ext_scale),
        actor_pos.y + dir_xy.y * (mv.reach_m * ext_scale),
        tip_z,
    );
    let primary_capsule = HitboxSegment3D {
        origin,
        tip,
        radius_m: mv.capsule_radius_m,
    };

    let secondary_capsule = if mv.dual_segment {
        if mv.category == ComboStyleCategory::DoubleBlade {
            // Opposite-end symmetric saberstaff emitter along -dir_xy.
            let opp_tip = Vec3::new(
                actor_pos.x - dir_xy.x * (mv.reach_m * 0.90 * ext_scale),
                actor_pos.y - dir_xy.y * (mv.reach_m * 0.90 * ext_scale),
                (z_low_m + z_high_m) - tip_z,
            );
            Some(HitboxSegment3D {
                origin: Vec3::new(actor_pos.x, actor_pos.y, z_mid_m) - dir_xy * (inner_r * 0.50),
                tip: opp_tip,
                radius_m: mv.capsule_radius_m,
            })
        } else {
            // Dual-wield off-hand blade sweeping in tight scissor mirror.
            let off_angle = sweep_end_rad - sweep_span_rad * (sweep_u * 0.85);
            let off_dir = Vec3::new(off_angle.cos(), off_angle.sin(), 0.0);
            let off_origin = Vec3::new(actor_pos.x, actor_pos.y, z_mid_m - 0.06) + off_dir * (inner_r * 0.65);
            let off_tip = Vec3::new(
                actor_pos.x + off_dir.x * (mv.reach_m * 0.92 * ext_scale),
                actor_pos.y + off_dir.y * (mv.reach_m * 0.92 * ext_scale),
                z_mid_m - 0.04,
            );
            Some(HitboxSegment3D {
                origin: off_origin,
                tip: off_tip,
                radius_m: mv.capsule_radius_m * 0.95,
            })
        }
    } else {
        None
    };

    let mut sweep_wedges = Vec::with_capacity(mv.hit_windows.len().max(1));
    if mv.hit_windows.is_empty() {
        sweep_wedges.push(SweepArcWedge {
            center: Vec3::new(actor_pos.x, actor_pos.y, z_mid_m),
            inner_radius_m: inner_r,
            outer_radius_m: mv.reach_m,
            start_angle_rad: sweep_start_rad,
            end_angle_rad: sweep_end_rad,
            z_low_m,
            z_high_m,
            active_progress_01: sweep_u,
        });
    } else {
        let count = mv.hit_windows.len();
        for (idx, w) in mv.hit_windows.iter().enumerate() {
            let w_dur = (w.end_s - w.start_s).max(1e-4);
            let prog = ((t - w.start_s) / w_dur).clamp(0.0, 1.0);
            let flip = if idx % 2 == 1 { -1.0 } else { 1.0 };
            let (a0, a1) = if count == 1 || flip > 0.0 {
                (sweep_start_rad, sweep_end_rad)
            } else {
                (sweep_end_rad, sweep_start_rad)
            };
            sweep_wedges.push(SweepArcWedge {
                center: Vec3::new(actor_pos.x, actor_pos.y, z_mid_m),
                inner_radius_m: inner_r,
                outer_radius_m: mv.reach_m,
                start_angle_rad: a0,
                end_angle_rad: a1,
                z_low_m,
                z_high_m,
                active_progress_01: prog,
            });
        }
    }

    HitboxPreviewShape {
        clip_id: mv.clip_id.clone(),
        clip_time_s: t,
        clip_duration_s: dur,
        phase,
        active_window_index,
        active_window_s,
        primary_capsule,
        secondary_capsule,
        sweep_wedges,
        reach_m: mv.reach_m,
        sweep_angle_deg: mv.sweep_arc_deg,
        height_band: mv.height_band,
        phase_color_rgba: phase.color_rgba(),
    }
}

/// Generates world-space GPU overlay wireframe and translucent swept-ribbon geometry for `shape`.
pub fn build_hitbox_mesh_3d(shape: &HitboxPreviewShape) -> HitboxRenderMesh3D {
    let mut mesh = HitboxRenderMesh3D::default();
    let base = shape.phase_color_rgba;
    let is_active = shape.phase.is_active();

    let ghost_fill = [base[0], base[1], base[2], if is_active { 0.24 } else { 0.10 }];
    let hot_fill = [1.0, 0.42, 0.14, 0.44];
    let rim_col = [base[0], base[1], base[2], if is_active { 0.96 } else { 0.62 }];
    let floor_col = [base[0] * 0.85, base[1] * 0.85, base[2] * 0.85, 0.45];

    for wedge in &shape.sweep_wedges {
        let segs = ((wedge.end_angle_rad - wedge.start_angle_rad).abs() / (PI / 14.0))
            .ceil()
            .clamp(6.0, 28.0) as usize;
        let z_mid = (wedge.z_low_m + wedge.z_high_m) * 0.5;

        // 1. Full sweep ghost ribbon + vertical outer wall + wireframe rails
        for i in 0..segs {
            let f0 = i as f32 / segs as f32;
            let f1 = (i + 1) as f32 / segs as f32;
            let a0 = wedge.start_angle_rad + (wedge.end_angle_rad - wedge.start_angle_rad) * f0;
            let a1 = wedge.start_angle_rad + (wedge.end_angle_rad - wedge.start_angle_rad) * f1;

            let c0 = Vec2::new(a0.cos(), a0.sin());
            let c1 = Vec2::new(a1.cos(), a1.sin());
            let cx = wedge.center.x;
            let cy = wedge.center.y;

            let p_in0 = Vec3::new(cx + c0.x * wedge.inner_radius_m, cy + c0.y * wedge.inner_radius_m, z_mid);
            let p_in1 = Vec3::new(cx + c1.x * wedge.inner_radius_m, cy + c1.y * wedge.inner_radius_m, z_mid);
            let p_out0 = Vec3::new(cx + c0.x * wedge.outer_radius_m, cy + c0.y * wedge.outer_radius_m, z_mid);
            let p_out1 = Vec3::new(cx + c1.x * wedge.outer_radius_m, cy + c1.y * wedge.outer_radius_m, z_mid);

            let tri_col = if is_active && f1 <= wedge.active_progress_01 + 0.04 {
                hot_fill
            } else {
                ghost_fill
            };
            push_quad_3d(&mut mesh.ribbon_triangles, p_in0, p_out0, p_out1, p_in1, tri_col);

            // Outer vertical height-band ribbon (`z_low_m..z_high_m`)
            let wall_col = [tri_col[0], tri_col[1], tri_col[2], tri_col[3] * 0.65];
            let lo0 = Vec3::new(p_out0.x, p_out0.y, wedge.z_low_m);
            let lo1 = Vec3::new(p_out1.x, p_out1.y, wedge.z_low_m);
            let hi0 = Vec3::new(p_out0.x, p_out0.y, wedge.z_high_m);
            let hi1 = Vec3::new(p_out1.x, p_out1.y, wedge.z_high_m);
            push_quad_3d(&mut mesh.ribbon_triangles, lo0, lo1, hi1, hi0, wall_col);

            // Wireframe outer boundary arcs (top, bottom, and ground footprint at z = 0.02)
            push_line_3d(&mut mesh.wireframe_lines, hi0, hi1, rim_col);
            push_line_3d(&mut mesh.wireframe_lines, lo0, lo1, rim_col);
            push_line_3d(
                &mut mesh.wireframe_lines,
                Vec3::new(p_out0.x, p_out0.y, 0.02),
                Vec3::new(p_out1.x, p_out1.y, 0.02),
                floor_col,
            );
        }

        // Start & end radial spokes + vertical height pillars
        for ang in [wedge.start_angle_rad, wedge.end_angle_rad] {
            let dir = Vec2::new(ang.cos(), ang.sin());
            let pin = Vec3::new(
                wedge.center.x + dir.x * wedge.inner_radius_m,
                wedge.center.y + dir.y * wedge.inner_radius_m,
                z_mid,
            );
            let pout = Vec3::new(
                wedge.center.x + dir.x * wedge.outer_radius_m,
                wedge.center.y + dir.y * wedge.outer_radius_m,
                z_mid,
            );
            push_line_3d(&mut mesh.wireframe_lines, pin, pout, rim_col);
            push_line_3d(
                &mut mesh.wireframe_lines,
                Vec3::new(pout.x, pout.y, wedge.z_low_m),
                Vec3::new(pout.x, pout.y, wedge.z_high_m),
                rim_col,
            );
        }
    }

    // 2. Swept capsules (primary + optional secondary off-hand / double-blade)
    let cap_col = if is_active {
        [1.0, 0.62, 0.20, 0.98]
    } else {
        [base[0], base[1], base[2], 0.78]
    };
    emit_capsule_3d(&mut mesh, &shape.primary_capsule, cap_col, is_active);
    if let Some(ref sec) = shape.secondary_capsule {
        emit_capsule_3d(&mut mesh, sec, cap_col, is_active);
    }

    mesh
}

fn emit_capsule_3d(
    mesh: &mut HitboxRenderMesh3D,
    seg: &HitboxSegment3D,
    color: [f32; 4],
    is_active: bool,
) {
    let axis = seg.tip - seg.origin;
    let len = axis.length();
    let dir = if len > 1e-4 { axis / len } else { Vec3::Y };
    let up_ref = if dir.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let tangent = dir.cross(up_ref).normalize_or(Vec3::X);
    let bitangent = dir.cross(tangent).normalize_or(Vec3::Y);
    let r = seg.radius_m.max(0.05);

    // Center spine
    push_line_3d(&mut mesh.wireframe_lines, seg.origin, seg.tip, [1.0, 0.96, 0.84, color[3]]);

    // 3 cross-section rings (origin, mid, tip) + 4 longitudinal ribs + translucent shell quads
    let ring_segs = 10usize;
    let shell_col = [color[0], color[1], color[2], if is_active { 0.30 } else { 0.12 }];
    let mid = seg.origin.lerp(seg.tip, 0.5);

    for i in 0..ring_segs {
        let a0 = (i as f32 / ring_segs as f32) * TAU;
        let a1 = ((i + 1) as f32 / ring_segs as f32) * TAU;
        let off0 = (tangent * a0.cos() + bitangent * a0.sin()) * r;
        let off1 = (tangent * a1.cos() + bitangent * a1.sin()) * r;

        push_line_3d(&mut mesh.wireframe_lines, seg.origin + off0, seg.origin + off1, color);
        push_line_3d(&mut mesh.wireframe_lines, mid + off0, mid + off1, color);
        push_line_3d(&mut mesh.wireframe_lines, seg.tip + off0, seg.tip + off1, color);

        push_quad_3d(
            &mut mesh.ribbon_triangles,
            seg.origin + off0,
            seg.tip + off0,
            seg.tip + off1,
            seg.origin + off1,
            shell_col,
        );
    }

    for k in 0..4 {
        let ang = k as f32 * FRAC_PI_2;
        let off = (tangent * ang.cos() + bitangent * ang.sin()) * r;
        push_line_3d(&mut mesh.wireframe_lines, seg.origin + off, seg.tip + off, color);
    }
}

fn push_line_3d(out: &mut Vec<HitboxPreviewVertex3D>, a: Vec3, b: Vec3, color: [f32; 4]) {
    out.push(HitboxPreviewVertex3D { pos: a.to_array(), color });
    out.push(HitboxPreviewVertex3D { pos: b.to_array(), color });
}

fn push_quad_3d(
    out: &mut Vec<HitboxPreviewVertex3D>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    color: [f32; 4],
) {
    let v0 = HitboxPreviewVertex3D { pos: p0.to_array(), color };
    let v1 = HitboxPreviewVertex3D { pos: p1.to_array(), color };
    let v2 = HitboxPreviewVertex3D { pos: p2.to_array(), color };
    let v3 = HitboxPreviewVertex3D { pos: p3.to_array(), color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

/// Projects a world-space 3D point into 2D virtual canvas coordinates inside `viewport_rect = [x, y, w, h]`.
pub fn project_point_to_viewport(
    world: Vec3,
    view_proj: Mat4,
    viewport_rect: [f32; 4],
) -> Option<[f32; 2]> {
    let clip = view_proj * Vec4::new(world.x, world.y, world.z, 1.0);
    if !clip.w.is_finite() || clip.w <= 0.05 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    let ndc_z = clip.z / clip.w;
    if !ndc_x.is_finite() || !ndc_y.is_finite() || !ndc_z.is_finite() || ndc_z < 0.0 || ndc_z > 1.0 {
        return None;
    }
    let sx = viewport_rect[0] + (ndc_x * 0.5 + 0.5) * viewport_rect[2];
    let sy = viewport_rect[1] + (0.5 - ndc_y * 0.5) * viewport_rect[3];
    Some([sx, sy])
}

#[inline]
fn smoothstep01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ============================================================================
// 4. Custom 5-Slot Combo Chain Timing, DPS Metrics & Seamless Playback Sampler
// ============================================================================

/// Assembled 5-slot custom combat combo (`4 Light + 1 Heavy/Finisher`) for one weapon style tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComboChainSpec {
    pub category: ComboStyleCategory,
    pub slots: [Option<String>; COMBO_TOTAL_SLOTS],
}

impl ComboChainSpec {
    pub fn empty(category: ComboStyleCategory) -> Self {
        Self { category, slots: Default::default() }
    }

    pub fn populated_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.populated_count() == 0
    }
}

/// Resolved timing span for one non-empty slot inside a chained combo playback sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainSegmentTiming {
    pub slot_index: usize,
    pub clip_id: String,
    pub chain_start_s: f32,
    pub chain_end_s: f32,
    /// Clip-local timestamp at which the next combo step blends in (`duration_s` for the final step).
    pub handoff_local_s: f32,
    pub crossfade_in_s: f32,
    pub active_start_chain_s: f32,
    pub active_end_chain_s: f32,
    pub cancel_start_chain_s: f32,
    pub cancel_end_chain_s: f32,
}

/// Live recomputed aggregate combat telemetry for a full assembled combo chain.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComboChainMetrics {
    pub total_duration_s: f32,
    pub total_damage: f32,
    pub dps: f32,
    pub avg_damage_mult: f32,
    pub total_stamina_cost: f32,
    pub max_reach_m: f32,
    pub max_sweep_deg: f32,
    pub total_active_frames_60hz: u32,
    pub has_interrupt: bool,
    pub has_stagger: bool,
    pub has_aoe: bool,
    pub has_guard_break: bool,
    pub segments: Vec<ChainSegmentTiming>,
}

/// Live frame sample of a full combo chain playback at `chain_time_s`, including clip-to-clip blend info.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainPlaybackSample {
    pub chain_time_s: f32,
    pub total_duration_s: f32,
    pub active_segment_index: usize,
    pub active_slot_index: usize,
    pub active_clip_id: String,
    pub clip_local_time_s: f32,
    pub blend_from_clip_id: Option<String>,
    pub blend_alpha_01: f32,
    pub hitbox: HitboxPreviewShape,
}

/// Computes exact chain transition timings, total duration, DPS, stamina cost, reach, and tactical tags.
pub fn evaluate_combo_chain(chain: &ComboChainSpec, catalog: &MoveCatalog) -> ComboChainMetrics {
    let resolved: Vec<(usize, &MoveSpec)> = chain
        .slots
        .iter()
        .enumerate()
        .filter_map(|(slot_idx, opt)| {
            let clip = opt.as_deref()?;
            catalog.get(clip).map(|m| (slot_idx, m))
        })
        .collect();

    if resolved.is_empty() {
        return ComboChainMetrics::default();
    }

    let mut segments = Vec::with_capacity(resolved.len());
    let mut cursor_s = 0.0f32;
    let mut total_damage = 0.0f32;
    let mut sum_mult = 0.0f32;
    let mut total_stamina = 0.0f32;
    let mut max_reach = 0.0f32;
    let mut max_sweep = 0.0f32;
    let mut active_frames = 0u32;
    let mut has_interrupt = false;
    let mut has_stagger = false;
    let mut has_aoe = false;
    let mut has_guard_break = false;

    for (seg_idx, &(slot_idx, mv)) in resolved.iter().enumerate() {
        let is_last = seg_idx + 1 == resolved.len();
        let (act_s, act_e) = mv.primary_active_span_s();
        let (can_s, can_e) = mv.cancel_combo_window;
        let crossfade_in_s = if seg_idx == 0 {
            0.0
        } else {
            resolved[seg_idx - 1].1.buffer_crossfade_s.clamp(0.030, 0.120)
        };

        // Seamless cancel handoff: chains into the next move right after active frames once combo
        // cancel opens, while the final slot runs through its complete recovery duration!
        let handoff_local_s = if is_last {
            mv.duration_s
        } else {
            let cancel_open = can_s.max(act_e + 0.02);
            cancel_open.clamp(act_e.min(mv.duration_s), mv.duration_s)
        };

        let chain_start_s = cursor_s;
        let chain_end_s = chain_start_s + handoff_local_s;
        segments.push(ChainSegmentTiming {
            slot_index: slot_idx,
            clip_id: mv.clip_id.clone(),
            chain_start_s,
            chain_end_s,
            handoff_local_s,
            crossfade_in_s,
            active_start_chain_s: chain_start_s + act_s.min(handoff_local_s),
            active_end_chain_s: chain_start_s + act_e.min(handoff_local_s),
            cancel_start_chain_s: chain_start_s + can_s.min(handoff_local_s),
            cancel_end_chain_s: chain_start_s + can_e.min(handoff_local_s),
        });

        cursor_s = chain_end_s;
        total_damage += mv.effective_damage();
        sum_mult += mv.damage_mult;
        total_stamina += mv.stamina_cost;
        max_reach = max_reach.max(mv.reach_m);
        max_sweep = max_sweep.max(mv.sweep_arc_deg);
        active_frames += mv.active_frames_60hz();
        has_interrupt |= mv.flags.interrupt;
        has_stagger |= mv.flags.stagger;
        has_aoe |= mv.flags.aoe_cleave;
        has_guard_break |= mv.flags.guard_break;
    }

    let total_duration_s = cursor_s.max(1e-4);
    ComboChainMetrics {
        total_duration_s,
        total_damage,
        dps: total_damage / total_duration_s,
        avg_damage_mult: sum_mult / resolved.len() as f32,
        total_stamina_cost: total_stamina,
        max_reach_m: max_reach,
        max_sweep_deg: max_sweep,
        total_active_frames_60hz: active_frames,
        has_interrupt,
        has_stagger,
        has_aoe,
        has_guard_break,
        segments,
    }
}

/// Samples the full assembled combo chain at `chain_time_s`, returning the active clip, local time,
/// clip-to-clip crossfade blend state, and live 3D swept hitbox geometry!
pub fn sample_combo_chain_at(
    chain: &ComboChainSpec,
    catalog: &MoveCatalog,
    chain_time_s: f32,
    actor_origin: Vec3,
    actor_yaw_rad: f32,
) -> Option<ChainPlaybackSample> {
    let metrics = evaluate_combo_chain(chain, catalog);
    if metrics.segments.is_empty() {
        return None;
    }
    let total = metrics.total_duration_s.max(1e-4);
    let clamped_t = chain_time_s.clamp(0.0, total);

    let active_idx = metrics
        .segments
        .iter()
        .position(|s| clamped_t < s.chain_end_s)
        .unwrap_or(metrics.segments.len() - 1);
    let seg = &metrics.segments[active_idx];
    let mv = catalog.get(&seg.clip_id)?;
    let local_t = (clamped_t - seg.chain_start_s).clamp(0.0, mv.duration_s);

    let (blend_from_clip_id, blend_alpha_01) =
        if active_idx > 0 && seg.crossfade_in_s > 1e-4 && local_t < seg.crossfade_in_s {
            (
                Some(metrics.segments[active_idx - 1].clip_id.clone()),
                (local_t / seg.crossfade_in_s).clamp(0.0, 1.0),
            )
        } else {
            (None, 1.0)
        };

    let hitbox = solve_move_hitbox(mv, local_t, actor_origin, actor_yaw_rad);
    Some(ChainPlaybackSample {
        chain_time_s: clamped_t,
        total_duration_s: total,
        active_segment_index: active_idx,
        active_slot_index: seg.slot_index,
        active_clip_id: seg.clip_id.clone(),
        clip_local_time_s: local_t,
        blend_from_clip_id,
        blend_alpha_01,
        hitbox,
    })
}

// ============================================================================
// 5. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Animation, Controller, Event, Game, NODE_HEADER, Node, Part};

    fn make_test_model() -> Model {
        let make_anim = |name: &str, length: f32, events: &[(&str, f32)], lunge_y: f32| Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length,
            transition: 0.12,
            root: "s_redeemed_combat".into(),
            node_count: 1,
            events: events
                .iter()
                .map(|&(n, t)| Event { time: t, name: n.into() })
                .collect(),
            nodes: vec![Node {
                flags: NODE_HEADER,
                supernode: 2,
                name_index: 2,
                name: "rootdummy".into(),
                parent: Some(1),
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: vec![Controller {
                    kind: Controller::POSITION,
                    target: 0x10,
                    columns: 3,
                    times: vec![0.0, length],
                    values: vec![0.0, 0.0, 0.0, 0.0, lunge_y, 0.0],
                    packed_words: Vec::new(),
                }],
                part: Part::None,
            }],
        };

        Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_combat".into()],
            nodes: Vec::new(),
            animations: vec![
                make_anim(
                    "rk_jab",
                    0.50,
                    &[("hit_on", 0.15), ("hit_off", 0.28), ("cc:combo", 0.30), ("ce:combo", 0.45), ("hs:38", 0.18)],
                    0.42,
                ),
                make_anim(
                    "rk_tk_palm_burst",
                    0.64,
                    &[("hit_on", 0.18), ("hit_off", 0.38), ("cc:combo", 0.40), ("hs:70", 0.22)],
                    0.55,
                ),
            ],
        }
    }

    #[test]
    fn ingests_real_clip_catalog_and_moveset_toml_overrides() {
        let model = make_test_model();
        let anim_cat = ClipMetadataCatalog::from_model(&model);
        let toml = r#"
[clip."rk_jab"]
tempo = 1.25
hit_window = [0.20, 0.50]
cancel_combo = [0.55, 0.90]
hitstop_ms = 44
reach_m = 0.91
sweep_arc_deg = 40.0
damage_mult = 0.95

[clip."rk_tk_iron_palm"]
tempo = 1.0
length_s = 0.68
hit_window = [0.25, 0.55]
cancel_combo = [0.60, 0.92]
reach_m = 0.89
sweep_arc_deg = 85.0
damage_mult = 1.45
stagger = true
guard_break = true
height_band = "mid"
display_name = "Teras Kasi Iron Palm"
"#;

        let catalog = MoveCatalog::from_catalog_and_toml(Some(&anim_cat), Some(toml));
        let jab = catalog.get("rk_jab").expect("rk_jab present");
        assert!(jab.from_catalog);
        // Real model length 0.50 / tempo 1.25 = 0.40 s
        assert!((jab.duration_s - 0.40).abs() < 1e-4, "duration={}", jab.duration_s);
        assert_eq!(jab.hitstop_ms, 44);
        assert!((jab.reach_m - 0.91).abs() < 1e-4);
        assert!((jab.lunge_m - 0.42).abs() < 1e-4);
        let (act_s, act_e) = jab.primary_active_span_s();
        assert!((act_s - 0.08).abs() < 1e-3 && (act_e - 0.20).abs() < 1e-3);

        // Newly declared Teras Kasi clip from TOML AND extra MDL clip are auto-ingested!
        let iron_palm = catalog.get("rk_tk_iron_palm").expect("toml teras kasi clip ingested");
        assert_eq!(iron_palm.category, ComboStyleCategory::Unarmed);
        assert_eq!(
            iron_palm.requirement,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TerasKasiEightLimbs)
        );
        assert!(iron_palm.flags.stagger && iron_palm.flags.guard_break);

        let palm_burst = catalog.get("rk_tk_palm_burst").expect("mdl teras kasi clip ingested");
        assert_eq!(
            palm_burst.requirement,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TerasKasiEightLimbs)
        );
        assert!((palm_burst.lunge_m - 0.55).abs() < 1e-4);

        // Also exercises optional pack discovery gracefully regardless of whether pack/ exists on disk.
        let pack_cat = MoveCatalog::load_default_from_pack(None);
        assert!(pack_cat.len() >= 30);
    }

    #[test]
    fn default_unlocks_gate_unarmed_styles_to_echani_only_until_earned() {
        let catalog = MoveCatalog::default();
        let starter = CombatUnlockFlags::starter_default();

        // Starter: Echani Boxing unlocked; Wing Chun, Tempest Capoeira, Teras Kasi locked!
        assert!(starter.is_requirement_met(catalog.get("rk_jab").unwrap().requirement));
        assert!(starter.is_requirement_met(catalog.get("rk_cross").unwrap().requirement));
        assert!(starter.is_requirement_met(catalog.get("rk_roundhouse").unwrap().requirement));
        assert!(!starter.is_requirement_met(catalog.get("rk_ua_palm").unwrap().requirement));
        assert!(!starter.is_requirement_met(catalog.get("rk_low_sweep").unwrap().requirement));
        assert!(!starter.is_requirement_met(catalog.get("rk_elbow").unwrap().requirement));
        assert!(!starter.is_requirement_met(catalog.get("rk_knee").unwrap().requirement));
        assert!(!starter.is_requirement_met(catalog.get("rk_ua_low_punish").unwrap().requirement));

        // Unlocking Teras Kasi via globals Image::extended unlocks Teras Kasi moves cleanly!
        let mut globals = nw_globals::Image::default();
        assert!(nw_globals::add(&mut globals, GLOBAL_UNLOCK_TERAS_KASI.as_bytes(), nw_globals::KIND_BOOLEAN).is_some());
        nw_globals::set_value_boolean(&mut globals, GLOBAL_UNLOCK_TERAS_KASI.as_bytes(), 1);
        assert_eq!(globals.counts()[nw_globals::KIND_NUMBER as usize], 0);
        assert_eq!(globals.counts()[nw_globals::KIND_BOOLEAN as usize], 0);

        let earned = CombatUnlockFlags::from_globals(&globals);
        assert!(earned.echani_boxing);
        assert!(earned.teras_kasi);
        assert!(!earned.wing_chun);
        assert!(!earned.tempest_capoeira);
        assert!(earned.is_requirement_met(catalog.get("rk_elbow").unwrap().requirement));
        assert!(earned.is_requirement_met(catalog.get("rk_knee").unwrap().requirement));
        assert!(!earned.is_requirement_met(catalog.get("rk_ua_palm").unwrap().requirement));
    }

    #[test]
    fn hitbox_phase_sweep_geometry_and_mesh_cover_windup_active_cancel_recovery() {
        let catalog = MoveCatalog::default();
        let mv = catalog.get("rk_roundhouse").expect("rk_roundhouse");
        let (a0, a1) = mv.primary_active_span_s();
        let (c0, c1) = mv.cancel_combo_window;

        let windup = solve_move_hitbox(mv, a0 * 0.4, Vec3::ZERO, 0.0);
        assert_eq!(windup.phase, PlaybackPhase::Windup);
        assert_eq!(windup.active_window_index, None);

        let active_mid = solve_move_hitbox(mv, (a0 + a1) * 0.5, Vec3::ZERO, 0.0);
        assert_eq!(active_mid.phase, PlaybackPhase::ActiveHitbox);
        assert_eq!(active_mid.active_window_index, Some(1));
        assert_eq!(active_mid.height_band, HitHeightBand::High);
        assert!((active_mid.reach_m - mv.reach_m).abs() < 1e-4);
        assert!((active_mid.sweep_angle_deg - mv.sweep_arc_deg).abs() < 1e-4);
        assert!(active_mid.primary_capsule.length_m() > 0.5);
        assert!(!active_mid.sweep_wedges.is_empty());
        assert!((active_mid.sweep_wedges[0].active_progress_01 - 0.5).abs() < 0.05);

        let cancel = solve_move_hitbox(mv, (c0 + c1) * 0.5, Vec3::ZERO, 0.0);
        assert_eq!(cancel.phase, PlaybackPhase::CancelWindow);

        let recovery = solve_move_hitbox(mv, (c1 + mv.duration_s) * 0.5, Vec3::ZERO, 0.0);
        assert_eq!(recovery.phase, PlaybackPhase::Recovery);

        // GPU overlay mesh produces valid finite triangles & line pairs.
        let mesh = build_hitbox_mesh_3d(&active_mid);
        assert!(!mesh.ribbon_triangles.is_empty());
        assert_eq!(mesh.ribbon_triangles.len() % 3, 0);
        assert!(!mesh.wireframe_lines.is_empty());
        assert_eq!(mesh.wireframe_lines.len() % 2, 0);
        assert!(mesh.ribbon_triangles.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));
        assert!(mesh.wireframe_lines.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));

        // Dual-wield & double-blade moves produce BOTH primary & secondary capsules!
        let dual_mv = catalog.get("rk_dw_spin").unwrap();
        let dual_shape = solve_move_hitbox(dual_mv, 0.35, Vec3::ZERO, 0.0);
        assert!(dual_shape.secondary_capsule.is_some());
        let staff_mv = catalog.get("rk_st_spin").unwrap();
        let staff_shape = solve_move_hitbox(staff_mv, 0.40, Vec3::ZERO, 0.0);
        assert!(staff_shape.secondary_capsule.is_some());
    }

    #[test]
    fn full_chain_timing_dps_and_seamless_clip_blending() {
        let catalog = MoveCatalog::default();
        let chain = catalog.default_chain_for(
            ComboStyleCategory::Unarmed,
            &CombatUnlockFlags::starter_default(),
        );
        assert_eq!(chain.populated_count(), 5);

        let metrics = evaluate_combo_chain(&chain, &catalog);
        assert_eq!(metrics.segments.len(), 5);
        assert!(metrics.total_duration_s > 1.2 && metrics.total_duration_s < 4.0);
        assert!(metrics.dps > 25.0 && metrics.dps.is_finite());
        assert!(metrics.total_stamina_cost > 30.0);
        assert!(metrics.has_stagger && metrics.has_interrupt && metrics.has_aoe && metrics.has_guard_break);

        // Monotonic segment handoffs and seamless crossfade at start of step 2.
        for w in metrics.segments.windows(2) {
            assert!((w[0].chain_end_s - w[1].chain_start_s).abs() < 1e-5);
            assert!(w[1].crossfade_in_s >= 0.030);
        }

        let s0 = sample_combo_chain_at(&chain, &catalog, 0.05, Vec3::ZERO, 0.0).unwrap();
        assert_eq!(s0.active_segment_index, 0);
        assert_eq!(s0.active_clip_id, "rk_jab");
        assert_eq!(s0.blend_from_clip_id, None);

        let seg1_start = metrics.segments[1].chain_start_s;
        let s1_blend = sample_combo_chain_at(&chain, &catalog, seg1_start + 0.015, Vec3::ZERO, 0.0).unwrap();
        assert_eq!(s1_blend.active_segment_index, 1);
        assert_eq!(s1_blend.active_clip_id, "rk_cross");
        assert_eq!(s1_blend.blend_from_clip_id.as_deref(), Some("rk_jab"));
        assert!(s1_blend.blend_alpha_01 > 0.0 && s1_blend.blend_alpha_01 < 1.0);

        let s_last = sample_combo_chain_at(
            &chain,
            &catalog,
            metrics.total_duration_s - 0.05,
            Vec3::ZERO,
            0.0,
        )
        .unwrap();
        assert_eq!(s_last.active_segment_index, 4);
        assert_eq!(s_last.active_clip_id, "rk_roundhouse");
    }

    #[test]
    fn preview_clock_supports_slowmo_pause_scrub_and_60hz_frame_step() {
        let mut clock = PreviewClock::default();
        assert_eq!(clock.speed, PreviewSpeed::Normal);
        clock.speed = clock.speed.slower();
        assert_eq!(clock.speed, PreviewSpeed::Half);
        clock.speed = clock.speed.slower();
        assert_eq!(clock.speed, PreviewSpeed::Quarter);

        clock.advance(0.40, 1.0);
        assert!((clock.time_s - 0.10).abs() < 1e-5);

        clock.step_frame(1, 1.0);
        assert!(clock.paused);
        assert!((clock.time_s - (0.10 + 1.0 / 60.0)).abs() < 1e-4);

        let before = clock.time_s;
        clock.advance(0.50, 1.0);
        assert!((clock.time_s - before).abs() < 1e-6, "paused clock must not advance");

        clock.scrub_normalized(0.75, 0.80);
        assert!((clock.time_s - 0.60).abs() < 1e-5);
    }

    #[test]
    fn loads_real_redeemed_combat_toml_from_pack_dir_on_disk() {
        let tmp_root = std::env::temp_dir().join(format!(
            "pr_combo_builder_pack_test_{}",
            std::process::id()
        ));
        let movesets_dir = tmp_root.join("movesets");
        fs::create_dir_all(&movesets_dir).expect("create temp movesets dir");
        let toml_path = movesets_dir.join("redeemed_combat.toml");
        let sample_toml = r#"
[clip."rk_elbow"]
tempo = 1.10
hit_window = [0.24, 0.54]
cancel_combo = [0.58, 0.94]
hitstop_ms = 58
reach_m = 0.81
sweep_arc_deg = 114.0
damage_mult = 1.32
stagger = true
interrupt = true

[clip."rk_tk_steel_palm"]
tempo = 1.0
length_s = 0.62
hit_window = [0.22, 0.52]
cancel_combo = [0.55, 0.92]
reach_m = 0.93
sweep_arc_deg = 96.0
damage_mult = 1.48
guard_break = true
height_band = "mid"
display_name = "Teras Kasi Steel Palm"
"#;
        fs::write(&toml_path, sample_toml).expect("write redeemed_combat.toml");

        let catalog = MoveCatalog::load_default_from_pack(Some(&tmp_root));
        let _ = fs::remove_dir_all(&tmp_root);

        let elbow = catalog.get("rk_elbow").expect("rk_elbow present");
        assert!(elbow.from_catalog);
        assert_eq!(elbow.hitstop_ms, 58);
        assert!((elbow.reach_m - 0.81).abs() < 1e-4);
        assert!((elbow.sweep_arc_deg - 114.0).abs() < 1e-4);
        assert!((elbow.damage_mult - 1.32).abs() < 1e-4);

        let steel_palm = catalog.get("rk_tk_steel_palm").expect("rk_tk_steel_palm loaded from disk toml");
        assert_eq!(steel_palm.display_name, "Teras Kasi Steel Palm");
        assert_eq!(
            steel_palm.requirement,
            MoveStyleRequirement::Unarmed(UnarmedSubStyle::TerasKasiEightLimbs)
        );
        assert!(steel_palm.flags.guard_break);
    }
}
