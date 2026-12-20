//! Diegetic Combat HUD, Bullet-Time Radial Style Wheel & 4-Tab GTA VI–Style Overlay
//! for Redeemed KOTOR Combat Engine V2.
//!
//! Pure `wgpu` 2D vector + textured renderer (zero new dependencies) using KOTOR II's authentic
//! `fnt_d16x16b` proportional font atlas and dark obsidian + muted ice-cyan visual design.

use std::fs;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};
use tsl_anim::LightsaberForm;
use tsl_formats::txi::Txi;
use tsl_formats::ResType;
use tsl_render::camera::Camera;
use tsl_render::gamepad::{PadFrame, button as pad_btn};
use tsl_render::resources::Resources;

use crate::redeemed_playtest::{
    AudioSettings, CharacterCombatStats, ControlsConfig, ControlsMenuState, ForceForm, ForcePower,
    KeyAction, MenuTab, PadAction, PadBind, RebindTarget, keycode_name, lightsaber_form_modifiers,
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

// 5-Tab Header & Footer interactive button rectangles in `1280x720` virtual coordinates.
pub const TAB_CTRL_RECT: [f32; 4] = [436.0, 46.0, 148.0, 40.0];
pub const TAB_KBM_RECT: [f32; 4] = [590.0, 46.0, 152.0, 40.0];
pub const TAB_MOVE_RECT: [f32; 4] = [748.0, 46.0, 148.0, 40.0];
pub const TAB_STATS_RECT: [f32; 4] = [902.0, 46.0, 178.0, 40.0];
pub const TAB_AUDIO_RECT: [f32; 4] = [1086.0, 46.0, 134.0, 40.0];
pub const BTN_RESET_RECT: [f32; 4] = [854.0, 644.0, 188.0, 34.0];
pub const BTN_RESUME_RECT: [f32; 4] = [1054.0, 644.0, 166.0, 34.0];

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
    [64.0, 142.0 + index as f32 * 45.0, 564.0, 40.0]
}

/// Clickable `FORCE JUMP VAULT [ENABLED / DISABLED]` toggle bar on Tab 4 (`CHARACTER & FORCE`)
/// positioned directly beneath the 6 attribute rows (`y = 414..446`).
pub const FORCE_JUMP_TOGGLE_RECT: [f32; 4] = [64.0, 414.0, 564.0, 32.0];

pub fn stat_minus_rect(index: usize) -> [f32; 4] {
    let r = stat_row_rect(index);
    [r[0] + r[2] - 102.0, r[1] + 6.0, 40.0, 28.0]
}

pub fn stat_plus_rect(index: usize) -> [f32; 4] {
    let r = stat_row_rect(index);
    [r[0] + r[2] - 54.0, r[1] + 6.0, 40.0, 28.0]
}

/// Force Form selector button rects on Tab 4 right column (`0..5`: None, Channel, Affinity, Potency, Mastery).
pub fn force_form_btn_rect(index: usize) -> [f32; 4] {
    let w = 104.0;
    let gap = 7.0;
    [664.0 + index as f32 * (w + gap), 152.0, w, 34.0]
}

/// Force Power `[UPGRADE]` button rects on Tab 4 right column (`0..5`: Push, Lightning, Speed, Valor, Heal).
/// Row card spans `x = 664..1200`, so `x = 1088, w = 102` (`right = 1190`) sits cleanly `10 px` inside the border.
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

/// Interactive state for the Bullet-Time Radial Style Wheel (`Hold LB` or `Hold V`).
#[derive(Clone, Debug)]
pub struct RadialWheelState {
    pub open: bool,
    pub hovered: usize,
    pub active: usize,
    pub aim_dir: Option<(f32, f32)>,
    pub stick_aimed: bool,
}

impl Default for RadialWheelState {
    fn default() -> Self {
        Self { open: false, hovered: 2, active: 2, aim_dir: None, stick_aimed: false }
    }
}

impl RadialWheelState {
    pub fn open_for(&mut self, current: WheelStyle) {
        let idx = current.index();
        self.open = true;
        self.active = idx;
        self.hovered = idx;
        self.aim_dir = None;
        self.stick_aimed = false;
    }

    pub fn close(&mut self) -> WheelStyle {
        self.open = false;
        WheelStyle::ALL[self.hovered.min(WheelStyle::ALL.len() - 1)]
    }

    /// Updates hovered slice from a 2D aim vector `(x right, y down in screen coords)`.
    pub fn update_aim(&mut self, dx: f32, dy: f32, deadzone: f32) {
        let mag = (dx * dx + dy * dy).sqrt();
        if mag < deadzone {
            self.aim_dir = None;
            return;
        }
        let nx = dx / mag;
        let ny = dy / mag;
        self.aim_dir = Some((nx, ny));
        self.stick_aimed = true;
        // Slice 0 centered at top (0, -1), clockwise in 45-degree increments.
        let angle = ny.atan2(nx) + std::f32::consts::FRAC_PI_2;
        let norm = angle.rem_euclid(std::f32::consts::TAU);
        let slice = ((norm + std::f32::consts::FRAC_PI_8) / std::f32::consts::FRAC_PI_4).floor() as usize % 8;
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
    pub mode_label: &'static str,
    pub hp: i32,
    pub max_hp: i32,
    pub guard: f32,
    pub max_guard: f32,
    pub is_blocking: bool,
    pub is_guard_broken: bool,
    pub is_unblockable_telegraph: bool,
    pub status_tag: Option<&'static str>,
    pub locked: bool,
    pub world_anchor: Vec3,
}

/// Category of 3D world-space contact VFX burst rendered at exact blade/limb intersection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactVfxKind {
    SaberHit,
    SaberCrit,
    UnarmedHit,
    GuardBreak,
    BladeClash,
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

/// Per-frame snapshot fed from `RedeemedPlaytest` into `RedeemedUiRenderer`.
#[derive(Clone, Debug)]
pub struct HudSnapshot {
    pub visible: bool,
    pub stats: CharacterCombatStats,
    pub active_form: LightsaberForm,
    pub force_cooldowns: [f32; 5],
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
    pub guaranteed_counter_crit: bool,
    pub flank_advantage_s: f32,
    pub hud_clock_s: f32,
    pub rb_force_held: bool,
    pub sparring_mode_label: &'static str,
    pub enemy: Option<EnemyHudInfo>,
    pub popups: Vec<DamagePopupHud>,
    pub impact_bursts: Vec<ImpactSparkBurstVfx>,
    pub force_waves: Vec<ForceWaveRingVfx>,
    pub banner: Option<(String, f32)>,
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
        action: Some(PadAction::FreeCamera),
        fixed_label: "FREE CAMERA",
        sub_label: "",
        anchor_uv: (0.453, 0.396),
        card_rect: [332.0, 114.0, 236.0, 44.0],
        elbows: &[(604.0, 136.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::Back),
    },
    CalloutSpec {
        badge: "MENU",
        action: Some(PadAction::ControlsMenu),
        fixed_label: "4-TAB OVERLAY MENU",
        sub_label: "",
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
        fixed_label: "HOLD LB: STYLE WHEEL",
        sub_label: "HOLD: BULLET-TIME WHEEL | TAP: PREV",
        anchor_uv: (0.365, 0.220),
        card_rect: [60.0, 166.0, 296.0, 56.0],
        elbows: &[(493.0, 194.0)],
        attach: CardSide::Left,
        live_probe: LiveProbe::Bind(PadBind::LB),
    },
    CalloutSpec {
        badge: "LT",
        action: Some(PadAction::GuardFocus),
        fixed_label: "GUARD / PERFECT PARRY",
        sub_label: "TAP: PARRY | HOLD: GUARD | RB+LT: HEAL",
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
        fixed_label: "HOLD RB: FORCE CAST",
        sub_label: "+X PUSH | +Y LIGHTNING | +A SPD | +B VAL",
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

/// Shared pure-`wgpu` renderer for the Combat HUD, Radial Style Wheel, and 4-Tab Overlay.
pub struct RedeemedUiRenderer {
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::BindGroup,
    screen: wgpu::Buffer,
    white: wgpu::BindGroup,
    controller_tex: Option<wgpu::BindGroup>,
    font_tex: Option<(wgpu::BindGroup, FontAtlasData)>,
}

impl RedeemedUiRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        controller_png: Option<&Path>,
        font_data: Option<&FontAtlasData>,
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
        Self { pipeline, globals, screen, white, controller_tex, font_tex }
    }

    /// Draws the active UI layer(s) over the rendered 3D frame:
    /// - When `menu.open` is true -> draws the 4-Tab GTA VI–Style Overlay.
    /// - Otherwise -> draws the Live Combat HUD (when `hud.visible`), and if `wheel.open`,
    /// composites the Bullet-Time 8-Slice Radial Style Wheel centered on screen!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_playtest(
        &self,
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
            self.draw_menu(menu, &hud.stats, hud.active_form, device, queue, target, size, false, gamma);
            return;
        }
        if !hud.visible && !wheel.open {
            return;
        }
        let mut solid_under: Vec<UiVertex> = Vec::with_capacity(2048);
        let mut solid_over: Vec<UiVertex> = Vec::with_capacity(4096);
        let mut text_quads: Vec<UiVertex> = Vec::with_capacity(6144);
        let font = self.font_tex.as_ref().map(|(_, fd)| fd);
        let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;

