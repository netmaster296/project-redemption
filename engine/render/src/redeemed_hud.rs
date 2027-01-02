//! Diegetic Combat HUD, Bullet-Time Radial Style Wheel & 7-Tab GTA VI–Style Overlay
//! for Redeemed KOTOR Combat Engine V2.
//!
//! Pure `wgpu` 2D vector + textured renderer (zero new dependencies) using KOTOR II's authentic
//! `fnt_d16x16b` proportional font atlas and dark obsidian + muted ice-cyan visual design.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};
use tsl_anim::LightsaberForm;
use tsl_formats::txi::Txi;
use tsl_formats::ResType;
use tsl_render::camera::Camera;
use tsl_render::feedback::{self, AlignmentGainKind, AlignmentGainToast, AlignmentToastQueue};
use tsl_render::gamepad::{PadFrame, button as pad_btn};
use tsl_render::resources::Resources;

use crate::redeemed_classes::{
    ActiveStyle, BuildPresetId, ClassBuildProfile, ForceFormKind, WeaponKind, build_preset,
};
use crate::redeemed_gunfu::TechGadgetKind;
use crate::redeemed_playtest::{
    AudioSettings, CharacterCombatStats, ControlsConfig, ControlsMenuState, DIFFICULTY_MAX,
    DIFFICULTY_MIN, ForceAlignment, ForceForm, ForcePower, KeyAction, MenuTab, PadAction, PadBind,
    RebindTarget, SparringMode, TrainingOpponentChoice, difficulty_tier_label,
    effective_enemy_intelligence, enemy_cooldown_scale, enemy_damage_scale,
    intelligence_tier_label, keycode_name, kotor2_spell_display_name,
    summarize_kotor2_campaign_feats,
};

/// Virtual 16:9 UI coordinate space (`1280 x 720`, scales cleanly to any window/screenshot resolution).
pub const UI_W: f32 = 1280.0;
pub const UI_H: f32 = 720.0;

/// Controller diagram rect in `1280x720` virtual coordinates (`760 x 427.5`, exact 16:9).
pub const DIAG_X: f32 = 260.0;
pub const DIAG_Y: f32 = 152.0;
pub const DIAG_W: f32 = 760.0;
pub const DIAG_H: f32 = 427.5;

pub fn diag_point(u: f32, v: f32) -> (f32, f32) {
    (DIAG_X + u * DIAG_W, DIAG_Y + v * DIAG_H)
}

// 7-Tab Header & Footer interactive button rectangles in `1280x720` virtual coordinates.
pub const TAB_CTRL_RECT: [f32; 4] = [404.0, 46.0, 96.0, 40.0];
pub const TAB_KBM_RECT: [f32; 4] = [506.0, 46.0, 100.0, 40.0];
pub const TAB_MOVE_RECT: [f32; 4] = [612.0, 46.0, 108.0, 40.0];
pub const TAB_STATS_RECT: [f32; 4] = [726.0, 46.0, 108.0, 40.0];
pub const TAB_FORCE_RECT: [f32; 4] = [840.0, 46.0, 118.0, 40.0];
pub const TAB_AUDIO_RECT: [f32; 4] = [964.0, 46.0, 108.0, 40.0];
pub const TAB_ARENA_RECT: [f32; 4] = [1078.0, 46.0, 130.0, 40.0];
pub const BTN_RESET_RECT: [f32; 4] = [854.0, 644.0, 188.0, 34.0];
pub const BTN_RESUME_RECT: [f32; 4] = [1054.0, 644.0, 166.0, 34.0];

/// Tab 7 (`7. ARENA`) interactive Combat Difficulty slider & buttons.
pub fn arena_diff_minus_rect() -> [f32; 4] {
    [84.0, 146.0, 42.0, 32.0]
}
pub fn arena_diff_track_rect() -> [f32; 4] {
    [136.0, 148.0, 684.0, 28.0]
}
pub fn arena_diff_plus_rect() -> [f32; 4] {
    [830.0, 146.0, 42.0, 32.0]
}
/// Tab 7 (`7. ARENA`) clickable `VERBOSE HUD: OFF / ON` toggle pill (left of Blood & Gore pill).
pub fn arena_verbose_hud_toggle_rect() -> [f32; 4] {
    [758.0, 118.0, 198.0, 26.0]
}

/// Tab 7 (`7. ARENA`) clickable `BLOOD & GORE: ON / OFF` toggle pill (upper-right of difficulty panel).
pub fn arena_gore_toggle_rect() -> [f32; 4] {
    [966.0, 118.0, 232.0, 26.0]
}

/// Tab 7 (`7. ARENA`) 4 mode / action pills (`ACTIVE DUEL`, `TRAINING`, `FREE ROAM`, `RESET MEMORY`).
pub fn arena_mode_btn_rect(index: usize) -> [f32; 4] {
    let w = 274.0;
    let gap = 12.0;
    [76.0 + index as f32 * (w + gap), 220.0, w, 30.0]
}

/// Tab 7 (`7. ARENA`) 2-column x 7-row Training Opponent selector cards (`0..13`),
/// fitting all 13 cards (including Malachor V Trio, Prototype Mining Droid Superboss,
/// & Malachor Gauntlet 5v1) cleanly above the `y = 628` footer divider with zero overlap!
pub fn arena_opponent_card_rect(index: usize) -> [f32; 4] {
    let col = index % 2;
    let row = index / 2;
    let x = if col == 0 { 64.0 } else { 650.0 };
    [x, 288.0 + row as f32 * 49.0, 566.0, 45.0]
}

/// Tab 4 compact 2-column × 7-row KOTOR Build & Challenge-Run Preset button rects (`0..13`).
pub fn build_class_preset_btn_rect(index: usize) -> [f32; 4] {
    let col = index % 2;
    let row = index / 2;
    [662.0 + col as f32 * 273.0, 228.0 + row as f32 * 31.5, 267.0, 28.0]
}

/// Tab 4 Build Preset button rect alias forwarding directly into the 13-preset grid (`0..13`).
#[allow(dead_code)]
pub fn build_preset_btn_rect(index: usize) -> [f32; 4] {
    build_class_preset_btn_rect(index)
}

/// Tab 4 Combat Feats, Toughness, Forms & Training toggle pills (`0..8`), cleanly below the 13-preset grid.
pub fn build_feat_toggle_rect(index: usize) -> [f32; 4] {
    [662.0, 464.0 + index as f32 * 19.0, 540.0, 17.5]
}

/// Tab 4 Quick Weapon Loadouts (`Single Saber`, `Dual Sabers`, `Saberstaff`, `Unarmed`, `Dual Pistols`, `Rifle`).
pub const QUICK_WEAPON_LOADOUTS: [(&str, WeaponKind); 6] = [
    ("1H SABER", WeaponKind::LightsaberSingle),
    ("DUAL SABER", WeaponKind::LightsaberDual),
    ("SABERSTAFF", WeaponKind::LightsaberDouble),
    ("UNARMED", WeaponKind::Unarmed),
    ("DUAL PISTOL", WeaponKind::BlasterDualPistols),
    ("RIFLE", WeaponKind::BlasterRifle),
];

/// Tab 4 clickable Quick Weapon Loadout pill rect (`0..6`) inside the left-bottom style breakdown panel.
pub fn build_weapon_loadout_btn_rect(index: usize) -> [f32; 4] {
    let w = 86.0;
    let gap = 5.0;
    [76.0 + index as f32 * (w + gap), 592.0, w, 21.0]
}

/// Tab 5 (`5. FORCE LOADOUT`) 2-column grid row rects for all 16 KOTOR II Force Power lines (`0..16`).
pub fn force_loadout_row_rect(index: usize) -> [f32; 4] {
    let col = index / 8;
    let row = index % 8;
    let x = if col == 0 { 64.0 } else { 652.0 };
    [x, 150.0 + row as f32 * 58.0, 566.0, 52.0]
}

/// Tab 5 clickable Tier toggle button (`T1/T2/T3`) inside row `index`.
pub fn force_loadout_tier_btn_rect(index: usize) -> [f32; 4] {
    let r = force_loadout_row_rect(index);
    [r[0] + 324.0, r[1] + 10.0, 56.0, 30.0]
}

/// Tab 5 clickable Quick-Slot bind button (`[1]..[5]`) inside row `index`.
pub fn force_loadout_slot_btn_rect(index: usize, slot: usize) -> [f32; 4] {
    let r = force_loadout_row_rect(index);
    [r[0] + 388.0 + slot as f32 * 34.0, r[1] + 10.0, 30.0, 30.0]
}

/// Interactive slider geometry on Tab 5 (`5. AUDIO`) for channel index `0..5`.
pub fn audio_row_rect(index: usize) -> [f32; 4] {
    [84.0, 152.0 + index as f32 * 84.0, 1112.0, 72.0]
}

pub fn audio_minus_rect(index: usize) -> [f32; 4] {
    let r = audio_row_rect(index);
    [r[0] + 448.0, r[1] + 20.0, 40.0, 32.0]
}

pub fn audio_slider_track_rect(index: usize) -> [f32; 4] {
    let r = audio_row_rect(index);
    [r[0] + 498.0, r[1] + 22.0, 452.0, 28.0]
}

pub fn audio_plus_rect(index: usize) -> [f32; 4] {
    let r = audio_row_rect(index);
    [r[0] + 960.0, r[1] + 20.0, 40.0, 32.0]
}

/// Stat row `[-]` / `[+]` button rects on Tab 4 (`CHARACTER & FORCE`) for attribute index `0..6`.
pub fn stat_row_rect(index: usize) -> [f32; 4] {
    [64.0, 134.0 + index as f32 * 40.0, 564.0, 36.0]
}

/// Clickable `FORCE JUMP VAULT [ENABLED / DISABLED]` toggle bar on Tab 4 (`CHARACTER & FORCE`)
/// positioned directly beneath the 6 attribute rows (`y = 378..406`).
pub const FORCE_JUMP_TOGGLE_RECT: [f32; 4] = [64.0, 378.0, 564.0, 28.0];

pub fn stat_minus_rect(index: usize) -> [f32; 4] {
    let r = stat_row_rect(index);
    [r[0] + r[2] - 102.0, r[1] + 5.0, 40.0, 26.0]
}

pub fn stat_plus_rect(index: usize) -> [f32; 4] {
    let r = stat_row_rect(index);
    [r[0] + r[2] - 54.0, r[1] + 5.0, 40.0, 26.0]
}

/// Single-Slot Force Form selector button rects on Tab 4 right column (`0..5`: Standard, Channel, Affinity, Potency, Mastery).
pub fn force_form_btn_rect(index: usize) -> [f32; 4] {
    let w = 104.0;
    let gap = 6.5;
    [662.0 + index as f32 * (w + gap), 138.0, w, 28.0]
}

/// Force Power `[UPGRADE]` button rects on Tab 4 right column (`0..5`: Push, Lightning, Speed, Valor, Heal).
/// Row card spans `x = 664..1200`, so `x = 1088, w = 102` (`right = 1190`) sits cleanly `10 px` inside the border.
#[allow(dead_code)]
pub fn power_upgrade_btn_rect(index: usize) -> [f32; 4] {
    let row_y = 312.0 + index as f32 * 58.0;
    [1088.0, row_y + 11.0, 102.0, 30.0]
}

pub fn rect_contains(r: [f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

pub fn key_row_rect(index: usize) -> [f32; 4] {
    let col = if index < 10 { 0 } else { 1 };
    let row = if index < 10 { index } else { index - 10 };
    let x = if col == 0 { 68.0 } else { 656.0 };
    let y = 132.0 + (row as f32) * 46.0;
    [x, y, 556.0, 39.0]
}

// ============================================================================
// 1. Bullet-Time Radial Style Wheel State (8 Slices)
// ============================================================================

/// One of the 8 selectable combat styles on the Bullet-Time Radial Wheel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelStyle {
    Form(LightsaberForm),
    Unarmed,
}

impl WheelStyle {
    pub const ALL: [Self; 8] = [
        Self::Form(LightsaberForm::ShiiCho),
        Self::Form(LightsaberForm::Makashi),
        Self::Form(LightsaberForm::Soresu),
        Self::Form(LightsaberForm::Ataru),
        Self::Form(LightsaberForm::Shien),
        Self::Form(LightsaberForm::Niman),
        Self::Form(LightsaberForm::Juyo),
        Self::Unarmed,
    ];

    pub fn short_num(self) -> &'static str {
        match self {
            Self::Form(LightsaberForm::ShiiCho) => "I",
            Self::Form(LightsaberForm::Makashi) => "II",
            Self::Form(LightsaberForm::Soresu) => "III",
            Self::Form(LightsaberForm::Ataru) => "IV",
            Self::Form(LightsaberForm::Shien) => "V",
            Self::Form(LightsaberForm::Niman) => "VI",
            Self::Form(LightsaberForm::Juyo) => "VII",
            Self::Unarmed => "0",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Form(LightsaberForm::ShiiCho) => "SHII-CHO",
            Self::Form(LightsaberForm::Makashi) => "MAKASHI",
            Self::Form(LightsaberForm::Soresu) => "SORESU",
            Self::Form(LightsaberForm::Ataru) => "ATARU",
            Self::Form(LightsaberForm::Shien) => "DJEM SO",
            Self::Form(LightsaberForm::Niman) => "NIMAN",
            Self::Form(LightsaberForm::Juyo) => "JUYO",
            Self::Unarmed => "UNARMED",
        }
    }

    pub fn full_title(self) -> &'static str {
        match self {
            Self::Form(LightsaberForm::ShiiCho) => "FORM I // SHII-CHO",
            Self::Form(LightsaberForm::Makashi) => "FORM II // MAKASHI",
            Self::Form(LightsaberForm::Soresu) => "FORM III // SORESU",
            Self::Form(LightsaberForm::Ataru) => "FORM IV // ATARU",
            Self::Form(LightsaberForm::Shien) => "FORM V // SHIEN - DJEM SO",
            Self::Form(LightsaberForm::Niman) => "FORM VI // NIMAN",
            Self::Form(LightsaberForm::Juyo) => "FORM VII // JUYO - VAAPAD",
            Self::Unarmed => "UNARMED // MARTIAL ARTS",
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Self::Form(LightsaberForm::ShiiCho) => "DETERMINATION // BALANCED SWEEPS",
            Self::Form(LightsaberForm::Makashi) => "CONTENTION // NEEDLE LUNGE DUELIST",
            Self::Form(LightsaberForm::Soresu) => "RESILIENCE // IMPENETRABLE GUARD",
            Self::Form(LightsaberForm::Ataru) => "AGGRESSION // ACROBATIC VELOCITY",
            Self::Form(LightsaberForm::Shien) => "PERSEVERANCE // HEAVY CLEAVE COUNTER",
            Self::Form(LightsaberForm::Niman) => "MODERATION // BALANCED FORCE FLOW",
            Self::Form(LightsaberForm::Juyo) => "FEROCITY // RELENTLESS WHIRLWIND",
            Self::Unarmed => "ECHANI // JAB - SWEEP - SPINNING HEEL",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(2)
    }
}

/// The 3 D-Pad / bumper-separated pages of the always-accessible `Hold LB` Style Wheel (Entry #130).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StyleWheelPage {
    /// Page 1: Combat Feat Forms (`Power Attack` / `Flurry` / `Critical Strike` or ranged equivalents).
    FeatForms,
    /// Page 2: Lightsaber Forms (`I..VII`) when saber equipped, Unarmed Disciplines when unarmed,
    /// or Blaster / Non-Jedi Melee Disciplines.
    #[default]
    WeaponForms,
    /// Page 3: Force Forms (`Channel`, `Affinity`, `Potency`, `Mastery`, plus `OFF`).
    ForceForms,
}

impl StyleWheelPage {
    pub const ALL: [Self; 3] = [Self::FeatForms, Self::WeaponForms, Self::ForceForms];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::FeatForms => 0,
            Self::WeaponForms => 1,
            Self::ForceForms => 2,
        }
    }

    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::FeatForms => Self::WeaponForms,
            Self::WeaponForms => Self::ForceForms,
            Self::ForceForms => Self::FeatForms,
        }
    }

    #[inline]
    pub const fn prev(self) -> Self {
        match self {
            Self::FeatForms => Self::ForceForms,
            Self::WeaponForms => Self::FeatForms,
            Self::ForceForms => Self::WeaponForms,
        }
    }

    #[inline]
    pub const fn tab_title(self, weapon: WeaponKind) -> &'static str {
        match self {
            Self::FeatForms => "1: FEAT FORMS",
            Self::WeaponForms => {
                if weapon.is_lightsaber() {
                    "2: SABER FORMS"
                } else if weapon.is_unarmed() {
                    "2: UNARMED ARTS"
                } else if weapon.is_blaster() {
                    "2: GUN-FU ARTS"
                } else {
                    "2: MELEE ARTS"
                }
            }
            Self::ForceForms => "3: FORCE FORMS",
        }
    }
}

/// One pure-ASCII selectable slice on any of the 3 pages of the `Hold LB` Style Wheel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleWheelSlice {
    pub badge: String,
    pub short_name: String,
    pub full_title: String,
    pub tagline: String,
    pub unlocked: bool,
    pub active: bool,
}

/// Interactive state for the always-accessible Bullet-Time 3-Page Radial Style Wheel (`Hold LB` or `Hold V`).
#[derive(Clone, Debug)]
pub struct RadialWheelState {
    pub open: bool,
    pub hovered: usize,
    pub active: usize,
    pub aim_dir: Option<(f32, f32)>,
    pub stick_aimed: bool,
    pub page: StyleWheelPage,
    pub slice_count: usize,
    pub page_slices: [Vec<StyleWheelSlice>; 3],
    pub layered_summary: String,
}

impl Default for RadialWheelState {
    fn default() -> Self {
        Self {
            open: false,
            hovered: 2,
            active: 2,
            aim_dir: None,
            stick_aimed: false,
            page: StyleWheelPage::WeaponForms,
            slice_count: 8,
            page_slices: [Vec::new(), Vec::new(), Vec::new()],
            layered_summary: String::new(),
        }
    }
}

impl RadialWheelState {
    pub fn open_for(&mut self, current: WheelStyle) {
        let idx = current.index();
        self.open = true;
        self.page = StyleWheelPage::WeaponForms;
        self.slice_count = WheelStyle::ALL.len();
        self.page_slices = [Vec::new(), Vec::new(), Vec::new()];
        self.active = idx;
        self.hovered = idx;
        self.aim_dir = None;
        self.stick_aimed = false;
    }

    /// Opens the 3-page D-Pad/bumper-separated Layered Style Wheel (Entry #130) directly on `page`.
    pub fn open_layered(
        &mut self,
        page: StyleWheelPage,
        pages: [Vec<StyleWheelSlice>; 3],
        layered_summary: String,
    ) {
        self.open = true;
        self.page_slices = pages;
        self.layered_summary = layered_summary;
        self.aim_dir = None;
        self.stick_aimed = false;
        self.set_page(page);
    }

    /// Updates page slice metadata in place while keeping the wheel open (e.g. live layer toggles).
    pub fn refresh_layered(
        &mut self,
        pages: [Vec<StyleWheelSlice>; 3],
        layered_summary: String,
    ) {
        self.page_slices = pages;
        self.layered_summary = layered_summary;
        let slices = &self.page_slices[self.page.index()];
        self.slice_count = slices.len().max(1);
        self.active = slices.iter().position(|s| s.active).unwrap_or(0);
        if self.hovered >= self.slice_count {
            self.hovered = self.active.min(self.slice_count - 1);
        }
    }

    /// Switches to `page` (`FeatForms`, `WeaponForms`, `ForceForms`), syncing `slice_count` and
    /// snapping hover onto that page's currently active slice.
    pub fn set_page(&mut self, page: StyleWheelPage) {
        self.page = page;
        let slices = &self.page_slices[page.index()];
        if slices.is_empty() {
            self.slice_count = WheelStyle::ALL.len();
            self.hovered = self.hovered.min(self.slice_count - 1);
            self.active = self.active.min(self.slice_count - 1);
        } else {
            self.slice_count = slices.len();
            self.active = slices.iter().position(|s| s.active).unwrap_or(0);
            self.hovered = self.active;
        }
        self.aim_dir = None;
    }

    /// Cycles pages cleanly (`delta > 0` = right/next, `delta < 0` = left/prev).
    pub fn step_page(&mut self, delta: i32) {
        let next = if delta >= 0 { self.page.next() } else { self.page.prev() };
        self.set_page(next);
    }

    /// Steps hovered slice cleanly via D-Pad Up/Down.
    pub fn step_hovered(&mut self, delta: i32) {
        let n = self.active_slice_count();
        if n == 0 {
            return;
        }
        let cur = self.hovered.min(n - 1) as isize;
        let next = (cur + if delta >= 0 { 1 } else { -1 }).rem_euclid(n as isize) as usize;
        self.hovered = next;
        self.stick_aimed = true;
    }

    #[inline]
    pub fn is_layered(&self) -> bool {
        self.page_slices.iter().any(|p| !p.is_empty())
    }

    #[inline]
    pub fn active_slice_count(&self) -> usize {
        let slices = &self.page_slices[self.page.index()];
        if slices.is_empty() {
            self.slice_count.max(1)
        } else {
            slices.len()
        }
    }

    pub fn hovered_slice(&self) -> Option<&StyleWheelSlice> {
        let slices = &self.page_slices[self.page.index()];
        slices.get(self.hovered.min(slices.len().saturating_sub(1)))
    }

    pub fn close(&mut self) -> WheelStyle {
        self.open = false;
        WheelStyle::ALL[self.hovered.min(WheelStyle::ALL.len() - 1)]
    }

    /// Updates hovered slice from a 2D aim vector `(x right, y down in screen coords)`.
    pub fn update_aim(&mut self, dx: f32, dy: f32, deadzone: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            self.aim_dir = None;
            return;
        }
        let mag = (dx * dx + dy * dy).sqrt();
        if mag < deadzone {
            self.aim_dir = None;
            return;
        }
        let nx = dx / mag;
        let ny = dy / mag;
        self.aim_dir = Some((nx, ny));
        self.stick_aimed = true;
        let n = self.active_slice_count().max(1);
        let span = std::f32::consts::TAU / (n as f32);
        // Slice 0 centered at top (0, -1), clockwise in `TAU / n` increments.
        let angle = ny.atan2(nx) + std::f32::consts::FRAC_PI_2;
        let norm = angle.rem_euclid(std::f32::consts::TAU);
        let slice = ((norm + span * 0.5) / span).floor() as usize % n;
        self.hovered = slice;
    }

    pub fn selected_style(&self) -> WheelStyle {
        WheelStyle::ALL[self.hovered.min(WheelStyle::ALL.len() - 1)]
    }
}

// ============================================================================
// 2. Live Combat HUD Snapshot (World-to-Screen Popups, Enemy Bar, Vitals, Combo)
// ============================================================================

/// Screen-projected floating damage popup.
#[derive(Clone, Debug)]
pub struct DamagePopupHud {
    pub world_pos: Vec3,
    pub text: String,
    pub is_crit: bool,
    pub is_force: bool,
    pub is_heavy: bool,
    pub age_s: f32,
    pub lifetime_s: f32,
}

/// Top-center enemy readout for the locked or most recently damaged opponent.
#[derive(Clone, Debug)]
pub struct EnemyHudInfo {
    pub name: String,
    #[allow(dead_code)]
    pub mode_label: &'static str,
    pub hp: i32,
    pub max_hp: i32,
    pub guard: f32,
    pub max_guard: f32,
    pub is_blocking: bool,
    pub is_guard_broken: bool,
    pub is_unblockable_telegraph: bool,
    pub is_parryable_telegraph: bool,
    pub is_boss: bool,
    pub is_droid: bool,
    pub intelligence_pct: u8,
    pub survived_encounters: u32,
    pub adaptation_summary: String,
    pub status_tag: Option<&'static str>,
    pub locked: bool,
    pub is_aggroed: bool,
    pub world_anchor: Vec3,
}

/// Live Yellow (Parryable) vs Red (Unblockable / Evade) enemy hand & body combat telegraph glow.
#[derive(Clone, Debug)]
pub struct EnemyTelegraphVisual {
    pub hand_world: Vec3,
    #[allow(dead_code)]
    pub body_world: Vec3,
    pub unblockable: bool,
    pub progress_01: f32,
    #[allow(dead_code)]
    pub enemy_name: String,
}

/// Live world-space bone-anchored molten-to-charred lightsaber slash scorch mark or unarmed gore wound.
#[derive(Clone, Copy, Debug)]
pub struct ScorchMarkVisual {
    pub a: Vec3,
    pub b: Vec3,
    pub age_s: f32,
    pub intensity: f32,
    pub is_lethal: bool,
    pub is_saber: bool,
}

/// Live 3D ballistic ember, charred smoke, or subtle arterial droplet particle.
#[derive(Clone, Copy, Debug)]
pub struct GoreParticleVfx {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age_s: f32,
    pub max_age_s: f32,
    pub color: [f32; 4],
    pub size: f32,
    pub is_ember: bool,
    pub is_smoke: bool,
}

/// Live 3D crackling Force Storm / Death Field / Destroy Droid / Stasis lightning & energy arc.
#[derive(Clone, Copy, Debug)]
pub struct ForceBoltVfx {
    pub from: Vec3,
    pub to: Vec3,
    pub color: [f32; 4],
    pub age_s: f32,
    pub lifetime_s: f32,
    pub seed: u32,
    pub forks: u8,
}

/// Category of 3D world-space contact VFX burst rendered at exact blade/limb intersection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactVfxKind {
    SaberHit,
    SaberCrit,
    UnarmedHit,
    GuardBreak,
    BladeClash,
    MuzzleFlash,
    BlasterImpact,
}

/// Live 3D ballistic contact-spark & flash burst anchored at exact world-space `origin`.
#[derive(Clone, Debug)]
pub struct ImpactSparkBurstVfx {
    pub origin: Vec3,
    pub kind: ImpactVfxKind,
    pub age_s: f32,
    pub lifetime_s: f32,
    pub seed: u32,
}

/// Live 3D ground-hugging translucent 360-degree Force Wave shockwave ring anchored at `origin`.
#[derive(Clone, Debug)]
pub struct ForceWaveRingVfx {
    pub origin: Vec3,
    pub age_s: f32,
    pub lifetime_s: f32,
    pub max_radius: f32,
}

/// Live 3D ballistic molten fireball belched by Superboss #1 (`PrototypeFurnaceDroid`).
#[derive(Clone, Copy, Debug)]
pub struct MoltenFireballVfx {
    pub pos: Vec3,
    pub vel: Vec3,
    pub radius: f32,
    pub age_s: f32,
    pub max_life: f32,
}

/// Live 3D lingering burning floor magma/fire pool left by a detonated `FurnaceFireball`.
#[derive(Clone, Copy, Debug)]
pub struct FirePoolVfx {
    pub pos: Vec3,
    pub radius: f32,
    pub remaining_s: f32,
    pub max_duration_s: f32,
}

/// Live class, style, weapon, preset, and KOTOR II character-sheet sync context displayed in the 7-Tab Overlay (Tabs 1–5).
#[derive(Clone, Debug)]
pub struct MenuBuildContext {
    pub profile: ClassBuildProfile,
    pub active_style: ActiveStyle,
    pub active_preset: Option<BuildPresetId>,
    pub weapon_kind: WeaponKind,
    /// True when synced live from a campaign `SimPartySnapshot` (not Dantooine Arena sandbox / manual override).
    pub campaign_synced: bool,
    /// Exact learned KOTOR II Force Power tiers (`0` = unlearned, `1..=3` = learned tier) indexed by `ForcePower::index()`.
    pub known_power_tiers: [u8; 16],
    /// Live 5-slot quick-cast bar (`Some(p)` = bound known power; `None` = empty/unlearned slot in campaign mode).
    pub force_slots: [Option<ForcePower>; 5],
    /// Raw `spells.2da` IDs known by the live campaign PC (for exact KOTOR II Start-Menu / Character-Sheet parity).
    pub raw_known_powers: Vec<u16>,
}

impl Default for MenuBuildContext {
    fn default() -> Self {
        let profile = build_preset(BuildPresetId::JediGuardianDuelist);
        let active_style = profile.default_style;
        let weapon_kind = profile.weapon_kind;
        let mut known_power_tiers = [0u8; 16];
        for p in ForcePower::ALL {
            known_power_tiers[p.index()] = p.max_tier();
        }
        Self {
            profile,
            active_style,
            active_preset: Some(BuildPresetId::JediGuardianDuelist),
            weapon_kind,
            campaign_synced: false,
            known_power_tiers,
            force_slots: ForcePower::DEFAULT_LOADOUT.map(Some),
            raw_known_powers: Vec::new(),
        }
    }
}

/// Category of each slot in the KOTOR II-styled 8-slot bottom-left action bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionSlotCategory {
    Medical,        // Slot 0: Medpacs + Antidotes + Stims (non-droid) OR Repair/Construction Kits (droid)
    Buff,           // Slot 1: Valor, Speed, Aura, Energy Resist, Battle Med, Heal
    Stun,           // Slot 2: Stasis, Insanity, Destroy Droid, Whirlwind
    Offensive,      // Slot 3: Push/Wave, Lightning/Storm, Death Field, Scream, Crush
    Debuff,         // Slot 4: Breach, Plague, Kill, Drain Force
    LightsaberForm, // Slot 5: Active Lightsaber Form (OR Mandalore Implant Switching for Mandalore!)
    ForceForm,      // Slot 6: Active Force Form (simultaneous with Lightsaber Form!)
    Mine,           // Slot 7: Mines / Traps (Frag, Plasma, Gas, Flash, Sonic Mines!)
}

/// Per-slot snapshot for the KOTOR II-styled 8-slot bottom-left action bar.
#[derive(Clone, Debug)]
pub struct ActionBarSlotSnap {
    pub category: ActionSlotCategory,
    pub short_tag: &'static str,
    pub item_label: String,
    pub sub_label: String,
    #[allow(dead_code)]
    pub quick_bind_kb: &'static str,
    #[allow(dead_code)]
    pub quick_bind_pad: &'static str,
    pub icon_key: &'static str,
    pub icon_resref: String,
    pub option_count: usize,
    pub option_index: usize,
    pub usable: bool,
    pub active_highlight: bool,
    pub cooldown_frac: f32,
}

/// Snapshot of the KOTOR II-styled 8-slot bottom-left action bar
/// (`MED | BUFF | STUN | OFF | DEBUF | SABER/IMPLT | FORCE | MINE`).
#[derive(Clone, Debug, Default)]
pub struct ActionBarSnap {
    pub visible: bool,
    pub selected_slot: usize,
    pub hovered: Option<ActionBarHit>,
    pub desc_alpha: f32,
    pub slots: Vec<ActionBarSlotSnap>,
    pub hint_line: String,
}

/// Mouse hit-test result against the bottom-left 8-slot KOTOR II action bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionBarHit {
    Activate(usize),
    CycleUp(usize),
    CycleDown(usize),
}

// Authentic KOTOR II bottom-left 8-slot action bar geometry in `1280 x 720` virtual canvas coordinates.
// `8 * 56 + 7 * 4.5 + 14 = 493.5 px` (`x = 10..503.5`, leaving open room before bottom-center posture bar at `x = 519`).
pub const ACTION_BAR_SLOTS: usize = 8;
pub const ACTION_BAR_X: f32 = 10.0;
pub const ACTION_BAR_SLOT_Y: f32 = UI_H - 96.0; // 624.0
pub const ACTION_BAR_SLOT_W: f32 = 56.0;
pub const ACTION_BAR_SLOT_H: f32 = 86.0;
pub const ACTION_BAR_GAP: f32 = 4.5;
pub const ACTION_BAR_PAD_X: f32 = 7.0;
pub const ACTION_BAR_ARROW_H: f32 = 14.0;
pub const ACTION_BAR_TOTAL_W: f32 = ACTION_BAR_SLOTS as f32 * ACTION_BAR_SLOT_W
    + (ACTION_BAR_SLOTS - 1) as f32 * ACTION_BAR_GAP
    + ACTION_BAR_PAD_X * 2.0; // 493.5
pub const ACTION_BAR_TRAY_RECT: [f32; 4] = [
    ACTION_BAR_X,
    ACTION_BAR_SLOT_Y - 2.0,
    ACTION_BAR_TOTAL_W,
    ACTION_BAR_SLOT_H + 4.0,
]; // [10.0, 622.0, 493.5, 90.0] -> y = 622..712
#[allow(dead_code)]
pub const ACTION_BAR_DESC_RECT: [f32; 4] = [ACTION_BAR_X, 594.0, ACTION_BAR_TOTAL_W, 25.0]; // y = 594..619

pub fn action_bar_slot_rect(slot: usize) -> [f32; 4] {
    let sx = ACTION_BAR_X + ACTION_BAR_PAD_X + slot as f32 * (ACTION_BAR_SLOT_W + ACTION_BAR_GAP);
    [sx, ACTION_BAR_SLOT_Y, ACTION_BAR_SLOT_W, ACTION_BAR_SLOT_H]
}

pub fn action_bar_up_rect(slot: usize) -> [f32; 4] {
    let r = action_bar_slot_rect(slot);
    [r[0], r[1], r[2], ACTION_BAR_ARROW_H]
}

pub fn action_bar_down_rect(slot: usize) -> [f32; 4] {
    let r = action_bar_slot_rect(slot);
    [r[0], r[1] + r[3] - ACTION_BAR_ARROW_H, r[2], ACTION_BAR_ARROW_H]
}

pub fn action_bar_center_rect(slot: usize) -> [f32; 4] {
    let r = action_bar_slot_rect(slot);
    [r[0], r[1] + ACTION_BAR_ARROW_H, r[2], r[3] - ACTION_BAR_ARROW_H * 2.0]
}

/// Hit-tests screen/window mouse coordinates `(mx, my)` on a `(ui_w, ui_h)` viewport against the
/// 8-slot KOTOR II bottom-left action bar (`▲` cycle up, center icon activate, `▼` cycle down),
/// mapping into `UI_W x UI_H` (`1280 x 720`) virtual canvas space with the exact scale used by `redeemed_hud.rs`.
#[allow(dead_code)]
pub fn hit_test_action_bar(mx: f32, my: f32, ui_w: f32, ui_h: f32) -> Option<ActionBarHit> {
    if ui_w <= 0.0 || ui_h <= 0.0 {
        return None;
    }
    let vx = mx / ui_w * UI_W;
    let vy = my / ui_h * UI_H;
    if !rect_contains(ACTION_BAR_TRAY_RECT, vx, vy) {
        return None;
    }
    for slot in 0..ACTION_BAR_SLOTS {
        if rect_contains(action_bar_up_rect(slot), vx, vy) {
            return Some(ActionBarHit::CycleUp(slot));
        }
        if rect_contains(action_bar_down_rect(slot), vx, vy) {
            return Some(ActionBarHit::CycleDown(slot));
        }
        if rect_contains(action_bar_center_rect(slot), vx, vy) {
            return Some(ActionBarHit::Activate(slot));
        }
    }
    None
}

/// Per-frame snapshot fed from `RedeemedPlaytest` into `RedeemedUiRenderer`.
#[derive(Clone, Debug)]
pub struct HudSnapshot {
    pub visible: bool,
    pub verbose_hud: bool,
    pub vanilla_hud_integrated: bool,
    pub use_vanilla_bark_overlay: bool,
    pub action_bar: ActionBarSnap,
    pub active_force_form_label: String,
    pub stats: CharacterCombatStats,
    pub build_context: MenuBuildContext,
    pub class_badge: String,
    pub active_style: ActiveStyle,
    pub is_jedi: bool,
    pub pc_is_droid: bool,
    pub droid_chassis_title: String,
    pub droid_tech_cooldowns: [f32; 4],
    pub droid_overdrive_s: f32,
    pub interact_prompt: Option<(String, String)>,
    pub weapon_kind: WeaponKind,
    pub posture: f32,
    pub max_posture: f32,
    pub posture_guard_broken: bool,
    pub flurry_shred_stacks: u8,
    pub quick_draw_s: f32,
    pub sniper_charge_frac: f32,
    /// Normalized blaster barrel heat (`0.0..=1.0`, only displayed when holding a blaster).
    pub blaster_heat_frac: f32,
    /// True during active Overheat / Cooling Vent lockout (`1.15 s`).
    pub blaster_overheated: bool,
    /// Remaining Cooling Vent timer (seconds) while `blaster_overheated == true`.
    pub blaster_vent_s: f32,
    pub crit_momentum_flash_s: f32,
    pub tech_cooldowns: [f32; 5],
    pub tech_shield_hp: i32,
    pub tech_shield_max_hp: i32,
    pub tech_shield_s: f32,
    /// Always-on equipped Energy/Melee Shield (forearm armband / droid shield) live HP, max HP, remaining uses & label.
    pub equipped_shield_hp: i32,
    pub equipped_shield_max_hp: i32,
    pub equipped_shield_charges: u32,
    #[allow(dead_code)]
    pub equipped_shield_name: String,
    pub tech_stim_s: f32,
    pub active_form: LightsaberForm,
    /// Live 5-slot quick-cast bar (`None` for unlearned/empty slots in Campaign Mode — never shows fake Lv20 powers!).
    pub force_slots: [Option<ForcePower>; 5],
    pub force_cooldowns: [f32; 5],
    pub force_gcd_s: f32,
    pub force_gcd_max_s: f32,
    pub style_header: String,
    pub saber_badge: &'static str,
    pub saber_on: bool,
    pub combo_path: String,
    pub move_name: String,
    pub hit_counter: u32,
    pub next_x_hint: Option<&'static str>,
    pub next_y_hint: Option<&'static str>,
    pub is_invulnerable: bool,
    pub guard_active: bool,
    pub perfect_evade_slowmo_s: f32,
    pub perfect_parry_slowmo_s: f32,
    pub guaranteed_counter_crit: bool,
    pub flank_advantage_s: f32,
    pub hud_clock_s: f32,
    pub rb_force_held: bool,
    pub pad_connected: bool,
    pub keyboard_active: bool,
    pub sparring_mode_label: &'static str,
    pub combat_mode: bool,
    pub retreating: bool,
    pub combat_difficulty: f32,
    pub player_dead: bool,
    pub killed_by: String,
    pub enemy: Option<EnemyHudInfo>,
    pub popups: Vec<DamagePopupHud>,
    pub impact_bursts: Vec<ImpactSparkBurstVfx>,
    pub force_waves: Vec<ForceWaveRingVfx>,
    pub force_bolts: Vec<ForceBoltVfx>,
    pub blaster_bolts: Vec<BlasterBoltVfx>,
    pub fireballs: Vec<MoltenFireballVfx>,
    pub fire_pools: Vec<FirePoolVfx>,
    pub gore_particles: Vec<GoreParticleVfx>,
    pub telegraphs: Vec<EnemyTelegraphVisual>,
    pub scorch_marks: Vec<ScorchMarkVisual>,
    pub jump_slam_targets: Vec<JumpSlamTelegraphVfx>,
    pub banner: Option<(String, f32)>,
    /// Haunting screaming-sentience subtitle bark `(text, remaining_s)` rendered beneath the top boss HP bar.
    pub boss_scream_bark: Option<(String, f32)>,
    /// Interactive letterboxed cinematic surrender cutscene for Prototype Mining Droid in Arena Sandbox.
    pub surrender_cutscene: Option<BossSurrenderCutsceneHud>,
    /// Live Hold-`RB` Radial Force Wheel + 6-button prepared spell dock state (`force_wheel.rs`).
    pub force_wheel: tsl_render::force_wheel::ForceWheelState,
    pub force_wheel_ctx: tsl_render::force_wheel::ForceWheelCastContext,
    pub show_force_wheel_dock: bool,
    /// Universal floating combat damage numbers & callouts (`damage_numbers.rs`, Entry #135).
    pub damage_number_pool: tsl_render::damage_numbers::DamageNumberPool,
    /// Master Options -> HUD/Mods toggle gating BOTH `popups` and `damage_number_pool` draws.
    pub floating_damage_numbers_enabled: bool,
    /// Live Telos Surface swoop finisher / ram telegraph / utility speeder HUD telemetry.
    pub telos_live: tsl_render::window::TelosLiveHudContext,
}

/// Live 3D ground impact reticle rendered on the floor plane during the Prototype Mining Droid's
/// Thruster Jump & Slam attack (`JumpTelegraph` -> `JumpAirborne`).
#[derive(Clone, Copy, Debug)]
pub struct JumpSlamTelegraphVfx {
    pub pos: Vec3,
    pub radius: f32,
    pub progress_01: f32,
}

/// Interactive alignment choice inside the letterboxed Prototype Mining Droid surrender cutscene.
#[derive(Clone, Debug)]
pub struct BossSurrenderChoiceHud {
    pub badge: &'static str,
    pub label: &'static str,
    pub accent_rgba: [f32; 4],
}

/// Authentic KOTOR II letterboxed surrender cutscene overlay (Arena Sandbox; `106per` uses `.dlg`).
#[derive(Clone, Debug)]
pub struct BossSurrenderCutsceneHud {
    pub speaker: String,
    pub dialogue_line: String,
    pub selected_idx: usize,
    pub choices: [BossSurrenderChoiceHud; 3],
    pub outcome_line: Option<String>,
    pub use_pad: bool,
}

/// Virtual `1280x720` bounding rectangle of each surrender choice row (`0..3`) in the bottom cinema bar.
pub fn surrender_choice_rect(idx: usize) -> [f32; 4] {
    let x = 110.0;
    let w = UI_W - 220.0;
    let h = 38.0;
    let y0 = 568.0;
    let step = 44.0;
    [x, y0 + (idx as f32) * step, w, h]
}

/// Hit-tests virtual `(vx, vy)` coordinates against the 3 surrender cutscene choices.
pub fn surrender_choice_hit_test(vx: f32, vy: f32) -> Option<usize> {
    for idx in 0..3 {
        let r = surrender_choice_rect(idx);
        if vx >= r[0] && vx <= r[0] + r[2] && vy >= r[1] && vy <= r[1] + r[3] {
            return Some(idx);
        }
    }
    None
}

/// Live 3D perspective Star Wars blaster bolt projectile rendered every frame for all enemy,
/// companion (Atton/droid), player Gun-Fu, and Perfect-Parry reflected bolts (never depends on
/// pooled `w_laserfire_r` scene instances surviving module transitions!).
#[derive(Clone, Copy, Debug)]
pub struct BlasterBoltVfx {
    /// Leading bolt tip position in world space.
    pub head: Vec3,
    /// Trailing bolt tail position in world space.
    pub tail: Vec3,
    /// Outer plasma sheath RGBA (`[r, g, b, a]`).
    pub color: [f32; 4],
    /// Visual thickness multiplier (`1.0` standard, `1.55` heavy Power Blast / Sniper).
    pub width_scale: f32,
    /// Projectile silhouette (`LaserBolt`, expanding `SonicWave` rings, or Bowcaster `QuarrelBolt`).
    pub shape: tsl_render::window::BoltProjectileShape,
    /// Flight age in seconds (drives sonic wave ring expansion & shimmer phase).
    pub age_s: f32,
}

/// Staggers projected floating combat text popups in virtual `1280x720` screen space so popups
/// spawned on the same or nearby screen region NEVER collide (`-36 px` vertical step checking
/// `< 34 px` vertical and `< 156 px` horizontal proximity, with alternating `+-26 px` horizontal
/// offset and lateral overflow separation when clamped near the top HUD border).
///
/// Each input tuple is `(popup_idx, sx, sy, text_width, age_s)`.
pub fn stagger_popup_screen_positions(items: &[(usize, f32, f32, f32, f32)]) -> Vec<(usize, f32, f32)> {
    const VERTICAL_STEP_PX: f32 = 38.0;
    const VERT_COLLIDE_PX: f32 = 36.0;
    const HORIZ_MIN_PX: f32 = 160.0;
    const HORIZ_ALT_PX: f32 = 26.0;
    // Strictly below both the top Enemy HP/Guard plate (y=12..72) AND status/unblockable banners (y=84..122)!
    const TOP_CLAMP_Y: f32 = 154.0;
    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(items.len());
    let mut out: Vec<(usize, f32, f32)> = Vec::with_capacity(items.len());

    for &(idx, sx, sy, tw, age_s) in items {
        let half_w = tw * 0.5 + 24.0;
        let min_x = half_w.min(UI_W * 0.5);
        let max_x = (UI_W - half_w).max(UI_W * 0.5);
        let mut x = sx.clamp(min_x, max_x);
        let mut y = sy.clamp(TOP_CLAMP_Y, UI_H - 96.0);
        let mut bumps = 0u32;
        while bumps < 10 {
            let mut blocking: Option<(f32, f32, f32)> = None;
            for &(px, py, pw, page) in &placed {
                let near_time = (age_s - page).abs() <= 0.95;
                let horiz_pad = if near_time { 26.0 } else { 18.0 };
                let horiz_thresh = ((tw + pw) * 0.5 + horiz_pad).max(HORIZ_MIN_PX);
                if (x - px).abs() < horiz_thresh && (y - py).abs() < VERT_COLLIDE_PX {
                    let take = blocking.is_none_or(|(_, by, _)| py < by);
                    if take {
                        blocking = Some((px, py, pw));
                    }
                }
            }
            let Some((bx, by, bw)) = blocking else {
                break;
            };
            bumps += 1;
            let next_y = (by - VERTICAL_STEP_PX).min(y - VERTICAL_STEP_PX);
            if next_y < TOP_CLAMP_Y {
                // Near top HUD ceiling: fan cleanly laterally inside the upper sky band (154..234 px)
                // so stacked multi-hit crits NEVER drop downward onto the hero's head or lightsaber blade!
                let shift = ((tw + bw) * 0.5 + 24.0).max(HORIZ_MIN_PX * 0.65);
                let sign = if bumps % 2 == 1 { -1.0 } else { 1.0 };
                let row_step = ((bumps - 1) / 4) as f32;
                let col_step = (((bumps - 1) % 4) / 2 + 1) as f32;
                let candidate_x = bx + sign * shift * col_step;
                let sky_y = (TOP_CLAMP_Y + row_step * VERTICAL_STEP_PX).min(234.0);
                if candidate_x >= min_x && candidate_x <= max_x {
                    x = candidate_x;
                    y = sky_y;
                } else {
                    x = (sx - sign * shift * col_step).clamp(min_x, max_x);
                    y = (TOP_CLAMP_Y + VERTICAL_STEP_PX).min(234.0);
                }
            } else {
                y = next_y;
                x = (sx + if bumps % 2 == 1 { HORIZ_ALT_PX } else { -HORIZ_ALT_PX }).clamp(min_x, max_x);
            }
        }
        let clamped_x = x.clamp(min_x, max_x);
        let clamped_y = y.clamp(TOP_CLAMP_Y, UI_H - 88.0);
        placed.push((clamped_x, clamped_y, tw, age_s));
        out.push((idx, clamped_x, clamped_y));
    }
    out
}

/// High-luminance combat popup color classification so damage numbers pop crisply over dark robes and sabers.
#[allow(dead_code)]
pub fn popup_color_rgb(text: &str, is_crit: bool, is_force: bool) -> [f32; 3] {
    popup_color_rgb_ex(text, is_crit, is_force, false)
}

/// Extended V4 combat popup color classification:
/// - Crits & Step-5 Finishers (`HEART PIERCER CRIT!`): blazing gold `[1.0, 0.90, 0.24]`
/// - Heavy / Punish / Flank hits (`is_heavy`): vivid orange-gold `[1.0, 0.58, 0.18]`
/// - Normal light hits: crisp pure bright white `[0.98, 0.99, 1.0]`
pub fn popup_color_rgb_ex(text: &str, is_crit: bool, is_force: bool, is_heavy: bool) -> [f32; 3] {
    let up = text.to_ascii_uppercase();
    if is_crit || up.contains("CRIT") || up.contains("SHATTER") || up.contains("HEART PIERCER") {
        [1.0, 0.90, 0.24] // Blazing gold
    } else if up.contains("PARRY")
        || up.contains("GUARD BREAK")
        || up.contains("POISE")
        || up.contains("GUARD UP")
        || up.contains("REFLECT")
    {
        [1.0, 0.82, 0.22] // Bright amber-gold
    } else if up.contains("WAVE") || up.contains("PUSH") || up.contains("WHIRLWIND") {
        [0.45, 0.96, 1.0] // Bright ice-cyan
    } else if up.contains("STORM") || up.contains("LIGHTNING") || up.contains("SHOCK") {
        [0.88, 0.78, 1.0] // Bright electric violet-white
    } else if up.contains("HP") {
        [0.45, 1.0, 0.78] // Bright mint-emerald heal
    } else if is_force {
        [0.88, 0.78, 1.0] // Bright electric violet-white
    } else if up.contains("BLOCKED") || up.contains("GUARD") || up.contains("DEFLECT") || up.contains("EVADED") {
        [0.85, 0.92, 0.98] // Crisp silver-white
    } else if up.contains("KNOCKED DOWN") || up.contains("BURN") || up.contains("FURNACE") {
        [1.0, 0.34, 0.14] // Fiery crimson-orange furnace impact / burn
    } else if is_heavy || up.contains("PUNISH") || up.contains("FLANK") {
        [1.0, 0.58, 0.18] // Vivid orange-gold heavy damage
    } else {
        [0.98, 0.99, 1.0] // Crisp bright white
    }
}

/// Keeps floating combat text at full `1.0` opacity for the first 75% of lifetime,
/// fading smoothly ONLY during the final `0.25 s` so dark outlines never muddy mid-life text.
pub fn popup_alpha(age_s: f32, lifetime_s: f32) -> f32 {
    let life = lifetime_s.max(0.1);
    let fade_s = 0.25f32.min(life * 0.25);
    let rem = (life - age_s).max(0.0);
    if rem >= fade_s {
        1.0
    } else {
        (rem / fade_s.max(1e-4)).clamp(0.0, 1.0)
    }
}

/// Projects a 3D world point onto virtual `1280x720` screen coordinates (`None` if behind camera).
pub fn project_world_to_virtual(world: Vec3, camera: &Camera, aspect: f32) -> Option<(f32, f32)> {
    let vp = camera.projection(aspect.max(0.25)) * camera.view();
    let clip: Vec4 = vp * world.extend(1.0);
    if clip.w <= 0.05 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if ndc.z < 0.0 || ndc.z > 1.0 {
        return None;
    }
    let x = (ndc.x * 0.5 + 0.5) * UI_W;
    let y = (0.5 - ndc.y * 0.5) * UI_H;
    if (-120.0..=UI_W + 120.0).contains(&x) && (-80.0..=UI_H + 80.0).contains(&y) {
        Some((x, y))
    } else {
        None
    }
}

// ============================================================================
// 3. GTA VI–Style Controller Diagram Callouts (Zero-Crossing, Updated for V2)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardSide {
    Left,
    Right,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveProbe {
    Bind(PadBind),
    LeftStick,
    RightStick,
    DPadAny,
}

impl LiveProbe {
    pub fn is_active(self, frame: &PadFrame) -> bool {
        match self {
            Self::Bind(b) => b.is_down(frame),
            Self::LeftStick => frame.left.0.abs() > 0.25 || frame.left.1.abs() > 0.25 || frame.pressed(pad_btn::LEFT_STICK),
            Self::RightStick => frame.right.0.abs() > 0.25 || frame.right.1.abs() > 0.25 || frame.pressed(pad_btn::RIGHT_STICK),
            Self::DPadAny => frame.hat.is_some(),
        }
    }
}

/// One visual callout on Tab 1 (Razer Wolverine V3 Pro Controller Layout).
#[derive(Clone, Debug)]
pub struct CalloutSpec {
    pub badge: &'static str,
    pub action: Option<PadAction>,
    pub fixed_label: &'static str,
    pub sub_label: &'static str,
    pub anchor_uv: (f32, f32),
    pub card_rect: [f32; 4],
    pub elbows: &'static [(f32, f32)],
    pub attach: CardSide,
    pub live_probe: LiveProbe,
}

/// All 14 zero-crossing GTA VI–style controller callouts mapped to exact Razer Wolverine V3 Pro coordinates.
pub const CALLOUTS: &[CalloutSpec] = &[
    // Top bar (clear above controller top edge y=234)
    CalloutSpec {
        badge: "VIEW",
        action: None,
        fixed_label: "PAUSE (SPACE)",
        sub_label: "TOGGLES GAME PAUSE",
        anchor_uv: (0.453, 0.396),
        card_rect: [332.0, 114.0, 236.0, 44.0],
        elbows: &[(604.0, 136.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::Back),
    },
    CalloutSpec {
        badge: "MENU",
        action: None,
        fixed_label: "KOTOR II MENU (ESC)",
        sub_label: "OPTIONS -> REDEMPTION FOR THIS MENU",
        anchor_uv: (0.546, 0.396),
        card_rect: [712.0, 114.0, 240.0, 44.0],
        elbows: &[(675.0, 136.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::Start),
    },
    // Left margin cards (x = 60..356; controller body starts at x = 425)
    CalloutSpec {
        badge: "LB",
        action: Some(PadAction::FormPrev),
        fixed_label: "TARGET / STYLE WHEEL",
        sub_label: "TAP: PREV TARGET | HOLD: STYLE WHEEL",
        anchor_uv: (0.365, 0.220),
        card_rect: [60.0, 166.0, 296.0, 56.0],
        elbows: &[(493.0, 194.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::LB),
    },
    CalloutSpec {
        badge: "LT",
        action: Some(PadAction::GuardFocus),
        fixed_label: "GUARD / BAR / GRENADE",
        sub_label: "LT+A: USE BAR | LT+B: GRENADE | LT+Y: FIN",
        anchor_uv: (0.320, 0.215),
        card_rect: [60.0, 236.0, 296.0, 56.0],
        elbows: &[(473.0, 264.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::LT),
    },
    CalloutSpec {
        badge: "LS",
        action: Some(PadAction::SweepFinisher),
        fixed_label: "MOVE & AIM EVADE",
        sub_label: "L-STICK: MOVE / AIM WHEEL / L3: SWEEP",
        anchor_uv: (0.343, 0.398),
        card_rect: [60.0, 310.0, 296.0, 58.0],
        elbows: &[(488.0, 339.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::LeftStick,
    },
    CalloutSpec {
        badge: "D-UP",
        action: Some(PadAction::HitstopPulse),
        fixed_label: "SPARRING DUEL MODE",
        sub_label: "TOGGLE TRAINING / ACTIVE DUEL",
        anchor_uv: (0.415, 0.518),
        card_rect: [60.0, 386.0, 296.0, 56.0],
        elbows: &[(523.0, 414.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::DPadUp),
    },
    CalloutSpec {
        badge: "D-DOWN",
        action: Some(PadAction::ToggleUnarmed),
        fixed_label: "UNARMED / FORCE FORMS",
        sub_label: "D-LEFT / D-RIGHT: FORCE FORM",
        anchor_uv: (0.415, 0.590),
        card_rect: [60.0, 462.0, 296.0, 58.0],
        elbows: &[(505.0, 491.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::DPadAny,
    },
    // Right margin cards (x = 924..1220; controller body ends at x = 855)
    CalloutSpec {
        badge: "RB",
        action: Some(PadAction::FormNext),
        fixed_label: "TARGET / FORCE CAST",
        sub_label: "TAP: NEXT TARGET | HOLD + X/Y/A/B/LT",
        anchor_uv: (0.635, 0.220),
        card_rect: [924.0, 166.0, 296.0, 52.0],
        elbows: &[(764.0, 192.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::RB),
    },
    CalloutSpec {
        badge: "RT",
        action: Some(PadAction::IgniteSheathe),
        fixed_label: "SABER / UNARMED TOGGLE",
        sub_label: "PRESERVES ACTIVE FORM I-VII",
        anchor_uv: (0.680, 0.215),
        card_rect: [924.0, 226.0, 296.0, 52.0],
        elbows: &[(796.0, 252.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::RT),
    },
    CalloutSpec {
        badge: "Y",
        action: Some(PadAction::HeavyAttack),
        fixed_label: "HEAVY / BRANCH FINISHER",
        sub_label: "X-Y / X-X-Y / X-X-X-Y | RB+Y LIGHTNING",
        anchor_uv: (0.654, 0.330),
        card_rect: [924.0, 286.0, 296.0, 52.0],
        elbows: &[(830.0, 293.0), (852.0, 312.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::Y),
    },
    CalloutSpec {
        badge: "B",
        action: Some(PadAction::Evade),
        fixed_label: "DIRECTIONAL EVADE",
        sub_label: "DEX-SCALED L/R/BACK | RB+B VALOR",
        anchor_uv: (0.693, 0.396),
        card_rect: [924.0, 346.0, 296.0, 52.0],
        elbows: &[(828.0, 372.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::B),
    },
    CalloutSpec {
        badge: "A",
        action: Some(PadAction::Interact),
        fixed_label: "INTERACT / RB+A SPEED",
        sub_label: "DOOR / MENU | RB+A MASTER SPEED",
        anchor_uv: (0.654, 0.464),
        card_rect: [924.0, 406.0, 296.0, 52.0],
        elbows: &[(812.0, 432.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::A),
    },
    CalloutSpec {
        badge: "X",
        action: Some(PadAction::LightAttack),
        fixed_label: "LIGHT ATTACK / COMBO",
        sub_label: "40MS TREE | RB+X FORCE PUSH",
        anchor_uv: (0.616, 0.396),
        card_rect: [924.0, 466.0, 296.0, 54.0],
        elbows: &[(736.0, 360.0), (736.0, 472.0), (758.0, 493.0)],
        attach: CardSide::Right,
        live_probe: LiveProbe::Bind(PadBind::X),
    },
    // Bottom center card (clear below controller bottom edge y=517)
    CalloutSpec {
        badge: "RS / R3",
        action: None,
        fixed_label: "CAMERA / R3: LOCK TARGET",
        sub_label: "AIM WHEEL & CYCLE LOCK-ON",
        anchor_uv: (0.584, 0.555),
        card_rect: [516.0, 558.0, 248.0, 48.0],
        elbows: &[(704.0, 540.0), (640.0, 540.0)],
        attach: CardSide::Bottom,
        live_probe: LiveProbe::RightStick,
    },
];

// ============================================================================
// 4. Pure wgpu 2D Renderer (Combat HUD + Bullet-Time Wheel + 4-Tab Overlay)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct UiVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

const UI_SHADER: &str = r"
struct Screen { size: vec4<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var samp: sampler;
@group(1) @binding(0) var tex: texture_2d<f32>;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> };
@vertex fn vs(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>(pos.x / screen.size.x * 2.0 - 1.0, 1.0 - pos.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    return vec4<f32>(pow(max(c.rgb, vec3<f32>(0.0)), vec3<f32>(screen.size.z)), c.a);
}
";

/// Decoded KOTOR II font texture + proportional glyph UV boxes.
#[derive(Clone)]
pub struct FontAtlasData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub ul: Vec<[f32; 2]>,
    pub lr: Vec<[f32; 2]>,
    pub font_height: f32,
}

fn extract_glyph_cells(txi: &Txi) -> Option<(Vec<[f32; 2]>, Vec<[f32; 2]>, f32)> {
    let list = |key: &str| -> Option<Vec<[f32; 2]>> {
        let rows = &txi.lists.iter().find(|(k, _)| k == key)?.1;
        Some(rows.iter().map(|r| [r.first().copied().unwrap_or(0.0), r.get(1).copied().unwrap_or(0.0)]).collect())
    };
    let ul = list("upperleftcoords")?;
    let lr = list("lowerrightcoords")?;
    if ul.len() < 128 || lr.len() < 128 {
        return None;
    }
    let fh = txi
        .fields
        .iter()
        .rev()
        .find(|(k, _)| k == "fontheight")
        .and_then(|(_, v)| v.split_whitespace().next()?.parse::<f32>().ok())
        .unwrap_or(0.16)
        * 100.0;
    Some((ul, lr, fh.max(8.0)))
}

pub fn load_kotor_font(res: &mut Resources) -> Option<FontAtlasData> {
    for name in ["fnt_d16x16b", "dialogfont16x16b", "fnt_d16x16", "dialogfont16x16"] {
        let Some(loaded) = res.texture(name) else { continue };
        let cells = extract_glyph_cells(&loaded.txi).or_else(|| {
            let tpc = ResType::from_extension("tpc")?;
            let data = res.resman.read(name, tpc).ok().flatten()?;
            let text = tsl_formats::texture::Texture::parse("tpc", &data).ok()?.txi?;
            extract_glyph_cells(&Txi::parse(&text))
        });
        let Some((ul, lr, font_height)) = cells else { continue };
        let Ok(rgba) = loaded.texture.rgba(0, 0) else { continue };
        return Some(FontAtlasData {
            width: loaded.texture.width,
            height: loaded.texture.height,
            rgba,
            ul,
            lr,
            font_height,
        });
    }
    None
}

/// Packed `1024 x 1024` RGBA8 texture atlas (`16 x 16 = 256` cells of `64 x 64` px, top-down)
/// containing authentic 2004 KOTOR II HUD icon textures (`ip_*`, `ifrm_*`, `ii_*`, `if_*`, `isa_*`)
/// plus data-driven `spells.2da` and `feat.2da` icon lookup tables.
#[derive(Clone, Debug)]
pub struct KotorIconAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Lowercase KOTOR II icon resref -> `[u0, v0, u1, v1]` in atlas UV space.
    pub uv_rects: HashMap<String, [f32; 4]>,
    /// `spells.2da` row ID -> lowercase `iconresref` (so Force powers & forms resolve 100% data-driven!).
    pub spell_icons: HashMap<u16, String>,
    /// `feat.2da` row ID -> lowercase `icon` (so Unarmed / Blaster / Melee / Droid abilities resolve 100% data-driven!).
    pub feat_icons: HashMap<u16, String>,
}

/// Loads authentic 2004 KOTOR II HUD icons directly via `Resources::texture(...)` and packs them
/// right-side-up (flipping KOTOR's bottom-up TPC/TGA scanlines into a top-down `1024 x 1024` RGBA8
/// atlas with half-texel inset UVs and alpha-weighted bilinear resampling for `32 x 32` sprites).
pub fn load_kotor_icon_atlas(res: &mut Resources) -> Option<KotorIconAtlas> {
    const ATLAS_DIM: u32 = 1024;
    const CELL_DIM: u32 = 64;
    const GRID_COLS: u32 = ATLAS_DIM / CELL_DIM; // 16
    const MAX_CELLS: usize = (GRID_COLS * GRID_COLS) as usize; // 256

    let mut spell_icons: HashMap<u16, String> = HashMap::new();
    let mut feat_icons: HashMap<u16, String> = HashMap::new();
    let mut candidates: Vec<String> = Vec::with_capacity(MAX_CELLS);
    let mut queued: HashSet<String> = HashSet::with_capacity(MAX_CELLS * 2);

    let mut enqueue = |raw: &str| {
        let key = raw.trim().to_ascii_lowercase();
        if key.is_empty() || key == "****" || key == "null" {
            return;
        }
        if queued.insert(key.clone()) {
            candidates.push(key);
        }
    };

    // Priority 1: Explicit core consumables, droid repair kits, mines, forms, implants, and key feats
    // so BOTH Dantooine Arena AND Campaign Mode have 100% authentic KOTOR II icon coverage immediately!
    for i in 1..=7 {
        enqueue(&format!("ifrm_saber{i:02}"));
    }
    for i in 1..=4 {
        enqueue(&format!("ifrm_force{i:02}"));
    }
    for i in 1..=6 {
        enqueue(&format!("ii_medeqpmnt_{i:03}"));
    }
    for i in 1..=6 {
        enqueue(&format!("ii_adrnaline_{i:03}"));
    }
    for i in 1..=4 {
        enqueue(&format!("ii_drdrepeqp_{i:03}"));
    }
    for i in 1..=5 {
        enqueue(&format!("ii_trapkit_{i:03}"));
    }
    for gren_icon in [
        "iw_fraggren_001",
        "iw_stungren_001",
        "iw_thermdet_001",
        "iw_poisngren_001",
        "iw_flashgren_001",
        "iw_sonicgren_001",
        "iw_adhsvgren_001",
        "iw_cryobgren_001",
        "iw_firegren_001",
        "iw_iongren_001",
        "ii_frarmbnds_001",
        "iw_rocket_001",
    ] {
        enqueue(gren_icon);
    }
    for tier in 1..=3 {
        for i in 1..=4 {
            enqueue(&format!("ii_implant{tier}_{i:03}"));
        }
    }
    for feat_icon in [
        "if_unarmspec01",
        "if_pattack01",
        "if_pattack02",
        "if_pattack03",
        "if_flurry01",
        "if_flurry02",
        "if_flurry03",
        "if_crtstrk01",
        "if_crtstrk02",
        "if_crtstrk03",
        "if_rshot01",
        "if_rshot02",
        "if_rshot03",
        "if_sshot01",
        "if_sshot02",
        "if_sshot03",
        "if_pshot01",
        "if_pshot02",
        "if_pshot03",
        "if_duel01",
        "if_2weap01",
    ] {
        enqueue(feat_icon);
    }

    // Priority 2: Key `feat.2da` combat / unarmed / blaster / melee / droid / Mandalore implant icons.
    const KEY_FEAT_IDS: &[u16] = &[
        0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xdb, // Unarmed Specialist I-VIII
        0x03, 0x08, 0x09, 0x0b, // Two-Weapon, Crit Strike, Imp Two-Weapon, Flurry
        0x11, 0x12, 0x13, 0x14, // Improved Power Attack / Power Blast / Crit / Sniper
        0x1a, 0x1c, 0x1d, 0x1e, 0x1f, // Master Rapid Shot, Power Attack / Blast, Rapid / Sniper
        0x35, 0x4d, 0x4e, 0x4f, 0x50, // Master Flurry, Master Sniper, Droid Upgrade 1-3
        0x51, 0x52, 0x53, 0x54, 0x55, // Master Crit / Power Blast / Power Attack, Toughness, Two-Weapon Mastery
        0x5b, 0x5c, 0x6e, 0x6f, 0x70, // Imp Flurry / Rapid Shot, Droid Logic Upgrades
        0x71, 0x72, 0x73, 0xb6, 0xcb, 0xdc, // Dueling 1-3, Droid Interface, Mandalore Implant Switching, Shield Breaker
    ];
    if let Some(feat_table) = res.table("feat")
        && let Some(icon_col) = feat_table.column("icon")
    {
        for row in 0..feat_table.rows() {
            let Ok(feat_id) = u16::try_from(row) else { continue };
            let raw = feat_table.cell(row, icon_col).trim();
            if raw.is_empty() || raw == "****" {
                continue;
            }
            let lower = raw.to_ascii_lowercase();
            feat_icons.insert(feat_id, lower.clone());
            if KEY_FEAT_IDS.contains(&feat_id) {
                enqueue(&lower);
            }
        }
    }

    // Priority 3: All valid `iconresref` values from `spells.2da` (`ip_*` Force powers first, then
    // `ifrm_*`, `isa_*`, `if_*`, `ia_*`, `ii_*` so Force powers always get priority in the 256-slot grid).
    if let Some(spells_table) = res.table("spells")
        && let Some(icon_col) = spells_table.column("iconresref")
    {
        let mut secondary_spell_icons: Vec<String> = Vec::new();
        for row in 0..spells_table.rows() {
            let Ok(spell_id) = u16::try_from(row) else { continue };
            let raw = spells_table.cell(row, icon_col).trim();
            if raw.is_empty() || raw == "****" {
                continue;
            }
            let lower = raw.to_ascii_lowercase();
            spell_icons.insert(spell_id, lower.clone());
            if lower.starts_with("ip_") {
                enqueue(&lower);
            } else if lower.starts_with("ifrm_")
                || lower.starts_with("isa_")
                || lower.starts_with("if_")
                || lower.starts_with("ia_")
                || lower.starts_with("ii_")
            {
                secondary_spell_icons.push(lower);
            }
        }
        for icon in secondary_spell_icons {
            enqueue(&icon);
        }
    }

    // Priority 4: Extra authentic implant & droid utility/shield icons while slots remain.
    for i in 5..=9 {
        enqueue(&format!("ii_implant3_{i:03}"));
    }
    for i in 1..=13 {
        enqueue(&format!("ii_drdutldev_{i:03}"));
    }
    for i in [1, 4, 5, 6, 7] {
        enqueue(&format!("ii_drdshld_{i:03}"));
    }

    let mut rgba = vec![0u8; (ATLAS_DIM * ATLAS_DIM * 4) as usize];
    let mut uv_rects: HashMap<String, [f32; 4]> = HashMap::new();
    let mut slot_idx: usize = 0;

    for name in candidates {
        if slot_idx >= MAX_CELLS {
            break;
        }
        let Some(loaded) = res.texture(&name) else {
            continue;
        };
        let src_w = loaded.texture.width;
        let src_h = loaded.texture.height;
        if src_w == 0 || src_h == 0 {
            continue;
        }
        let Ok(src_rgba) = loaded.texture.rgba(0, 0) else {
            continue;
        };
        if src_rgba.len() < (src_w as usize) * (src_h as usize) * 4 {
            continue;
        }

        let col = (slot_idx as u32) % GRID_COLS;
        let row = (slot_idx as u32) / GRID_COLS;
        let dst_x0 = col * CELL_DIM;
        let dst_y0 = row * CELL_DIM;

        // KOTOR II TPC/TGA textures decode bottom-up (`row 0` = visual bottom, matching OpenGL V-up in
        // `load_kotor_font` / `gui.rs`). Flip vertically into our top-down RGBA8 atlas so icons render
        // 100% right-side-up with standard top-down UVs `[u0, v0, u1, v1]` (`v0 < v1`).
        if src_w == CELL_DIM && src_h == CELL_DIM {
            let row_bytes = (CELL_DIM as usize) * 4;
            for dy in 0..CELL_DIM {
                let src_y = src_h - 1 - dy;
                let src_off = (src_y as usize) * row_bytes;
                let dst_off = (((dst_y0 + dy) * ATLAS_DIM + dst_x0) as usize) * 4;
                rgba[dst_off..dst_off + row_bytes].copy_from_slice(&src_rgba[src_off..src_off + row_bytes]);
            }
        } else {
            // Premultiplied-alpha bilinear resample (eliminates dark edge fringes when upscaling 32x32 -> 64x64).
            for dy in 0..CELL_DIM {
                let fy_topdown = ((dy as f32 + 0.5) * (src_h as f32) / (CELL_DIM as f32) - 0.5)
                    .clamp(0.0, (src_h - 1) as f32);
                let fy = ((src_h - 1) as f32 - fy_topdown).clamp(0.0, (src_h - 1) as f32);
                let y0 = fy.floor() as u32;
                let y1 = (y0 + 1).min(src_h - 1);
                let ty = fy - y0 as f32;

                for dx in 0..CELL_DIM {
                    let fx = ((dx as f32 + 0.5) * (src_w as f32) / (CELL_DIM as f32) - 0.5)
                        .clamp(0.0, (src_w - 1) as f32);
                    let x0 = fx.floor() as u32;
                    let x1 = (x0 + 1).min(src_w - 1);
                    let tx = fx - x0 as f32;

                    let sample = |x: u32, y: u32| -> [f32; 4] {
                        let i = ((y * src_w + x) as usize) * 4;
                        [
                            src_rgba[i] as f32,
                            src_rgba[i + 1] as f32,
                            src_rgba[i + 2] as f32,
                            src_rgba[i + 3] as f32 / 255.0,
                        ]
                    };
                    let c00 = sample(x0, y0);
                    let c10 = sample(x1, y0);
                    let c01 = sample(x0, y1);
                    let c11 = sample(x1, y1);

                    let w00 = (1.0 - tx) * (1.0 - ty);
                    let w10 = tx * (1.0 - ty);
                    let w01 = (1.0 - tx) * ty;
                    let w11 = tx * ty;

                    let a = w00 * c00[3] + w10 * c10[3] + w01 * c01[3] + w11 * c11[3];
                    let (r, g, b) = if a > 1e-4 {
                        let pm = |ch: usize| {
                            (w00 * c00[ch] * c00[3]
                                + w10 * c10[ch] * c10[3]
                                + w01 * c01[ch] * c01[3]
                                + w11 * c11[ch] * c11[3])
                                / a
                        };
                        (pm(0), pm(1), pm(2))
                    } else {
                        (0.0, 0.0, 0.0)
                    };

                    let dst_off = (((dst_y0 + dy) * ATLAS_DIM + (dst_x0 + dx)) as usize) * 4;
                    rgba[dst_off] = r.round().clamp(0.0, 255.0) as u8;
                    rgba[dst_off + 1] = g.round().clamp(0.0, 255.0) as u8;
                    rgba[dst_off + 2] = b.round().clamp(0.0, 255.0) as u8;
                    rgba[dst_off + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        // Inset UVs by 0.5 px on every edge so bilinear filtering never bleeds from adjacent atlas cells.
        let dim = ATLAS_DIM as f32;
        let u0 = (dst_x0 as f32 + 0.5) / dim;
        let v0 = (dst_y0 as f32 + 0.5) / dim;
        let u1 = ((dst_x0 + CELL_DIM) as f32 - 0.5) / dim;
        let v1 = ((dst_y0 + CELL_DIM) as f32 - 0.5) / dim;
        uv_rects.insert(name, [u0, v0, u1, v1]);
        slot_idx += 1;
    }

    if uv_rects.is_empty() {
        return None;
    }

    Some(KotorIconAtlas {
        width: ATLAS_DIM,
        height: ATLAS_DIM,
        rgba,
        uv_rects,
        spell_icons,
        feat_icons,
    })
}

fn load_png_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in bytes.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in bytes.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in bytes {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return None,
    };
    Some((info.width, info.height, rgba))
}

/// Entry #88 #11: Alignment notification cleanup (3 -> 2). Keep ONLY the vanilla top-left
/// notification + pop-up when alignment points are gained; suppress the redundant top-right
/// alignment banner/toast icon completely while still draining the bridge queue each frame.
pub const TOP_RIGHT_ALIGNMENT_TOASTS_ENABLED: bool = false;

/// Shared pure-`wgpu` renderer for the Combat HUD, Radial Style Wheel, and 4-Tab Overlay.
pub struct RedeemedUiRenderer {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::BindGroup,
    screen: wgpu::Buffer,
    vbuf: Option<(wgpu::Buffer, u64)>,
    white: wgpu::BindGroup,
    controller_tex: Option<wgpu::BindGroup>,
    font_tex: Option<(wgpu::BindGroup, FontAtlasData)>,
    icon_tex: Option<(wgpu::BindGroup, KotorIconAtlas)>,
    /// Unique sculpted Blue / Red / Purple alignment gain icons (`pack/ui/pr_align_{light,dark,purple}.png`).
    alignment_icons: [Option<wgpu::BindGroup>; 3],
    /// Live stacked alignment gain HUD toast queue (stepped automatically from `hud.hud_clock_s`).
    alignment_toasts: AlignmentToastQueue,
    last_hud_clock_s: Option<f32>,
    /// Reusable per-frame UI vertex scratch buffers (eliminates ~400 KB/frame heap alloc churn).
    scratch_under: Vec<UiVertex>,
    scratch_ctrl: Vec<UiVertex>,
    scratch_icons: Vec<UiVertex>,
    scratch_over: Vec<UiVertex>,
    scratch_align_icons: [Vec<UiVertex>; 3],
    scratch_text: Vec<UiVertex>,
    scratch_all: Vec<UiVertex>,
}

impl RedeemedUiRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        controller_png: Option<&Path>,
        font_data: Option<&FontAtlasData>,
        icon_atlas: Option<&KotorIconAtlas>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("redeemed ui v2"),
            source: wgpu::ShaderSource::Wgsl(UI_SHADER.into()),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redeemed ui globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redeemed ui tex"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redeemed ui layout"),
            bind_group_layouts: &[&globals_layout, &tex_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("redeemed ui pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<UiVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("redeemed ui screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("redeemed ui globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let white = upload_rgba(device, queue, &tex_layout, 1, 1, &[255, 255, 255, 255]);
        let controller_tex = controller_png
            .and_then(load_png_rgba)
            .map(|(w, h, rgba)| upload_rgba(device, queue, &tex_layout, w, h, &rgba));
        let font_tex = font_data.map(|fd| {
            let bg = upload_rgba(device, queue, &tex_layout, fd.width, fd.height, &fd.rgba);
            (bg, fd.clone())
        });
        let icon_tex = icon_atlas.map(|ia| {
            let bg = upload_rgba(device, queue, &tex_layout, ia.width, ia.height, &ia.rgba);
            (bg, ia.clone())
        });
        let ui_dir_hint = controller_png.and_then(|p| p.parent());
        let alignment_icons = AlignmentGainKind::ALL.map(|kind| {
            feedback::resolve_alignment_icon_path(kind, ui_dir_hint, false)
                .as_deref()
                .and_then(load_png_rgba)
                .map(|(w, h, rgba)| upload_rgba(device, queue, &tex_layout, w, h, &rgba))
        });
        Self {
            pipeline,
            globals,
            screen,
            vbuf: None,
            white,
            controller_tex,
            font_tex,
            icon_tex,
            alignment_icons,
            alignment_toasts: AlignmentToastQueue::default(),
            last_hud_clock_s: None,
            scratch_under: Vec::with_capacity(2048),
            scratch_ctrl: Vec::with_capacity(16),
            scratch_icons: Vec::with_capacity(128),
            scratch_over: Vec::with_capacity(4096),
            scratch_align_icons: [Vec::with_capacity(18), Vec::with_capacity(18), Vec::with_capacity(18)],
            scratch_text: Vec::with_capacity(6144),
            scratch_all: Vec::with_capacity(12288),
        }
    }

    /// Mirrors a batch of pending alignment toasts into the HUD overlay.
    pub fn sync_alignment_toasts(&mut self, toasts: impl IntoIterator<Item = AlignmentGainToast>) {
        for toast in toasts {
            self.alignment_toasts.push_toast(toast);
        }
    }

    /// Draws the active UI layer(s) over the rendered 3D frame:
    /// - When `menu.open` is true -> draws the 4-Tab GTA VI–Style Overlay.
    /// - Otherwise -> draws the Live Combat HUD (when `hud.visible`), and if `wheel.open`,
    ///   composites the Bullet-Time 8-Slice Radial Style Wheel centered on screen!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_playtest(
        &mut self,
        hud: &HudSnapshot,
        wheel: &RadialWheelState,
        menu: &ControlsMenuState,
        camera: &Camera,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        size: (u32, u32),
        gamma: f32,
    ) {
        if menu.open {
            self.draw_menu(
                menu,
                &hud.stats,
                &hud.build_context,
                hud.active_form,
                device,
                queue,
                target,
                size,
                false,
                gamma,
            );
            return;
        }
        let dt = match self.last_hud_clock_s {
            Some(prev) => (hud.hud_clock_s - prev).clamp(0.0, 0.25),
            None => 0.0,
        };
        self.last_hud_clock_s = Some(hud.hud_clock_s);
        let bridged = crate::feedback_play::take_hud_alignment_toasts();
        if TOP_RIGHT_ALIGNMENT_TOASTS_ENABLED && !bridged.is_empty() {
            self.sync_alignment_toasts(bridged);
        }
        if TOP_RIGHT_ALIGNMENT_TOASTS_ENABLED {
            self.alignment_toasts.step(dt);
        }

        let has_world_vfx = !hud.fireballs.is_empty()
            || !hud.fire_pools.is_empty()
            || !hud.force_waves.is_empty()
            || !hud.force_bolts.is_empty()
            || !hud.blaster_bolts.is_empty()
            || !hud.impact_bursts.is_empty()
            || !hud.scorch_marks.is_empty()
            || !hud.gore_particles.is_empty()
            || !hud.jump_slam_targets.is_empty();
        let has_surrender = hud.surrender_cutscene.is_some();
        let has_custom_bark = hud.boss_scream_bark.is_some() && !hud.use_vanilla_bark_overlay;
        let show_action_bar = hud.action_bar.visible && !hud.action_bar.slots.is_empty() && !has_surrender;
        let show_force_wheel_overlay = hud.force_wheel.is_visible() && !has_surrender;
        let show_force_dock =
            hud.show_force_wheel_dock && show_action_bar && !wheel.open && !show_force_wheel_overlay;
        let has_telos_live = (hud.telos_live.swoop_finisher_prompt.is_some()
            || hud
                .telos_live
                .swoop_ram_telegraph
                .is_some_and(|t| t.parry_window_open)
            || hud.telos_live.speeder_mounted)
            && !has_surrender;
        let has_alignment_toasts =
            TOP_RIGHT_ALIGNMENT_TOASTS_ENABLED && !self.alignment_toasts.is_empty();
        let has_damage_numbers = hud.floating_damage_numbers_enabled
            && hud.damage_number_pool.is_enabled()
            && !hud.damage_number_pool.is_empty()
            && !has_surrender;
        if !hud.visible
            && !show_action_bar
            && !show_force_dock
            && !show_force_wheel_overlay
            && !has_telos_live
            && !wheel.open
            && !hud.player_dead
            && !has_custom_bark
            && !has_world_vfx
            && !has_surrender
            && !has_alignment_toasts
            && !has_damage_numbers
        {
            return;
        }
        let mut solid_under = std::mem::take(&mut self.scratch_under);
        let mut icon_quads = std::mem::take(&mut self.scratch_icons);
        let mut solid_over = std::mem::take(&mut self.scratch_over);
        let mut align_quads = std::mem::take(&mut self.scratch_align_icons);
        let mut text_quads = std::mem::take(&mut self.scratch_text);
        solid_under.clear();
        icon_quads.clear();
        solid_over.clear();
        for q in &mut align_quads {
            q.clear();
        }
        text_quads.clear();
        let font = self.font_tex.as_ref().map(|(_, fd)| fd);
        let icon_atlas = self.icon_tex.as_ref().map(|(_, ia)| ia);
        let align_loaded = [
            self.alignment_icons[0].is_some(),
            self.alignment_icons[1].is_some(),
            self.alignment_icons[2].is_some(),
        ];
        let undivided_tier = crate::feedback_play::hud_undivided_tier();
        let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;

        if has_surrender {
            if has_world_vfx {
                draw_world_vfx_layer(hud, camera, aspect, font, &mut solid_under, &mut solid_over, &mut text_quads);
            }
            if let Some(sc) = hud.surrender_cutscene.as_ref() {
                draw_boss_surrender_cutscene_overlay(
                    sc,
                    hud.hud_clock_s,
                    font,
                    align_loaded,
                    &mut solid_over,
                    &mut align_quads,
                    &mut text_quads,
                );
            }
        } else if hud.visible {
            build_combat_hud(
                hud,
                !wheel.open && !show_force_wheel_overlay,
                camera,
                aspect,
                font,
                icon_atlas,
                align_loaded,
                undivided_tier,
                &mut solid_under,
                &mut icon_quads,
                &mut solid_over,
                &mut align_quads,
                &mut text_quads,
            );
        } else {
            if has_world_vfx {
                draw_world_vfx_layer(hud, camera, aspect, font, &mut solid_under, &mut solid_over, &mut text_quads);
            }
            if show_action_bar && !wheel.open && !show_force_wheel_overlay {
                draw_action_bar(
                    hud,
                    font,
                    icon_atlas,
                    &mut solid_under,
                    &mut icon_quads,
                    &mut solid_over,
                    &mut text_quads,
                );
            }
            if has_custom_bark && !wheel.open && !show_force_wheel_overlay {
                draw_boss_scream_bark(hud, 14.0, font, &mut solid_over, &mut text_quads);
            }
            if hud.player_dead {
                draw_player_defeat_overlay(hud, font, &mut solid_over, &mut text_quads);
            }
        }
        if has_damage_numbers && !wheel.open && !show_force_wheel_overlay {
            let vp = (camera.projection(aspect.max(0.25)) * camera.view()).to_cols_array_2d();
            let projected = hud.damage_number_pool.project_all(&vp, (UI_W, UI_H));
            if !projected.is_empty() {
                let dn_font = font.map(|fd| tsl_render::damage_numbers::DamageFontRef {
                    width: fd.width,
                    height: fd.height,
                    ul: &fd.ul,
                    lr: &fd.lr,
                    font_height: fd.font_height,
                });
                let mut dn_bufs = tsl_render::damage_numbers::DamageQuadBuffers::default();
                tsl_render::damage_numbers::build_damage_number_quads(&projected, dn_font, &mut dn_bufs);
                solid_over.extend_from_slice(bytemuck::cast_slice(&dn_bufs.fallback_solid));
                text_quads.extend_from_slice(bytemuck::cast_slice(&dn_bufs.text));
            }
        }
        if has_telos_live && !wheel.open && !show_force_wheel_overlay {
            draw_telos_live_overlays(
                hud,
                camera,
                aspect,
                font,
                &mut solid_under,
                &mut solid_over,
                &mut text_quads,
            );
        }
        if show_force_dock || show_force_wheel_overlay {
            let fw_font = font.map(|fd| tsl_render::force_wheel::WheelFontRef {
                width: fd.width,
                height: fd.height,
                ul: &fd.ul,
                lr: &fd.lr,
                font_height: fd.font_height,
            });
            let fw_atlas = icon_atlas.map(|ia| tsl_render::force_wheel::WheelIconAtlasRef {
                uv_rects: &ia.uv_rects,
                spell_icons: &ia.spell_icons,
            });
            let mut fw_bufs = tsl_render::force_wheel::WheelDrawBuffers::default();
            if show_force_dock {
                tsl_render::force_wheel::draw_compact_prepared_dock(
                    &hud.force_wheel,
                    &hud.force_wheel_ctx,
                    tsl_render::force_wheel::COMPACT_DOCK_DEFAULT_ORIGIN,
                    fw_font,
                    fw_atlas,
                    &mut fw_bufs,
                );
            }
            if show_force_wheel_overlay {
                tsl_render::force_wheel::draw_force_wheel_overlay(
                    &hud.force_wheel,
                    &hud.force_wheel_ctx,
                    fw_font,
                    fw_atlas,
                    &mut fw_bufs,
                );
            }
            solid_under.extend_from_slice(bytemuck::cast_slice(&fw_bufs.under));
            icon_quads.extend_from_slice(bytemuck::cast_slice(&fw_bufs.icons));
            solid_over.extend_from_slice(bytemuck::cast_slice(&fw_bufs.over));
            text_quads.extend_from_slice(bytemuck::cast_slice(&fw_bufs.text));
        }
        if has_alignment_toasts && !wheel.open && !show_force_wheel_overlay {
            draw_alignment_gain_toasts(
                self.alignment_toasts.active(),
                hud.vanilla_hud_integrated,
                font,
                align_loaded,
                &mut solid_over,
                &mut align_quads,
                &mut text_quads,
            );
        }
        if wheel.open {
            let elig = hud.build_context.profile.eligibility();
            let saber_unlocked = if hud.is_jedi && hud.weapon_kind.is_lightsaber() {
                let mut u = elig.unlocked_forms().lightsaber;
                for i in 0..7 {
                    u[i] = u[i] && hud.stats.unlocked_forms[i];
                }
                u
            } else {
                [false; 7]
            };
            build_radial_wheel(
                wheel,
                &saber_unlocked,
                hud.weapon_kind,
                font,
                &mut solid_over,
                &mut text_quads,
            );
        }
        self.submit_pass(
            device,
            queue,
            target,
            false,
            gamma,
            &solid_under,
            &[],
            &icon_quads,
            &solid_over,
            &align_quads,
            &text_quads,
        );
        self.scratch_under = solid_under;
        self.scratch_icons = icon_quads;
        self.scratch_over = solid_over;
        self.scratch_align_icons = align_quads;
        self.scratch_text = text_quads;
    }

    /// Draws the 7-Tab GTA VI–Style Overlay (used both live over gameplay and standalone via `--gui redeemed_controls`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_menu(
        &mut self,
        state: &ControlsMenuState,
        stats: &CharacterCombatStats,
        build_ctx: &MenuBuildContext,
        active_form: LightsaberForm,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        _size: (u32, u32),
        standalone: bool,
        gamma: f32,
    ) {
        let mut solid_under = std::mem::take(&mut self.scratch_under);
        let mut ctrl_quads = std::mem::take(&mut self.scratch_ctrl);
        let mut solid_over = std::mem::take(&mut self.scratch_over);
        let mut text_quads = std::mem::take(&mut self.scratch_text);
        solid_under.clear();
        ctrl_quads.clear();
        solid_over.clear();
        text_quads.clear();
        let font = self.font_tex.as_ref().map(|(_, fd)| fd);

        // Authentic KOTOR II (TSL) blue-green computer terminal / datapad palette!
        let bg_top = if standalone { [0.012, 0.048, 0.052, 1.0] } else { [0.008, 0.036, 0.040, 0.90] };
        let bg_bot = if standalone { [0.020, 0.078, 0.082, 1.0] } else { [0.014, 0.058, 0.062, 0.94] };
        let panel_fill = [0.016, 0.062, 0.066, 0.96];
        let border_dim = [0.16, 0.68, 0.62, 0.42];
        let cyan = [0.18, 0.84, 0.72, 1.0];
        let cyan_bright = [0.34, 0.98, 0.84, 1.0];
        let cyan_soft = [0.16, 0.78, 0.66, 0.22];
        let amber = [0.94, 0.78, 0.34, 1.0];
        let amber_soft = [0.94, 0.78, 0.34, 0.16];
        let text_hi = [0.84, 0.99, 0.95, 1.0];
        let text_mid = [0.48, 0.82, 0.76, 1.0];
        let text_dim = [0.28, 0.56, 0.52, 1.0];

        // 1. Authentic KOTOR II blue-green terminal container + subtle CRT scanlines & chamfer brackets.
        push_grad_rect(&mut solid_under, [0.0, 0.0, UI_W, UI_H], bg_top, bg_bot);
        let modal = [36.0, 28.0, UI_W - 72.0, UI_H - 56.0];
        push_rect(&mut solid_under, modal, panel_fill);
        // Subtle horizontal KOTOR II computer-interface scanlines across backdrop!
        let mut sy = modal[1] + 6.0;
        while sy < modal[1] + modal[3] - 4.0 {
            push_rect(&mut solid_under, [modal[0] + 2.0, sy, modal[2] - 4.0, 1.0], [0.12, 0.64, 0.58, 0.055]);
            sy += 8.0;
        }
        push_border(&mut solid_under, modal, 1.4, cyan);
        push_border(&mut solid_under, [modal[0] + 4.0, modal[1] + 4.0, modal[2] - 8.0, modal[3] - 8.0], 1.0, border_dim);
        push_corner_brackets(&mut solid_under, modal, 18.0, 2.5, cyan_bright);
        push_rect(&mut solid_under, [56.0, 100.0, UI_W - 112.0, 1.5], cyan);
        push_rect(&mut solid_under, [56.0, 628.0, UI_W - 112.0, 1.5], cyan);

        if state.tab == MenuTab::Controller {
            push_disc(&mut solid_under, (640.0, 366.0), 275.0, [0.08, 0.36, 0.34, 0.16], 40);
            push_disc(&mut solid_under, (640.0, 366.0), 180.0, [0.12, 0.48, 0.44, 0.12], 36);
        }

        // Header Title & simple KOTOR II terminal icon pill.
        push_rect(&mut solid_over, [62.0, 42.0, 10.0, 42.0], cyan_bright);
        push_rect(&mut solid_over, [76.0, 42.0, 4.0, 42.0], border_dim);
        draw_text(&mut text_quads, &mut solid_over, font, "KOTOR II // REDEMPTION", 88.0, 40.0, 19.0, text_hi, 1.0);
        let dev_line = format!("{}  //  {}", state.controller_name.to_ascii_uppercase(), if state.controller_connected { "CONNECTED" } else { "TERMINAL READY" });
        draw_text(&mut text_quads, &mut solid_over, font, &dev_line, 88.0, 69.0, 11.5, if state.controller_connected { cyan_bright } else { text_mid }, 0.55);

        // 7 Top Tabs: [LB] 1. PAD | 2. KEYS | 3. MOVES | 4. BUILD | 5. FORCE | 6. AUDIO | 7. ARENA [RB]
        for (tab, rect, title) in [
            (MenuTab::Controller, TAB_CTRL_RECT, "1. PAD"),
            (MenuTab::Keyboard, TAB_KBM_RECT, "2. KEYS"),
            (MenuTab::Movelist, TAB_MOVE_RECT, "3. MOVES"),
            (MenuTab::Stats, TAB_STATS_RECT, "4. BUILD"),
            (MenuTab::ForceLoadout, TAB_FORCE_RECT, "5. FORCE"),
            (MenuTab::Audio, TAB_AUDIO_RECT, "6. AUDIO"),
            (MenuTab::Arena, TAB_ARENA_RECT, "7. ARENA"),
        ] {
            let active = state.tab == tab;
            let hovered = state.hovered_tab == Some(tab);
            let fill = if active {
                cyan_soft
            } else if hovered {
                [0.45, 0.80, 0.93, 0.08]
            } else {
                [0.07, 0.10, 0.14, 0.65]
            };
            push_rect(&mut solid_under, rect, fill);
            push_border(&mut solid_under, rect, 1.0, if active { cyan } else { border_dim });
            if active {
                push_rect(&mut solid_under, [rect[0], rect[1] + rect[3] - 2.5, rect[2], 2.5], cyan_bright);
            }
            let tw = measure_text(font, title, 11.0, 0.4);
            draw_text(
                &mut text_quads,
                &mut solid_over,
                font,
                title,
                rect[0] + (rect[2] - tw) * 0.5,
                rect[1] + 14.0,
                11.0,
                if active { text_hi } else { text_mid },
                0.4,
            );
        }
        draw_text(&mut text_quads, &mut solid_over, font, "[LB]", 372.0, 59.0, 11.0, cyan, 0.4);
        draw_text(&mut text_quads, &mut solid_over, font, "[RB]", 1216.0, 59.0, 11.0, cyan, 0.4);

        // Main Tab Content
        let is_jedi = build_ctx.profile.eligibility().is_jedi();
        match state.tab {
            MenuTab::Controller => {
                if self.controller_tex.is_some() {
                    push_textured_rect(&mut ctrl_quads, [DIAG_X, DIAG_Y, DIAG_W, DIAG_H], [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
                } else {
                    draw_procedural_controller_silhouette(&mut solid_under, DIAG_X, DIAG_Y, DIAG_W, DIAG_H);
                }
                build_controller_callouts(state, stats, build_ctx, is_jedi, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Keyboard => {
                build_keyboard_tab(state, stats, build_ctx, is_jedi, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Movelist => {
                build_movelist_tab(state, stats, build_ctx, is_jedi, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Stats => {
                build_stats_tab(state, stats, build_ctx, active_form, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::ForceLoadout => {
                build_force_loadout_tab(state, stats, build_ctx, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Audio => {
                build_audio_tab(state, &state.controls.audio, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Arena => {
                build_arena_tab(state, font, &mut solid_over, &mut text_quads);
            }
        }

        // Footer Bar
        let default_footer = match state.tab {
            MenuTab::Stats => "[UP/DN] STAT   [+/-] ADJUST (8-50)   [CLICK] 13 KOTOR PRESETS & FEATS   [LB/RB] TAB   [ESC] RESUME",
            MenuTab::ForceLoadout => "[X/Y/A/RT/LT OR 1-5] BIND SLOT 1-5   [D-LEFT/RIGHT] TIER I-III   [LB/RB] TAB   [ESC] RESUME",
            MenuTab::Audio => "[UP/DN] CHANNEL   [LEFT/RIGHT OR CLICK BAR] VOLUME   [LB/RB] TAB   [R] RESET AUDIO   [ESC] RESUME",
            MenuTab::Arena => "[CLICK CARD] SELECT OPPONENT   [DRAG / LEFT-RIGHT] DIFFICULTY   [R] EXIT COMBAT IN-GAME   [ESC] RESUME",
            MenuTab::Movelist => "[LB/RB OR 1-7] SWITCH TAB   [R] EXIT COMBAT   [F10] OPPONENT   [-/+] DIFFICULTY",
            MenuTab::Controller => "[X / CLICK] REBIND   [LB / RB] SWITCH TAB   [Y / R] RESET DEFAULTS   [B / START / ESC] RESUME",
            MenuTab::Keyboard => "[ENTER / CLICK] REBIND   [LB / RB] SWITCH TAB   [Y / R] RESET DEFAULTS   [B / START / ESC] RESUME",
        };
        let footer_msg = state.status_flash.as_deref().unwrap_or(default_footer);
        let footer_color = if state.awaiting.is_some() { amber } else { text_mid };
        draw_text(&mut text_quads, &mut solid_over, font, footer_msg, 62.0, 654.0, 11.0, footer_color, 0.35);

        let reset_label = match state.tab {
            MenuTab::Stats => "RESET BUILD",
            MenuTab::ForceLoadout => "RESET LOADOUT",
            MenuTab::Audio => "RESET AUDIO",
            MenuTab::Arena => "RESET ARENA",
            _ => "RESET DEFAULTS",
        };
        for (rect, label, hovered, hi_col) in [
            (BTN_RESET_RECT, reset_label, state.hovered_reset, amber),
            (BTN_RESUME_RECT, "RESUME PLAY", state.hovered_resume, cyan_bright),
        ] {
            push_rect(
                &mut solid_over,
                rect,
                if hovered { [hi_col[0], hi_col[1], hi_col[2], 0.22] } else { [0.08, 0.12, 0.17, 0.90] },
            );
            push_border(&mut solid_over, rect, 1.2, if hovered { hi_col } else { border_dim });
            let lw = measure_text(font, label, 12.0, 0.5);
            draw_text(
                &mut text_quads,
                &mut solid_over,
                font,
                label,
                rect[0] + (rect[2] - lw) * 0.5,
                rect[1] + 10.0,
                12.0,
                if hovered { text_hi } else { hi_col },
                0.5,
            );
        }

        let _ = (amber_soft, text_dim);
        let empty_align: [Vec<UiVertex>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        self.submit_pass(
            device,
            queue,
            target,
            standalone,
            gamma,
            &solid_under,
            &ctrl_quads,
            &[],
            &solid_over,
            &empty_align,
            &text_quads,
        );
        self.scratch_under = solid_under;
        self.scratch_ctrl = ctrl_quads;
        self.scratch_over = solid_over;
        self.scratch_text = text_quads;
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_pass(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        clear: bool,
        gamma: f32,
        solid_under: &[UiVertex],
        ctrl_quads: &[UiVertex],
        icon_quads: &[UiVertex],
        solid_over: &[UiVertex],
        align_quads: &[Vec<UiVertex>; 3],
        text_quads: &[UiVertex],
    ) {
        let mut all_verts = std::mem::take(&mut self.scratch_all);
        all_verts.clear();
        let align_total: usize = align_quads.iter().map(Vec::len).sum();
        let total = solid_under.len() + ctrl_quads.len() + icon_quads.len() + solid_over.len() + align_total + text_quads.len();
        if all_verts.capacity() < total {
            all_verts.reserve(total - all_verts.len());
        }
        let r0 = 0..solid_under.len() as u32;
        all_verts.extend_from_slice(solid_under);
        let r1 = all_verts.len() as u32..(all_verts.len() + ctrl_quads.len()) as u32;
        all_verts.extend_from_slice(ctrl_quads);
        let r_icons = all_verts.len() as u32..(all_verts.len() + icon_quads.len()) as u32;
        all_verts.extend_from_slice(icon_quads);
        let r2 = all_verts.len() as u32..(all_verts.len() + solid_over.len()) as u32;
        all_verts.extend_from_slice(solid_over);
        let mut r_align: [std::ops::Range<u32>; 3] = [0..0, 0..0, 0..0];
        for (slot, bucket) in align_quads.iter().enumerate() {
            let start = all_verts.len() as u32;
            all_verts.extend_from_slice(bucket);
            r_align[slot] = start..all_verts.len() as u32;
        }
        let r3 = all_verts.len() as u32..(all_verts.len() + text_quads.len()) as u32;
        all_verts.extend_from_slice(text_quads);

        if all_verts.is_empty() {
            self.scratch_all = all_verts;
            return;
        }
        queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[UI_W, UI_H, gamma, 0.0f32]));
        let needed_bytes = (all_verts.len() * size_of::<UiVertex>()) as u64;
        if self.vbuf.as_ref().is_none_or(|(_, cap)| *cap < needed_bytes) {
            let cap = needed_bytes.next_power_of_two().max(64 * 1024);
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("redeemed ui verts"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vbuf = Some((buf, cap));
        }
        let Some((vbuf, _)) = self.vbuf.as_ref() else {
            self.scratch_all = all_verts;
            return;
        };
        queue.write_buffer(vbuf, 0, bytemuck::cast_slice(&all_verts));
        self.scratch_all = all_verts;

        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("redeemed ui v2 pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color { r: 0.025, g: 0.035, b: 0.050, a: 1.0 })
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals, &[]);
            pass.set_vertex_buffer(0, vbuf.slice(..needed_bytes));

            if !r0.is_empty() {
                pass.set_bind_group(1, &self.white, &[]);
                pass.draw(r0, 0..1);
            }
            if !r1.is_empty()
                && let Some(ctrl_bg) = &self.controller_tex
            {
                pass.set_bind_group(1, ctrl_bg, &[]);
                pass.draw(r1, 0..1);
            }
            if !r_icons.is_empty()
                && let Some((icon_bg, _)) = &self.icon_tex
            {
                pass.set_bind_group(1, icon_bg, &[]);
                pass.draw(r_icons, 0..1);
            }
            if !r2.is_empty() {
                pass.set_bind_group(1, &self.white, &[]);
                pass.draw(r2, 0..1);
            }
            for (slot, range) in r_align.into_iter().enumerate() {
                if !range.is_empty()
                    && let Some(align_bg) = &self.alignment_icons[slot]
                {
                    pass.set_bind_group(1, align_bg, &[]);
                    pass.draw(range, 0..1);
                }
            }
            if !r3.is_empty()
                && let Some((font_bg, _)) = &self.font_tex
            {
                pass.set_bind_group(1, font_bg, &[]);
                pass.draw(r3, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

// ============================================================================
// 5. Live Diegetic Combat HUD Builder
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn build_combat_hud(
    hud: &HudSnapshot,
    show_banner: bool,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    icon_atlas: Option<&KotorIconAtlas>,
    align_loaded: [bool; 3],
    undivided_tier: u8,
    under: &mut Vec<UiVertex>,
    icons: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    align_icons: &mut [Vec<UiVertex>; 3],
    text: &mut Vec<UiVertex>,
) {
    // Authentic KOTOR II (TSL) blue-green computer-interface HUD palette!
    let obsidian = [0.014, 0.056, 0.060, 0.84];
    let obsidian_hi = [0.022, 0.082, 0.086, 0.90];
    let border_dim = [0.18, 0.72, 0.64, 0.42];
    let cyan = [0.20, 0.86, 0.74, 1.0];
    let cyan_bright = [0.36, 0.99, 0.86, 1.0];
    let crimson = [0.90, 0.24, 0.24, 1.0];
    let crimson_dim = [0.42, 0.10, 0.12, 0.85];
    let emerald = [0.18, 0.88, 0.64, 1.0];
    let force_blue = force_bar_color_for_undivided(undivided_tier);
    let amber = [0.96, 0.78, 0.34, 1.0];
    let violet = [0.56, 0.76, 0.96, 1.0];
    let text_hi = [0.86, 0.99, 0.96, 1.0];
    let text_mid = [0.52, 0.84, 0.78, 1.0];
    let text_dim = [0.30, 0.58, 0.54, 1.0];

    // --- 0. 3D WORLD-SPACE PERSPECTIVE VFX (Fire Pools, Force Waves, Scorch Seams, Lightning Bolts, Molten Fireballs, Impact Bursts, Embers, Telegraphs) ---
    draw_world_vfx_layer(hud, camera, aspect, font, under, over, text);

    // Seamless Vanilla-HUD-Integrated Mode: zero overlap with vanilla KOTOR II minimap, top-right
    // menus, bottom-right party portraits/vitals, or top-center `CSWGuiBarkBubble`!
    if hud.vanilla_hud_integrated {
        build_vanilla_integrated_hud(
            hud,
            show_banner,
            camera,
            aspect,
            font,
            icon_atlas,
            align_loaded,
            undivided_tier,
            under,
            icons,
            over,
            align_icons,
            text,
        );
        if hud.player_dead {
            draw_player_defeat_overlay(hud, font, over, text);
        }
        return;
    }

    // Default clean, gameplay-driven minimal HUD (toggle `VERBOSE HUD: ON` in Tab 7 for full telemetry).
    if !hud.verbose_hud {
        build_minimal_hud(
            hud,
            show_banner,
            camera,
            aspect,
            font,
            icon_atlas,
            align_loaded,
            undivided_tier,
            under,
            icons,
            over,
            align_icons,
            text,
        );
        if hud.player_dead {
            draw_player_defeat_overlay(hud, font, over, text);
        }
        return;
    }

    // --- A. TOP-CENTER: Target / Locked Sparring Enemy Health + Guard/Poise Bar + Telegraph ---
    let mut unblockable_banner_shown = false;
    if let Some(enemy) = &hud.enemy {
        let box_w = 412.0;
        let box_x = (UI_W - box_w) * 0.5;
        let box_y = 18.0;
        let rect = [box_x, box_y, box_w, 64.0];
        let flash_on = (hud.hud_clock_s * 10.0).sin() >= 0.0;
        let box_border = if enemy.is_unblockable_telegraph && flash_on {
            [1.0, 0.22, 0.22, 1.0]
        } else if enemy.is_parryable_telegraph && flash_on {
            [1.0, 0.88, 0.18, 1.0]
        } else if enemy.is_guard_broken {
            amber
        } else if enemy.locked {
            cyan
        } else {
            border_dim
        };
        push_rect(under, rect, obsidian);
        push_border(
            under,
            rect,
            if enemy.is_unblockable_telegraph || enemy.is_parryable_telegraph { 1.8 } else { 1.2 },
            box_border,
        );
        push_corner_brackets(
            under,
            rect,
            10.0,
            2.0,
            if enemy.is_unblockable_telegraph {
                [1.0, 0.20, 0.22, 1.0]
            } else if enemy.is_parryable_telegraph {
                [1.0, 0.88, 0.16, 1.0]
            } else if enemy.is_guard_broken || enemy.is_boss {
                amber
            } else if enemy.is_droid {
                cyan_bright
            } else if enemy.locked {
                cyan_bright
            } else {
                crimson
            },
        );

        let kind_tag = if enemy.is_boss
            && !enemy.name.contains("[BOSS]")
            && !enemy.name.contains("[DISTURBANCE]")
        {
            " [BOSS]"
        } else if enemy.is_droid && !enemy.name.contains("DROID") {
            " [DROID]"
        } else {
            ""
        };
        let title = if enemy.survived_encounters > 0 {
            format!("{}{}  //  INT {}%  [ADAPTED X{}]", enemy.name, kind_tag, enemy.intelligence_pct, enemy.survived_encounters)
        } else {
            format!("{}{}  //  INT {}%", enemy.name, kind_tag, enemy.intelligence_pct)
        };
        draw_text(text, over, font, &title, box_x + 12.0, box_y + 7.0, 11.2, text_hi, 0.42);

        if let Some(tag) = enemy.status_tag {
            // Keep the top-right status pill concise during unblockable telegraphs so the
            // dedicated flashing red alert bar right below is the SINGLE `UNBLOCKABLE! EVADE [B]` warning.
            let pill_tag = if enemy.is_unblockable_telegraph {
                if tag.contains("THRUSTER") {
                    "THRUSTER RAM"
                } else if tag.contains("SHOCK") {
                    "FORCE SHOCK"
                } else {
                    "HEAVY STRIKE"
                }
            } else {
                tag
            };
            let tw = measure_text(font, pill_tag, 10.0, 0.35);
            let pill = [box_x + box_w - tw - 22.0, box_y + 5.0, tw + 12.0, 18.0];
            let (p_fill, p_border, p_txt) = if enemy.is_unblockable_telegraph {
                if flash_on {
                    ([0.92, 0.14, 0.18, 0.88], [1.0, 0.42, 0.42, 1.0], text_hi)
                } else {
                    ([0.52, 0.08, 0.10, 0.85], crimson, [1.0, 0.72, 0.72, 1.0])
                }
            } else if enemy.is_guard_broken {
                ([0.96, 0.76, 0.24, 0.34], amber, [1.0, 0.90, 0.45, 1.0])
            } else if enemy.is_blocking {
                ([0.22, 0.52, 0.68, 0.38], cyan_bright, cyan_bright)
            } else {
                ([0.96, 0.76, 0.34, 0.22], amber, amber)
            };
            push_rect(over, pill, p_fill);
            push_border(over, pill, 1.0, p_border);
            draw_text(text, over, font, pill_tag, pill[0] + 6.0, pill[1] + 3.5, 10.0, p_txt, 0.35);
        }

        // Enemy HP bar
        let bar_r = [box_x + 12.0, box_y + 28.0, box_w - 24.0, 14.0];
        let frac = (enemy.hp.max(0) as f32 / enemy.max_hp.max(1) as f32).clamp(0.0, 1.0);
        push_rect(under, bar_r, crimson_dim);
        if frac > 0.0 {
            push_rect(over, [bar_r[0], bar_r[1], bar_r[2] * frac, bar_r[3]], crimson);
        }
        push_border(over, bar_r, 1.0, [0.92, 0.36, 0.38, 0.65]);
        let hp_txt = format!("{} / {} HP", enemy.hp.max(0), enemy.max_hp);
        let hw = measure_text(font, &hp_txt, 10.5, 0.4);
        draw_text(text, over, font, &hp_txt, bar_r[0] + (bar_r[2] - hw) * 0.5, bar_r[1] + 2.0, 10.5, text_hi, 0.4);

        // Slim Amber/Cyan Guard / Poise sub-bar directly below HP bar (high-contrast fill + 1px drop shadow)!
        let gbar = [box_x + 12.0, box_y + 45.5, box_w - 24.0, 11.5];
        let gfrac = (enemy.guard.max(0.0) / enemy.max_guard.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, gbar, [0.14, 0.10, 0.05, 0.92]);
        if gfrac > 0.0 && !enemy.is_guard_broken {
            let gcol = if enemy.is_blocking {
                [0.10, 0.44, 0.64, 0.96]
            } else {
                [0.58, 0.34, 0.04, 0.96]
            };
            push_rect(over, [gbar[0], gbar[1], gbar[2] * gfrac, gbar[3]], gcol);
        }
        push_border(
            over,
            gbar,
            1.0,
            if enemy.is_guard_broken {
                crimson
            } else if enemy.is_blocking {
                cyan_bright
            } else {
                [0.94, 0.74, 0.34, 0.72]
            },
        );
        let g_lbl = if enemy.is_guard_broken {
            "POISE SHATTERED (1.45X DMG)".to_string()
        } else if enemy.is_blocking {
            format!("ACTIVE GUARD {:.0}/{:.0}  (USE [Y] HEAVY)", enemy.guard.ceil(), enemy.max_guard)
        } else {
            format!("GUARD {:.0}/{:.0}", enemy.guard.ceil(), enemy.max_guard)
        };
        let gw = measure_text(font, &g_lbl, 9.0, 0.3);
        let gx = gbar[0] + (gbar[2] - gw) * 0.5;
        let gy = gbar[1] + 1.2;
        for (ox, oy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            draw_text(text, over, font, &g_lbl, gx + ox, gy + oy, 9.0, [0.02, 0.03, 0.05, 0.95], 0.3);
        }
        draw_text(text, over, font, &g_lbl, gx, gy, 9.0, text_hi, 0.3);

        // Prominent flashing red Unblockable Telegraph Alert OR subtle Nemesis Adaptation readout below enemy bar!
        if enemy.is_unblockable_telegraph {
            unblockable_banner_shown = true;
            let alert = enemy.status_tag.unwrap_or("UNBLOCKABLE! EVADE [B]");
            let aw = (measure_text(font, alert, 13.0, 0.7) + 34.0).max(250.0);
            let ax = (UI_W - aw) * 0.5;
            let ay = box_y + 68.0;
            let bg = if flash_on { [0.68, 0.08, 0.12, 0.92] } else { [0.32, 0.05, 0.08, 0.88] };
            push_rect(over, [ax, ay, aw, 24.0], bg);
            push_border(over, [ax, ay, aw, 24.0], 1.6, [1.0, 0.32, 0.34, 1.0]);
            let tw = measure_text(font, alert, 13.0, 0.7);
            draw_text(text, over, font, alert, ax + (aw - tw) * 0.5, ay + 5.5, 13.0, text_hi, 0.7);
        } else if !enemy.adaptation_summary.is_empty() {
            let ad = format!("LEARNED COUNTERS: {}", enemy.adaptation_summary);
            let aw = (measure_text(font, &ad, 9.6, 0.35) + 22.0).max(200.0);
            let ax = (UI_W - aw) * 0.5;
            let ay = box_y + 66.0;
            push_rect(over, [ax, ay, aw, 18.0], [0.18, 0.10, 0.04, 0.88]);
            push_border(over, [ax, ay, aw, 18.0], 1.0, amber);
            let tw = measure_text(font, &ad, 9.6, 0.35);
            draw_text(text, over, font, &ad, ax + (aw - tw) * 0.5, ay + 3.5, 9.6, amber, 0.35);
        }

        // Authentic KOTOR II 4-quadrant segmented targeting reticle (blue passive / red hostile
        // highlights with semi-transparent glass wash across the middle of the four sections!)
        if (enemy.locked || (hud.combat_mode && enemy.hp > 0))
            && let Some((sx, sy)) = project_world_to_virtual(enemy.world_anchor, camera, aspect)
        {
            draw_kotor_target_reticle(over, (sx, sy), enemy, hud.combat_mode, hud.hud_clock_s);
        }
    }

    // Haunting dark-crimson obsidian boss scream subtitle strip directly beneath the top boss HP bar!
    let scream_shown = show_banner && hud.boss_scream_bark.is_some();
    if scream_shown {
        let scream_y = if unblockable_banner_shown { 114.0 } else { 88.0 };
        draw_boss_scream_bark(hud, scream_y, font, over, text);
    }

    // Transient form-switch / Force power announcement banner (hidden while Radial Style Wheel,
    // flashing red Unblockable Telegraph alert, or haunting boss scream subtitle is visible!)
    if show_banner
        && !unblockable_banner_shown
        && !scream_shown
        && let Some((msg, alpha)) = &hud.banner
        && *alpha > 0.02
    {
        let a = alpha.clamp(0.0, 1.0);
        let align_kind = AlignmentGainKind::infer_from_banner_text_with_undivided(msg, undivided_tier);
        let icon_pad = if align_kind.is_some() { 30.0 } else { 0.0 };
        let tw = measure_text(font, msg, 13.5, 0.7);
        let bw = (tw + 38.0 + icon_pad).max(240.0);
        let bx = (UI_W - bw) * 0.5;
        let by = 90.0;
        let (bg_col, border_col) = match align_kind {
            Some(k) => {
                let bg = k.card_bg_rgba();
                let ac = k.accent_rgba();
                ([bg[0], bg[1], bg[2], bg[3] * a], [ac[0], ac[1], ac[2], 0.92 * a])
            }
            None => ([0.04, 0.07, 0.11, 0.84 * a], [cyan_bright[0], cyan_bright[1], cyan_bright[2], 0.85 * a]),
        };
        push_rect(over, [bx, by, bw, 30.0], bg_col);
        push_border(over, [bx, by, bw, 30.0], 1.3, border_col);
        if let Some(k) = align_kind {
            draw_alignment_icon_or_fallback(
                k,
                [bx + 8.0, by + 3.0, 24.0, 24.0],
                a,
                align_loaded[k.index()],
                over,
                &mut align_icons[k.index()],
            );
        }
        draw_text(
            text,
            over,
            font,
            msg,
            bx + icon_pad * 0.5 + (bw - tw) * 0.5,
            by + 8.5,
            13.5,
            [text_hi[0], text_hi[1], text_hi[2], a],
            0.7,
        );
    }

    // --- B. WORLD-SPACE FLOATING DAMAGE NUMBERS (High-Luminance + 2px 8-Way Black Outline + Safe-Zone Stagger) ---
    // Suppress legacy numeric/callout popups unconditionally whenever `floating_damage_numbers_enabled`
    // is false OR universal `damage_number_pool` is enabled (prevents double-draw and ghost pop-in
    // flash after `damage_number_pool` entries expire!).
    let show_legacy_popups = should_draw_legacy_floating_popups(
        hud.floating_damage_numbers_enabled,
        hud.damage_number_pool.is_enabled(),
    );
    let popup_start = hud.popups.len().saturating_sub(7);
    let mut projected_popups: Vec<(usize, f32, f32, f32, f32)> = if show_legacy_popups {
        Vec::with_capacity(hud.popups.len() - popup_start)
    } else {
        Vec::new()
    };
    for (idx, p) in hud.popups.iter().enumerate().skip(popup_start) {
        if !show_legacy_popups {
            break;
        }
        let t = (p.age_s / p.lifetime_s.max(0.1)).clamp(0.0, 1.0);
        let lift = Vec3::Z * (0.62 + t * 0.48);
        if let Some((sx, sy)) = project_world_to_virtual(p.world_pos + lift, camera, aspect)
            && (36.0..=(UI_W - 36.0)).contains(&sx)
            && (40.0..=(UI_H - 40.0)).contains(&sy)
        {
            let h = if p.is_crit { 22.5 } else if p.is_force || p.is_heavy { 20.0 } else { 18.5 };
            let tw = measure_text(font, &p.text, h, 0.6);
            // Keep floating combat callouts cleanly in the sky band (above hero head & raised saber blade).
            let sky_sy = sy.min(238.0);
            projected_popups.push((idx, sx, sky_sy, tw, p.age_s));
        }
    }
    let staggered_popups = stagger_popup_screen_positions(&projected_popups);
    for (idx, sx, sy) in staggered_popups {
        let p = &hud.popups[idx];
        let alpha = popup_alpha(p.age_s, p.lifetime_s);
        let h = if p.is_crit { 22.5 } else if p.is_force || p.is_heavy { 20.0 } else { 18.5 };
        let rgb = popup_color_rgb_ex(&p.text, p.is_crit, p.is_force, p.is_heavy);
        let col = [rgb[0], rgb[1], rgb[2], alpha];
        let tw = measure_text(font, &p.text, h, 0.6);
        let x0 = sx - tw * 0.5;
        let outline = [0.0, 0.0, 0.0, (alpha * alpha).clamp(0.0, 1.0)];
        for (ox, oy) in [
            (-2.0, 0.0),
            (2.0, 0.0),
            (0.0, -2.0),
            (0.0, 2.0),
            (-1.5, -1.5),
            (1.5, -1.5),
            (-1.5, 1.5),
            (1.5, 1.5),
        ] {
            draw_text(text, over, font, &p.text, x0 + ox, sy + oy, h, outline, 0.6);
        }
        draw_text(text, over, font, &p.text, x0, sy, h, col, 0.6);
    }

    // --- C. BOTTOM-LEFT: Vitals, Force/Shield, Finite Player Posture Bar, Active Style & Dynamic Force/Tech Quickbar ---
    let bl_x = 24.0;
    let bl_w = 382.0;
    let bl_h = 178.0;
    let bl_y = UI_H - bl_h - 28.0;
    let bl_rect = [bl_x, bl_y, bl_w, bl_h];
    push_rect(under, bl_rect, obsidian);
    push_border(under, bl_rect, 1.1, if hud.rb_force_held { cyan_bright } else { border_dim });
    push_corner_brackets(under, bl_rect, 11.0, 2.0, if hud.rb_force_held { cyan_bright } else { cyan });

    // 1. HP Bar (13 px)
    let hp_frac = (hud.stats.hp / hud.stats.max_hp.max(1.0)).clamp(0.0, 1.0);
    let hp_col = if hp_frac < 0.30 { crimson } else { emerald };
    let hp_bar = [bl_x + 12.0, bl_y + 7.0, bl_w - 24.0, 13.0];
    push_rect(under, hp_bar, [0.07, 0.14, 0.14, 0.90]);
    push_rect(over, [hp_bar[0], hp_bar[1], hp_bar[2] * hp_frac, hp_bar[3]], hp_col);
    push_border(over, hp_bar, 1.0, [hp_col[0], hp_col[1], hp_col[2], 0.65]);
    draw_text(text, over, font, "VITALITY", hp_bar[0] + 6.0, hp_bar[1] + 1.5, 9.6, text_hi, 0.35);
    let hp_num = format!("{:.0} / {:.0}", hud.stats.hp.ceil(), hud.stats.max_hp);
    let hnw = measure_text(font, &hp_num, 9.6, 0.35);
    draw_text(text, over, font, &hp_num, hp_bar[0] + hp_bar[2] - hnw - 6.0, hp_bar[1] + 1.5, 9.6, text_hi, 0.35);

    // 2. FP Bar (Jedi) OR Droid Shield/Tech Bar OR Mandalorian Energy Shield / Tech Bar (Non-Jedi) (13 px)
    let fp_bar = [bl_x + 12.0, bl_y + 23.0, bl_w - 24.0, 13.0];
    if hud.pc_is_droid {
        let sh_frac = if hud.tech_shield_max_hp > 0 && hud.tech_shield_s > 0.0 {
            (hud.tech_shield_hp.max(0) as f32 / hud.tech_shield_max_hp as f32).clamp(0.0, 1.0)
        } else {
            let ready_slots = hud.droid_tech_cooldowns.iter().filter(|&&c| c <= 0.05).count() as f32;
            (ready_slots / 4.0).clamp(0.0, 1.0)
        };
        push_rect(under, fp_bar, [0.05, 0.12, 0.16, 0.90]);
        if sh_frac > 0.0 {
            push_rect(
                over,
                [fp_bar[0], fp_bar[1], fp_bar[2] * sh_frac, fp_bar[3]],
                if hud.tech_shield_s > 0.0 { cyan_bright } else { cyan },
            );
        }
        push_border(over, fp_bar, 1.0, if hud.tech_shield_s > 0.0 { cyan_bright } else { border_dim });
        let sh_lbl = if hud.tech_shield_s > 0.0 { "SHIELD // OVERDRIVE" } else { "SHIELD / TECH CORE" };
        draw_text(text, over, font, sh_lbl, fp_bar[0] + 6.0, fp_bar[1] + 1.5, 9.6, text_hi, 0.35);
        let sh_num = if hud.tech_shield_s > 0.0 {
            format!("{} / {} ({:.0}S)", hud.tech_shield_hp, hud.tech_shield_max_hp, hud.tech_shield_s)
        } else {
            "4 TECH SYSTEMS ONLINE".to_string()
        };
        let snw = measure_text(font, &sh_num, 9.2, 0.3);
        draw_text(text, over, font, &sh_num, fp_bar[0] + fp_bar[2] - snw - 6.0, fp_bar[1] + 1.8, 9.2, text_hi, 0.3);
    } else if hud.is_jedi {
        let fp_frac = (hud.stats.fp / hud.stats.max_fp.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, fp_bar, [0.06, 0.12, 0.20, 0.90]);
        push_rect(over, [fp_bar[0], fp_bar[1], fp_bar[2] * fp_frac, fp_bar[3]], force_blue);
        push_border(over, fp_bar, 1.0, [force_blue[0], force_blue[1], force_blue[2], 0.70]);
        draw_text(text, over, font, "FORCE", fp_bar[0] + 6.0, fp_bar[1] + 1.5, 9.6, text_hi, 0.35);
        let fp_num = format!("{:.0} / {:.0}", hud.stats.fp.floor(), hud.stats.max_fp);
        let fnw = measure_text(font, &fp_num, 9.6, 0.35);
        draw_text(text, over, font, &fp_num, fp_bar[0] + fp_bar[2] - fnw - 6.0, fp_bar[1] + 1.5, 9.6, text_hi, 0.35);
    } else {
        let sh_frac = if hud.tech_shield_max_hp > 0 && hud.tech_shield_s > 0.0 {
            (hud.tech_shield_hp.max(0) as f32 / hud.tech_shield_max_hp as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        push_rect(under, fp_bar, [0.06, 0.12, 0.16, 0.90]);
        if sh_frac > 0.0 {
            push_rect(over, [fp_bar[0], fp_bar[1], fp_bar[2] * sh_frac, fp_bar[3]], cyan);
        }
        push_border(over, fp_bar, 1.0, if sh_frac > 0.0 { cyan_bright } else { border_dim });
        let sh_lbl = if sh_frac > 0.0 { "ENERGY SHIELD" } else { "TECH CORE (NON-JEDI)" };
        draw_text(text, over, font, sh_lbl, fp_bar[0] + 6.0, fp_bar[1] + 1.5, 9.6, text_hi, 0.35);
        let sh_num = if sh_frac > 0.0 {
            format!("{} / {} ({:.0}S)", hud.tech_shield_hp, hud.tech_shield_max_hp, hud.tech_shield_s)
        } else {
            "SHIELD READY [RB+B]".to_string()
        };
        let snw = measure_text(font, &sh_num, 9.2, 0.3);
        draw_text(text, over, font, &sh_num, fp_bar[0] + fp_bar[2] - snw - 6.0, fp_bar[1] + 1.8, 9.2, text_hi, 0.3);
    }

    // 3. Crisp Finite Player Posture / Guard Bar — OR Compact Blaster Heat / Vent Bar when wielding a blaster!
    let p_bar = [bl_x + 12.0, bl_y + 39.0, bl_w - 24.0, 12.0];
    let flash_p = (hud.hud_clock_s * 10.0).sin() >= 0.0;
    if hud.weapon_kind.is_blaster() && !hud.pc_is_droid {
        let h_frac = hud.blaster_heat_frac.clamp(0.0, 1.0);
        let h_fill = if hud.blaster_overheated {
            if flash_p { crimson } else { [0.68, 0.14, 0.10, 0.96] }
        } else if h_frac >= 0.70 {
            if flash_p { [1.0, 0.34, 0.10, 0.96] } else { [0.96, 0.56, 0.12, 0.96] }
        } else if h_frac >= 0.45 {
            amber
        } else {
            cyan_bright
        };
        push_rect(under, p_bar, [0.10, 0.07, 0.04, 0.92]);
        if h_frac > 0.0 {
            push_rect(over, [p_bar[0], p_bar[1], p_bar[2] * h_frac, p_bar[3]], h_fill);
        }
        // Subtle 70% thermal bloom tick mark
        push_rect(over, [p_bar[0] + p_bar[2] * 0.70, p_bar[1], 1.5, p_bar[3]], [1.0, 0.85, 0.40, 0.65]);
        push_border(
            over,
            p_bar,
            1.0,
            if hud.blaster_overheated { crimson } else if h_frac >= 0.70 { [1.0, 0.44, 0.14, 1.0] } else { amber },
        );
        let h_lbl = if hud.blaster_overheated {
            format!("OVERHEAT // VENTING {:.1}S", hud.blaster_vent_s.max(0.0))
        } else if h_frac >= 0.70 {
            "BLASTER HEAT // HOT!".to_string()
        } else {
            "BLASTER HEAT".to_string()
        };
        draw_text(text, over, font, &h_lbl, p_bar[0] + 6.0, p_bar[1] + 1.4, 8.8, text_hi, 0.3);
        let h_num = format!("{:.0}%", h_frac * 100.0);
        let hnw = measure_text(font, &h_num, 8.8, 0.3);
        draw_text(text, over, font, &h_num, p_bar[0] + p_bar[2] - hnw - 6.0, p_bar[1] + 1.4, 8.8, text_hi, 0.3);
    } else {
        let p_frac = (hud.posture.max(0.0) / hud.max_posture.max(1.0)).clamp(0.0, 1.0);
        let p_fill = if hud.posture_guard_broken {
            if flash_p { crimson } else { [0.55, 0.10, 0.12, 0.95] }
        } else if p_frac < 0.25 {
            [0.92, 0.36, 0.18, 0.95]
        } else if hud.guard_active {
            cyan_bright
        } else {
            [0.78, 0.56, 0.14, 0.95]
        };
        push_rect(under, p_bar, [0.12, 0.09, 0.04, 0.92]);
        if p_frac > 0.0 && !hud.posture_guard_broken {
            push_rect(over, [p_bar[0], p_bar[1], p_bar[2] * p_frac, p_bar[3]], p_fill);
        } else if hud.posture_guard_broken {
            push_rect(over, p_bar, p_fill);
        }
        push_border(over, p_bar, 1.0, if hud.posture_guard_broken { crimson } else if hud.guard_active { cyan_bright } else { amber });
        let p_lbl = if hud.posture_guard_broken {
            "GUARD BROKEN! STAGGERED".to_string()
        } else {
            "POSTURE / GUARD".to_string()
        };
        draw_text(text, over, font, &p_lbl, p_bar[0] + 6.0, p_bar[1] + 1.4, 8.8, text_hi, 0.3);
        let p_num = format!("{:.0} / {:.0}", hud.posture.ceil(), hud.max_posture);
        let pnw = measure_text(font, &p_num, 8.8, 0.3);
        draw_text(text, over, font, &p_num, p_bar[0] + p_bar[2] - pnw - 6.0, p_bar[1] + 1.4, 8.8, text_hi, 0.3);
    }

    // 4. Active Class & Single-Style Badge (or Droid Chassis Badge)!
    let style_desc = hud.active_style.descriptor();
    let ff_rect = [bl_x + 12.0, bl_y + 55.0, bl_w - 24.0, 17.0];
    let (ff_fill, ff_border, ff_col) = if hud.pc_is_droid {
        ([0.05, 0.16, 0.22, 0.94], cyan_bright, cyan_bright)
    } else {
        match hud.active_style {
            ActiveStyle::Force(_) => ([0.18, 0.10, 0.28, 0.92], violet, [0.84, 0.68, 1.0, 1.0]),
            ActiveStyle::Blaster(_) => ([0.18, 0.12, 0.04, 0.92], amber, amber),
            ActiveStyle::Unarmed(_) => ([0.06, 0.18, 0.14, 0.92], emerald, emerald),
            ActiveStyle::NonJediMelee(_) => ([0.14, 0.12, 0.08, 0.92], amber, text_hi),
            ActiveStyle::Lightsaber(_) => ([0.05, 0.16, 0.20, 0.92], cyan, cyan_bright),
        }
    };
    push_rect(over, ff_rect, ff_fill);
    push_border(over, ff_rect, 1.0, ff_border);
    let badge_line = if hud.pc_is_droid {
        hud.droid_chassis_title.clone()
    } else {
        format!("{}  |  {}", hud.class_badge, style_desc.name)
    };
    draw_text(text, over, font, &badge_line, ff_rect[0] + 6.0, ff_rect[1] + 3.2, 9.2, ff_col, 0.28);

    // 5. Legible Live Stats Strip (DEX / Dodge m / Speed x)
    let eff_dex = hud.stats.effective_dex();
    let dodge_m = hud.stats.dodge_distance_m();
    let spd_x = hud.stats.move_speed_mult();
    let stats_line = format!("DEX {}  |  DODGE {:.2}M  |  SPD {:.2}X  |  CRIT {:.1}X", eff_dex, dodge_m, spd_x, style_desc.crit_mult);
    let stats_col = if hud.stats.force_valor_s > 0.0 || hud.tech_stim_s > 0.0 {
        amber
    } else if hud.stats.force_speed_s > 0.0 {
        cyan_bright
    } else {
        text_mid
    };
    draw_text(text, over, font, &stats_line, bl_x + 12.0, bl_y + 76.0, 10.6, stats_col, 0.30);

    // Active Buff, Flurry Shred, Quick-Draw, Sniper Charge, Crit Momentum & Force/Tech pills floating above bottom-left panel!
    let mut buff_y = bl_y - 26.0;
    if hud.crit_momentum_flash_s > 0.0 {
        let br = [bl_x, buff_y, 248.0, 22.0];
        let f = (hud.crit_momentum_flash_s / 1.2).clamp(0.0, 1.0);
        push_rect(under, br, [0.24, 0.18, 0.04, 0.94]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], [1.0, 0.92, 0.30, 1.0]);
        push_border(over, br, 1.2, amber);
        draw_text(text, over, font, "CRIT MOMENTUM! (+6 FP)", br[0] + 8.0, br[1] + 4.5, 10.2, [1.0, 0.92, 0.34, 1.0], 0.35);
        buff_y -= 26.0;
    }
    if hud.flurry_shred_stacks > 0 {
        let br = [bl_x, buff_y, 252.0, 22.0];
        let f = (hud.flurry_shred_stacks as f32 / 8.0).clamp(0.0, 1.0);
        push_rect(under, br, [0.06, 0.18, 0.22, 0.92]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], cyan_bright);
        push_border(over, br, 1.1, cyan);
        let pct = hud.flurry_shred_stacks as i32 * 4;
        let lbl = format!("FLURRY SHRED X{} (+{}% DMG/POISE)", hud.flurry_shred_stacks, pct);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 9.8, cyan_bright, 0.30);
        buff_y -= 26.0;
    }
    if hud.quick_draw_s > 0.0 {
        let br = [bl_x, buff_y, 248.0, 22.0];
        let f = (hud.quick_draw_s / 1.5).clamp(0.0, 1.0);
        push_rect(under, br, [0.22, 0.14, 0.04, 0.92]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], amber);
        push_border(over, br, 1.2, amber);
        let lbl = format!("QUICK-DRAW +12% CRIT  {:.1}S", hud.quick_draw_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.2, [1.0, 0.88, 0.34, 1.0], 0.32);
        buff_y -= 26.0;
    }
    if hud.sniper_charge_frac > 0.02 {
        let br = [bl_x, buff_y, 248.0, 22.0];
        let f = hud.sniper_charge_frac.clamp(0.0, 1.0);
        let locked = f >= 0.99;
        push_rect(under, br, if locked { [0.28, 0.08, 0.08, 0.94] } else { [0.10, 0.12, 0.16, 0.92] });
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], if locked { crimson } else { amber });
        push_border(over, br, 1.2, if locked { crimson } else { amber });
        let lbl = if locked { "SNIPER LOCKED! RELEASE [Y]" } else { "CHARGING SNIPER SHOT..." };
        draw_text(text, over, font, lbl, br[0] + 8.0, br[1] + 4.5, 10.2, if locked { [1.0, 0.45, 0.45, 1.0] } else { amber }, 0.32);
        buff_y -= 26.0;
    }
    if hud.tech_stim_s > 0.0 {
        let br = [bl_x, buff_y, 252.0, 22.0];
        let f = (hud.tech_stim_s / 12.0).clamp(0.0, 1.0);
        push_rect(under, br, [0.16, 0.12, 0.04, 0.92]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], emerald);
        push_border(over, br, 1.1, emerald);
        let lbl = format!("HYPER-ADRENAL STIM +4/+18%  {:.1}S", hud.tech_stim_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 9.8, emerald, 0.30);
        buff_y -= 26.0;
    }
    if hud.perfect_parry_slowmo_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.perfect_parry_slowmo_s / 0.24).clamp(0.0, 1.0);
        push_rect(under, br, [0.20, 0.16, 0.04, 0.94]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], amber);
        push_border(over, br, 1.4, [1.0, 0.90, 0.42, 1.0]);
        draw_text(text, over, font, "PERFECT PARRY!  POISE BREAK", br[0] + 8.0, br[1] + 4.5, 10.5, [1.0, 0.92, 0.48, 1.0], 0.4);
        buff_y -= 26.0;
    }
    if hud.perfect_evade_slowmo_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.perfect_evade_slowmo_s / 0.38).clamp(0.0, 1.0);
        push_rect(under, br, [0.06, 0.18, 0.24, 0.92]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], cyan_bright);
        push_border(over, br, 1.2, cyan_bright);
        draw_text(text, over, font, "0.35X PERFECT EVADE FOCUS", br[0] + 8.0, br[1] + 4.5, 10.5, cyan_bright, 0.4);
        buff_y -= 26.0;
    }
    if hud.flank_advantage_s > 0.0 {
        let br = [bl_x, buff_y, 266.0, 22.0];
        let f = (hud.flank_advantage_s / 1.8).clamp(0.0, 1.0);
        push_rect(under, br, [0.22, 0.14, 0.04, 0.92]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], [1.0, 0.62, 0.18, 1.0]);
        push_border(over, br, 1.2, amber);
        let lbl = format!("FLANK ADVANTAGE +35% CRIT  {:.1}S", hud.flank_advantage_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.2, [1.0, 0.88, 0.32, 1.0], 0.35);
        buff_y -= 26.0;
    }
    if hud.stats.force_speed_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.stats.force_speed_s / hud.stats.force_speed_max_s.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, br, [0.04, 0.10, 0.15, 0.88]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], cyan_bright);
        push_border(over, br, 1.0, cyan);
        let tier_name = ForcePower::Speed.tier_name(hud.stats.effective_speed_tier());
        let lbl = format!("{}   {:.1}S", tier_name, hud.stats.force_speed_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.5, cyan_bright, 0.35);
        buff_y -= 26.0;
    }
    if hud.stats.force_valor_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.stats.force_valor_s / hud.stats.force_valor_max_s.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, br, [0.14, 0.11, 0.04, 0.88]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], amber);
        push_border(over, br, 1.0, amber);
        let tier_name = ForcePower::Valor.tier_name(hud.stats.effective_valor_tier());
        let lbl = format!("{} +{}   {:.1}S", tier_name, hud.stats.valor_bonus(), hud.stats.force_valor_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.5, amber, 0.35);
        buff_y -= 26.0;
    }
    if hud.stats.energy_res_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.stats.energy_res_s / 32.0).clamp(0.0, 1.0);
        push_rect(under, br, [0.06, 0.14, 0.10, 0.88]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], emerald);
        push_border(over, br, 1.0, emerald);
        let pct = if hud.stats.energy_res_tier >= 2 { 25 } else { 15 };
        let lbl = format!("ENERGY RES -{pct}%  {:.1}S", hud.stats.energy_res_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.2, emerald, 0.35);
        buff_y -= 26.0;
    }
    if hud.stats.force_res_s > 0.0 {
        let br = [bl_x, buff_y, 244.0, 22.0];
        let f = (hud.stats.force_res_s / 32.0).clamp(0.0, 1.0);
        push_rect(under, br, [0.12, 0.08, 0.22, 0.88]);
        push_rect(over, [br[0], br[1] + br[3] - 3.0, br[2] * f, 3.0], violet);
        push_border(over, br, 1.0, violet);
        let pct = if hud.stats.force_res_tier >= 2 { 65 } else { 35 };
        let lbl = format!("FORCE IMMUNITY {pct}%  {:.1}S", hud.stats.force_res_s);
        draw_text(text, over, font, &lbl, br[0] + 8.0, br[1] + 4.5, 10.2, violet, 0.35);
    }

    // 6. Dynamic 5-Slot Force Quickbar (Jedi) OR 4-Slot Droid Tech Bar OR Tactical Tech & Grenade Bar (Non-Jedi)!
    let slot_w = 85.5;
    let slot_gap = 5.3;
    let slot_y = bl_y + 116.0;
    let slot_btns = ["RB+X", "RB+Y", "RB+A", "RB+B"];

    if hud.pc_is_droid {
        let qb_header = if hud.rb_force_held { "DROID TECH ARMED" } else { "DROID TECH [RB / F2-F5]" };
        draw_text(
            text,
            over,
            font,
            qb_header,
            bl_x + 12.0,
            bl_y + 98.0,
            9.8,
            if hud.rb_force_held { cyan_bright } else { text_dim },
            0.35,
        );
        let od_lbl = if hud.droid_overdrive_s > 0.05 {
            format!("OVERDRIVE {:.1}S", hud.droid_overdrive_s)
        } else {
            "[LB/SHIFT] DEFLECTOR".to_string()
        };
        let odw = measure_text(font, &od_lbl, 9.6, 0.3);
        draw_text(
            text,
            over,
            font,
            &od_lbl,
            bl_x + bl_w - odw - 12.0,
            bl_y + 98.0,
            9.6,
            if hud.droid_overdrive_s > 0.05 { cyan_bright } else { emerald },
            0.3,
        );
        let droid_slots: [(&str, f32, [f32; 4]); 4] = [
            ("SHOCK ARM", 5.5, cyan_bright),
            ("FLAMER", 7.0, [1.0, 0.48, 0.18, 1.0]),
            ("E-SHIELD", 12.0, emerald),
            ("REPAIR", 10.0, amber),
        ];
        for (idx, &(short, max_cd, tint)) in droid_slots.iter().enumerate() {
            let btn = slot_btns[idx];
            let sx = bl_x + 12.0 + idx as f32 * (slot_w + slot_gap);
            let sr = [sx, slot_y, slot_w, 48.0];
            let cd = hud.droid_tech_cooldowns[idx];
            let cooling = cd > 0.05;
            let fill = if cooling {
                [0.04, 0.05, 0.08, 0.94]
            } else if hud.rb_force_held {
                [tint[0] * 0.28, tint[1] * 0.28, tint[2] * 0.30, 0.94]
            } else {
                obsidian_hi
            };
            let border = if cooling {
                [0.44, 0.34, 0.16, 0.65]
            } else if hud.rb_force_held {
                tint
            } else {
                border_dim
            };
            push_rect(over, sr, fill);
            push_border(over, sr, if hud.rb_force_held && !cooling { 1.6 } else { 1.0 }, border);
            if cooling {
                let cd_frac = (cd / max_cd.max(0.5)).clamp(0.0, 1.0);
                push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * cd_frac, 2.5], amber);
                draw_text(text, over, font, short, sx + 5.0, slot_y + 5.0, 9.2, text_dim, 0.22);
                let cd_txt = format!("CD {:.1}S", cd);
                let cdw = measure_text(font, &cd_txt, 11.8, 0.35);
                draw_text(text, over, font, &cd_txt, sx + (slot_w - cdw) * 0.5, slot_y + 20.0, 11.8, amber, 0.35);
            } else {
                draw_text(text, over, font, btn, sx + 5.0, slot_y + 4.0, 9.2, tint, 0.25);
                draw_text(text, over, font, short, sx + 5.0, slot_y + 20.0, 10.6, text_hi, 0.28);
            }
        }
    } else if hud.is_jedi {
        let qb_header = if hud.rb_force_held { "FORCE CAST READY" } else { "FORCE [RB / F2-F6]" };
        draw_text(
            text,
            over,
            font,
            qb_header,
            bl_x + 12.0,
            bl_y + 98.0,
            9.8,
            if hud.rb_force_held { cyan_bright } else { text_dim },
            0.35,
        );
        if let Some(slot4_pwr) = hud.force_slots[4] {
            let slot4_tier = if hud.build_context.campaign_synced {
                hud.build_context.known_power_tiers[slot4_pwr.index()].clamp(1, slot4_pwr.max_tier())
            } else {
                hud.stats.force_tiers.tier_of(slot4_pwr)
            };
            let slot4_cost = hud.stats.effective_fp_cost(slot4_pwr);
            let slot4_cd = hud.force_cooldowns[4];
            let heal_lbl = if slot4_cd > 0.05 {
                format!("[RB+LT] {} CD {:.1}S", slot4_pwr.hud_short_name(slot4_tier), slot4_cd)
            } else {
                format!("[RB+LT] {} {:.0}", slot4_pwr.hud_short_name(slot4_tier), slot4_cost)
            };
            let heal_w = measure_text(font, &heal_lbl, 9.8, 0.3);
            let heal_col = if slot4_cd > 0.05 {
                amber
            } else if hud.rb_force_held && hud.stats.fp >= slot4_cost {
                emerald
            } else if hud.stats.fp >= slot4_cost {
                [0.36, 0.74, 0.62, 0.92]
            } else {
                text_dim
            };
            draw_text(text, over, font, &heal_lbl, bl_x + bl_w - heal_w - 12.0, bl_y + 98.0, 9.8, heal_col, 0.3);
        }

        let gcd_frac_v = if hud.force_gcd_s > 0.02 && hud.force_gcd_max_s > 0.05 {
            (hud.force_gcd_s / hud.force_gcd_max_s).clamp(0.0, 1.0)
        } else {
            0.0
        };
        for idx in 0..4 {
            let btn = slot_btns[idx];
            let sx = bl_x + 12.0 + idx as f32 * (slot_w + slot_gap);
            let sr = [sx, slot_y, slot_w, 48.0];
            let Some(power) = hud.force_slots[idx] else {
                push_rect(over, sr, [0.024, 0.036, 0.048, 0.65]);
                push_border(over, sr, 0.8, [0.16, 0.24, 0.28, 0.38]);
                draw_text(text, over, font, btn, sx + 5.0, slot_y + 4.0, 9.0, text_dim, 0.22);
                let ew = measure_text(font, "---", 10.0, 0.3);
                draw_text(text, over, font, "---", sx + (slot_w - ew) * 0.5, slot_y + 20.0, 10.0, text_dim, 0.3);
                continue;
            };
            let tint = match power.alignment() {
                ForceAlignment::Light => cyan_bright,
                ForceAlignment::Universal => amber,
                ForceAlignment::Dark => [0.92, 0.34, 0.88, 1.0],
            };
            let tier = if hud.build_context.campaign_synced {
                hud.build_context.known_power_tiers[power.index()].clamp(1, power.max_tier())
            } else {
                hud.stats.force_tiers.tier_of(power)
            };
            let name = power.hud_short_name(tier);
            let cost = hud.stats.effective_fp_cost(power);
            let cd = hud.force_cooldowns[idx];
            let cooling = cd > 0.05;
            let affordable = hud.stats.fp >= cost && !cooling;
            let fill = if cooling {
                [0.04, 0.05, 0.08, 0.94]
            } else if hud.rb_force_held && affordable {
                [tint[0] * 0.28, tint[1] * 0.28, tint[2] * 0.32, 0.94]
            } else {
                obsidian_hi
            };
            let border = if cooling {
                [0.44, 0.34, 0.16, 0.65]
            } else if hud.rb_force_held && affordable {
                tint
            } else if tier >= 3 && affordable {
                [tint[0], tint[1], tint[2], 0.72]
            } else if affordable {
                border_dim
            } else {
                [0.24, 0.28, 0.34, 0.45]
            };
            push_rect(over, sr, fill);
            let sweep_frac = if cooling {
                let max_cd = hud.stats.force_power_cooldown_s(power, tier).max(hud.force_gcd_max_s).max(0.5);
                (cd / max_cd).clamp(0.0, 1.0).max(gcd_frac_v)
            } else {
                gcd_frac_v
            };
            if sweep_frac > 0.01 {
                let sh = 46.0 * sweep_frac;
                push_rect(over, [sx + 1.0, slot_y + 47.0 - sh, slot_w - 2.0, sh], [0.02, 0.04, 0.07, 0.62]);
                push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * sweep_frac, 2.5], amber);
            }
            push_border(over, sr, if hud.rb_force_held && affordable { 1.6 } else { 1.0 }, border);
            let tc = if affordable { text_hi } else { text_dim };
            let cost_txt = format!("{:.0}", cost);
            let cw = measure_text(font, &cost_txt, 9.5, 0.2);

            if cooling {
                draw_text(text, over, font, name, sx + 5.0, slot_y + 5.0, 9.5, text_dim, 0.25);
                draw_text(text, over, font, &cost_txt, sx + slot_w - cw - 5.0, slot_y + 5.0, 9.5, [0.32, 0.38, 0.44, 0.85], 0.2);
                let cd_txt = format!("CD {:.1}S", cd);
                let cdw = measure_text(font, &cd_txt, 12.0, 0.35);
                draw_text(text, over, font, &cd_txt, sx + (slot_w - cdw) * 0.5, slot_y + 19.0, 12.0, amber, 0.35);
            } else {
                draw_text(text, over, font, btn, sx + 5.0, slot_y + 4.0, 9.5, if affordable { tint } else { text_dim }, 0.25);
                draw_text(text, over, font, name, sx + 5.0, slot_y + 18.0, 11.2, tc, 0.3);
                draw_text(text, over, font, &cost_txt, sx + slot_w - cw - 5.0, slot_y + 4.0, 9.5, text_dim, 0.2);
            }

            for p_idx in 0..3u8 {
                let pip_x = sx + 6.0 + p_idx as f32 * 10.0;
                let lit = p_idx < tier;
                push_rect(
                    over,
                    [pip_x, slot_y + 39.0, 7.0, 3.5],
                    if lit {
                        if cooling { [tint[0] * 0.55, tint[1] * 0.55, tint[2] * 0.55, 0.75] } else { tint }
                    } else {
                        [0.18, 0.22, 0.28, 0.70]
                    },
                );
            }
        }
    } else {
        // Non-Jedi Tactical Tech & Grenade 5-Slot Quickbar (`RB + X/Y/A/B/LT` / `F2..F6`)!
        let qb_header = if hud.rb_force_held { "TECH GADGET READY" } else { "TECH [RB / F2-F6]" };
        draw_text(
            text,
            over,
            font,
            qb_header,
            bl_x + 12.0,
            bl_y + 98.0,
            9.8,
            if hud.rb_force_held { amber } else { text_dim },
            0.35,
        );
        let stim_cd = hud.tech_cooldowns[4];
        let stim_lbl = if stim_cd > 0.05 {
            format!("[RB+LT] STIM CD {:.1}S", stim_cd)
        } else {
            "[RB+LT] ADRENAL STIM".to_string()
        };
        let sw = measure_text(font, &stim_lbl, 9.8, 0.3);
        let scol = if stim_cd > 0.05 { amber } else { emerald };
        draw_text(text, over, font, &stim_lbl, bl_x + bl_w - sw - 12.0, bl_y + 98.0, 9.8, scol, 0.3);

        let tech_slots = [
            (TechGadgetKind::ThermalDetonator, "THERMAL", [1.0, 0.48, 0.20, 1.0]),
            (TechGadgetKind::ConcussionGrenade, "CONCUSS", amber),
            (TechGadgetKind::CryoBanGrenade, "CRYOBAN", cyan_bright),
            (TechGadgetKind::MandalorianEnergyShield, "SHIELD", emerald),
        ];
        for (idx, (kind, short, tint)) in tech_slots.iter().enumerate() {
            let btn = slot_btns[idx];
            let sx = bl_x + 12.0 + idx as f32 * (slot_w + slot_gap);
            let sr = [sx, slot_y, slot_w, 48.0];
            let cd = hud.tech_cooldowns[idx];
            let cooling = cd > 0.05;
            let fill = if cooling {
                [0.04, 0.05, 0.08, 0.94]
            } else if hud.rb_force_held {
                [tint[0] * 0.28, tint[1] * 0.28, tint[2] * 0.30, 0.94]
            } else {
                obsidian_hi
            };
            let border = if cooling {
                [0.44, 0.34, 0.16, 0.65]
            } else if hud.rb_force_held {
                *tint
            } else {
                border_dim
            };
            push_rect(over, sr, fill);
            push_border(over, sr, if hud.rb_force_held && !cooling { 1.6 } else { 1.0 }, border);
            if cooling {
                let cd_frac = (cd / kind.cooldown_s().max(0.5)).clamp(0.0, 1.0);
                push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * cd_frac, 2.5], amber);
                draw_text(text, over, font, short, sx + 5.0, slot_y + 5.0, 9.5, text_dim, 0.25);
                let cd_txt = format!("CD {:.1}S", cd);
                let cdw = measure_text(font, &cd_txt, 12.0, 0.35);
                draw_text(text, over, font, &cd_txt, sx + (slot_w - cdw) * 0.5, slot_y + 20.0, 12.0, amber, 0.35);
            } else {
                draw_text(text, over, font, btn, sx + 5.0, slot_y + 4.0, 9.5, *tint, 0.25);
                draw_text(text, over, font, short, sx + 5.0, slot_y + 20.0, 11.2, text_hi, 0.3);
            }
        }
    }

    // --- D. BOTTOM-RIGHT: Active Class + Single-Style Restriction Badge + Live Branching Combo Tracker ---
    // Offset cleanly left of the native KOTOR II party portrait column (bottom-right) so all 3 party portraits remain visible & clickable!
    let br_w = 408.0;
    let br_h = 170.0;
    let br_x = UI_W - br_w - 152.0;
    let br_y = UI_H - br_h - 28.0;
    let br_rect = [br_x, br_y, br_w, br_h];
    push_rect(under, br_rect, obsidian);
    push_border(
        under,
        br_rect,
        1.1,
        if hud.is_invulnerable || hud.guard_active { cyan_bright } else { border_dim },
    );
    push_corner_brackets(under, br_rect, 11.0, 2.0, if hud.guard_active { amber } else { cyan });

    // Style Header + Class/Weapon/Guard badge
    draw_text(text, over, font, &hud.style_header, br_x + 12.0, br_y + 7.0, 11.8, text_hi, 0.35);
    let sb_w = (measure_text(font, hud.saber_badge, 9.8, 0.32) + 12.0).max(70.0);
    let sb_rect = [br_x + br_w - sb_w - 10.0, br_y + 6.0, sb_w, 18.0];
    let sb_col = if hud.guard_active { amber } else if hud.saber_on { cyan_bright } else { text_dim };
    push_rect(
        over,
        sb_rect,
        if hud.guard_active {
            [0.32, 0.24, 0.08, 0.90]
        } else if hud.saber_on {
            [0.12, 0.28, 0.38, 0.85]
        } else {
            [0.08, 0.10, 0.14, 0.85]
        },
    );
    push_border(over, sb_rect, 1.0, sb_col);
    let sb_tw = measure_text(font, hud.saber_badge, 9.8, 0.32);
    draw_text(text, over, font, hud.saber_badge, sb_rect[0] + (sb_rect[2] - sb_tw) * 0.5, sb_rect[1] + 3.5, 9.8, sb_col, 0.32);

    // Active Single-Style Stats & Restriction Badge (exact Class & Form identity!)
    let style_mod_line = format!(
        "{:.2}X TEMPO | CRIT {:.1}X | DEF {:+}/{:+} | PARRY {:.0}MS",
        style_desc.tempo,
        style_desc.crit_mult,
        style_desc.def_1v1,
        style_desc.def_crowd,
        style_desc.base_parry_window_ms()
    );
    draw_text(text, over, font, &style_mod_line, br_x + 12.0, br_y + 26.0, 9.2, cyan, 0.26);
    let restrict_short: String = style_desc.restriction.to_ascii_uppercase().chars().take(54).collect();
    draw_text(text, over, font, &format!("LIMIT: {restrict_short}"), br_x + 12.0, br_y + 40.0, 8.2, amber, 0.20);

    // Divider line
    push_rect(over, [br_x + 12.0, br_y + 53.0, br_w - 24.0, 1.0], border_dim);

    // Active Move Name + I-Frames / Crit Ready / Hit Counter Pill
    let move_col = if hud.is_invulnerable {
        cyan_bright
    } else if hud.guard_active {
        amber
    } else if !hud.combo_path.is_empty() {
        amber
    } else {
        text_mid
    };
    draw_text(text, over, font, &hud.move_name.to_ascii_uppercase(), br_x + 12.0, br_y + 59.0, 12.6, move_col, 0.42);

    if hud.is_invulnerable {
        let ir = [br_x + br_w - 94.0, br_y + 58.0, 82.0, 19.0];
        push_rect(over, ir, [0.12, 0.36, 0.48, 0.90]);
        push_border(over, ir, 1.2, cyan_bright);
        draw_text(text, over, font, "I-FRAMES", ir[0] + 9.0, ir[1] + 4.0, 10.5, cyan_bright, 0.45);
    } else if hud.guaranteed_counter_crit {
        let cr = [br_x + br_w - 104.0, br_y + 58.0, 92.0, 19.0];
        push_rect(over, cr, [0.38, 0.28, 0.06, 0.92]);
        push_border(over, cr, 1.2, amber);
        draw_text(text, over, font, "CRIT READY!", cr[0] + 7.0, cr[1] + 4.0, 10.0, amber, 0.4);
    } else if hud.hit_counter > 0 {
        let ht = format!("{} HIT{}", hud.hit_counter, if hud.hit_counter == 1 { "" } else { "S" });
        let hw = measure_text(font, &ht, 11.0, 0.45);
        let hr = [br_x + br_w - hw - 24.0, br_y + 58.0, hw + 12.0, 19.0];
        push_rect(over, hr, [0.36, 0.24, 0.06, 0.85]);
        push_border(over, hr, 1.0, amber);
        draw_text(text, over, font, &ht, hr[0] + 6.0, hr[1] + 3.5, 11.0, amber, 0.45);
    }

    // Active Combo Path Tokens (`X - X - Y`) or Droid Controls Strip
    let path_str = if hud.pc_is_droid {
        "DROID:  [X] BLASTER  /  [Y] ION (+50% DROID)  /  [B] THRUSTER".to_string()
    } else if hud.weapon_kind.is_blaster() {
        "GUN-FU:  [X] SNAP/RAPID  /  [Y] BLAST/KATA  /  HOLD [Y] SNIPER".to_string()
    } else if hud.combo_path.is_empty() {
        "CHAIN:  [X] LIGHT  /  [Y] HEAVY  /  [LT] GUARD-PARRY".to_string()
    } else {
        format!("PATH:  {}", hud.combo_path)
    };
    let path_box = [br_x + 12.0, br_y + 82.0, br_w - 24.0, 22.0];
    push_rect(over, path_box, [0.06, 0.10, 0.15, 0.92]);
    push_border(over, path_box, 1.0, if hud.combo_path.is_empty() { border_dim } else { cyan });
    draw_text(
        text,
        over,
        font,
        &path_str,
        path_box[0] + 8.0,
        path_box[1] + 5.2,
        10.2,
        if hud.combo_path.is_empty() { text_dim } else { cyan_bright },
        0.30,
    );

    // Next Branch Hints (`[X] ...` and `[Y] ...`) + Arena mode merged right-aligned on bottom row
    let next_x = if hud.weapon_kind.is_blaster() { "RAPID SHOT" } else { hud.next_x_hint.unwrap_or("END") };
    let next_y = if hud.weapon_kind.is_blaster() { "POWER BLAST / SNIPER" } else { hud.next_y_hint.unwrap_or("END") };
    draw_text(text, over, font, &format!("[X] {}", next_x.to_ascii_uppercase()), br_x + 12.0, br_y + 111.0, 11.2, cyan, 0.32);
    draw_text(text, over, font, &format!("[Y] {}", next_y.to_ascii_uppercase()), br_x + 12.0, br_y + 134.0, 11.2, amber, 0.32);
    let diff_pct = (hud.combat_difficulty * 100.0).round() as i32;
    let state_txt = if hud.combat_mode && hud.retreating {
        format!("RETREAT (FREE CAM) | {diff_pct}%")
    } else if hud.combat_mode {
        format!("COMBAT MODE | {diff_pct}%")
    } else if hud.sparring_mode_label == "CAMPAIGN" {
        format!("CAMPAIGN | {diff_pct}%")
    } else if hud.sparring_mode_label == "TRAINING" {
        format!("TRAINING | {diff_pct}%")
    } else {
        format!("FREE ROAM | {diff_pct}%")
    };
    let aw = measure_text(font, &state_txt, 10.2, 0.32);
    let arena_col = if hud.combat_mode && hud.retreating {
        amber
    } else if hud.combat_mode {
        crimson
    } else {
        emerald
    };
    draw_text(text, over, font, &state_txt, br_x + br_w - aw - 12.0, br_y + 135.0, 10.2, arena_col, 0.32);

    // --- E. CRISP BOTTOM FOOTER STRIP (24 px, 0.62 alpha, 10.0 pt typography) ---
    let footer = "[R] EXIT COMBAT   [T/MMB] UNLOCK CAM   [F10] OPPONENT   [-/+] DIFFICULTY   [LB/V] STYLE WHEEL   [TAB] MENU (7. ARENA)";
    let fw = measure_text(font, footer, 9.8, 0.28);
    let fx = (UI_W - fw) * 0.5;
    push_rect(under, [0.0, UI_H - 24.0, UI_W, 24.0], [0.02, 0.03, 0.05, 0.64]);
    draw_text(text, over, font, footer, fx, UI_H - 17.0, 9.8, text_hi, 0.28);

    // --- E2. DIEGETIC INTERACT PROMPT (`[E / A]  USE  COMPUTER CONSOLE`) ---
    if let Some((verb, target_name)) = &hud.interact_prompt
        && !hud.player_dead
    {
        draw_interact_prompt(verb, target_name, hud.hud_clock_s, font, under, over, text);
    }

    // --- F. FULL-SCREEN DEFEAT OVERLAY (Player HP == 0!) ---
    if hud.player_dead {
        draw_player_defeat_overlay(hud, font, over, text);
    }
}

/// Renders a sleek, high-contrast KOTOR II-themed diegetic interact pill centered lower-middle
/// above the bottom HUD bar (`[E / A]  USE  COMPUTER CONSOLE`).
fn draw_interact_prompt(
    verb: &str,
    target_name: &str,
    clock_s: f32,
    font: Option<&FontAtlasData>,
    under: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let obsidian = [0.014, 0.044, 0.052, 0.88];
    let cyan = [0.18, 0.86, 0.76, 0.96];
    let cyan_bright = [0.38, 1.0, 0.90, 1.0];
    let amber = [0.98, 0.82, 0.34, 1.0];
    let text_hi = [0.92, 0.99, 0.97, 1.0];

    let key_txt = "[E / A]";
    let verb_up = verb.trim().to_ascii_uppercase();
    let target_up = target_name.trim().to_ascii_uppercase();
    let kw = measure_text(font, key_txt, 11.4, 0.42);
    let vw = measure_text(font, &verb_up, 11.4, 0.42);
    let tw = measure_text(font, &target_up, 12.0, 0.45);
    let pill_w = (kw + vw + tw + 56.0).clamp(196.0, 480.0);
    let pill_h = 32.0;
    let px = (UI_W - pill_w) * 0.5;
    let py = UI_H - 134.0;
    let rect = [px, py, pill_w, pill_h];

    let pulse = 0.82 + 0.18 * (clock_s * 3.8).sin();
    let border_col = [cyan[0], cyan[1], cyan[2], 0.85 * pulse];
    push_rect(under, rect, obsidian);
    push_border(under, rect, 1.3, border_col);
    push_corner_brackets(under, rect, 8.0, 1.8, cyan_bright);

    // Key badge pill (`[E / A]`)
    let key_box = [px + 8.0, py + 5.0, kw + 12.0, pill_h - 10.0];
    push_rect(over, key_box, [0.08, 0.24, 0.26, 0.92]);
    push_border(over, key_box, 1.0, cyan_bright);
    draw_text(text, over, font, key_txt, key_box[0] + 6.0, key_box[1] + 5.2, 11.4, cyan_bright, 0.42);

    let verb_x = key_box[0] + key_box[2] + 10.0;
    draw_text(text, over, font, &verb_up, verb_x, py + 10.0, 11.4, amber, 0.42);

    let target_x = verb_x + vw + 10.0;
    draw_text(text, over, font, &target_up, target_x, py + 9.6, 12.0, text_hi, 0.45);
}

/// Draws all 3D world-space perspective combat VFX (fire pools, Force waves, scorch marks,
/// Force lightning bolts, molten particle fireballs, contact spark bursts, embers, and telegraphs).
#[allow(clippy::too_many_arguments)]
fn draw_world_vfx_layer(
    hud: &HudSnapshot,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    under: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    draw_world_fire_pools(&hud.fire_pools, hud.hud_clock_s, camera, aspect, under);
    draw_world_jump_slam_telegraphs(&hud.jump_slam_targets, hud.hud_clock_s, camera, aspect, under);
    draw_world_force_waves(&hud.force_waves, camera, aspect, under);
    draw_world_scorch_marks(&hud.scorch_marks, camera, aspect, under);
    draw_world_force_bolts(&hud.force_bolts, camera, aspect, under);
    draw_world_blaster_bolts(&hud.blaster_bolts, camera, aspect, under);
    draw_world_fireballs(&hud.fireballs, hud.hud_clock_s, camera, aspect, under);
    draw_world_impact_bursts(&hud.impact_bursts, camera, aspect, under);
    draw_world_gore_particles(&hud.gore_particles, camera, aspect, under);
    let use_pad = hud.pad_connected && !hud.keyboard_active;
    draw_enemy_telegraph_glows(&hud.telegraphs, use_pad, camera, aspect, font, over, text);
}

/// Crisp screen-edge golden-cyan highlight pulse on Perfect Parry (and electric cyan pulse on Perfect Evade).
fn draw_parry_evade_edge_flash(hud: &HudSnapshot, over: &mut Vec<UiVertex>) {
    if hud.perfect_parry_slowmo_s > 0.0 {
        let f = (hud.perfect_parry_slowmo_s / 0.24).clamp(0.0, 1.0);
        let edge_gold = [1.0, 0.86, 0.34, 0.48 * f];
        let edge_cyan = [0.35, 0.98, 0.90, 0.32 * f];
        let t = 8.0 * f + 3.0;
        push_rect(over, [0.0, 0.0, UI_W, t], edge_gold);
        push_rect(over, [0.0, UI_H - t, UI_W, t], edge_gold);
        push_rect(over, [0.0, t, t, UI_H - 2.0 * t], edge_cyan);
        push_rect(over, [UI_W - t, t, t, UI_H - 2.0 * t], edge_cyan);
    } else if hud.perfect_evade_slowmo_s > 0.0 {
        let f = (hud.perfect_evade_slowmo_s / 0.38).clamp(0.0, 1.0);
        let edge_cyan = [0.24, 0.92, 0.98, 0.30 * f];
        let t = 5.0 * f + 2.0;
        push_rect(over, [0.0, 0.0, UI_W, t], edge_cyan);
        push_rect(over, [0.0, UI_H - t, UI_W, t], edge_cyan);
        push_rect(over, [0.0, t, t, UI_H - 2.0 * t], edge_cyan);
        push_rect(over, [UI_W - t, t, t, UI_H - 2.0 * t], edge_cyan);
    }
}

/// Authoritative gate controlling whether legacy `HudSnapshot::popups` floating damage numbers
/// should draw: strictly `false` when floating damage numbers are disabled OR when universal
/// `damage_number_pool` is enabled (preventing both double-draw and post-expiry ghost pop-in).
#[inline]
pub(crate) const fn should_draw_legacy_floating_popups(
    floating_enabled: bool,
    damage_pool_enabled: bool,
) -> bool {
    floating_enabled && !damage_pool_enabled
}

/// Crisp minimal staggered world-space floating damage numbers (numeric popups with 8-way black outline).
#[cfg(test)]
pub(crate) fn minimal_floating_popup_vertex_counts(
    hud: &HudSnapshot,
    camera: &Camera,
    aspect: f32,
) -> (usize, usize) {
    let mut overlay = Vec::new();
    let mut text = Vec::new();
    draw_minimal_floating_popups(hud, camera, aspect, None, &mut overlay, &mut text);
    (overlay.len(), text.len())
}

fn draw_minimal_floating_popups(
    hud: &HudSnapshot,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    if !should_draw_legacy_floating_popups(
        hud.floating_damage_numbers_enabled,
        hud.damage_number_pool.is_enabled(),
    ) {
        return;
    }
    let mut projected_popups: Vec<(usize, f32, f32, f32, f32)> = Vec::new();
    for (idx, p) in hud.popups.iter().enumerate().rev() {
        let trimmed = p.text.trim();
        let is_numeric = !trimmed.is_empty()
            && (trimmed.starts_with('-') || trimmed.starts_with('+') || trimmed.as_bytes()[0].is_ascii_digit())
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'!'));
        if !is_numeric {
            continue;
        }
        let t = (p.age_s / p.lifetime_s.max(0.1)).clamp(0.0, 1.0);
        let lift = Vec3::Z * (0.34 + t * 0.26);
        if let Some((sx, sy)) = project_world_to_virtual(p.world_pos + lift, camera, aspect)
            && (36.0..=(UI_W - 36.0)).contains(&sx)
            && (40.0..=(UI_H - 40.0)).contains(&sy)
        {
            let h = if p.is_crit { 21.0 } else if p.is_heavy { 18.0 } else { 16.0 };
            let tw = measure_text(font, trimmed, h, 0.55);
            projected_popups.push((idx, sx, sy.min(226.0), tw, p.age_s));
            if projected_popups.len() >= 5 {
                break;
            }
        }
    }
    projected_popups.reverse();
    for (idx, sx, sy) in stagger_popup_screen_positions(&projected_popups) {
        let p = &hud.popups[idx];
        let alpha = popup_alpha(p.age_s, p.lifetime_s);
        let h = if p.is_crit { 21.0 } else if p.is_heavy { 18.0 } else { 16.0 };
        let rgb = popup_color_rgb_ex(&p.text, p.is_crit, p.is_force, p.is_heavy);
        let col = [rgb[0], rgb[1], rgb[2], alpha];
        let tw = measure_text(font, &p.text, h, 0.55);
        let x0 = sx - tw * 0.5;
        let outline = [0.0, 0.0, 0.0, (alpha * 0.96).clamp(0.0, 0.96)];
        for (ox, oy) in [
            (-1.8, 0.0),
            (1.8, 0.0),
            (0.0, -1.8),
            (0.0, 1.8),
            (-1.3, -1.3),
            (1.3, -1.3),
            (-1.3, 1.3),
            (1.3, 1.3),
        ] {
            draw_text(text, over, font, &p.text, x0 + ox, sy + oy, h, outline, 0.55);
        }
        draw_text(text, over, font, &p.text, x0, sy, h, col, 0.55);
    }
}

/// Seamless Vanilla-HUD-Integrated Mode (`hud.vanilla_hud_integrated == true`):
/// Zero overlap with vanilla KOTOR II minimap (top-left), RPG menus (top-right), party portraits &
/// vitals (bottom-right), or `CSWGuiBarkBubble` (top-center)!
#[allow(clippy::too_many_arguments)]
fn build_vanilla_integrated_hud(
    hud: &HudSnapshot,
    show_banner: bool,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    icon_atlas: Option<&KotorIconAtlas>,
    align_loaded: [bool; 3],
    undivided_tier: u8,
    under: &mut Vec<UiVertex>,
    icons: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    align_icons: &mut [Vec<UiVertex>; 3],
    text: &mut Vec<UiVertex>,
) {
    let kotor_bg = [0.03, 0.08, 0.10, 0.86];
    let kotor_border = [0.16, 0.68, 0.72, 0.92];
    let cyan_bright = [0.34, 0.98, 0.92, 1.0];
    let crimson = [0.90, 0.22, 0.22, 0.96];
    let crimson_dim = [0.34, 0.08, 0.10, 0.84];
    let emerald = [0.22, 0.90, 0.66, 0.96];
    let amber = [0.96, 0.80, 0.32, 0.98];
    let violet = [0.68, 0.82, 1.0, 0.98];
    let text_hi = [0.90, 0.99, 0.97, 0.98];
    let text_mid = [0.58, 0.88, 0.84, 0.92];

    draw_parry_evade_edge_flash(hud, over);

    // Check if a top-center bark bubble is active (either vanilla `CSWGuiBarkBubble` or fallback `barkbubble_p`)
    // so the compact Enemy Lock / Boss HP Bar shifts down to `y = 74..106` and NEVER collides!
    let top_bark_active = hud
        .boss_scream_bark
        .as_ref()
        .is_some_and(|(line, rem)| *rem > 0.01 && !line.trim().is_empty());

    if show_banner && top_bark_active && !hud.use_vanilla_bark_overlay {
        draw_boss_scream_bark(hud, 14.0, font, over, text);
    }

    // 1. TOP-CENTER: Compact Enemy Lock / Boss HP Bar (`y = 74..106` with top bark, `y = 18..50` without)
    if let Some(enemy) = &hud.enemy {
        let box_w = 324.0;
        let box_x = (UI_W - box_w) * 0.5;
        let box_y = if top_bark_active { 74.0 } else { 18.0 };
        let box_h = 32.0;
        let rect = [box_x, box_y, box_w, box_h];
        let flash_on = (hud.hud_clock_s * 10.0).sin() >= 0.0;
        let border = if enemy.is_unblockable_telegraph && flash_on {
            [1.0, 0.24, 0.22, 0.98]
        } else if enemy.is_parryable_telegraph && flash_on {
            [1.0, 0.88, 0.22, 0.98]
        } else if enemy.is_guard_broken {
            amber
        } else if enemy.locked {
            cyan_bright
        } else {
            kotor_border
        };
        push_chamfered_rect(under, rect, 5.0, kotor_bg);
        push_chamfered_border(
            under,
            rect,
            5.0,
            if enemy.is_unblockable_telegraph || enemy.is_parryable_telegraph { 1.6 } else { 1.1 },
            border,
        );

        let name_str = truncate_text_to_width(font, &enemy.name, 9.6, 0.30, box_w - 110.0);
        draw_text(text, over, font, &name_str, box_x + 10.0, box_y + 3.5, 9.6, text_hi, 0.30);

        let use_pad_prompts = hud.pad_connected && !hud.keyboard_active;
        let right_tag = if enemy.is_unblockable_telegraph {
            if use_pad_prompts { "EVADE [B]".to_string() } else { "EVADE [SPC]".to_string() }
        } else if enemy.is_guard_broken {
            "POISE BROKEN".to_string()
        } else if enemy.is_boss {
            format!("BOSS {}/{}", enemy.hp.max(0), enemy.max_hp)
        } else {
            format!("{}/{}", enemy.hp.max(0), enemy.max_hp)
        };
        let rt_col = if enemy.is_unblockable_telegraph {
            [1.0, 0.36, 0.32, 1.0]
        } else if enemy.is_guard_broken {
            amber
        } else {
            text_mid
        };
        let rtw = measure_text(font, &right_tag, 8.6, 0.25);
        draw_text(text, over, font, &right_tag, box_x + box_w - rtw - 10.0, box_y + 4.2, 8.6, rt_col, 0.25);

        // HP bar
        let hp_bar = [box_x + 10.0, box_y + 16.5, box_w - 20.0, 7.0];
        let hp_frac = (enemy.hp.max(0) as f32 / enemy.max_hp.max(1) as f32).clamp(0.0, 1.0);
        push_rect(under, hp_bar, crimson_dim);
        if hp_frac > 0.0 {
            push_rect(over, [hp_bar[0], hp_bar[1], hp_bar[2] * hp_frac, hp_bar[3]], crimson);
        }

        // Guard / Poise hairline bar
        let g_bar = [box_x + 10.0, box_y + 25.5, box_w - 20.0, 3.5];
        let g_frac = (enemy.guard.max(0.0) / enemy.max_guard.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, g_bar, [0.10, 0.09, 0.05, 0.88]);
        if g_frac > 0.0 && !enemy.is_guard_broken {
            let g_col = if enemy.is_blocking { cyan_bright } else { amber };
            push_rect(over, [g_bar[0], g_bar[1], g_bar[2] * g_frac, g_bar[3]], g_col);
        } else if enemy.is_guard_broken && flash_on {
            push_rect(over, g_bar, crimson);
        }

        // World-space KOTOR II 4-quadrant translucent targeting reticle
        if (enemy.locked || (hud.combat_mode && enemy.hp > 0))
            && let Some((sx, sy)) = project_world_to_virtual(enemy.world_anchor, camera, aspect)
        {
            draw_kotor_target_reticle(over, (sx, sy), enemy, hud.combat_mode, hud.hud_clock_s);
        }
    }

    // Transient form-switch / Force power / alignment gain banner (cleanly below enemy bar / bark)
    if show_banner
        && let Some((msg, alpha)) = &hud.banner
        && *alpha > 0.02
    {
        let a = alpha.clamp(0.0, 1.0);
        let align_kind = AlignmentGainKind::infer_from_banner_text_with_undivided(msg, undivided_tier);
        let icon_pad = if align_kind.is_some() { 26.0 } else { 0.0 };
        let tw = measure_text(font, msg, 11.4, 0.45);
        let bw = (tw + 28.0 + icon_pad).max(170.0);
        let bx = (UI_W - bw) * 0.5;
        let by = if hud.enemy.is_some() {
            if top_bark_active { 112.0 } else { 56.0 }
        } else if top_bark_active {
            60.0
        } else {
            22.0
        };
        let bh = if align_kind.is_some() { 28.0 } else { 22.0 };
        let (bg_col, border_col) = match align_kind {
            Some(k) => {
                let bg = k.card_bg_rgba();
                let ac = k.accent_rgba();
                ([bg[0], bg[1], bg[2], bg[3] * a], [ac[0], ac[1], ac[2], 0.92 * a])
            }
            None => ([0.03, 0.08, 0.10, 0.80 * a], [kotor_border[0], kotor_border[1], kotor_border[2], 0.85 * a]),
        };
        push_chamfered_rect(over, [bx, by, bw, bh], 4.0, bg_col);
        push_chamfered_border(over, [bx, by, bw, bh], 4.0, 1.1, border_col);
        if let Some(k) = align_kind {
            draw_alignment_icon_or_fallback(
                k,
                [bx + 7.0, by + 3.0, 22.0, 22.0],
                a,
                align_loaded[k.index()],
                over,
                &mut align_icons[k.index()],
            );
        }
        draw_text(
            text,
            over,
            font,
            msg,
            bx + icon_pad * 0.5 + (bw - tw) * 0.5,
            by + (bh - 11.4) * 0.5,
            11.4,
            [text_hi[0], text_hi[1], text_hi[2], a],
            0.45,
        );
    }

    // 2. FLOATING COMBAT POPUPS
    draw_minimal_floating_popups(hud, camera, aspect, font, over, text);

    // 3. BOTTOM-LEFT: Streamlined KOTOR II-Styled 8-Slot Action Bar (hidden while Radial Wheel is open!)
    if show_banner && hud.action_bar.visible && !hud.action_bar.slots.is_empty() {
        draw_action_bar(hud, font, icon_atlas, under, icons, over, text);
    }

    // 4. BOTTOM-CENTER (ACTIVE COMBAT OR HOT BLASTER): Ultra-Slim Posture / Blaster Heat Strip
    //    (`x = 519..761`, `242 x 28 px`, `y = 680..708` — zero tutorial clutter, zero vanilla queue clash!)
    let show_blaster_heat_strip =
        hud.weapon_kind.is_blaster() && !hud.pc_is_droid && (hud.blaster_heat_frac > 0.01 || hud.blaster_overheated);
    let in_active_combat = hud.combat_mode || hud.enemy.is_some() || show_blaster_heat_strip;
    if in_active_combat && show_banner {
        let pw = 242.0;
        let px = (UI_W - pw) * 0.5;
        let py = 680.0;
        let ph = 28.0;
        let pill = [px, py, pw, ph];

        let style_accent = if hud.pc_is_droid {
            cyan_bright
        } else {
            match hud.active_style {
                ActiveStyle::Force(_) => violet,
                ActiveStyle::Blaster(_) => amber,
                ActiveStyle::Unarmed(_) => emerald,
                ActiveStyle::NonJediMelee(_) => amber,
                ActiveStyle::Lightsaber(_) => cyan_bright,
            }
        };
        let flash_p = (hud.hud_clock_s * 10.0).sin() >= 0.0;
        let is_blaster_heat = hud.weapon_kind.is_blaster() && !hud.pc_is_droid;
        let pill_border = if (hud.posture_guard_broken || (is_blaster_heat && hud.blaster_overheated)) && flash_p {
            crimson
        } else if is_blaster_heat && hud.blaster_heat_frac >= 0.70 {
            [1.0, 0.44, 0.14, 0.98]
        } else if hud.guard_active {
            amber
        } else {
            kotor_border
        };

        push_chamfered_rect(under, pill, 4.5, kotor_bg);
        push_chamfered_border(under, pill, 4.5, 1.1, pill_border);
        push_rect(over, [px + 2.0, py + 5.0, 2.5, ph - 10.0], style_accent);

        // Row 1: Compact Style / Lightsaber Form + Force Form OR Blaster Heat Readout / Hit Counter
        let primary_style = if hud.pc_is_droid {
            hud.droid_chassis_title.as_str()
        } else {
            hud.style_header.as_str()
        };
        let has_force_form = !hud.active_force_form_label.trim().is_empty();
        if is_blaster_heat {
            let left_lbl = truncate_text_to_width(font, primary_style, 8.4, 0.20, pw - 92.0);
            draw_text(text, over, font, &left_lbl, px + 9.0, py + 3.5, 8.4, style_accent, 0.20);
            let (rt_lbl, rt_col) = if hud.blaster_overheated {
                (format!("VENT {:.1}S", hud.blaster_vent_s.max(0.0)), [1.0, 0.36, 0.28, 1.0])
            } else if hud.blaster_heat_frac >= 0.70 {
                (format!("HOT {:.0}%", hud.blaster_heat_frac * 100.0), [1.0, 0.56, 0.16, 1.0])
            } else {
                (format!("HEAT {:.0}%", hud.blaster_heat_frac * 100.0), text_mid)
            };
            let rw = measure_text(font, &rt_lbl, 8.2, 0.22);
            draw_text(text, over, font, &rt_lbl, px + pw - rw - 9.0, py + 3.5, 8.2, rt_col, 0.22);
        } else if has_force_form {
            let max_left = 114.0;
            let left_lbl = truncate_text_to_width(font, primary_style, 8.4, 0.20, max_left);
            draw_text(text, over, font, &left_lbl, px + 9.0, py + 3.5, 8.4, style_accent, 0.20);

            let sep_x = px + 126.0;
            push_rect(over, [sep_x, py + 4.0, 1.0, 9.0], [0.16, 0.68, 0.72, 0.50]);

            let ff_up = hud.active_force_form_label.trim().to_ascii_uppercase();
            let ff_lbl = truncate_text_to_width(font, &ff_up, 8.4, 0.20, pw - 138.0);
            let ffw = measure_text(font, &ff_lbl, 8.4, 0.20);
            draw_text(text, over, font, &ff_lbl, px + pw - ffw - 9.0, py + 3.5, 8.4, violet, 0.20);
        } else {
            let left_lbl = truncate_text_to_width(font, primary_style, 8.8, 0.22, pw - 68.0);
            draw_text(text, over, font, &left_lbl, px + 9.0, py + 3.5, 8.8, style_accent, 0.22);
            if hud.hit_counter >= 2 {
                let ht = format!("{} HIT", hud.hit_counter);
                let hw = measure_text(font, &ht, 8.4, 0.26);
                draw_text(text, over, font, &ht, px + pw - hw - 9.0, py + 3.5, 8.4, amber, 0.26);
            } else if hud.guard_active {
                let gl = "GUARD";
                let gw = measure_text(font, gl, 8.2, 0.24);
                draw_text(text, over, font, gl, px + pw - gw - 9.0, py + 3.5, 8.2, amber, 0.24);
            }
        }

        // Row 2: Compact Blaster Thermal Heat Bar (when holding blaster) OR Posture / Guard Bar (melee/saber)
        let p_bar = [px + 9.0, py + 16.5, pw - 18.0, 6.5];
        if is_blaster_heat {
            let h_frac = hud.blaster_heat_frac.clamp(0.0, 1.0);
            let h_fill = if hud.blaster_overheated {
                if flash_p { crimson } else { [0.68, 0.14, 0.10, 0.95] }
            } else if h_frac >= 0.70 {
                if flash_p { [1.0, 0.34, 0.10, 0.98] } else { [0.96, 0.56, 0.12, 0.96] }
            } else if h_frac >= 0.45 {
                amber
            } else {
                cyan_bright
            };
            push_rect(under, p_bar, [0.05, 0.10, 0.11, 0.92]);
            if h_frac > 0.0 {
                push_rect(over, [p_bar[0], p_bar[1], p_bar[2] * h_frac, p_bar[3]], h_fill);
            }
            // 70% thermal bloom warning notch
            push_rect(over, [p_bar[0] + p_bar[2] * 0.70, p_bar[1], 1.2, p_bar[3]], [1.0, 0.88, 0.42, 0.72]);
            push_border(
                over,
                p_bar,
                0.85,
                if hud.blaster_overheated {
                    crimson
                } else if h_frac >= 0.70 {
                    [1.0, 0.44, 0.14, 0.92]
                } else {
                    [0.18, 0.64, 0.66, 0.68]
                },
            );
            if hud.blaster_overheated {
                let ov = "OVERHEATED";
                let ovw = measure_text(font, ov, 6.6, 0.22);
                draw_text(text, over, font, ov, px + (pw - ovw) * 0.5, p_bar[1] - 0.3, 6.6, text_hi, 0.22);
            }
        } else {
            let p_frac = (hud.posture.max(0.0) / hud.max_posture.max(1.0)).clamp(0.0, 1.0);
            let p_fill = if hud.posture_guard_broken {
                if flash_p { crimson } else { [0.55, 0.10, 0.12, 0.92] }
            } else if hud.guard_active {
                cyan_bright
            } else if p_frac < 0.28 {
                [0.96, 0.44, 0.16, 0.96]
            } else {
                amber
            };
            push_rect(under, p_bar, [0.05, 0.10, 0.11, 0.92]);
            if hud.posture_guard_broken {
                push_rect(over, p_bar, p_fill);
            } else if p_frac > 0.0 {
                push_rect(over, [p_bar[0], p_bar[1], p_bar[2] * p_frac, p_bar[3]], p_fill);
            }
            push_border(
                over,
                p_bar,
                0.85,
                if hud.posture_guard_broken {
                    crimson
                } else if hud.guard_active {
                    cyan_bright
                } else {
                    [0.18, 0.64, 0.66, 0.68]
                },
            );
            if hud.posture_guard_broken {
                let gb = "GUARD BROKEN";
                let gbw = measure_text(font, gb, 6.8, 0.22);
                draw_text(text, over, font, gb, px + (pw - gbw) * 0.5, p_bar[1] - 0.2, 6.8, text_hi, 0.22);
            }
        }

        // Compact active combat micro-badges tucked cleanly above the strip (`y = 659..675`)
        let mut bx_pill = px;
        let by_pill = py - 20.0;
        if hud.perfect_parry_slowmo_s > 0.0 {
            let f = (hud.perfect_parry_slowmo_s / 0.24).clamp(0.0, 1.0);
            let pr = [bx_pill, by_pill, 96.0, 16.0];
            push_chamfered_rect(under, pr, 3.0, [0.22, 0.16, 0.04, 0.92]);
            push_rect(over, [pr[0] + 2.0, pr[1] + pr[3] - 2.0, (pr[2] - 4.0) * f, 2.0], [1.0, 0.90, 0.42, 1.0]);
            push_chamfered_border(over, pr, 3.0, 0.85, amber);
            draw_text(text, over, font, "PERFECT PARRY", pr[0] + 6.0, pr[1] + 3.2, 7.8, [1.0, 0.92, 0.48, 1.0], 0.22);
            bx_pill += 101.0;
        }
        if hud.stats.force_speed_s > 0.0 && bx_pill + 52.0 <= px + pw {
            let f = (hud.stats.force_speed_s / hud.stats.force_speed_max_s.max(1.0)).clamp(0.0, 1.0);
            let pr = [bx_pill, by_pill, 52.0, 16.0];
            push_chamfered_rect(under, pr, 3.0, [0.03, 0.10, 0.14, 0.86]);
            push_rect(over, [pr[0] + 2.0, pr[1] + pr[3] - 2.0, (pr[2] - 4.0) * f, 2.0], cyan_bright);
            draw_text(text, over, font, "SPEED", pr[0] + 6.0, pr[1] + 3.2, 7.8, cyan_bright, 0.22);
            bx_pill += 57.0;
        }
        if hud.stats.force_valor_s > 0.0 && bx_pill + 52.0 <= px + pw {
            let f = (hud.stats.force_valor_s / hud.stats.force_valor_max_s.max(1.0)).clamp(0.0, 1.0);
            let pr = [bx_pill, by_pill, 52.0, 16.0];
            push_chamfered_rect(under, pr, 3.0, [0.14, 0.10, 0.04, 0.86]);
            push_rect(over, [pr[0] + 2.0, pr[1] + pr[3] - 2.0, (pr[2] - 4.0) * f, 2.0], amber);
            draw_text(text, over, font, "VALOR", pr[0] + 6.0, pr[1] + 3.2, 7.8, amber, 0.22);
            bx_pill += 57.0;
        }
        if has_force_form && hud.hit_counter >= 3 && bx_pill + 48.0 <= px + pw {
            let ht = format!("{} HIT", hud.hit_counter);
            let hw = measure_text(font, &ht, 8.0, 0.24);
            let pr = [px + pw - hw - 12.0, by_pill, hw + 12.0, 16.0];
            push_chamfered_rect(under, pr, 3.0, [0.16, 0.12, 0.04, 0.88]);
            push_chamfered_border(over, pr, 3.0, 0.85, amber);
            draw_text(text, over, font, &ht, pr[0] + 6.0, pr[1] + 3.2, 8.0, amber, 0.24);
        }
    }

    // 4. STANDALONE ARENA FALLBACK VITALS (ONLY when `PlayUi` vanilla party portraits are NOT present!)
    if !hud.use_vanilla_bark_overlay {
        let vw = 224.0;
        let vh = 56.0;
        let vx = UI_W - vw - 12.0;
        let vy = UI_H - vh - 12.0;
        let vrect = [vx, vy, vw, vh];
        push_chamfered_rect(under, vrect, 5.0, kotor_bg);
        push_chamfered_border(under, vrect, 5.0, 1.1, kotor_border);

        let hp_frac = (hud.stats.hp.max(0.0) / hud.stats.max_hp.max(1.0)).clamp(0.0, 1.0);
        let fp_frac = (hud.stats.fp.max(0.0) / hud.stats.max_fp.max(1.0)).clamp(0.0, 1.0);

        let hp_lbl = format!(
            "VIT {}/{}",
            hud.stats.hp.max(0.0).round() as i32,
            hud.stats.max_hp.max(1.0).round() as i32
        );
        draw_text(text, over, font, &hp_lbl, vx + 10.0, vy + 5.0, 8.4, emerald, 0.25);
        let hp_bar = [vx + 10.0, vy + 18.0, vw - 20.0, 7.0];
        push_rect(under, hp_bar, [0.06, 0.20, 0.16, 0.86]);
        if hp_frac > 0.0 {
            push_rect(over, [hp_bar[0], hp_bar[1], hp_bar[2] * hp_frac, hp_bar[3]], emerald);
        }

        let fp_lbl = format!(
            "FRC {}/{}",
            hud.stats.fp.max(0.0).round() as i32,
            hud.stats.max_fp.max(1.0).round() as i32
        );
        draw_text(text, over, font, &fp_lbl, vx + 10.0, vy + 30.0, 8.4, violet, 0.25);
        let fp_bar = [vx + 10.0, vy + 43.0, vw - 20.0, 6.5];
        push_rect(under, fp_bar, [0.08, 0.14, 0.26, 0.86]);
        if fp_frac > 0.0 {
            push_rect(over, [fp_bar[0], fp_bar[1], fp_bar[2] * fp_frac, fp_bar[3]], [0.32, 0.68, 0.98, 0.96]);
        }
    }
}

/// Resolves the authentic 2004 KOTOR II texture UV rect for an 8-slot action-bar entry,
/// preferring exact `slot.icon_resref` lookup with clean `icon_key` and category fallbacks.
fn resolve_action_slot_icon_uv(atlas: &KotorIconAtlas, slot: &ActionBarSlotSnap) -> Option<[f32; 4]> {
    let direct = slot.icon_resref.trim().to_ascii_lowercase();
    if !direct.is_empty()
        && let Some(&uv) = atlas.uv_rects.get(&direct)
    {
        return Some(uv);
    }

    let key = slot.icon_key.to_ascii_lowercase();
    let fallback_resref: &str = if key.contains("antidote") {
        "ii_medeqpmnt_004"
    } else if key.contains("stim") {
        "ii_adrnaline_001"
    } else if key.contains("repair") || key.contains("kit") {
        "ii_drdrepeqp_001"
    } else if key.contains("implant") {
        if key.ends_with('2') {
            "ii_implant2_001"
        } else if key.ends_with('3') {
            "ii_implant3_001"
        } else if key.ends_with('4') {
            "ii_implant3_004"
        } else {
            "ii_implant1_001"
        }
    } else if key.contains("grenade") {
        if key.contains("ion") {
            "iw_iongren_001"
        } else if key.contains("therm") {
            "iw_thermdet_001"
        } else if key.contains("cryo") {
            "iw_cryobgren_001"
        } else if key.contains("plasma") || key.contains("fire") {
            "iw_firegren_001"
        } else if key.contains("sonic") {
            "iw_sonicgren_001"
        } else if key.contains("poison") {
            "iw_poisngren_001"
        } else if key.contains("adhes") {
            "iw_adhsvgren_001"
        } else if key.contains("flash") {
            "iw_flashgren_001"
        } else if key.contains("stun") {
            "iw_stungren_001"
        } else {
            "iw_fraggren_001"
        }
    } else if key.contains("mine") || key.contains("trap") {
        "ii_trapkit_001"
    } else if key == "med" || key.contains("medpac") || key.contains("medical") {
        "ii_medeqpmnt_001"
    } else if key.contains("speed") {
        "ip_masterspeed"
    } else if key.contains("heal") {
        "ip_heal"
    } else if key.contains("cure") {
        "ip_cure"
    } else if key.contains("battle_med") || key.contains("meditation") {
        "ip_battlemed01"
    } else if key.contains("valor") {
        "ip_mastermind"
    } else if key.contains("barrier") {
        "ip_frcbarrier01"
    } else if key.contains("resist") {
        "ip_resistenergy1"
    } else if key.contains("aura") || key.contains("shield") {
        "ip_aura"
    } else if key.contains("insanity") {
        "ip_insanity"
    } else if key.contains("horror") {
        "ip_horror"
    } else if key.contains("fear") {
        "ip_fear"
    } else if key.contains("droid") || key.contains("ion") {
        "ip_droiddestroy"
    } else if key.contains("whirlwind") {
        "ip_whirlwind"
    } else if key.contains("stasis") || key.contains("stun") {
        "ip_hold"
    } else if key.contains("storm") {
        "ip_storm"
    } else if key.contains("lightning") {
        "ip_lightning"
    } else if key.contains("shock") {
        "ip_shock"
    } else if key.contains("wave") {
        "ip_wave"
    } else if key.contains("push") {
        "ip_push"
    } else if key.contains("death") {
        "ip_deathfield"
    } else if key.contains("drain_force") {
        "ip_drainforce01"
    } else if key.contains("drain") {
        "ip_drainlife"
    } else if key.contains("crush") {
        "ip_forcecrush"
    } else if key.contains("scream") {
        "ip_frcscream01"
    } else if key.contains("breach") {
        "ip_breach"
    } else if key.contains("suppress") {
        "ip_surpress"
    } else if key.contains("plague") {
        "ip_plague"
    } else if key.contains("affliction") {
        "ip_affliction"
    } else if key.contains("slow") {
        "ip_slow"
    } else if key.contains("kill") {
        "ip_kill"
    } else if key.contains("choke") {
        "ip_choke"
    } else if key.contains("wound") {
        "ip_wound"
    } else if key.contains("unarmed") || key.contains("martial") {
        "if_unarmspec01"
    } else if key.contains("saber") || key.contains("form_") {
        if key.ends_with('2') || key.contains("makashi") {
            "ifrm_saber02"
        } else if key.ends_with('3') || key.contains("soresu") {
            "ifrm_saber03"
        } else if key.ends_with('4') || key.contains("ataru") {
            "ifrm_saber04"
        } else if key.ends_with('5') || key.contains("shien") || key.contains("djem") {
            "ifrm_saber05"
        } else if key.ends_with('6') || key.contains("niman") {
            "ifrm_saber06"
        } else if key.ends_with('7') || key.contains("juyo") || key.contains("vaapad") {
            "ifrm_saber07"
        } else {
            "ifrm_saber01"
        }
    } else if key.contains("force") {
        if key.ends_with('2') || key.contains("potency") {
            "ifrm_force02"
        } else if key.ends_with('3') || key.contains("affinity") {
            "ifrm_force03"
        } else if key.ends_with('4') || key.contains("mastery") {
            "ifrm_force04"
        } else {
            "ifrm_force01"
        }
    } else {
        match slot.category {
            ActionSlotCategory::Medical => "ii_medeqpmnt_001",
            ActionSlotCategory::Buff => "ip_mind",
            ActionSlotCategory::Stun => "ip_hold",
            ActionSlotCategory::Offensive => "ip_push",
            ActionSlotCategory::Debuff => "ip_breach",
            ActionSlotCategory::LightsaberForm => "ifrm_saber01",
            ActionSlotCategory::ForceForm => "ifrm_force01",
            ActionSlotCategory::Mine => "ii_trapkit_001",
        }
    };

    if let Some(&uv) = atlas.uv_rects.get(fallback_resref) {
        return Some(uv);
    }

    let cat_resref = match slot.category {
        ActionSlotCategory::Medical => "ii_medeqpmnt_001",
        ActionSlotCategory::Buff => "ip_mind",
        ActionSlotCategory::Stun => "ip_hold",
        ActionSlotCategory::Offensive => "ip_push",
        ActionSlotCategory::Debuff => "ip_breach",
        ActionSlotCategory::LightsaberForm => "ifrm_saber01",
        ActionSlotCategory::ForceForm => "ifrm_force01",
        ActionSlotCategory::Mine => "ii_trapkit_001",
    };
    atlas.uv_rects.get(cat_resref).copied()
}

/// Renders live Telos Surface HUD elements: `[Y] FINISHER!` prone swoop rider prompt,
/// `PARRY [LT]!` incoming swoop ram telegraph, and compact mounted utility speeder telemetry.
fn draw_telos_live_overlays(
    hud: &HudSnapshot,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    under: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let bg = [0.025, 0.068, 0.088, 0.90];
    let gold = [0.98, 0.84, 0.30, 1.0];
    let cyan = [0.34, 0.98, 0.92, 1.0];
    let text_hi = [0.96, 1.0, 0.98, 1.0];

    if let Some(prompt) = hud.telos_live.swoop_finisher_prompt.as_ref() {
        let (cx, cy) = project_world_to_virtual(prompt.world_anchor, camera, aspect)
            .map(|(x, y)| (x.clamp(120.0, UI_W - 120.0), y.clamp(90.0, UI_H - 150.0)))
            .unwrap_or((UI_W * 0.5, UI_H * 0.58));
        let w = 152.0;
        let h = 30.0;
        let rect = [cx - w * 0.5, cy - h * 0.5, w, h];
        push_chamfered_rect(under, rect, 5.0, bg);
        push_chamfered_border(under, rect, 5.0, 1.6, gold);
        let tw = measure_text(font, prompt.label, 11.4, 0.35);
        draw_text(
            text,
            over,
            font,
            prompt.label,
            cx - tw * 0.5,
            rect[1] + 5.0,
            11.4,
            gold,
            0.35,
        );
        let bar = [rect[0] + 10.0, rect[1] + h - 7.0, (w - 20.0) * prompt.remaining_frac, 3.5];
        push_rect(over, bar, gold);
    }

    if let Some(tele) = hud.telos_live.swoop_ram_telegraph
        && tele.parry_window_open
    {
        let flash = (hud.hud_clock_s * 16.0).sin() >= 0.0;
        let lbl = "PARRY SWOOP RAM [LT]!";
        let w = 216.0;
        let h = 26.0;
        let rect = [(UI_W - w) * 0.5, 118.0, w, h];
        let bcol = if flash { gold } else { [1.0, 0.34, 0.24, 1.0] };
        push_chamfered_rect(under, rect, 4.5, [0.10, 0.04, 0.03, 0.90]);
        push_chamfered_border(under, rect, 4.5, 1.6, bcol);
        let tw = measure_text(font, lbl, 11.0, 0.30);
        draw_text(text, over, font, lbl, rect[0] + (w - tw) * 0.5, rect[1] + 7.0, 11.0, text_hi, 0.30);
    }

    if hud.telos_live.speeder_mounted
        && let Some(sh) = hud.telos_live.speeder_hud
    {
        let w = 242.0;
        let h = 34.0;
        let rect = [(UI_W - w) * 0.5, 640.0, w, h];
        push_chamfered_rect(under, rect, 4.5, bg);
        push_chamfered_border(under, rect, 4.5, 1.15, cyan);
        let header = format!(
            "SPEEDER  {:.0} M/S{}",
            sh.speed_mps,
            if sh.boosting { " [BOOST]" } else { "" }
        );
        draw_text(text, over, font, &header, rect[0] + 10.0, rect[1] + 4.0, 9.2, text_hi, 0.25);
        let hull_f = (sh.hull_hp.max(0) as f32 / sh.hull_max_hp.max(1) as f32).clamp(0.0, 1.0);
        let shld_f = (sh.shield_hp.max(0) as f32 / sh.shield_max_hp.max(1) as f32).clamp(0.0, 1.0);
        push_rect(under, [rect[0] + 10.0, rect[1] + 17.5, w - 20.0, 5.0], [0.08, 0.20, 0.24, 0.9]);
        push_rect(over, [rect[0] + 10.0, rect[1] + 17.5, (w - 20.0) * shld_f, 5.0], cyan);
        push_rect(under, [rect[0] + 10.0, rect[1] + 24.5, w - 20.0, 5.0], [0.22, 0.10, 0.08, 0.9]);
        push_rect(over, [rect[0] + 10.0, rect[1] + 24.5, (w - 20.0) * hull_f, 5.0], gold);
    }
}

/// Renders the authentic KOTOR II (`mipc28x6_p.gui`)-styled 8-slot bottom-left Action Bar
/// (`MED | BUFF | STUN | OFF | DEBUF | SABER/IMPLT | FORCE | MINE`) plus the `LBL_ACTIONDESC`
/// description pill directly above it.
fn draw_action_bar(
    hud: &HudSnapshot,
    font: Option<&FontAtlasData>,
    icon_atlas: Option<&KotorIconAtlas>,
    under: &mut Vec<UiVertex>,
    icons: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let slot_count = hud.action_bar.slots.len().min(ACTION_BAR_SLOTS);
    if slot_count == 0 {
        return;
    }

    // Authentic KOTOR II `mipc28x6_p.gui` palette (dark translucent obsidian-teal + crisp cyan-teal borders)
    let tray_bg = [0.03, 0.08, 0.10, 0.86];
    let slot_bg = [0.022, 0.064, 0.080, 0.90];
    let well_bg = [0.014, 0.042, 0.056, 0.94];
    let border_teal = [0.16, 0.68, 0.72, 0.92];
    let border_dim = [0.14, 0.44, 0.48, 0.56];
    let cyan_hi = [0.34, 0.98, 0.92, 1.0];
    let gold_hi = [0.98, 0.84, 0.34, 1.0];
    let text_hi = [0.94, 1.0, 0.98, 1.0];
    let text_mid = [0.64, 0.92, 0.90, 0.96];
    let text_dim = [0.54, 0.62, 0.66, 0.84];
    let text_shadow = [0.0, 0.0, 0.0, 0.92];
    let empty_x_col = [0.50, 0.54, 0.58, 0.86];

    let tray_w = slot_count as f32 * ACTION_BAR_SLOT_W
        + slot_count.saturating_sub(1) as f32 * ACTION_BAR_GAP
        + ACTION_BAR_PAD_X * 2.0;
    let use_pad_prompts = hud.pad_connected && !hud.keyboard_active;
    let hovered_slot = hud.action_bar.hovered.map(|h| match h {
        ActionBarHit::Activate(s) | ActionBarHit::CycleUp(s) | ActionBarHit::CycleDown(s) => s,
    });

    // --- 1. Transient Hover / Selection Tooltip (`LBL_ACTIONDESC`, `y = 574..599`) ---
    // Matches authentic KOTOR II behavior: stays cleanly hidden while idle, fades in smoothly when
    // hovering a slot, cycling with wheel/arrows/D-Pad, or activating an ability. Positioned cleanly
    // above the compact controls legend strip (`y = 602..619`) so they never overlap!
    let desc_a = hud.action_bar.desc_alpha.clamp(0.0, 1.0);
    if desc_a > 0.02 {
        let focus_idx = hovered_slot.unwrap_or(hud.action_bar.selected_slot).min(slot_count - 1);
        let focus_slot = hud.action_bar.slots.get(focus_idx);
        let fallback_desc: String;
        let desc_raw = if hovered_slot.is_none() && !hud.action_bar.hint_line.trim().is_empty() {
            hud.action_bar.hint_line.as_str()
        } else if let Some(sel) = focus_slot {
            fallback_desc = if sel.sub_label.is_empty() {
                format!("{}  —  {}", sel.short_tag, sel.item_label.to_ascii_uppercase())
            } else {
                format!(
                    "{}  —  {} ({})",
                    sel.short_tag,
                    sel.item_label.to_ascii_uppercase(),
                    sel.sub_label.to_ascii_uppercase()
                )
            };
            fallback_desc.as_str()
        } else {
            ""
        };
        if !desc_raw.is_empty() {
            let desc_rect = [ACTION_BAR_X, 574.0, tray_w, 25.0];
            push_chamfered_rect(under, desc_rect, 4.0, [0.020, 0.058, 0.076, 0.92 * desc_a]);
            push_chamfered_border(
                under,
                desc_rect,
                4.0,
                1.0,
                [border_teal[0], border_teal[1], border_teal[2], 0.88 * desc_a],
            );
            push_rect(
                over,
                [desc_rect[0] + 4.0, desc_rect[1] + 4.0, 2.2, desc_rect[3] - 8.0],
                [gold_hi[0], gold_hi[1], gold_hi[2], desc_a],
            );
            let max_w = (desc_rect[2] - 20.0).max(40.0);
            let desc_sz = 10.8;
            let fitted = truncate_text_to_width(font, desc_raw, desc_sz, 0.16, max_w);
            let tx = desc_rect[0] + 11.0;
            let ty = desc_rect[1] + (desc_rect[3] - desc_sz) * 0.5 - 0.5;
            draw_text(
                text,
                over,
                font,
                &fitted,
                tx + 1.0,
                ty + 1.0,
                desc_sz,
                [text_shadow[0], text_shadow[1], text_shadow[2], text_shadow[3] * desc_a],
                0.16,
            );
            draw_text(
                text,
                over,
                font,
                &fitted,
                tx,
                ty,
                desc_sz,
                [text_hi[0], text_hi[1], text_hi[2], desc_a],
                0.16,
            );
        }
    }

    // --- 1b. Always-Visible Compact Action Bar Controls Legend Strip (`y = 602..619`) ---
    let legend_rect = [ACTION_BAR_X, 602.0, tray_w, 17.0];
    push_chamfered_rect(under, legend_rect, 3.0, [0.016, 0.048, 0.064, 0.86]);
    push_chamfered_border(under, legend_rect, 3.0, 0.85, [border_teal[0], border_teal[1], border_teal[2], 0.70]);
    let legend_str = if hud.show_force_wheel_dock {
        if use_pad_prompts {
            "D-PAD: UTIL | LT+A: USE | RB: WHEEL"
        } else {
            "1-4: UTIL | G: GREN | RB: WHEEL"
        }
    } else if use_pad_prompts {
        "D-PAD: SLOT/CYCLE  |  LT+A: USE  |  LT+B: GRENADE  |  LB/RB: TARGET"
    } else {
        "1-8: USE SLOT  |  WHEEL: CYCLE  |  G: GRENADE  |  Q/E: TARGET"
    };
    let legend_sz = 8.4;
    let legend_fit = truncate_text_to_width(font, legend_str, legend_sz, 0.12, legend_rect[2] - 12.0);
    let legend_w = measure_text(font, &legend_fit, legend_sz, 0.12);
    let lx = legend_rect[0] + (legend_rect[2] - legend_w) * 0.5;
    let ly = legend_rect[1] + (legend_rect[3] - legend_sz) * 0.5 - 0.3;
    draw_text(text, over, font, &legend_fit, lx + 0.8, ly + 0.8, legend_sz, text_shadow, 0.12);
    draw_text(text, over, font, &legend_fit, lx, ly, legend_sz, text_mid, 0.12);

    // --- 2. Outer 8-Slot Chamfered KOTOR II Tray (`x = 10..503.5, y = 622..712`) ---
    let tray_rect = [ACTION_BAR_X, ACTION_BAR_SLOT_Y - 2.0, tray_w, ACTION_BAR_SLOT_H + 4.0];
    push_chamfered_rect(under, tray_rect, 5.5, tray_bg);
    push_chamfered_border(under, tray_rect, 5.5, 1.15, border_teal);

    let sel_pulse = 0.84 + 0.16 * (hud.hud_clock_s * 5.2).sin().abs();

    // --- 3. Per-Slot Rendering (`0..slot_count`) ---
    for (idx, slot) in hud.action_bar.slots.iter().take(slot_count).enumerate() {
        let sr = action_bar_slot_rect(idx);
        let [sx, sy, sw, sh] = sr;
        let is_selected = idx == hud.action_bar.selected_slot;
        let is_hovered = hovered_slot == Some(idx);
        let is_up_hovered = hud.action_bar.hovered == Some(ActionBarHit::CycleUp(idx));
        let is_dn_hovered = hud.action_bar.hovered == Some(ActionBarHit::CycleDown(idx));
        let can_cycle = slot.option_count > 1;
        let is_empty_slot = slot.option_count == 0
            || slot.icon_resref.is_empty()
            || (!slot.usable && slot.option_count == 1 && slot.sub_label.eq_ignore_ascii_case("OFF"));
        let alpha_mod = if slot.usable { 1.0 } else { 0.34 };

        // Slot frame fill & border
        let fill_col = if is_hovered {
            [0.068, 0.205, 0.230, 0.96]
        } else if is_selected {
            [0.048, 0.145, 0.170, 0.93]
        } else if slot.active_highlight {
            [0.042, 0.125, 0.130, 0.90]
        } else {
            slot_bg
        };
        push_chamfered_rect(under, sr, 3.0, fill_col);
        push_chamfered_border(
            under,
            sr,
            3.0,
            if is_hovered || is_selected { 1.15 } else { 0.85 },
            if is_hovered {
                gold_hi
            } else if is_selected {
                cyan_hi
            } else if slot.active_highlight {
                gold_hi
            } else if slot.usable {
                border_dim
            } else {
                [0.24, 0.34, 0.38, 0.42]
            },
        );

        // --- A. Top Cycle Bar (`h = 14 px`, per-slot button combo + crisp `▲` chevron) ---
        let up_r = action_bar_up_rect(idx);
        if is_up_hovered && can_cycle {
            push_rect(over, [up_r[0] + 1.0, up_r[1] + 1.0, up_r[2] - 2.0, up_r[3] - 1.5], [0.16, 0.56, 0.58, 0.45]);
        }

        let top_badge: String = if use_pad_prompts {
            if !slot.quick_bind_pad.is_empty() && !is_empty_slot {
                slot.quick_bind_pad.to_string()
            } else if is_selected {
                "LT+A".to_string()
            } else {
                String::new()
            }
        } else {
            let hk = char::from(b'1' + (idx as u8).min(8));
            if !slot.quick_bind_kb.is_empty() && !is_empty_slot && slot.quick_bind_kb != hk.to_string() {
                format!("{hk}/{}", slot.quick_bind_kb)
            } else {
                hk.to_string()
            }
        };

        let has_wide_badge = top_badge.len() >= 2;
        if !top_badge.is_empty() {
            let b_sz = if top_badge.len() >= 4 { 7.6 } else { 8.6 };
            let b_col = if is_hovered || is_selected || (use_pad_prompts && !slot.quick_bind_pad.is_empty()) {
                gold_hi
            } else if !use_pad_prompts && !slot.quick_bind_kb.is_empty() && !is_empty_slot {
                cyan_hi
            } else if slot.usable {
                text_hi
            } else {
                text_dim
            };
            let max_bw = if can_cycle { sw - 14.0 } else { sw - 5.0 };
            let b_fit = truncate_text_to_width(font, &top_badge, b_sz, 0.08, max_bw);
            draw_text(text, over, font, &b_fit, sx + 3.8, sy + 2.5, b_sz, text_shadow, 0.08);
            draw_text(text, over, font, &b_fit, sx + 3.0, sy + 1.7, b_sz, b_col, 0.08);
        }

        let cx = sx + sw * 0.5;
        if can_cycle {
            let up_col = if is_up_hovered {
                gold_hi
            } else if is_selected || is_hovered {
                cyan_hi
            } else {
                [0.26, 0.74, 0.76, 0.58]
            };
            let tri_x = if has_wide_badge { sx + sw - 6.5 } else { cx };
            push_tri(over, (tri_x, sy + 2.8), (tri_x - 3.6, sy + 9.0), (tri_x + 3.6, sy + 9.0), up_col);

            if (is_selected || is_hovered) && !has_wide_badge {
                let pg = format!("{}/{}", slot.option_index.min(slot.option_count - 1) + 1, slot.option_count);
                let pgw = measure_text(font, &pg, 8.0, 0.08);
                let px = sx + sw - pgw - 2.5;
                draw_text(text, over, font, &pg, px + 0.8, sy + 2.8, 8.0, text_shadow, 0.08);
                draw_text(text, over, font, &pg, px, sy + 2.0, 8.0, text_mid, 0.08);
            }
        }

        // --- B. Center Icon Well (`39 x 39 px` — crisp icon art, or neutral gray `X` when empty) ---
        let center_r = action_bar_center_rect(idx);
        let well_w = 39.0;
        let well_h = 39.0;
        let well_x = center_r[0] + (center_r[2] - well_w) * 0.5;
        let well_y = sy + 14.5;
        let well_r = [well_x, well_y, well_w, well_h];
        let well_cx = well_x + well_w * 0.5;
        let well_cy = well_y + well_h * 0.5;

        if slot.active_highlight && !is_empty_slot {
            push_grad_rect(
                under,
                well_r,
                [0.08, 0.24, 0.22, 0.90],
                [0.20, 0.18, 0.05, 0.86],
            );
        } else {
            push_rect(under, well_r, well_bg);
        }

        if is_empty_slot {
            // Empty slot: draw a clean, neutral gray `X` (never a fake dimmed item/spell icon).
            let xr = 10.5;
            push_line(
                over,
                (well_cx - xr, well_cy - xr),
                (well_cx + xr, well_cy + xr),
                2.6,
                empty_x_col,
            );
            push_line(
                over,
                (well_cx + xr, well_cy - xr),
                (well_cx - xr, well_cy + xr),
                2.6,
                empty_x_col,
            );
        } else if let Some(uv) = icon_atlas.and_then(|atlas| resolve_action_slot_icon_uv(atlas, slot)) {
            let icon_alpha = if slot.usable { 1.0 } else { 0.34 };
            push_textured_rect(
                icons,
                [well_cx - 18.5, well_cy - 18.5, 37.0, 37.0],
                uv,
                [1.0, 1.0, 1.0, icon_alpha],
            );
        } else {
            let icon_cy = if slot.sub_label.is_empty() { well_cy } else { well_y + 16.0 };
            draw_action_slot_icon(
                over,
                text,
                font,
                slot,
                (well_cx, icon_cy),
                11.5,
                alpha_mod,
                hud.hud_clock_s,
            );
        }

        // Clean vertical cooldown curtain sweep
        let cd = slot.cooldown_frac.clamp(0.0, 1.0);
        if cd > 0.005 && !is_empty_slot {
            let sweep_h = (well_h - 2.0) * cd;
            let sweep_y = well_y + well_h - 1.0 - sweep_h;
            push_rect(over, [well_x + 1.0, sweep_y, well_w - 2.0, sweep_h], [0.012, 0.032, 0.044, 0.74]);
            push_rect(over, [well_x + 1.0, sweep_y, well_w - 2.0, 1.6], [0.96, 0.80, 0.30, 0.94]);
        }

        // Crisp `sub_label` micro-badge (`X3`, `28FP`, `VI`) in bottom-right of icon well
        if !slot.sub_label.is_empty() && !is_empty_slot {
            let sub_up = slot.sub_label.to_ascii_uppercase();
            let sub_sz = 8.4;
            let sub_fit = truncate_text_to_width(font, &sub_up, sub_sz, 0.10, well_w - 3.0);
            let sub_w = measure_text(font, &sub_fit, sub_sz, 0.10);
            let pill_w = (sub_w + 5.0).min(well_w - 1.5);
            let pill_h = 11.0;
            let pill_r = [well_x + well_w - pill_w - 1.0, well_y + well_h - pill_h - 0.5, pill_w, pill_h];
            push_rect(over, pill_r, [0.008, 0.028, 0.038, 0.92]);
            let sub_col = if !slot.usable {
                [0.64, 0.72, 0.74, 0.65]
            } else if slot.active_highlight {
                gold_hi
            } else {
                [0.94, 1.0, 0.98, 1.0]
            };
            draw_text(text, over, font, &sub_fit, pill_r[0] + 2.5, pill_r[1] + 1.0, sub_sz, sub_col, 0.10);
        }

        // Active-form / active-buff gold diamond pip
        if slot.active_highlight && !is_empty_slot {
            let px0 = well_x + well_w - 5.0;
            let py0 = well_y + 5.0;
            push_quad(
                over,
                (px0, py0 - 2.8),
                (px0 + 2.8, py0),
                (px0, py0 + 2.8),
                (px0 - 2.8, py0),
                gold_hi,
            );
        }

        let well_border = if is_hovered {
            gold_hi
        } else if slot.active_highlight && !is_empty_slot {
            [gold_hi[0], gold_hi[1], gold_hi[2], 0.90 * (0.5 + 0.5 * alpha_mod)]
        } else if is_selected {
            cyan_hi
        } else if slot.usable {
            [border_teal[0], border_teal[1], border_teal[2], 0.78]
        } else {
            [0.24, 0.34, 0.38, 0.42]
        };
        push_border(over, well_r, if slot.active_highlight || is_selected || is_hovered { 1.15 } else { 0.85 }, well_border);

        // --- C. Active Equipped Spell/Item Name (high-contrast 9.2 px + drop shadow!) ---
        let bottom_label = if !slot.item_label.trim().is_empty() {
            slot.item_label.as_str()
        } else {
            slot.short_tag
        };
        let lbl_sz = 9.2;
        let tag_fit = truncate_text_to_width(font, bottom_label, lbl_sz, 0.10, sw - 4.0);
        let tw = measure_text(font, &tag_fit, lbl_sz, 0.10);
        let tag_col = if is_hovered || is_selected {
            gold_hi
        } else if slot.active_highlight && !is_empty_slot {
            cyan_hi
        } else if slot.usable {
            text_hi
        } else {
            text_dim
        };
        let lx = sx + (sw - tw) * 0.5;
        let ly = sy + 56.5;
        draw_text(text, over, font, &tag_fit, lx + 1.0, ly + 1.0, lbl_sz, text_shadow, 0.10);
        draw_text(text, over, font, &tag_fit, lx, ly, lbl_sz, tag_col, 0.10);

        // --- D. Bottom Cycle Bar (`h = 14 px`, `▼` arrow only when multi-option) ---
        if can_cycle {
            let dn_r = action_bar_down_rect(idx);
            if is_dn_hovered {
                push_rect(over, [dn_r[0] + 1.0, dn_r[1] + 0.5, dn_r[2] - 2.0, dn_r[3] - 1.5], [0.16, 0.56, 0.58, 0.45]);
            }
            let dn_col = if is_dn_hovered {
                gold_hi
            } else if is_selected || is_hovered {
                cyan_hi
            } else {
                [0.26, 0.74, 0.76, 0.58]
            };
            push_tri(
                over,
                (cx, sy + sh - 3.0),
                (cx - 4.0, sy + sh - 9.4),
                (cx + 4.0, sy + sh - 9.4),
                dn_col,
            );
        }

        // --- E. Clean Selection / Hover Corner Brackets ---
        if is_selected {
            push_corner_brackets(
                over,
                [sx - 1.5, sy - 1.5, sw + 3.0, sh + 3.0],
                8.0,
                1.8,
                [gold_hi[0], gold_hi[1], gold_hi[2], sel_pulse],
            );
        }
    }
}

/// Draws crisp vector KOTOR-style emblems inside each 8-slot action bar icon well, keyed by `slot.icon_key`
/// with full category fallbacks so every slot reads unmistakably at gameplay scale.
#[allow(clippy::too_many_arguments)]
fn draw_action_slot_icon(
    out: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
    font: Option<&FontAtlasData>,
    slot: &ActionBarSlotSnap,
    c: (f32, f32),
    r: f32,
    alpha: f32,
    clock_s: f32,
) {
    let a = alpha.clamp(0.15, 1.0);
    let tint = |col: [f32; 4]| -> [f32; 4] { [col[0], col[1], col[2], col[3] * a] };
    let key = slot.icon_key.to_ascii_lowercase();

    let (cx, cy) = c;

    // 1. ANTIDOTE (clean green vial / antitoxin droplet)
    if key.contains("antidote") {
        let glass = tint([0.52, 0.96, 0.78, 0.92]);
        let liq = tint([0.16, 0.94, 0.42, 0.96]);
        let cap = tint([0.72, 0.88, 0.86, 0.90]);
        // Cork/neck
        push_rect(out, [cx - 3.2, cy - r * 0.92, 6.4, 3.0], cap);
        push_rect(out, [cx - 2.4, cy - r * 0.68, 4.8, 4.0], glass);
        // Flask trapezoidal body
        push_quad(
            out,
            (cx - 2.6, cy - r * 0.36),
            (cx + 2.6, cy - r * 0.36),
            (cx + r * 0.72, cy + r * 0.74),
            (cx - r * 0.72, cy + r * 0.74),
            tint([0.08, 0.26, 0.20, 0.88]),
        );
        // Glowing green liquid fill in lower flask
        push_quad(
            out,
            (cx - r * 0.44, cy + r * 0.10),
            (cx + r * 0.44, cy + r * 0.10),
            (cx + r * 0.62, cy + r * 0.66),
            (cx - r * 0.62, cy + r * 0.66),
            liq,
        );
        // Outline + bright antitoxin bubble
        push_line(out, (cx - 2.6, cy - r * 0.36), (cx - r * 0.72, cy + r * 0.74), 1.4, glass);
        push_line(out, (cx + 2.6, cy - r * 0.36), (cx + r * 0.72, cy + r * 0.74), 1.4, glass);
        push_line(out, (cx - r * 0.72, cy + r * 0.74), (cx + r * 0.72, cy + r * 0.74), 1.4, glass);
        push_disc(out, (cx - 1.5, cy + r * 0.38), 2.0, tint([0.85, 1.0, 0.90, 0.95]), 8);
        return;
    }

    // 2. STIM (amber angled combat syringe + boost bolt)
    if key.contains("stim") {
        let amb = tint([1.0, 0.74, 0.20, 0.98]);
        let core = tint([1.0, 0.94, 0.62, 0.98]);
        let metal = tint([0.74, 0.86, 0.90, 0.92]);
        // Diagonal syringe barrel from bottom-left to top-right
        push_line(out, (cx - r * 0.80, cy + r * 0.80), (cx - r * 0.44, cy + r * 0.44), 1.6, metal); // needle
        push_line(out, (cx - r * 0.44, cy + r * 0.44), (cx + r * 0.36, cy - r * 0.36), 6.2, amb); // chamber
        push_line(out, (cx - r * 0.30, cy + r * 0.30), (cx + r * 0.22, cy - r * 0.22), 2.6, core); // serum glow
        // Plunger flange & handle
        push_line(out, (cx + r * 0.16, cy - r * 0.56), (cx + r * 0.56, cy - r * 0.16), 1.8, metal);
        push_line(out, (cx + r * 0.36, cy - r * 0.36), (cx + r * 0.72, cy - r * 0.72), 2.2, metal);
        push_line(out, (cx + r * 0.54, cy - r * 0.90), (cx + r * 0.90, cy - r * 0.54), 2.2, metal);
        // Tiny electric boost spark at lower-right
        push_line(out, (cx + r * 0.42, cy + r * 0.12), (cx + r * 0.22, cy + r * 0.48), 1.8, core);
        push_line(out, (cx + r * 0.22, cy + r * 0.48), (cx + r * 0.58, cy + r * 0.44), 1.8, core);
        push_line(out, (cx + r * 0.58, cy + r * 0.44), (cx + r * 0.34, cy + r * 0.84), 1.8, amb);
        return;
    }

    // 3. DROID REPAIR KIT (cyan wrench + mechanical gear)
    if key.contains("repair") || key.contains("kit") {
        let cy_col = tint([0.32, 0.94, 0.96, 0.98]);
        let gear_col = tint([0.20, 0.72, 0.82, 0.85]);
        // Mechanical gear ring in lower-right
        let gc = (cx + r * 0.30, cy + r * 0.26);
        push_ring(out, gc, r * 0.42, 2.6, gear_col, 12);
        for k in 0..6 {
            let ang = k as f32 * std::f32::consts::TAU / 6.0;
            let p0 = (gc.0 + ang.cos() * r * 0.42, gc.1 + ang.sin() * r * 0.42);
            let p1 = (gc.0 + ang.cos() * r * 0.62, gc.1 + ang.sin() * r * 0.62);
            push_line(out, p0, p1, 2.4, gear_col);
        }
        // Crisp diagonal wrench across upper-left -> lower-right
        push_line(out, (cx - r * 0.66, cy - r * 0.62), (cx + r * 0.56, cy + r * 0.60), 3.6, cy_col);
        // Open-ended wrench jaw at top-left
        push_arc_sector(out, (cx - r * 0.62, cy - r * 0.58), r * 0.18, r * 0.42, 0.35, 4.95, cy_col, 10);
        push_disc(out, (cx + r * 0.56, cy + r * 0.60), 2.4, tint([0.90, 1.0, 1.0, 0.95]), 8);
        return;
    }

    // 4. MANDALORE IMPLANT SWITCHING (metallic crimson/gold cybernetic helmet + neural circuit)
    if key.contains("implant") {
        let crimson = tint([0.92, 0.24, 0.22, 0.96]);
        let gold = tint([0.98, 0.80, 0.30, 0.98]);
        let visor = tint([0.04, 0.06, 0.08, 0.96]);
        let plate = tint([0.56, 0.62, 0.66, 0.90]);
        // Cybernetic neural circuit traces radiating from helmet sides
        for side in [-1.0f32, 1.0] {
            push_line(out, (cx + side * r * 0.66, cy - r * 0.22), (cx + side * r * 0.98, cy - r * 0.44), 1.4, gold);
            push_line(out, (cx + side * r * 0.68, cy + r * 0.22), (cx + side * r * 0.98, cy + r * 0.36), 1.4, gold);
            push_disc(out, (cx + side * r * 0.98, cy - r * 0.44), 1.8, gold, 6);
            push_disc(out, (cx + side * r * 0.98, cy + r * 0.36), 1.8, gold, 6);
        }
        // Iconic Mandalorian helmet dome + cheek plates
        push_arc_sector(out, (cx, cy - r * 0.10), 0.0, r * 0.72, std::f32::consts::PI, std::f32::consts::TAU, crimson, 12);
        push_quad(
            out,
            (cx - r * 0.72, cy - r * 0.10),
            (cx + r * 0.72, cy - r * 0.10),
            (cx + r * 0.52, cy + r * 0.84),
            (cx - r * 0.52, cy + r * 0.84),
            plate,
        );
        // Mandalorian T-visor (horizontal brow + vertical center slit)
        push_rect(out, [cx - r * 0.56, cy - r * 0.14, r * 1.12, r * 0.26], visor);
        push_rect(out, [cx - r * 0.14, cy + r * 0.08, r * 0.28, r * 0.76], visor);
        // Gold brow trim + glowing neural crest
        push_line(out, (cx - r * 0.58, cy - r * 0.18), (cx + r * 0.58, cy - r * 0.18), 1.6, gold);
        push_disc(out, (cx, cy - r * 0.48), 2.0, gold, 8);
        return;
    }

    // 5. MINES / TRAPS (amber/crimson octagonal landmine with blinking center sensor dot)
    if key.contains("mine") || key.contains("trap") || slot.category == ActionSlotCategory::Mine {
        let rim = tint([0.96, 0.62, 0.16, 0.96]);
        let body = tint([0.36, 0.14, 0.10, 0.94]);
        let ring = tint([0.96, 0.30, 0.16, 0.92]);
        let blink_on = (clock_s * 5.5).sin() >= -0.15;
        let led = if blink_on {
            tint([1.0, 0.24, 0.12, 1.0])
        } else {
            tint([0.56, 0.12, 0.08, 0.82])
        };
        // Octagonal mine body
        let oct = [cx - r * 0.78, cy - r * 0.78, r * 1.56, r * 1.56];
        push_chamfered_rect(out, oct, r * 0.44, body);
        push_chamfered_border(out, oct, r * 0.44, 1.6, rim);
        // 4 diagonal pressure lugs
        for k in 0..4 {
            let ang = (45.0 + 90.0 * k as f32).to_radians();
            let p0 = (cx + ang.cos() * r * 0.58, cy + ang.sin() * r * 0.58);
            let p1 = (cx + ang.cos() * r * 0.96, cy + ang.sin() * r * 0.96);
            push_line(out, p0, p1, 2.4, rim);
        }
        // Inner trigger ring + blinking proximity sensor LED
        push_ring(out, c, r * 0.42, 1.5, ring, 14);
        if blink_on {
            push_disc(out, c, r * 0.30, tint([1.0, 0.36, 0.14, 0.38]), 10);
        }
        push_disc(out, c, r * 0.18, led, 10);
        return;
    }

    // 6. MEDICAL CROSS (`med` / `medpac` — avoid matching substring `med` inside `unarmed`!)
    if key == "med" || key.contains("medpac") || key.contains("medical") {
        let em = tint([0.22, 0.94, 0.68, 0.98]);
        let hi = tint([0.88, 1.0, 0.96, 0.96]);
        let frame = [cx - r * 0.82, cy - r * 0.82, r * 1.64, r * 1.64];
        push_chamfered_rect(out, frame, 4.0, tint([0.04, 0.18, 0.16, 0.85]));
        push_chamfered_border(out, frame, 4.0, 1.2, tint([0.20, 0.76, 0.68, 0.85]));
        push_rect(out, [cx - r * 0.22, cy - r * 0.62, r * 0.44, r * 1.24], em);
        push_rect(out, [cx - r * 0.62, cy - r * 0.22, r * 1.24, r * 0.44], em);
        push_rect(out, [cx - r * 0.10, cy - r * 0.44, r * 0.20, r * 0.88], hi);
        push_rect(out, [cx - r * 0.44, cy - r * 0.10, r * 0.88, r * 0.20], hi);
        return;
    }

    // 7. FORCE SPEED (winged double chevrons `>>`)
    if key.contains("speed") {
        let cy1 = tint([0.34, 0.98, 0.96, 0.98]);
        let cy2 = tint([0.16, 0.74, 0.90, 0.88]);
        for (ox, col, w) in [(-r * 0.22, cy2, 2.4), (r * 0.26, cy1, 2.8)] {
            push_line(out, (cx + ox - r * 0.42, cy - r * 0.66), (cx + ox + r * 0.26, cy), w, col);
            push_line(out, (cx + ox + r * 0.26, cy), (cx + ox - r * 0.42, cy + r * 0.66), w, col);
        }
        push_line(out, (cx - r * 0.94, cy - r * 0.34), (cx - r * 0.46, cy - r * 0.34), 1.4, cy2);
        push_line(out, (cx - r * 0.98, cy), (cx - r * 0.38, cy), 1.6, cy1);
        push_line(out, (cx - r * 0.94, cy + r * 0.34), (cx - r * 0.46, cy + r * 0.34), 1.4, cy2);
        return;
    }

    // 8. FORCE HEAL (emerald diamond halo + radiant cross)
    if key.contains("heal") || key.contains("cure") {
        let em = tint([0.28, 0.98, 0.72, 0.98]);
        let wh = tint([0.92, 1.0, 0.96, 0.96]);
        push_quad(out, (cx, cy - r * 0.92), (cx + r * 0.92, cy), (cx, cy + r * 0.92), (cx - r * 0.92, cy), tint([0.08, 0.30, 0.24, 0.75]));
        push_line(out, (cx, cy - r * 0.92), (cx + r * 0.92, cy), 1.4, em);
        push_line(out, (cx + r * 0.92, cy), (cx, cy + r * 0.92), 1.4, em);
        push_line(out, (cx, cy + r * 0.92), (cx - r * 0.92, cy), 1.4, em);
        push_line(out, (cx - r * 0.92, cy), (cx, cy - r * 0.92), 1.4, em);
        push_rect(out, [cx - 2.2, cy - r * 0.50, 4.4, r * 1.00], wh);
        push_rect(out, [cx - r * 0.50, cy - 2.2, r * 1.00, 4.4], wh);
        return;
    }

    // 9. FORCE VALOR / BATTLE MEDITATION (radiant 4-point star inside crest ring)
    if key.contains("valor") || key.contains("battle_med") || key.contains("meditation") {
        let gold = tint([0.98, 0.82, 0.32, 0.98]);
        let wh = tint([1.0, 0.98, 0.86, 0.96]);
        push_ring(out, c, r * 0.78, 1.5, tint([0.32, 0.90, 0.86, 0.85]), 20);
        // 4-point star
        push_tri(out, (cx, cy - r * 0.88), (cx - r * 0.20, cy), (cx + r * 0.20, cy), gold);
        push_tri(out, (cx, cy + r * 0.88), (cx + r * 0.20, cy), (cx - r * 0.20, cy), gold);
        push_tri(out, (cx - r * 0.88, cy), (cx, cy + r * 0.20), (cx, cy - r * 0.20), gold);
        push_tri(out, (cx + r * 0.88, cy), (cx, cy - r * 0.20), (cx, cy + r * 0.20), gold);
        push_disc(out, c, r * 0.22, wh, 10);
        return;
    }

    // 10. FORCE AURA / ENERGY RESIST / SHIELD (pointed energy shield)
    if key.contains("aura") || key.contains("resist") || key.contains("shield") || key.contains("barrier") {
        let sh_fill = tint([0.08, 0.34, 0.38, 0.88]);
        let sh_rim = tint([0.34, 0.96, 0.90, 0.98]);
        let core = tint([0.84, 1.0, 0.98, 0.94]);
        let top_l = (cx - r * 0.68, cy - r * 0.68);
        let top_r = (cx + r * 0.68, cy - r * 0.68);
        let mid_l = (cx - r * 0.68, cy + r * 0.10);
        let mid_r = (cx + r * 0.68, cy + r * 0.10);
        let bot = (cx, cy + r * 0.90);
        push_quad(out, top_l, top_r, mid_r, mid_l, sh_fill);
        push_tri(out, mid_l, mid_r, bot, sh_fill);
        push_line(out, top_l, top_r, 1.8, sh_rim);
        push_line(out, top_l, mid_l, 1.8, sh_rim);
        push_line(out, top_r, mid_r, 1.8, sh_rim);
        push_line(out, mid_l, bot, 1.8, sh_rim);
        push_line(out, mid_r, bot, 1.8, sh_rim);
        push_line(out, (cx - r * 0.34, cy - r * 0.14), (cx, cy + r * 0.28), 2.0, core);
        push_line(out, (cx + r * 0.34, cy - r * 0.14), (cx, cy + r * 0.28), 2.0, core);
        return;
    }

    // 11. INSANITY / FEAR / HORROR (piercing dark-side eye + radiating fear arcs)
    if key.contains("insanity") || key.contains("fear") || key.contains("horror") {
        let vio = tint([0.84, 0.34, 0.96, 0.96]);
        let crim = tint([1.0, 0.24, 0.36, 0.98]);
        let dark = tint([0.14, 0.04, 0.18, 0.92]);
        let l = (cx - r * 0.88, cy);
        let ri = (cx + r * 0.88, cy);
        let t = (cx, cy - r * 0.56);
        let b = (cx, cy + r * 0.56);
        push_tri(out, l, t, ri, dark);
        push_tri(out, l, ri, b, dark);
        push_line(out, l, t, 1.8, vio);
        push_line(out, t, ri, 1.8, vio);
        push_line(out, ri, b, 1.8, vio);
        push_line(out, b, l, 1.8, vio);
        push_disc(out, c, r * 0.34, crim, 12);
        push_rect(out, [cx - 1.3, cy - r * 0.32, 2.6, r * 0.64], tint([0.04, 0.01, 0.05, 0.98]));
        push_arc_sector(out, c, r * 0.82, r * 0.94, -2.35, -0.78, vio, 8);
        push_arc_sector(out, c, r * 0.82, r * 0.94, 0.78, 2.35, vio, 8);
        return;
    }

    // 12. DESTROY DROID / ION (cracked mechanical droid cog split by electric bolt)
    if key.contains("droid") || key.contains("ion") {
        let cog = tint([0.46, 0.82, 0.96, 0.92]);
        let bolt = tint([1.0, 0.94, 0.44, 0.98]);
        push_arc_sector(out, (cx - 1.2, cy), r * 0.36, r * 0.66, 1.85, 4.45, cog, 10);
        push_arc_sector(out, (cx + 1.2, cy), r * 0.36, r * 0.66, -1.25, 1.30, cog, 10);
        for k in 0..8 {
            let ang = k as f32 * std::f32::consts::TAU / 8.0;
            let p0 = (cx + ang.cos() * r * 0.64, cy + ang.sin() * r * 0.64);
            let p1 = (cx + ang.cos() * r * 0.86, cy + ang.sin() * r * 0.86);
            push_line(out, p0, p1, 2.2, cog);
        }
        // Electric slash cracking the cog
        push_line(out, (cx + r * 0.28, cy - r * 0.92), (cx - r * 0.16, cy - r * 0.06), 2.2, bolt);
        push_line(out, (cx - r * 0.16, cy - r * 0.06), (cx + r * 0.18, cy + r * 0.08), 2.2, bolt);
        push_line(out, (cx + r * 0.18, cy + r * 0.08), (cx - r * 0.26, cy + r * 0.92), 2.2, bolt);
        return;
    }

    // 13. FORCE WHIRLWIND (rising cyan vortex spiral)
    if key.contains("whirlwind") {
        let cy1 = tint([0.42, 0.98, 1.0, 0.98]);
        let cy2 = tint([0.20, 0.72, 0.88, 0.88]);
        push_line(out, (cx - r * 0.74, cy - r * 0.58), (cx + r * 0.74, cy - r * 0.46), 2.6, cy1);
        push_line(out, (cx + r * 0.56, cy - r * 0.10), (cx - r * 0.56, cy + r * 0.02), 2.4, cy1);
        push_line(out, (cx - r * 0.38, cy + r * 0.36), (cx + r * 0.38, cy + r * 0.46), 2.2, cy2);
        push_line(out, (cx + r * 0.16, cy + r * 0.74), (cx - r * 0.16, cy + r * 0.82), 2.0, cy2);
        return;
    }

    // 14. STASIS / STUN (concentric broken stasis rings + lock core)
    if key.contains("stasis") || key.contains("stun") {
        let cy1 = tint([0.38, 0.96, 1.0, 0.96]);
        let amb = tint([0.98, 0.84, 0.36, 0.96]);
        push_arc_sector(out, c, r * 0.66, r * 0.86, -0.5, 1.35, cy1, 10);
        push_arc_sector(out, c, r * 0.66, r * 0.86, 2.64, 4.50, cy1, 10);
        push_arc_sector(out, c, r * 0.34, r * 0.50, 0.95, 2.95, amb, 8);
        push_arc_sector(out, c, r * 0.34, r * 0.50, 4.10, 6.08, amb, 8);
        push_disc(out, c, r * 0.18, tint([0.92, 1.0, 1.0, 0.98]), 8);
        return;
    }

    // 15. FORCE LIGHTNING / STORM / SHOCK (jagged electric bolt + side fork)
    if key.contains("lightning") || key.contains("storm") || key.contains("shock") {
        let glow = tint([0.62, 0.46, 1.0, 0.88]);
        let core = tint([0.92, 0.96, 1.0, 1.0]);
        let p0 = (cx + r * 0.28, cy - r * 0.92);
        let p1 = (cx - r * 0.34, cy - r * 0.08);
        let p2 = (cx + r * 0.26, cy - r * 0.02);
        let p3 = (cx - r * 0.32, cy + r * 0.92);
        let fork = (cx + r * 0.72, cy + r * 0.52);
        for &(a0, b0, w) in &[(p0, p1, 4.6), (p1, p2, 4.6), (p2, p3, 4.6), (p2, fork, 2.8)] {
            push_line(out, a0, b0, w, glow);
        }
        for &(a0, b0, w) in &[(p0, p1, 2.0), (p1, p2, 2.0), (p2, p3, 2.0), (p2, fork, 1.2)] {
            push_line(out, a0, b0, w, core);
        }
        return;
    }

    // 16. FORCE PUSH / WAVE (outward concentric curved shockwave arcs)
    if key.contains("push") || key.contains("wave") {
        let cy1 = tint([0.38, 0.96, 1.0, 0.98]);
        let cy2 = tint([0.20, 0.74, 0.92, 0.88]);
        let origin = (cx - r * 0.58, cy);
        push_disc(out, origin, r * 0.22, tint([0.92, 1.0, 1.0, 0.98]), 10);
        push_arc_sector(out, origin, r * 0.42, r * 0.58, -0.95, 0.95, cy1, 10);
        push_arc_sector(out, origin, r * 0.78, r * 0.96, -0.90, 0.90, cy1, 10);
        push_arc_sector(out, origin, r * 1.16, r * 1.34, -0.82, 0.82, cy2, 10);
        return;
    }

    // 17. DEATH FIELD / DRAIN LIFE / DRAIN FORCE (crimson-violet inward vortex swirl)
    if key.contains("drain") || key.contains("death") {
        let crim = tint([0.94, 0.22, 0.38, 0.96]);
        let vio = tint([0.74, 0.28, 0.92, 0.92]);
        for k in 0..3 {
            let base_a = k as f32 * std::f32::consts::TAU / 3.0;
            push_arc_sector(out, c, r * 0.52, r * 0.82, base_a, base_a + 1.35, crim, 8);
            push_arc_sector(out, c, r * 0.26, r * 0.48, base_a + 0.55, base_a + 1.75, vio, 6);
        }
        push_disc(out, c, r * 0.22, tint([1.0, 0.78, 0.86, 0.98]), 8);
        return;
    }

    // 18. FORCE SCREAM / CRUSH (crimson-orange sonic/telekinetic shatter waves)
    if key.contains("scream") || key.contains("crush") {
        let crim = tint([1.0, 0.28, 0.22, 0.98]);
        let amb = tint([1.0, 0.68, 0.22, 0.94]);
        push_disc(out, c, r * 0.24, amb, 8);
        for k in 0..6 {
            let ang = k as f32 * std::f32::consts::TAU / 6.0;
            let p0 = (cx + ang.cos() * r * 0.30, cy + ang.sin() * r * 0.30);
            let p1 = (cx + ang.cos() * r * 0.88, cy + ang.sin() * r * 0.88);
            push_line(out, p0, p1, 2.2, crim);
        }
        push_arc_sector(out, c, r * 0.68, r * 0.84, -0.65, 0.65, amb, 8);
        push_arc_sector(out, c, r * 0.68, r * 0.84, std::f32::consts::PI - 0.65, std::f32::consts::PI + 0.65, amb, 8);
        return;
    }

    // 19. FORCE BREACH / SUPPRESS (shattered shield split down the center)
    if key.contains("breach") || key.contains("suppress") {
        let sh = tint([0.62, 0.44, 0.92, 0.92]);
        let crack = tint([1.0, 0.78, 0.26, 0.98]);
        // Left half of cracked shield
        push_quad(
            out,
            (cx - r * 0.72, cy - r * 0.62),
            (cx - r * 0.14, cy - r * 0.62),
            (cx - r * 0.24, cy + r * 0.16),
            (cx - r * 0.68, cy + r * 0.08),
            sh,
        );
        push_tri(out, (cx - r * 0.68, cy + r * 0.08), (cx - r * 0.24, cy + r * 0.16), (cx - r * 0.16, cy + r * 0.82), sh);
        // Right half tilted outward
        push_quad(
            out,
            (cx + r * 0.18, cy - r * 0.56),
            (cx + r * 0.76, cy - r * 0.56),
            (cx + r * 0.72, cy + r * 0.14),
            (cx + r * 0.28, cy + r * 0.20),
            sh,
        );
        push_tri(out, (cx + r * 0.28, cy + r * 0.20), (cx + r * 0.72, cy + r * 0.14), (cx + r * 0.20, cy + r * 0.86), sh);
        // Blazing fracture bolt down center seam
        push_line(out, (cx + r * 0.08, cy - r * 0.84), (cx - r * 0.10, cy - r * 0.04), 2.0, crack);
        push_line(out, (cx - r * 0.10, cy - r * 0.04), (cx + r * 0.12, cy + r * 0.12), 2.0, crack);
        push_line(out, (cx + r * 0.12, cy + r * 0.12), (cx - r * 0.04, cy + r * 0.88), 2.0, crack);
        return;
    }

    // 20. PLAGUE / AFFLICTION / SLOW (toxic crimson-emerald bio-hazard ring + venom droplet)
    if key.contains("plague") || key.contains("affliction") || key.contains("slow") {
        let tox = tint([0.74, 0.94, 0.24, 0.96]);
        let crim = tint([0.92, 0.26, 0.30, 0.92]);
        for k in 0..3 {
            let ang = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 3.0;
            let pc = (cx + ang.cos() * r * 0.44, cy + ang.sin() * r * 0.44);
            push_ring(out, pc, r * 0.34, 2.2, tox, 12);
        }
        push_disc(out, c, r * 0.22, crim, 8);
        return;
    }

    // 21. FORCE KILL / CHOKE / WOUND (crimson skull / dark grip crest)
    if key.contains("kill") || key.contains("choke") || key.contains("wound") {
        let crim = tint([0.96, 0.24, 0.26, 0.96]);
        let dark = tint([0.04, 0.02, 0.04, 0.98]);
        push_disc(out, (cx, cy - r * 0.16), r * 0.62, crim, 14);
        push_rect(out, [cx - r * 0.36, cy + r * 0.26, r * 0.72, r * 0.46], crim);
        // Eye sockets & nasal slit
        push_disc(out, (cx - r * 0.24, cy - r * 0.12), r * 0.16, dark, 8);
        push_disc(out, (cx + r * 0.24, cy - r * 0.12), r * 0.16, dark, 8);
        push_tri(out, (cx, cy + r * 0.06), (cx - 1.8, cy + r * 0.24), (cx + 1.8, cy + r * 0.24), dark);
        // Teeth notches
        for tx in [-0.18f32, 0.0, 0.18] {
            push_rect(out, [cx + tx * r - 0.8, cy + r * 0.48, 1.6, r * 0.24], dark);
        }
        return;
    }

    // 22. UNARMED / MARTIAL ARTS (stylized gauntlet fist)
    if key.contains("unarmed") || key.contains("martial") {
        let gold = tint([0.96, 0.82, 0.34, 0.96]);
        let em = tint([0.24, 0.92, 0.66, 0.92]);
        let fist = [cx - r * 0.62, cy - r * 0.44, r * 1.24, r * 0.88];
        push_chamfered_rect(out, fist, 3.0, gold);
        for k in 0..3 {
            let kx = cx - r * 0.30 + k as f32 * r * 0.30;
            push_line(out, (kx, cy - r * 0.44), (kx, cy + r * 0.06), 1.4, tint([0.06, 0.08, 0.08, 0.92]));
        }
        push_rect(out, [cx - r * 0.42, cy + r * 0.44, r * 0.84, r * 0.34], em);
        return;
    }

    // 23. LIGHTSABER FORMS (`saber_1..7`, `saber`, `form_1..7` or `LightsaberForm` category)
    if key.contains("saber") || key.contains("form_") || slot.category == ActionSlotCategory::LightsaberForm {
        let (blade_col, roman) = if key.ends_with('1') {
            ([0.24, 0.96, 0.72, 1.0], "I")
        } else if key.ends_with('2') {
            ([0.64, 0.94, 1.0, 1.0], "II")
        } else if key.ends_with('3') {
            ([0.24, 0.78, 1.0, 1.0], "III")
        } else if key.ends_with('4') {
            ([0.32, 1.0, 0.46, 1.0], "IV")
        } else if key.ends_with('5') {
            ([1.0, 0.80, 0.24, 1.0], "V")
        } else if key.ends_with('6') {
            ([0.56, 0.78, 1.0, 1.0], "VI")
        } else if key.ends_with('7') {
            ([0.98, 0.32, 0.52, 1.0], "VII")
        } else {
            ([0.32, 0.96, 0.92, 1.0], "")
        };
        let glow = tint([blade_col[0], blade_col[1], blade_col[2], 0.42]);
        let mid = tint(blade_col);
        let core = tint([0.96, 1.0, 1.0, 0.98]);
        let hilt = tint([0.66, 0.74, 0.78, 0.96]);
        let hilt_dark = tint([0.20, 0.24, 0.28, 0.96]);

        // Subtle kinetic slash arc behind active form
        if slot.active_highlight {
            push_arc_sector(out, c, r * 0.62, r * 0.86, -2.55, -0.65, glow, 10);
        }

        // Angled lightsaber hilt (lower-left) -> blazing plasma blade (upper-right)
        let pommel = (cx - r * 0.84, cy + r * 0.84);
        let emitter = (cx - r * 0.30, cy + r * 0.30);
        let tip = (cx + r * 0.86, cy - r * 0.86);

        push_line(out, emitter, tip, 7.6, glow);
        push_line(out, emitter, tip, 4.2, mid);
        push_line(out, emitter, tip, 1.9, core);
        push_disc(out, tip, 2.0, core, 8);
        // Hilt & emitter shroud
        push_line(out, pommel, emitter, 4.0, hilt);
        push_line(out, (cx - r * 0.64, cy + r * 0.64), (cx - r * 0.46, cy + r * 0.46), 4.2, hilt_dark);
        push_line(out, (cx - r * 0.42, cy + r * 0.18), (cx - r * 0.18, cy + r * 0.42), 2.2, tint([0.96, 0.84, 0.36, 0.95]));

        if !roman.is_empty() {
            draw_text(text, out, font, roman, cx - r * 0.96, cy - r * 0.96, 7.4, mid, 0.15);
        }
        return;
    }

    // 24. FORCE FORMS (`force_1..4`, `force_channel..mastery` or `ForceForm` category)
    if key.contains("force") || slot.category == ActionSlotCategory::ForceForm {
        let (vortex_col, core_col) = if key.ends_with('1') || key.contains("channel") {
            ([0.26, 0.88, 1.0, 1.0], [0.88, 0.99, 1.0, 1.0])
        } else if key.ends_with('2') || key.contains("affinity") {
            ([0.28, 0.96, 0.78, 1.0], [0.88, 1.0, 0.94, 1.0])
        } else if key.ends_with('3') || key.contains("potency") {
            ([0.76, 0.46, 1.0, 1.0], [0.96, 0.88, 1.0, 1.0])
        } else if key.ends_with('4') || key.contains("mastery") {
            ([0.84, 0.62, 1.0, 1.0], [1.0, 0.92, 0.56, 1.0])
        } else {
            ([0.42, 0.82, 0.98, 1.0], [0.88, 0.98, 1.0, 1.0])
        };
        let v1 = tint(vortex_col);
        let v2 = tint([vortex_col[0], vortex_col[1], vortex_col[2], 0.48]);
        let cc = tint(core_col);

        // Outer Force aura ring + 4 swirling Force vortex petals
        push_ring(out, c, r * 0.82, 1.2, v2, 20);
        for k in 0..4 {
            let a0 = k as f32 * std::f32::consts::FRAC_PI_2 + 0.18;
            push_arc_sector(out, c, r * 0.46, r * 0.76, a0, a0 + 0.96, v1, 8);
        }
        // Central radiant 4-point Force diamond star
        push_tri(out, (cx, cy - r * 0.52), (cx - r * 0.18, cy), (cx + r * 0.18, cy), cc);
        push_tri(out, (cx, cy + r * 0.52), (cx + r * 0.18, cy), (cx - r * 0.18, cy), cc);
        push_tri(out, (cx - r * 0.52, cy), (cx, cy + r * 0.18), (cx, cy - r * 0.18), cc);
        push_tri(out, (cx + r * 0.52, cy), (cx, cy - r * 0.18), (cx, cy + r * 0.18), cc);
        return;
    }

    // 25. Category fallbacks for any custom/unrecognized `icon_key`
    match slot.category {
        ActionSlotCategory::Medical => {
            let em = tint([0.22, 0.94, 0.68, 0.98]);
            push_rect(out, [cx - r * 0.22, cy - r * 0.62, r * 0.44, r * 1.24], em);
            push_rect(out, [cx - r * 0.62, cy - r * 0.22, r * 1.24, r * 0.44], em);
        }
        ActionSlotCategory::Buff => {
            let gold = tint([0.98, 0.82, 0.34, 0.96]);
            push_ring(out, c, r * 0.70, 1.6, gold, 16);
            push_disc(out, c, r * 0.26, gold, 10);
        }
        ActionSlotCategory::Stun => {
            let cy1 = tint([0.38, 0.96, 1.0, 0.96]);
            push_ring(out, c, r * 0.66, 2.0, cy1, 16);
            push_line(out, (cx - r * 0.50, cy), (cx + r * 0.50, cy), 2.0, cy1);
        }
        ActionSlotCategory::Offensive => {
            let cy1 = tint([0.46, 0.92, 1.0, 0.96]);
            push_tri(out, (cx + r * 0.76, cy), (cx - r * 0.54, cy - r * 0.58), (cx - r * 0.54, cy + r * 0.58), cy1);
        }
        ActionSlotCategory::Debuff => {
            let crim = tint([0.92, 0.32, 0.48, 0.96]);
            push_line(out, (cx - r * 0.58, cy - r * 0.58), (cx + r * 0.58, cy + r * 0.58), 2.6, crim);
            push_line(out, (cx + r * 0.58, cy - r * 0.58), (cx - r * 0.58, cy + r * 0.58), 2.6, crim);
        }
        ActionSlotCategory::LightsaberForm | ActionSlotCategory::ForceForm | ActionSlotCategory::Mine => {}
    }
}

/// Sleek, minimal, gameplay-driven default combat HUD (`verbose_hud == false`).
/// Strips overwhelming test telemetry walls, verbose button labels, and word-soup banners so the
/// player reads combat rhythm directly from 3D motion, sparks, audio, and clean vital bars.
#[allow(clippy::too_many_arguments)]
fn build_minimal_hud(
    hud: &HudSnapshot,
    show_banner: bool,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    icon_atlas: Option<&KotorIconAtlas>,
    align_loaded: [bool; 3],
    undivided_tier: u8,
    under: &mut Vec<UiVertex>,
    icons: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    align_icons: &mut [Vec<UiVertex>; 3],
    text: &mut Vec<UiVertex>,
) {
    let obsidian = [0.02, 0.04, 0.06, 0.72];
    let obsidian_hi = [0.04, 0.07, 0.11, 0.82];
    let border_dim = [0.16, 0.42, 0.40, 0.48];
    let cyan = [0.16, 0.80, 0.72, 0.95];
    let cyan_bright = [0.32, 0.98, 0.88, 1.0];
    let crimson = [0.88, 0.22, 0.22, 0.96];
    let crimson_dim = [0.34, 0.08, 0.10, 0.80];
    let emerald = [0.18, 0.86, 0.62, 0.96];
    let force_blue = force_bar_color_for_undivided(undivided_tier);
    let amber = [0.96, 0.78, 0.30, 0.98];
    let violet = [0.62, 0.74, 0.98, 0.96];
    let text_hi = [0.90, 0.99, 0.97, 0.98];
    let text_mid = [0.70, 0.95, 0.89, 0.98];
    let text_dim = [0.42, 0.66, 0.64, 0.82];

    draw_parry_evade_edge_flash(hud, over);

    let top_bark_active = show_banner
        && hud
            .boss_scream_bark
            .as_ref()
            .is_some_and(|(line, rem)| *rem > 0.01 && !line.trim().is_empty());

    if top_bark_active && !hud.use_vanilla_bark_overlay {
        draw_boss_scream_bark(hud, 14.0, font, over, text);
    }

    // 1. TOP-CENTER: Sleek Enemy Name + HP Bar + Slim Posture Bar + KOTOR II 4-Quadrant Reticle
    if let Some(enemy) = &hud.enemy {
        let box_w = 308.0;
        let box_x = (UI_W - box_w) * 0.5;
        let box_y = if top_bark_active { 74.0 } else { 18.0 };
        let rect = [box_x, box_y, box_w, 38.0];
        let flash_on = (hud.hud_clock_s * 10.0).sin() >= 0.0;
        let border = if enemy.is_unblockable_telegraph && flash_on {
            [1.0, 0.24, 0.22, 0.98]
        } else if enemy.is_guard_broken {
            amber
        } else if enemy.locked {
            cyan
        } else {
            border_dim
        };
        push_rect(under, rect, obsidian);
        push_border(under, rect, if enemy.is_unblockable_telegraph { 1.6 } else { 1.0 }, border);

        draw_text(text, over, font, &enemy.name, box_x + 10.0, box_y + 4.5, 10.2, text_hi, 0.35);

        let hp_bar = [box_x + 10.0, box_y + 19.0, box_w - 20.0, 8.0];
        let hp_frac = (enemy.hp.max(0) as f32 / enemy.max_hp.max(1) as f32).clamp(0.0, 1.0);
        push_rect(under, hp_bar, crimson_dim);
        if hp_frac > 0.0 {
            push_rect(over, [hp_bar[0], hp_bar[1], hp_bar[2] * hp_frac, hp_bar[3]], crimson);
        }

        let g_bar = [box_x + 10.0, box_y + 29.5, box_w - 20.0, 4.0];
        let g_frac = (enemy.guard.max(0.0) / enemy.max_guard.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, g_bar, [0.14, 0.10, 0.05, 0.85]);
        if g_frac > 0.0 && !enemy.is_guard_broken {
            let g_col = if enemy.is_blocking { cyan_bright } else { amber };
            push_rect(over, [g_bar[0], g_bar[1], g_bar[2] * g_frac, g_bar[3]], g_col);
        } else if enemy.is_guard_broken && flash_on {
            push_rect(over, g_bar, crimson);
        }

        // Authentic KOTOR II 4-quadrant translucent targeting reticle (blue passive / red hostile)
        if (enemy.locked || (hud.combat_mode && enemy.hp > 0))
            && let Some((sx, sy)) = project_world_to_virtual(enemy.world_anchor, camera, aspect)
        {
            draw_kotor_target_reticle(over, (sx, sy), enemy, hud.combat_mode, hud.hud_clock_s);
        }
    }

    // Minimal transient notice (strictly filtered in playtest to style switches, locks & alignment gains)
    if show_banner
        && let Some((msg, alpha)) = &hud.banner
        && *alpha > 0.02
    {
        let a = alpha.clamp(0.0, 1.0);
        let align_kind = AlignmentGainKind::infer_from_banner_text_with_undivided(msg, undivided_tier);
        let icon_pad = if align_kind.is_some() { 26.0 } else { 0.0 };
        let tw = measure_text(font, msg, 12.0, 0.55);
        let bw = (tw + 28.0 + icon_pad).max(170.0);
        let bx = (UI_W - bw) * 0.5;
        let by = if top_bark_active { 118.0 } else { 66.0 };
        let bh = if align_kind.is_some() { 28.0 } else { 23.0 };
        let (bg_col, border_col) = match align_kind {
            Some(k) => {
                let bg = k.card_bg_rgba();
                let ac = k.accent_rgba();
                ([bg[0], bg[1], bg[2], bg[3] * a], [ac[0], ac[1], ac[2], 0.90 * a])
            }
            None => ([0.03, 0.06, 0.09, 0.72 * a], [cyan[0], cyan[1], cyan[2], 0.75 * a]),
        };
        push_rect(over, [bx, by, bw, bh], bg_col);
        push_border(over, [bx, by, bw, bh], 1.1, border_col);
        if let Some(k) = align_kind {
            draw_alignment_icon_or_fallback(
                k,
                [bx + 7.0, by + 3.0, 22.0, 22.0],
                a,
                align_loaded[k.index()],
                over,
                &mut align_icons[k.index()],
            );
        }
        draw_text(
            text,
            over,
            font,
            msg,
            bx + icon_pad * 0.5 + (bw - tw) * 0.5,
            by + (bh - 12.0) * 0.5,
            12.0,
            [text_hi[0], text_hi[1], text_hi[2], a],
            0.55,
        );
    }

    // 2. FLOATING DAMAGE NUMBERS (Crisp minimal numerals only — suppress telemetry word-soup!)
    draw_minimal_floating_popups(hud, camera, aspect, font, over, text);

    // 3. BOTTOM-LEFT: Compact Vitals (Vitality / Force / Posture) + Sleek Quickbar (or 8-Slot KOTOR II Action Bar!)
    let show_kotor_action_bar = hud.action_bar.visible && !hud.action_bar.slots.is_empty();
    let use_pad_prompts = hud.pad_connected && !hud.keyboard_active;
    let slot_prompts: [&str; 4] = if use_pad_prompts {
        ["RB+X", "RB+Y", "RB+A", "RB+B"]
    } else {
        ["F2", "F3", "F4", "F5"]
    };
    let slot5_prompt: &str = if use_pad_prompts { "RB+LT" } else { "F6" };

    let has_known_force_bar = !show_kotor_action_bar && (!hud.is_jedi || hud.force_slots[0..4].iter().any(Option::is_some));
    let bl_x = if show_kotor_action_bar { ACTION_BAR_X } else { 24.0 };
    let bl_w = 276.0;
    let bl_h = if has_known_force_bar { 98.0 } else { 44.0 };
    let bl_y = if show_kotor_action_bar { 530.0 } else { UI_H - bl_h - 18.0 };
    let bl_rect = [bl_x, bl_y, bl_w, bl_h];
    push_rect(under, bl_rect, obsidian);
    push_border(under, bl_rect, 1.0, if hud.rb_force_held { cyan_bright } else { border_dim });
    push_corner_brackets(under, bl_rect, 8.0, 1.6, if hud.rb_force_held { cyan_bright } else { cyan });

    // Slim Vitality, Force/Shield, and Posture bars (no numeric wall!)
    let bar_x = bl_x + 10.0;
    let bar_w = bl_w - 20.0;
    let hp_frac = (hud.stats.hp / hud.stats.max_hp.max(1.0)).clamp(0.0, 1.0);
    let hp_col = if hp_frac < 0.30 { crimson } else { emerald };
    push_rect(under, [bar_x, bl_y + 9.0, bar_w, 9.0], [0.06, 0.12, 0.12, 0.88]);
    push_rect(over, [bar_x, bl_y + 9.0, bar_w * hp_frac, 9.0], hp_col);
    if hud.equipped_shield_hp > 0 && hud.equipped_shield_max_hp > 0 && hud.equipped_shield_charges > 0 {
        let eq_frac = (hud.equipped_shield_hp as f32 / hud.equipped_shield_max_hp as f32).clamp(0.0, 1.0);
        push_rect(over, [bar_x, bl_y + 7.0, bar_w * eq_frac, 2.6], cyan_bright);
    }

    if hud.pc_is_droid {
        let sh_frac = if hud.tech_shield_max_hp > 0 && hud.tech_shield_s > 0.0 {
            (hud.tech_shield_hp.max(0) as f32 / hud.tech_shield_max_hp as f32).clamp(0.0, 1.0)
        } else {
            let ready = hud.droid_tech_cooldowns.iter().filter(|&&c| c <= 0.05).count() as f32;
            (ready / 4.0).clamp(0.0, 1.0)
        };
        push_rect(under, [bar_x, bl_y + 21.5, bar_w, 7.5], [0.05, 0.11, 0.15, 0.88]);
        if sh_frac > 0.0 {
            push_rect(
                over,
                [bar_x, bl_y + 21.5, bar_w * sh_frac, 7.5],
                if hud.tech_shield_s > 0.0 { cyan_bright } else { cyan },
            );
        }
    } else if hud.is_jedi {
        let fp_frac = (hud.stats.fp / hud.stats.max_fp.max(1.0)).clamp(0.0, 1.0);
        push_rect(under, [bar_x, bl_y + 21.5, bar_w, 7.5], [0.05, 0.10, 0.18, 0.88]);
        push_rect(over, [bar_x, bl_y + 21.5, bar_w * fp_frac, 7.5], force_blue);
    } else {
        let sh_frac = if hud.tech_shield_max_hp > 0 && hud.tech_shield_s > 0.0 {
            (hud.tech_shield_hp.max(0) as f32 / hud.tech_shield_max_hp as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        push_rect(under, [bar_x, bl_y + 21.5, bar_w, 7.5], [0.06, 0.10, 0.14, 0.88]);
        if sh_frac > 0.0 {
            push_rect(over, [bar_x, bl_y + 21.5, bar_w * sh_frac, 7.5], cyan);
        }
    }

    let p_frac = (hud.posture.max(0.0) / hud.max_posture.max(1.0)).clamp(0.0, 1.0);
    let flash_p = (hud.hud_clock_s * 10.0).sin() >= 0.0;
    let p_col = if hud.posture_guard_broken {
        if flash_p { crimson } else { [0.5, 0.1, 0.1, 0.9] }
    } else if hud.guard_active {
        cyan_bright
    } else {
        amber
    };
    push_rect(under, [bar_x, bl_y + 32.0, bar_w, 4.5], [0.12, 0.09, 0.04, 0.88]);
    if hud.posture_guard_broken {
        push_rect(over, [bar_x, bl_y + 32.0, bar_w, 4.5], p_col);
    } else if p_frac > 0.0 {
        push_rect(over, [bar_x, bl_y + 32.0, bar_w * p_frac, 4.5], p_col);
    }

    // Minimal compact buff micro-pills strictly for active sustained buffs + Slot 5 Force/Stim prompt!
    let mut bx_pill = bl_x;
    let by_pill = bl_y - 22.0;
    if hud.equipped_shield_hp > 0 && hud.equipped_shield_max_hp > 0 && hud.equipped_shield_charges > 0 {
        let sf = (hud.equipped_shield_hp as f32 / hud.equipped_shield_max_hp as f32).clamp(0.0, 1.0);
        let sh_txt = format!(
            "SHIELD {}/{} x{}",
            hud.equipped_shield_hp, hud.equipped_shield_max_hp, hud.equipped_shield_charges
        );
        let sw = (measure_text(font, &sh_txt, 8.6, 0.24) + 14.0).max(114.0);
        let pr = [bx_pill, by_pill, sw, 18.0];
        push_rect(under, pr, [0.03, 0.13, 0.19, 0.92]);
        push_border(over, pr, 0.9, cyan_bright);
        push_rect(over, [pr[0], pr[1] + pr[3] - 2.2, pr[2] * sf, 2.2], cyan_bright);
        draw_text(text, over, font, &sh_txt, pr[0] + 6.0, pr[1] + 3.5, 8.6, cyan_bright, 0.24);
        bx_pill += sw + 6.0;
    }
    if hud.pc_is_droid {
        if hud.droid_overdrive_s > 0.0 {
            let f = (hud.droid_overdrive_s / 8.0).clamp(0.0, 1.0);
            let pr = [bx_pill, by_pill, 118.0, 18.0];
            push_rect(under, pr, [0.04, 0.14, 0.18, 0.90]);
            push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2] * f, 2.0], cyan_bright);
            draw_text(text, over, font, "OVERDRIVE +28%", pr[0] + 6.0, pr[1] + 3.5, 8.6, cyan_bright, 0.24);
            bx_pill += 124.0;
        }
        if hud.tech_shield_s > 0.0 && hud.tech_shield_hp > 0 {
            let pr = [bx_pill, by_pill, 96.0, 18.0];
            push_rect(under, pr, [0.04, 0.14, 0.12, 0.90]);
            push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2], 2.0], emerald);
            let sh_txt = format!("SHIELD {}", hud.tech_shield_hp);
            draw_text(text, over, font, &sh_txt, pr[0] + 6.0, pr[1] + 3.5, 8.6, emerald, 0.24);
            bx_pill += 102.0;
        }
    } else if hud.is_jedi {
        if let Some(p5) = hud.force_slots[4] {
            let t5 = if hud.build_context.campaign_synced {
                hud.build_context.known_power_tiers[p5.index()].clamp(1, p5.max_tier())
            } else {
                hud.stats.force_tiers.tier_of(p5)
            };
            let cost5 = hud.stats.effective_fp_cost(p5);
            let cd5 = hud.force_cooldowns[4];
            let affordable5 = hud.stats.fp >= cost5 && cd5 <= 0.05;
            let clean_name = match p5 {
                ForcePower::Insanity => if t5 >= 3 { "INSANITY" } else if t5 == 2 { "HORROR" } else { "FEAR" },
                ForcePower::Heal => if t5 >= 3 { "M.HEAL" } else if t5 == 2 { "IMP HEAL" } else { "HEAL" },
                ForcePower::Valor => if t5 >= 3 { "M.VALOR" } else if t5 == 2 { "K.VALOR" } else { "VALOR" },
                ForcePower::Speed => if t5 >= 3 { "M.SPEED" } else if t5 == 2 { "K.SPEED" } else { "B.SPEED" },
                ForcePower::Stasis => if t5 >= 3 { "ST.FLD" } else if t5 == 2 { "STASIS" } else { "STUN" },
                ForcePower::ForceBreach => if t5 >= 2 { "BREACH" } else { "SUPPR" },
                _ => p5.hud_short_name(t5),
            };
            let name_txt = if cd5 > 0.05 {
                format!("{clean_name} {:.1}", cd5)
            } else {
                clean_name.to_string()
            };
            let btn_w5 = measure_text(font, slot5_prompt, 8.8, 0.20);
            let name_w5 = measure_text(font, &name_txt, 9.2, 0.24);
            let pw5 = (btn_w5 + 6.0 + name_w5 + 16.0).max(104.0);
            let pr = [bx_pill, by_pill, pw5, 19.0];
            push_rect(under, pr, if hud.rb_force_held && affordable5 { [0.06, 0.16, 0.18, 0.92] } else { [0.03, 0.07, 0.09, 0.86] });
            push_border(over, pr, 0.9, if hud.rb_force_held && affordable5 { cyan_bright } else { border_dim });
            let f5 = if cd5 > 0.05 {
                (cd5 / hud.stats.force_power_cooldown_s(p5, t5).max(hud.force_gcd_max_s).max(0.5)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let ucol = if cd5 > 0.05 {
                amber
            } else if hud.rb_force_held && affordable5 {
                cyan_bright
            } else if affordable5 {
                emerald
            } else {
                text_dim
            };
            push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2] * f5, 2.0], ucol);
            let prompt_col5 = if affordable5 { if hud.rb_force_held { cyan_bright } else { text_mid } } else { text_dim };
            let name_col5 = if cd5 > 0.05 { amber } else if affordable5 { text_hi } else { text_dim };
            draw_text(text, over, font, slot5_prompt, pr[0] + 7.0, pr[1] + 4.0, 8.8, prompt_col5, 0.20);
            draw_text(text, over, font, &name_txt, pr[0] + 7.0 + btn_w5 + 6.0, pr[1] + 3.8, 9.2, name_col5, 0.24);
            bx_pill += pw5 + 6.0;
        }
    } else {
        let cd5 = hud.tech_cooldowns[4];
        let name_txt = if cd5 > 0.05 { format!("STIM {:.1}", cd5) } else { "STIM".to_string() };
        let btn_w5 = measure_text(font, slot5_prompt, 8.6, 0.20);
        let name_w5 = measure_text(font, &name_txt, 9.0, 0.24);
        let pw5 = (btn_w5 + 6.0 + name_w5 + 14.0).max(88.0);
        let pr = [bx_pill, by_pill, pw5, 18.0];
        push_rect(under, pr, [0.06, 0.08, 0.05, 0.84]);
        let ucol = if cd5 > 0.05 { amber } else { emerald };
        push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2], 2.0], ucol);
        draw_text(text, over, font, slot5_prompt, pr[0] + 7.0, pr[1] + 3.8, 8.6, text_mid, 0.20);
        draw_text(text, over, font, &name_txt, pr[0] + 7.0 + btn_w5 + 6.0, pr[1] + 3.5, 9.0, if cd5 > 0.05 { amber } else { text_hi }, 0.24);
        bx_pill += pw5 + 6.0;
    }
    if hud.perfect_parry_slowmo_s > 0.0 {
        let f = (hud.perfect_parry_slowmo_s / 0.24).clamp(0.0, 1.0);
        let pr = [bx_pill, by_pill, 108.0, 18.0];
        push_rect(under, pr, [0.22, 0.16, 0.04, 0.92]);
        push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2] * f, 2.0], [1.0, 0.90, 0.42, 1.0]);
        push_border(over, pr, 1.0, amber);
        draw_text(text, over, font, "PERFECT PARRY!", pr[0] + 6.0, pr[1] + 3.5, 8.8, [1.0, 0.92, 0.48, 1.0], 0.28);
        bx_pill += 114.0;
    }
    if hud.stats.force_speed_s > 0.0 {
        let f = (hud.stats.force_speed_s / hud.stats.force_speed_max_s.max(1.0)).clamp(0.0, 1.0);
        let pr = [bx_pill, by_pill, 62.0, 18.0];
        push_rect(under, pr, [0.04, 0.10, 0.15, 0.84]);
        push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2] * f, 2.0], cyan_bright);
        draw_text(text, over, font, "SPEED", pr[0] + 6.0, pr[1] + 3.5, 8.8, cyan_bright, 0.28);
        bx_pill += 68.0;
    }
    if hud.stats.force_valor_s > 0.0 {
        let f = (hud.stats.force_valor_s / hud.stats.force_valor_max_s.max(1.0)).clamp(0.0, 1.0);
        let pr = [bx_pill, by_pill, 62.0, 18.0];
        push_rect(under, pr, [0.14, 0.10, 0.04, 0.84]);
        push_rect(over, [pr[0], pr[1] + pr[3] - 2.0, pr[2] * f, 2.0], amber);
        draw_text(text, over, font, "VALOR", pr[0] + 6.0, pr[1] + 3.5, 8.8, amber, 0.28);
    }

    // Compact 4-Slot Force / Tech Quickbar (replaced cleanly by the 8-slot KOTOR II Action Bar when enabled!)
    let slot_w = 60.5;
    let slot_gap = 4.6;
    let slot_y = bl_y + 44.0;
    let slot_h = 44.0;
    let gcd_frac = if hud.force_gcd_s > 0.02 && hud.force_gcd_max_s > 0.05 {
        (hud.force_gcd_s / hud.force_gcd_max_s).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if show_kotor_action_bar {
        draw_action_bar(hud, font, icon_atlas, under, icons, over, text);
    } else if hud.pc_is_droid {
        let droid_slots: [(&str, f32, [f32; 4]); 4] = [
            ("SHOCK", 5.5, cyan_bright),
            ("FLAME", 7.0, [1.0, 0.48, 0.18, 1.0]),
            ("SHLD", 12.0, emerald),
            ("REPR", 10.0, amber),
        ];
        for (idx, &(short, max_cd, tint)) in droid_slots.iter().enumerate() {
            let btn = slot_prompts[idx];
            let sx = bar_x + idx as f32 * (slot_w + slot_gap);
            let sr = [sx, slot_y, slot_w, slot_h];
            let cd = hud.droid_tech_cooldowns[idx];
            let cooling = cd > 0.05;
            push_rect(
                over,
                sr,
                if hud.rb_force_held && !cooling {
                    [tint[0] * 0.24, tint[1] * 0.24, tint[2] * 0.28, 0.90]
                } else {
                    obsidian_hi
                },
            );
            if cooling {
                let f = (cd / max_cd.max(0.5)).clamp(0.0, 1.0);
                let sh = (slot_h - 2.0) * f;
                push_rect(over, [sx + 1.0, slot_y + slot_h - 1.0 - sh, slot_w - 2.0, sh], [0.02, 0.04, 0.07, 0.72]);
                push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * f, 2.0], amber);
            }
            push_border(
                over,
                sr,
                if hud.rb_force_held && !cooling { 1.3 } else { 0.9 },
                if hud.rb_force_held && !cooling { tint } else { border_dim },
            );
            let btn_w = measure_text(font, btn, 7.6, 0.18);
            let btn_col = if !cooling {
                if hud.rb_force_held { tint } else { text_mid }
            } else {
                text_dim
            };
            draw_text(text, over, font, btn, sx + (slot_w - btn_w) * 0.5, slot_y + 3.8, 7.6, btn_col, 0.18);
            if cooling {
                let cd_txt = format!("{:.1}", cd);
                let cw = measure_text(font, &cd_txt, 10.0, 0.22);
                draw_text(text, over, font, &cd_txt, sx + (slot_w - cw) * 0.5, slot_y + 17.0, 10.0, amber, 0.22);
            } else {
                let nw = measure_text(font, short, 9.4, 0.25);
                draw_text(text, over, font, short, sx + (slot_w - nw) * 0.5, slot_y + 17.5, 9.4, text_hi, 0.25);
            }
        }
    } else if hud.is_jedi {
        if has_known_force_bar {
            let mut vis_col = 0usize;
            for idx in 0..4 {
                let Some(power) = hud.force_slots[idx] else {
                    continue;
                };
                let btn = slot_prompts[idx];
                let tier = if hud.build_context.campaign_synced {
                    hud.build_context.known_power_tiers[power.index()].clamp(1, power.max_tier())
                } else {
                    hud.stats.force_tiers.tier_of(power)
                };
                let name = power.hud_short_name(tier);
                let cost = hud.stats.effective_fp_cost(power);
                let cd = hud.force_cooldowns[idx];
                let cooling = cd > 0.05;
                let affordable = hud.stats.fp >= cost && !cooling;
                let tint = match power.alignment() {
                    ForceAlignment::Light => cyan_bright,
                    ForceAlignment::Universal => amber,
                    ForceAlignment::Dark => [0.88, 0.42, 0.86, 1.0],
                };
                let sx = bar_x + vis_col as f32 * (slot_w + slot_gap);
                vis_col += 1;
                let sr = [sx, slot_y, slot_w, slot_h];
                push_rect(
                    over,
                    sr,
                    if hud.rb_force_held && affordable {
                        [tint[0] * 0.24, tint[1] * 0.24, tint[2] * 0.28, 0.90]
                    } else {
                        obsidian_hi
                    },
                );
                // Smooth translucent cooldown / GCD vertical sweep descending cleanly to ready!
                let sweep_frac = if cooling {
                    let max_cd = hud.stats.force_power_cooldown_s(power, tier).max(hud.force_gcd_max_s).max(0.5);
                    (cd / max_cd).clamp(0.0, 1.0).max(gcd_frac)
                } else {
                    gcd_frac
                };
                if sweep_frac > 0.01 {
                    let sh = (slot_h - 2.0) * sweep_frac;
                    push_rect(over, [sx + 1.0, slot_y + slot_h - 1.0 - sh, slot_w - 2.0, sh], [0.02, 0.04, 0.07, 0.68]);
                    push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * sweep_frac, 2.0], [amber[0], amber[1], amber[2], 0.90]);
                }
                push_border(
                    over,
                    sr,
                    if hud.rb_force_held && affordable { 1.4 } else { 0.9 },
                    if hud.rb_force_held && affordable { tint } else if cooling { [0.36, 0.30, 0.18, 0.55] } else { border_dim },
                );
                let btn_w = measure_text(font, btn, 7.6, 0.18);
                let btn_col = if affordable {
                    if hud.rb_force_held { tint } else { text_mid }
                } else {
                    text_dim
                };
                draw_text(text, over, font, btn, sx + (slot_w - btn_w) * 0.5, slot_y + 3.8, 7.6, btn_col, 0.18);

                let label_col = if affordable { text_hi } else { text_dim };
                if cooling {
                    let cd_txt = format!("{:.1}", cd);
                    let cw = measure_text(font, &cd_txt, 10.0, 0.22);
                    draw_text(text, over, font, &cd_txt, sx + (slot_w - cw) * 0.5, slot_y + 16.0, 10.0, amber, 0.22);
                } else {
                    let nw = measure_text(font, name, 9.2, 0.22);
                    draw_text(text, over, font, name, sx + (slot_w - nw) * 0.5, slot_y + 16.8, 9.2, label_col, 0.22);
                }
                for p_idx in 0..3u8 {
                    let pip_x = sx + 17.0 + p_idx as f32 * 9.0;
                    let lit = p_idx < tier;
                    push_rect(
                        over,
                        [pip_x, slot_y + slot_h - 6.0, 6.0, 2.5],
                        if lit { [tint[0], tint[1], tint[2], if affordable { 0.92 } else { 0.42 }] } else { [0.16, 0.20, 0.25, 0.55] },
                    );
                }
            }
        }
    } else {
        let tech_slots = [
            (TechGadgetKind::ThermalDetonator, "THERM", [1.0, 0.48, 0.20, 1.0]),
            (TechGadgetKind::ConcussionGrenade, "CONC", amber),
            (TechGadgetKind::CryoBanGrenade, "CRYO", cyan_bright),
            (TechGadgetKind::MandalorianEnergyShield, "SHLD", emerald),
        ];
        for (idx, (kind, short, tint)) in tech_slots.iter().enumerate() {
            let btn = slot_prompts[idx];
            let sx = bar_x + idx as f32 * (slot_w + slot_gap);
            let sr = [sx, slot_y, slot_w, slot_h];
            let cd = hud.tech_cooldowns[idx];
            let cooling = cd > 0.05;
            push_rect(over, sr, obsidian_hi);
            if cooling {
                let f = (cd / kind.cooldown_s().max(0.5)).clamp(0.0, 1.0);
                let sh = (slot_h - 2.0) * f;
                push_rect(over, [sx + 1.0, slot_y + slot_h - 1.0 - sh, slot_w - 2.0, sh], [0.02, 0.04, 0.07, 0.72]);
            }
            push_border(over, sr, 0.9, if hud.rb_force_held && !cooling { *tint } else { border_dim });
            let btn_w = measure_text(font, btn, 7.6, 0.18);
            let btn_col = if !cooling {
                if hud.rb_force_held { *tint } else { text_mid }
            } else {
                text_dim
            };
            draw_text(text, over, font, btn, sx + (slot_w - btn_w) * 0.5, slot_y + 3.8, 7.6, btn_col, 0.18);
            if cooling {
                let cd_txt = format!("{:.1}", cd);
                let cw = measure_text(font, &cd_txt, 10.0, 0.22);
                draw_text(text, over, font, &cd_txt, sx + (slot_w - cw) * 0.5, slot_y + 17.0, 10.0, amber, 0.22);
            } else {
                let nw = measure_text(font, short, 9.4, 0.25);
                draw_text(text, over, font, short, sx + (slot_w - nw) * 0.5, slot_y + 17.5, 9.4, text_hi, 0.25);
            }
        }
    }

    // 4. BOTTOM-RIGHT: Single-Line Minimal Active Style Pill (or Droid Chassis Badge)
    let style_accent = if hud.pc_is_droid {
        cyan_bright
    } else {
        match hud.active_style {
            ActiveStyle::Force(_) => violet,
            ActiveStyle::Blaster(_) => amber,
            ActiveStyle::Unarmed(_) => emerald,
            ActiveStyle::NonJediMelee(_) => amber,
            ActiveStyle::Lightsaber(_) => cyan_bright,
        }
    };
    let pill_label_owned: String;
    let pill_label = if hud.pc_is_droid {
        hud.droid_chassis_title.as_str()
    } else if !hud.active_force_form_label.trim().is_empty() {
        pill_label_owned = format!("{} | {}", hud.style_header, hud.active_force_form_label.trim().to_ascii_uppercase());
        pill_label_owned.as_str()
    } else {
        hud.style_header.as_str()
    };
    let tw = measure_text(font, pill_label, 10.4, 0.30);
    let sw = (tw + 28.0).clamp(124.0, 340.0);
    let br_x = UI_W - sw - 26.0;
    let br_y = UI_H - 46.0;
    let br_rect = [br_x, br_y, sw, 28.0];
    push_rect(under, br_rect, obsidian);
    push_rect(over, [br_x, br_y, 3.0, 28.0], style_accent);
    push_border(under, br_rect, 0.9, border_dim);
    let tx = br_x + 3.0 + ((sw - 3.0 - tw) * 0.5).max(8.0);
    draw_text(text, over, font, pill_label, tx, br_y + 8.5, 10.4, text_hi, 0.30);

    if hud.hit_counter >= 3 {
        let ht = format!("{} HIT", hud.hit_counter);
        let hw = measure_text(font, &ht, 11.5, 0.45);
        draw_text(text, over, font, &ht, br_x + sw - hw - 4.0, br_y - 18.0, 11.5, amber, 0.45);
    }

    // 5. DIEGETIC INTERACT PROMPT: suppressed during active combat to keep the fight HUD clean
    // (out of combat, Combat-Only Mode hands 100% of interaction prompts back to vanilla KOTOR II!).
    if !hud.combat_mode
        && let Some((verb, target_name)) = &hud.interact_prompt
        && !hud.player_dead
    {
        draw_interact_prompt(verb, target_name, hud.hud_clock_s, font, under, over, text);
    }

    if hud.player_dead {
        draw_player_defeat_overlay(hud, font, over, text);
    }
}

// ============================================================================
// 6. Bullet-Time 8-Slice Radial Style Wheel Builder
// ============================================================================

fn build_radial_wheel(
    wheel: &RadialWheelState,
    unlocked_forms: &[bool; 7],
    weapon_kind: WeaponKind,
    font: Option<&FontAtlasData>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let cx = UI_W * 0.5;
    let cy = if wheel.is_layered() { UI_H * 0.485 } else { UI_H * 0.455 };
    let inner_r = 82.0;
    let outer_r = 204.0;

    let cyan = [0.20, 0.86, 0.74, 1.0];
    let cyan_bright = [0.36, 0.99, 0.86, 1.0];
    let amber = [0.96, 0.78, 0.34, 1.0];
    let text_hi = [0.88, 0.99, 0.96, 1.0];
    let text_mid = [0.52, 0.84, 0.78, 1.0];
    let text_locked = [0.28, 0.42, 0.42, 0.85];

    // Deep KOTOR II teal Focus Backdrop
    push_rect(over, [0.0, 0.0, UI_W, UI_H], [0.008, 0.028, 0.032, 0.62]);
    let vig_edge = [0.004, 0.016, 0.018, 0.50];
    let vig_zero = [0.004, 0.016, 0.018, 0.0];
    push_grad_rect(over, [0.0, 0.0, UI_W, 180.0], vig_edge, vig_zero);
    push_grad_rect(over, [0.0, UI_H - 180.0, UI_W, 180.0], vig_zero, vig_edge);
    push_horiz_grad_rect(over, [0.0, 0.0, 240.0, UI_H], vig_edge, vig_zero);
    push_horiz_grad_rect(over, [UI_W - 240.0, 0.0, 240.0, UI_H], vig_zero, vig_edge);

    push_disc(over, (cx, cy), outer_r + 56.0, [0.08, 0.44, 0.40, 0.10], 56);
    push_disc(over, (cx, cy), outer_r + 24.0, [0.12, 0.60, 0.54, 0.14], 56);
    push_ring(over, (cx, cy), outer_r + 14.0, 1.4, [0.24, 0.88, 0.76, 0.30], 64);

    // Outer & inner glow rings
    push_ring(over, (cx, cy), outer_r + 5.0, 2.0, [0.22, 0.86, 0.74, 0.48], 64);
    push_ring(over, (cx, cy), inner_r - 3.0, 1.6, [0.22, 0.86, 0.74, 0.58], 48);

    // 3-Page D-Pad / Bumper-Separated Style Wheel Path (Entry #130)
    if wheel.is_layered() {
        let tab_w = 176.0;
        let tab_h = 30.0;
        let tab_gap = 12.0;
        let total_tabs_w = tab_w * 3.0 + tab_gap * 2.0;
        let tab_x0 = cx - total_tabs_w * 0.5;
        let tab_y = 66.0;

        let dpad_hint = "D-PAD L/R OR RB: PAGE  |  STICK: AIM  |  A: LAYER  |  RELEASE LB: EQUIP";
        let dhw = measure_text(font, dpad_hint, 8.6, 0.18);
        draw_text(text, over, font, dpad_hint, cx - dhw * 0.5, tab_y - 16.0, 8.6, text_mid, 0.18);

        for (i, page) in StyleWheelPage::ALL.iter().enumerate() {
            let rx = tab_x0 + i as f32 * (tab_w + tab_gap);
            let rect = [rx, tab_y, tab_w, tab_h];
            let is_cur = wheel.page == *page;
            let fill = if is_cur {
                [0.055, 0.24, 0.24, 0.96]
            } else {
                [0.018, 0.054, 0.062, 0.84]
            };
            let border = if is_cur { amber } else { cyan };
            push_rect(over, rect, fill);
            push_border(over, rect, if is_cur { 1.6 } else { 1.0 }, border);
            if is_cur {
                push_rect(over, [rect[0] + 8.0, rect[1] + rect[3] - 3.0, rect[2] - 16.0, 2.6], amber);
            }
            let lbl = page.tab_title(weapon_kind);
            let lw = measure_text(font, lbl, 9.8, 0.24);
            draw_text(
                text,
                over,
                font,
                lbl,
                rect[0] + (rect[2] - lw) * 0.5,
                rect[1] + 9.0,
                9.8,
                if is_cur { text_hi } else { text_mid },
                0.24,
            );
        }

        let slices = &wheel.page_slices[wheel.page.index()];
        let count = slices.len().max(1);
        let slice_span = std::f32::consts::TAU / (count as f32);
        let gap = if count <= 4 { 0.042 } else { 0.028 };
        let segs = (36 / count).clamp(6, 20);
        let hovered_idx = wheel.hovered.min(slices.len().saturating_sub(1));

        for (idx, slice) in slices.iter().enumerate() {
            let mid_ang = -std::f32::consts::FRAC_PI_2 + idx as f32 * slice_span;
            let a0 = if count == 1 { -std::f32::consts::FRAC_PI_2 } else { mid_ang - slice_span * 0.5 + gap };
            let a1 = if count == 1 { -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU } else { mid_ang + slice_span * 0.5 - gap };
            let hovered = hovered_idx == idx;
            let active = slice.active;
            let unlocked = slice.unlocked;

            let fill = if !unlocked {
                if hovered { [0.06, 0.10, 0.11, 0.88] } else { [0.020, 0.042, 0.046, 0.82] }
            } else if hovered {
                [0.08, 0.36, 0.34, 0.95]
            } else if active {
                [0.04, 0.22, 0.22, 0.92]
            } else {
                [0.022, 0.078, 0.082, 0.88]
            };
            let r_out = if hovered && unlocked { outer_r + 6.0 } else { outer_r };
            push_arc_sector(over, (cx, cy), inner_r, r_out, a0, a1, fill, segs);
            if (hovered || active) && unlocked {
                let rim_col = if hovered { cyan_bright } else { amber };
                push_arc_sector(over, (cx, cy), r_out - 4.5, r_out, a0, a1, rim_col, segs);
            }

            let label_r = (inner_r + outer_r) * 0.51;
            let lx = cx + mid_ang.cos() * label_r;
            let ly = cy + mid_ang.sin() * label_r;

            let bw = measure_text(font, &slice.badge, 15.5, 0.5);
            draw_text(
                text,
                over,
                font,
                &slice.badge,
                lx - bw * 0.5,
                ly - 17.5,
                15.5,
                if !unlocked { text_locked } else if hovered { cyan_bright } else if active { amber } else { cyan },
                0.5,
            );

            let name = if unlocked { slice.short_name.as_str() } else { "LOCKED" };
            let sw = measure_text(font, name, 11.4, 0.26);
            draw_text(
                text,
                over,
                font,
                name,
                lx - sw * 0.5,
                ly + 4.0,
                11.4,
                if !unlocked { text_locked } else if hovered { text_hi } else { text_mid },
                0.26,
            );

            if active {
                let dot_r = inner_r + 10.0;
                push_disc(over, (cx + mid_ang.cos() * dot_r, cy + mid_ang.sin() * dot_r), 3.4, amber, 12);
            }
        }

        // Center KOTOR II terminal hub
        push_disc(over, (cx, cy), inner_r - 5.0, [0.016, 0.058, 0.062, 0.96], 48);
        push_ring(over, (cx, cy), inner_r - 5.0, 2.0, cyan, 48);
        if let Some((ax, ay)) = wheel.aim_dir {
            let p0 = (cx + ax * (inner_r - 10.0), cy + ay * (inner_r - 10.0));
            let p1 = (cx + ax * (inner_r + 7.0), cy + ay * (inner_r + 7.0));
            push_line(over, p0, p1, 2.8, cyan_bright);
        }

        let sel = wheel.hovered_slice();
        let sel_unlocked = sel.is_some_and(|s| s.unlocked);
        let badge = if sel_unlocked { "0.22X FOCUS" } else { "STYLE LOCKED" };
        let bw = measure_text(font, badge, 9.6, 0.45);
        draw_text(text, over, font, badge, cx - bw * 0.5, cy - 42.0, 9.6, if sel_unlocked { cyan_bright } else { amber }, 0.45);

        let main_lbl = sel.map_or("NONE", |s| s.short_name.as_str());
        let main_fit = truncate_text_to_width(font, main_lbl, 14.5, 0.45, (inner_r - 12.0) * 1.9);
        let mw = measure_text(font, &main_fit, 14.5, 0.45);
        draw_text(text, over, font, &main_fit, cx - mw * 0.5, cy - 20.0, 14.5, if sel_unlocked { text_hi } else { text_locked }, 0.45);

        let sub_lbl = wheel.page.tab_title(weapon_kind);
        let sw = measure_text(font, sub_lbl, 8.8, 0.25);
        draw_text(text, over, font, sub_lbl, cx - sw * 0.5, cy + 4.0, 8.8, amber, 0.25);

        if !wheel.layered_summary.is_empty() {
            let sum_fit = truncate_text_to_width(font, &wheel.layered_summary, 7.8, 0.14, (inner_r - 10.0) * 1.9);
            let sumw = measure_text(font, &sum_fit, 7.8, 0.14);
            draw_text(text, over, font, &sum_fit, cx - sumw * 0.5, cy + 22.0, 7.8, text_mid, 0.14);
        }

        // Bottom detail pill
        let full = sel.map_or("LAYERED COMBAT STYLES", |s| s.full_title.as_str());
        let tag = sel.map_or("STACK FEAT + WEAPON + FORCE FORMS", |s| s.tagline.as_str());
        let pill = [cx - 252.0, cy + outer_r + 16.0, 504.0, 48.0];
        push_rect(over, pill, [0.036, 0.056, 0.084, 0.94]);
        push_border(over, pill, 1.3, cyan);
        let fw = measure_text(font, full, 12.8, 0.42);
        draw_text(text, over, font, full, cx - fw * 0.5, pill[1] + 7.0, 12.8, text_hi, 0.42);
        let tag_fit = truncate_text_to_width(font, tag, 10.2, 0.22, pill[2] - 18.0);
        let tw = measure_text(font, &tag_fit, 10.2, 0.22);
        draw_text(text, over, font, &tag_fit, cx - tw * 0.5, pill[1] + 28.0, 10.2, cyan_bright, 0.22);
        return;
    }

    // Legacy 8-slice fallback when opened via `open_for` without layered page slices.

    // 8 Polar Sectors (Forms I–VII show `[LOCKED]` until learned via KOTOR II leveling or unlocked in `4. BUILD`!)
    let slice_span = std::f32::consts::FRAC_PI_4;
    let gap = 0.032;
    let is_style_unlocked = |style: WheelStyle| -> bool {
        match style {
            WheelStyle::Unarmed => true,
            WheelStyle::Form(f) => {
                let fi = LightsaberForm::ALL.iter().position(|&x| x == f).unwrap_or(0);
                unlocked_forms[fi]
            }
        }
    };
    for (idx, &style) in WheelStyle::ALL.iter().enumerate() {
        let mid_ang = -std::f32::consts::FRAC_PI_2 + idx as f32 * slice_span;
        let a0 = mid_ang - slice_span * 0.5 + gap;
        let a1 = mid_ang + slice_span * 0.5 - gap;
        let hovered = wheel.hovered == idx;
        let active = wheel.active == idx;
        let unlocked = is_style_unlocked(style);

        let fill = if !unlocked {
            if hovered { [0.06, 0.10, 0.11, 0.88] } else { [0.020, 0.042, 0.046, 0.82] }
        } else if hovered {
            [0.08, 0.36, 0.34, 0.95]
        } else if active {
            [0.04, 0.22, 0.22, 0.92]
        } else {
            [0.022, 0.078, 0.082, 0.88]
        };
        let r_out = if hovered && unlocked { outer_r + 6.0 } else { outer_r };
        push_arc_sector(over, (cx, cy), inner_r, r_out, a0, a1, fill, 12);

        if (hovered || active) && unlocked {
            let rim_col = if hovered { cyan_bright } else { amber };
            push_arc_sector(over, (cx, cy), r_out - 4.5, r_out, a0, a1, rim_col, 12);
        }

        let label_r = (inner_r + outer_r) * 0.51;
        let lx = cx + mid_ang.cos() * label_r;
        let ly = cy + mid_ang.sin() * label_r;

        let num = style.short_num();
        let nw = measure_text(font, num, 18.0, 0.6);
        draw_text(
            text,
            over,
            font,
            num,
            lx - nw * 0.5,
            ly - 18.5,
            18.0,
            if !unlocked { text_locked } else if hovered { cyan_bright } else if active { amber } else { cyan },
            0.6,
        );

        let name = if unlocked { style.short_name() } else { "LOCKED" };
        let sw = measure_text(font, name, 12.2, 0.32);
        draw_text(
            text,
            over,
            font,
            name,
            lx - sw * 0.5,
            ly + 4.0,
            12.2,
            if !unlocked { text_locked } else if hovered { text_hi } else { text_mid },
            0.32,
        );

        if active {
            let dot_r = inner_r + 10.0;
            push_disc(over, (cx + mid_ang.cos() * dot_r, cy + mid_ang.sin() * dot_r), 3.2, amber, 12);
        }
    }

    // Center KOTOR II teal terminal hub with active focus details
    push_disc(over, (cx, cy), inner_r - 5.0, [0.016, 0.058, 0.062, 0.96], 48);
    push_ring(over, (cx, cy), inner_r - 5.0, 2.0, cyan, 48);

    if let Some((ax, ay)) = wheel.aim_dir {
        let p0 = (cx + ax * (inner_r - 10.0), cy + ay * (inner_r - 10.0));
        let p1 = (cx + ax * (inner_r + 7.0), cy + ay * (inner_r + 7.0));
        push_line(over, p0, p1, 2.8, cyan_bright);
    }

    let sel = wheel.selected_style();
    let sel_unlocked = is_style_unlocked(sel);
    let badge = if sel_unlocked { "0.22X FOCUS" } else { "FORM LOCKED" };
    let bw = measure_text(font, badge, 10.5, 0.55);
    draw_text(text, over, font, badge, cx - bw * 0.5, cy - 38.0, 10.5, if sel_unlocked { cyan_bright } else { amber }, 0.55);

    let main_lbl = sel.short_name();
    let mw = measure_text(font, main_lbl, 16.5, 0.7);
    draw_text(text, over, font, main_lbl, cx - mw * 0.5, cy - 17.0, 16.5, if sel_unlocked { text_hi } else { text_locked }, 0.7);

    let sub_lbl = if matches!(sel, WheelStyle::Unarmed) { "MARTIAL ARTS" } else { "LIGHTSABER FORM" };
    let sw = measure_text(font, sub_lbl, 10.0, 0.35);
    draw_text(text, over, font, sub_lbl, cx - sw * 0.5, cy + 7.0, 10.0, amber, 0.35);

    let rel_lbl = "RELEASE TO EQUIP";
    let rw = measure_text(font, rel_lbl, 9.5, 0.3);
    draw_text(text, over, font, rel_lbl, cx - rw * 0.5, cy + 25.0, 9.5, text_mid, 0.3);

    // Bottom detail pill cleanly positioned at y = cy + outer_r + 16.0 (~548..596, height 48)
    // with generous breathing room above the bottom footer and cleanly clearing the top enemy bar!
    let full = sel.full_title();
    let tag = sel.tagline();
    let pill = [cx - 228.0, cy + outer_r + 16.0, 456.0, 48.0];
    push_rect(over, pill, [0.036, 0.056, 0.084, 0.94]);
    push_border(over, pill, 1.3, cyan);
    let fw = measure_text(font, full, 13.5, 0.55);
    draw_text(text, over, font, full, cx - fw * 0.5, pill[1] + 7.0, 13.5, text_hi, 0.55);
    let tw = measure_text(font, tag, 11.0, 0.3);
    draw_text(text, over, font, tag, cx - tw * 0.5, pill[1] + 28.0, 11.0, cyan_bright, 0.3);
}

// ============================================================================
// 7. 4-Tab Overlay Sub-Builders (Controller / Keyboard / Movelist / Stats)
// ============================================================================

/// Helper formatting the 5 live `RB + X/Y/A/B/LT` (`F2..F6`) Force Power OR Non-Jedi Tech slot names.
fn live_rb_slot_labels(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    is_jedi: bool,
) -> [String; 5] {
    if is_jedi {
        let mut out: [String; 5] = Default::default();
        if build_ctx.campaign_synced {
            for (i, slot_opt) in build_ctx.force_slots.iter().enumerate() {
                out[i] = match slot_opt {
                    Some(p) => {
                        let t = build_ctx.known_power_tiers[p.index()].clamp(1, p.max_tier());
                        p.hud_short_name(t).to_string()
                    }
                    None => "---".to_string(),
                };
            }
        } else {
            for (i, &p) in state.controls.force_loadout.iter().enumerate() {
                let t = stats.force_tiers.tier_of(p);
                out[i] = p.hud_short_name(t).to_string();
            }
        }
        out
    } else {
        [
            "THERMAL".to_string(),
            "CONCUSS".to_string(),
            "CRYOBAN".to_string(),
            "SHIELD".to_string(),
            "STIM".to_string(),
        ]
    }
}

fn build_controller_callouts(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    is_jedi: bool,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let cyan = [0.45, 0.80, 0.93, 1.0];
    let cyan_bright = [0.55, 0.93, 1.0, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let amber_soft = [0.94, 0.74, 0.36, 0.16];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_dim = [0.44, 0.54, 0.62, 1.0];
    let slots = live_rb_slot_labels(state, stats, build_ctx, is_jedi);

    for (idx, spec) in CALLOUTS.iter().enumerate() {
        let live = state.live_pad.as_ref().is_some_and(|f| spec.live_probe.is_active(f));
        let selected = state.selected_callout == idx;
        let hovered = state.hovered_callout == Some(idx);
        let awaiting = spec.action.is_some_and(|a| state.awaiting == Some(RebindTarget::Pad(a)));

        let accent = if awaiting {
            amber
        } else if live {
            cyan_bright
        } else if selected || hovered {
            cyan
        } else {
            [0.45, 0.72, 0.84, 0.55]
        };

        let dot = diag_point(spec.anchor_uv.0, spec.anchor_uv.1);
        if live || awaiting {
            push_disc(solid_over, dot, 14.0, [accent[0], accent[1], accent[2], 0.22], 20);
            push_disc(solid_over, dot, 8.5, [accent[0], accent[1], accent[2], 0.40], 18);
        } else {
            push_disc(solid_over, dot, 7.5, [0.04, 0.06, 0.09, 0.75], 16);
        }
        push_ring(solid_over, dot, 5.5, 1.5, accent, 16);
        push_disc(solid_over, dot, 2.8, if live || awaiting { text_hi } else { accent }, 12);

        let card = spec.card_rect;
        let card_anchor = match spec.attach {
            CardSide::Left => (card[0] + card[2], card[1] + card[3] * 0.5),
            CardSide::Right => (card[0], card[1] + card[3] * 0.5),
            CardSide::Bottom => (card[0] + card[2] * 0.5, card[1]),
        };
        let mut pts = Vec::with_capacity(spec.elbows.len() + 2);
        pts.push(dot);
        pts.extend_from_slice(spec.elbows);
        pts.push(card_anchor);
        let line_w = if live || awaiting || selected { 2.0 } else { 1.35 };
        for seg in pts.windows(2) {
            push_line(solid_over, seg[0], seg[1], line_w, accent);
        }
        push_disc(solid_over, card_anchor, 2.5, accent, 10);

        let card_fill = if awaiting {
            amber_soft
        } else if live {
            [0.45, 0.85, 0.98, 0.22]
        } else if selected || hovered {
            [0.09, 0.14, 0.20, 0.95]
        } else {
            [0.065, 0.092, 0.130, 0.88]
        };
        push_rect(solid_over, card, card_fill);
        push_border(solid_over, card, if selected || live || awaiting { 1.5 } else { 1.0 }, accent);
        match spec.attach {
            CardSide::Left => push_rect(solid_over, [card[0] + card[2] - 3.0, card[1], 3.0, card[3]], accent),
            CardSide::Right => push_rect(solid_over, [card[0], card[1], 3.0, card[3]], accent),
            CardSide::Bottom => push_rect(solid_over, [card[0], card[1], card[2], 3.0], accent),
        }

        // Dynamic live primary/sub-labels reflecting the active Force OR Non-Jedi Tech bar!
        let dyn_primary: String;
        let dyn_sub: String;
        let (primary_resolved, sub_resolved): (&str, &str) = match spec.action {
            Some(PadAction::FormNext) => {
                dyn_primary = if is_jedi {
                    "NEXT TARGET / FORCE CAST".to_string()
                } else {
                    "NEXT TARGET / TECH GADGETS".to_string()
                };
                dyn_sub = format!("TAP: NEXT | +X {} | +Y {} | +A {} | +B {}", slots[0], slots[1], slots[2], slots[3]);
                (&dyn_primary, &dyn_sub)
            }
            Some(PadAction::GuardFocus) => {
                dyn_sub = format!("LT+A: BAR | LT+B: GREN | RB+LT: {}", slots[4]);
                (spec.fixed_label, &dyn_sub)
            }
            Some(PadAction::LightAttack) => {
                dyn_sub = format!("40MS TREE | RB+X {}", slots[0]);
                (spec.fixed_label, &dyn_sub)
            }
            Some(PadAction::HeavyAttack) => {
                dyn_sub = format!("X-Y / X-X-Y / FINISHER | RB+Y {}", slots[1]);
                (spec.fixed_label, &dyn_sub)
            }
            Some(PadAction::Interact) => {
                dyn_primary = format!("INTERACT / RB+A {}", slots[2]);
                dyn_sub = format!("DOOR / MENU | RB+A {}", slots[2]);
                (&dyn_primary, &dyn_sub)
            }
            Some(PadAction::Evade) => {
                dyn_sub = format!("DEX-SCALED L/R/BACK | RB+B {}", slots[3]);
                (spec.fixed_label, &dyn_sub)
            }
            _ => (spec.fixed_label, spec.sub_label),
        };

        let (badge_txt, primary_txt) = if let Some(action) = spec.action {
            let b = state.controls.pad_bind(action).badge();
            let p = if awaiting { "PRESS ANY BUTTON..." } else { primary_resolved };
            (b, p)
        } else {
            (spec.badge, primary_resolved)
        };

        let badge_w = (measure_text(font, badge_txt, 11.5, 0.5) + 14.0).max(38.0);
        let badge_h = 22.0;
        let badge_y = card[1] + (card[3] - badge_h) * 0.5;
        let (badge_x, text_x) = match spec.attach {
            CardSide::Left => (card[0] + card[2] - badge_w - 10.0, card[0] + 10.0),
            _ => (card[0] + 10.0, card[0] + badge_w + 16.0),
        };
        let badge_rect = [badge_x, badge_y, badge_w, badge_h];
        push_rect(solid_over, badge_rect, [0.11, 0.17, 0.24, 0.96]);
        push_border(solid_over, badge_rect, 1.0, accent);
        let bw = measure_text(font, badge_txt, 11.0, 0.4);
        draw_text(
            text_quads,
            solid_over,
            font,
            badge_txt,
            badge_rect[0] + (badge_rect[2] - bw) * 0.5,
            badge_rect[1] + 5.0,
            11.0,
            if awaiting { amber } else { cyan_bright },
            0.4,
        );

        let has_sub = !sub_resolved.is_empty() && !awaiting;
        let main_y = if has_sub { card[1] + 9.0 } else { card[1] + (card[3] - 12.5) * 0.5 };
        let main_color = if awaiting { amber } else { text_hi };
        let max_text_x = if spec.attach == CardSide::Left {
            let pw = measure_text(font, primary_txt, 12.0, 0.4);
            (badge_x - 10.0 - pw).max(card[0] + 8.0)
        } else {
            text_x
        };
        draw_text(text_quads, solid_over, font, primary_txt, max_text_x, main_y, 12.0, main_color, 0.4);
        if has_sub {
            let sub_x = if spec.attach == CardSide::Left {
                let sw = measure_text(font, sub_resolved, 9.2, 0.26);
                (badge_x - 10.0 - sw).max(card[0] + 8.0)
            } else {
                text_x
            };
            draw_text(text_quads, solid_over, font, sub_resolved, sub_x, main_y + 18.0, 9.2, text_dim, 0.26);
        }
    }
}

fn build_keyboard_tab(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    is_jedi: bool,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.16, 0.68, 0.62, 0.42];
    let cyan = [0.18, 0.84, 0.72, 1.0];
    let cyan_bright = [0.34, 0.98, 0.84, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let amber_soft = [0.94, 0.74, 0.36, 0.16];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];

    draw_text(text_quads, solid_over, font, "COMBAT & EVADE ACTIONS (CLICK TO REBIND)", 72.0, 110.0, 11.5, cyan, 0.6);
    draw_text(text_quads, solid_over, font, "LIGHTSABER FORMS & SYSTEM", 660.0, 110.0, 11.5, cyan, 0.6);

    for (idx, &action) in KeyAction::ALL.iter().enumerate() {
        let rect = key_row_rect(idx);
        let selected = state.selected_key_row == idx;
        let hovered = state.hovered_key_row == Some(idx);
        let awaiting = state.awaiting == Some(RebindTarget::Key(action));
        let accent = if awaiting { amber } else if selected || hovered { cyan } else { border_dim };
        let fill = if awaiting {
            amber_soft
        } else if selected || hovered {
            [0.09, 0.14, 0.21, 0.94]
        } else {
            [0.06, 0.088, 0.125, 0.85]
        };
        push_rect(solid_over, rect, fill);
        push_border(solid_over, rect, if selected || awaiting { 1.5 } else { 1.0 }, accent);
        draw_text(text_quads, solid_over, font, action.label(), rect[0] + 14.0, rect[1] + 13.0, 12.0, if awaiting { amber } else { text_hi }, 0.4);

        let key_txt = if awaiting { "PRESS ANY KEY..." } else { keycode_name(state.controls.key_bind(action)) };
        let cap_w = (measure_text(font, key_txt, 11.5, 0.5) + 22.0).max(68.0);
        let cap_rect = [rect[0] + rect[2] - cap_w - 10.0, rect[1] + 6.0, cap_w, rect[3] - 12.0];
        push_rect(solid_over, cap_rect, [0.11, 0.17, 0.24, 0.98]);
        push_border(solid_over, cap_rect, 1.0, accent);
        let kw = measure_text(font, key_txt, 11.5, 0.5);
        draw_text(text_quads, solid_over, font, key_txt, cap_rect[0] + (cap_rect[2] - kw) * 0.5, cap_rect[1] + 7.0, 11.5, if awaiting { amber } else { cyan_bright }, 0.5);
    }

    let slots = live_rb_slot_labels(state, stats, build_ctx, is_jedi);
    let info_rect = [656.0, 546.0, 556.0, 68.0];
    push_rect(solid_over, info_rect, [0.055, 0.082, 0.118, 0.88]);
    push_border(solid_over, info_rect, 1.0, border_dim);
    let hdr = if is_jedi {
        "LIVE EQUIPPED FORCE POWERS (F2 - F6 / RB + BTN)"
    } else {
        "NON-JEDI TECH & GRENADE HOTKEYS (F2 - F6 / RB + BTN)"
    };
    draw_text(text_quads, solid_over, font, hdr, info_rect[0] + 14.0, info_rect[1] + 8.0, 10.6, if is_jedi { cyan } else { amber }, 0.45);
    let f_line = format!("F2 {}  |  F3 {}  |  F4 {}  |  F5 {}  |  F6 {}", slots[0], slots[1], slots[2], slots[3], slots[4]);
    draw_text(text_quads, solid_over, font, &f_line, info_rect[0] + 14.0, info_rect[1] + 27.0, 10.0, text_hi, 0.25);
    draw_text(text_quads, solid_over, font, "HOLD V: STYLE WHEEL  |  T / MMB: LOCK TARGET  |  G: DUEL MODE  |  H: HUD", info_rect[0] + 14.0, info_rect[1] + 46.0, 10.0, text_mid, 0.3);
}

fn build_movelist_tab(
    _state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    is_jedi: bool,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.16, 0.68, 0.62, 0.42];
    let cyan = [0.18, 0.84, 0.72, 1.0];
    let cyan_bright = [0.34, 0.98, 0.84, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let violet = [0.70, 0.52, 1.0, 1.0];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];

    // Left Panel: Lightsaber & Gun-Fu Branching Combos
    let left_panel = [62.0, 116.0, 566.0, 496.0];
    push_rect(solid_over, left_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, left_panel, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, "LIGHTSABER & GUN-FU COMBOS (CLASS-GATED STYLES)", 78.0, 128.0, 12.0, cyan_bright, 0.55);
    push_rect(solid_over, [78.0, 148.0, 534.0, 1.0], border_dim);

    let saber_moves = [
        ("X", "DIAGONAL CUT / SNAP SHOT", "Fast opener (Flurry Shred / Rapid Shot)"),
        ("X - X", "REVERSE SWEEP / DOUBLE TAP", "Mid sweep / dual-pistol alternation"),
        ("X - X - X", "OBI-ANI TWIRL / SUPPRESS", "Flowing spin / blaster suppressive pin"),
        ("X - X - X - X", "RISING FLOURISH", "4-hit light finisher (Crit Momentum +6 FP)"),
        ("X - Y", "ATARU UPPERCUT / BLAST", "Quick heavy launcher / Power Blast"),
        ("X - X - Y", "MAUL WHIRLWIND / KATA", "360 cleave / <2.2m Gun-Kata vault-back"),
        ("X - X - X - Y", "DJEM SO CLEAVE / SNIPER", "Overhead slam / Hold Y Sniper Shot (4X)"),
        ("X - Y - X - X - Y", "HEART PIERCER (MAKASHI)", "5-hit finisher: high crit + posture crush"),
        ("Y  /  Y - Y", "HEAVY / POWER ATTACK", "1.65X poise break + late-windup hyper-armor"),
        ("B + FWD / ROLL", "FORCE VAULT / QUICK-DRAW", "Vault flank crit OR Roll +20% Quick-Draw"),
    ];
    for (i, &(seq, name, desc)) in saber_moves.iter().enumerate() {
        let y = 160.0 + i as f32 * 44.0;
        let row = [76.0, y, 538.0, 38.0];
        push_rect(solid_over, row, if i % 2 == 0 { [0.068, 0.102, 0.148, 0.86] } else { [0.056, 0.084, 0.122, 0.72] });
        push_border(solid_over, row, 1.0, [0.42, 0.66, 0.78, 0.18]);
        let badge = [row[0] + 8.0, y + 7.0, 148.0, 24.0];
        push_rect(solid_over, badge, [0.10, 0.17, 0.24, 0.96]);
        push_border(solid_over, badge, 1.0, cyan);
        let sw = measure_text(font, seq, 10.5, 0.4);
        draw_text(text_quads, solid_over, font, seq, badge[0] + (badge[2] - sw) * 0.5, badge[1] + 6.0, 10.5, cyan_bright, 0.4);
        draw_text(text_quads, solid_over, font, name, row[0] + 168.0, y + 6.0, 11.2, text_hi, 0.38);
        draw_text(text_quads, solid_over, font, desc, row[0] + 168.0, y + 22.0, 9.2, text_mid, 0.28);
    }

    // Right Top Panel: 4 Unarmed Martial Arts Disciplines (Decoupled from Saber Forms!)
    let rt_panel = [648.0, 116.0, 570.0, 280.0];
    push_rect(solid_over, rt_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, rt_panel, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, "UNARMED MARTIAL ARTS (4 DISCIPLINES: [ / ] OR LB/RB)", 664.0, 128.0, 11.8, amber, 0.5);
    push_rect(solid_over, [664.0, 148.0, 538.0, 1.0], border_dim);

    let unarmed_moves = [
        ("ECHANI BOXING", "JAB -> CROSS -> HOOK -> UPPERCUT / ROUNDHOUSE"),
        ("WING CHUN", "PALM -> JAB -> ELBOW -> BACKFIST + TEEP STOP"),
        ("TEMPEST CAPOEIRA", "LOW SWEEP -> SIDEKICK -> ROUNDHOUSE -> 360 HEEL"),
        ("TERAS KASI", "EIGHT LIMBS: ELBOW -> SWITCH-KNEE -> CRUSH"),
        ("X - X - Y", "SILAT DRAGON SWEEP (LEG TRIP STAGGER)"),
        ("Y  /  Y - Y", "SWITCH-KNEE -> 360 SPINNING HEEL FINISHER"),
        ("EVADE -> X / Y", "DODGE COUNTER CROSS / SWEEP"),
    ];
    for (i, &(seq, name)) in unarmed_moves.iter().enumerate() {
        let y = 158.0 + i as f32 * 33.0;
        let row = [662.0, y, 542.0, 28.0];
        push_rect(solid_over, row, if i % 2 == 0 { [0.068, 0.102, 0.148, 0.86] } else { [0.056, 0.084, 0.122, 0.72] });
        let badge = [row[0] + 6.0, y + 4.0, 138.0, 20.0];
        push_rect(solid_over, badge, [0.16, 0.13, 0.06, 0.96]);
        push_border(solid_over, badge, 1.0, amber);
        let sw = measure_text(font, seq, 9.6, 0.25);
        draw_text(text_quads, solid_over, font, seq, badge[0] + (badge[2] - sw) * 0.5, badge[1] + 4.5, 9.6, amber, 0.25);
        draw_text(text_quads, solid_over, font, name, row[0] + 154.0, y + 8.0, 10.0, text_hi, 0.35);
    }

    // Right Bottom Panel: Live Dynamic 5-Slot Force Powers OR Non-Jedi Tech & Grenade Bar!
    let rb_panel = [648.0, 408.0, 570.0, 204.0];
    push_rect(solid_over, rb_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, rb_panel, 1.0, if is_jedi { cyan } else { amber });
    let rb_title = if is_jedi {
        "LIVE 5-SLOT FORCE LOADOUT (HOLD RB + BTN  /  F2 - F6)"
    } else {
        "LIVE 5-SLOT NON-JEDI TECH & GRENADES (RB + BTN  /  F2 - F6)"
    };
    draw_text(text_quads, solid_over, font, rb_title, 664.0, 420.0, 11.5, if is_jedi { violet } else { amber }, 0.45);
    push_rect(solid_over, [664.0, 439.0, 538.0, 1.0], border_dim);

    let btn_tags = ["RB+X / F2", "RB+Y / F3", "RB+A / F4", "RB+B / F5", "RB+LT / F6"];
    if is_jedi {
        for (i, slot_opt) in build_ctx.force_slots.iter().enumerate() {
            let y = 448.0 + i as f32 * 31.0;
            draw_text(text_quads, solid_over, font, btn_tags[i], 666.0, y + 5.0, 9.8, cyan_bright, 0.28);
            if let Some(pwr) = *slot_opt {
                let tier = if build_ctx.campaign_synced {
                    build_ctx.known_power_tiers[pwr.index()].clamp(1, pwr.max_tier())
                } else {
                    stats.force_tiers.tier_of(pwr)
                };
                let cost = stats.effective_fp_cost(pwr);
                let title = format!("{} (T{} | {:.0} FP)", pwr.tier_name(tier), tier, cost);
                draw_text(text_quads, solid_over, font, &title, 748.0, y + 5.0, 9.8, text_hi, 0.25);
                let desc: String = pwr.progression_summary().chars().take(36).collect();
                draw_text(text_quads, solid_over, font, &desc, 962.0, y + 5.0, 8.8, text_mid, 0.18);
            } else {
                draw_text(text_quads, solid_over, font, "[EMPTY SLOT — LEARN AT LEVEL-UP]", 748.0, y + 5.0, 9.4, text_mid, 0.22);
            }
        }
    } else {
        let tech_rows = [
            ("THERMAL DETONATOR", "5M AoE blast + knockback + guard break (8s)"),
            ("CONCUSSION GRENADE", "4.5M sonic stun 3.2s -> SNEAK ATTACK (6s)"),
            ("CRYOBAN GRENADE", "4.2M freeze -50% spd +15% crit vuln (7s)"),
            ("MANDALORIAN SHIELD", "Absorbs 120+4*LVL energy/blaster dmg (12s)"),
            ("HYPER-ADRENAL STIM", "+4 STR/DEX/CON, +18% tempo, +30% HP (14s)"),
        ];
        for (i, &(title, desc)) in tech_rows.iter().enumerate() {
            let y = 448.0 + i as f32 * 31.0;
            draw_text(text_quads, solid_over, font, btn_tags[i], 666.0, y + 5.0, 9.8, amber, 0.28);
            draw_text(text_quads, solid_over, font, title, 748.0, y + 5.0, 9.8, text_hi, 0.25);
            draw_text(text_quads, solid_over, font, desc, 938.0, y + 5.0, 8.8, text_mid, 0.18);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_stats_tab(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    _active_form: LightsaberForm,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.16, 0.68, 0.62, 0.42];
    let cyan = [0.18, 0.84, 0.72, 1.0];
    let cyan_bright = [0.34, 0.98, 0.84, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let emerald = [0.22, 0.82, 0.62, 1.0];
    let violet = [0.72, 0.54, 1.0, 1.0];
    let crimson = [0.92, 0.32, 0.34, 1.0];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];
    let text_dim = [0.44, 0.54, 0.62, 1.0];

    let profile = &build_ctx.profile;
    let elig = profile.eligibility();
    let unlocked = elig.unlocked_forms();
    let passives = profile.passives();
    let style_desc = build_ctx.active_style.descriptor();

    // === LEFT COLUMN TOP: Active Class + Prestige Class Header + 6 Live Attributes (`STR..CHA`) ===
    let class_str = match profile.prestige_class {
        Some(pc) => format!("{} {} / {} {}", profile.base_class.short_name(), profile.base_level, pc.short_name(), profile.prestige_level),
        None => format!("{} LV {}", profile.base_class.name().to_ascii_uppercase(), profile.base_level),
    };
    let cd_pct = ((1.0 - stats.force_power_cooldown_scale()) * 100.0).round() as i32;
    let precog_ac = stats.battle_precognition_ac_bonus();
    let tactical_atk = stats.tactical_insight_attack_bonus();
    let hdr = format!(
        "{} | GCD {:.2}S (CD {:+}%) | DC {}{}{}",
        class_str,
        stats.force_gcd_seconds(),
        -cd_pct,
        stats.force_dc(),
        if precog_ac > 0 { format!(" | +{}AC", precog_ac) } else { String::new() },
        if tactical_atk > 0 { format!(" | +{}ATK", tactical_atk) } else { String::new() }
    );
    draw_text(text_quads, solid_over, font, &hdr, 66.0, 112.0, 10.4, cyan_bright, 0.34);

    let valor_bonus = stats.valor_bonus();
    let cha_desc = if stats.feat_charisma_force_cadence {
        "Force reserve, DC & Force CD/GCD (RESONANCE)"
    } else {
        "Force reserve & DC (+Force CD w/ Resonance feat)"
    };
    let wis_desc = if stats.feat_battle_precognition {
        "Force DC, Force CD/GCD & Battle Precog (+AC)"
    } else {
        "Force DC, Force CD & Global Force Cooldown"
    };
    let int_desc = if stats.feat_tactical_insight {
        "Crit rate (+INT), parry +ms & Tactical Precog (+ATK)"
    } else {
        "Crit rate (+INT), parry +ms, weakpoint crit & tech"
    };
    let attrs = [
        ("STRENGTH", "Melee saber/unarmed dmg & poise crush", stats.str_base, stats.effective_str()),
        ("DEXTERITY", "Smooth dodge (m), finesse, blaster & crit", stats.dex_base, stats.effective_dex()),
        ("CONSTITUTION", "Max HP (+CON mod/lvl) & Guard Posture", stats.con_base, stats.effective_con()),
        ("INTELLIGENCE", int_desc, stats.int_base, stats.effective_int()),
        ("WISDOM", wis_desc, stats.wis_base, stats.effective_wis()),
        ("CHARISMA", cha_desc, stats.cha_base, stats.effective_cha()),
    ];

    for (idx, &(name, desc, base, eff)) in attrs.iter().enumerate() {
        let rect = stat_row_rect(idx);
        let selected = state.selected_stat_row == idx;
        let hovered = state.hovered_stat_row == Some(idx);
        let modif = CharacterCombatStats::ability_mod(eff);
        let accent = if selected || hovered { cyan } else { border_dim };
        let fill = if selected || hovered {
            [0.09, 0.14, 0.21, 0.94]
        } else {
            [0.058, 0.086, 0.124, 0.86]
        };
        push_rect(solid_over, rect, fill);
        push_border(solid_over, rect, if selected { 1.4 } else { 1.0 }, accent);
        if idx == 1 {
            push_rect(solid_over, [rect[0], rect[1], 3.5, rect[3]], cyan_bright);
        }

        draw_text(text_quads, solid_over, font, name, rect[0] + 12.0, rect[1] + 5.0, 10.8, text_hi, 0.40);
        draw_text(text_quads, solid_over, font, desc, rect[0] + 12.0, rect[1] + 20.0, 8.5, text_dim, 0.22);

        let score_txt = if valor_bonus > 0 {
            format!("{} (+{})={}", base, valor_bonus, eff)
        } else {
            format!("{eff}")
        };
        draw_text(
            text_quads,
            solid_over,
            font,
            &score_txt,
            rect[0] + 296.0,
            rect[1] + 10.5,
            12.5,
            if valor_bonus > 0 { amber } else { cyan_bright },
            0.35,
        );
        let mod_txt = format!("{:+}", modif);
        draw_text(text_quads, solid_over, font, &mod_txt, rect[0] + 410.0, rect[1] + 11.5, 11.5, text_mid, 0.35);

        if build_ctx.campaign_synced {
            let sync_box = [rect[0] + rect[2] - 96.0, rect[1] + 7.0, 86.0, 22.0];
            push_rect(solid_over, sync_box, [0.05, 0.14, 0.14, 0.88]);
            push_border(solid_over, sync_box, 1.0, emerald);
            let sw = measure_text(font, "SYNCED", 8.8, 0.30);
            draw_text(
                text_quads,
                solid_over,
                font,
                "SYNCED",
                sync_box[0] + (sync_box[2] - sw) * 0.5,
                sync_box[1] + 6.0,
                8.8,
                emerald,
                0.30,
            );
        } else {
            for (btn_rect, sym, is_hov) in [
                (stat_minus_rect(idx), "-", state.hovered_stat_btn == Some((idx, -1))),
                (stat_plus_rect(idx), "+", state.hovered_stat_btn == Some((idx, 1))),
            ] {
                push_rect(
                    solid_over,
                    btn_rect,
                    if is_hov { [0.16, 0.32, 0.44, 0.96] } else { [0.10, 0.16, 0.23, 0.96] },
                );
                push_border(solid_over, btn_rect, 1.1, if is_hov { cyan_bright } else { accent });
                let sw = measure_text(font, sym, 13.5, 0.35);
                draw_text(text_quads, solid_over, font, sym, btn_rect[0] + (btn_rect[2] - sw) * 0.5, btn_rect[1] + 5.5, 13.5, text_hi, 0.35);
            }
        }
    }

    // === LEFT COLUMN MID: Clickable Force Jump Aerial Enemy-Vault Toggle ===
    let fj = FORCE_JUMP_TOGGLE_RECT;
    let fj_on = stats.force_jump_unlocked;
    let fj_hov = state.hovered_force_jump_btn;
    let fj_fill = if fj_hov {
        [0.12, 0.22, 0.32, 0.96]
    } else if fj_on {
        [0.06, 0.14, 0.20, 0.92]
    } else {
        [0.055, 0.075, 0.105, 0.88]
    };
    let fj_border = if fj_hov { cyan_bright } else if fj_on { cyan } else { border_dim };
    push_rect(solid_over, fj, fj_fill);
    push_border(solid_over, fj, if fj_hov || fj_on { 1.3 } else { 1.0 }, fj_border);
    push_rect(solid_over, [fj[0], fj[1], 3.5, fj[3]], if fj_on { emerald } else { text_dim });
    draw_text(
        text_quads,
        solid_over,
        font,
        "FORCE JUMP VAULT   (B + FORWARD OVER LOCKED FOE -> FLANK CRIT)",
        fj[0] + 12.0,
        fj[1] + 8.5,
        9.8,
        if fj_on { text_hi } else { text_mid },
        0.30,
    );
    let fj_pill = [fj[0] + fj[2] - 110.0, fj[1] + 3.0, 100.0, 22.0];
    let (fj_lbl, fj_pfill, fj_pcol) = if fj_on {
        ("[ENABLED]", [0.08, 0.28, 0.22, 0.96], emerald)
    } else {
        ("[DISABLED]", [0.14, 0.12, 0.14, 0.92], text_dim)
    };
    push_rect(solid_over, fj_pill, fj_pfill);
    push_border(solid_over, fj_pill, 1.1, if fj_hov { cyan_bright } else { fj_pcol });
    let fj_tw = measure_text(font, fj_lbl, 10.0, 0.32);
    draw_text(
        text_quads,
        solid_over,
        font,
        fj_lbl,
        fj_pill[0] + (fj_pill[2] - fj_tw) * 0.5,
        fj_pill[1] + 5.5,
        10.0,
        if fj_on { emerald } else { text_mid },
        0.32,
    );

    // === LEFT COLUMN BOTTOM: Active Single Style + Unlocked/Locked Form Badges + Class Passives ===
    let breakdown = [64.0, 412.0, 564.0, 208.0];
    push_rect(solid_over, breakdown, [0.052, 0.078, 0.114, 0.90]);
    push_border(solid_over, breakdown, 1.1, cyan);
    let style_hdr = format!("ACTIVE SINGLE STYLE: {}  ({:.2}X TEMPO)", style_desc.name, style_desc.tempo);
    draw_text(text_quads, solid_over, font, &style_hdr, breakdown[0] + 12.0, breakdown[1] + 7.0, 10.4, cyan_bright, 0.36);
    push_rect(solid_over, [breakdown[0] + 12.0, breakdown[1] + 22.0, breakdown[2] - 24.0, 1.0], border_dim);

    let sp_short: String = style_desc.superpower.to_ascii_uppercase().chars().take(64).collect();
    let rs_short: String = style_desc.restriction.to_ascii_uppercase().chars().take(64).collect();
    draw_text(text_quads, solid_over, font, &format!("+ {sp_short}"), breakdown[0] + 12.0, breakdown[1] + 28.0, 8.8, emerald, 0.22);
    draw_text(text_quads, solid_over, font, &format!("- {rs_short}"), breakdown[0] + 12.0, breakdown[1] + 42.0, 8.8, amber, 0.22);

    let mod_strip = format!(
        "CRIT {:.1}X | DEF {:+}/{:+} | PARRY {:.0}MS | FP REGEN {:.1}/S | POISE {:.2}X",
        style_desc.crit_mult,
        style_desc.def_1v1,
        style_desc.def_crowd,
        style_desc.base_parry_window_ms(),
        style_desc.combat_fp_regen_per_s(),
        style_desc.guard_break_mult
    );
    draw_text(text_quads, solid_over, font, &mod_strip, breakdown[0] + 12.0, breakdown[1] + 58.0, 9.0, text_hi, 0.25);

    // Unlocked / Locked Form Badges (7 Saber Forms + 4 Force Forms)
    push_rect(solid_over, [breakdown[0] + 12.0, breakdown[1] + 75.0, breakdown[2] - 24.0, 1.0], border_dim);
    draw_text(text_quads, solid_over, font, "CLASS FORM ELIGIBILITY (SABER I-VII  |  FORCE FORMS):", breakdown[0] + 12.0, breakdown[1] + 81.0, 8.8, text_mid, 0.25);

    let saber_romans = ["I", "II", "III", "IV", "V", "VI", "VII"];
    for (i, &rom) in saber_romans.iter().enumerate() {
        let bx = breakdown[0] + 12.0 + i as f32 * 44.0;
        let br = [bx, breakdown[1] + 97.0, 39.0, 20.0];
        let is_ok = unlocked.lightsaber[i] && stats.unlocked_forms[i];
        let is_act = matches!(build_ctx.active_style, ActiveStyle::Lightsaber(f) if f == LightsaberForm::ALL[i]);
        let fill = if is_act {
            [0.10, 0.34, 0.38, 0.96]
        } else if is_ok {
            [0.05, 0.20, 0.18, 0.90]
        } else {
            [0.07, 0.06, 0.08, 0.78]
        };
        let bcol = if is_act { amber } else if is_ok { emerald } else { [0.35, 0.24, 0.26, 0.55] };
        push_rect(solid_over, br, fill);
        push_border(solid_over, br, if is_act { 1.4 } else { 1.0 }, bcol);
        let tw = measure_text(font, rom, 9.5, 0.3);
        draw_text(text_quads, solid_over, font, rom, br[0] + (br[2] - tw) * 0.5, br[1] + 4.5, 9.5, if is_ok { text_hi } else { crimson }, 0.3);
    }

    let ff_tags = ["CH", "AF", "PO", "MA"];
    for (i, &tag) in ff_tags.iter().enumerate() {
        let bx = breakdown[0] + 336.0 + i as f32 * 54.0;
        let br = [bx, breakdown[1] + 97.0, 48.0, 20.0];
        let is_ok = unlocked.force[i];
        let is_act = matches!(build_ctx.active_style, ActiveStyle::Force(f) if f == ForceFormKind::ALL[i]);
        let fill = if is_act {
            [0.24, 0.14, 0.38, 0.96]
        } else if is_ok {
            [0.12, 0.10, 0.24, 0.90]
        } else {
            [0.07, 0.06, 0.08, 0.78]
        };
        let bcol = if is_act { amber } else if is_ok { violet } else { [0.35, 0.24, 0.26, 0.55] };
        push_rect(solid_over, br, fill);
        push_border(solid_over, br, if is_act { 1.4 } else { 1.0 }, bcol);
        let tw = measure_text(font, tag, 9.5, 0.3);
        draw_text(text_quads, solid_over, font, tag, br[0] + (br[2] - tw) * 0.5, br[1] + 4.5, 9.5, if is_ok { text_hi } else { crimson }, 0.3);
    }

    // Active Class Passives Summary!
    push_rect(solid_over, [breakdown[0] + 12.0, breakdown[1] + 124.0, breakdown[2] - 24.0, 1.0], border_dim);
    draw_text(text_quads, solid_over, font, "ACTIVE CLASS PASSIVES & COMBAT STATS:", breakdown[0] + 12.0, breakdown[1] + 130.0, 8.8, cyan, 0.28);

    let mut passive_parts: Vec<String> = Vec::new();
    if passives.sneak_attack_dice > 0 {
        passive_parts.push(format!("SNEAK {}D6", passives.sneak_attack_dice));
    }
    if passives.force_focus_dc > 0 {
        passive_parts.push(format!("FOCUS +{} DC", passives.force_focus_dc));
    }
    if passives.inner_strength_or_ignore_pain_dr_pct > 0.0 {
        passive_parts.push(format!("DR {:.0}%", passives.inner_strength_or_ignore_pain_dr_pct * 100.0));
    }
    if passives.increase_melee_dmg > 0 || passives.increase_combat_dmg > 0 {
        passive_parts.push(format!("+{} COMBAT DMG", passives.increase_melee_dmg + passives.increase_combat_dmg));
    }
    if passives.precise_shot_tier > 0 {
        passive_parts.push(format!("PRECISE SHOT {}", passives.precise_shot_tier));
    }
    if passives.unarmed_specialist_dice > 0 {
        passive_parts.push(format!("UNARMED +{}D6", passives.unarmed_specialist_dice));
    }
    if passives.has_force_deflection {
        passive_parts.push("FORCE DEFLECT".to_string());
    }
    if passives.inspire_followers > 0 {
        passive_parts.push(format!("INSPIRE T{}", passives.inspire_followers));
    }
    if passives.evasion {
        passive_parts.push("EVASION".to_string());
    }
    if passives.has_force_jump {
        passive_parts.push("FORCE JUMP".to_string());
    }
    if passive_parts.is_empty() {
        passive_parts.push("STANDARD CLASS TRAINING".to_string());
    }
    let p_line1: String = passive_parts.iter().take(4).cloned().collect::<Vec<_>>().join("  |  ");
    draw_text(text_quads, solid_over, font, &p_line1, breakdown[0] + 12.0, breakdown[1] + 145.0, 8.8, text_hi, 0.22);
    let pool_line = if build_ctx.campaign_synced {
        let weapon_lbl = match build_ctx.weapon_kind {
            WeaponKind::Unarmed => "UNARMED",
            WeaponKind::MeleeOneHand => "1H MELEE",
            WeaponKind::MeleeTwoHand => "2H MELEE",
            WeaponKind::MeleeDualWield => "DUAL MELEE",
            WeaponKind::LightsaberSingle => "SINGLE SABER",
            WeaponKind::LightsaberDouble => "SABERSTAFF",
            WeaponKind::LightsaberDual => "DUAL SABERS",
            WeaponKind::BlasterPistol => "BLASTER PISTOL",
            WeaponKind::BlasterDualPistols => "DUAL PISTOLS",
            WeaponKind::BlasterRifle => "BLASTER RIFLE",
            WeaponKind::HeavyRepeater => "HEAVY REPEATER",
        };
        format!(
            "HP {:.0}/{:.0}  |  FP {:.0}/{:.0}  |  WEAPON: {}  (EQUIP VIA [I])",
            stats.hp.ceil(),
            stats.max_hp,
            stats.fp.floor(),
            stats.max_fp,
            weapon_lbl,
        )
    } else {
        format!(
            "HP {:.0}/{:.0}  |  FP {:.0}/{:.0}  |  QUICK WEAPON LOADOUT (CLICK):",
            stats.hp.ceil(),
            stats.max_hp,
            stats.fp.floor(),
            stats.max_fp,
        )
    };
    draw_text(text_quads, solid_over, font, &pool_line, breakdown[0] + 12.0, breakdown[1] + 162.0, 8.8, emerald, 0.22);

    if build_ctx.campaign_synced {
        let sync_pill = [breakdown[0] + 12.0, breakdown[1] + 178.0, breakdown[2] - 24.0, 22.0];
        push_rect(solid_over, sync_pill, [0.04, 0.16, 0.16, 0.92]);
        push_border(solid_over, sync_pill, 1.1, emerald);
        draw_text(
            text_quads,
            solid_over,
            font,
            "LIVE CAMPAIGN CHARACTER SHEET (SYNCED FROM KOTOR II)",
            sync_pill[0] + 10.0,
            sync_pill[1] + 5.5,
            9.2,
            cyan_bright,
            0.30,
        );
    } else {
        for (w_idx, &(lbl, kind)) in QUICK_WEAPON_LOADOUTS.iter().enumerate() {
            let wr = build_weapon_loadout_btn_rect(w_idx);
            let active = build_ctx.weapon_kind == kind;
            let hovered = state.hovered_weapon_btn == Some(w_idx);
            let fill = if active {
                [0.10, 0.30, 0.34, 0.96]
            } else if hovered {
                [0.14, 0.22, 0.30, 0.95]
            } else {
                [0.055, 0.088, 0.125, 0.90]
            };
            let bcol = if active { amber } else if hovered { cyan_bright } else { border_dim };
            push_rect(solid_over, wr, fill);
            push_border(solid_over, wr, if active || hovered { 1.3 } else { 1.0 }, bcol);
            let lw = measure_text(font, lbl, 8.0, 0.22);
            draw_text(
                text_quads,
                solid_over,
                font,
                lbl,
                wr[0] + (wr[2] - lw) * 0.5,
                wr[1] + 6.0,
                8.0,
                if active { amber } else if hovered { cyan_bright } else { text_hi },
                0.22,
            );
        }
    }

    // === RIGHT COLUMN TOP: Single-Slot Force Form Selector (Class-Gated!) ===
    let ff_panel = [648.0, 112.0, 568.0, 86.0];
    push_rect(solid_over, ff_panel, [0.052, 0.078, 0.114, 0.88]);
    push_border(solid_over, ff_panel, 1.0, violet);
    draw_text(
        text_quads,
        solid_over,
        font,
        "SINGLE-SLOT FORCE FORM (REPLACES ACTIVE SABER FORM WHEN EQUIPPED)",
        ff_panel[0] + 14.0,
        ff_panel[1] + 8.0,
        9.8,
        violet,
        0.35,
    );

    for (idx, &form) in ForceForm::ALL.iter().enumerate() {
        let br = force_form_btn_rect(idx);
        let form_allowed = match form {
            ForceForm::None => true,
            ForceForm::Channel => unlocked.force[0],
            ForceForm::Affinity => unlocked.force[1],
            ForceForm::Potency => unlocked.force[2],
            ForceForm::Mastery => unlocked.force[3],
        };
        let active = match form {
            ForceForm::None => !matches!(build_ctx.active_style, ActiveStyle::Force(_)),
            ForceForm::Channel => matches!(build_ctx.active_style, ActiveStyle::Force(ForceFormKind::Channel)),
            ForceForm::Affinity => matches!(build_ctx.active_style, ActiveStyle::Force(ForceFormKind::Affinity)),
            ForceForm::Potency => matches!(build_ctx.active_style, ActiveStyle::Force(ForceFormKind::Potency)),
            ForceForm::Mastery => matches!(build_ctx.active_style, ActiveStyle::Force(ForceFormKind::Mastery)),
        };
        let hovered = state.hovered_fform_btn == Some(idx);
        let fill = if !form_allowed {
            [0.05, 0.05, 0.07, 0.80]
        } else if active {
            [0.24, 0.14, 0.36, 0.96]
        } else if hovered {
            [0.14, 0.18, 0.26, 0.94]
        } else {
            [0.07, 0.10, 0.15, 0.90]
        };
        let bcol = if !form_allowed {
            [0.36, 0.20, 0.22, 0.55]
        } else if active {
            violet
        } else if hovered {
            cyan_bright
        } else {
            border_dim
        };
        push_rect(solid_over, br, fill);
        push_border(solid_over, br, if active { 1.6 } else { 1.0 }, bcol);
        let lbl = if form_allowed { form.short_label() } else { "LOCKED" };
        let lw = measure_text(font, lbl, 9.8, 0.30);
        draw_text(
            text_quads,
            solid_over,
            font,
            lbl,
            br[0] + (br[2] - lw) * 0.5,
            br[1] + 9.0,
            9.8,
            if !form_allowed { crimson } else if active { text_hi } else { text_mid },
            0.30,
        );
    }

    let ff_desc = match build_ctx.active_style {
        ActiveStyle::Force(_) => format!("{}: {}", style_desc.name, style_desc.superpower),
        _ => "EQUIPPED: WEAPON STYLE ACTIVE (CLICK A FORCE FORM TO SWITCH SINGLE FORM SLOT)".to_string(),
    };
    let ff_desc_trim: String = ff_desc.to_ascii_uppercase().chars().take(72).collect();
    draw_text(text_quads, solid_over, font, &ff_desc_trim, ff_panel[0] + 14.0, ff_panel[1] + 71.0, 8.6, text_mid, 0.22);

    // === RIGHT COLUMN MIDDLE/BOTTOM: Live KOTOR II Character Sheet Feats (Campaign) OR 13 Presets + 8 Toggles (Arena Sandbox) ===
    let up_panel = [648.0, 204.0, 568.0, 416.0];
    push_rect(solid_over, up_panel, [0.052, 0.078, 0.114, 0.88]);
    push_border(solid_over, up_panel, 1.0, if build_ctx.campaign_synced { emerald } else { cyan });

    if build_ctx.campaign_synced {
        let badge_r = [up_panel[0] + 12.0, up_panel[1] + 8.0, up_panel[2] - 24.0, 22.0];
        push_rect(solid_over, badge_r, [0.04, 0.18, 0.17, 0.94]);
        push_border(solid_over, badge_r, 1.1, emerald);
        draw_text(
            text_quads,
            solid_over,
            font,
            "LIVE CAMPAIGN CHARACTER SHEET  //  SYNCED FROM KOTOR II FEATS",
            badge_r[0] + 10.0,
            badge_r[1] + 5.5,
            9.2,
            cyan_bright,
            0.28,
        );

        let has_f = |id: u16| profile.feats.contains(&id);
        let tier3 = |t1: u16, t2: u16, t3: u16| -> &'static str {
            if has_f(t3) {
                "[III: MASTER]"
            } else if has_f(t2) {
                "[II: IMPROVED]"
            } else if has_f(t1) {
                "[I: LEARNED]"
            } else {
                "[NOT LEARNED]"
            }
        };
        let core_feats: [(&str, &str); 8] = [
            ("FLURRY (LIGHT X)", tier3(0x0b, 0x5b, 0x35)),
            ("POWER ATTACK (HEAVY Y)", tier3(0x1c, 0x11, 0x53)),
            ("CRITICAL STRIKE", tier3(0x08, 0x13, 0x51)),
            ("TOUGHNESS", tier3(0x54, 0x7b, 0x7c)),
            ("TWO-WEAPON FIGHTING", tier3(0x03, 0x09, 0x55)),
            ("DUELING", tier3(0x71, 0x72, 0x73)),
            ("JEDI DEFENSE", tier3(0x37, 0x01, 0x18)),
            ("CONDITIONING", tier3(0x0d, 0x15, 0x16)),
        ];
        draw_text(
            text_quads,
            solid_over,
            font,
            "CORE COMBAT & DEFENSE FEATS (FROM START MENU / CHARACTER SHEET):",
            up_panel[0] + 14.0,
            up_panel[1] + 38.0,
            8.6,
            amber,
            0.24,
        );
        for (i, &(label, status)) in core_feats.iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let fx = up_panel[0] + 14.0 + col as f32 * 272.0;
            let fy = up_panel[1] + 54.0 + row as f32 * 26.0;
            let fr = [fx, fy, 266.0, 22.0];
            let learned = status != "[NOT LEARNED]";
            push_rect(
                solid_over,
                fr,
                if learned { [0.04, 0.18, 0.16, 0.92] } else { [0.036, 0.052, 0.072, 0.78] },
            );
            push_border(solid_over, fr, 1.0, if learned { emerald } else { border_dim });
            draw_text(
                text_quads,
                solid_over,
                font,
                label,
                fr[0] + 7.0,
                fr[1] + 5.5,
                8.2,
                if learned { text_hi } else { text_dim },
                0.20,
            );
            let sw = measure_text(font, status, 8.0, 0.20);
            draw_text(
                text_quads,
                solid_over,
                font,
                status,
                fr[0] + fr[2] - sw - 6.0,
                fr[1] + 5.5,
                8.0,
                if learned { emerald } else { text_dim },
                0.20,
            );
        }

        let granted = summarize_kotor2_campaign_feats(&profile.feats);
        let list_hdr_y = up_panel[1] + 166.0;
        push_rect(solid_over, [up_panel[0] + 14.0, list_hdr_y - 4.0, up_panel[2] - 28.0, 1.0], border_dim);
        let list_title = format!(
            "GRANTED KOTOR II FEATS ({} CHAINS / {} RAW FEATS):",
            granted.len(),
            profile.feats.len()
        );
        draw_text(text_quads, solid_over, font, &list_title, up_panel[0] + 14.0, list_hdr_y + 2.0, 8.8, cyan_bright, 0.26);

        if granted.is_empty() {
            draw_text(
                text_quads,
                solid_over,
                font,
                "NO COMBAT FEATS GRANTED YET (GAIN NEW FEATS ON LEVEL-UP IN KOTOR II)",
                up_panel[0] + 16.0,
                list_hdr_y + 24.0,
                8.8,
                text_mid,
                0.22,
            );
        } else {
            let max_show = 20usize;
            for (idx, (fname, fbadge)) in granted.iter().take(max_show).enumerate() {
                let col = idx % 2;
                let row = idx / 2;
                let rx = up_panel[0] + 14.0 + col as f32 * 272.0;
                let ry = list_hdr_y + 20.0 + row as f32 * 22.0;
                let rr = [rx, ry, 266.0, 19.0];
                push_rect(solid_over, rr, [0.045, 0.082, 0.108, 0.88]);
                push_border(solid_over, rr, 0.9, border_dim);
                push_rect(solid_over, [rr[0], rr[1], 3.0, rr[3]], cyan);
                let name_trim: String = fname.chars().take(24).collect();
                draw_text(text_quads, solid_over, font, &name_trim, rr[0] + 8.0, rr[1] + 4.5, 8.0, text_hi, 0.18);
                let bw = measure_text(font, fbadge, 7.6, 0.18);
                draw_text(text_quads, solid_over, font, fbadge, rr[0] + rr[2] - bw - 6.0, rr[1] + 4.8, 7.6, amber, 0.18);
            }
            if granted.len() > max_show {
                let more = format!("+ {} MORE FEATS SYNCED FROM CHARACTER SHEET", granted.len() - max_show);
                draw_text(text_quads, solid_over, font, &more, up_panel[0] + 14.0, up_panel[1] + up_panel[3] - 14.0, 8.0, text_mid, 0.22);
            }
        }
    } else {
        draw_text(
            text_quads,
            solid_over,
            font,
            "13 KOTOR CLASS & CHALLENGE-RUN BUILD PRESETS  //  CLICK TO APPLY",
            up_panel[0] + 14.0,
            up_panel[1] + 7.0,
            9.8,
            cyan_bright,
            0.34,
        );

        for (idx, &preset_id) in BuildPresetId::ALL.iter().enumerate() {
            let p = build_preset(preset_id);
            let br = build_class_preset_btn_rect(idx);
            let hovered = state.hovered_preset_btn == Some(idx);
            let is_active = build_ctx.active_preset == Some(preset_id);
            let fill = if is_active {
                [0.10, 0.26, 0.30, 0.96]
            } else if hovered {
                [0.14, 0.22, 0.32, 0.96]
            } else {
                [0.068, 0.102, 0.148, 0.92]
            };
            let bcol = if is_active { amber } else if hovered { cyan_bright } else { border_dim };
            push_rect(solid_over, br, fill);
            push_border(solid_over, br, if is_active || hovered { 1.4 } else { 1.0 }, bcol);
            draw_text(
                text_quads,
                solid_over,
                font,
                p.display_name,
                br[0] + 7.0,
                br[1] + 3.5,
                9.2,
                if is_active { amber } else if hovered { cyan_bright } else { text_hi },
                0.25,
            );
            let sub_trim: String = p.subtitle.to_ascii_uppercase().chars().take(36).collect();
            draw_text(
                text_quads,
                solid_over,
                font,
                &sub_trim,
                br[0] + 7.0,
                br[1] + 15.5,
                7.4,
                text_mid,
                0.16,
            );
        }

        // === RIGHT COLUMN BOTTOM: 8 Compact Combat Feats, Toughness, Plot/Companion Feats, Forms & Training Toggles ===
        draw_text(
            text_quads,
            solid_over,
            font,
            "COMBAT, TOUGHNESS & COMPANION FEATS  (CLICK TO CYCLE)",
            up_panel[0] + 14.0,
            450.0,
            8.6,
            amber,
            0.26,
        );
        let flurry_tag = ["[OFF]", "[I: FLURRY]", "[II: IMP]", "[III: MASTER]"][stats.feat_flurry_tier.min(3) as usize];
        let pwr_tag = ["[OFF]", "[I: POWER]", "[II: IMP]", "[III: MASTER]"][stats.feat_power_attack_tier.min(3) as usize];
        let crit_tag = ["[OFF]", "[I: CRIT]", "[II: IMP]", "[III: MASTER]"][stats.feat_critical_strike_tier.min(3) as usize];
        let tough_tag = [
            "[OFF]",
            "[I: +1 HP/LVL]",
            "[II: +2 HP/LVL]",
            "[III: +2/LVL 10%DR]",
        ][stats.feat_toughness_tier.min(3) as usize];
        let forms_all = stats.all_forms_unlocked();
        let precog_tag = if stats.feat_battle_precognition {
            format!("[+{} AC]", stats.battle_precognition_ac_bonus())
        } else {
            "[LOCKED]".to_string()
        };
        let feat_rows: [(&str, &str, bool); 8] = [
            ("FLURRY (LIGHT X - SHRED RAMP +4%/HIT)", flurry_tag, stats.feat_flurry_tier > 0),
            ("POWER ATTACK (HEAVY Y - 1.65X POISE + HYPER-ARMOR)", pwr_tag, stats.feat_power_attack_tier > 0),
            ("CRITICAL STRIKE (CRIT THREAT + FORT STUN)", crit_tag, stats.feat_critical_strike_tier > 0),
            ("SANDBOX UNLOCK ALL CLASS-LEGAL FORMS", if forms_all { "[ALL LEGAL]" } else { "[PROGRESSION]" }, forms_all),
            ("FIGHTER TRAINING ANIMS (TRAINED VS BASIC)", if stats.trained_combat_anims { "[TRAINED]" } else { "[BASIC]" }, stats.trained_combat_anims),
            ("HANDMAIDEN: BATTLE PRECOGNITION (WIS -> AC)", precog_tag.as_str(), stats.feat_battle_precognition),
            ("PLOT FEAT: FORCE RESONANCE (CHA -> FORCE CD & GCD)", if stats.feat_charisma_force_cadence { "[UNLOCKED]" } else { "[LOCKED]" }, stats.feat_charisma_force_cadence),
            ("TOUGHNESS (KOTOR HP/LVL + MASTER 10% DR)", tough_tag, stats.feat_toughness_tier > 0),
        ];
        for (idx, (title, tag, enabled)) in feat_rows.iter().enumerate() {
            let fr = build_feat_toggle_rect(idx);
            let hovered = state.hovered_feat_btn == Some(idx);
            let fill = if *enabled {
                if hovered { [0.06, 0.28, 0.25, 0.96] } else { [0.03, 0.18, 0.17, 0.92] }
            } else if hovered {
                [0.08, 0.16, 0.17, 0.94]
            } else {
                [0.024, 0.075, 0.080, 0.86]
            };
            let bcol = if hovered { cyan_bright } else if *enabled { emerald } else { border_dim };
            push_rect(solid_over, fr, fill);
            push_border(solid_over, fr, 1.0, bcol);
            draw_text(text_quads, solid_over, font, title, fr[0] + 8.0, fr[1] + 4.0, 8.2, if *enabled { text_hi } else { text_mid }, 0.22);
            let tw = measure_text(font, tag, 8.2, 0.24);
            draw_text(
                text_quads,
                solid_over,
                font,
                tag,
                fr[0] + fr[2] - tw - 8.0,
                fr[1] + 4.0,
                8.2,
                if *enabled { emerald } else { text_dim },
                0.24,
            );
        }
    }
}

fn build_force_loadout_tab(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    build_ctx: &MenuBuildContext,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let cyan = [0.18, 0.84, 0.72, 1.0];
    let cyan_bright = [0.34, 0.98, 0.84, 1.0];
    let amber = [0.94, 0.78, 0.34, 1.0];
    let violet = [0.56, 0.78, 0.96, 1.0];
    let crimson = [0.96, 0.34, 0.32, 1.0];
    let emerald = [0.22, 0.90, 0.68, 1.0];
    let border_dim = [0.16, 0.68, 0.62, 0.42];
    let text_hi = [0.84, 0.99, 0.95, 1.0];
    let text_mid = [0.48, 0.82, 0.76, 1.0];
    let text_dim = [0.28, 0.56, 0.52, 1.0];

    // Active 5-slot summary banner (top strip)
    let hdr = [64.0, 108.0, 1154.0, 34.0];
    push_rect(solid_over, hdr, [0.052, 0.080, 0.118, 0.92]);
    push_border(solid_over, hdr, 1.0, if build_ctx.campaign_synced { emerald } else { cyan });
    let slot_keys = ["1: RB+X / F2", "2: RB+Y / F3", "3: RB+A / F4", "4: RB+B / F5", "5: RB+LT / F6"];
    let mut sx = hdr[0] + 12.0;
    for (slot_idx, slot_opt) in build_ctx.force_slots.iter().enumerate() {
        let pill = [sx, hdr[1] + 5.0, 220.0, 24.0];
        if let Some(power) = *slot_opt {
            let tier = if build_ctx.campaign_synced {
                build_ctx.known_power_tiers[power.index()].clamp(1, power.max_tier())
            } else {
                stats.force_tiers.tier_of(power)
            };
            let col = match power.alignment() {
                ForceAlignment::Light => cyan_bright,
                ForceAlignment::Universal => amber,
                ForceAlignment::Dark => crimson,
            };
            push_rect(solid_over, pill, [0.08, 0.11, 0.16, 0.95]);
            push_border(solid_over, pill, 1.1, col);
            let lbl = format!("{} -> {}", slot_keys[slot_idx], power.hud_short_name(tier));
            draw_text(text_quads, solid_over, font, &lbl, pill[0] + 8.0, pill[1] + 6.5, 9.6, text_hi, 0.28);
        } else {
            push_rect(solid_over, pill, [0.04, 0.055, 0.075, 0.82]);
            push_border(solid_over, pill, 0.9, border_dim);
            let lbl = format!("{} -> [EMPTY]", slot_keys[slot_idx]);
            draw_text(text_quads, solid_over, font, &lbl, pill[0] + 8.0, pill[1] + 6.5, 9.2, text_dim, 0.24);
        }
        sx += 228.0;
    }

    // 16 KOTOR II Force Power lines across 2 crisp columns (rows 0..8 left, 8..16 right)
    for (idx, &power) in ForcePower::ALL.iter().enumerate() {
        let row = force_loadout_row_rect(idx);
        let learned_tier = if build_ctx.campaign_synced {
            build_ctx.known_power_tiers[power.index()]
        } else {
            stats.force_tiers.tier_of(power)
        };
        let is_known = !build_ctx.campaign_synced || learned_tier > 0;
        let display_tier = if is_known {
            learned_tier.clamp(1, power.max_tier())
        } else {
            1
        };
        let max_t = power.max_tier();
        let cost = stats.effective_fp_cost(power);
        let cd = power.cooldown_s(display_tier);
        let selected = state.selected_force_row == idx;
        let hovered = state.hovered_force_row == Some(idx);
        let align_col = match power.alignment() {
            ForceAlignment::Light => cyan_bright,
            ForceAlignment::Universal => amber,
            ForceAlignment::Dark => violet,
        };
        let equipped_slot = build_ctx.force_slots.iter().position(|&s| s == Some(power));

        let fill = if !is_known {
            if selected { [0.052, 0.068, 0.092, 0.80] } else { [0.028, 0.038, 0.052, 0.72] }
        } else if selected {
            [0.11, 0.18, 0.26, 0.94]
        } else if hovered {
            [0.085, 0.132, 0.192, 0.90]
        } else if idx % 2 == 0 {
            [0.058, 0.086, 0.126, 0.88]
        } else {
            [0.048, 0.072, 0.108, 0.84]
        };
        push_rect(solid_over, row, fill);
        push_border(
            solid_over,
            row,
            if is_known && (selected || equipped_slot.is_some()) { 1.3 } else { 0.9 },
            if !is_known {
                [0.18, 0.26, 0.30, 0.36]
            } else if selected {
                cyan_bright
            } else if equipped_slot.is_some() {
                align_col
            } else {
                border_dim
            },
        );
        let stripe_col = if is_known { align_col } else { [0.20, 0.28, 0.32, 0.45] };
        push_rect(solid_over, [row[0], row[1], 4.0, row[3]], stripe_col);

        if is_known {
            let title = if build_ctx.campaign_synced {
                format!("{} [KNOWN T{}]  ({:.0} FP | {:.1}S)", power.tier_name(display_tier), display_tier, cost, cd)
            } else {
                format!("{}  ({:.0} FP | {:.1}S)", power.tier_name(display_tier), cost, cd)
            };
            draw_text(text_quads, solid_over, font, &title, row[0] + 12.0, row[1] + 6.5, 10.2, text_hi, 0.30);
            draw_text(text_quads, solid_over, font, power.progression_summary(), row[0] + 12.0, row[1] + 27.5, 8.2, text_mid, 0.20);
        } else {
            let title = format!("{}  [UNLEARNED]", power.tier_name(1));
            draw_text(text_quads, solid_over, font, &title, row[0] + 12.0, row[1] + 6.5, 10.0, text_dim, 0.26);
            draw_text(
                text_quads,
                solid_over,
                font,
                "UNLEARNED — LEARN AT LEVEL-UP IN KOTOR II",
                row[0] + 12.0,
                row[1] + 27.5,
                8.0,
                [0.26, 0.42, 0.44, 0.78],
                0.18,
            );
        }

        // Tier badge / cycler button
        let tbtn = force_loadout_tier_btn_rect(idx);
        let thov = !build_ctx.campaign_synced && state.hovered_force_tier_btn == Some(idx);
        let (tfill, tborder, tlbl, tcol) = if build_ctx.campaign_synced && !is_known {
            ([0.04, 0.05, 0.07, 0.72], [0.24, 0.26, 0.30, 0.45], "LOCK".to_string(), text_dim)
        } else if build_ctx.campaign_synced {
            ([0.04, 0.18, 0.16, 0.92], emerald, format!("T{}/{}", display_tier, max_t), emerald)
        } else {
            (
                if thov { [0.22, 0.34, 0.44, 0.96] } else { [0.09, 0.13, 0.20, 0.92] },
                if display_tier >= max_t { emerald } else { amber },
                format!("T{}/{}", display_tier, max_t),
                if display_tier >= max_t { emerald } else { amber },
            )
        };
        push_rect(solid_over, tbtn, tfill);
        push_border(solid_over, tbtn, 1.1, tborder);
        let tw = measure_text(font, &tlbl, 10.0, 0.32);
        draw_text(
            text_quads,
            solid_over,
            font,
            &tlbl,
            tbtn[0] + (tbtn[2] - tw) * 0.5,
            tbtn[1] + 9.0,
            10.0,
            tcol,
            0.32,
        );

        // 5 Quick-Slot bind buttons [1]..[5] (non-bindable & dimmed when unlearned in Campaign Mode!)
        for slot in 0..5 {
            let sbtn = force_loadout_slot_btn_rect(idx, slot);
            let is_bound = build_ctx.force_slots[slot] == Some(power);
            let shov = is_known && state.hovered_force_slot_btn == Some((idx, slot));
            let sfill = if !is_known {
                [0.032, 0.042, 0.058, 0.65]
            } else if is_bound {
                [0.16, 0.38, 0.48, 0.98]
            } else if shov {
                [0.18, 0.24, 0.34, 0.96]
            } else {
                [0.06, 0.09, 0.13, 0.88]
            };
            let sbcol = if !is_known {
                [0.16, 0.22, 0.26, 0.32]
            } else if is_bound {
                cyan_bright
            } else if shov {
                amber
            } else {
                border_dim
            };
            push_rect(solid_over, sbtn, sfill);
            push_border(solid_over, sbtn, if is_bound { 1.5 } else { 1.0 }, sbcol);
            let slbl = format!("{}", slot + 1);
            let sw = measure_text(font, &slbl, 10.5, 0.3);
            draw_text(
                text_quads,
                solid_over,
                font,
                &slbl,
                sbtn[0] + (sbtn[2] - sw) * 0.5,
                sbtn[1] + 9.0,
                10.5,
                if !is_known {
                    [0.20, 0.30, 0.32, 0.55]
                } else if is_bound {
                    text_hi
                } else {
                    text_dim
                },
                0.3,
            );
        }
    }

    if build_ctx.campaign_synced {
        let mut names: Vec<&'static str> = Vec::new();
        for &sid in &build_ctx.raw_known_powers {
            if let Some(nm) = kotor2_spell_display_name(sid)
                && !names.contains(&nm)
            {
                names.push(nm);
            }
        }
        let strip = if names.is_empty() {
            "LIVE KOTOR II POWERS (SYNCED): NONE LEARNED YET".to_string()
        } else {
            let joined = names.join("  |  ");
            let clipped: String = joined.chars().take(102).collect();
            format!("LIVE KOTOR II POWERS ({}): {clipped}", names.len())
        };
        draw_text(text_quads, solid_over, font, &strip, 66.0, 610.0, 8.6, emerald, 0.24);
    }
}

fn build_audio_tab(
    state: &ControlsMenuState,
    audio: &AudioSettings,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let cyan = [0.45, 0.80, 0.93, 1.0];
    let cyan_bright = [0.55, 0.93, 1.0, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let violet = [0.74, 0.54, 0.96, 1.0];
    let emerald = [0.36, 0.88, 0.68, 1.0];
    let border_dim = [0.42, 0.66, 0.78, 0.28];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];

    let panel = [64.0, 114.0, 1152.0, 496.0];
    push_rect(solid_over, panel, [0.050, 0.074, 0.108, 0.88]);
    push_border(solid_over, panel, 1.0, cyan);
    draw_text(
        text_quads,
        solid_over,
        font,
        "AUDIO MIXER & CHANNEL LEVELS  (LIVE SLIDERS  |  AUTO-SAVED)",
        panel[0] + 20.0,
        panel[1] + 13.0,
        12.0,
        cyan_bright,
        0.5,
    );

    let channels: [(&str, &str, f32, [f32; 4]); 5] = [
        ("MASTER VOLUME", "Overall output gain across all channels", audio.master, cyan_bright),
        ("SOUND EFFECTS", "Lightsabers, melee impacts, footsteps, and UI feedback", audio.effects, emerald),
        ("FORCE POWERS", "Force Storm, Force Wave, Push, and Lightning effects", audio.force_sfx, violet),
        ("MUSIC VOLUME", "Area exploration and battle soundtrack", audio.music, amber),
        ("VOICEOVER VOLUME", "Dialogue lines, party barks, and combat shouts", audio.voice, cyan),
    ];

    for (idx, &(title, desc, value, accent)) in channels.iter().enumerate() {
        let row = audio_row_rect(idx);
        let selected = state.selected_audio_row == idx;
        let hovered = state.hovered_audio_row == Some(idx);
        let fill = if selected {
            [0.09, 0.15, 0.22, 0.94]
        } else if hovered {
            [0.075, 0.12, 0.175, 0.90]
        } else {
            [0.056, 0.084, 0.122, 0.82]
        };
        push_rect(solid_over, row, fill);
        push_border(solid_over, row, if selected { 1.5 } else { 1.0 }, if selected { accent } else { border_dim });

        draw_text(text_quads, solid_over, font, title, row[0] + 18.0, row[1] + 13.0, 13.5, text_hi, 0.5);
        draw_text(text_quads, solid_over, font, desc, row[0] + 18.0, row[1] + 38.0, 11.2, text_mid, 0.35);

        let minus_r = audio_minus_rect(idx);
        let plus_r = audio_plus_rect(idx);
        let track_r = audio_slider_track_rect(idx);
        let minus_hov = state.hovered_audio_btn == Some((idx, -1));
        let plus_hov = state.hovered_audio_btn == Some((idx, 1));
        let track_hov = state.hovered_audio_track == Some(idx);

        for (br, lbl, hov) in [(minus_r, "-", minus_hov), (plus_r, "+", plus_hov)] {
            push_rect(solid_over, br, if hov { [0.18, 0.32, 0.44, 0.95] } else { [0.08, 0.12, 0.18, 0.92] });
            push_border(solid_over, br, 1.2, if hov { cyan_bright } else { border_dim });
            let lw = measure_text(font, lbl, 15.0, 0.4);
            draw_text(
                text_quads,
                solid_over,
                font,
                lbl,
                br[0] + (br[2] - lw) * 0.5,
                br[1] + 6.0,
                15.0,
                if hov { text_hi } else { cyan_bright },
                0.4,
            );
        }

        // Slider track background + live filled gradient + bold draggable thumb handle
        let bar_y = track_r[1] + 7.0;
        let bar_h = 14.0;
        let bar_bg = [track_r[0], bar_y, track_r[2], bar_h];
        push_rect(solid_over, bar_bg, [0.03, 0.05, 0.08, 0.96]);
        push_border(solid_over, bar_bg, 1.0, if track_hov || selected { accent } else { border_dim });

        let frac = value.clamp(0.0, 1.0);
        if frac > 0.002 {
            let fill_w = (track_r[2] - 2.0) * frac;
            push_horiz_grad_rect(
                solid_over,
                [track_r[0] + 1.0, bar_y + 1.0, fill_w, bar_h - 2.0],
                [accent[0] * 0.55, accent[1] * 0.55, accent[2] * 0.55, 0.95],
                accent,
            );
        }
        let thumb_x = track_r[0] + track_r[2] * frac - 7.0;
        let thumb_r = [thumb_x, track_r[1] + 1.0, 14.0, track_r[3] - 2.0];
        push_rect(solid_over, thumb_r, if track_hov || selected { text_hi } else { accent });
        push_rect(solid_over, [thumb_x + 4.0, track_r[1] + 5.0, 6.0, track_r[3] - 10.0], text_hi);
        push_border(solid_over, thumb_r, 1.2, [0.02, 0.04, 0.06, 1.0]);

        let pct = format!("{:>3}%", (frac * 100.0).round() as i32);
        draw_text(text_quads, solid_over, font, &pct, row[0] + 1016.0, row[1] + 24.0, 14.5, accent, 0.5);
    }

    draw_text(
        text_quads,
        solid_over,
        font,
        "TIP: CLICK OR DRAG ANY SLIDER  |  USE LEFT/RIGHT OR [-] [+] TO FINE-TUNE VOLUME",
        panel[0] + 20.0,
        panel[1] + 468.0,
        11.2,
        text_mid,
        0.35,
    );
}

fn build_arena_tab(
    state: &ControlsMenuState,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let cyan_bright = [0.34, 0.98, 0.84, 1.0];
    let amber = [0.94, 0.78, 0.34, 1.0];
    let crimson = [0.96, 0.32, 0.32, 1.0];
    let emerald = [0.22, 0.90, 0.68, 1.0];
    let border_dim = [0.16, 0.68, 0.62, 0.42];
    let text_hi = [0.84, 0.99, 0.95, 1.0];
    let text_mid = [0.48, 0.82, 0.76, 1.0];
    let text_dim = [0.28, 0.56, 0.52, 1.0];

    let diff = state.controls.combat_difficulty.clamp(DIFFICULTY_MIN, DIFFICULTY_MAX);
    let diff_pct = (diff * 100.0).round() as i32;
    let diff_tier = difficulty_tier_label(diff);
    let diff_frac = ((diff - DIFFICULTY_MIN) / (DIFFICULTY_MAX - DIFFICULTY_MIN)).clamp(0.0, 1.0);
    let diff_col = if diff >= 1.55 {
        crimson
    } else if diff >= 1.15 {
        [1.0, 0.54, 0.22, 1.0]
    } else if diff >= 0.85 {
        amber
    } else {
        emerald
    };

    // --- 1. TOP CARD: CONTINUOUS COMBAT DIFFICULTY SLIDER (25% PADAWAN .. 200% DARTH NIGHTMARE) ---
    let diff_panel = [64.0, 112.0, 1152.0, 96.0];
    push_rect(solid_over, diff_panel, [0.020, 0.072, 0.076, 0.92]);
    push_border(solid_over, diff_panel, 1.1, diff_col);
    draw_text(
        text_quads,
        solid_over,
        font,
        "COMBAT DIFFICULTY & ENEMY INTELLIGENCE",
        diff_panel[0] + 18.0,
        diff_panel[1] + 10.0,
        11.2,
        cyan_bright,
        0.42,
    );

    // Clickable `VERBOSE HUD: OFF / ON` toggle pill (left of Blood & Gore pill).
    let vhud_r = arena_verbose_hud_toggle_rect();
    let vhud_on = state.controls.verbose_hud;
    let vhud_hov = state.hovered_verbose_hud_btn;
    let vhud_accent = if vhud_on { cyan_bright } else { text_mid };
    let vhud_fill = if vhud_on {
        if vhud_hov { [0.10, 0.34, 0.38, 0.96] } else { [0.06, 0.22, 0.26, 0.94] }
    } else if vhud_hov {
        [0.14, 0.22, 0.28, 0.96]
    } else {
        [0.06, 0.10, 0.14, 0.92]
    };
    push_rect(solid_over, vhud_r, vhud_fill);
    push_border(
        solid_over,
        vhud_r,
        if vhud_on || vhud_hov { 1.4 } else { 1.0 },
        if vhud_hov { text_hi } else { vhud_accent },
    );
    let vhud_lbl = if vhud_on { "VERBOSE HUD: ON" } else { "VERBOSE HUD: OFF" };
    let vhud_tw = measure_text(font, vhud_lbl, 10.0, 0.32);
    draw_text(
        text_quads,
        solid_over,
        font,
        vhud_lbl,
        vhud_r[0] + (vhud_r[2] - vhud_tw) * 0.5,
        vhud_r[1] + 7.5,
        10.0,
        if vhud_on { text_hi } else { text_mid },
        0.32,
    );

    // Clickable `BLOOD & GORE: ON / OFF` toggle pill in the upper-right of the difficulty panel.
    let gore_r = arena_gore_toggle_rect();
    let gore_on = state.controls.gore_enabled;
    let gore_hov = state.hovered_gore_btn;
    let gore_accent = if gore_on { crimson } else { text_mid };
    let gore_fill = if gore_on {
        if gore_hov { [0.42, 0.08, 0.10, 0.96] } else { [0.26, 0.05, 0.07, 0.94] }
    } else if gore_hov {
        [0.14, 0.22, 0.28, 0.96]
    } else {
        [0.06, 0.10, 0.14, 0.92]
    };
    push_rect(solid_over, gore_r, gore_fill);
    push_border(
        solid_over,
        gore_r,
        if gore_on || gore_hov { 1.4 } else { 1.0 },
        if gore_hov { text_hi } else { gore_accent },
    );
    let gore_lbl = if gore_on { "BLOOD & GORE: ON" } else { "BLOOD & GORE: OFF" };
    let gore_tw = measure_text(font, gore_lbl, 10.2, 0.35);
    draw_text(
        text_quads,
        solid_over,
        font,
        gore_lbl,
        gore_r[0] + (gore_r[2] - gore_tw) * 0.5,
        gore_r[1] + 7.5,
        10.2,
        if gore_on { [1.0, 0.86, 0.86, 1.0] } else { text_mid },
        0.35,
    );

    let minus_r = arena_diff_minus_rect();
    let plus_r = arena_diff_plus_rect();
    let track_r = arena_diff_track_rect();
    for (br, lbl, hov) in [
        (minus_r, "-", state.hovered_diff_btn == Some(-10)),
        (plus_r, "+", state.hovered_diff_btn == Some(10)),
    ] {
        push_rect(solid_over, br, if hov { [0.18, 0.32, 0.44, 0.96] } else { [0.08, 0.12, 0.18, 0.92] });
        push_border(solid_over, br, 1.2, if hov { cyan_bright } else { border_dim });
        let lw = measure_text(font, lbl, 15.0, 0.4);
        draw_text(text_quads, solid_over, font, lbl, br[0] + (br[2] - lw) * 0.5, br[1] + 6.0, 15.0, text_hi, 0.4);
    }

    let bar_y = track_r[1] + 7.0;
    let bar_h = 14.0;
    let bar_bg = [track_r[0], bar_y, track_r[2], bar_h];
    push_rect(solid_over, bar_bg, [0.03, 0.05, 0.08, 0.96]);
    push_border(solid_over, bar_bg, 1.0, if state.hovered_diff_track { diff_col } else { border_dim });
    if diff_frac > 0.002 {
        push_horiz_grad_rect(
            solid_over,
            [track_r[0] + 1.0, bar_y + 1.0, (track_r[2] - 2.0) * diff_frac, bar_h - 2.0],
            emerald,
            diff_col,
        );
    }
    let thumb_x = track_r[0] + track_r[2] * diff_frac - 7.0;
    let thumb_r = [thumb_x, track_r[1] + 1.0, 14.0, track_r[3] - 2.0];
    push_rect(solid_over, thumb_r, if state.hovered_diff_track { text_hi } else { diff_col });
    push_border(solid_over, thumb_r, 1.2, [0.02, 0.04, 0.06, 1.0]);

    let tier_readout = format!("{diff_pct}% // {diff_tier}");
    draw_text(text_quads, solid_over, font, &tier_readout, 888.0, 153.0, 14.0, diff_col, 0.45);
    let dmg_m = enemy_damage_scale(diff);
    let tempo_m = 1.0 / enemy_cooldown_scale(diff, 0.85).max(0.1);
    let intel_delta = ((diff - 1.0) * 22.0).round() as i32;
    let stat_strip = format!(
        "ENEMY DAMAGE: {:.2}X   |   AI AGGRESSION: {:.2}X   |   INTELLIGENCE MOD: {:+}%   |   RETREAT & ESCAPE TRIGGERS ENEMY LEARNING!",
        dmg_m, tempo_m, intel_delta
    );
    draw_text(text_quads, solid_over, font, &stat_strip, diff_panel[0] + 18.0, diff_panel[1] + 76.0, 9.6, text_mid, 0.28);

    // --- 2. MIDDLE STRIP: ARENA MODE BUTTONS + LIVE NEMESIS MEMORY READOUT ---
    let mode_panel = [64.0, 212.0, 1152.0, 70.0];
    push_rect(solid_over, mode_panel, [0.018, 0.068, 0.072, 0.90]);
    push_border(solid_over, mode_panel, 1.0, border_dim);

    let mode_btns: [(&str, bool, [f32; 4]); 4] = [
        ("ACTIVE DUEL (DISCOVER & CHASE)", state.arena_sparring_mode == SparringMode::ActiveDuel, crimson),
        ("TRAINING (PASSIVE DUMMIES)", state.arena_sparring_mode == SparringMode::Training, cyan_bright),
        ("FREE ROAM (HIDE ARENA FOES)", state.arena_sparring_mode == SparringMode::FreeRoam, emerald),
        ("RESET NEMESIS MEMORY", false, amber),
    ];
    for (idx, &(lbl, active, accent)) in mode_btns.iter().enumerate() {
        let br = arena_mode_btn_rect(idx);
        let hov = state.hovered_arena_mode_btn == Some(idx);
        let is_action = idx == 3;
        let fill = if active {
            [accent[0] * 0.28, accent[1] * 0.28, accent[2] * 0.30, 0.96]
        } else if is_action {
            if hov { [0.28, 0.19, 0.06, 0.96] } else { [0.14, 0.10, 0.04, 0.92] }
        } else if hov {
            [0.14, 0.20, 0.28, 0.95]
        } else {
            [0.065, 0.095, 0.138, 0.90]
        };
        push_rect(solid_over, br, fill);
        let border_col = if active || hov {
            accent
        } else if is_action {
            [amber[0], amber[1], amber[2], 0.70]
        } else {
            border_dim
        };
        push_border(solid_over, br, if active || is_action { 1.4 } else { 1.0 }, border_col);
        let lw = measure_text(font, lbl, 9.8, 0.3);
        let txt_col = if active {
            text_hi
        } else if is_action {
            amber
        } else if hov {
            accent
        } else {
            text_mid
        };
        draw_text(
            text_quads,
            solid_over,
            font,
            lbl,
            br[0] + (br[2] - lw) * 0.5,
            br[1] + 9.5,
            9.8,
            txt_col,
            0.3,
        );
    }

    let nem_line = if !state.arena_available {
        "CAMPAIGN MODE // LIVE ENCOUNTERS  (SPARRING ARENA OPPONENTS AVAILABLE ON DANTOOINE 601DAN)".to_string()
    } else {
        format!("ADAPTED NEMESIS MEMORY ({}): {}", state.arena_adapted_count, state.arena_memory_summary)
    };
    draw_text(
        text_quads,
        solid_over,
        font,
        &nem_line,
        mode_panel[0] + 14.0,
        mode_panel[1] + 51.0,
        9.4,
        if !state.arena_available {
            cyan_bright
        } else if state.arena_adapted_count > 0 {
            amber
        } else {
            text_dim
        },
        0.26,
    );

    // --- 3. BOTTOM 2x7 GRID: SELECTABLE TRAINING / ARENA OPPONENTS WITH SLIDING INTELLIGENCE BARS ---
    for (idx, &choice) in TrainingOpponentChoice::ALL.iter().enumerate() {
        let card = arena_opponent_card_rect(idx);
        let active = state.arena_available && state.controls.training_opponent == choice;
        let selected = state.selected_arena_card == idx;
        let hovered = state.hovered_arena_card == Some(idx);
        let eff_intel = effective_enemy_intelligence(choice.representative_intel(), diff, 0);
        let intel_pct = (eff_intel * 100.0).round() as i32;
        let intel_col = if eff_intel >= 0.85 {
            crimson
        } else if eff_intel >= 0.60 {
            amber
        } else {
            emerald
        };

        let fill = if active {
            [0.12, 0.22, 0.30, 0.96]
        } else if hovered || selected {
            [0.09, 0.14, 0.21, 0.92]
        } else {
            [0.052, 0.078, 0.114, 0.88]
        };
        push_rect(solid_over, card, fill);
        push_border(
            solid_over,
            card,
            if active { 1.6 } else { 1.0 },
            if active { cyan_bright } else if hovered || selected { amber } else { border_dim },
        );
        push_rect(solid_over, [card[0], card[1], 4.5, card[3]], intel_col);

        draw_text(text_quads, solid_over, font, choice.label(), card[0] + 14.0, card[1] + 3.5, 10.0, text_hi, 0.30);
        draw_text(text_quads, solid_over, font, choice.subtitle(), card[0] + 14.0, card[1] + 17.5, 8.3, text_mid, 0.20);

        if active {
            let tag = "[ACTIVE]";
            let tw = measure_text(font, tag, 9.0, 0.28);
            draw_text(text_quads, solid_over, font, tag, card[0] + card[2] - tw - 12.0, card[1] + 4.0, 9.0, cyan_bright, 0.28);
        } else if !state.arena_available {
            let tag = "[601DAN]";
            let tw = measure_text(font, tag, 8.4, 0.24);
            draw_text(text_quads, solid_over, font, tag, card[0] + card[2] - tw - 12.0, card[1] + 4.5, 8.4, text_dim, 0.24);
        }

        // Sliding Intelligence Scale Bar inside each opponent card!
        let ib_x = card[0] + 14.0;
        let ib_y = card[1] + 32.5;
        let ib_w = 228.0;
        let ib_h = 6.5;
        push_rect(solid_over, [ib_x, ib_y, ib_w, ib_h], [0.03, 0.05, 0.08, 0.95]);
        push_rect(solid_over, [ib_x + 1.0, ib_y + 1.0, (ib_w - 2.0) * eff_intel, ib_h - 2.0], intel_col);
        push_border(solid_over, [ib_x, ib_y, ib_w, ib_h], 1.0, [intel_col[0], intel_col[1], intel_col[2], 0.65]);
        let intel_lbl = if choice == TrainingOpponentChoice::TrainingDummy {
            "PASSIVE // SILENT PRACTICE".to_string()
        } else {
            format!("INT {intel_pct}% // {}", intelligence_tier_label(eff_intel))
        };
        draw_text(text_quads, solid_over, font, &intel_lbl, ib_x + ib_w + 12.0, ib_y - 1.5, 8.4, intel_col, 0.24);
    }
}

// ============================================================================
// 7b. 3D Perspective-Projected Contact Sparks & Translucent Force Wave Rings
// ============================================================================

fn push_tapered_streak(
    out: &mut Vec<UiVertex>,
    head: (f32, f32),
    tail: (f32, f32),
    w_head: f32,
    w_tail: f32,
    col_head: [f32; 4],
    col_tail: [f32; 4],
) {
    let dx = head.0 - tail.0;
    let dy = head.1 - tail.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.25 {
        return;
    }
    let nx = -dy / len;
    let ny = dx / len;
    let hh = w_head * 0.5;
    let ht = w_tail * 0.5;
    let v0 = UiVertex { pos: [tail.0 + nx * ht, tail.1 + ny * ht], uv: [0.0, 0.0], color: col_tail };
    let v1 = UiVertex { pos: [tail.0 - nx * ht, tail.1 - ny * ht], uv: [0.0, 1.0], color: col_tail };
    let v2 = UiVertex { pos: [head.0 - nx * hh, head.1 - ny * hh], uv: [1.0, 1.0], color: col_head };
    let v3 = UiVertex { pos: [head.0 + nx * hh, head.1 + ny * hh], uv: [1.0, 0.0], color: col_head };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

/// Renders translucent, ground-hugging 360-degree 3D Force Wave shockwave rings & radial energy ripples
/// projected directly through the live camera matrix (zero opaque screen-blocking sprite walls!).
fn draw_world_force_waves(
    waves: &[ForceWaveRingVfx],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for w in waves {
        let t = (w.age_s / w.lifetime_s.max(0.05)).clamp(0.0, 1.0);
        if t >= 1.0 {
            continue;
        }
        // Fast punchy initial expansion easing smoothly outward (`1 - (1 - t)^2.2`)
        let ease = 1.0 - (1.0 - t).powf(2.2);
        let fade = (1.0 - t).powf(1.35);

        // 3 concentric translucent 3D shockwave rings hugging ground & waist height in exact perspective!
        let ring_specs = [
            (0.65 + (w.max_radius - 0.65) * ease, 0.22 + 0.18 * ease, 14.0, [0.46, 0.90, 1.0, 0.30 * fade], [0.88, 0.98, 1.0, 0.72 * fade]),
            (0.45 + (w.max_radius * 0.78 - 0.45) * ease, 0.78 + 0.26 * (1.0 - t), 10.0, [0.36, 0.80, 1.0, 0.22 * fade], [0.76, 0.96, 1.0, 0.56 * fade]),
            (0.30 + (w.max_radius * 0.54 - 0.30) * ease, 0.14, 7.0, [0.58, 0.86, 1.0, 0.18 * fade], [0.92, 0.99, 1.0, 0.44 * fade]),
        ];
        const SEGS: usize = 44;
        for &(r_m, z_off, glow_w, glow_col, core_col) in &ring_specs {
            let mut prev_pt: Option<(f32, f32)> = None;
            let mut first_pt: Option<(f32, f32)> = None;
            for i in 0..=SEGS {
                let ang = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
                // Subtle organic Force ripple modulation around the perimeter
                let rip = 1.0 + 0.035 * (ang * 6.0 + t * 8.0).sin();
                let wp = w.origin + Vec3::new(ang.cos() * r_m * rip, ang.sin() * r_m * rip, z_off);
                let cur = project_world_to_virtual(wp, camera, aspect);
                if i == 0 {
                    first_pt = cur;
                }
                if let (Some(a), Some(b)) = (prev_pt, cur) {
                    push_line(out, a, b, glow_w * (0.55 + 0.45 * fade), glow_col);
                    push_line(out, a, b, (glow_w * 0.32).max(2.2), core_col);
                }
                prev_pt = cur;
            }
            if let (Some(a), Some(b)) = (prev_pt, first_pt) {
                push_line(out, a, b, glow_w * (0.55 + 0.45 * fade), glow_col);
                push_line(out, a, b, (glow_w * 0.32).max(2.2), core_col);
            }
        }

        // 24 outward-streaking 3D translucent Force wind/energy ribbons radiating across the floor
        let r_lead = 0.70 + (w.max_radius - 0.70) * ease;
        let r_tail = (r_lead - (1.15 * (0.45 + 0.55 * (1.0 - t)))).max(0.20);
        for k in 0..24 {
            let kf = k as f32;
            let ang = (kf / 24.0) * std::f32::consts::TAU + 0.14 * (kf * 1.7).sin();
            let z_h = 0.20 + 0.85 * ((kf * 0.37).fract());
            let p_head = w.origin + Vec3::new(ang.cos() * r_lead, ang.sin() * r_lead, z_h);
            let p_tail = w.origin + Vec3::new(ang.cos() * r_tail, ang.sin() * r_tail, z_h * 0.82);
            if let (Some(sh), Some(st)) = (
                project_world_to_virtual(p_head, camera, aspect),
                project_world_to_virtual(p_tail, camera, aspect),
            ) {
                push_tapered_streak(
                    out,
                    sh,
                    st,
                    4.2 * (0.5 + 0.5 * fade),
                    0.8,
                    [0.86, 0.98, 1.0, 0.74 * fade],
                    [0.36, 0.84, 1.0, 0.0],
                );
            }
        }

        // Subtle translucent inner Force-release flash at origin on first 35% of wave
        if t < 0.38
            && let Some(sc) = project_world_to_virtual(w.origin + Vec3::Z * 0.85, camera, aspect)
        {
            let flash = ((0.38 - t) / 0.38).powf(1.4);
            push_disc(out, sc, 46.0 * (0.6 + 0.9 * t), [0.56, 0.94, 1.0, 0.24 * flash], 24);
            push_disc(out, sc, 20.0 * (0.7 + 0.6 * t), [0.94, 0.99, 1.0, 0.45 * flash], 20);
        }
    }
}

/// Deterministic fast hash in `[0.0, 1.0)` for spark directions without external RNG.
#[inline]
fn spark_hash(seed: u32, idx: u32, salt: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405)
        ^ idx.wrapping_mul(2_891_336_453)
        ^ salt.wrapping_mul(277_803_737);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    x ^= x >> 22;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// Renders blazing 3D ballistic contact sparks, incandescent plasma flashes, and golden Guard-Shatter
/// rings anchored at exact world-space blade/limb contact points!
fn draw_world_impact_bursts(
    bursts: &[ImpactSparkBurstVfx],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for b in bursts {
        let t = (b.age_s / b.lifetime_s.max(0.05)).clamp(0.0, 1.0);
        if t >= 1.0 {
            continue;
        }
        let fade = (1.0 - t).powf(1.25);
        let flash_cut = if matches!(b.kind, ImpactVfxKind::MuzzleFlash) { 0.82 } else { 0.55 };
        let flash_fade = (1.0 - (t / flash_cut).clamp(0.0, 1.0)).powf(1.15);

        let (halo_rgb, spark_rgb, core_r, n_sparks, spark_spd) = match b.kind {
            ImpactVfxKind::SaberHit => ([1.0, 0.78, 0.30], [1.0, 0.82, 0.32], 32.0, 18u32, 3.8),
            ImpactVfxKind::SaberCrit => ([1.0, 0.86, 0.34], [1.0, 0.90, 0.38], 46.0, 26u32, 4.6),
            ImpactVfxKind::BladeClash => ([0.62, 0.94, 1.0], [1.0, 0.92, 0.55], 40.0, 22u32, 4.2),
            ImpactVfxKind::GuardBreak => ([1.0, 0.78, 0.26], [1.0, 0.84, 0.30], 22.0, 16u32, 3.4),
            ImpactVfxKind::UnarmedHit => ([0.98, 0.88, 0.64], [1.0, 0.90, 0.60], 22.0, 12u32, 2.8),
            ImpactVfxKind::MuzzleFlash => ([1.0, 0.68, 0.16], [1.0, 0.90, 0.42], 44.0, 10u32, 3.4),
            ImpactVfxKind::BlasterImpact => ([1.0, 0.56, 0.14], [1.0, 0.84, 0.28], 38.0, 22u32, 4.4),
        };

        // 1. Incandescent contact starburst & plasma flash right at exact 3D contact point!
        if let Some(sc) = project_world_to_virtual(b.origin, camera, aspect) {
            // Perspective-scaled core radius using a 0.25m offset probe
            let px_scale = project_world_to_virtual(b.origin + Vec3::Z * 0.25, camera, aspect)
                .map_or(1.0, |(_, sy2)| ((sc.1 - sy2).abs() / 36.0).clamp(0.55, 1.65));

            if flash_fade > 0.02 {
                let is_muzzle = matches!(b.kind, ImpactVfxKind::MuzzleFlash);
                let r_halo = core_r * px_scale * if is_muzzle { 0.85 + 0.45 * t } else { 0.65 + 0.65 * t };
                let r_core = core_r * if is_muzzle { 0.52 } else { 0.44 } * px_scale * (1.0 - 0.30 * t);
                push_disc(
                    out,
                    sc,
                    r_halo,
                    [halo_rgb[0], halo_rgb[1], halo_rgb[2], (if is_muzzle { 0.58 } else { 0.34 }) * flash_fade],
                    20,
                );
                push_disc(out, sc, r_core, [1.0, 0.99, 0.94, 0.98 * flash_fade], 16);

                // Crisp 8/10-point blazing plasma cross-flare right at impact/muzzle center
                let n_rays = if is_muzzle { 10 } else { 8 };
                for r_i in 0..n_rays {
                    let ang = (r_i as f32 / n_rays as f32) * std::f32::consts::TAU + (b.seed as f32) * 0.17;
                    let long_ray = if r_i % 2 == 0 {
                        if is_muzzle { 1.75 } else { 1.45 }
                    } else if is_muzzle {
                        1.05
                    } else {
                        0.90
                    };
                    let ray_len = core_r * long_ray * px_scale * (0.78 + 0.48 * t);
                    let tip = (sc.0 + ang.cos() * ray_len, sc.1 + ang.sin() * ray_len);
                    push_tapered_streak(
                        out,
                        sc,
                        tip,
                        ((if is_muzzle { 6.8 } else { 5.2 }) * px_scale * flash_fade).max(1.8),
                        0.7,
                        [1.0, 0.98, 0.90, 0.98 * flash_fade],
                        [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.0],
                    );
                }
            }

            // 2. Crisp expanding impact shock-ring (Golden Guard-Shatter ring on GuardBreak, plasma flare ring on BlasterImpact/Crit/Unarmed)
            let show_ring = matches!(
                b.kind,
                ImpactVfxKind::GuardBreak
                    | ImpactVfxKind::SaberCrit
                    | ImpactVfxKind::BladeClash
                    | ImpactVfxKind::UnarmedHit
                    | ImpactVfxKind::BlasterImpact
            );
            if show_ring {
                let ring_r = core_r * px_scale * (0.45 + 1.25 * t.powf(0.75));
                let ring_w = if b.kind == ImpactVfxKind::GuardBreak { 2.8 } else { 2.2 };
                push_ring(
                    out,
                    sc,
                    ring_r,
                    ring_w * (0.4 + 0.6 * fade),
                    [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.58 * fade],
                    28,
                );
            }
        }

        // 3. Ballistic 3D world-space spark shower flying outward from exact `b.origin` under gravity!
        let dt_tail = 0.045f32;
        let t_head = b.age_s;
        let t_tail = (b.age_s - dt_tail).max(0.0);
        for s_idx in 0..n_sparks {
            let az = spark_hash(b.seed, s_idx, 1) * std::f32::consts::TAU;
            let el = (spark_hash(b.seed, s_idx, 2) - 0.28) * 1.95; // slightly upward spray bias
            let spd = spark_spd * (0.55 + 0.75 * spark_hash(b.seed, s_idx, 3));
            let v0 = Vec3::new(az.cos() * el.cos(), az.sin() * el.cos(), el.sin()) * spd;

            let p_head = b.origin + v0 * t_head + Vec3::new(0.0, 0.0, -4.8 * t_head * t_head);
            let p_tail = b.origin + v0 * t_tail + Vec3::new(0.0, 0.0, -4.8 * t_tail * t_tail);
            if let (Some(sh), Some(st)) = (
                project_world_to_virtual(p_head, camera, aspect),
                project_world_to_virtual(p_tail, camera, aspect),
            ) {
                // Outer amber/cyan spark glow streak + blazing hot white leading head!
                push_tapered_streak(
                    out,
                    sh,
                    st,
                    4.2 * (0.45 + 0.55 * fade),
                    1.0,
                    [spark_rgb[0], spark_rgb[1], spark_rgb[2], 0.92 * fade],
                    [spark_rgb[0], spark_rgb[1] * 0.65, spark_rgb[2] * 0.45, 0.0],
                );
                let mid = ((sh.0 + st.0) * 0.5, (sh.1 + st.1) * 0.5);
                push_tapered_streak(
                    out,
                    sh,
                    mid,
                    2.4 * (0.5 + 0.5 * fade),
                    0.8,
                    [1.0, 0.99, 0.94, 0.96 * fade],
                    [spark_rgb[0], spark_rgb[1], spark_rgb[2], 0.25 * fade],
                );
            }
        }
    }
}

/// Renders bone-anchored, razor-sharp tapered molten-orange -> dark-charred lightsaber slash gashes
/// and dark-crimson gore wounds on enemies (zero blunt rectangular sticker bars!).
fn draw_world_scorch_marks(
    marks: &[ScorchMarkVisual],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for m in marks {
        let (Some(sa), Some(sb)) = (
            project_world_to_virtual(m.a, camera, aspect),
            project_world_to_virtual(m.b, camera, aspect),
        ) else {
            continue;
        };
        let fade = (1.0 - (m.age_s / 12.0).clamp(0.0, 1.0)).powf(0.65);
        if fade <= 0.02 {
            continue;
        }
        let mid = ((sa.0 + sb.0) * 0.5, (sa.1 + sb.1) * 0.5);
        if !m.is_saber {
            // Unarmed bruises & blood now build directly onto the 3D model surface (zero 2D red bars!).
            continue;
        }
        let thick = if m.is_lethal { 6.2 } else { 4.8 } * m.intensity.clamp(0.85, 1.25);
        let heat = (1.0 - (m.age_s / 5.5).clamp(0.0, 1.0)).powf(1.05);
        if heat <= 0.03 {
            continue;
        }
        // Subtle cooling molten lightsaber cauterize seam
        let halo = [1.0, 0.34, 0.04, 0.32 * heat];
        let halo_tip = [1.0, 0.18, 0.02, 0.0];
        push_tapered_streak(out, mid, sa, thick * 1.35, 0.3, halo, halo_tip);
        push_tapered_streak(out, mid, sb, thick * 1.35, 0.3, halo, halo_tip);
        let core = [1.0, 0.46 + 0.36 * heat, 0.08 + 0.20 * heat, 0.86 * heat];
        let core_tip = [0.95, 0.22, 0.02, 0.06 * heat];
        push_tapered_streak(out, mid, sa, thick * (0.42 + 0.14 * heat), 0.25, core, core_tip);
        push_tapered_streak(out, mid, sb, thick * (0.42 + 0.14 * heat), 0.25, core, core_tip);
    }
}

/// Renders authentic KOTOR II 4-quadrant curved targeting brackets with blue (passive/neutral)
/// vs red (hostile/combat) highlights and translucent middle quadrant sections.
fn draw_kotor_target_reticle(
    out: &mut Vec<UiVertex>,
    c: (f32, f32),
    enemy: &EnemyHudInfo,
    _combat_mode: bool,
    clock_s: f32,
) {
    // Passive / non-aggroed targets glow authentic KOTOR II steel-blue; aggroed hostiles glow
    // vivid KOTOR II crimson-red (with amber-gold corner accents when guard-broken).
    let hostile = enemy.is_aggroed;
    let pulse = 1.0 + 0.045 * (clock_s * 5.2).sin();
    let flash_unblockable = enemy.is_unblockable_telegraph && (clock_s * 12.0).sin() >= 0.0;

    // Authentic KOTOR II target reticle palette: steel-blue / electric cyan when passive,
    // vivid KOTOR crimson-red when hostile/engaged, sleek & translucent so close-quarters strikes
    // and chest trauma remain cleanly readable right through the reticle!
    let (rim_col, inner_edge_col, mid_fill_col, wing_col, dot_col) = if flash_unblockable {
        (
            [1.0, 0.34, 0.16, 0.88],
            [1.0, 0.56, 0.32, 0.72],
            [0.96, 0.14, 0.10, 0.16],
            [1.0, 0.86, 0.26, 0.90],
            [1.0, 0.36, 0.20, 0.72],
        )
    } else if hostile {
        (
            [1.0, 0.22, 0.22, 0.74],
            [1.0, 0.52, 0.48, 0.60],
            [0.92, 0.12, 0.14, 0.13],
            if enemy.is_guard_broken { [1.0, 0.80, 0.26, 0.84] } else { [1.0, 0.38, 0.34, 0.76] },
            [1.0, 0.30, 0.28, 0.50],
        )
    } else {
        (
            [0.20, 0.72, 1.0, 0.76],
            [0.54, 0.88, 1.0, 0.62],
            [0.14, 0.54, 0.98, 0.13],
            [0.42, 0.86, 1.0, 0.76],
            [0.42, 0.88, 1.0, 0.50],
        )
    };
    let dark_back = [0.02, 0.03, 0.05, 0.34];

    let r_out = 23.0 * pulse;
    let r_mid = 17.5 * pulse;
    let r_in = 11.8 * pulse;
    let half_span = 29.0f32.to_radians(); // 58 deg per quadrant -> crisp 32 deg cardinal gaps

    for q in 0..4 {
        let diag = (45.0 + 90.0 * q as f32).to_radians();
        let a0 = diag - half_span;
        let a1 = diag + half_span;

        // 1. Translucent middle glass fill inside each of the 4 reticle quadrants
        //    (stronger tint near outer rim, lighter translucency toward the inner middle!)
        push_arc_sector(out, c, r_mid, r_out, a0, a1, mid_fill_col, 8);
        push_arc_sector(
            out,
            c,
            r_in,
            r_mid,
            a0,
            a1,
            [mid_fill_col[0], mid_fill_col[1], mid_fill_col[2], mid_fill_col[3] * 0.55],
            8,
        );

        // 2. Subtle dark backing arc behind outer rim for high readability over bright backgrounds
        push_arc_sector(out, c, r_out - 2.6, r_out + 1.4, a0, a1, dark_back, 8);

        // 3. Bright KOTOR II outer highlight rim + delicate inner arc rim
        push_arc_sector(out, c, r_out - 1.6, r_out + 0.8, a0, a1, rim_col, 8);
        push_arc_sector(out, c, r_in - 0.6, r_in + 0.7, a0, a1, inner_edge_col, 8);

        // 4. Radial end-caps sealing each of the 4 quadrant sections
        for &a in &[a0, a1] {
            let p_in = (c.0 + a.cos() * r_in, c.1 + a.sin() * r_in);
            let p_out = (c.0 + a.cos() * r_out, c.1 + a.sin() * r_out);
            push_line(out, p_in, p_out, 1.5, rim_col);
        }

        // 5. Crisp diagonal outer highlight wings (classic KOTOR II corner lock tabs)
        let w_in = (c.0 + diag.cos() * (r_out - 1.0), c.1 + diag.sin() * (r_out - 1.0));
        let w_out = (c.0 + diag.cos() * (r_out + 6.0), c.1 + diag.sin() * (r_out + 6.0));
        push_line(out, w_in, w_out, 2.4, wing_col);
    }

    // Subtle cardinal inward cross-ticks at N/E/S/W framing the open transparent center
    for k in 0..4 {
        let card = (90.0 * k as f32).to_radians();
        let p0 = (c.0 + card.cos() * (r_in - 3.6), c.1 + card.sin() * (r_in - 3.6));
        let p1 = (c.0 + card.cos() * (r_in + 1.2), c.1 + card.sin() * (r_in + 1.2));
        push_line(out, p0, p1, 1.4, inner_edge_col);
    }

    // Small semi-transparent center aim pip leaving the target clearly visible
    push_disc(out, c, 2.2, dot_col, 10);
}

/// Renders subtle ballistic 3D lightsaber cauterize embers, fine smoke flecks, and realistic arterial mist droplets.
fn draw_world_gore_particles(
    particles: &[GoreParticleVfx],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for p in particles {
        if p.max_age_s <= 0.0 {
            continue;
        }
        let t = (p.age_s / p.max_age_s).clamp(0.0, 1.0);
        let fade = (1.0 - t).powf(0.85);
        if fade <= 0.02 {
            continue;
        }
        let Some(head) = project_world_to_virtual(p.pos, camera, aspect) else { continue };
        let tail_world = p.pos - p.vel * if p.is_smoke { 0.055 } else if p.is_ember { 0.036 } else { 0.032 };
        let col = [p.color[0], p.color[1], p.color[2], p.color[3] * fade];
        if p.is_smoke {
            // Soft wispy curling translucent cauterize smoke plume (visible against tarmac, zero dots!).
            let w_head = p.size * (1.10 + 1.20 * t);
            let w_tail = p.size * (1.55 + 1.45 * t);
            let smoke_a = col[3] * 0.58;
            if let Some(tail) = project_world_to_virtual(tail_world, camera, aspect) {
                push_tapered_streak(
                    out,
                    head,
                    tail,
                    w_head,
                    w_tail,
                    [col[0], col[1], col[2], smoke_a * 0.80],
                    [col[0], col[1], col[2], 0.0],
                );
            }
            push_disc(out, head, w_head * 0.78, [col[0], col[1], col[2], smoke_a * 0.48], 8);
        } else if let Some(tail) = project_world_to_virtual(tail_world, camera, aspect) {
            let w = p.size * (0.55 + 0.45 * fade);
            if p.is_ember {
                push_tapered_streak(out, head, tail, w * 1.25, 0.6, col, [col[0], col[1] * 0.4, 0.02, 0.0]);
                push_disc(out, head, w * 0.45, [1.0, 0.95, 0.82, 0.88 * fade], 6);
            } else {
                push_tapered_streak(out, head, tail, w * 1.15, w * 0.28, col, [col[0] * 0.4, col[1] * 0.3, col[2] * 0.3, 0.05 * fade]);
                push_disc(out, head, w * 0.48, col, 6);
            }
        } else {
            push_disc(out, head, p.size * 0.48, col, 6);
        }
    }
}

/// Renders crackling, organic ground-hugging 3D burning molten fire pools left by Furnace Boss fireballs:
/// irregular dark scorched soot base, fractured glowing molten slag patches on the 3D floor plane,
/// 16 flickering jagged vertical flame tongues, curling soot wisps, and rising spark motes!
fn draw_world_fire_pools(
    pools: &[FirePoolVfx],
    clock_s: f32,
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for pool in pools {
        if pool.remaining_s <= 0.0 || pool.max_duration_s <= 0.0 || pool.radius <= 0.05 {
            continue;
        }
        let fade = (pool.remaining_s / 0.85).clamp(0.0, 1.0);
        let center_z = pool.pos + Vec3::Z * 0.04;
        let Some(sc_center) = project_world_to_virtual(center_z, camera, aspect) else {
            continue;
        };
        let px_per_m = project_world_to_virtual(center_z + Vec3::Z * 0.5, camera, aspect)
            .map(|top| ((top.0 - sc_center.0).hypot(top.1 - sc_center.1) * 2.0).clamp(18.0, 140.0))
            .unwrap_or(52.0);
        let seed = ((pool.pos.x * 131.7 + pool.pos.y * 257.3).to_bits()) ^ 0x517C_C1B7;

        // 1. Irregular dark scorched soot & charred ash floor base (true 3D ground-plane polygon!)
        const BASE_N: usize = 12;
        let mut base_pts = [(0.0f32, 0.0f32); BASE_N];
        let mut base_valid = true;
        for i in 0..BASE_N {
            let ang = (i as f32 / BASE_N as f32) * std::f32::consts::TAU;
            let rad = pool.radius * (0.86 + 0.30 * spark_hash(seed, i as u32, 1));
            let wp = center_z + Vec3::new(ang.cos() * rad, ang.sin() * rad, 0.0);
            if let Some(sp) = project_world_to_virtual(wp, camera, aspect) {
                base_pts[i] = sp;
            } else {
                base_valid = false;
                break;
            }
        }
        if base_valid {
            let soot_center = [0.06, 0.025, 0.015, 0.66 * fade];
            let soot_edge = [0.03, 0.015, 0.010, 0.0];
            for i in 0..BASE_N {
                push_tri_grad(out, sc_center, soot_center, base_pts[i], soot_edge, base_pts[(i + 1) % BASE_N], soot_edge);
            }
        }

        // 2. 8 irregular glowing molten slag patches & cracked lava pockets on the 3D floor plane
        for p_idx in 0..8u32 {
            let pf = p_idx as f32;
            let ang = pf * 2.399_963 + spark_hash(seed, p_idx, 3) * 0.6;
            let dist = pool.radius * (0.14 + 0.66 * ((pf + 0.5) / 8.0).sqrt());
            let patch_c = center_z + Vec3::new(ang.cos() * dist, ang.sin() * dist, 0.01);
            let Some(spc) = project_world_to_virtual(patch_c, camera, aspect) else {
                continue;
            };
            let pulse = 0.72 + 0.28 * (clock_s * (8.5 + (p_idx % 4) as f32 * 1.9) + pf * 2.1).sin();
            let patch_r = pool.radius * (0.18 + 0.14 * spark_hash(seed, p_idx, 4));

            const PATCH_N: usize = 5;
            let mut outer_pts = [(0.0f32, 0.0f32); PATCH_N];
            let mut inner_pts = [(0.0f32, 0.0f32); PATCH_N];
            let mut ok = true;
            for j in 0..PATCH_N {
                let a = (j as f32 / PATCH_N as f32) * std::f32::consts::TAU + spark_hash(seed, p_idx * 7 + j as u32, 5) * 0.5;
                let rr = patch_r * (0.68 + 0.55 * spark_hash(seed, p_idx * 7 + j as u32, 6));
                let wp_o = patch_c + Vec3::new(a.cos() * rr, a.sin() * rr, 0.0);
                let wp_i = patch_c + Vec3::new(a.cos() * rr * 0.48, a.sin() * rr * 0.48, 0.005);
                if let (Some(so), Some(si)) = (
                    project_world_to_virtual(wp_o, camera, aspect),
                    project_world_to_virtual(wp_i, camera, aspect),
                ) {
                    outer_pts[j] = so;
                    inner_pts[j] = si;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                let magma_core = [0.96, 0.24, 0.02, 0.72 * fade * pulse];
                let magma_rim = [0.76, 0.09, 0.01, 0.0];
                let slag_hot = [1.0, 0.76, 0.18, 0.86 * fade * pulse];
                let slag_rim = [1.0, 0.36, 0.04, 0.12 * fade * pulse];
                for j in 0..PATCH_N {
                    push_tri_grad(out, spc, magma_core, outer_pts[j], magma_rim, outer_pts[(j + 1) % PATCH_N], magma_rim);
                    push_tri_grad(out, spc, slag_hot, inner_pts[j], slag_rim, inner_pts[(j + 1) % PATCH_N], slag_rim);
                }
            }
        }

        // 3. 4 rising dark curling soot smoke wisps drifting above the hottest central cracks
        for s_idx in 0..4u32 {
            let sf = s_idx as f32;
            let u = (clock_s * (0.58 + 0.12 * s_idx as f32) + sf * 0.27).fract();
            let ang = sf * 1.9 + clock_s * 0.7;
            let dist = pool.radius * (0.12 + 0.38 * spark_hash(seed, s_idx, 9));
            let wp = center_z
                + Vec3::new(
                    ang.cos() * dist + (clock_s * 1.8 + sf).sin() * 0.12 * u,
                    ang.sin() * dist + (clock_s * 1.5 + sf).cos() * 0.12 * u,
                    0.18 + u * 1.05,
                );
            if let Some(sp) = project_world_to_virtual(wp, camera, aspect) {
                let env = (u * 3.5).min(1.0) * (1.0 - u).powf(0.9);
                let sr = (px_per_m * (0.16 + 0.26 * u)).clamp(6.0, 34.0);
                push_smoke_puff(
                    out,
                    sp,
                    sr,
                    clock_s * 1.4 + sf * 2.1,
                    [0.09, 0.055, 0.042, 0.36 * fade * env],
                    [0.04, 0.025, 0.02, 0.0],
                    seed.wrapping_add(s_idx * 97),
                );
            }
        }

        // 4. 16 crackling, flickering jagged flame tongues dancing unevenly across the pool radius
        for k in 0..16u32 {
            let kf = k as f32;
            let ang = kf * 2.399_963 + spark_hash(seed, k, 11) * 0.45 + 0.18 * (clock_s * 1.4 + kf).sin();
            let r_frac = (0.10 + 0.84 * ((kf + 0.4) / 16.0).sqrt()).clamp(0.08, 0.94);
            let base = center_z + Vec3::new(ang.cos() * pool.radius * r_frac, ang.sin() * pool.radius * r_frac, 0.02);
            let ph = clock_s * (11.5 + (k % 5) as f32 * 2.2) + kf * 2.4;
            let flick = (0.5 + 0.5 * ph.sin()).powf(1.3);
            let h = (0.20 + 0.44 * flick) * (1.18 - 0.52 * r_frac) * fade;
            let sway_x = (clock_s * 7.8 + kf * 1.9).cos() * 0.10 * h;
            let sway_y = (clock_s * 6.9 + kf * 2.3).sin() * 0.10 * h;
            let tip = base + Vec3::new(sway_x, sway_y, h.max(0.08));
            if let (Some(sb), Some(st)) = (
                project_world_to_virtual(base, camera, aspect),
                project_world_to_virtual(tip, camera, aspect),
            ) {
                let hw = (px_per_m * (0.09 + 0.07 * spark_hash(seed, k, 12)) * (0.7 + 0.4 * flick) * fade).clamp(3.0, 18.0);
                let asym = (spark_hash(seed, k, 13) - 0.5) * 1.8;
                push_flame_shard(
                    out,
                    sb,
                    st,
                    hw,
                    asym,
                    [1.0, 0.34, 0.03, 0.86 * fade],
                    [0.82, 0.11, 0.01, 0.68 * fade],
                    [0.72, 0.07, 0.0, 0.0],
                );
                // Inner bright incandescent gold tongue on hotter flames
                if k % 2 == 0 {
                    let mid_tip = (sb.0 + (st.0 - sb.0) * 0.68, sb.1 + (st.1 - sb.1) * 0.68);
                    push_flame_shard(
                        out,
                        sb,
                        mid_tip,
                        hw * 0.52,
                        -asym * 0.6,
                        [1.0, 0.90, 0.36, 0.90 * fade],
                        [1.0, 0.54, 0.08, 0.65 * fade],
                        [1.0, 0.30, 0.02, 0.0],
                    );
                }
            }
        }

        // 5. 10 rising dancing spark motes spiraling upward from the burning pool
        for k in 0..10u32 {
            let kf = k as f32;
            let u = (clock_s * (0.92 + 0.28 * (k % 3) as f32) + kf * 0.19).fract();
            let u_tail = (u - 0.09).max(0.0);
            let base_ang = kf * 2.399_963 + spark_hash(seed, k, 15) * 1.2;
            let base_r = pool.radius * (0.14 + 0.74 * spark_hash(seed, k, 16));
            let pos_at = |t_u: f32| -> Vec3 {
                let sw = t_u * 4.2 + kf * 1.7;
                center_z
                    + Vec3::new(
                        base_ang.cos() * base_r + sw.cos() * 0.14 * t_u,
                        base_ang.sin() * base_r + sw.sin() * 0.14 * t_u,
                        0.06 + t_u * 1.18,
                    )
            };
            if let (Some(sh), Some(st)) = (
                project_world_to_virtual(pos_at(u), camera, aspect),
                project_world_to_virtual(pos_at(u_tail), camera, aspect),
            ) {
                let sp_fade = (1.0 - u).powf(0.8) * fade;
                let col_h = if k % 3 == 0 {
                    [1.0, 0.96, 0.68, 0.96 * sp_fade]
                } else {
                    [1.0, 0.44, 0.08, 0.92 * sp_fade]
                };
                push_tapered_streak(out, sh, st, 2.8, 0.5, col_h, [col_h[0], col_h[1] * 0.4, 0.02, 0.0]);
            }
        }
    }
}

/// Renders dense, chaotic, volumetric-feeling particle molten fireballs (ZERO flat concentric target orbs!):
/// 1. 6 billowing dark ash/soot smoke puffs trailing along `-vel_dir` and rising slightly `+Z` (`0.38..0.52` alpha)
/// 2. 10 churning jagged outer flame tongues + 3 nose-turbulence licks (`#C81800` volcanic crimson -> `#FF4A00` molten orange)
/// 3. 6 tumbling asymmetric incandescent slag chunks & white-hot magma core flecks
/// 4. 8 flying trailing bright yellow-white & crimson spark streaks peeling off backward with gravity sag!
fn draw_world_fireballs(
    fireballs: &[MoltenFireballVfx],
    clock_s: f32,
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for fb in fireballs {
        let Some(sc) = project_world_to_virtual(fb.pos, camera, aspect) else {
            continue;
        };
        // Perspective-correct screen radius by projecting one world radius above the fireball center
        let r_px = project_world_to_virtual(fb.pos + Vec3::Z * fb.radius, camera, aspect)
            .map(|top| ((top.0 - sc.0).hypot(top.1 - sc.1)).clamp(10.0, 72.0))
            .unwrap_or(22.0);
        let life_frac = (fb.age_s / fb.max_life.max(0.1)).clamp(0.0, 1.0);
        let scale = 1.0 - 0.10 * life_frac;
        let r = r_px * scale;

        // Deterministic per-fireball seed so simultaneous fireballs churn independently
        let seed = ((fb.vel.x * 73.1 + fb.vel.y * 137.3 + fb.max_life * 53.7).to_bits()) ^ 0x9E37_79B9;
        let t = clock_s + fb.age_s * 0.65;

        // Orthonormal 3D basis aligned with fireball flight velocity
        let fwd = if fb.vel.length_squared() > 1e-4 {
            fb.vel.normalize()
        } else {
            Vec3::X
        };
        let ref_up = if fwd.z.abs() < 0.90 { Vec3::Z } else { Vec3::Y };
        let right = fwd.cross(ref_up).normalize_or_zero();
        let up = right.cross(fwd).normalize_or_zero();

        // --- LAYER 1: Billowing Dark Ash / Soot Smoke Plume (6 irregular tumbling puffs trailing `-vel_dir`, rising `+Z`) ---
        for i in 0..6u32 {
            let fi = i as f32;
            let phase = (fb.age_s * 2.6 + fi / 6.0).fract();
            let back_dist = fb.radius * (0.48 + phase * 3.85);
            let rise_z = fb.radius * (0.16 + phase * 1.48);
            let swirl_r = fb.radius * (0.32 + 0.56 * phase);
            let swirl_a = t * 6.4 + fi * 2.15 + spark_hash(seed, i, 1) * 4.0;
            let puff_world = fb.pos
                - fwd * back_dist
                + Vec3::Z * rise_z
                + (right * swirl_a.cos() + up * swirl_a.sin()) * swirl_r;
            if let Some(sp) = project_world_to_virtual(puff_world, camera, aspect) {
                let env = (phase * 4.2).min(1.0) * (1.0 - phase).powf(0.82);
                let puff_r = r * (0.56 + 0.88 * phase) * (0.82 + 0.30 * spark_hash(seed, i, 2));
                let soot_a = (0.40 + 0.12 * spark_hash(seed, i, 3)) * env; // peak 0.40..0.52
                let rot = t * (2.4 + 0.6 * fi) + fi * 1.3;
                // Dark charcoal-brown ash puff
                push_smoke_puff(
                    out,
                    sp,
                    puff_r,
                    rot,
                    [0.10, 0.058, 0.045, soot_a],
                    [0.04, 0.022, 0.018, 0.0],
                    seed.wrapping_add(i * 131),
                );
                // Furnace under-glow catching the nearest smoke puffs
                if phase < 0.42 {
                    let glow_env = (1.0 - phase / 0.42) * env;
                    push_smoke_puff(
                        out,
                        (sp.0, sp.1 + puff_r * 0.12),
                        puff_r * 0.62,
                        -rot * 0.8,
                        [0.42, 0.10, 0.02, 0.34 * glow_env],
                        [0.24, 0.04, 0.01, 0.0],
                        seed.wrapping_add(i * 173 + 7),
                    );
                }
            }
        }

        // --- LAYER 2: Churning Outer Flame Tongues (10 jagged whipped shards + 3 turbulent nose licks) ---
        // Faint irregular furnace heat-haze behind cluster (lumpy 7-gon, NOT a smooth circular target ring!)
        push_smoke_puff(
            out,
            sc,
            r * 1.48,
            t * 4.5,
            [0.92, 0.20, 0.02, 0.22],
            [0.78, 0.09, 0.0, 0.0],
            seed ^ 0x1A2B_3C4D,
        );

        for i in 0..10u32 {
            let fi = i as f32;
            let ph = t * 14.0 + fi * 2.1 + spark_hash(seed, i, 4) * std::f32::consts::TAU;
            let lick = 0.62 + 0.58 * (0.5 + 0.5 * ph.sin());
            let az = (fi / 10.0) * std::f32::consts::TAU + 0.36 * (t * 5.2 + fi * 1.4).sin();
            let radial = right * az.cos() + up * az.sin();

            let base_off = radial * (fb.radius * (0.20 + 0.34 * spark_hash(seed, i, 5)))
                + fwd * (fb.radius * (0.34 - 0.55 * spark_hash(seed, i, 6)));
            let tip_off = base_off
                - fwd * (fb.radius * (1.10 + 1.55 * lick))
                + radial * (fb.radius * (0.64 + 0.68 * lick))
                + Vec3::Z * (fb.radius * 0.36 * lick);

            if let (Some(sb), Some(st)) = (
                project_world_to_virtual(fb.pos + base_off, camera, aspect),
                project_world_to_virtual(fb.pos + tip_off, camera, aspect),
            ) {
                let hw = r * (0.26 + 0.22 * spark_hash(seed, i, 7)) * (0.72 + 0.36 * lick);
                let asym = (spark_hash(seed, i, 8) - 0.5) * 1.9;
                // Volcanic crimson `#C81800` -> molten flame orange `#FF4A00`
                let orange_g = 0.29 + 0.16 * (i % 3) as f32 * 0.5;
                push_flame_shard(
                    out,
                    sb,
                    st,
                    hw,
                    asym,
                    [1.0, orange_g, 0.02, 0.90],
                    [0.784, 0.094, 0.0, 0.74],
                    [0.70, 0.06, 0.0, 0.0],
                );
            }
        }

        // 3 shorter roaring turbulence licks flaring unevenly around the leading nose so head-on views stay jagged!
        for i in 0..3u32 {
            let fi = i as f32;
            let ph = t * 16.5 + fi * 2.4 + 1.1;
            let lick = 0.70 + 0.45 * (0.5 + 0.5 * ph.sin());
            let az = t * 3.8 + fi * (std::f32::consts::TAU / 3.0);
            let radial = right * az.cos() + up * az.sin();
            let base_w = fb.pos + fwd * (fb.radius * 0.25) + radial * (fb.radius * 0.14);
            let tip_w = base_w + radial * (fb.radius * (0.85 * lick)) - fwd * (fb.radius * 0.35);
            if let (Some(sb), Some(st)) = (
                project_world_to_virtual(base_w, camera, aspect),
                project_world_to_virtual(tip_w, camera, aspect),
            ) {
                push_flame_shard(
                    out,
                    sb,
                    st,
                    r * 0.30 * lick,
                    (fi - 1.0) * 0.7,
                    [1.0, 0.52, 0.06, 0.88],
                    [0.92, 0.18, 0.02, 0.68],
                    [0.78, 0.08, 0.0, 0.0],
                );
            }
        }

        // --- LAYER 3: Tumbling Incandescent Slag Chunks & White-Hot Asymmetric Ember Core (6 irregular shards) ---
        for i in 0..6u32 {
            let fi = i as f32;
            let is_white_core = i >= 3;
            let ang = t * (8.5 + fi * 1.9) + spark_hash(seed, i, 10) * std::f32::consts::TAU;
            let orbit = fb.radius * if is_white_core {
                0.08 + 0.22 * spark_hash(seed, i, 11)
            } else {
                0.24 + 0.32 * spark_hash(seed, i, 11)
            };
            let axial = fb.radius * (0.28 - 0.12 * fi);
            let chunk_w = fb.pos + (right * ang.cos() + up * ang.sin()) * orbit + fwd * axial;
            if let Some(sc_i) = project_world_to_virtual(chunk_w, camera, aspect) {
                let rot = t * (10.5 + fi * 2.3) * if i % 2 == 0 { 1.0 } else { -1.0 };
                let cr = r * if is_white_core {
                    0.22 + 0.14 * spark_hash(seed, i, 12)
                } else {
                    0.32 + 0.18 * spark_hash(seed, i, 12)
                };
                if is_white_core {
                    push_slag_chunk(
                        out,
                        sc_i,
                        cr,
                        rot,
                        [1.0, 0.98, 0.82, 0.98],
                        [1.0, 0.78, 0.20, 0.86],
                        seed.wrapping_add(i * 211 + 19),
                    );
                } else {
                    push_slag_chunk(
                        out,
                        sc_i,
                        cr,
                        rot,
                        [1.0, 0.72, 0.14, 0.95],
                        [1.0, 0.30, 0.03, 0.72],
                        seed.wrapping_add(i * 199 + 11),
                    );
                }
            }
        }

        // --- LAYER 4: Flying Trailing Spark Motes (8 crisp yellow-white & crimson streaks peeling backward with gravity sag) ---
        for i in 0..8u32 {
            let fi = i as f32;
            let u = (fb.age_s * (3.1 + 0.42 * (i % 3) as f32) + fi * 0.125).fract();
            let u_prev = (u - 0.085).max(0.0);
            let az = spark_hash(seed, i, 20) * std::f32::consts::TAU + t * 1.4;
            let spread = fb.radius * (0.45 + 1.10 * spark_hash(seed, i, 21));
            let radial = right * az.cos() + up * az.sin();
            let spark_pos = |tu: f32| -> Vec3 {
                fb.pos
                    - fwd * (fb.radius * (0.42 + tu * 4.9))
                    + radial * (spread * (0.35 + tu * 1.25))
                    - Vec3::Z * (0.58 * tu * tu)
            };
            if let (Some(sh), Some(st)) = (
                project_world_to_virtual(spark_pos(u), camera, aspect),
                project_world_to_virtual(spark_pos(u_prev), camera, aspect),
            ) {
                let sf = (1.0 - u).powf(0.72);
                let w_head = (2.2 + 1.6 * (r / 24.0).clamp(0.7, 1.5)) * (0.55 + 0.45 * sf);
                if i % 2 == 0 {
                    // Blazing yellow-white incandescent spark streak
                    push_tapered_streak(
                        out,
                        sh,
                        st,
                        w_head,
                        0.5,
                        [1.0, 0.96, 0.66, 0.96 * sf],
                        [1.0, 0.56, 0.10, 0.0],
                    );
                } else {
                    // Vivid volcanic crimson-orange ember spark
                    push_tapered_streak(
                        out,
                        sh,
                        st,
                        w_head * 0.92,
                        0.45,
                        [1.0, 0.34, 0.06, 0.94 * sf],
                        [0.78, 0.08, 0.01, 0.0],
                    );
                }
            }
        }
    }
}

/// Renders unmistakable 3D perspective Star Wars projectiles matching every KOTOR II weapon class:
/// - `LaserBolt`: volumetric outer glow, saturated plasma sheath, white-hot core & tip flare
///   (Red Blasters, Yellow Mining Lasers, Blue Ion Bolts, White Disruptors).
/// - `QuarrelBolt` (Bowcaster / War Crossbow): glowing emerald plasma-sheathed quarrel with energy fins!
/// - `SonicWave` (Sonic Pistol / Sonic Rifle): true expanding concentric 3D sonic shockwave rings!
fn draw_world_blaster_bolts(
    bolts: &[BlasterBoltVfx],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    let cam_fwd = camera.forward();
    let near_d = 0.35f32;
    for b in bolts {
        let a = b.color[3].clamp(0.0, 1.0);

        // SHAPE 1: True Expanding 3D Concentric Sonic Wave Projectiles (Sonic Pistol / Sonic Rifle)!
        if b.shape == tsl_render::window::BoltProjectileShape::SonicWave {
            let travel_dir = (b.head - b.tail).normalize_or_zero();
            if travel_dir.length_squared() < 0.25 {
                continue;
            }
            let up_ref = if travel_dir.z.abs() < 0.90 { Vec3::Z } else { Vec3::X };
            let u_axis = up_ref.cross(travel_dir).normalize_or_zero();
            let v_axis = travel_dir.cross(u_axis).normalize_or_zero();
            let w_scale = b.width_scale.clamp(0.75, 2.0);
            let age = b.age_s.max(0.0);
            let base_r = (0.14 + age * 0.56).clamp(0.14, 0.52) * w_scale;

            // Draw 3 staggered concentric sonic wave rings traveling through 3D space!
            for ring_i in 0..3usize {
                let offset = ring_i as f32 * 0.28;
                let center = b.head - travel_dir * offset;
                let depth = (center - camera.position).dot(cam_fwd);
                if depth <= near_d {
                    continue;
                }
                let ring_r = base_r * (1.0 - ring_i as f32 * 0.24).max(0.32);
                let ring_alpha = a * (1.0 - ring_i as f32 * 0.26).max(0.28);
                let shimmer = 0.85 + 0.15 * ((age * 28.0 + ring_i as f32 * 2.1).sin());
                let outer_col = [b.color[0], b.color[1], b.color[2], 0.36 * ring_alpha * shimmer];
                let crest_col = [
                    (0.70 + 0.30 * b.color[0]).min(1.0),
                    (0.84 + 0.16 * b.color[1]).min(1.0),
                    (0.92 + 0.08 * b.color[2]).min(1.0),
                    0.92 * ring_alpha * shimmer,
                ];
                let mid_dist = (center - camera.position).length().max(2.0);
                let stroke = (8.0 / mid_dist).clamp(0.55, 2.1) * w_scale;

                let segs = 16usize;
                let mut prev_pt: Option<(f32, f32)> = None;
                let mut first_pt: Option<(f32, f32)> = None;
                for s in 0..=segs {
                    let ang = (s as f32 / segs as f32) * std::f32::consts::TAU;
                    let wobble = 1.0 + 0.05 * ((ang * 4.0 + age * 22.0).sin());
                    let wp = center + (u_axis * ang.cos() + v_axis * ang.sin()) * (ring_r * wobble);
                    let Some(sp) = project_world_to_virtual(wp, camera, aspect) else {
                        prev_pt = None;
                        continue;
                    };
                    if first_pt.is_none() {
                        first_pt = Some(sp);
                    }
                    if let Some(p) = prev_pt {
                        push_line(out, p, sp, 5.2 * stroke, outer_col);
                        push_line(out, p, sp, 2.0 * stroke, crest_col);
                    }
                    prev_pt = Some(sp);
                }
                if let (Some(p), Some(f)) = (prev_pt, first_pt) {
                    push_line(out, p, f, 5.2 * stroke, outer_col);
                    push_line(out, p, f, 2.0 * stroke, crest_col);
                }
            }
            if let Some(sh) = project_world_to_virtual(b.head, camera, aspect) {
                let d = (b.head - camera.position).length().max(2.0);
                let ds = (9.0 / d).clamp(0.45, 1.8) * w_scale;
                push_disc(out, sh, 4.6 * ds, [b.color[0], b.color[1], b.color[2], 0.34 * a], 10);
                push_disc(out, sh, 1.8 * ds, [0.94, 0.99, 1.0, 0.85 * a], 8);
            }
            continue;
        }

        // SHAPE 2 & 3: Volumetric LaserBolt & Bowcaster QuarrelBolt!
        let mut p0 = b.tail;
        let mut p1 = b.head;
        let d0 = (p0 - camera.position).dot(cam_fwd);
        let d1 = (p1 - camera.position).dot(cam_fwd);
        if d0 <= near_d && d1 <= near_d {
            continue;
        }
        if d0 < near_d {
            let t = ((near_d - d0) / (d1 - d0)).clamp(0.0, 1.0);
            p0 = p0.lerp(p1, t);
        } else if d1 < near_d {
            let t = ((near_d - d1) / (d0 - d1)).clamp(0.0, 1.0);
            p1 = p1.lerp(p0, t);
        }
        let (Some(st), Some(sh)) = (
            project_world_to_virtual(p0, camera, aspect),
            project_world_to_virtual(p1, camera, aspect),
        ) else {
            continue;
        };
        let mid_dist = ((p0 + p1) * 0.5 - camera.position).length().max(2.0);
        let dist_scale = (9.5 / mid_dist).clamp(0.45, 2.0) * b.width_scale.clamp(0.7, 2.2);
        let outer = [b.color[0], b.color[1], b.color[2], 0.36 * a];
        let sheath = [b.color[0], b.color[1], b.color[2], 0.90 * a];
        let core = [
            (0.80 + 0.20 * b.color[0]).min(1.0),
            (0.80 + 0.20 * b.color[1]).min(1.0),
            (0.80 + 0.20 * b.color[2]).min(1.0),
            0.98 * a,
        ];
        let dx = sh.0 - st.0;
        let dy = sh.1 - st.1;
        let seg_len_sq = dx * dx + dy * dy;
        if seg_len_sq > 4.0 {
            push_line(out, st, sh, 12.5 * dist_scale, outer);
            push_line(out, st, sh, 6.2 * dist_scale, sheath);
            push_line(out, st, sh, 2.6 * dist_scale, core);
            if b.shape == tsl_render::window::BoltProjectileShape::QuarrelBolt {
                // Iconic Bowcaster quarrel cross-flare energy fins near the leading head!
                let seg_len = seg_len_sq.sqrt().max(1.0);
                let nx = -dy / seg_len;
                let ny = dx / seg_len;
                let fin_base = (sh.0 - (dx / seg_len) * (6.5 * dist_scale), sh.1 - (dy / seg_len) * (6.5 * dist_scale));
                let fin_span = 7.8 * dist_scale;
                let fin_l = (fin_base.0 + nx * fin_span, fin_base.1 + ny * fin_span);
                let fin_r = (fin_base.0 - nx * fin_span, fin_base.1 - ny * fin_span);
                push_line(out, fin_l, fin_r, 4.4 * dist_scale, outer);
                push_line(out, fin_l, fin_r, 2.2 * dist_scale, core);
            }
        }
        // Incandescent leading bolt tip flare!
        push_disc(out, sh, 7.2 * dist_scale, outer, 10);
        push_disc(out, sh, 3.8 * dist_scale, sheath, 10);
        push_disc(out, sh, 1.9 * dist_scale, [1.0, 0.99, 0.96, 0.98 * a], 8);
    }
}

/// Renders crackling 3D Force Storm / Lightning / Death Field / Destroy Droid / Stasis arcs in world space!
fn draw_world_force_bolts(
    bolts: &[ForceBoltVfx],
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    for b in bolts {
        if b.lifetime_s <= 0.0 {
            continue;
        }
        let t = (b.age_s / b.lifetime_s).clamp(0.0, 1.0);
        let fade = (1.0 - t).powf(0.75);
        if fade <= 0.02 {
            continue;
        }
        let n_segs = 8usize;
        let n_strands = b.forks.clamp(1, 4) as usize;
        let jitter_tick = (b.age_s * 24.0) as u32;
        let span_scale = (b.from.distance(b.to) / 3.2).clamp(0.16, 1.0);
        for strand in 0..n_strands {
            let mut prev_pt: Option<(f32, f32)> = None;
            let amp = (if strand == 0 { 0.24 } else { 0.42 }) * span_scale;
            for i in 0..=n_segs {
                let u = i as f32 / n_segs as f32;
                let env = (u * std::f32::consts::PI).sin();
                let s_base = b.seed.wrapping_add(jitter_tick * 131).wrapping_add((strand as u32) * 977);
                let jx = (spark_hash(s_base, i as u32, 1) - 0.5) * 2.0 * amp * env;
                let jy = (spark_hash(s_base, i as u32, 2) - 0.5) * 2.0 * amp * env;
                let jz = (spark_hash(s_base, i as u32, 3) - 0.5) * 2.0 * amp * env + (0.14 * span_scale) * env;
                let world_p = b.from.lerp(b.to, u) + Vec3::new(jx, jy, jz);
                if let Some(cur) = project_world_to_virtual(world_p, camera, aspect) {
                    if let Some(prev) = prev_pt {
                        let w_outer = if strand == 0 { 9.0 } else { 5.0 } * (0.45 + 0.55 * fade);
                        push_line(out, prev, cur, w_outer, [b.color[0], b.color[1], b.color[2], 0.42 * fade]);
                        push_line(out, prev, cur, w_outer * 0.45, [b.color[0], b.color[1], b.color[2], 0.90 * fade]);
                        if strand == 0 {
                            push_line(out, prev, cur, w_outer * 0.20, [1.0, 0.99, 1.0, 0.96 * fade]);
                        }
                    }
                    prev_pt = Some(cur);
                }
            }
        }
    }
}

/// Renders razor-sharp Sekiro / Metal Gear Rising diegetic YELLOW (Parry `[LT]`) vs RED (Evade `[B]`)
/// 8-point tapered diamond weapon-hand star-glints (ZERO flat 2D coins, ZERO concentric bullseyes, ZERO stray hip discs!).
fn draw_enemy_telegraph_glows(
    telegraphs: &[EnemyTelegraphVisual],
    use_pad_prompts: bool,
    camera: &Camera,
    aspect: f32,
    font: Option<&FontAtlasData>,
    out: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let mut best_callout: Option<(f32, (f32, f32), [f32; 4], &'static str)> = None;
    for tg in telegraphs {
        let Some(hp) = project_world_to_virtual(tg.hand_world, camera, aspect) else {
            continue;
        };
        if !(52.0..=(UI_W - 52.0)).contains(&hp.0) || !(96.0..=(UI_H - 52.0)).contains(&hp.1) {
            continue;
        }
        let pulse = 0.82 + 0.18 * (tg.progress_01 * std::f32::consts::TAU * 3.0).sin().abs();
        let (core_col, tag) = if tg.unblockable {
            ([1.0, 0.18, 0.14, 0.98], if use_pad_prompts { "EVADE [B]" } else { "EVADE [SPC]" })
        } else {
            ([1.0, 0.88, 0.16, 0.98], if use_pad_prompts { "PARRY [LT]" } else { "PARRY [SHIFT]" })
        };
        // Razor-sharp anamorphic 8-point weapon-hand star-glint (NO flat opaque coin discs or concentric rings!)
        let arm_h = 38.0 * pulse;
        let arm_v = 30.0 * pulse;
        let diag = 17.5 * pulse;
        let fade_end = [core_col[0], core_col[1], core_col[2], 0.0];
        push_tapered_streak(out, hp, (hp.0 - arm_h, hp.1), 4.6, 0.3, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0 + arm_h, hp.1), 4.6, 0.3, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0, hp.1 - arm_v), 4.2, 0.3, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0, hp.1 + arm_v), 4.2, 0.3, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0 - diag, hp.1 - diag), 2.4, 0.2, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0 + diag, hp.1 + diag), 2.4, 0.2, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0 - diag, hp.1 + diag), 2.4, 0.2, core_col, fade_end);
        push_tapered_streak(out, hp, (hp.0 + diag, hp.1 - diag), 2.4, 0.2, core_col, fade_end);
        // Tiny blazing white-hot pinpoint center star
        push_disc(out, hp, 4.8, [1.0, 0.99, 0.94, 0.98], 10);

        let priority = (if tg.unblockable { 2.0 } else { 1.0 }) + tg.progress_01;
        if best_callout.as_ref().is_none_or(|b| priority > b.0) {
            best_callout = Some((priority, hp, core_col, tag));
        }
    }
    if let Some((_, hp, core_col, tag)) = best_callout {
        let tw = measure_text(font, tag, 10.5, 0.40);
        let tx = (hp.0 - tw * 0.5).clamp(28.0, UI_W - tw - 28.0);
        let ty = (hp.1 - 38.0).clamp(124.0, UI_H - 64.0);
        push_rect(out, [tx - 7.0, ty - 3.5, tw + 14.0, 19.0], [0.04, 0.02, 0.03, 0.92]);
        push_border(out, [tx - 7.0, ty - 3.5, tw + 14.0, 19.0], 1.2, core_col);
        draw_text(text, out, font, tag, tx, ty, 10.5, core_col, 0.40);
    }
}

/// Authentic KOTOR II dark translucent teal-bordered top-menu `barkbubble_p` ambient dialogue box.
/// Skipped completely when `hud.use_vanilla_bark_overlay == true` because `PlayUi`'s native
/// `CSWGuiBarkBubble` (`barkbubble_p.gui`) is already displaying the bark at top-center!
fn draw_boss_scream_bark(
    hud: &HudSnapshot,
    y: f32,
    font: Option<&FontAtlasData>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    if hud.use_vanilla_bark_overlay {
        return;
    }
    let Some((line, rem_s)) = &hud.boss_scream_bark else {
        return;
    };
    if *rem_s <= 0.01 || line.trim().is_empty() {
        return;
    }
    let alpha = (*rem_s / 0.45).clamp(0.0, 1.0);
    let font_h = 11.4;
    let max_text_w = 680.0;
    let fitted = truncate_text_to_width(font, line.trim(), font_h, 0.34, max_text_w);
    let tw = measure_text(font, &fitted, font_h, 0.34);
    let bw = (tw + 48.0).clamp(320.0, 740.0);
    let bh = 38.0; // Spans y = 14..52 when placed at top-center (y = 14.0)
    let bx = (UI_W - bw) * 0.5;
    let rect = [bx, y, bw, bh];

    // Authentic KOTOR II `barkbubble_p` dark translucent obsidian-teal backing + chamfered cyan-teal border
    push_chamfered_rect(over, rect, 6.0, [0.024, 0.072, 0.088, 0.88 * alpha]);
    push_chamfered_border(over, rect, 6.0, 1.25, [0.16, 0.70, 0.74, 0.92 * alpha]);
    push_chamfered_border(
        over,
        [bx + 3.0, y + 3.0, bw - 6.0, bh - 6.0],
        4.0,
        0.8,
        [0.14, 0.54, 0.58, 0.44 * alpha],
    );
    // Subtle KOTOR II side accents (cool cyan-teal, NOT a loud crimson banner)
    push_rect(over, [bx + 6.0, y + 9.0, 2.2, bh - 18.0], [0.30, 0.90, 0.88, 0.80 * alpha]);
    push_rect(over, [bx + bw - 8.2, y + 9.0, 2.2, bh - 18.0], [0.30, 0.90, 0.88, 0.80 * alpha]);

    let tx = bx + (bw - tw).max(20.0) * 0.5;
    let ty = y + (bh - font_h) * 0.5 - 0.5;
    // Crisp 1 px drop shadow + warm parchment-cyan dialogue text
    draw_text(
        text,
        over,
        font,
        &fitted,
        tx + 1.0,
        ty + 1.0,
        font_h,
        [0.01, 0.03, 0.035, 0.92 * alpha],
        0.34,
    );
    draw_text(
        text,
        over,
        font,
        &fitted,
        tx,
        ty,
        font_h,
        [0.92, 0.96, 0.88, alpha],
        0.34,
    );
}

/// Renders a blazing 3D floor-plane crimson danger zone & shrinking lock-in impact ring during
/// Prototype Mining Droid's Thruster Jump & Slam attack (`JumpTelegraph` -> `JumpAirborne`).
fn draw_world_jump_slam_telegraphs(
    targets: &[JumpSlamTelegraphVfx],
    clock_s: f32,
    camera: &Camera,
    aspect: f32,
    out: &mut Vec<UiVertex>,
) {
    const SEGS: usize = 28;
    for t in targets {
        if t.radius <= 0.1 {
            continue;
        }
        let prog = t.progress_01.clamp(0.0, 1.0);
        let pulse = 0.78 + 0.22 * (clock_s * 14.0).sin();
        let center = t.pos + Vec3::Z * 0.06;
        let Some(sc_c) = project_world_to_virtual(center, camera, aspect) else {
            continue;
        };

        // 1. Project ring vertices independently so segments behind the camera near-plane never abort the visible front arcs!
        let mut outer_pts = [None; SEGS];
        let mut inner_pts = [None; SEGS];
        let mut shock_pts = [None; SEGS];
        let shrink_r = t.radius * (1.0 - prog * 0.84).max(0.16);
        let shock_r = t.radius * 1.80;
        for i in 0..SEGS {
            let a = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
            let (sa, ca) = a.sin_cos();
            outer_pts[i] = project_world_to_virtual(center + Vec3::new(ca * t.radius, sa * t.radius, 0.0), camera, aspect);
            inner_pts[i] = project_world_to_virtual(center + Vec3::new(ca * shrink_r, sa * shrink_r, 0.01), camera, aspect);
            shock_pts[i] = project_world_to_virtual(center + Vec3::new(ca * shock_r, sa * shock_r, 0.0), camera, aspect);
        }

        let fill_c = [1.0, 0.16, 0.04, (0.24 + 0.22 * prog) * pulse];
        let fill_e = [0.95, 0.08, 0.02, 0.04];
        for i in 0..SEGS {
            let j = (i + 1) % SEGS;
            if let (Some(p0), Some(p1)) = (outer_pts[i], outer_pts[j]) {
                push_tri_grad(out, sc_c, fill_c, p0, fill_e, p1, fill_e);
                push_line(out, p0, p1, 3.6, [1.0, 0.22, 0.06, 0.96 * pulse]);
            }
            if let (Some(p0), Some(p1)) = (inner_pts[i], inner_pts[j]) {
                push_line(out, p0, p1, 2.8, [1.0, 0.86, 0.28, 0.95]);
            }
            if i % 2 == 0
                && let (Some(p0), Some(p1)) = (shock_pts[i], shock_pts[j])
            {
                push_line(out, p0, p1, 2.0, [1.0, 0.44, 0.10, 0.50]);
            }
        }
        // Center impact crosshairs
        for (ax, ay) in [(1.0f32, 0.0f32), (0.0, 1.0)] {
            let p0 = center - Vec3::new(ax, ay, 0.0) * (t.radius * 0.45);
            let p1 = center + Vec3::new(ax, ay, 0.0) * (t.radius * 0.45);
            if let (Some(s0), Some(s1)) = (
                project_world_to_virtual(p0, camera, aspect),
                project_world_to_virtual(p1, camera, aspect),
            ) {
                push_line(out, s0, s1, 2.0, [1.0, 0.72, 0.24, 0.70]);
            }
        }
    }
}

/// Renders an authentic KOTOR II widescreen letterboxed cinematic surrender cutscene overlay
/// (top cinema bar with speaker plea, bottom cinema bar with 3 interactive Light Side / Dark Side /
/// Undivided choices selectable via mouse click, `[1]`/`[2]`/`[3]`, or gamepad D-Pad + `[A]`).
fn draw_boss_surrender_cutscene_overlay(
    sc: &BossSurrenderCutsceneHud,
    clock_s: f32,
    font: Option<&FontAtlasData>,
    align_loaded: [bool; 3],
    over: &mut Vec<UiVertex>,
    align_icons: &mut [Vec<UiVertex>; 3],
    text: &mut Vec<UiVertex>,
) {
    // Classic KOTOR II black widescreen cinema letterbox bars
    push_rect(over, [0.0, 0.0, UI_W, 114.0], [0.01, 0.014, 0.02, 0.96]);
    push_rect(over, [0.0, 114.0, UI_W, 2.0], [0.22, 0.74, 0.76, 0.65]);

    push_rect(over, [0.0, 544.0, UI_W, UI_H - 544.0], [0.01, 0.014, 0.02, 0.96]);
    push_rect(over, [0.0, 542.0, UI_W, 2.0], [0.22, 0.74, 0.76, 0.65]);

    // Top bar: Speaker title + dramatic plea (or resolved outcome narration)
    let speaker_up = sc.speaker.to_ascii_uppercase();
    let sw = measure_text(font, &speaker_up, 11.5, 0.7);
    draw_text(
        text,
        over,
        font,
        &speaker_up,
        (UI_W - sw) * 0.5,
        14.0,
        11.5,
        [0.44, 0.92, 0.90, 0.96],
        0.7,
    );

    let active_line = sc.outcome_line.as_deref().unwrap_or(&sc.dialogue_line);
    // Word-wrap up to 2 crisp centered lines inside the top bar
    let max_chars = 96usize;
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in active_line.split_whitespace() {
        if !cur.is_empty() && cur.len() + 1 + word.len() > max_chars {
            lines.push(cur);
            cur = word.to_string();
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > 2 {
        let rest = lines.split_off(2).join(" ");
        lines[1].push(' ');
        lines[1].push_str(&rest);
    }
    let start_y = if lines.len() == 1 { 52.0 } else { 40.0 };
    for (li, ltxt) in lines.iter().enumerate() {
        let lw = measure_text(font, ltxt, 14.0, 0.35);
        draw_text(
            text,
            over,
            font,
            ltxt,
            (UI_W - lw) * 0.5,
            start_y + (li as f32) * 26.0,
            14.0,
            [0.95, 0.96, 0.90, 0.99],
            0.35,
        );
    }

    // Bottom bar: either 3 interactive alignment choices OR post-choice resolution prompt
    if sc.outcome_line.is_some() {
        let hint = if sc.use_pad {
            "SURRENDER RESOLVED  —  PRESS [A] TO CONTINUE"
        } else {
            "SURRENDER RESOLVED  —  PRESS [ENTER] / [SPACE] OR CLICK TO CONTINUE"
        };
        let hw = measure_text(font, hint, 13.5, 0.6);
        let pulse = 0.72 + 0.28 * (clock_s * 5.0).sin();
        draw_text(
            text,
            over,
            font,
            hint,
            (UI_W - hw) * 0.5,
            618.0,
            13.5,
            [0.44, 0.94, 0.92, pulse],
            0.6,
        );
        return;
    }

    let hint = if sc.use_pad {
        "CHOOSE ITS FATE  [D-PAD] SELECT   [A] CONFIRM"
    } else {
        "CHOOSE ITS FATE  [1 / 2 / 3] OR CLICK   [UP / DOWN + ENTER]"
    };
    let hw = measure_text(font, hint, 10.2, 0.45);
    draw_text(
        text,
        over,
        font,
        hint,
        (UI_W - hw) * 0.5,
        549.0,
        10.2,
        [0.56, 0.80, 0.84, 0.88],
        0.45,
    );

    for (idx, choice) in sc.choices.iter().enumerate() {
        let rect = surrender_choice_rect(idx);
        let selected = idx == sc.selected_idx;
        let bg = if selected {
            [
                choice.accent_rgba[0] * 0.22 + 0.04,
                choice.accent_rgba[1] * 0.22 + 0.04,
                choice.accent_rgba[2] * 0.22 + 0.06,
                0.94,
            ]
        } else {
            [0.03, 0.045, 0.06, 0.82]
        };
        let border = if selected {
            choice.accent_rgba
        } else {
            [choice.accent_rgba[0] * 0.55, choice.accent_rgba[1] * 0.55, choice.accent_rgba[2] * 0.55, 0.50]
        };
        push_rect(over, rect, bg);
        push_border(over, rect, if selected { 2.0 } else { 1.0 }, border);
        push_rect(over, [rect[0] + 4.0, rect[1] + 5.0, 4.0, rect[3] - 10.0], choice.accent_rgba);

        let num = format!("[{}]", idx + 1);
        draw_text(text, over, font, &num, rect[0] + 18.0, rect[1] + 11.5, 13.0, choice.accent_rgba, 0.4);
        let align_kind = AlignmentGainKind::infer_from_banner_text(choice.badge);
        let badge_x = if let Some(k) = align_kind {
            draw_alignment_icon_or_fallback(
                k,
                [rect[0] + 48.0, rect[1] + 6.0, 26.0, 26.0],
                if selected { 1.0 } else { 0.84 },
                align_loaded[k.index()],
                over,
                &mut align_icons[k.index()],
            );
            rect[0] + 82.0
        } else {
            rect[0] + 54.0
        };
        draw_text(text, over, font, choice.badge, badge_x, rect[1] + 11.5, 12.2, choice.accent_rgba, 0.55);
        let bw = measure_text(font, choice.badge, 12.2, 0.55);
        let label_x = badge_x + 14.0 + bw;
        draw_text(
            text,
            over,
            font,
            choice.label,
            label_x,
            rect[1] + 11.5,
            12.8,
            if selected { [0.98, 0.99, 1.0, 1.0] } else { [0.80, 0.86, 0.90, 0.94] },
            0.32,
        );
    }
}

/// Returns the HUD Force bar tint for the active player's Undivided tier (`0` = classic KOTOR II
/// Force cyan-blue, `1` = Awakened Undivided amethyst, `2+` = Deep Sovereign amethyst) so balanced
/// Undivided characters never flash Light Side blue on their Force bar.
pub fn force_bar_color_for_undivided(undivided_tier: u8) -> [f32; 4] {
    match undivided_tier {
        0 => [0.16, 0.76, 0.84, 1.0],
        1 => [0.64, 0.34, 0.96, 1.0],
        _ => [0.76, 0.42, 1.00, 1.0],
    }
}

/// Computes the virtual `1280x720` card rectangle `[x, y, w, h]` for stacked alignment gain toast
/// slot `slot_idx` (`0..3`), positioned strictly clear of the vanilla top-right menu strip,
/// bottom-right party portraits, top-center enemy bar, and bottom-left action bar.
pub fn alignment_toast_rect(slot_idx: usize, vanilla_hud_integrated: bool, slide_in_t: f32) -> [f32; 4] {
    let w = 336.0;
    let h = 58.0;
    let gap = 8.0;
    let base_y = if vanilla_hud_integrated { 110.0 } else { 86.0 };
    let rest_x = UI_W - w - 22.0;
    let slide_offset = (1.0 - slide_in_t.clamp(0.0, 1.0)) * 42.0;
    [rest_x + slide_offset, base_y + (slot_idx as f32) * (h + gap), w, h]
}

/// Draws a unique Blue (`pr_align_light.png`), Red (`pr_align_dark.png`), or Purple
/// (`pr_align_purple.png`) alignment gain icon into `rect`, with a soft color-matched HUD aura
/// and a crisp procedural vector silhouette fallback when the backing PNG is absent on disk.
fn draw_alignment_icon_or_fallback(
    kind: AlignmentGainKind,
    rect: [f32; 4],
    alpha: f32,
    texture_loaded: bool,
    over: &mut Vec<UiVertex>,
    align_quads: &mut Vec<UiVertex>,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.01 {
        return;
    }
    let cx = rect[0] + rect[2] * 0.5;
    let cy = rect[1] + rect[3] * 0.5;
    let r = rect[2].min(rect[3]) * 0.5;
    let glow = kind.glow_rgba();
    push_disc(over, (cx, cy), r * 1.18, [glow[0], glow[1], glow[2], glow[3] * a], 24);
    push_disc(over, (cx, cy), r * 0.72, [glow[0], glow[1], glow[2], (glow[3] * 0.65) * a], 18);

    if texture_loaded {
        push_textured_rect(align_quads, rect, [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, a]);
        return;
    }

    // Crisp zero-breakage procedural silhouette fallback (distinct shapes for Light / Dark / Purple!)
    let ac = kind.accent_rgba();
    let col = [ac[0], ac[1], ac[2], a];
    let hi = [0.95, 0.98, 1.0, a];
    match kind {
        AlignmentGainKind::Light => {
            // Ascending winged starburst fallback
            push_tri(over, (cx, cy - r * 0.88), (cx - r * 0.24, cy), (cx + r * 0.24, cy), hi);
            push_tri(over, (cx, cy + r * 0.80), (cx - r * 0.24, cy), (cx + r * 0.24, cy), col);
            push_tri(over, (cx - r * 0.86, cy - r * 0.28), (cx - r * 0.18, cy + r * 0.48), (cx - r * 0.34, cy + r * 0.04), col);
            push_tri(over, (cx + r * 0.86, cy - r * 0.28), (cx + r * 0.18, cy + r * 0.48), (cx + r * 0.34, cy + r * 0.04), col);
        }
        AlignmentGainKind::Dark => {
            // Jagged Sith horned fang-crown fallback
            push_tri(over, (cx - r * 0.72, cy - r * 0.68), (cx - r * 0.18, cy + r * 0.78), (cx - r * 0.56, cy + r * 0.66), col);
            push_tri(over, (cx + r * 0.72, cy - r * 0.68), (cx + r * 0.18, cy + r * 0.78), (cx + r * 0.56, cy + r * 0.66), col);
            push_tri(over, (cx, cy - r * 0.86), (cx - r * 0.34, cy + r * 0.12), (cx + r * 0.34, cy + r * 0.12), col);
            push_tri(over, (cx, cy + r * 0.72), (cx - r * 0.22, cy - r * 0.08), (cx + r * 0.22, cy - r * 0.08), hi);
        }
        AlignmentGainKind::Purple => {
            // Blade-pierced eclipse fulcrum fallback
            push_disc(over, (cx, cy), r * 0.62, [ac[0] * 0.42, ac[1] * 0.24, ac[2] * 0.58, 0.85 * a], 20);
            push_rect(over, [cx - r * 0.84, cy - r * 0.11, r * 1.68, r * 0.22], col);
            push_tri(over, (cx, cy - r * 0.90), (cx - r * 0.22, cy), (cx + r * 0.22, cy), hi);
            push_tri(over, (cx, cy + r * 0.90), (cx - r * 0.22, cy), (cx + r * 0.22, cy), col);
        }
    }
}

/// Renders active Blue / Red / Purple alignment gain HUD toast cards with crisp unique icons,
/// color-matched obsidian framing, corner brackets, and smooth slide + fade animation.
fn draw_alignment_gain_toasts(
    toasts: &[AlignmentGainToast],
    vanilla_hud_integrated: bool,
    font: Option<&FontAtlasData>,
    align_loaded: [bool; 3],
    over: &mut Vec<UiVertex>,
    align_icons: &mut [Vec<UiVertex>; 3],
    text: &mut Vec<UiVertex>,
) {
    for (slot, toast) in toasts.iter().enumerate() {
        let a = toast.alpha();
        if a <= 0.01 {
            continue;
        }
        let rect = alignment_toast_rect(slot, vanilla_hud_integrated, toast.slide_in_t());
        let bg = toast.kind.card_bg_rgba();
        let ac = toast.kind.accent_rgba();
        let bg_a = [bg[0], bg[1], bg[2], bg[3] * a];
        let border_a = [ac[0], ac[1], ac[2], 0.90 * a];
        let hi_text = [0.94, 0.99, 0.98, a];
        let sub_text = [ac[0], ac[1], ac[2], 0.96 * a];

        // Chamfered KOTOR II obsidian card + luminous accent border & vertical edge bar
        push_chamfered_rect(over, rect, 6.0, bg_a);
        push_chamfered_border(over, rect, 6.0, 1.4, border_a);
        push_corner_brackets(over, rect, 9.0, 1.8, [ac[0], ac[1], ac[2], a]);
        push_rect(over, [rect[0] + 3.0, rect[1] + 5.0, 4.0, rect[3] - 10.0], [ac[0], ac[1], ac[2], 0.95 * a]);

        // Crisp 42x42 unique Blue / Red / Purple icon with glow aura
        let icon_rect = [rect[0] + 13.0, rect[1] + 8.0, 42.0, 42.0];
        let idx = toast.kind.index();
        draw_alignment_icon_or_fallback(
            toast.kind,
            icon_rect,
            a,
            align_loaded[idx],
            over,
            &mut align_icons[idx],
        );

        // Title + alignment detail line
        draw_text(text, over, font, &toast.headline, rect[0] + 64.0, rect[1] + 12.0, 12.2, hi_text, 0.45);
        draw_text(text, over, font, &toast.detail, rect[0] + 64.0, rect[1] + 33.0, 10.2, sub_text, 0.35);
    }
}

/// Full-screen crimson KOTOR II Defeat Overlay when player HP reaches 0 (`[A / ENTER / R]` to respawn!).
fn draw_player_defeat_overlay(
    hud: &HudSnapshot,
    font: Option<&FontAtlasData>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    push_rect(over, [0.0, 0.0, UI_W, UI_H], [0.14, 0.015, 0.02, 0.72]);
    let card = [UI_W * 0.5 - 310.0, UI_H * 0.5 - 110.0, 620.0, 220.0];
    push_rect(over, card, [0.04, 0.02, 0.03, 0.94]);
    push_border(over, card, 2.0, [0.98, 0.24, 0.22, 0.95]);
    push_corner_brackets(over, card, 18.0, 2.5, [1.0, 0.42, 0.30, 1.0]);

    let title = "YOU HAVE FALLEN IN COMBAT";
    let tw = measure_text(font, title, 22.0, 1.2);
    draw_text(text, over, font, title, UI_W * 0.5 - tw * 0.5, card[1] + 34.0, 22.0, [1.0, 0.32, 0.28, 1.0], 1.2);

    let sub = format!("STRUCK DOWN BY {}", hud.killed_by.to_ascii_uppercase());
    let sw = measure_text(font, &sub, 13.0, 0.6);
    draw_text(text, over, font, &sub, UI_W * 0.5 - sw * 0.5, card[1] + 82.0, 13.0, [0.94, 0.78, 0.52, 1.0], 0.6);

    push_rect(over, [card[0] + 40.0, card[1] + 118.0, card[2] - 80.0, 1.0], [0.95, 0.32, 0.28, 0.40]);

    let prompt = "PRESS [A] / [ENTER] / [R] TO RISE & RESPAWN FULL HP/FP";
    let pw = measure_text(font, prompt, 12.0, 0.5);
    draw_text(text, over, font, prompt, UI_W * 0.5 - pw * 0.5, card[1] + 144.0, 12.0, [0.95, 0.97, 1.0, 1.0], 0.5);

    let tip = "TIP: PARRY YELLOW [LT]  |  EVADE RED [B]  |  ADJUST BUILD IN [TAB / MENU]";
    let tipw = measure_text(font, tip, 10.2, 0.35);
    draw_text(text, over, font, tip, UI_W * 0.5 - tipw * 0.5, card[1] + 178.0, 10.2, [0.64, 0.76, 0.84, 1.0], 0.35);
}

// ============================================================================
// 8. 2D Geometry & Text Primitives
// ============================================================================

fn upload_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::BindGroup {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("redeemed ui tex"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
        size,
    );
    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redeemed ui tex bg"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
    })
}

fn push_rect(out: &mut Vec<UiVertex>, r: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = UiVertex { pos: [x, y], uv: [0.0, 0.0], color };
    let v1 = UiVertex { pos: [x, y + h], uv: [0.0, 1.0], color };
    let v2 = UiVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color };
    let v3 = UiVertex { pos: [x + w, y], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_grad_rect(out: &mut Vec<UiVertex>, r: [f32; 4], top: [f32; 4], bot: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = UiVertex { pos: [x, y], uv: [0.0, 0.0], color: top };
    let v1 = UiVertex { pos: [x, y + h], uv: [0.0, 1.0], color: bot };
    let v2 = UiVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color: bot };
    let v3 = UiVertex { pos: [x + w, y], uv: [1.0, 0.0], color: top };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_horiz_grad_rect(out: &mut Vec<UiVertex>, r: [f32; 4], left: [f32; 4], right: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = UiVertex { pos: [x, y], uv: [0.0, 0.0], color: left };
    let v1 = UiVertex { pos: [x, y + h], uv: [0.0, 1.0], color: left };
    let v2 = UiVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color: right };
    let v3 = UiVertex { pos: [x + w, y], uv: [1.0, 0.0], color: right };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_textured_rect(out: &mut Vec<UiVertex>, r: [f32; 4], uv: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let [u0, v0t, u1, v1t] = uv;
    let a = UiVertex { pos: [x, y], uv: [u0, v0t], color };
    let b = UiVertex { pos: [x, y + h], uv: [u0, v1t], color };
    let c = UiVertex { pos: [x + w, y + h], uv: [u1, v1t], color };
    let d = UiVertex { pos: [x + w, y], uv: [u1, v0t], color };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_border(out: &mut Vec<UiVertex>, r: [f32; 4], t: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    push_rect(out, [x, y, w, t], color);
    push_rect(out, [x, y + h - t, w, t], color);
    push_rect(out, [x, y, t, h], color);
    push_rect(out, [x + w - t, y, t, h], color);
}

fn push_corner_brackets(out: &mut Vec<UiVertex>, r: [f32; 4], len: f32, t: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    push_rect(out, [x, y, len, t], color);
    push_rect(out, [x, y, t, len], color);
    push_rect(out, [x + w - len, y, len, t], color);
    push_rect(out, [x + w - t, y, t, len], color);
    push_rect(out, [x, y + h - t, len, t], color);
    push_rect(out, [x, y + h - len, t, len], color);
    push_rect(out, [x + w - len, y + h - t, len, t], color);
    push_rect(out, [x + w - t, y + h - len, t, len], color);
}

fn push_line(out: &mut Vec<UiVertex>, a: (f32, f32), b: (f32, f32), width: f32, color: [f32; 4]) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let nx = -dy / len * (width * 0.5);
    let ny = dx / len * (width * 0.5);
    let v0 = UiVertex { pos: [a.0 + nx, a.1 + ny], uv: [0.0, 0.0], color };
    let v1 = UiVertex { pos: [a.0 - nx, a.1 - ny], uv: [0.0, 1.0], color };
    let v2 = UiVertex { pos: [b.0 - nx, b.1 - ny], uv: [1.0, 1.0], color };
    let v3 = UiVertex { pos: [b.0 + nx, b.1 + ny], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_disc(out: &mut Vec<UiVertex>, c: (f32, f32), r: f32, color: [f32; 4], segs: usize) {
    let center = UiVertex { pos: [c.0, c.1], uv: [0.5, 0.5], color };
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let p0 = UiVertex { pos: [c.0 + a0.cos() * r, c.1 + a0.sin() * r], uv: [0.0, 0.0], color };
        let p1 = UiVertex { pos: [c.0 + a1.cos() * r, c.1 + a1.sin() * r], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[center, p0, p1]);
    }
}

fn push_ring(out: &mut Vec<UiVertex>, c: (f32, f32), r: f32, thick: f32, color: [f32; 4], segs: usize) {
    let r_in = (r - thick * 0.5).max(0.1);
    let r_out = r + thick * 0.5;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let i0 = UiVertex { pos: [c.0 + a0.cos() * r_in, c.1 + a0.sin() * r_in], uv: [0.0, 0.0], color };
        let o0 = UiVertex { pos: [c.0 + a0.cos() * r_out, c.1 + a0.sin() * r_out], uv: [0.0, 0.0], color };
        let o1 = UiVertex { pos: [c.0 + a1.cos() * r_out, c.1 + a1.sin() * r_out], uv: [0.0, 0.0], color };
        let i1 = UiVertex { pos: [c.0 + a1.cos() * r_in, c.1 + a1.sin() * r_in], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_arc_sector(
    out: &mut Vec<UiVertex>,
    c: (f32, f32),
    r_in: f32,
    r_out: f32,
    a_start: f32,
    a_end: f32,
    color: [f32; 4],
    segs: usize,
) {
    let segs = segs.max(2);
    for i in 0..segs {
        let t0 = i as f32 / segs as f32;
        let t1 = (i + 1) as f32 / segs as f32;
        let a0 = a_start + (a_end - a_start) * t0;
        let a1 = a_start + (a_end - a_start) * t1;
        let i0 = UiVertex { pos: [c.0 + a0.cos() * r_in, c.1 + a0.sin() * r_in], uv: [0.0, 0.0], color };
        let o0 = UiVertex { pos: [c.0 + a0.cos() * r_out, c.1 + a0.sin() * r_out], uv: [0.0, 0.0], color };
        let o1 = UiVertex { pos: [c.0 + a1.cos() * r_out, c.1 + a1.sin() * r_out], uv: [0.0, 0.0], color };
        let i1 = UiVertex { pos: [c.0 + a1.cos() * r_in, c.1 + a1.sin() * r_in], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
    }
}

fn push_tri(out: &mut Vec<UiVertex>, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: [f32; 4]) {
    let va = UiVertex { pos: [a.0, a.1], uv: [0.0, 0.0], color };
    let vb = UiVertex { pos: [b.0, b.1], uv: [0.0, 0.0], color };
    let vc = UiVertex { pos: [c.0, c.1], uv: [0.0, 0.0], color };
    out.extend_from_slice(&[va, vb, vc]);
}

#[allow(clippy::too_many_arguments)]
fn push_tri_grad(
    out: &mut Vec<UiVertex>,
    a: (f32, f32),
    ca: [f32; 4],
    b: (f32, f32),
    cb: [f32; 4],
    c: (f32, f32),
    cc: [f32; 4],
) {
    let va = UiVertex { pos: [a.0, a.1], uv: [0.0, 0.0], color: ca };
    let vb = UiVertex { pos: [b.0, b.1], uv: [0.0, 0.0], color: cb };
    let vc = UiVertex { pos: [c.0, c.1], uv: [0.0, 0.0], color: cc };
    out.extend_from_slice(&[va, vb, vc]);
}

fn push_quad(
    out: &mut Vec<UiVertex>,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    color: [f32; 4],
) {
    let v0 = UiVertex { pos: [p0.0, p0.1], uv: [0.0, 0.0], color };
    let v1 = UiVertex { pos: [p1.0, p1.1], uv: [0.0, 1.0], color };
    let v2 = UiVertex { pos: [p2.0, p2.1], uv: [1.0, 1.0], color };
    let v3 = UiVertex { pos: [p3.0, p3.1], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

/// Authentic KOTOR II 45-degree chamfered filled rectangle (`mipc28x6_p.gui` panel geometry).
fn push_chamfered_rect(out: &mut Vec<UiVertex>, r: [f32; 4], chamfer: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    let c = chamfer.min(w * 0.4).min(h * 0.4).max(0.0);
    if c <= 0.25 {
        push_rect(out, r, color);
        return;
    }
    let pts = [
        (x + c, y),
        (x + w - c, y),
        (x + w, y + c),
        (x + w, y + h - c),
        (x + w - c, y + h),
        (x + c, y + h),
        (x, y + h - c),
        (x, y + c),
    ];
    let center = (x + w * 0.5, y + h * 0.5);
    for i in 0..8 {
        push_tri(out, center, pts[i], pts[(i + 1) % 8], color);
    }
}

/// Authentic KOTOR II 45-degree chamfered border outline.
fn push_chamfered_border(out: &mut Vec<UiVertex>, r: [f32; 4], chamfer: f32, thick: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    let c = chamfer.min(w * 0.4).min(h * 0.4).max(0.0);
    if c <= 0.25 {
        push_border(out, r, thick, color);
        return;
    }
    let pts = [
        (x + c, y),
        (x + w - c, y),
        (x + w, y + c),
        (x + w, y + h - c),
        (x + w - c, y + h),
        (x + c, y + h),
        (x, y + h - c),
        (x, y + c),
    ];
    for i in 0..8 {
        push_line(out, pts[i], pts[(i + 1) % 8], thick, color);
    }
}

/// Draws a jagged, asymmetric diamond/teardrop flame shard with hot inner spine fading sharply to its tip.
#[allow(clippy::too_many_arguments)]
fn push_flame_shard(
    out: &mut Vec<UiVertex>,
    base: (f32, f32),
    tip: (f32, f32),
    half_w: f32,
    asym: f32,
    col_base: [f32; 4],
    col_mid: [f32; 4],
    col_tip: [f32; 4],
) {
    let dx = tip.0 - base.0;
    let dy = tip.1 - base.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return;
    }
    let tx = dx / len;
    let ty = dy / len;
    let nx = -ty;
    let ny = tx;
    let s_l = (0.26 + 0.14 * asym).clamp(0.12, 0.48);
    let s_r = (0.36 - 0.12 * asym).clamp(0.12, 0.50);
    let p_l = (
        base.0 + dx * s_l + nx * half_w * (1.0 + 0.22 * asym),
        base.1 + dy * s_l + ny * half_w * (1.0 + 0.22 * asym),
    );
    let p_r = (
        base.0 + dx * s_r - nx * half_w * (1.0 - 0.18 * asym),
        base.1 + dy * s_r - ny * half_w * (1.0 - 0.18 * asym),
    );
    let mid = (base.0 + dx * 0.30, base.1 + dy * 0.30);
    push_tri_grad(out, base, col_base, p_l, col_mid, mid, col_base);
    push_tri_grad(out, base, col_base, mid, col_base, p_r, col_mid);
    push_tri_grad(out, mid, col_base, p_l, col_mid, tip, col_tip);
    push_tri_grad(out, mid, col_base, tip, col_tip, p_r, col_mid);
}

/// Draws an irregular, billowing 7-sided ash/soot smoke puff with soft radial fade to zero alpha.
#[allow(clippy::too_many_arguments)]
fn push_smoke_puff(
    out: &mut Vec<UiVertex>,
    c: (f32, f32),
    r: f32,
    rot: f32,
    col_center: [f32; 4],
    col_edge: [f32; 4],
    seed: u32,
) {
    const N: usize = 7;
    let mut pts = [(0.0f32, 0.0f32); N];
    for i in 0..N {
        let a = rot + (i as f32 / N as f32) * std::f32::consts::TAU + (spark_hash(seed, i as u32, 17) - 0.5) * 0.36;
        let rad = r * (0.68 + 0.58 * spark_hash(seed, i as u32, 23));
        pts[i] = (c.0 + a.cos() * rad, c.1 + a.sin() * rad);
    }
    for i in 0..N {
        push_tri_grad(out, c, col_center, pts[i], col_edge, pts[(i + 1) % N], col_edge);
    }
}

/// Draws a tumbling jagged 5-sided incandescent slag/magma shard (no flat circular target orbs!).
#[allow(clippy::too_many_arguments)]
fn push_slag_chunk(
    out: &mut Vec<UiVertex>,
    c: (f32, f32),
    r: f32,
    rot: f32,
    col_core: [f32; 4],
    col_rim: [f32; 4],
    seed: u32,
) {
    const N: usize = 5;
    let mut pts = [(0.0f32, 0.0f32); N];
    for i in 0..N {
        let a = rot + (i as f32 / N as f32) * std::f32::consts::TAU + (spark_hash(seed, i as u32, 31) - 0.5) * 0.42;
        let rad = r * (0.62 + 0.65 * spark_hash(seed, i as u32, 37));
        pts[i] = (c.0 + a.cos() * rad, c.1 + a.sin() * rad);
    }
    for i in 0..N {
        push_tri_grad(out, c, col_core, pts[i], col_rim, pts[(i + 1) % N], col_rim);
    }
}

/// Truncates `text` cleanly so its rendered width never exceeds `max_w` pixels in virtual UI space.
fn truncate_text_to_width(
    font: Option<&FontAtlasData>,
    text: &str,
    height: f32,
    tracking: f32,
    max_w: f32,
) -> String {
    if max_w <= 4.0 || measure_text(font, text, height, tracking) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    let ell = "..";
    let ell_w = measure_text(font, ell, height, tracking);
    for ch in text.chars() {
        out.push(ch);
        if measure_text(font, &out, height, tracking) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

fn draw_procedural_controller_silhouette(out: &mut Vec<UiVertex>, x: f32, y: f32, w: f32, h: f32) {
    let shell = [0.11, 0.14, 0.19, 0.96];
    let trim = [0.45, 0.76, 0.88, 0.45];
    let dark = [0.06, 0.08, 0.11, 1.0];
    let p = |u: f32, v: f32| (x + u * w, y + v * h);

    push_rect(out, [x + 0.27 * w, y + 0.23 * h, 0.46 * w, 0.44 * h], shell);
    push_disc(out, p(0.31, 0.44), 0.11 * w, shell, 28);
    push_disc(out, p(0.69, 0.44), 0.11 * w, shell, 28);
    push_disc(out, p(0.28, 0.68), 0.085 * w, shell, 24);
    push_disc(out, p(0.72, 0.68), 0.085 * w, shell, 24);
    push_rect(out, [x + 0.29 * w, y + 0.20 * h, 0.12 * w, 0.04 * h], dark);
    push_rect(out, [x + 0.59 * w, y + 0.20 * h, 0.12 * w, 0.04 * h], dark);
    for (u, v, rad) in [(0.343, 0.398, 0.046), (0.584, 0.555, 0.046), (0.415, 0.555, 0.046)] {
        push_disc(out, p(u, v), rad * w, dark, 24);
        push_ring(out, p(u, v), rad * w, 1.8, trim, 24);
    }
    for (u, v) in [(0.654, 0.330), (0.616, 0.396), (0.693, 0.396), (0.654, 0.464)] {
        push_disc(out, p(u, v), 0.020 * w, dark, 16);
        push_ring(out, p(u, v), 0.020 * w, 1.4, trim, 16);
    }
    push_ring(out, p(0.50, 0.29), 0.024 * w, 1.8, [0.45, 0.80, 0.93, 0.75], 20);
}

#[inline]
fn ascii_hud_byte(c: char) -> u8 {
    if c.is_ascii() {
        c as u8
    } else {
        match c {
            'ä' | 'á' | 'à' | 'â' => b'a',
            'Ä' | 'Á' | 'À' | 'Â' => b'A',
            'é' | 'è' | 'ê' | 'ë' => b'e',
            'É' | 'È' | 'Ê' | 'Ë' => b'E',
            'ö' | 'ó' | 'ò' | 'ô' => b'o',
            'Ö' | 'Ó' | 'Ò' | 'Ô' => b'O',
            'ü' | 'ú' | 'ù' | 'û' => b'u',
            'Ü' | 'Ú' | 'Ù' | 'Û' => b'U',
            '×' => b'x',
            '—' | '–' => b'-',
            _ => b' ',
        }
    }
}

fn measure_text(font: Option<&FontAtlasData>, text: &str, height: f32, tracking: f32) -> f32 {
    if let Some(fd) = font {
        let scale = height / fd.font_height;
        let mut w = 0.0f32;
        for ch in text.chars().map(ascii_hud_byte) {
            let idx = ch as usize;
            if idx < fd.ul.len() && idx < fd.lr.len() {
                let gw = (fd.lr[idx][0] - fd.ul[idx][0]).abs() * fd.width as f32 * scale;
                w += gw.max(height * 0.28) + tracking;
            } else {
                w += height * 0.45 + tracking;
            }
        }
        return (w - tracking).max(0.0);
    }
    let adv = height * 0.62 + tracking;
    (text.chars().count() as f32 * adv - tracking).max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    text_quads: &mut Vec<UiVertex>,
    fallback_solid: &mut Vec<UiVertex>,
    font: Option<&FontAtlasData>,
    text: &str,
    x: f32,
    y: f32,
    height: f32,
    color: [f32; 4],
    tracking: f32,
) {
    if let Some(fd) = font {
        let scale = height / fd.font_height;
        let mut pen = x;
        for ch in text.chars().map(ascii_hud_byte) {
            let idx = ch as usize;
            if ch == b' ' {
                pen += height * 0.34 + tracking;
                continue;
            }
            if idx < fd.ul.len() && idx < fd.lr.len() {
                let ul = fd.ul[idx];
                let lr = fd.lr[idx];
                let gw = (lr[0] - ul[0]).abs() * fd.width as f32 * scale;
                let gh = (ul[1] - lr[1]).abs() * fd.height as f32 * scale;
                let draw_h = if gh > 1.0 { gh } else { height };
                push_textured_rect(text_quads, [pen, y, gw, draw_h], [ul[0], ul[1], lr[0], lr[1]], color);
                pen += gw.max(height * 0.26) + tracking;
            } else {
                pen += height * 0.42 + tracking;
            }
        }
        return;
    }
    let cell = (height / 7.0).max(1.0);
    let mut pen = x;
    for ch in text.chars().map(ascii_hud_byte) {
        let glyph = fallback_glyph_5x7(ch.to_ascii_uppercase());
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    push_rect(
                        fallback_solid,
                        [pen + col as f32 * cell, y + row as f32 * cell, cell, cell],
                        color,
                    );
                }
            }
        }
        pen += cell * 5.8 + tracking;
    }
}

fn fallback_glyph_5x7(c: u8) -> [u8; 7] {
    match c {
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        b'|' => [0b00100; 7],
        b'[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        b']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        b'.' => [0, 0, 0, 0, 0, 0b00100, 0b00100],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        b'>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        _ => [0; 7],
    }
}

#[allow(dead_code)]
fn _keep_controls_config_imported(_: &ControlsConfig) {}

#[cfg(test)]
mod alignment_hud_tests {
    use super::*;

    #[test]
    fn alignment_toast_rects_stay_inside_viewport_and_avoid_action_bar() {
        for vanilla in [false, true] {
            for slot in 0..3 {
                let r = alignment_toast_rect(slot, vanilla, 1.0);
                assert!(r[0] >= 0.0 && r[0] + r[2] <= UI_W, "toast x out of bounds: {r:?}");
                assert!(r[1] >= 80.0 && r[1] + r[3] <= UI_H - 120.0, "toast y overlaps top/bottom HUD: {r:?}");
                // Strictly clear of bottom-left action bar tray
                assert!(r[0] > ACTION_BAR_TRAY_RECT[0] + ACTION_BAR_TRAY_RECT[2]);
            }
        }
    }

    #[test]
    fn alignment_icon_routing_uses_dedicated_slot_when_loaded_and_falls_back_when_missing() {
        for kind in AlignmentGainKind::ALL {
            let mut over = Vec::new();
            let mut buckets: [Vec<UiVertex>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            // Loaded GPU texture -> emits 6-vertex textured quad into the exact Blue/Red/Purple bucket!
            draw_alignment_icon_or_fallback(kind, [100.0, 100.0, 42.0, 42.0], 1.0, true, &mut over, &mut buckets[kind.index()]);
            assert_eq!(buckets[kind.index()].len(), 6, "loaded {:?} icon must emit 1 textured quad", kind);
            for other in AlignmentGainKind::ALL.into_iter().filter(|&k| k != kind) {
                assert!(buckets[other.index()].is_empty());
            }

            // Missing PNG fallback -> zero textured quad, emits procedural silhouette vertices in `over`!
            let mut over_fb = Vec::new();
            let mut bucket_fb = Vec::new();
            draw_alignment_icon_or_fallback(kind, [100.0, 100.0, 42.0, 42.0], 1.0, false, &mut over_fb, &mut bucket_fb);
            assert!(bucket_fb.is_empty(), "missing texture must not emit textured quad");
            assert!(over_fb.len() > over.len(), "missing {:?} icon must draw procedural fallback silhouette", kind);
        }
    }

    #[test]
    fn draw_alignment_gain_toasts_populates_distinct_gpu_buckets_for_light_dark_purple() {
        let mut q = AlignmentToastQueue::default();
        q.push(AlignmentGainKind::Light, 5, Some("Telos"));
        q.push(AlignmentGainKind::Dark, 10, Some("Ruthless Sentence"));
        q.push(AlignmentGainKind::Purple, 2, Some("Korriban Tomb"));
        q.step(0.30);

        let mut over = Vec::new();
        let mut align_buckets: [Vec<UiVertex>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut text = Vec::new();
        draw_alignment_gain_toasts(q.active(), true, None, [true, true, true], &mut over, &mut align_buckets, &mut text);

        assert_eq!(align_buckets[AlignmentGainKind::Light.index()].len(), 6);
        assert_eq!(align_buckets[AlignmentGainKind::Dark.index()].len(), 6);
        assert_eq!(align_buckets[AlignmentGainKind::Purple.index()].len(), 6);
        assert!(!over.is_empty(), "toast frames & glow discs must render");
    }

    #[test]
    fn undivided_hud_parity_tints_force_bar_amethyst_and_never_flashes_light_blue() {
        let base = force_bar_color_for_undivided(0);
        let t1 = force_bar_color_for_undivided(1);
        let t2 = force_bar_color_for_undivided(2);
        // Pure neutral/Light/Dark keeps classic cyan-blue Force bar (G > R)
        assert!(base[1] > base[0]);
        // Undivided Tier 1 & Tier 2 shift decisively to royal amethyst (R > G and B > G)
        assert!(t1[0] > t1[1] && t1[2] > t1[1], "Tier 1 Force bar must be royal amethyst: {t1:?}");
        assert!(t2[0] > t2[1] && t2[2] > t2[1], "Tier 2 Force bar must be sovereign amethyst: {t2:?}");

        // Purple toast renders strictly in bucket 2 (`pr_align_purple.png`), never bucket 0 (Light blue)
        let mut q = AlignmentToastQueue::default();
        q.push(AlignmentGainKind::Purple, 2, Some("Sovereign Judgment"));
        q.step(0.25);
        let mut over = Vec::new();
        let mut buckets: [Vec<UiVertex>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut text = Vec::new();
        draw_alignment_gain_toasts(q.active(), true, None, [true, true, true], &mut over, &mut buckets, &mut text);
        assert!(buckets[AlignmentGainKind::Light.index()].is_empty());
        assert!(buckets[AlignmentGainKind::Dark.index()].is_empty());
        assert_eq!(buckets[AlignmentGainKind::Purple.index()].len(), 6);
    }

    #[test]
    fn top_right_alignment_banner_is_suppressed_keeping_only_top_left_and_popup() {
        assert!(
            !TOP_RIGHT_ALIGNMENT_TOASTS_ENABLED,
            "Entry #88 #11: redundant top-right alignment banner icon must stay disabled (3 -> 2)"
        );
    }

    #[test]
    fn entry130_layered_3page_style_wheel_cycles_pages_aims_and_draws_finitely() {
        let mut wheel = RadialWheelState::default();
        let make_slice = |b: &str, s: &str, active: bool, unlocked: bool| StyleWheelSlice {
            badge: b.to_string(),
            short_name: s.to_string(),
            full_title: format!("{b} // {s}"),
            tagline: "TEST TAGLINE".to_string(),
            unlocked,
            active,
        };
        let pages = [
            vec![
                make_slice("STD", "NONE", true, true),
                make_slice("PWR", "POWER", false, true),
                make_slice("FLR", "FLURRY", false, true),
                make_slice("CRT", "CRIT", false, false),
            ],
            vec![
                make_slice("I", "ECHANI", true, true),
                make_slice("II", "WING CHUN", false, false),
                make_slice("III", "CAPOEIRA", false, false),
                make_slice("IV", "TERAS KASI", false, false),
            ],
            vec![
                make_slice("OFF", "NONE", true, true),
                make_slice("CHN", "CHANNEL", false, true),
                make_slice("AFF", "AFFINITY", false, false),
            ],
        ];
        wheel.open_layered(StyleWheelPage::FeatForms, pages, "ECHANI + STD".to_string());
        assert!(wheel.open && wheel.is_layered());
        assert_eq!(wheel.page, StyleWheelPage::FeatForms);
        assert_eq!(wheel.active_slice_count(), 4);

        // Aim right (+X, 0) on a 4-slice page -> slice 1 ("POWER").
        wheel.update_aim(1.0, 0.0, 0.30);
        assert_eq!(wheel.hovered, 1);
        assert_eq!(wheel.hovered_slice().unwrap().short_name, "POWER");

        // D-Pad right cycles FeatForms -> WeaponForms -> ForceForms -> FeatForms.
        wheel.step_page(1);
        assert_eq!(wheel.page, StyleWheelPage::WeaponForms);
        assert_eq!(wheel.hovered_slice().unwrap().short_name, "ECHANI");
        wheel.step_page(1);
        assert_eq!(wheel.page, StyleWheelPage::ForceForms);
        assert_eq!(wheel.active_slice_count(), 3);
        wheel.step_page(-1);
        assert_eq!(wheel.page, StyleWheelPage::WeaponForms);

        // Render layered 3-page wheel and verify finite vertices!
        let mut over = Vec::new();
        let mut text = Vec::new();
        build_radial_wheel(&wheel, &[true; 7], WeaponKind::Unarmed, None, &mut over, &mut text);
        assert!(over.len() > 60);
        assert!(over.iter().chain(&text).all(|v| {
            v.pos.iter().all(|f| f.is_finite()) && v.color.iter().all(|f| f.is_finite())
        }));

        // Entry #136: confirm controller callouts use LT+B (zero stale LT+X grenade prompts).
        assert!(CALLOUTS.iter().any(|c| c.sub_label.contains("LT+B: GRENADE")));
        assert!(!CALLOUTS.iter().any(|c| c.sub_label.contains("LT+X")));
    }

    #[test]
    fn entry135_blocker6_no_double_draw_or_ghost_popin_when_damage_number_pool_enabled_or_disabled() {
        assert!(
            !should_draw_legacy_floating_popups(true, true),
            "Enabled damage_number_pool must unconditionally suppress legacy popups even when drained empty!"
        );
        assert!(
            !should_draw_legacy_floating_popups(false, false),
            "Disabled floating_damage_numbers_enabled must suppress legacy popups!"
        );
        assert!(
            !should_draw_legacy_floating_popups(false, true),
            "Disabled floating_damage_numbers_enabled must suppress legacy popups even if pool enabled!"
        );
        assert!(
            should_draw_legacy_floating_popups(true, false),
            "Legacy popups stay available only when floating numbers are enabled and damage_number_pool is off"
        );
    }
}