        if hud.visible {
            build_combat_hud(hud, !wheel.open, camera, aspect, font, &mut solid_under, &mut solid_over, &mut text_quads);
        }
        if wheel.open {
            build_radial_wheel(wheel, font, &mut solid_over, &mut text_quads);
        }
        self.submit_pass(
            device,
            queue,
            target,
            false,
            gamma,
            &solid_under,
            &[],
            &solid_over,
            &text_quads,
        );
    }

    /// Draws the 4-Tab GTA VI–Style Overlay (used both live over gameplay and standalone via `--gui redeemed_controls`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_menu(
        &self,
        state: &ControlsMenuState,
        stats: &CharacterCombatStats,
        active_form: LightsaberForm,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        _size: (u32, u32),
        standalone: bool,
        gamma: f32,
    ) {
        let mut solid_under: Vec<UiVertex> = Vec::with_capacity(4096);
        let mut ctrl_quads: Vec<UiVertex> = Vec::with_capacity(6);
        let mut solid_over: Vec<UiVertex> = Vec::with_capacity(4096);
        let mut text_quads: Vec<UiVertex> = Vec::with_capacity(12288);
        let font = self.font_tex.as_ref().map(|(_, fd)| fd);

        let bg_top = if standalone { [0.028, 0.038, 0.055, 1.0] } else { [0.020, 0.030, 0.044, 0.88] };
        let bg_bot = if standalone { [0.048, 0.068, 0.095, 1.0] } else { [0.030, 0.044, 0.066, 0.92] };
        let panel_fill = [0.044, 0.062, 0.090, 0.95];
        let border_dim = [0.42, 0.66, 0.78, 0.28];
        let cyan = [0.45, 0.80, 0.93, 1.0];
        let cyan_bright = [0.55, 0.93, 1.0, 1.0];
        let cyan_soft = [0.45, 0.80, 0.93, 0.16];
        let amber = [0.94, 0.74, 0.36, 1.0];
        let amber_soft = [0.94, 0.74, 0.36, 0.16];
        let text_hi = [0.93, 0.96, 0.99, 1.0];
        let text_mid = [0.64, 0.76, 0.84, 1.0];
        let text_dim = [0.44, 0.54, 0.62, 1.0];

        // 1. Backdrop + obsidian modal container.
        push_grad_rect(&mut solid_under, [0.0, 0.0, UI_W, UI_H], bg_top, bg_bot);
        let modal = [36.0, 28.0, UI_W - 72.0, UI_H - 56.0];
        push_rect(&mut solid_under, modal, panel_fill);
        push_border(&mut solid_under, modal, 1.0, border_dim);
        push_corner_brackets(&mut solid_under, modal, 16.0, 2.0, cyan);
        push_rect(&mut solid_under, [56.0, 100.0, UI_W - 112.0, 1.0], border_dim);
        push_rect(&mut solid_under, [56.0, 628.0, UI_W - 112.0, 1.0], border_dim);

        if state.tab == MenuTab::Controller {
            push_disc(&mut solid_under, (640.0, 366.0), 275.0, [0.16, 0.30, 0.40, 0.14], 40);
            push_disc(&mut solid_under, (640.0, 366.0), 180.0, [0.22, 0.42, 0.54, 0.10], 36);
        }

        // Header Title & Controller Pill.
        draw_text(&mut text_quads, &mut solid_over, font, "PROJECT REDEMPTION", 62.0, 40.0, 19.5, text_hi, 1.1);
        let dev_line = format!("{}  //  {}", state.controller_name.to_ascii_uppercase(), if state.controller_connected { "CONNECTED" } else { "XINPUT READY" });
        draw_text(&mut text_quads, &mut solid_over, font, &dev_line, 62.0, 69.0, 12.0, if state.controller_connected { cyan_bright } else { text_mid }, 0.6);

        // 5 Top Tabs: [LB] 1. CONTROLLER | 2. KEYBOARD | 3. MOVELIST | 4. CHAR & FORCE | 5. AUDIO [RB]
        for (tab, rect, title) in [
            (MenuTab::Controller, TAB_CTRL_RECT, "1. CONTROLLER"),
            (MenuTab::Keyboard, TAB_KBM_RECT, "2. KEYBOARD"),
            (MenuTab::Movelist, TAB_MOVE_RECT, "3. MOVELIST"),
            (MenuTab::Stats, TAB_STATS_RECT, "4. CHAR & FORCE"),
            (MenuTab::Audio, TAB_AUDIO_RECT, "5. AUDIO"),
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
            let tw = measure_text(font, title, 11.5, 0.45);
            draw_text(
                &mut text_quads,
                &mut solid_over,
                font,
                title,
                rect[0] + (rect[2] - tw) * 0.5,
                rect[1] + 14.0,
                11.5,
                if active { text_hi } else { text_mid },
                0.45,
            );
        }
        draw_text(&mut text_quads, &mut solid_over, font, "[LB]", 398.0, 59.0, 11.5, cyan, 0.4);
        draw_text(&mut text_quads, &mut solid_over, font, "[RB]", 1226.0, 59.0, 11.5, cyan, 0.4);

        // Main Tab Content
        match state.tab {
            MenuTab::Controller => {
                if self.controller_tex.is_some() {
                    push_textured_rect(&mut ctrl_quads, [DIAG_X, DIAG_Y, DIAG_W, DIAG_H], [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
                } else {
                    draw_procedural_controller_silhouette(&mut solid_under, DIAG_X, DIAG_Y, DIAG_W, DIAG_H);
                }
                build_controller_callouts(state, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Keyboard => {
                build_keyboard_tab(state, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Movelist => {
                build_movelist_tab(font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Stats => {
                build_stats_tab(state, stats, active_form, font, &mut solid_over, &mut text_quads);
            }
            MenuTab::Audio => {
                build_audio_tab(state, &state.controls.audio, font, &mut solid_over, &mut text_quads);
            }
        }

        // Footer Bar
        let default_footer = match state.tab {
            MenuTab::Stats => "[UP/DN] SELECT STAT   [LEFT/RIGHT OR +/-] ADJUST   [LB/RB] SWITCH TAB   [R] RESET   [ESC/TAB] RESUME",
            MenuTab::Audio => "[UP/DN] SELECT CHANNEL   [LEFT/RIGHT OR CLICK BAR] VOLUME   [LB/RB] SWITCH TAB   [R] RESET AUDIO   [ESC/TAB] RESUME",
            MenuTab::Movelist => "[LB/RB OR 1-5] SWITCH TAB   [HOLD LB] STYLE WHEEL   [HOLD RB] FORCE CAST   [ESC/TAB] RESUME",
            _ => "[A / CLICK] REBIND   [LB / RB] SWITCH TAB   [Y / R] RESET DEFAULTS   [START / TAB / ESC] RESUME",
        };
        let footer_msg = state.status_flash.as_deref().unwrap_or(default_footer);
        let footer_color = if state.awaiting.is_some() { amber } else { text_mid };
        draw_text(&mut text_quads, &mut solid_over, font, footer_msg, 62.0, 654.0, 11.5, footer_color, 0.4);

        let reset_label = match state.tab {
            MenuTab::Stats => "RESET STATS",
            MenuTab::Audio => "RESET AUDIO",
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
        self.submit_pass(
            device,
            queue,
            target,
            standalone,
            gamma,
            &solid_under,
            &ctrl_quads,
            &solid_over,
            &text_quads,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_pass(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        clear: bool,
        gamma: f32,
        solid_under: &[UiVertex],
        ctrl_quads: &[UiVertex],
        solid_over: &[UiVertex],
        text_quads: &[UiVertex],
    ) {
        let mut all_verts: Vec<UiVertex> = Vec::with_capacity(
            solid_under.len() + ctrl_quads.len() + solid_over.len() + text_quads.len(),
        );
        let r0 = 0..solid_under.len() as u32;
        all_verts.extend_from_slice(solid_under);
        let r1 = all_verts.len() as u32..(all_verts.len() + ctrl_quads.len()) as u32;
        all_verts.extend_from_slice(ctrl_quads);
        let r2 = all_verts.len() as u32..(all_verts.len() + solid_over.len()) as u32;
        all_verts.extend_from_slice(solid_over);
        let r3 = all_verts.len() as u32..(all_verts.len() + text_quads.len()) as u32;
        all_verts.extend_from_slice(text_quads);

        if all_verts.is_empty() {
            return;
        }
        queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[UI_W, UI_H, gamma, 0.0f32]));
        let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("redeemed ui verts"),
            size: (all_verts.len() * size_of::<UiVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&vbuf, 0, bytemuck::cast_slice(&all_verts));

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
            pass.set_vertex_buffer(0, vbuf.slice(..));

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
            if !r2.is_empty() {
                pass.set_bind_group(1, &self.white, &[]);
                pass.draw(r2, 0..1);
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
    under: &mut Vec<UiVertex>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let obsidian = [0.035, 0.052, 0.076, 0.80];
    let obsidian_hi = [0.048, 0.074, 0.110, 0.88];
    let border_dim = [0.42, 0.68, 0.80, 0.34];
    let cyan = [0.44, 0.82, 0.95, 1.0];
    let cyan_bright = [0.58, 0.95, 1.0, 1.0];
    let crimson = [0.88, 0.24, 0.26, 1.0];
    let crimson_dim = [0.42, 0.10, 0.12, 0.85];
    let emerald = [0.22, 0.82, 0.62, 1.0];
    let force_blue = [0.24, 0.68, 0.98, 1.0];
    let amber = [0.96, 0.76, 0.34, 1.0];
    let violet = [0.68, 0.48, 1.0, 1.0];
    let text_hi = [0.94, 0.97, 1.0, 1.0];
    let text_mid = [0.68, 0.80, 0.88, 1.0];
    let text_dim = [0.48, 0.60, 0.68, 1.0];

    // --- 0. 3D WORLD-SPACE PERSPECTIVE VFX (Translucent Force Wave Shockwaves + Blade/Limb Contact Sparks!) ---
    draw_world_force_waves(&hud.force_waves, camera, aspect, under);
    draw_world_impact_bursts(&hud.impact_bursts, camera, aspect, under);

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
        } else if enemy.is_guard_broken {
            amber
        } else if enemy.locked {
            cyan
        } else {
            border_dim
        };
        push_rect(under, rect, obsidian);
        push_border(under, rect, if enemy.is_unblockable_telegraph { 1.8 } else { 1.2 }, box_border);
        push_corner_brackets(
            under,
            rect,
            10.0,
            2.0,
            if enemy.is_unblockable_telegraph {
                [1.0, 0.20, 0.22, 1.0]
            } else if enemy.is_guard_broken {
                amber
            } else if enemy.locked {
                cyan_bright
            } else {
                crimson
            },
        );

        let title = format!("{}  //  {}", enemy.name, enemy.mode_label);
        draw_text(text, over, font, &title, box_x + 12.0, box_y + 7.0, 12.0, text_hi, 0.5);

        if let Some(tag) = enemy.status_tag {
            // Keep the top-right status pill concise during unblockable telegraphs so the
            // dedicated flashing red alert bar right below is the SINGLE `UNBLOCKABLE! EVADE [B]` warning.
            let pill_tag = if enemy.is_unblockable_telegraph {
                if tag.contains("SHOCK") { "FORCE SHOCK" } else { "HEAVY STRIKE" }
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

        // Prominent flashing red Unblockable Telegraph Alert right below the enemy bar!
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
        }

        // World-space target lock-on diamond reticle
        if enemy.locked
            && let Some((sx, sy)) = project_world_to_virtual(enemy.world_anchor, camera, aspect)
        {
            let r = 14.0;
            let pts = [(sx, sy - r), (sx + r, sy), (sx, sy + r), (sx - r, sy), (sx, sy - r)];
            for seg in pts.windows(2) {
                push_line(over, seg[0], seg[1], 1.8, if enemy.is_unblockable_telegraph { crimson } else { cyan_bright });
            }
            push_disc(over, (sx, sy), 3.0, if enemy.is_unblockable_telegraph { crimson } else { cyan_bright }, 12);
        }
    }

    // Transient form-switch / Force power announcement banner (hidden while Radial Style Wheel
    // OR the flashing red Unblockable Telegraph alert is visible so banners NEVER double-stack!)
    if show_banner
        && !unblockable_banner_shown
        && let Some((msg, alpha)) = &hud.banner
        && *alpha > 0.02
    {
        let a = alpha.clamp(0.0, 1.0);
        let tw = measure_text(font, msg, 13.5, 0.7);
        let bw = (tw + 38.0).max(240.0);
        let bx = (UI_W - bw) * 0.5;
        let by = 90.0;
        push_rect(over, [bx, by, bw, 28.0], [0.04, 0.07, 0.11, 0.84 * a]);
        push_border(over, [bx, by, bw, 28.0], 1.2, [cyan_bright[0], cyan_bright[1], cyan_bright[2], 0.85 * a]);
        draw_text(text, over, font, msg, bx + (bw - tw) * 0.5, by + 7.5, 13.5, [text_hi[0], text_hi[1], text_hi[2], a], 0.7);
    }

    // --- B. WORLD-SPACE FLOATING DAMAGE NUMBERS (High-Luminance + 2px 8-Way Black Outline + Safe-Zone Stagger) ---
    // Keep at most the 7 newest live popups so multi-enemy 4v1 gauntlets never clutter the sky.
    let popup_start = hud.popups.len().saturating_sub(7);
    let mut projected_popups: Vec<(usize, f32, f32, f32, f32)> = Vec::with_capacity(hud.popups.len() - popup_start);
    for (idx, p) in hud.popups.iter().enumerate().skip(popup_start) {
        let t = (p.age_s / p.lifetime_s.max(0.1)).clamp(0.0, 1.0);
        let lift = Vec3::Z * (0.62 + t * 0.48);
        if let Some((sx, sy)) = project_world_to_virtual(p.world_pos + lift, camera, aspect) {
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

    // --- C. BOTTOM-LEFT: Vitals, Active Force Form Badge, Stats & Tiered Force Quickbar + Cooldowns ---
    let bl_x = 24.0;
    let bl_w = 376.0;
    let bl_h = 156.0;
    let bl_y = UI_H - bl_h - 28.0;
    let bl_rect = [bl_x, bl_y, bl_w, bl_h];
    push_rect(under, bl_rect, obsidian);
    push_border(under, bl_rect, 1.1, if hud.rb_force_held { cyan_bright } else { border_dim });
    push_corner_brackets(under, bl_rect, 11.0, 2.0, if hud.rb_force_held { cyan_bright } else { cyan });

    // HP Bar (14 px)
    let hp_frac = (hud.stats.hp / hud.stats.max_hp.max(1.0)).clamp(0.0, 1.0);
    let hp_col = if hp_frac < 0.30 { crimson } else { emerald };
    let hp_bar = [bl_x + 12.0, bl_y + 8.0, bl_w - 24.0, 14.0];
    push_rect(under, hp_bar, [0.07, 0.14, 0.14, 0.90]);
    push_rect(over, [hp_bar[0], hp_bar[1], hp_bar[2] * hp_frac, hp_bar[3]], hp_col);
    push_border(over, hp_bar, 1.0, [hp_col[0], hp_col[1], hp_col[2], 0.65]);
    draw_text(text, over, font, "VITALITY", hp_bar[0] + 6.0, hp_bar[1] + 2.0, 10.0, text_hi, 0.4);
    let hp_num = format!("{:.0} / {:.0}", hud.stats.hp.ceil(), hud.stats.max_hp);
    let hnw = measure_text(font, &hp_num, 10.0, 0.4);
    draw_text(text, over, font, &hp_num, hp_bar[0] + hp_bar[2] - hnw - 6.0, hp_bar[1] + 2.0, 10.0, text_hi, 0.4);

    // FP Bar (14 px)
    let fp_frac = (hud.stats.fp / hud.stats.max_fp.max(1.0)).clamp(0.0, 1.0);
    let fp_bar = [bl_x + 12.0, bl_y + 25.0, bl_w - 24.0, 14.0];
    push_rect(under, fp_bar, [0.06, 0.12, 0.20, 0.90]);
    push_rect(over, [fp_bar[0], fp_bar[1], fp_bar[2] * fp_frac, fp_bar[3]], force_blue);
    push_border(over, fp_bar, 1.0, [force_blue[0], force_blue[1], force_blue[2], 0.70]);
    draw_text(text, over, font, "FORCE", fp_bar[0] + 6.0, fp_bar[1] + 2.0, 10.0, text_hi, 0.4);
    let fp_num = format!("{:.0} / {:.0}", hud.stats.fp.floor(), hud.stats.max_fp);
    let fnw = measure_text(font, &fp_num, 10.0, 0.4);
    draw_text(text, over, font, &fp_num, fp_bar[0] + fp_bar[2] - fnw - 6.0, fp_bar[1] + 2.0, 10.0, text_hi, 0.4);

    // Active KOTOR II Force Form Badge!
    let ff_rect = [bl_x + 12.0, bl_y + 43.0, bl_w - 24.0, 18.0];
    let (ff_fill, ff_border, ff_col) = match hud.stats.force_form {
        ForceForm::None => ([0.06, 0.09, 0.13, 0.85], border_dim, text_dim),
        ForceForm::Channel | ForceForm::Affinity => ([0.07, 0.20, 0.26, 0.92], cyan, cyan_bright),
        ForceForm::Potency | ForceForm::Mastery => ([0.18, 0.10, 0.28, 0.92], violet, [0.84, 0.68, 1.0, 1.0]),
    };
    push_rect(over, ff_rect, ff_fill);
    push_border(over, ff_rect, 1.0, ff_border);
    draw_text(text, over, font, hud.stats.force_form.hud_badge(), ff_rect[0] + 7.0, ff_rect[1] + 3.5, 10.0, ff_col, 0.3);

    // Legible Live Stats Strip (DEX / Dodge m / Speed x)
    let eff_dex = hud.stats.effective_dex();
    let dodge_m = hud.stats.dodge_distance_m();
    let spd_x = hud.stats.move_speed_mult();
    let stats_line = format!("DEX {}  |  DODGE {:.2}M  |  SPD {:.2}X", eff_dex, dodge_m, spd_x);
    let stats_col = if hud.stats.force_valor_s > 0.0 {
        amber
    } else if hud.stats.force_speed_s > 0.0 {
        cyan_bright
    } else {
        text_mid
    };
    draw_text(text, over, font, &stats_line, bl_x + 12.0, bl_y + 65.0, 11.5, stats_col, 0.35);

    // Active Force Buff, Flank Advantage & Perfect Evade Slow-Mo countdown bars floating cleanly above bottom-left panel!
    let mut buff_y = bl_y - 26.0;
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
    }

    // Force header row with dynamic tiered `[RB+LT] CURE/HEAL/M.HEAL` + Force-Form-adjusted cost & cooldown!
    let qb_header = if hud.rb_force_held {
        "FORCE CAST READY"
    } else {
        "FORCE [RB / F2-F6]"
    };
    draw_text(
        text,
        over,
        font,
        qb_header,
        bl_x + 12.0,
        bl_y + 82.0,
        10.0,
        if hud.rb_force_held { cyan_bright } else { text_dim },
        0.35,
    );
    let heal_tier = hud.stats.force_tiers.heal;
    let heal_cost = hud.stats.effective_fp_cost(ForcePower::Heal);
    let heal_cd = hud.force_cooldowns[ForcePower::Heal.index()];
    let heal_lbl = if heal_cd > 0.05 {
        format!("[RB+LT] {} CD {:.1}S", ForcePower::Heal.hud_short_name(heal_tier), heal_cd)
    } else {
        format!("[RB+LT] {} {:.0}", ForcePower::Heal.hud_short_name(heal_tier), heal_cost)
    };
    let heal_w = measure_text(font, &heal_lbl, 10.0, 0.3);
    let heal_col = if heal_cd > 0.05 {
        amber
    } else if hud.rb_force_held && hud.stats.fp >= heal_cost {
        emerald
    } else if hud.stats.fp >= heal_cost {
        [0.36, 0.74, 0.62, 0.92]
    } else {
        text_dim
    };
    draw_text(text, over, font, &heal_lbl, bl_x + bl_w - heal_w - 12.0, bl_y + 82.0, 10.0, heal_col, 0.3);

    // 4-Slot Tiered Force Quickbar (live tier names, Force-Form-adjusted FP costs, tier pips & cooldown overlays!)
    let slot_w = 84.0;
    let slot_gap = 5.3;
    let slot_y = bl_y + 99.0;
    let slots = [
        (ForcePower::Push, "RB+X", cyan_bright),
        (ForcePower::Lightning, "RB+Y", violet),
        (ForcePower::Speed, "RB+A", cyan),
        (ForcePower::Valor, "RB+B", amber),
    ];
    for (idx, &(power, btn, tint)) in slots.iter().enumerate() {
        let sx = bl_x + 12.0 + idx as f32 * (slot_w + slot_gap);
        let sr = [sx, slot_y, slot_w, 46.0];
        let tier = hud.stats.force_tiers.tier_of(power);
        let name = power.hud_short_name(tier);
        let cost = hud.stats.effective_fp_cost(power);
        let cd = hud.force_cooldowns[power.index()];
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
        push_border(over, sr, if hud.rb_force_held && affordable { 1.6 } else { 1.0 }, border);
        let tc = if affordable { text_hi } else { text_dim };
        let cost_txt = format!("{:.0}", cost);
        let cw = measure_text(font, &cost_txt, 9.5, 0.2);

        if cooling {
            // Clean zero-overlap cooldown layout: dimmed power name on top row + crisp amber countdown centered below!
            let max_cd = power.cooldown_s(tier).max(0.5);
            let cd_frac = (cd / max_cd).clamp(0.0, 1.0);
            push_rect(over, [sx + 1.0, slot_y + 1.0, (slot_w - 2.0) * cd_frac, 2.5], amber);
            draw_text(text, over, font, name, sx + 5.0, slot_y + 5.0, 9.5, text_dim, 0.25);
            draw_text(text, over, font, &cost_txt, sx + slot_w - cw - 5.0, slot_y + 5.0, 9.5, [0.32, 0.38, 0.44, 0.85], 0.2);
            let cd_txt = format!("CD {:.1}S", cd);
            let cdw = measure_text(font, &cd_txt, 12.2, 0.35);
            draw_text(text, over, font, &cd_txt, sx + (slot_w - cdw) * 0.5, slot_y + 18.5, 12.2, amber, 0.35);
        } else {
            draw_text(text, over, font, btn, sx + 5.0, slot_y + 4.0, 9.5, if affordable { tint } else { text_dim }, 0.25);
            draw_text(text, over, font, name, sx + 5.0, slot_y + 18.0, 11.5, tc, 0.3);
            draw_text(text, over, font, &cost_txt, sx + slot_w - cw - 5.0, slot_y + 4.0, 9.5, text_dim, 0.2);
        }

        // 3 tier progress pips along bottom of slot!
        for p_idx in 0..3u8 {
            let pip_x = sx + 6.0 + p_idx as f32 * 10.0;
            let lit = p_idx < tier;
            push_rect(
                over,
                [pip_x, slot_y + 37.0, 7.0, 3.5],
                if lit {
                    if cooling { [tint[0] * 0.55, tint[1] * 0.55, tint[2] * 0.55, 0.75] } else { tint }
                } else {
                    [0.18, 0.22, 0.28, 0.70]
                },
            );
        }
    }

    // --- D. BOTTOM-RIGHT: Active Form + Unarmed Tag + TSL Modifiers + Live Branching Combo Tracker ---
    let br_w = 396.0;
    let br_h = 156.0;
    let br_x = UI_W - br_w - 24.0;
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

    // Style Header + Saber/Guard badge
    draw_text(text, over, font, &hud.style_header, br_x + 12.0, br_y + 8.0, 12.2, text_hi, 0.4);
    let sb_w = (measure_text(font, hud.saber_badge, 10.0, 0.35) + 12.0).max(70.0);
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
    let sb_tw = measure_text(font, hud.saber_badge, 10.0, 0.35);
    draw_text(text, over, font, hud.saber_badge, sb_rect[0] + (sb_rect[2] - sb_tw) * 0.5, sb_rect[1] + 3.5, 10.0, sb_col, 0.35);

    // Active Form's authentic KOTOR II Tempo & Combat Modifiers strip!
    let fm = lightsaber_form_modifiers(hud.active_form);
    draw_text(text, over, font, fm.hud_summary, br_x + 12.0, br_y + 28.0, 9.8, cyan, 0.3);

    // Divider line
    push_rect(over, [br_x + 12.0, br_y + 43.0, br_w - 24.0, 1.0], border_dim);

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
    draw_text(text, over, font, &hud.move_name.to_ascii_uppercase(), br_x + 12.0, br_y + 49.0, 13.0, move_col, 0.45);

    if hud.is_invulnerable {
        let ir = [br_x + br_w - 94.0, br_y + 48.0, 82.0, 19.0];
        push_rect(over, ir, [0.12, 0.36, 0.48, 0.90]);
        push_border(over, ir, 1.2, cyan_bright);
        draw_text(text, over, font, "I-FRAMES", ir[0] + 9.0, ir[1] + 4.0, 10.5, cyan_bright, 0.45);
    } else if hud.guaranteed_counter_crit {
        let cr = [br_x + br_w - 104.0, br_y + 48.0, 92.0, 19.0];
        push_rect(over, cr, [0.38, 0.28, 0.06, 0.92]);
        push_border(over, cr, 1.2, amber);
        draw_text(text, over, font, "CRIT READY!", cr[0] + 7.0, cr[1] + 4.0, 10.0, amber, 0.4);
    } else if hud.hit_counter > 0 {
        let ht = format!("{} HIT{}", hud.hit_counter, if hud.hit_counter == 1 { "" } else { "S" });
        let hw = measure_text(font, &ht, 11.0, 0.45);
        let hr = [br_x + br_w - hw - 24.0, br_y + 48.0, hw + 12.0, 19.0];
        push_rect(over, hr, [0.36, 0.24, 0.06, 0.85]);
        push_border(over, hr, 1.0, amber);
        draw_text(text, over, font, &ht, hr[0] + 6.0, hr[1] + 3.5, 11.0, amber, 0.45);
    }

    // Active Combo Path Tokens (`X - X - Y`)
    let path_str = if hud.combo_path.is_empty() {
        "CHAIN:  [X] LIGHT  /  [Y] HEAVY  /  [LT] GUARD-PARRY".to_string()
    } else {
        format!("PATH:  {}", hud.combo_path)
    };
    let path_box = [br_x + 12.0, br_y + 72.0, br_w - 24.0, 23.0];
    push_rect(over, path_box, [0.06, 0.10, 0.15, 0.92]);
    push_border(over, path_box, 1.0, if hud.combo_path.is_empty() { border_dim } else { cyan });
    draw_text(
        text,
        over,
        font,
        &path_str,
        path_box[0] + 8.0,
        path_box[1] + 5.5,
        10.8,
        if hud.combo_path.is_empty() { text_dim } else { cyan_bright },
        0.35,
    );

    // Next Branch Hints (`[X] ...` and `[Y] ...`) + Arena mode merged right-aligned on bottom row
    let next_x = hud.next_x_hint.unwrap_or("END");
    let next_y = hud.next_y_hint.unwrap_or("END");
    draw_text(text, over, font, &format!("[X] {}", next_x.to_ascii_uppercase()), br_x + 12.0, br_y + 102.0, 11.5, cyan, 0.35);
    draw_text(text, over, font, &format!("[Y] {}", next_y.to_ascii_uppercase()), br_x + 12.0, br_y + 124.0, 11.5, amber, 0.35);
    let arena_txt = format!("ARENA: {}", hud.sparring_mode_label);
    let aw = measure_text(font, &arena_txt, 10.5, 0.35);
    let arena_col = if hud.sparring_mode_label.contains("GAUNTLET") {
        [1.0, 0.48, 0.18, 1.0]
    } else if hud.sparring_mode_label == "ACTIVE DUEL" {
        crimson
    } else {
        text_dim
    };
    draw_text(text, over, font, &arena_txt, br_x + br_w - aw - 12.0, br_y + 125.0, 10.5, arena_col, 0.35);

    // --- E. CRISP BOTTOM FOOTER STRIP (24 px, 0.62 alpha, 10.5 pt typography) ---
    let footer = "[LB/V] STYLE WHEEL   [B+FWD] VAULT   [LT/ALT] GUARD-PARRY   [RB/F2-F6] FORCE   [D-UP/G] ARENA (2V1/4V1)   [MENU/TAB] STATS & VAULT";
    let fw = measure_text(font, footer, 10.2, 0.3);
    let fx = (UI_W - fw) * 0.5;
    push_rect(under, [0.0, UI_H - 24.0, UI_W, 24.0], [0.02, 0.03, 0.05, 0.64]);
    draw_text(text, over, font, footer, fx, UI_H - 17.0, 10.2, text_hi, 0.3);
}

// ============================================================================
// 6. Bullet-Time 8-Slice Radial Style Wheel Builder
// ============================================================================

fn build_radial_wheel(
    wheel: &RadialWheelState,
    font: Option<&FontAtlasData>,
    over: &mut Vec<UiVertex>,
    text: &mut Vec<UiVertex>,
) {
    let cx = UI_W * 0.5;
    let cy = UI_H * 0.455;
    let inner_r = 80.0;
    let outer_r = 204.0;

    let cyan = [0.45, 0.82, 0.95, 1.0];
    let cyan_bright = [0.58, 0.96, 1.0, 1.0];
    let amber = [0.96, 0.76, 0.34, 1.0];
    let text_hi = [0.95, 0.98, 1.0, 1.0];
    let text_mid = [0.68, 0.80, 0.88, 1.0];

    // Deep Bullet-Time Focus Backdrop: crisp 0.60 uniform obsidian dim + smooth edge vignette strips
    // + centered cyan focus halo so the 8-slice wheel pops dramatically over any scene!
    push_rect(over, [0.0, 0.0, UI_W, UI_H], [0.012, 0.022, 0.042, 0.60]);
    let vig_edge = [0.006, 0.010, 0.020, 0.48];
    let vig_zero = [0.006, 0.010, 0.020, 0.0];
    push_grad_rect(over, [0.0, 0.0, UI_W, 180.0], vig_edge, vig_zero);
    push_grad_rect(over, [0.0, UI_H - 180.0, UI_W, 180.0], vig_zero, vig_edge);
    push_horiz_grad_rect(over, [0.0, 0.0, 240.0, UI_H], vig_edge, vig_zero);
    push_horiz_grad_rect(over, [UI_W - 240.0, 0.0, 240.0, UI_H], vig_zero, vig_edge);

    // Centered subtle cyan focus halo behind the wheel so 0.22X FOCUS time-dilation reads unmistakably
    push_disc(over, (cx, cy), outer_r + 56.0, [0.16, 0.44, 0.60, 0.10], 56);
    push_disc(over, (cx, cy), outer_r + 24.0, [0.22, 0.62, 0.80, 0.15], 56);
    push_ring(over, (cx, cy), outer_r + 14.0, 1.4, [0.45, 0.86, 0.98, 0.28], 64);

    // Outer & inner glow rings
    push_ring(over, (cx, cy), outer_r + 5.0, 2.0, [0.45, 0.82, 0.95, 0.45], 64);
    push_ring(over, (cx, cy), inner_r - 3.0, 1.6, [0.45, 0.82, 0.95, 0.55], 48);

    // 8 Polar Sectors
    let slice_span = std::f32::consts::FRAC_PI_4;
    let gap = 0.032; // clean visual separator gap between slices
    for (idx, &style) in WheelStyle::ALL.iter().enumerate() {
        let mid_ang = -std::f32::consts::FRAC_PI_2 + idx as f32 * slice_span;
        let a0 = mid_ang - slice_span * 0.5 + gap;
        let a1 = mid_ang + slice_span * 0.5 - gap;
        let hovered = wheel.hovered == idx;
        let active = wheel.active == idx;

        let fill = if hovered {
            [0.14, 0.36, 0.48, 0.95]
        } else if active {
            [0.09, 0.18, 0.26, 0.92]
        } else {
            [0.045, 0.072, 0.110, 0.88]
        };
        let r_out = if hovered { outer_r + 6.0 } else { outer_r };
        push_arc_sector(over, (cx, cy), inner_r, r_out, a0, a1, fill, 12);

        // Bright outer arc accent for hovered or active slice
        if hovered || active {
            let rim_col = if hovered { cyan_bright } else { amber };
            push_arc_sector(over, (cx, cy), r_out - 4.5, r_out, a0, a1, rim_col, 12);
        }

        // Enlarged slice numeral (18.0) + style short name (13.0) positioned cleanly along mid_ang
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
            if hovered { cyan_bright } else if active { amber } else { cyan },
            0.6,
        );

        let name = style.short_name();
        let sw = measure_text(font, name, 13.0, 0.35);
        draw_text(
            text,
            over,
            font,
            name,
            lx - sw * 0.5,
            ly + 4.0,
            13.0,
            if hovered { text_hi } else { text_mid },
            0.35,
        );

        if active {
            let dot_r = inner_r + 10.0;
            push_disc(over, (cx + mid_ang.cos() * dot_r, cy + mid_ang.sin() * dot_r), 3.2, amber, 12);
        }
    }

    // Center obsidian hub with active focus details
    push_disc(over, (cx, cy), inner_r - 5.0, [0.032, 0.048, 0.074, 0.96], 48);
    push_ring(over, (cx, cy), inner_r - 5.0, 2.0, cyan, 48);

    // Aim pointer needle on hub rim
    if let Some((ax, ay)) = wheel.aim_dir {
        let p0 = (cx + ax * (inner_r - 10.0), cy + ay * (inner_r - 10.0));
        let p1 = (cx + ax * (inner_r + 7.0), cy + ay * (inner_r + 7.0));
        push_line(over, p0, p1, 2.8, cyan_bright);
    }

    let sel = wheel.selected_style();
    let badge = "0.22X FOCUS";
    let bw = measure_text(font, badge, 10.5, 0.55);
    draw_text(text, over, font, badge, cx - bw * 0.5, cy - 38.0, 10.5, cyan_bright, 0.55);

    let main_lbl = sel.short_name();
    let mw = measure_text(font, main_lbl, 16.5, 0.7);
    draw_text(text, over, font, main_lbl, cx - mw * 0.5, cy - 17.0, 16.5, text_hi, 0.7);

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

fn build_controller_callouts(
    state: &ControlsMenuState,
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

        let (badge_txt, primary_txt) = if let Some(action) = spec.action {
            let b = state.controls.pad_bind(action).badge();
            let p = if awaiting { "PRESS ANY BUTTON..." } else { spec.fixed_label };
            (b, p)
        } else {
            (spec.badge, spec.fixed_label)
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

        let has_sub = !spec.sub_label.is_empty() && !awaiting;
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
                let sw = measure_text(font, spec.sub_label, 9.5, 0.3);
                (badge_x - 10.0 - sw).max(card[0] + 8.0)
            } else {
                text_x
            };
            draw_text(text_quads, solid_over, font, spec.sub_label, sub_x, main_y + 18.0, 9.5, text_dim, 0.3);
        }
    }
}

fn build_keyboard_tab(
    state: &ControlsMenuState,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.42, 0.66, 0.78, 0.28];
    let cyan = [0.45, 0.80, 0.93, 1.0];
    let cyan_bright = [0.55, 0.93, 1.0, 1.0];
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

    let info_rect = [656.0, 546.0, 556.0, 68.0];
    push_rect(solid_over, info_rect, [0.055, 0.082, 0.118, 0.88]);
    push_border(solid_over, info_rect, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, "FORCE POWERS & V2 QUICK HOTKEYS", info_rect[0] + 14.0, info_rect[1] + 8.0, 11.0, cyan, 0.5);
    draw_text(text_quads, solid_over, font, "F2 PUSH  |  F3 LIGHTNING  |  F4 SPEED  |  F5 VALOR  |  F6 HEAL", info_rect[0] + 14.0, info_rect[1] + 27.0, 10.5, text_hi, 0.3);
    draw_text(text_quads, solid_over, font, "HOLD V: STYLE WHEEL  |  T / MMB: LOCK TARGET  |  G: DUEL MODE  |  H: HUD", info_rect[0] + 14.0, info_rect[1] + 46.0, 10.0, text_mid, 0.3);
}

fn build_movelist_tab(
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.42, 0.66, 0.78, 0.28];
    let cyan = [0.45, 0.80, 0.93, 1.0];
    let cyan_bright = [0.55, 0.93, 1.0, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let violet = [0.70, 0.52, 1.0, 1.0];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];

    // Left Panel: Lightsaber Branching Combos
    let left_panel = [62.0, 116.0, 566.0, 496.0];
    push_rect(solid_over, left_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, left_panel, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, "LIGHTSABER BRANCHING COMBOS (FORMS I - VII)", 78.0, 128.0, 12.5, cyan_bright, 0.6);
    push_rect(solid_over, [78.0, 148.0, 534.0, 1.0], border_dim);

    let saber_moves = [
        ("X", "DIAGONAL CUT", "Fast opener (40ms chain)"),
        ("X - X", "REVERSE SWEEP", "Mid horizontal sweep"),
        ("X - X - X", "OBI-ANI TWIRL", "Flowing defensive spin"),
        ("X - X - X - X", "RISING FLOURISH", "4-hit light finisher"),
        ("X - Y", "ATARU UPPERCUT", "Quick heavy launcher"),
        ("X - X - Y", "MAUL WHIRLWIND", "360 double-hit cleave"),
        ("X - X - X - Y", "DJEM SO CLEAVE", "High-impact overhead slam"),
        ("X - Y - X - X - Y", "HEART PIERCER (MAKASHI)", "5-hit finisher: 1.85x dmg, +55% CRIT!"),
        ("Y  /  Y - Y", "FORM HEAVY -> FOLLOW-UP", "Guard-Breaker heavy chain (1.15x)"),
        ("B + FWD / EVADE->X", "FORCE JUMP VAULT / COUNTER", "Vault over locked foe (+35% FLANK CRIT)"),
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
        draw_text(text_quads, solid_over, font, name, row[0] + 168.0, y + 6.0, 11.5, text_hi, 0.4);
        draw_text(text_quads, solid_over, font, desc, row[0] + 168.0, y + 22.0, 9.5, text_mid, 0.3);
    }

    // Right Top Panel: Unarmed Martial Arts Combos
    let rt_panel = [648.0, 116.0, 570.0, 280.0];
    push_rect(solid_over, rt_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, rt_panel, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, "UNARMED MARTIAL ARTS COMBOS", 664.0, 128.0, 12.5, amber, 0.6);
    push_rect(solid_over, [664.0, 148.0, 538.0, 1.0], border_dim);

    let unarmed_moves = [
        ("X - X - X - X", "JAB -> CROSS -> ELBOW -> ROUNDHOUSE"),
        ("X - Y", "SPINNING BACKFIST / SWEEP BRANCH"),
        ("X - X - Y", "SILAT DRAGON SWEEP (LOW)"),
        ("X - X - X - Y", "HIGH ROUNDHOUSE FINISHER"),
        ("X - Y - X - X - Y", "360 SPINNING HEEL KICK"),
        ("Y  /  Y - Y", "SWITCH-KNEE -> 360 SPINNING HEEL"),
        ("EVADE -> X / Y", "DODGE COUNTER CROSS / SWEEP"),
    ];
    for (i, &(seq, name)) in unarmed_moves.iter().enumerate() {
        let y = 158.0 + i as f32 * 33.0;
        let row = [662.0, y, 542.0, 28.0];
        push_rect(solid_over, row, if i % 2 == 0 { [0.068, 0.102, 0.148, 0.86] } else { [0.056, 0.084, 0.122, 0.72] });
        let badge = [row[0] + 6.0, y + 4.0, 138.0, 20.0];
        push_rect(solid_over, badge, [0.16, 0.13, 0.06, 0.96]);
        push_border(solid_over, badge, 1.0, amber);
        let sw = measure_text(font, seq, 10.0, 0.3);
        draw_text(text_quads, solid_over, font, seq, badge[0] + (badge[2] - sw) * 0.5, badge[1] + 4.5, 10.0, amber, 0.3);
        draw_text(text_quads, solid_over, font, name, row[0] + 154.0, y + 8.0, 10.5, text_hi, 0.4);
    }

    // Right Bottom Panel: 5 Castable Force Powers
    let rb_panel = [648.0, 408.0, 570.0, 204.0];
    push_rect(solid_over, rb_panel, [0.052, 0.078, 0.114, 0.86]);
    push_border(solid_over, rb_panel, 1.0, cyan);
    draw_text(text_quads, solid_over, font, "5 CASTABLE FORCE POWERS (HOLD RB + BTN  /  F2 - F6)", 664.0, 420.0, 12.0, violet, 0.5);
    push_rect(solid_over, [664.0, 439.0, 538.0, 1.0], border_dim);

    let powers = [
        ("RB+X / F2", "PUSH -> WHIRLWIND -> WAVE", "T3 Force Wave: 360 AoE blast + Guard Break"),
        ("RB+Y / F3", "SHOCK -> LIGHTN -> STORM", "T3 Force Storm: 360 AoE Sith Tempest (0.38s)"),
        ("RB+A / F4", "BURST -> KNIGHT -> MASTER SPD", "Up to 1.50x move, 1.30x atk, +0.75m dodge"),
        ("RB+B / F5", "VALOR -> KNIGHT -> MASTER VAL", "Up to +5 ALL attributes (+50% dur w/ Mastery)"),
        ("RB+LT / F6", "CURE -> HEAL -> MASTER HEAL", "Scales with WIS; upgrade in Tab 4!"),
    ];
    for (i, &(btn, title, desc)) in powers.iter().enumerate() {
        let y = 448.0 + i as f32 * 31.0;
        draw_text(text_quads, solid_over, font, btn, 666.0, y + 5.0, 10.0, cyan_bright, 0.3);
        draw_text(text_quads, solid_over, font, title, 748.0, y + 5.0, 10.0, text_hi, 0.25);
        draw_text(text_quads, solid_over, font, desc, 948.0, y + 5.0, 9.2, text_mid, 0.2);
    }
}

fn build_stats_tab(
    state: &ControlsMenuState,
    stats: &CharacterCombatStats,
    active_form: LightsaberForm,
    font: Option<&FontAtlasData>,
    solid_over: &mut Vec<UiVertex>,
    text_quads: &mut Vec<UiVertex>,
) {
    let border_dim = [0.42, 0.66, 0.78, 0.28];
    let cyan = [0.45, 0.80, 0.93, 1.0];
    let cyan_bright = [0.55, 0.93, 1.0, 1.0];
    let amber = [0.94, 0.74, 0.36, 1.0];
    let emerald = [0.22, 0.82, 0.62, 1.0];
    let violet = [0.72, 0.54, 1.0, 1.0];
    let text_hi = [0.93, 0.96, 0.99, 1.0];
    let text_mid = [0.64, 0.76, 0.84, 1.0];
    let text_dim = [0.44, 0.54, 0.62, 1.0];

    // === LEFT COLUMN TOP: 6 Live Attributes (`STR..CHA`) with `[-]` / `[+]` ===
    let hdr = format!(
        "JEDI EXILE ATTRIBUTES  (DEX DODGE: {:.2}M  |  DC {})",
        stats.dodge_distance_m(),
        stats.force_dc()
    );
    draw_text(text_quads, solid_over, font, &hdr, 66.0, 116.0, 11.5, cyan_bright, 0.45);

    let valor_bonus = stats.valor_bonus();
    let attrs = [
        ("STRENGTH", "Melee saber & unarmed strike power", stats.str_base, stats.effective_str()),
        ("DEXTERITY", "Evade dash distance (m), finesse & crit", stats.dex_base, stats.effective_dex()),
        ("CONSTITUTION", "Maximum Vitality HP & toughness", stats.con_base, stats.effective_con()),
        ("INTELLIGENCE", "Combat technique & tactical awareness", stats.int_base, stats.effective_int()),
        ("WISDOM", "Force Push/Storm/Heal potency & DC", stats.wis_base, stats.effective_wis()),
        ("CHARISMA", "Force reserve, DC & Valor aura", stats.cha_base, stats.effective_cha()),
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

        draw_text(text_quads, solid_over, font, name, rect[0] + 12.0, rect[1] + 6.0, 11.5, text_hi, 0.45);
        draw_text(text_quads, solid_over, font, desc, rect[0] + 12.0, rect[1] + 22.0, 9.0, text_dim, 0.25);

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
            rect[1] + 12.0,
            13.0,
            if valor_bonus > 0 { amber } else { cyan_bright },
            0.4,
        );
        let mod_txt = format!("{:+}", modif);
        draw_text(text_quads, solid_over, font, &mod_txt, rect[0] + 412.0, rect[1] + 13.0, 12.0, text_mid, 0.35);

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
            let sw = measure_text(font, sym, 14.0, 0.4);
            draw_text(text_quads, solid_over, font, sym, btn_rect[0] + (btn_rect[2] - sw) * 0.5, btn_rect[1] + 6.5, 14.0, text_hi, 0.4);
        }
    }

    // === LEFT COLUMN MID: Clickable Force Jump Aerial Enemy-Vault Toggle (`Tab 4`) ===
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
    let fj_border = if fj_hov {
        cyan_bright
    } else if fj_on {
        cyan
    } else {
        border_dim
    };
    push_rect(solid_over, fj, fj_fill);
    push_border(solid_over, fj, if fj_hov || fj_on { 1.3 } else { 1.0 }, fj_border);
    push_rect(solid_over, [fj[0], fj[1], 3.5, fj[3]], if fj_on { emerald } else { text_dim });
    draw_text(
        text_quads,
        solid_over,
        font,
        "FORCE JUMP VAULT   (B + FORWARD OVER LOCKED FOE -> FLANK CRIT)",
        fj[0] + 12.0,
        fj[1] + 10.0,
        10.2,
        if fj_on { text_hi } else { text_mid },
        0.35,
    );
    let fj_pill = [fj[0] + fj[2] - 114.0, fj[1] + 4.0, 104.0, 24.0];
    let (fj_lbl, fj_pfill, fj_pcol) = if fj_on {
        ("[ENABLED]", [0.08, 0.28, 0.22, 0.96], emerald)
    } else {
        ("[DISABLED]", [0.14, 0.12, 0.14, 0.92], text_dim)
    };
    push_rect(solid_over, fj_pill, fj_pfill);
    push_border(solid_over, fj_pill, 1.1, if fj_hov { cyan_bright } else { fj_pcol });
    let fj_tw = measure_text(font, fj_lbl, 10.5, 0.35);
    draw_text(
        text_quads,
        solid_over,
        font,
        fj_lbl,
        fj_pill[0] + (fj_pill[2] - fj_tw) * 0.5,
        fj_pill[1] + 6.5,
        10.5,
        if fj_on { emerald } else { text_mid },
        0.35,
    );

    // === LEFT COLUMN BOTTOM: Authentic KOTOR II Lightsaber Form & Force Form Modifier Breakdown ===
    let fm = lightsaber_form_modifiers(active_form);
    let ff = stats.force_form;
    let ffm = ff.modifiers();
    let breakdown = [64.0, 452.0, 564.0, 178.0];
    push_rect(solid_over, breakdown, [0.052, 0.078, 0.114, 0.90]);
    push_border(solid_over, breakdown, 1.1, cyan);
    draw_text(
        text_quads,
        solid_over,
        font,
        "ACTIVE TSL FORM MODIFIERS (AUTHENTIC BASE-GAME STATS)",
        breakdown[0] + 14.0,
        breakdown[1] + 8.0,
        10.8,
        cyan_bright,
        0.45,
    );
    push_rect(solid_over, [breakdown[0] + 14.0, breakdown[1] + 25.0, breakdown[2] - 28.0, 1.0], border_dim);

    // Lightsaber Form stats block
    let lf_title = format!("{}  ({})  -  {:.2}X TEMPO", fm.name, fm.subtitle, fm.tempo);
    draw_text(text_quads, solid_over, font, &lf_title, breakdown[0] + 14.0, breakdown[1] + 32.0, 11.2, amber, 0.4);
    let lf_mods = format!(
        "ATK {:+} (+{} VS SABER) | DMG {:+} | DEF {:+} ALL / {:+} 1V1 | CRIT {:.1}X | PARRY {:.0}MS",
        fm.atk_bonus,
        fm.atk_vs_saber_bonus,
        fm.dmg_bonus,
        fm.def_all,
        fm.net_defense(true),
        fm.crit_multiplier,
        fm.parry_window_s() * 1000.0
    );
    draw_text(text_quads, solid_over, font, &lf_mods, breakdown[0] + 14.0, breakdown[1] + 49.0, 9.4, text_hi, 0.25);
    let saber_l = stats.compute_melee_damage(active_form, true, false, true, false, false, false);
    let saber_h = stats.compute_melee_damage(active_form, true, true, true, false, false, false);
    let crit_pct = (stats.effective_crit_chance(active_form) * 100.0).round() as i32;
    let lf_dmg = format!(
        "SABER: {} LIGHT / {} HEAVY   |   CRIT {}% ({:.1}X)   |   F.SAVE {:+}",
        saber_l, saber_h, crit_pct, fm.crit_multiplier, fm.force_save
    );
    draw_text(text_quads, solid_over, font, &lf_dmg, breakdown[0] + 14.0, breakdown[1] + 66.0, 9.4, text_mid, 0.25);

    push_rect(solid_over, [breakdown[0] + 14.0, breakdown[1] + 84.0, breakdown[2] - 28.0, 1.0], border_dim);

    // Force Form stats block (enlarged 10.4 pt typography + crisp tracking so 15.0/S (6X) never blurs)
    let ff_title = format!("FORCE FORM: {}   (D-LEFT/D-RIGHT OR [ / ])", ff.display_name());
    draw_text(text_quads, solid_over, font, &ff_title, breakdown[0] + 14.0, breakdown[1] + 91.0, 11.2, violet, 0.4);
    draw_text(text_quads, solid_over, font, ff.detail_line(), breakdown[0] + 14.0, breakdown[1] + 109.0, 10.2, text_hi, 0.35);
    let ff_calc = format!(
        "COMBAT FP REGEN: {:.1}/S ({:.0}X)  |  COST {:.0}%  |  DUR {:.0}%  |  SAVE {:+}",
        2.5 * ffm.combat_fp_regen_mult,
        ffm.combat_fp_regen_mult,
        ffm.fp_cost_mult * 100.0,
        ffm.duration_mult * 100.0,
        ffm.your_force_save
    );
    draw_text(text_quads, solid_over, font, &ff_calc, breakdown[0] + 14.0, breakdown[1] + 128.0, 10.2, cyan_bright, 0.35);
    let pool_line = format!(
        "HP {:.0}/{:.0}   |   FP {:.0}/{:.0}   |   PUSH/WAVE DMG {}   |   STORM DMG {}",
        stats.hp.ceil(),
        stats.max_hp,
        stats.fp.floor(),
        stats.max_fp,
        stats.force_push_damage(),
        stats.force_lightning_damage()
    );
    draw_text(text_quads, solid_over, font, &pool_line, breakdown[0] + 14.0, breakdown[1] + 149.0, 10.0, emerald, 0.35);

    // === RIGHT COLUMN TOP: Interactive Force Form Selector (5 TSL Forms) ===
    let ff_panel = [648.0, 114.0, 568.0, 148.0];
    push_rect(solid_over, ff_panel, [0.052, 0.078, 0.114, 0.88]);
    push_border(solid_over, ff_panel, 1.0, violet);
    draw_text(
        text_quads,
        solid_over,
        font,
        "KOTOR II FORCE FORM SELECTOR  (CLICK TO EQUIP)",
        ff_panel[0] + 16.0,
        ff_panel[1] + 12.0,
        11.5,
        violet,
        0.5,
    );

    for (idx, &form) in ForceForm::ALL.iter().enumerate() {
        let br = force_form_btn_rect(idx);
        let active = stats.force_form == form;
        let hovered = state.hovered_fform_btn == Some(idx);
        let fill = if active {
            [0.24, 0.14, 0.36, 0.96]
        } else if hovered {
            [0.14, 0.18, 0.26, 0.94]
        } else {
            [0.07, 0.10, 0.15, 0.90]
        };
        let bcol = if active { violet } else if hovered { cyan_bright } else { border_dim };
        push_rect(solid_over, br, fill);
        push_border(solid_over, br, if active { 1.6 } else { 1.0 }, bcol);
        let lbl = form.short_label();
        let lw = measure_text(font, lbl, 10.5, 0.35);
        draw_text(
            text_quads,
            solid_over,
            font,
            lbl,
            br[0] + (br[2] - lw) * 0.5,
            br[1] + 11.0,
            10.5,
            if active { text_hi } else { text_mid },
            0.35,
        );
    }

    let ff_info = [ff_panel[0] + 16.0, ff_panel[1] + 84.0, ff_panel[2] - 32.0, 50.0];
    push_rect(solid_over, ff_info, [0.04, 0.06, 0.10, 0.92]);
    push_border(solid_over, ff_info, 1.0, border_dim);
    draw_text(text_quads, solid_over, font, ff.display_name(), ff_info[0] + 10.0, ff_info[1] + 7.0, 12.0, cyan_bright, 0.45);
    draw_text(text_quads, solid_over, font, ff.detail_line(), ff_info[0] + 10.0, ff_info[1] + 26.5, 10.5, text_hi, 0.40);

    // === RIGHT COLUMN BOTTOM: 5 Upgradeable Force Power Tiers ===
    let up_panel = [648.0, 272.0, 568.0, 344.0];
    push_rect(solid_over, up_panel, [0.052, 0.078, 0.114, 0.88]);
    push_border(solid_over, up_panel, 1.0, cyan);
    draw_text(
        text_quads,
        solid_over,
        font,
        "FORCE POWER TIERS  (UPGRADE TO TIER III: WAVE & FORCE STORM!)",
        up_panel[0] + 16.0,
        up_panel[1] + 12.0,
        10.5,
        cyan_bright,
        0.4,
    );

    let pts_txt = format!("MASTERY PTS: {}", stats.upgrade_points);
    let pw = measure_text(font, &pts_txt, 11.0, 0.4);
    let pts_pill = [up_panel[0] + up_panel[2] - pw - 26.0, up_panel[1] + 7.0, pw + 14.0, 22.0];
    push_rect(
        solid_over,
        pts_pill,
        if stats.upgrade_points > 0 { [0.36, 0.26, 0.06, 0.92] } else { [0.08, 0.10, 0.14, 0.90] },
    );
    push_border(solid_over, pts_pill, 1.2, if stats.upgrade_points > 0 { amber } else { border_dim });
    draw_text(
        text_quads,
        solid_over,
        font,
        &pts_txt,
        pts_pill[0] + 7.0,
        pts_pill[1] + 5.0,
        11.0,
        if stats.upgrade_points > 0 { amber } else { text_dim },
        0.4,
    );

    for (idx, &power) in ForcePower::ALL.iter().enumerate() {
        let row_y = 312.0 + idx as f32 * 58.0;
        let row = [664.0, row_y, 536.0, 52.0];
        let tier = stats.force_tiers.tier_of(power);
        let cost = stats.effective_fp_cost(power);
        let cd = power.cooldown_s(tier);
        let can_upgrade = tier < 3 && stats.upgrade_points > 0;
        let hovered = state.hovered_upgrade_btn == Some(idx);

        push_rect(solid_over, row, if idx % 2 == 0 { [0.068, 0.102, 0.148, 0.86] } else { [0.056, 0.084, 0.122, 0.78] });
        push_border(solid_over, row, 1.0, if tier >= 3 { violet } else { border_dim });

        let roman = match tier {
            1 => "I",
            2 => "II",
            _ => "III",
        };
        let title = format!("{}  [TIER {}]   ({:.0} FP  |  {:.1}S CD)", power.tier_name(tier), roman, cost, cd);
        draw_text(
            text_quads,
            solid_over,
            font,
            &title,
            row[0] + 10.0,
            row[1] + 7.0,
            11.2,
            if tier >= 3 { amber } else { text_hi },
            0.35,
        );
        draw_text(
            text_quads,
            solid_over,
            font,
            power.progression_summary(),
            row[0] + 10.0,
            row[1] + 27.0,
            9.2,
            text_mid,
            0.25,
        );

        let btn = power_upgrade_btn_rect(idx);
        let (btn_lbl, btn_fill, btn_border, btn_txt) = if tier >= 3 {
            ("MAX TIER", [0.08, 0.22, 0.18, 0.90], emerald, emerald)
        } else if can_upgrade {
            (
                "[UPGRADE]",
                if hovered { [0.22, 0.36, 0.48, 0.96] } else { [0.12, 0.22, 0.32, 0.94] },
                if hovered { cyan_bright } else { amber },
                if hovered { text_hi } else { amber },
            )
        } else {
            ("LOCKED", [0.07, 0.09, 0.12, 0.85], border_dim, text_dim)
        };
        push_rect(solid_over, btn, btn_fill);
        push_border(solid_over, btn, 1.2, btn_border);
        let bw = measure_text(font, btn_lbl, 10.5, 0.35);
        draw_text(
            text_quads,
            solid_over,
            font,
            btn_lbl,
            btn[0] + (btn[2] - bw) * 0.5,
            btn[1] + 9.0,
            10.5,
            btn_txt,
            0.35,
        );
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
        let flash_fade = (1.0 - (t / 0.55).clamp(0.0, 1.0)).powf(1.3);

        let (halo_rgb, spark_rgb, core_r, n_sparks, spark_spd) = match b.kind {
            ImpactVfxKind::SaberHit => ([1.0, 0.78, 0.30], [1.0, 0.82, 0.32], 32.0, 18u32, 3.8),
            ImpactVfxKind::SaberCrit => ([1.0, 0.86, 0.34], [1.0, 0.90, 0.38], 46.0, 26u32, 4.6),
            ImpactVfxKind::BladeClash => ([0.62, 0.94, 1.0], [1.0, 0.92, 0.55], 40.0, 22u32, 4.2),
            ImpactVfxKind::GuardBreak => ([1.0, 0.76, 0.20], [1.0, 0.82, 0.26], 48.0, 24u32, 4.4),
            ImpactVfxKind::UnarmedHit => ([0.95, 0.86, 0.68], [1.0, 0.88, 0.62], 26.0, 14u32, 3.0),
        };

        // 1. Incandescent contact starburst & plasma flash right at exact 3D contact point!
        if let Some(sc) = project_world_to_virtual(b.origin, camera, aspect) {
            // Perspective-scaled core radius using a 0.25m offset probe
            let px_scale = project_world_to_virtual(b.origin + Vec3::Z * 0.25, camera, aspect)
                .map_or(1.0, |(_, sy2)| ((sc.1 - sy2).abs() / 36.0).clamp(0.55, 1.65));

            if flash_fade > 0.02 {
                let r_halo = core_r * px_scale * (0.65 + 0.65 * t);
                let r_core = core_r * 0.44 * px_scale * (0.95 - 0.35 * t);
                push_disc(out, sc, r_halo, [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.34 * flash_fade], 20);
                push_disc(out, sc, r_core, [1.0, 0.99, 0.94, 0.92 * flash_fade], 16);

                // Crisp 8-point blazing plasma cross-flare right at impact center
                for r_i in 0..8 {
                    let ang = (r_i as f32 / 8.0) * std::f32::consts::TAU + (b.seed as f32) * 0.17;
                    let long_ray = if r_i % 2 == 0 { 1.45 } else { 0.90 };
                    let ray_len = core_r * long_ray * px_scale * (0.75 + 0.55 * t);
                    let tip = (sc.0 + ang.cos() * ray_len, sc.1 + ang.sin() * ray_len);
                    push_tapered_streak(
                        out,
                        sc,
                        tip,
                        (5.2 * px_scale * flash_fade).max(1.5),
                        0.6,
                        [1.0, 0.98, 0.92, 0.92 * flash_fade],
                        [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.0],
                    );
                }
            }

            // 2. Crisp expanding impact shock-ring (Golden Guard-Shatter ring on GuardBreak, white-gold ring on Crit/Unarmed)
            let show_ring = matches!(
                b.kind,
                ImpactVfxKind::GuardBreak | ImpactVfxKind::SaberCrit | ImpactVfxKind::BladeClash | ImpactVfxKind::UnarmedHit
            );
            if show_ring {
                let ring_r = core_r * px_scale * (0.45 + 2.15 * t.powf(0.70));
                let ring_w = if b.kind == ImpactVfxKind::GuardBreak { 5.2 } else { 3.2 };
                push_ring(
                    out,
                    sc,
                    ring_r,
                    ring_w * (0.4 + 0.6 * fade),
                    [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.85 * fade],
                    28,
                );
                if b.kind == ImpactVfxKind::GuardBreak {
                    // Secondary inner bright white-gold shatter ring + 10 radial shards!
                    push_ring(out, sc, ring_r * 0.72, 2.8 * fade, [1.0, 0.98, 0.85, 0.88 * fade], 24);
                    for s_i in 0..10 {
                        let ang = (s_i as f32 / 10.0) * std::f32::consts::TAU + 0.22;
                        let r0 = ring_r * 0.72;
                        let r1 = ring_r * 1.28;
                        push_tapered_streak(
                            out,
                            (sc.0 + ang.cos() * r1, sc.1 + ang.sin() * r1),
                            (sc.0 + ang.cos() * r0, sc.1 + ang.sin() * r0),
                            5.0 * fade,
                            1.4,
                            [1.0, 0.88, 0.30, 0.92 * fade],
                            [1.0, 1.0, 0.95, 0.25 * fade],
                        );
                    }
                }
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

fn measure_text(font: Option<&FontAtlasData>, text: &str, height: f32, tracking: f32) -> f32 {
    if let Some(fd) = font {
        let scale = height / fd.font_height;
        let mut w = 0.0f32;
        for ch in text.bytes() {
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
    (text.len() as f32 * adv - tracking).max(0.0)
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
        for ch in text.bytes() {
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
    for ch in text.bytes() {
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
