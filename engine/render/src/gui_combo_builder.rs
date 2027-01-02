//! 2004 OG Xbox KOTOR-Style Custom Combo Builder UI with Live 3D Exile Preview & Hitbox Overlay.
//!
//! Allows players to browse unlocked combat moves across all 4 style categories (`UNARMED`,
//! `SINGLE BLADE`, `DUAL WIELD`, `DOUBLE BLADE`), inspect real-time swept hitboxes (windup /
//! active / cancel / recovery) on a rotatable 3D Exile turntable with slow-mo & frame-step,
//! assemble custom 5-slot combat combos (`4 Light + 1 Heavy/Finisher`), and persist loadouts
//! deterministically under Rule 5 via 20 compact 9-byte `Image::extended` keys (`PR_CMB_*`,
//! `<= 21` ASCII bytes, `0` vanilla `KIND_NUMBER` / `KIND_STRING` slots).

use std::f32::consts::{FRAC_PI_2, TAU};

use glam::{Mat4, Vec3};
use tsl_anim::WeaponWield;
use tsl_nwscript::commands::globals as nw_globals;

use crate::camera::Camera;
use crate::combo_hitbox_preview::{
    COMBO_HEAVY_SLOT, COMBO_TOTAL_SLOTS, ChainPlaybackSample,
    CombatUnlockFlags, ComboChainMetrics, ComboChainSpec, ComboStyleCategory, HitHeightBand,
    HitboxPreviewShape, HitboxRenderMesh3D, MoveCatalog, MoveSpec, PlaybackPhase, PreviewClock,
    PreviewPlaybackMode, PreviewSpeed, build_hitbox_mesh_3d, evaluate_combo_chain,
    project_point_to_viewport, sample_combo_chain_at, solve_move_hitbox,
};
use crate::force_wheel::{WheelDrawBuffers, WheelFontRef, WheelVertex};
use crate::gamepad::{PadFrame, button as pad_btn};
use crate::gui_colours;

// ============================================================================
// 1. Public Constants, Persistence Keys & Types
// ============================================================================

/// Default 16:9 virtual UI canvas dimensions matching `force_wheel.rs` and `redeemed_hud.rs`.
pub const COMBO_UI_W_16_9: f32 = 1280.0;
pub const COMBO_UI_H_16_9: f32 = 720.0;

/// Classic 4:3 virtual UI canvas dimensions supported with zero overlap.
pub const COMBO_UI_W_4_3: f32 = 960.0;
pub const COMBO_UI_H_4_3: f32 = 720.0;

/// Compact Rule 5 persistence schema: 20 fixed 9-byte `Image::extended` keys (`<= 21` ASCII bytes),
/// consuming `0` vanilla `KIND_NUMBER` slots and `0` vanilla `KIND_STRING` slots, with zero dynamic
/// orphan keys. Each `u8` stores:
/// - `0`: use default starter slot move for `(category, slot_index)`
/// - `1..=254`: stable deterministic catalog move ID (`MoveSpec::stable_persist_id`)
/// - `255`: explicitly cleared (`None`) slot
pub const COMBO_EXT_KEYS: [[&str; COMBO_TOTAL_SLOTS]; 4] = [
    ["PR_CMB_U0", "PR_CMB_U1", "PR_CMB_U2", "PR_CMB_U3", "PR_CMB_U4"],
    ["PR_CMB_S0", "PR_CMB_S1", "PR_CMB_S2", "PR_CMB_S3", "PR_CMB_S4"],
    ["PR_CMB_D0", "PR_CMB_D1", "PR_CMB_D2", "PR_CMB_D3", "PR_CMB_D4"],
    ["PR_CMB_B0", "PR_CMB_B1", "PR_CMB_B2", "PR_CMB_B3", "PR_CMB_B4"],
];

/// Slot byte value meaning "fall back to the default starter move for this slot".
pub const COMBO_SLOT_DEFAULT_BYTE: u8 = 0;
/// Slot byte value meaning "slot explicitly cleared to empty (`None`)".
pub const COMBO_SLOT_EMPTY_BYTE: u8 = 255;

const _: () = {
    let mut c = 0;
    while c < 4 {
        let mut s = 0;
        while s < COMBO_TOTAL_SLOTS {
            let b = COMBO_EXT_KEYS[c][s].as_bytes();
            assert!(b.len() == 9 && b.len() <= 21);
            assert!(b[0] == b'P' && b[1] == b'R' && b[2] == b'_');
            let mut k = 0;
            while k < b.len() {
                assert!(b[k] >= 0x20 && b[k] <= 0x7E);
                k += 1;
            }
            s += 1;
        }
        c += 1;
    }
};

/// Analog trigger press/release hysteresis thresholds matching `force_wheel.rs`.
const TRIGGER_PRESS_THRESHOLD: f32 = 0.35;
const TRIGGER_RELEASE_THRESHOLD: f32 = 0.20;
const STICK_NAV_DEADZONE: f32 = 0.48;
const RIGHT_STICK_DEADZONE: f32 = 0.16;

/// 2D vertex alias with exact binary parity to `force_wheel::WheelVertex` / `redeemed_hud::UiVertex`.
pub type ComboUiVertex = WheelVertex;
/// 4-layer draw batch alias (`under`, `icons`, `over`, `text`).
pub type ComboUiDrawBuffers = WheelDrawBuffers;

/// Active keyboard/gamepad navigation region inside the Combo Builder UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ComboFocusArea {
    #[default]
    MoveGrid,
    ChainStrip,
}

/// Verified retail KOTOR II UI SFX emitted by [`ComboBuilderState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComboBuilderSfx {
    Open,
    Close,
    TabSwitch,
    CursorTick,
    Assign,
    Clear,
    Save,
    Toggle,
    LockedError,
}

impl ComboBuilderSfx {
    #[inline]
    pub const fn resref(self) -> &'static str {
        match self {
            Self::Open => "gui_open",
            Self::Close => "gui_close",
            Self::TabSwitch => "gui_actscroll",
            Self::CursorTick => "gui_click",
            Self::Assign => "gui_actqueue",
            Self::Clear => "gui_click",
            Self::Save => "gui_actuse",
            Self::Toggle => "gui_click",
            Self::LockedError => "gui_error",
        }
    }
}

/// Semantic actions emitted by [`ComboBuilderState`] gamepad and mouse handlers.
#[derive(Clone, Debug, PartialEq)]
pub enum ComboBuilderAction {
    Opened,
    Closed { saved: bool },
    StyleChanged(ComboStyleCategory),
    MoveFocused { clip_id: String, unlocked: bool },
    SlotSelected(usize),
    SlotAssigned {
        category: ComboStyleCategory,
        slot_index: usize,
        clip_id: String,
    },
    SlotCleared {
        category: ComboStyleCategory,
        slot_index: usize,
    },
    MoveLocked {
        clip_id: String,
        unlock_hint: String,
    },
    HitboxOverlayToggled(bool),
    PreviewModeChanged(PreviewPlaybackMode),
    SpeedChanged(PreviewSpeed),
    PauseToggled(bool),
    SaveLoadout {
        encoded_payload: String,
    },
}

/// Per-frame output from [`ComboBuilderState::step_pad`] and mouse interaction handlers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComboBuilderStepOutput {
    pub actions: Vec<ComboBuilderAction>,
    pub sfx: Vec<ComboBuilderSfx>,
    pub consumed_input: bool,
}

// ============================================================================
// 2. Rule 5 Persistence (`ComboLoadout` + `PR_COMBO_LOADOUT`)
// ============================================================================

/// Complete saved custom combo configuration across all 4 weapon style categories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComboLoadout {
    pub active_category: ComboStyleCategory,
    pub chains: [ComboChainSpec; 4],
}

impl ComboLoadout {
    /// Builds a valid starter loadout for all 4 style tabs respecting `unlocks`.
    pub fn default_for(catalog: &MoveCatalog, unlocks: &CombatUnlockFlags) -> Self {
        Self {
            active_category: ComboStyleCategory::Unarmed,
            chains: [
                catalog.default_chain_for(ComboStyleCategory::Unarmed, unlocks),
                catalog.default_chain_for(ComboStyleCategory::SingleBlade, unlocks),
                catalog.default_chain_for(ComboStyleCategory::DualWield, unlocks),
                catalog.default_chain_for(ComboStyleCategory::DoubleBlade, unlocks),
            ],
        }
    }

    #[inline]
    pub fn chain(&self, category: ComboStyleCategory) -> &ComboChainSpec {
        &self.chains[category.index()]
    }

    #[inline]
    pub fn chain_mut(&mut self, category: ComboStyleCategory) -> &mut ComboChainSpec {
        &mut self.chains[category.index()]
    }
}

/// Encodes a [`ComboLoadout`] into a deterministic, pure 7-bit ASCII compact payload string.
///
/// Format (`v1`):
/// `v1|A=<U|S|D|B>|U=<c0>,<c1>,<c2>,<c3>,<c4>|S=...|D=...|B=...`
/// Empty slots are represented as `-`.
pub fn encode_combo_loadout(loadout: &ComboLoadout) -> String {
    let mut out = String::with_capacity(220);
    out.push_str("v1|A=");
    out.push_str(loadout.active_category.short_code());
    for cat in ComboStyleCategory::ALL {
        out.push('|');
        out.push_str(cat.short_code());
        out.push('=');
        let chain = loadout.chain(cat);
        for (idx, slot) in chain.slots.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            match slot {
                Some(clip) if is_safe_clip_token(clip) => out.push_str(&clip.to_ascii_lowercase()),
                _ => out.push('-'),
            }
        }
    }
    out
}

/// Decodes a [`ComboLoadout`] string produced by [`encode_combo_loadout`].
///
/// - Enforces pure 7-bit ASCII and a valid version tag (`v<digit>`).
/// - Forward/backward compatible: ignores unrecognized future pipe fields cleanly.
/// - Gracefully ignores unknown or mismatched-category clip IDs (leaving those slots `None`)
///   without discarding valid slots in the rest of the loadout.
pub fn decode_combo_loadout(raw: &str, catalog: &MoveCatalog) -> Option<ComboLoadout> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return None;
    }
    let mut parts = trimmed.split('|');
    let header = parts.next()?.trim();
    let ver_digits = header.strip_prefix('v').or_else(|| header.strip_prefix('V'))?;
    if ver_digits.is_empty() || !ver_digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let mut loadout = ComboLoadout {
        active_category: ComboStyleCategory::Unarmed,
        chains: [
            ComboChainSpec::empty(ComboStyleCategory::Unarmed),
            ComboChainSpec::empty(ComboStyleCategory::SingleBlade),
            ComboChainSpec::empty(ComboStyleCategory::DualWield),
            ComboChainSpec::empty(ComboStyleCategory::DoubleBlade),
        ],
    };

    let mut saw_known_field = false;
    for field in parts {
        let Some((key, val)) = field.split_once('=') else {
            continue;
        };
        let key_clean = key.trim().to_ascii_uppercase();
        let val_clean = val.trim();
        if key_clean == "A" {
            if let Some(cat) = ComboStyleCategory::from_short_code(val_clean) {
                loadout.active_category = cat;
                saw_known_field = true;
            }
            continue;
        }
        if let Some(cat) = ComboStyleCategory::from_short_code(&key_clean) {
            saw_known_field = true;
            let chain = loadout.chain_mut(cat);
            for (slot_idx, tok) in val_clean.split(',').take(COMBO_TOTAL_SLOTS).enumerate() {
                let t = tok.trim();
                if t.is_empty() || t == "-" {
                    chain.slots[slot_idx] = None;
                    continue;
                }
                if let Some(mv) = catalog.get(t)
                    && mv.category == cat
                {
                    chain.slots[slot_idx] = Some(mv.clip_id.clone());
                } else {
                    // Forward/backward resilience: unknown clip IDs are gracefully ignored.
                    chain.slots[slot_idx] = None;
                }
            }
        }
    }

    saw_known_field.then_some(loadout)
}

fn is_safe_clip_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 31
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Persists `loadout` into `GLOBALVARS.res` (`nw_globals::Image`) using strictly the 20 compact
/// fixed 9-byte `Image::extended` `KIND_NUMBER` keys (`PR_CMB_U0..4`, `PR_CMB_S0..4`,
/// `PR_CMB_D0..4`, `PR_CMB_B0..4`), consuming **0** vanilla `KIND_NUMBER` slots, **0** vanilla
/// `KIND_STRING` slots, and creating **0** orphan keys!
pub fn save_combo_loadout_to_globals(
    globals: &mut nw_globals::Image,
    loadout: &ComboLoadout,
    catalog: &MoveCatalog,
) -> bool {
    for cat in ComboStyleCategory::ALL {
        let ci = cat.index();
        let chain = loadout.chain(cat);
        for slot_idx in 0..COMBO_TOTAL_SLOTS {
            let key = COMBO_EXT_KEYS[ci][slot_idx].as_bytes();
            let code: u8 = match chain.slots[slot_idx].as_deref() {
                None => COMBO_SLOT_EMPTY_BYTE,
                Some(clip) => match catalog.get(clip) {
                    Some(mv) if mv.category == cat && (1..=254).contains(&mv.stable_persist_id) => {
                        mv.stable_persist_id
                    }
                    _ => COMBO_SLOT_EMPTY_BYTE,
                },
            };
            if nw_globals::find(globals, key).is_none()
                && nw_globals::add(globals, key, nw_globals::KIND_NUMBER).is_none()
            {
                return false;
            }
            let wrote = matches!(
                nw_globals::set_value_number(globals, key, code),
                nw_globals::Found::Index(i) if i >= nw_globals::EXTENDED_INDEX_BASE
            );
            if !wrote {
                return false;
            }
        }
    }
    true
}

/// Restores a [`ComboLoadout`] stored across the 20 compact `PR_CMB_*` `Image::extended` keys.
///
/// Returns `None` if no `PR_CMB_*` keys exist in `globals` (fresh save).
/// - Byte `0`: resolves to the default starter slot move for `(cat, slot_idx)`
/// - Byte `1..=254`: resolves via [`MoveCatalog::get_by_persist_id`] (unknown IDs gracefully become `None`)
/// - Byte `255`: explicitly cleared (`None`) slot
pub fn load_combo_loadout_from_globals(
    globals: &nw_globals::Image,
    catalog: &MoveCatalog,
) -> Option<ComboLoadout> {
    let mut found_any = false;
    let defaults = ComboLoadout::default_for(catalog, &CombatUnlockFlags::starter_default());
    let mut loadout = ComboLoadout {
        active_category: ComboStyleCategory::Unarmed,
        chains: [
            ComboChainSpec::empty(ComboStyleCategory::Unarmed),
            ComboChainSpec::empty(ComboStyleCategory::SingleBlade),
            ComboChainSpec::empty(ComboStyleCategory::DualWield),
            ComboChainSpec::empty(ComboStyleCategory::DoubleBlade),
        ],
    };

    for cat in ComboStyleCategory::ALL {
        let ci = cat.index();
        for slot_idx in 0..COMBO_TOTAL_SLOTS {
            let key = COMBO_EXT_KEYS[ci][slot_idx].as_bytes();
            let (found, val) = nw_globals::get_value_number(globals, key);
            if !matches!(found, nw_globals::Found::Index(i) if i >= nw_globals::EXTENDED_INDEX_BASE) {
                loadout.chains[ci].slots[slot_idx] = defaults.chains[ci].slots[slot_idx].clone();
                continue;
            }
            found_any = true;
            loadout.chains[ci].slots[slot_idx] = match val {
                COMBO_SLOT_DEFAULT_BYTE => defaults.chains[ci].slots[slot_idx].clone(),
                COMBO_SLOT_EMPTY_BYTE => None,
                id => catalog
                    .get_by_persist_id(cat, id)
                    .map(|mv| mv.clip_id.clone()),
            };
        }
    }

    found_any.then_some(loadout)
}

// ============================================================================
// 3. 3D Exile Preview Turntable Camera & Pose Descriptor
// ============================================================================

/// Interactive turntable orbit camera framing the 3D Exile rig inside the preview viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComboPreviewCamera {
    /// Turntable azimuth angle around actor (radians, controlled by `RS` horizontal / mouse drag).
    pub orbit_yaw_rad: f32,
    /// Elevation pitch angle above horizontal (radians, controlled by `RS` vertical / mouse drag).
    pub orbit_pitch_rad: f32,
    /// Orbit distance from actor center (meters).
    pub distance_m: f32,
    /// World-space focus point on the Exile's torso center.
    pub target: Vec3,
    pub fov_deg: f32,
}

impl Default for ComboPreviewCamera {
    fn default() -> Self {
        Self {
            orbit_yaw_rad: 0.48,
            orbit_pitch_rad: 0.24,
            distance_m: 3.05,
            target: Vec3::new(0.0, 0.20, 0.92),
            fov_deg: 46.0,
        }
    }
}

impl ComboPreviewCamera {
    /// Rotates turntable azimuth/pitch smoothly (clamping pitch so camera never flips under floor).
    pub fn rotate(&mut self, delta_yaw_rad: f32, delta_pitch_rad: f32) {
        if !self.orbit_yaw_rad.is_finite() {
            self.orbit_yaw_rad = Self::default().orbit_yaw_rad;
        }
        if !self.orbit_pitch_rad.is_finite() {
            self.orbit_pitch_rad = Self::default().orbit_pitch_rad;
        }
        if delta_yaw_rad.is_finite() {
            self.orbit_yaw_rad = (self.orbit_yaw_rad + delta_yaw_rad).rem_euclid(TAU);
        }
        if delta_pitch_rad.is_finite() {
            self.orbit_pitch_rad = (self.orbit_pitch_rad + delta_pitch_rad).clamp(-0.10, 0.78);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// World-space camera eye position on the turntable orbit sphere.
    pub fn eye_position(&self) -> Vec3 {
        let yaw = if self.orbit_yaw_rad.is_finite() { self.orbit_yaw_rad } else { 0.48 };
        let pitch = if self.orbit_pitch_rad.is_finite() {
            self.orbit_pitch_rad.clamp(-0.10, 0.78)
        } else {
            0.24
        };
        let dist = if self.distance_m.is_finite() { self.distance_m.clamp(0.8, 12.0) } else { 3.05 };
        let tgt = if self.target.is_finite() { self.target } else { Vec3::new(0.0, 0.20, 0.92) };
        let cos_p = pitch.cos();
        let sin_p = pitch.sin();
        let ang = -FRAC_PI_2 + yaw;
        Vec3::new(
            tgt.x + ang.cos() * cos_p * dist,
            tgt.y + ang.sin() * cos_p * dist,
            (tgt.z + sin_p * dist).max(0.28),
        )
    }

    /// Builds a [`crate::camera::Camera`] ready for the 3D Exile preview viewport pass.
    pub fn to_render_camera(&self) -> Camera {
        let tgt = if self.target.is_finite() { self.target } else { Vec3::new(0.0, 0.20, 0.92) };
        let mut cam = Camera::looking_at(self.eye_position(), tgt);
        cam.fov = if self.fov_deg.is_finite() { self.fov_deg.clamp(20.0, 90.0) } else { 46.0 };
        cam.near = 0.1;
        cam.far = 40.0;
        cam
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let cam = self.to_render_camera();
        let safe_aspect = if aspect.is_finite() { aspect.clamp(0.25, 4.0) } else { 1.33 };
        cam.projection(safe_aspect) * cam.view()
    }
}

/// Complete live 3D Exile animation & hitbox overlay request handed to the 3D viewport renderer.
#[derive(Clone, Debug)]
pub struct ExilePreviewPoseRequest {
    pub wield: WeaponWield,
    pub active_clip_id: String,
    pub clip_local_time_s: f32,
    pub blend_from_clip_id: Option<String>,
    pub blend_alpha_01: f32,
    pub playback_mode: PreviewPlaybackMode,
    pub active_slot_index: Option<usize>,
    pub camera: Camera,
    pub hitbox_visible: bool,
    pub hitbox_shape: HitboxPreviewShape,
    pub hitbox_mesh_3d: HitboxRenderMesh3D,
}

// ============================================================================
// 4. Parametric Non-Overlapping 2004 KOTOR II Grid Layout (16:9 & 4:3)
// ============================================================================

/// Complete screen layout geometry for the 2004 OG Xbox KOTOR II Combo Builder UI.
/// Guaranteed strictly non-overlapping at `16:9` (`1280x720`) and `4:3` (`960x720`, `800x600`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComboBuilderLayout {
    pub canvas_w: f32,
    pub canvas_h: f32,
    pub frame_rect: [f32; 4],
    pub header_rect: [f32; 4],
    pub btn_save_rect: [f32; 4],
    pub btn_back_rect: [f32; 4],
    pub tab_rects: [[f32; 4]; 4],
    pub grid_panel_rect: [f32; 4],
    pub grid_cols: usize,
    pub grid_rows: usize,
    pub grid_tile_rects: Vec<[f32; 4]>,
    pub detail_rect: [f32; 4],
    pub preview_panel_rect: [f32; 4],
    pub viewport_rect: [f32; 4],
    pub viewport_btn_mode_rect: [f32; 4],
    pub viewport_btn_hitbox_rect: [f32; 4],
    pub viewport_btn_speed_rect: [f32; 4],
    pub viewport_btn_pause_rect: [f32; 4],
    pub timeline_rect: [f32; 4],
    pub metrics_rect: [f32; 4],
    pub chain_strip_rect: [f32; 4],
    pub chain_slot_rects: [[f32; 4]; COMBO_TOTAL_SLOTS],
    pub footer_rect: [f32; 4],
}

impl ComboBuilderLayout {
    /// Computes the non-overlapping virtual UI layout.
    ///
    /// Tiny or non-finite physical windows (e.g. `320x200`, `1x1`, `NaN`) clamp cleanly into the
    /// safe virtual coordinate canvas `(layout.canvas_w, layout.canvas_h)` (`>= 640x480`), and
    /// callers should project both rendering (`draw_combo_builder`) and mouse input
    /// ([`Self::map_window_to_canvas`]) using `(layout.canvas_w, layout.canvas_h)`.
    pub fn compute(canvas_w: f32, canvas_h: f32) -> Self {
        let w = if canvas_w.is_finite() {
            canvas_w.clamp(640.0, 8192.0)
        } else {
            COMBO_UI_W_16_9
        };
        let h = if canvas_h.is_finite() {
            canvas_h.clamp(480.0, 8192.0)
        } else {
            COMBO_UI_H_16_9
        };
        let compact_h = h < 660.0;

        let mx = 16.0;
        let my = 12.0;
        let frame_rect = [mx, my, w - 2.0 * mx, h - 2.0 * my];

        let inner_x = frame_rect[0] + 10.0;
        let inner_w = frame_rect[2] - 20.0;

        // 1. Header bar (`[TITLE]` on left, `[START] SAVE` + `[B] BACK` on right)
        let header_h = if compact_h { 26.0 } else { 30.0 };
        let header_y = frame_rect[1] + 8.0;
        let header_rect = [inner_x, header_y, inner_w, header_h];

        let back_w = if w >= 1120.0 { 104.0 } else { 88.0 };
        let save_w = if w >= 1120.0 { 132.0 } else { 110.0 };
        let btn_h = header_h - 4.0;
        let btn_y = header_y + 2.0;
        let btn_back_rect = [inner_x + inner_w - back_w, btn_y, back_w, btn_h];
        let btn_save_rect = [btn_back_rect[0] - 8.0 - save_w, btn_y, save_w, btn_h];

        // 2. Top Style Tabs (`[LB] UNARMED | SINGLE BLADE | DUAL WIELD | DOUBLE BLADE [RB]`)
        let tab_h = if compact_h { 26.0 } else { 30.0 };
        let tab_y = header_y + header_h + 6.0;
        let bumper_pad = 38.0;
        let tabs_span_w = inner_w - 2.0 * bumper_pad;
        let tab_gap = 8.0;
        let tab_w = (tabs_span_w - 3.0 * tab_gap) / 4.0;
        let tab_rects = std::array::from_fn(|i| {
            [
                inner_x + bumper_pad + i as f32 * (tab_w + tab_gap),
                tab_y,
                tab_w,
                tab_h,
            ]
        });

        // 3. Footer bar + Bottom Active Combo Chain Strip (anchored to bottom of frame)
        let footer_h = if compact_h { 22.0 } else { 24.0 };
        let footer_y = frame_rect[1] + frame_rect[3] - 6.0 - footer_h;
        let footer_rect = [inner_x, footer_y, inner_w, footer_h];

        let chain_h = if compact_h { 78.0 } else { 94.0 };
        let chain_y = footer_y - 6.0 - chain_h;
        let chain_strip_rect = [inner_x, chain_y, inner_w, chain_h];

        let chain_hdr_h = if compact_h { 18.0 } else { 21.0 };
        let slot_pad_x = 10.0;
        let slot_gap = 18.0; // space for crisp `->` flow arrows
        let slot_w = (inner_w - 2.0 * slot_pad_x - (COMBO_TOTAL_SLOTS as f32 - 1.0) * slot_gap)
            / COMBO_TOTAL_SLOTS as f32;
        let slot_y = chain_y + chain_hdr_h;
        let slot_h = chain_h - chain_hdr_h - 8.0;
        let chain_slot_rects = std::array::from_fn(|i| {
            [
                inner_x + slot_pad_x + i as f32 * (slot_w + slot_gap),
                slot_y,
                slot_w,
                slot_h,
            ]
        });

        // 4. Middle split: Left 2004 Move Grid vs Right 3D Exile Preview + Timeline + Telemetry
        let mid_y = tab_y + tab_h + 8.0;
        let mid_bottom = chain_y - 8.0;
        let mid_h = (mid_bottom - mid_y).max(160.0);

        let gutter = 12.0;
        let left_w = ((inner_w - gutter) * 0.47).floor();
        let right_x = inner_x + left_w + gutter;
        let right_w = inner_w - gutter - left_w;

        let grid_panel_rect = [inner_x, mid_y, left_w, mid_h];
        let preview_panel_rect = [right_x, mid_y, right_w, mid_h];

        // 4a. Left Pane: Sub-header + 2004 Tile Grid + Bottom Move Detail / Unlock Hint Box
        let grid_hdr_h = 24.0;
        let detail_h = if compact_h { 64.0 } else { 76.0 };
        let detail_rect = [
            grid_panel_rect[0] + 8.0,
            grid_panel_rect[1] + grid_panel_rect[3] - 8.0 - detail_h,
            grid_panel_rect[2] - 16.0,
            detail_h,
        ];

        let grid_cols = if w >= 1120.0 { 3 } else { 2 };
        let grid_rows = 4usize;
        let tiles_top = grid_panel_rect[1] + grid_hdr_h + 4.0;
        let tiles_bottom = detail_rect[1] - 8.0;
        let tiles_w = grid_panel_rect[2] - 16.0;
        let tiles_h = (tiles_bottom - tiles_top).max(80.0);
        let tile_gap_x = 6.0;
        let tile_gap_y = 6.0;
        let tile_w = (tiles_w - (grid_cols as f32 - 1.0) * tile_gap_x) / grid_cols as f32;
        let tile_h = (tiles_h - (grid_rows as f32 - 1.0) * tile_gap_y) / grid_rows as f32;
        let mut grid_tile_rects = Vec::with_capacity(grid_cols * grid_rows);
        for row in 0..grid_rows {
            for col in 0..grid_cols {
                grid_tile_rects.push([
                    grid_panel_rect[0] + 8.0 + col as f32 * (tile_w + tile_gap_x),
                    tiles_top + row as f32 * (tile_h + tile_gap_y),
                    tile_w,
                    tile_h,
                ]);
            }
        }

        // 4b. Right Pane: 3D Exile Preview Viewport + Timeline Scrubber + Chain Metrics Strip
        let metrics_h = if compact_h { 40.0 } else { 46.0 };
        let timeline_h = if compact_h { 40.0 } else { 46.0 };
        let metrics_rect = [
            preview_panel_rect[0] + 8.0,
            preview_panel_rect[1] + preview_panel_rect[3] - 8.0 - metrics_h,
            preview_panel_rect[2] - 16.0,
            metrics_h,
        ];
        let timeline_rect = [
            preview_panel_rect[0] + 8.0,
            metrics_rect[1] - 8.0 - timeline_h,
            preview_panel_rect[2] - 16.0,
            timeline_h,
        ];
        let vp_top = preview_panel_rect[1] + 8.0;
        let vp_h = (timeline_rect[1] - 8.0 - vp_top).max(100.0);
        let viewport_rect = [
            preview_panel_rect[0] + 8.0,
            vp_top,
            preview_panel_rect[2] - 16.0,
            vp_h,
        ];

        // 4 non-overlapping quick-toggle pills along the top interior strip of `viewport_rect`
        let pill_gap = 6.0;
        let pill_pad = 8.0;
        let pill_y = viewport_rect[1] + 6.0;
        let pill_h = 20.0;
        let pill_w = (viewport_rect[2] - 2.0 * pill_pad - 3.0 * pill_gap) / 4.0;
        let viewport_btn_mode_rect = [viewport_rect[0] + pill_pad, pill_y, pill_w, pill_h];
        let viewport_btn_hitbox_rect = [
            viewport_btn_mode_rect[0] + pill_w + pill_gap,
            pill_y,
            pill_w,
            pill_h,
        ];
        let viewport_btn_speed_rect = [
            viewport_btn_hitbox_rect[0] + pill_w + pill_gap,
            pill_y,
            pill_w,
            pill_h,
        ];
        let viewport_btn_pause_rect = [
            viewport_btn_speed_rect[0] + pill_w + pill_gap,
            pill_y,
            pill_w,
            pill_h,
        ];

        Self {
            canvas_w: w,
            canvas_h: h,
            frame_rect,
            header_rect,
            btn_save_rect,
            btn_back_rect,
            tab_rects,
            grid_panel_rect,
            grid_cols,
            grid_rows,
            grid_tile_rects,
            detail_rect,
            preview_panel_rect,
            viewport_rect,
            viewport_btn_mode_rect,
            viewport_btn_hitbox_rect,
            viewport_btn_speed_rect,
            viewport_btn_pause_rect,
            timeline_rect,
            metrics_rect,
            chain_strip_rect,
            chain_slot_rects,
            footer_rect,
        }
    }

    pub fn widescreen_16_9() -> Self {
        Self::compute(COMBO_UI_W_16_9, COMBO_UI_H_16_9)
    }

    pub fn classic_4_3() -> Self {
        Self::compute(COMBO_UI_W_4_3, COMBO_UI_H_4_3)
    }

    #[inline]
    pub fn visible_tile_capacity(&self) -> usize {
        self.grid_cols * self.grid_rows
    }

    /// Authoritative virtual coordinate dimensions `(canvas_w, canvas_h)` for projection & rendering.
    #[inline]
    pub const fn virtual_size(&self) -> (f32, f32) {
        (self.canvas_w, self.canvas_h)
    }

    /// Maps physical window pixel coordinates `(px, py)` in `[0..window_w, 0..window_h]` cleanly
    /// into this layout's virtual canvas coordinates `(layout.canvas_w, layout.canvas_h)`.
    pub fn map_window_to_canvas(
        &self,
        px: f32,
        py: f32,
        window_w: f32,
        window_h: f32,
    ) -> Option<(f32, f32)> {
        if !px.is_finite()
            || !py.is_finite()
            || !window_w.is_finite()
            || !window_h.is_finite()
            || window_w <= 0.0
            || window_h <= 0.0
        {
            return None;
        }
        Some((
            (px / window_w) * self.canvas_w,
            (py / window_h) * self.canvas_h,
        ))
    }
}

// ============================================================================
// 5. Interactive Combo Builder UI State Machine
// ============================================================================

/// Complete interactive state for the 2004 OG Xbox KOTOR-style Custom Combo Builder screen.
#[derive(Clone, Debug)]
pub struct ComboBuilderState {
    open: bool,
    catalog: MoveCatalog,
    unlocks: CombatUnlockFlags,
    loadout: ComboLoadout,
    focus: ComboFocusArea,
    /// Index into `visible_category_moves()` currently selected in the 2004 move grid.
    selected_move_idx: usize,
    /// First visible row offset when a category has more moves than fit in the grid.
    grid_scroll_row: usize,
    /// Active combo slot index (`0..=3` Light Chain, `4` Heavy/Finisher).
    selected_slot: usize,
    /// Preview mode: single focused move vs full assembled 5-slot combo chain (`Y` toggles).
    playback_mode: PreviewPlaybackMode,
    /// Live swept hitbox overlay visibility toggle (`X` toggles when browsing moves).
    hitbox_overlay_enabled: bool,
    /// Scrubbable slow-mo / pause / frame-step preview clock.
    clock: PreviewClock,
    /// 3D Exile preview turntable camera (`RS` / mouse drag).
    camera: ComboPreviewCamera,
    /// Cached chain metrics for the currently displayed style tab (recomputed live on every edit).
    cached_metrics: ComboChainMetrics,
    /// True when the loadout has unsaved modifications since last `START` save / load.
    dirty: bool,
    /// Feedback toast/flash timers (seconds).
    status_banner: Option<(String, [f32; 4], f32)>,
    locked_flash_s: f32,
    assign_flash_slot: Option<(usize, f32)>,
    /// Previous-frame gamepad edge trackers.
    prev_buttons: u32,
    prev_hat: Option<u16>,
    prev_lt: bool,
    prev_rt: bool,
    stick_repeat_cd_s: f32,
    /// Mouse drag tracking for turntable & timeline scrubbing.
    dragging_viewport: bool,
    dragging_timeline: bool,
    last_mouse_xy: Option<(f32, f32)>,
}

impl ComboBuilderState {
    pub fn new(catalog: MoveCatalog, unlocks: CombatUnlockFlags) -> Self {
        let loadout = ComboLoadout::default_for(&catalog, &unlocks);
        let cached_metrics = evaluate_combo_chain(loadout.chain(loadout.active_category), &catalog);
        Self {
            open: false,
            catalog,
            unlocks,
            loadout,
            focus: ComboFocusArea::MoveGrid,
            selected_move_idx: 0,
            grid_scroll_row: 0,
            selected_slot: 0,
            playback_mode: PreviewPlaybackMode::SingleMove,
            hitbox_overlay_enabled: true,
            clock: PreviewClock::default(),
            camera: ComboPreviewCamera::default(),
            cached_metrics,
            dirty: false,
            status_banner: None,
            locked_flash_s: 0.0,
            assign_flash_slot: None,
            prev_buttons: 0,
            prev_hat: None,
            prev_lt: false,
            prev_rt: false,
            stick_repeat_cd_s: 0.0,
            dragging_viewport: false,
            dragging_timeline: false,
            last_mouse_xy: None,
        }
    }

    pub fn open(&mut self) -> ComboBuilderStepOutput {
        self.open = true;
        self.focus = ComboFocusArea::MoveGrid;
        self.clock.reset();
        self.clock.paused = false;
        self.recompute_chain_metrics();
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::Opened],
            sfx: vec![ComboBuilderSfx::Open],
            consumed_input: true,
        }
    }

    pub fn close(&mut self) -> ComboBuilderStepOutput {
        self.open = false;
        self.dragging_viewport = false;
        self.dragging_timeline = false;
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::Closed { saved: !self.dirty }],
            sfx: vec![ComboBuilderSfx::Close],
            consumed_input: true,
        }
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    pub fn catalog(&self) -> &MoveCatalog {
        &self.catalog
    }

    #[inline]
    pub fn unlocks(&self) -> &CombatUnlockFlags {
        &self.unlocks
    }

    pub fn set_unlocks(&mut self, unlocks: CombatUnlockFlags) {
        self.unlocks = unlocks;
    }

    #[inline]
    pub fn active_category(&self) -> ComboStyleCategory {
        self.loadout.active_category
    }

    #[inline]
    pub fn focus(&self) -> ComboFocusArea {
        self.focus
    }

    #[inline]
    pub fn set_focus(&mut self, focus: ComboFocusArea) {
        self.focus = focus;
    }

    #[inline]
    pub fn selected_move_index(&self) -> usize {
        self.selected_move_idx
    }

    #[inline]
    pub fn selected_slot(&self) -> usize {
        self.selected_slot
    }

    #[inline]
    pub fn playback_mode(&self) -> PreviewPlaybackMode {
        self.playback_mode
    }

    #[inline]
    pub fn hitbox_overlay_enabled(&self) -> bool {
        self.hitbox_overlay_enabled
    }

    #[inline]
    pub fn clock(&self) -> &PreviewClock {
        &self.clock
    }

    #[inline]
    pub fn camera(&self) -> &ComboPreviewCamera {
        &self.camera
    }

    #[inline]
    pub fn loadout(&self) -> &ComboLoadout {
        &self.loadout
    }

    #[inline]
    pub fn active_chain(&self) -> &ComboChainSpec {
        self.loadout.chain(self.loadout.active_category)
    }

    #[inline]
    pub fn active_chain_metrics(&self) -> &ComboChainMetrics {
        &self.cached_metrics
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Returns all moves belonging to the active style tab (unlocked moves first, then locked moves
    /// so players immediately browse usable strikes while still seeing locked styles + unlock hints).
    pub fn visible_category_moves(&self) -> Vec<&MoveSpec> {
        let mut list = self.catalog.moves_for_category(self.loadout.active_category);
        list.sort_by_key(|m| !self.unlocks.is_requirement_met(m.requirement));
        list
    }

    /// Currently focused move in the 2004 move grid, if any.
    pub fn focused_move(&self) -> Option<&MoveSpec> {
        let moves = self.visible_category_moves();
        if moves.is_empty() {
            return None;
        }
        moves.get(self.selected_move_idx.min(moves.len() - 1)).copied()
    }

    /// True if `mv` is unlocked under `self.unlocks`.
    #[inline]
    pub fn is_move_unlocked(&self, mv: &MoveSpec) -> bool {
        self.unlocks.is_requirement_met(mv.requirement)
    }

    /// Returns the first combo slot index (`0..5`) currently equipped with `clip_id`, if any.
    pub fn equipped_slot_for_clip(&self, clip_id: &str) -> Option<usize> {
        self.active_chain()
            .slots
            .iter()
            .position(|s| s.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(clip_id)))
    }

    /// Loads saved custom combos from `GLOBALVARS.res`, pruning any moves still locked under `self.unlocks`.
    pub fn load_from_globals(&mut self, globals: &nw_globals::Image) -> bool {
        let Some(mut loaded) = load_combo_loadout_from_globals(globals, &self.catalog) else {
            return false;
        };
        for cat in ComboStyleCategory::ALL {
            let chain = loaded.chain_mut(cat);
            for slot in &mut chain.slots {
                if let Some(clip) = slot.as_deref()
                    && let Some(mv) = self.catalog.get(clip)
                    && !self.unlocks.is_requirement_met(mv.requirement)
                {
                    *slot = None;
                }
            }
        }
        self.loadout = loaded;
        self.selected_move_idx = 0;
        self.grid_scroll_row = 0;
        self.dirty = false;
        self.recompute_chain_metrics();
        true
    }

    /// Persists the current custom combo loadout into `GLOBALVARS.res` across the 20 `PR_CMB_*` keys.
    pub fn save_to_globals(&mut self, globals: &mut nw_globals::Image) -> bool {
        let ok = save_combo_loadout_to_globals(globals, &self.loadout, &self.catalog);
        if ok {
            self.dirty = false;
            self.status_banner = Some((
                "LOADOUT SAVED (PR_CMB_*)".into(),
                rgba(gui_colours::GOLD, 1.0),
                2.4,
            ));
        }
        ok
    }

    /// Switches the active style tab (`UNARMED` / `SINGLE BLADE` / `DUAL WIELD` / `DOUBLE BLADE`).
    pub fn set_category(&mut self, category: ComboStyleCategory) -> ComboBuilderStepOutput {
        let mut out = ComboBuilderStepOutput { consumed_input: true, ..Default::default() };
        if self.loadout.active_category == category {
            return out;
        }
        self.loadout.active_category = category;
        self.selected_move_idx = 0;
        self.grid_scroll_row = 0;
        self.clock.reset();
        self.recompute_chain_metrics();
        out.actions.push(ComboBuilderAction::StyleChanged(category));
        out.sfx.push(ComboBuilderSfx::TabSwitch);
        out
    }

    /// Attempts to assign the currently focused move into `self.selected_slot`.
    /// Strictly enforces unlock gating: locked moves are rejected with their unlock hint!
    pub fn assign_focused_move_to_selected_slot(&mut self) -> ComboBuilderStepOutput {
        let mut out = ComboBuilderStepOutput { consumed_input: true, ..Default::default() };
        let Some(mv) = self.focused_move().cloned() else {
            return out;
        };
        if !self.is_move_unlocked(&mv) {
            self.locked_flash_s = 1.6;
            self.status_banner = Some((
                format!("LOCKED - {}", mv.unlock_hint),
                rgba(gui_colours::AMBER, 1.0),
                2.6,
            ));
            out.actions.push(ComboBuilderAction::MoveLocked {
                clip_id: mv.clip_id,
                unlock_hint: mv.unlock_hint,
            });
            out.sfx.push(ComboBuilderSfx::LockedError);
            return out;
        }

        let cat = self.loadout.active_category;
        let slot = self.selected_slot.min(COMBO_TOTAL_SLOTS - 1);
        self.loadout.chain_mut(cat).slots[slot] = Some(mv.clip_id.clone());
        self.dirty = true;
        self.assign_flash_slot = Some((slot, 0.70));
        self.recompute_chain_metrics();
        self.status_banner = Some((
            format!("ASSIGNED {} -> {}", mv.short_name, slot_label(slot)),
            rgba(gui_colours::HEAL_GREEN, 1.0),
            1.8,
        ));
        out.actions.push(ComboBuilderAction::SlotAssigned {
            category: cat,
            slot_index: slot,
            clip_id: mv.clip_id,
        });
        out.sfx.push(ComboBuilderSfx::Assign);
        out
    }

    /// Clears `self.selected_slot` cleanly and recomputes chain timing & metrics immediately.
    pub fn clear_selected_slot(&mut self) -> ComboBuilderStepOutput {
        let mut out = ComboBuilderStepOutput { consumed_input: true, ..Default::default() };
        let cat = self.loadout.active_category;
        let slot = self.selected_slot.min(COMBO_TOTAL_SLOTS - 1);
        if self.loadout.chain(cat).slots[slot].is_some() {
            self.loadout.chain_mut(cat).slots[slot] = None;
            self.dirty = true;
            self.recompute_chain_metrics();
            self.status_banner = Some((
                format!("CLEARED {}", slot_label(slot)),
                rgba(gui_colours::CYAN, 1.0),
                1.4,
            ));
            out.actions.push(ComboBuilderAction::SlotCleared {
                category: cat,
                slot_index: slot,
            });
            out.sfx.push(ComboBuilderSfx::Clear);
        }
        out
    }

    /// Toggles live 3D swept hitbox overlay ON/OFF (`X`).
    pub fn toggle_hitbox_overlay(&mut self) -> ComboBuilderStepOutput {
        self.hitbox_overlay_enabled = !self.hitbox_overlay_enabled;
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::HitboxOverlayToggled(
                self.hitbox_overlay_enabled,
            )],
            sfx: vec![ComboBuilderSfx::Toggle],
            consumed_input: true,
        }
    }

    /// Toggles Single Move vs Full Chain playback preview (`Y`).
    pub fn toggle_playback_mode(&mut self) -> ComboBuilderStepOutput {
        self.playback_mode = self.playback_mode.toggle();
        self.clock.reset();
        self.clock.paused = false;
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::PreviewModeChanged(self.playback_mode)],
            sfx: vec![ComboBuilderSfx::Toggle],
            consumed_input: true,
        }
    }

    /// Toggles Pause/Resume on the 3D Exile preview clock (`R3` / pause pill).
    pub fn toggle_pause(&mut self) -> ComboBuilderStepOutput {
        self.clock.toggle_pause();
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::PauseToggled(self.clock.paused)],
            sfx: vec![ComboBuilderSfx::Toggle],
            consumed_input: true,
        }
    }

    /// Steps the preview clock forward or backward by `delta_frames` at 60 Hz (pauses automatically).
    pub fn step_preview_frame(&mut self, delta_frames: i32) {
        let total = self.active_preview_duration_s();
        self.clock.step_frame(delta_frames, total);
    }

    /// Emits a `SaveLoadout` action with deterministic `PR_COMBO_LOADOUT` payload (`START`).
    pub fn trigger_save(&mut self) -> ComboBuilderStepOutput {
        let encoded_payload = encode_combo_loadout(&self.loadout);
        self.dirty = false;
        self.status_banner = Some((
            "COMBO LOADOUT SAVED".into(),
            rgba(gui_colours::GOLD, 1.0),
            2.2,
        ));
        ComboBuilderStepOutput {
            actions: vec![ComboBuilderAction::SaveLoadout { encoded_payload }],
            sfx: vec![ComboBuilderSfx::Save],
            consumed_input: true,
        }
    }

    /// Current total preview timeline duration (single move or full chain).
    pub fn active_preview_duration_s(&self) -> f32 {
        match self.playback_mode {
            PreviewPlaybackMode::FullChain if self.cached_metrics.total_duration_s > 0.01 => {
                self.cached_metrics.total_duration_s
            }
            _ => self.focused_move().map_or(0.60, |m| m.duration_s),
        }
    }

    /// Evaluates the live 3D Exile pose + swept hitbox overlay request for the current clock time.
    pub fn preview_viewport_pose(&self) -> Option<ExilePreviewPoseRequest> {
        let wield = self.loadout.active_category.to_weapon_wield();
        let camera = self.camera.to_render_camera();

        if self.playback_mode == PreviewPlaybackMode::FullChain
            && let Some(sample) = sample_combo_chain_at(
                self.active_chain(),
                &self.catalog,
                self.clock.time_s,
                Vec3::ZERO,
                0.0,
            )
        {
            let mesh = build_hitbox_mesh_3d(&sample.hitbox);
            return Some(ExilePreviewPoseRequest {
                wield,
                active_clip_id: sample.active_clip_id,
                clip_local_time_s: sample.clip_local_time_s,
                blend_from_clip_id: sample.blend_from_clip_id,
                blend_alpha_01: sample.blend_alpha_01,
                playback_mode: PreviewPlaybackMode::FullChain,
                active_slot_index: Some(sample.active_slot_index),
                camera,
                hitbox_visible: self.hitbox_overlay_enabled,
                hitbox_shape: sample.hitbox,
                hitbox_mesh_3d: mesh,
            });
        }

        let mv = self.focused_move()?;
        let shape = solve_move_hitbox(mv, self.clock.time_s, Vec3::ZERO, 0.0);
        let mesh = build_hitbox_mesh_3d(&shape);
        Some(ExilePreviewPoseRequest {
            wield,
            active_clip_id: mv.clip_id.clone(),
            clip_local_time_s: shape.clip_time_s,
            blend_from_clip_id: None,
            blend_alpha_01: 1.0,
            playback_mode: PreviewPlaybackMode::SingleMove,
            active_slot_index: None,
            camera,
            hitbox_visible: self.hitbox_overlay_enabled,
            hitbox_shape: shape,
            hitbox_mesh_3d: mesh,
        })
    }

    /// Evaluates the live `ChainPlaybackSample` if currently previewing in `FullChain` mode.
    pub fn active_chain_sample(&self) -> Option<ChainPlaybackSample> {
        if self.playback_mode != PreviewPlaybackMode::FullChain {
            return None;
        }
        sample_combo_chain_at(
            self.active_chain(),
            &self.catalog,
            self.clock.time_s,
            Vec3::ZERO,
            0.0,
        )
    }

    /// Advances the Combo Builder UI from one live gamepad [`PadFrame`] and real-time `dt_s`.
    pub fn step_pad(
        &mut self,
        frame: &PadFrame,
        dt_s: f32,
        layout: &ComboBuilderLayout,
    ) -> ComboBuilderStepOutput {
        let dt = if dt_s.is_finite() { dt_s.clamp(0.0, 0.25) } else { 0.0 };
        let mut out = ComboBuilderStepOutput::default();

        let lt_down = if self.prev_lt {
            frame.triggers.0 > TRIGGER_RELEASE_THRESHOLD
        } else {
            frame.triggers.0 > TRIGGER_PRESS_THRESHOLD
        };
        let rt_down = if self.prev_rt {
            frame.triggers.1 > TRIGGER_RELEASE_THRESHOLD
        } else {
            frame.triggers.1 > TRIGGER_PRESS_THRESHOLD
        };

        if !self.open {
            self.prev_buttons = frame.buttons;
            self.prev_hat = frame.hat;
            self.prev_lt = lt_down;
            self.prev_rt = rt_down;
            return out;
        }

        out.consumed_input = true;
        self.tick_timers(dt);

        // Advance preview animation clock
        let total_dur = self.active_preview_duration_s();
        self.clock.advance(dt, total_dur);

        let prev_buttons = self.prev_buttons;
        let just_pressed = |bit: u32| -> bool {
            frame.pressed(bit) && ((prev_buttons >> bit) & 1 == 0)
        };

        // 1. Right Stick rotates the 3D Exile preview turntable smoothly
        let rx_raw = if frame.right.0.is_finite() { frame.right.0 } else { 0.0 };
        let ry_raw = if frame.right.1.is_finite() { frame.right.1 } else { 0.0 };
        let rx = if rx_raw.abs() >= RIGHT_STICK_DEADZONE { rx_raw } else { 0.0 };
        let ry = if ry_raw.abs() >= RIGHT_STICK_DEADZONE { ry_raw } else { 0.0 };
        if rx != 0.0 || ry != 0.0 {
            self.camera.rotate(rx * 2.35 * dt, ry * 1.40 * dt);
        }

        // 2. LB / RB switch top Style Tabs
        if just_pressed(pad_btn::LEFT_SHOULDER) {
            let next = self.loadout.active_category.prev();
            merge_output(&mut out, self.set_category(next));
        } else if just_pressed(pad_btn::RIGHT_SHOULDER) {
            let next = self.loadout.active_category.next();
            merge_output(&mut out, self.set_category(next));
        }

        // 3. LT / RT adjust slow-mo speed (or step -1/+1 frame when paused!)
        let lt_just = lt_down && !self.prev_lt;
        let rt_just = rt_down && !self.prev_rt;
        if lt_just {
            if self.clock.paused {
                self.step_preview_frame(-1);
                out.sfx.push(ComboBuilderSfx::CursorTick);
            } else {
                let next_spd = self.clock.speed.slower();
                if next_spd != self.clock.speed {
                    self.clock.speed = next_spd;
                    out.actions.push(ComboBuilderAction::SpeedChanged(next_spd));
                    out.sfx.push(ComboBuilderSfx::Toggle);
                }
            }
        } else if rt_just {
            if self.clock.paused {
                self.step_preview_frame(1);
                out.sfx.push(ComboBuilderSfx::CursorTick);
            } else {
                let next_spd = self.clock.speed.faster();
                if next_spd != self.clock.speed {
                    self.clock.speed = next_spd;
                    out.actions.push(ComboBuilderAction::SpeedChanged(next_spd));
                    out.sfx.push(ComboBuilderSfx::Toggle);
                }
            }
        }

        // 4. R3 toggles Pause/Resume
        if just_pressed(pad_btn::RIGHT_STICK) {
            merge_output(&mut out, self.toggle_pause());
        }

        // 5. D-Pad + Left Stick navigation across Move Grid and Bottom Combo Chain Strip
        let mut dir_dx = 0i32;
        let mut dir_dy = 0i32;
        let hat_changed = frame.hat != self.prev_hat;
        if hat_changed && let Some(h) = frame.hat {
            match h {
                0 => dir_dy = -1,
                90 => dir_dx = 1,
                180 => dir_dy = 1,
                270 => dir_dx = -1,
                _ => {}
            }
        } else if self.stick_repeat_cd_s <= 0.0 {
            let lx = if frame.left.0.is_finite() { frame.left.0 } else { 0.0 };
            let ly = if frame.left.1.is_finite() { frame.left.1 } else { 0.0 };
            if lx.abs() >= STICK_NAV_DEADZONE || ly.abs() >= STICK_NAV_DEADZONE {
                if lx.abs() >= ly.abs() {
                    dir_dx = if lx > 0.0 { 1 } else { -1 };
                } else {
                    dir_dy = if ly > 0.0 { -1 } else { 1 };
                }
                self.stick_repeat_cd_s = 0.18;
            }
        }
        if dir_dx != 0 || dir_dy != 0 {
            self.apply_directional_nav(dir_dx, dir_dy, layout, &mut out);
        }

        // 6. Face buttons: A assign, X toggle hitbox (in Grid) / clear or test chain (in Strip), Y mode, START save, B back
        if just_pressed(pad_btn::Y) {
            merge_output(&mut out, self.toggle_playback_mode());
        }
        if just_pressed(pad_btn::X) {
            match self.focus {
                ComboFocusArea::MoveGrid => {
                    merge_output(&mut out, self.toggle_hitbox_overlay());
                }
                ComboFocusArea::ChainStrip => {
                    let cat = self.loadout.active_category;
                    if self.loadout.chain(cat).slots[self.selected_slot].is_some() {
                        merge_output(&mut out, self.clear_selected_slot());
                    } else {
                        self.playback_mode = PreviewPlaybackMode::FullChain;
                        self.clock.reset();
                        self.clock.paused = false;
                        out.actions.push(ComboBuilderAction::PreviewModeChanged(
                            PreviewPlaybackMode::FullChain,
                        ));
                        out.sfx.push(ComboBuilderSfx::Toggle);
                    }
                }
            }
        }
        if just_pressed(pad_btn::A) {
            match self.focus {
                ComboFocusArea::MoveGrid => {
                    merge_output(&mut out, self.assign_focused_move_to_selected_slot());
                }
                ComboFocusArea::ChainStrip => {
                    self.focus = ComboFocusArea::MoveGrid;
                    out.sfx.push(ComboBuilderSfx::CursorTick);
                }
            }
        }
        if just_pressed(pad_btn::START) {
            merge_output(&mut out, self.trigger_save());
        }
        if just_pressed(pad_btn::B) {
            merge_output(&mut out, self.close());
        }

        self.prev_buttons = frame.buttons;
        self.prev_hat = frame.hat;
        self.prev_lt = lt_down;
        self.prev_rt = rt_down;
        out
    }

    /// Handles mouse click `(vx, vy)` inside the `layout` virtual canvas.
    pub fn handle_mouse_click(
        &mut self,
        vx: f32,
        vy: f32,
        right_button: bool,
        layout: &ComboBuilderLayout,
    ) -> ComboBuilderStepOutput {
        let mut out = ComboBuilderStepOutput::default();
        if !self.open || !vx.is_finite() || !vy.is_finite() {
            return out;
        }
        out.consumed_input = true;

        // Top action buttons
        if rect_contains(layout.btn_save_rect, vx, vy) {
            return self.trigger_save();
        }
        if rect_contains(layout.btn_back_rect, vx, vy) {
            return self.close();
        }

        // Style Tabs
        for (idx, rect) in layout.tab_rects.iter().enumerate() {
            if rect_contains(*rect, vx, vy)
                && let Some(cat) = ComboStyleCategory::from_index(idx)
            {
                return self.set_category(cat);
            }
        }

        // Viewport quick-toggle pills
        if rect_contains(layout.viewport_btn_mode_rect, vx, vy) {
            return self.toggle_playback_mode();
        }
        if rect_contains(layout.viewport_btn_hitbox_rect, vx, vy) {
            return self.toggle_hitbox_overlay();
        }
        if rect_contains(layout.viewport_btn_speed_rect, vx, vy) {
            self.clock.speed = self.clock.speed.cycle();
            out.actions.push(ComboBuilderAction::SpeedChanged(self.clock.speed));
            out.sfx.push(ComboBuilderSfx::Toggle);
            return out;
        }
        if rect_contains(layout.viewport_btn_pause_rect, vx, vy) {
            return self.toggle_pause();
        }

        // Timeline direct scrubbing
        if rect_contains(layout.timeline_rect, vx, vy) {
            self.dragging_timeline = true;
            let bar_x = layout.timeline_rect[0] + 10.0;
            let bar_w = (layout.timeline_rect[2] - 20.0).max(1.0);
            let u = ((vx - bar_x) / bar_w).clamp(0.0, 1.0);
            let dur = self.active_preview_duration_s();
            self.clock.scrub_normalized(u, dur);
            self.clock.paused = true;
            out.sfx.push(ComboBuilderSfx::CursorTick);
            return out;
        }

        // Viewport drag start
        if rect_contains(layout.viewport_rect, vx, vy) {
            self.dragging_viewport = true;
            self.last_mouse_xy = Some((vx, vy));
            return out;
        }

        // 2004 Move Grid tiles
        let start_idx = self.grid_scroll_row * layout.grid_cols;
        let hit_move: Option<(usize, String, bool)> = {
            let moves = self.visible_category_moves();
            layout
                .grid_tile_rects
                .iter()
                .enumerate()
                .find_map(|(tile_i, rect)| {
                    let move_idx = start_idx + tile_i;
                    if move_idx < moves.len() && rect_contains(*rect, vx, vy) {
                        let mv = moves[move_idx];
                        Some((move_idx, mv.clip_id.clone(), self.is_move_unlocked(mv)))
                    } else {
                        None
                    }
                })
        };
        if let Some((move_idx, clip_id, unlocked)) = hit_move {
            self.focus = ComboFocusArea::MoveGrid;
            let already_selected = self.selected_move_idx == move_idx;
            self.selected_move_idx = move_idx;
            if already_selected {
                return self.assign_focused_move_to_selected_slot();
            }
            self.clock.reset();
            out.actions.push(ComboBuilderAction::MoveFocused { clip_id, unlocked });
            out.sfx.push(ComboBuilderSfx::CursorTick);
            return out;
        }

        // Bottom 5-Slot Active Combo Chain Strip
        for (slot_idx, rect) in layout.chain_slot_rects.iter().enumerate() {
            if rect_contains(*rect, vx, vy) {
                self.focus = ComboFocusArea::ChainStrip;
                self.selected_slot = slot_idx;
                if right_button {
                    return self.clear_selected_slot();
                }
                out.actions.push(ComboBuilderAction::SlotSelected(slot_idx));
                out.sfx.push(ComboBuilderSfx::CursorTick);
                return out;
            }
        }

        out
    }

    /// Handles mouse pointer motion `(vx, vy)` for turntable drag and timeline scrubbing.
    pub fn handle_mouse_move(&mut self, vx: f32, vy: f32, mouse_down: bool, layout: &ComboBuilderLayout) {
        if !self.open || !vx.is_finite() || !vy.is_finite() {
            return;
        }
        if !mouse_down {
            self.dragging_viewport = false;
            self.dragging_timeline = false;
            self.last_mouse_xy = Some((vx, vy));
            return;
        }
        if self.dragging_timeline {
            let bar_x = layout.timeline_rect[0] + 10.0;
            let bar_w = (layout.timeline_rect[2] - 20.0).max(1.0);
            let u = ((vx - bar_x) / bar_w).clamp(0.0, 1.0);
            let dur = self.active_preview_duration_s();
            self.clock.scrub_normalized(u, dur);
        } else if self.dragging_viewport
            && let Some((px, py)) = self.last_mouse_xy
            && px.is_finite()
            && py.is_finite()
        {
            let dx = vx - px;
            let dy = vy - py;
            self.camera.rotate(dx * 0.012, dy * 0.008);
        }
        self.last_mouse_xy = Some((vx, vy));
    }

    fn apply_directional_nav(
        &mut self,
        dx: i32,
        dy: i32,
        layout: &ComboBuilderLayout,
        out: &mut ComboBuilderStepOutput,
    ) {
        match self.focus {
            ComboFocusArea::MoveGrid => {
                let moves_len = self.visible_category_moves().len();
                if moves_len == 0 {
                    if dy > 0 {
                        self.focus = ComboFocusArea::ChainStrip;
                        out.actions.push(ComboBuilderAction::SlotSelected(self.selected_slot));
                        out.sfx.push(ComboBuilderSfx::CursorTick);
                    }
                    return;
                }
                let cols = layout.grid_cols.max(1);
                let cur = self.selected_move_idx.min(moves_len - 1);
                let row = cur / cols;
                let col = cur % cols;
                let total_rows = moves_len.div_ceil(cols);

                if dy > 0 && row + 1 >= total_rows {
                    // Stepping down off the bottom row of the Move Grid enters the Combo Chain Strip!
                    self.focus = ComboFocusArea::ChainStrip;
                    out.actions.push(ComboBuilderAction::SlotSelected(self.selected_slot));
                    out.sfx.push(ComboBuilderSfx::CursorTick);
                    return;
                }

                let mut next = cur;
                if dx > 0 && cur + 1 < moves_len {
                    next = cur + 1;
                } else if dx < 0 && cur > 0 {
                    next = cur - 1;
                } else if dy > 0 {
                    next = ((row + 1) * cols + col).min(moves_len - 1);
                } else if dy < 0 && row > 0 {
                    next = (row - 1) * cols + col;
                }

                if next != cur {
                    self.selected_move_idx = next;
                    self.ensure_selected_move_visible(layout);
                    if self.playback_mode == PreviewPlaybackMode::SingleMove {
                        self.clock.reset();
                    }
                    let focused_info = {
                        let moves = self.visible_category_moves();
                        let mv = moves[next];
                        (mv.clip_id.clone(), self.is_move_unlocked(mv))
                    };
                    out.actions.push(ComboBuilderAction::MoveFocused {
                        clip_id: focused_info.0,
                        unlocked: focused_info.1,
                    });
                    out.sfx.push(ComboBuilderSfx::CursorTick);
                }
            }
            ComboFocusArea::ChainStrip => {
                if dy < 0 {
                    self.focus = ComboFocusArea::MoveGrid;
                    out.sfx.push(ComboBuilderSfx::CursorTick);
                    return;
                }
                if dx != 0 {
                    let next = (self.selected_slot as i32 + dx).rem_euclid(COMBO_TOTAL_SLOTS as i32)
                        as usize;
                    if next != self.selected_slot {
                        self.selected_slot = next;
                        out.actions.push(ComboBuilderAction::SlotSelected(next));
                        out.sfx.push(ComboBuilderSfx::CursorTick);
                    }
                }
            }
        }
    }

    fn ensure_selected_move_visible(&mut self, layout: &ComboBuilderLayout) {
        let cols = layout.grid_cols.max(1);
        let sel_row = self.selected_move_idx / cols;
        if sel_row < self.grid_scroll_row {
            self.grid_scroll_row = sel_row;
        } else if sel_row >= self.grid_scroll_row + layout.grid_rows {
            self.grid_scroll_row = sel_row + 1 - layout.grid_rows;
        }
    }

    fn recompute_chain_metrics(&mut self) {
        let chain = self.loadout.chain(self.loadout.active_category);
        self.cached_metrics = evaluate_combo_chain(chain, &self.catalog);
    }

    fn tick_timers(&mut self, dt: f32) {
        if self.stick_repeat_cd_s > 0.0 {
            self.stick_repeat_cd_s = (self.stick_repeat_cd_s - dt).max(0.0);
        }
        if self.locked_flash_s > 0.0 {
            self.locked_flash_s = (self.locked_flash_s - dt).max(0.0);
        }
        if let Some((_, ref mut rem)) = self.assign_flash_slot {
            *rem -= dt;
            if *rem <= 0.0 {
                self.assign_flash_slot = None;
            }
        }
        if let Some((_, _, ref mut rem)) = self.status_banner {
            *rem -= dt;
            if *rem <= 0.0 {
                self.status_banner = None;
            }
        }
    }
}

fn merge_output(dst: &mut ComboBuilderStepOutput, src: ComboBuilderStepOutput) {
    dst.actions.extend(src.actions);
    dst.sfx.extend(src.sfx);
    dst.consumed_input |= src.consumed_input;
}

fn slot_label(slot_idx: usize) -> &'static str {
    match slot_idx {
        0 => "SLOT 1 (L1)",
        1 => "SLOT 2 (L2)",
        2 => "SLOT 3 (L3)",
        3 => "SLOT 4 (L4)",
        _ => "SLOT 5 (HVY)",
    }
}

// ============================================================================
// 6. Authentic 2004 OG Xbox KOTOR II Chamfered Teal/Amber Renderer
// ============================================================================

#[inline]
fn rgba(rgb: [f32; 3], a: f32) -> [f32; 4] {
    [rgb[0], rgb[1], rgb[2], a]
}

/// Renders the complete 2004 OG Xbox KOTOR-style Custom Combo Builder screen into `out`,
/// including chamfered teal/amber frames, style tabs, move grid with lock hints, live 3D
/// turntable Exile preview + swept hitbox volume projection, segmented phase timeline scrubber,
/// chain telemetry strip, and 5-slot active combo strip.
pub fn draw_combo_builder(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    if !state.is_open() {
        return;
    }

    // Authentic 2004 OG Xbox KOTOR II palette anchored to `gui_colours.rs`!
    let bg_backdrop = [0.012, 0.040, 0.046, 0.94];
    let panel_bg = [
        gui_colours::DARK[0] * 0.42,
        gui_colours::DARK[1] * 0.40,
        gui_colours::DARK[2] * 0.48,
        0.92,
    ];
    let tile_bg = [0.016, 0.072, 0.068, 0.94];
    let tile_locked_bg = [0.032, 0.044, 0.044, 0.88];
    let teal_border = rgba(gui_colours::NORMAL, 0.90);
    let teal_dim = rgba(gui_colours::DARK, 0.92);
    let gold_hi = rgba(gui_colours::GOLD, 1.0);
    let amber_hi = rgba(gui_colours::AMBER, 1.0);
    let cyan_hi = rgba(gui_colours::CYAN, 1.0);
    let grey_locked = rgba(gui_colours::GREY, 0.95);
    let text_hi = rgba(gui_colours::WHITE, 0.98);
    let text_mid = rgba(gui_colours::HIGHLIGHT, 0.95);
    let green_hi = rgba(gui_colours::HEAL_GREEN, 0.96);

    // 1. Fullscreen backdrop & outer 2004 KOTOR II chamfered frame
    push_rect(&mut out.under, [0.0, 0.0, layout.canvas_w, layout.canvas_h], bg_backdrop);
    push_chamfered_rect(&mut out.under, layout.frame_rect, 10.0, [0.014, 0.056, 0.054, 0.96]);
    push_chamfered_border(&mut out.over, layout.frame_rect, 10.0, 2.0, teal_border);
    let inner_frame = [
        layout.frame_rect[0] + 4.0,
        layout.frame_rect[1] + 4.0,
        layout.frame_rect[2] - 8.0,
        layout.frame_rect[3] - 8.0,
    ];
    push_chamfered_border(&mut out.over, inner_frame, 8.0, 0.9, teal_dim);

    // 2. Top Header Bar + Save/Back buttons
    push_chamfered_rect(&mut out.under, layout.header_rect, 4.0, panel_bg);
    push_chamfered_border(&mut out.over, layout.header_rect, 4.0, 1.1, teal_dim);
    let title_max_w = (layout.btn_save_rect[0] - layout.header_rect[0] - 18.0).max(40.0);
    let hdr_title = truncate_text(
        font,
        "COMBO BUILDER // COMBAT CHOREOGRAPHY",
        12.0,
        0.35,
        title_max_w,
    );
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &hdr_title,
        layout.header_rect[0] + 10.0,
        layout.header_rect[1] + 8.0,
        12.0,
        gold_hi,
        0.35,
    );

    if let Some((ref msg, col, _)) = state.status_banner {
        let title_end = layout.header_rect[0] + 16.0 + measure_text(font, &hdr_title, 12.0, 0.35);
        let max_x = layout.btn_save_rect[0] - 10.0;
        let avail_w = max_x - title_end;
        if avail_w > 48.0 {
            let banner_fit = truncate_text(font, msg, 9.4, 0.22, avail_w);
            let mw = measure_text(font, &banner_fit, 9.4, 0.22);
            draw_text(
                &mut out.text,
                &mut out.over,
                font,
                &banner_fit,
                (max_x - mw).max(title_end),
                layout.header_rect[1] + 10.0,
                9.4,
                col,
                0.22,
            );
        }
    }

    let save_border = if state.dirty { amber_hi } else { teal_border };
    push_chamfered_rect(&mut out.under, layout.btn_save_rect, 4.0, [0.04, 0.14, 0.12, 0.95]);
    push_chamfered_border(&mut out.over, layout.btn_save_rect, 4.0, 1.4, save_border);
    let save_lbl = if state.dirty { "[START] SAVE*" } else { "[START] SAVE" };
    draw_centered_text(out, font, save_lbl, layout.btn_save_rect, 9.4, if state.dirty { gold_hi } else { cyan_hi });

    push_chamfered_rect(&mut out.under, layout.btn_back_rect, 4.0, [0.04, 0.12, 0.12, 0.95]);
    push_chamfered_border(&mut out.over, layout.btn_back_rect, 4.0, 1.2, teal_border);
    draw_centered_text(out, font, "[B] BACK", layout.btn_back_rect, 9.4, text_mid);

    // 3. Top Style Tabs (`[LB] UNARMED | SINGLE BLADE | DUAL WIELD | DOUBLE BLADE [RB]`)
    let lb_x = layout.tab_rects[0][0] - 32.0;
    let tab_cy = layout.tab_rects[0][1] + layout.tab_rects[0][3] * 0.5;
    draw_text(&mut out.text, &mut out.over, font, "[LB]", lb_x, tab_cy - 5.0, 9.2, gold_hi, 0.15);
    let rb_x = layout.tab_rects[3][0] + layout.tab_rects[3][2] + 8.0;
    draw_text(&mut out.text, &mut out.over, font, "[RB]", rb_x, tab_cy - 5.0, 9.2, gold_hi, 0.15);

    for (idx, cat) in ComboStyleCategory::ALL.iter().enumerate() {
        let r = layout.tab_rects[idx];
        let active = state.active_category() == *cat;
        let fill = if active {
            [0.055, 0.24, 0.21, 0.96]
        } else {
            [0.018, 0.068, 0.066, 0.90]
        };
        let border = if active { gold_hi } else { teal_border };
        push_chamfered_rect(&mut out.under, r, 5.0, fill);
        push_chamfered_border(&mut out.over, r, 5.0, if active { 1.7 } else { 1.0 }, border);
        if active {
            push_rect(&mut out.over, [r[0] + 10.0, r[1] + r[3] - 3.0, r[2] - 20.0, 2.5], amber_hi);
        }
        draw_centered_text(out, font, cat.label(), r, 10.4, if active { text_hi } else { text_mid });
    }

    // 4. Left Pane: 2004 Combat Move Grid + Detail / Unlock Hint Card
    let grid_active = state.focus == ComboFocusArea::MoveGrid;
    push_chamfered_rect(&mut out.under, layout.grid_panel_rect, 6.0, panel_bg);
    push_chamfered_border(
        &mut out.over,
        layout.grid_panel_rect,
        6.0,
        if grid_active { 1.6 } else { 1.0 },
        if grid_active { teal_border } else { teal_dim },
    );

    let moves = state.visible_category_moves();
    let unlocked_count = moves.iter().filter(|m| state.is_move_unlocked(m)).count();
    let grid_hdr = truncate_text(
        font,
        &format!(
            "{} MOVES ({} UNLOCKED / {})",
            state.active_category().label(),
            unlocked_count,
            moves.len()
        ),
        9.4,
        0.22,
        (layout.grid_panel_rect[2] - 20.0).max(40.0),
    );
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &grid_hdr,
        layout.grid_panel_rect[0] + 10.0,
        layout.grid_panel_rect[1] + 7.0,
        9.4,
        cyan_hi,
        0.22,
    );

    let start_idx = state.grid_scroll_row * layout.grid_cols;
    for (tile_i, &r) in layout.grid_tile_rects.iter().enumerate() {
        let move_idx = start_idx + tile_i;
        let Some(mv) = moves.get(move_idx).copied() else {
            push_chamfered_rect(&mut out.under, r, 4.0, [0.012, 0.036, 0.038, 0.55]);
            push_chamfered_border(&mut out.over, r, 4.0, 0.8, [0.06, 0.18, 0.16, 0.50]);
            continue;
        };
        let unlocked = state.is_move_unlocked(mv);
        let selected = move_idx == state.selected_move_idx;
        let equipped_slot = state.equipped_slot_for_clip(&mv.clip_id);

        let bg = if !unlocked {
            tile_locked_bg
        } else if selected && grid_active {
            [0.08, 0.30, 0.25, 0.96]
        } else if equipped_slot.is_some() {
            [0.035, 0.17, 0.15, 0.94]
        } else {
            tile_bg
        };
        let border = if selected && grid_active {
            if unlocked { gold_hi } else { amber_hi }
        } else if !unlocked {
            grey_locked
        } else if equipped_slot.is_some() {
            cyan_hi
        } else {
            teal_dim
        };

        push_chamfered_rect(&mut out.under, r, 4.0, bg);
        push_chamfered_border(&mut out.over, r, 4.0, if selected { 1.7 } else { 1.0 }, border);

        let name_col = if !unlocked {
            grey_locked
        } else if selected {
            text_hi
        } else {
            text_mid
        };
        let title = truncate_text(font, &mv.short_name, 9.6, 0.18, r[2] - 14.0);
        draw_text(&mut out.text, &mut out.over, font, &title, r[0] + 7.0, r[1] + 7.0, 9.6, name_col, 0.18);

        let badge = format!("{:.2}X | {}F", mv.damage_mult, mv.total_frames_60hz());
        draw_text(
            &mut out.text,
            &mut out.over,
            font,
            &badge,
            r[0] + 7.0,
            r[1] + 24.0,
            8.4,
            if unlocked { cyan_hi } else { grey_locked },
            0.14,
        );

        let status_txt = if !unlocked {
            "LOCKED".to_string()
        } else if let Some(sidx) = equipped_slot {
            if sidx == COMBO_HEAVY_SLOT {
                "[EQ: HVY]".to_string()
            } else {
                format!("[EQ: L{}]", sidx + 1)
            }
        } else if mv.flags.is_heavy {
            "HEAVY".to_string()
        } else {
            "LIGHT".to_string()
        };
        let scol = if !unlocked {
            amber_hi
        } else if equipped_slot.is_some() {
            green_hi
        } else if mv.flags.is_heavy {
            gold_hi
        } else {
            text_mid
        };
        draw_text(
            &mut out.text,
            &mut out.over,
            font,
            &status_txt,
            r[0] + 7.0,
            r[1] + r[3] - 15.0,
            8.2,
            scol,
            0.14,
        );
    }

    // Move Detail / Unlock Hint Box inside Left Pane
    draw_move_detail_box(state, layout, font, out);

    // 5. Right Pane: 3D Exile Preview Viewport + Live Hitbox Overlay + Timeline + Metrics
    push_chamfered_rect(&mut out.under, layout.preview_panel_rect, 6.0, panel_bg);
    push_chamfered_border(&mut out.over, layout.preview_panel_rect, 6.0, 1.2, teal_border);

    let pose_req = state.preview_viewport_pose();
    draw_preview_viewport(state, layout, pose_req.as_ref(), font, out);
    draw_timeline_scrubber(state, layout, pose_req.as_ref(), font, out);
    draw_chain_metrics_strip(state, layout, font, out);

    // 6. Bottom Active Combo Chain Strip (Slots 1..4 Light + Slot 5 Heavy/Finisher)
    draw_combo_chain_strip(state, layout, pose_req.as_ref(), font, out);

    // 7. Bottom Footer Controller / Mouse Legend
    push_chamfered_rect(&mut out.under, layout.footer_rect, 3.0, [0.012, 0.044, 0.046, 0.94]);
    push_chamfered_border(&mut out.over, layout.footer_rect, 3.0, 0.8, teal_dim);
    let footer = if layout.canvas_w >= 1120.0 {
        "[A] ASSIGN  [X] HITBOX/CLEAR  [Y] CHAIN/SINGLE  [LB/RB] STYLE  [LT/RT] SPEED  [RS] ROTATE  [START] SAVE  [B] BACK"
    } else {
        "[A] ASSIGN  [X] HITBOX/CLR  [Y] MODE  [LB/RB] TAB  [LT/RT] SPD  [RS] TURN  [START] SAVE  [B] BACK"
    };
    draw_centered_text(out, font, footer, layout.footer_rect, 8.4, text_mid);
}

fn draw_move_detail_box(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    let r = layout.detail_rect;
    let focused = state.focused_move();
    let unlocked = focused.is_some_and(|m| state.is_move_unlocked(m));
    let border = if !unlocked && focused.is_some() {
        rgba(gui_colours::AMBER, 1.0)
    } else {
        rgba(gui_colours::NORMAL, 0.88)
    };
    push_chamfered_rect(&mut out.under, r, 4.0, [0.014, 0.048, 0.050, 0.95]);
    push_chamfered_border(&mut out.over, r, 4.0, 1.2, border);

    let Some(mv) = focused else {
        draw_centered_text(out, font, "NO MOVES IN STYLE", r, 9.6, rgba(gui_colours::GREY, 1.0));
        return;
    };

    let head = format!("{}  //  {}", mv.display_name.to_ascii_uppercase(), mv.sub_style_label.to_ascii_uppercase());
    let head_fit = truncate_text(font, &head, 9.6, 0.20, r[2] - 16.0);
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &head_fit,
        r[0] + 8.0,
        r[1] + 7.0,
        9.6,
        if unlocked { rgba(gui_colours::GOLD, 1.0) } else { rgba(gui_colours::AMBER, 1.0) },
        0.20,
    );

    let specs = format!(
        "REACH {:.2}M | ARC {:.0} DEG | {} | {:.2}X DMG | {} STAM",
        mv.reach_m,
        mv.sweep_arc_deg,
        mv.height_band.label(),
        mv.damage_mult,
        mv.stamina_cost.round() as i32
    );
    let specs_fit = truncate_text(font, &specs, 8.4, 0.14, r[2] - 16.0);
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &specs_fit,
        r[0] + 8.0,
        r[1] + 25.0,
        8.4,
        rgba(gui_colours::CYAN, 0.96),
        0.14,
    );

    let line3 = if unlocked {
        format!("TAGS: {}  |  CLIP: {}", mv.flags.badge_summary(), mv.clip_id.to_ascii_uppercase())
    } else {
        mv.unlock_hint.to_ascii_uppercase()
    };
    let line3_fit = truncate_text(font, &line3, 8.6, 0.16, r[2] - 16.0);
    let line3_col = if unlocked {
        rgba(gui_colours::HIGHLIGHT, 0.95)
    } else if state.locked_flash_s > 0.05 {
        rgba(gui_colours::RED, 1.0)
    } else {
        rgba(gui_colours::AMBER, 0.98)
    };
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &line3_fit,
        r[0] + 8.0,
        r[1] + r[3] - 18.0,
        8.6,
        line3_col,
        0.16,
    );
}

fn draw_preview_viewport(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    pose_req: Option<&ExilePreviewPoseRequest>,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    let vp = layout.viewport_rect;
    push_chamfered_rect(&mut out.under, vp, 5.0, [0.008, 0.028, 0.036, 0.98]);
    push_chamfered_border(&mut out.over, vp, 5.0, 1.3, rgba(gui_colours::NORMAL, 0.92));

    let aspect = (vp[2] / vp[3].max(1.0)).max(0.5);
    let view_proj = state.camera.view_projection(aspect);

    // 1. 3D Holo Turntable Floor Grid + Reach Reference Rings (0.8m & 1.3m)
    let grid_col = [0.10, 0.44, 0.42, 0.36];
    for step in -3..=3 {
        let f = step as f32 * 0.45;
        draw_3d_line_clipped(out, Vec3::new(f, -1.35, 0.0), Vec3::new(f, 1.35, 0.0), view_proj, vp, 1.0, grid_col);
        draw_3d_line_clipped(out, Vec3::new(-1.35, f, 0.0), Vec3::new(1.35, f, 0.0), view_proj, vp, 1.0, grid_col);
    }
    for (ring_r, alpha) in [(0.85f32, 0.48f32), (1.30f32, 0.40f32)] {
        let segs = 28usize;
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * TAU;
            draw_3d_line_clipped(
                out,
                Vec3::new(a0.cos() * ring_r, a0.sin() * ring_r, 0.01),
                Vec3::new(a1.cos() * ring_r, a1.sin() * ring_r, 0.01),
                view_proj,
                vp,
                1.1,
                [0.16, 0.72, 0.64, alpha],
            );
        }
    }

    // 2. Projected 3D Exile Mannequin Silhouette + Live Swept Hitbox Overlay
    if let Some(req) = pose_req {
        let root_xy = Vec3::new(
            req.hitbox_shape.sweep_wedges.first().map_or(0.0, |w| w.center.x),
            req.hitbox_shape.sweep_wedges.first().map_or(0.0, |w| w.center.y),
            0.0,
        );
        draw_projected_exile_rig(out, root_xy, &req.hitbox_shape, view_proj, vp);

        if req.hitbox_visible {
            // Translucent swept ribbon triangles projected into viewport
            for tri in req.hitbox_mesh_3d.ribbon_triangles.chunks_exact(3) {
                if let (Some(p0), Some(p1), Some(p2)) = (
                    project_point_to_viewport(Vec3::from(tri[0].pos), view_proj, vp),
                    project_point_to_viewport(Vec3::from(tri[1].pos), view_proj, vp),
                    project_point_to_viewport(Vec3::from(tri[2].pos), view_proj, vp),
                ) && rect_contains(vp, p0[0], p0[1])
                    && rect_contains(vp, p1[0], p1[1])
                    && rect_contains(vp, p2[0], p2[1])
                {
                    push_tri(&mut out.over, (p0[0], p0[1]), (p1[0], p1[1]), (p2[0], p2[1]), tri[0].color);
                }
            }
            // Crisp wireframe hitbox lines projected into viewport
            for seg in req.hitbox_mesh_3d.wireframe_lines.chunks_exact(2) {
                draw_3d_line_clipped(
                    out,
                    Vec3::from(seg[0].pos),
                    Vec3::from(seg[1].pos),
                    view_proj,
                    vp,
                    1.5,
                    seg[0].color,
                );
            }
        }

        // Bottom viewport telemetry HUD (Phase badge + Reach / Arc / Band readout)
        let phase = req.hitbox_shape.phase;
        let phase_col = phase.color_rgba();
        let badge_r = [vp[0] + 8.0, vp[1] + vp[3] - 26.0, 118.0, 20.0];
        push_chamfered_rect(&mut out.over, badge_r, 3.0, [0.014, 0.042, 0.048, 0.94]);
        push_chamfered_border(&mut out.over, badge_r, 3.0, 1.3, phase_col);
        draw_centered_text(out, font, phase.label(), badge_r, 8.4, phase_col);

        let tele_max_w = (vp[0] + vp[2] - 8.0) - (badge_r[0] + badge_r[2] + 8.0);
        if tele_max_w > 32.0 {
            let tele = truncate_text(
                font,
                &format!(
                    "REACH {:.2}M | ARC {:.0} DEG | {} | {}",
                    req.hitbox_shape.reach_m,
                    req.hitbox_shape.sweep_angle_deg,
                    req.hitbox_shape.height_band.label(),
                    req.active_clip_id.to_ascii_uppercase()
                ),
                8.4,
                0.14,
                tele_max_w,
            );
            let tw = measure_text(font, &tele, 8.4, 0.14);
            draw_text(
                &mut out.text,
                &mut out.over,
                font,
                &tele,
                (vp[0] + vp[2] - tw - 8.0).max(badge_r[0] + badge_r[2] + 8.0),
                vp[1] + vp[3] - 20.0,
                8.4,
                rgba(gui_colours::HIGHLIGHT, 0.95),
                0.14,
            );
        }
    }

    // 3. Top Viewport Quick-Toggle Pills (`[Y] MODE`, `[X] HITBOX`, `[LT/RT] SPEED`, `[R3] PAUSE`)
    let mode_lbl = format!("[Y] {}", state.playback_mode.label());
    let hb_lbl = if state.hitbox_overlay_enabled { "[X] HITBOX: ON" } else { "[X] HITBOX: OFF" };
    let spd_lbl = format!("[LT/RT] {}", state.clock.speed.label());
    let pause_lbl = if state.clock.paused { "[R3] PAUSED" } else { "[R3] PLAYING" };

    let pills = [
        (layout.viewport_btn_mode_rect, mode_lbl, state.playback_mode == PreviewPlaybackMode::FullChain),
        (layout.viewport_btn_hitbox_rect, hb_lbl.to_string(), state.hitbox_overlay_enabled),
        (layout.viewport_btn_speed_rect, spd_lbl, state.clock.speed != PreviewSpeed::Normal),
        (layout.viewport_btn_pause_rect, pause_lbl.to_string(), state.clock.paused),
    ];
    for (r, lbl, lit) in pills {
        push_chamfered_rect(
            &mut out.over,
            r,
            3.0,
            if lit { [0.055, 0.20, 0.18, 0.94] } else { [0.016, 0.058, 0.062, 0.92] },
        );
        push_chamfered_border(
            &mut out.over,
            r,
            3.0,
            1.1,
            if lit { rgba(gui_colours::GOLD, 0.98) } else { rgba(gui_colours::NORMAL, 0.85) },
        );
        let fit = truncate_text(font, &lbl, 8.0, 0.12, r[2] - 8.0);
        draw_centered_text(
            out,
            font,
            &fit,
            r,
            8.0,
            if lit { rgba(gui_colours::GOLD, 1.0) } else { rgba(gui_colours::CYAN, 0.95) },
        );
    }
}

fn draw_projected_exile_rig(
    out: &mut ComboUiDrawBuffers,
    root: Vec3,
    shape: &HitboxPreviewShape,
    view_proj: Mat4,
    vp: [f32; 4],
) {
    let rig_col = rgba(gui_colours::CYAN, 0.86);
    let accent = rgba(gui_colours::GOLD, 0.95);
    let pelvis = root + Vec3::new(0.0, 0.0, 0.94);
    let chest = root + Vec3::new(0.0, 0.03, 1.38);
    let head = root + Vec3::new(0.0, 0.04, 1.66);
    let l_foot = root + Vec3::new(-0.22, -0.14, 0.02);
    let r_foot = root + Vec3::new(0.22, 0.18, 0.02);
    let l_shldr = chest + Vec3::new(-0.22, 0.0, 0.02);
    let r_shldr = chest + Vec3::new(0.22, 0.0, 0.02);

    // Torso, legs, shoulders, head diamond
    draw_3d_line_clipped(out, l_foot, pelvis, view_proj, vp, 2.0, rig_col);
    draw_3d_line_clipped(out, r_foot, pelvis, view_proj, vp, 2.0, rig_col);
    draw_3d_line_clipped(out, pelvis, chest, view_proj, vp, 2.4, rig_col);
    draw_3d_line_clipped(out, chest, head, view_proj, vp, 2.0, rig_col);
    draw_3d_line_clipped(out, l_shldr, r_shldr, view_proj, vp, 2.2, rig_col);
    // Striking arm/leg reaching to primary capsule origin -> tip
    let strike_root = match shape.height_band {
        HitHeightBand::Low => pelvis,
        _ => r_shldr,
    };
    draw_3d_line_clipped(out, strike_root, shape.primary_capsule.origin, view_proj, vp, 2.2, accent);
    draw_3d_line_clipped(
        out,
        shape.primary_capsule.origin,
        shape.primary_capsule.tip,
        view_proj,
        vp,
        2.6,
        shape.phase_color_rgba,
    );
    if let Some(ref sec) = shape.secondary_capsule {
        draw_3d_line_clipped(out, l_shldr, sec.origin, view_proj, vp, 2.0, accent);
        draw_3d_line_clipped(out, sec.origin, sec.tip, view_proj, vp, 2.4, shape.phase_color_rgba);
    }
}

fn draw_timeline_scrubber(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    pose_req: Option<&ExilePreviewPoseRequest>,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    let r = layout.timeline_rect;
    push_chamfered_rect(&mut out.under, r, 4.0, [0.012, 0.044, 0.048, 0.95]);
    push_chamfered_border(&mut out.over, r, 4.0, 1.0, rgba(gui_colours::NORMAL, 0.85));

    let total_s = state.active_preview_duration_s().max(1e-4);
    let total_frames = (total_s * state.clock.frame_hz).round().max(1.0) as u32;
    let cur_frame = state.clock.current_frame().min(total_frames);
    let hdr = format!(
        "TIMELINE  F {:02}/{:02}  ({:.2}S / {:.2}S)",
        cur_frame, total_frames, state.clock.time_s, total_s
    );
    draw_text(&mut out.text, &mut out.over, font, &hdr, r[0] + 10.0, r[1] + 5.0, 8.2, rgba(gui_colours::HIGHLIGHT, 0.96), 0.14);

    // Phase color legend on top-right of timeline panel
    let legend = "WND  ACT  CNC  REC";
    let lw = measure_text(font, legend, 7.6, 0.12);
    draw_text(&mut out.text, &mut out.over, font, legend, r[0] + r[2] - lw - 10.0, r[1] + 5.5, 7.6, rgba(gui_colours::CYAN, 0.85), 0.12);

    let bar = [r[0] + 10.0, r[1] + 20.0, r[2] - 20.0, (r[3] - 26.0).max(10.0)];
    push_rect(&mut out.under, bar, PlaybackPhase::Recovery.color_rgba());

    if state.playback_mode == PreviewPlaybackMode::FullChain && !state.cached_metrics.segments.is_empty() {
        for seg in &state.cached_metrics.segments {
            let x0 = bar[0] + (seg.chain_start_s / total_s).clamp(0.0, 1.0) * bar[2];
            let ax0 = bar[0] + (seg.active_start_chain_s / total_s).clamp(0.0, 1.0) * bar[2];
            let ax1 = bar[0] + (seg.active_end_chain_s / total_s).clamp(0.0, 1.0) * bar[2];
            let cx0 = bar[0] + (seg.cancel_start_chain_s / total_s).clamp(0.0, 1.0) * bar[2];
            let cx1 = bar[0] + (seg.cancel_end_chain_s / total_s).clamp(0.0, 1.0) * bar[2];
            if ax0 > x0 {
                push_rect(&mut out.over, [x0, bar[1], ax0 - x0, bar[3]], PlaybackPhase::Windup.color_rgba());
            }
            if ax1 > ax0 {
                push_rect(&mut out.over, [ax0, bar[1], ax1 - ax0, bar[3]], PlaybackPhase::ActiveHitbox.color_rgba());
            }
            if cx1 > cx0 {
                push_rect(&mut out.over, [cx0, bar[1], cx1 - cx0, bar[3]], PlaybackPhase::CancelWindow.color_rgba());
            }
            // Step divider tick
            push_rect(&mut out.over, [x0, bar[1], 1.5, bar[3]], rgba(gui_colours::WHITE, 0.85));
        }
    } else if let Some(mv) = state.focused_move() {
        let (a0, a1) = mv.primary_active_span_s();
        let (c0, c1) = mv.cancel_combo_window;
        let wx = bar[0] + (a0 / total_s).clamp(0.0, 1.0) * bar[2];
        let ax = bar[0] + (a1 / total_s).clamp(0.0, 1.0) * bar[2];
        let cx0 = bar[0] + (c0 / total_s).clamp(0.0, 1.0) * bar[2];
        let cx1 = bar[0] + (c1 / total_s).clamp(0.0, 1.0) * bar[2];
        push_rect(&mut out.over, [bar[0], bar[1], (wx - bar[0]).max(0.0), bar[3]], PlaybackPhase::Windup.color_rgba());
        push_rect(&mut out.over, [wx, bar[1], (ax - wx).max(1.0), bar[3]], PlaybackPhase::ActiveHitbox.color_rgba());
        if cx1 > cx0 {
            push_rect(&mut out.over, [cx0, bar[1], cx1 - cx0, bar[3]], PlaybackPhase::CancelWindow.color_rgba());
        }
    }

    push_border(&mut out.over, bar, 1.0, rgba(gui_colours::NORMAL, 0.90));

    // Bright gold playhead cursor
    let u = (state.clock.time_s / total_s).clamp(0.0, 1.0);
    let px = bar[0] + u * bar[2];
    let head_col = pose_req.map_or(rgba(gui_colours::GOLD, 1.0), |p| {
        if p.hitbox_shape.phase.is_active() {
            rgba(gui_colours::WHITE, 1.0)
        } else {
            rgba(gui_colours::GOLD, 1.0)
        }
    });
    push_rect(&mut out.over, [px - 1.5, bar[1] - 3.0, 3.0, bar[3] + 6.0], head_col);
}

fn draw_chain_metrics_strip(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    let r = layout.metrics_rect;
    let m = &state.cached_metrics;
    push_chamfered_rect(&mut out.under, r, 4.0, [0.012, 0.044, 0.048, 0.95]);
    push_chamfered_border(&mut out.over, r, 4.0, 1.0, rgba(gui_colours::NORMAL, 0.85));

    let line1 = format!(
        "CHAIN {} STEPS  |  DUR {:.2}S  |  DPS {:.1}  |  STAM {:.0}  |  REACH {:.2}M",
        m.segments.len(),
        m.total_duration_s,
        m.dps,
        m.total_stamina_cost,
        m.max_reach_m
    );
    let fit1 = truncate_text(font, &line1, 8.8, 0.16, r[2] - 16.0);
    draw_text(&mut out.text, &mut out.over, font, &fit1, r[0] + 8.0, r[1] + 7.0, 8.8, rgba(gui_colours::GOLD, 1.0), 0.16);

    let mut tags: Vec<&str> = Vec::with_capacity(4);
    if m.has_stagger {
        tags.push("STAGGER");
    }
    if m.has_interrupt {
        tags.push("INTERRUPT");
    }
    if m.has_aoe {
        tags.push("AOE CLEAVE");
    }
    if m.has_guard_break {
        tags.push("GUARD BREAK");
    }
    let line2 = if tags.is_empty() {
        "CHAIN TAGS: NONE".to_string()
    } else {
        format!("CHAIN TAGS: {}", tags.join(" | "))
    };
    let fit2 = truncate_text(font, &line2, 8.2, 0.14, r[2] - 16.0);
    draw_text(&mut out.text, &mut out.over, font, &fit2, r[0] + 8.0, r[1] + r[3] - 16.0, 8.2, rgba(gui_colours::CYAN, 0.94), 0.14);
}

fn draw_combo_chain_strip(
    state: &ComboBuilderState,
    layout: &ComboBuilderLayout,
    pose_req: Option<&ExilePreviewPoseRequest>,
    font: Option<WheelFontRef<'_>>,
    out: &mut ComboUiDrawBuffers,
) {
    let strip = layout.chain_strip_rect;
    let strip_active = state.focus == ComboFocusArea::ChainStrip;
    push_chamfered_rect(&mut out.under, strip, 6.0, [0.014, 0.052, 0.052, 0.95]);
    push_chamfered_border(
        &mut out.over,
        strip,
        6.0,
        if strip_active { 1.6 } else { 1.0 },
        if strip_active { rgba(gui_colours::GOLD, 0.98) } else { rgba(gui_colours::NORMAL, 0.88) },
    );

    let hdr = truncate_text(
        font,
        &format!(
            "ACTIVE {} COMBO CHAIN  (SLOTS 1-4 LIGHT CHAIN + SLOT 5 HEAVY / FINISHER)",
            state.active_category().label()
        ),
        8.6,
        0.16,
        (strip[2] - 20.0).max(40.0),
    );
    draw_text(&mut out.text, &mut out.over, font, &hdr, strip[0] + 10.0, strip[1] + 5.0, 8.6, rgba(gui_colours::CYAN, 0.96), 0.16);

    let active_play_slot = pose_req.and_then(|p| p.active_slot_index);
    let chain = state.active_chain();

    for (idx, &r) in layout.chain_slot_rects.iter().enumerate() {
        let is_heavy_slot = idx == COMBO_HEAVY_SLOT;
        let selected = idx == state.selected_slot;
        let playing_now = active_play_slot == Some(idx);
        let flash = state
            .assign_flash_slot
            .filter(|(s, _)| *s == idx)
            .map_or(0.0, |(_, rem)| (rem / 0.70).clamp(0.0, 1.0));

        let fill = if flash > 0.05 {
            [0.24 * flash + 0.04, 0.22 * flash + 0.08, 0.04, 0.96]
        } else if playing_now {
            [0.14, 0.24, 0.12, 0.96]
        } else if selected {
            [0.055, 0.22, 0.19, 0.96]
        } else if is_heavy_slot {
            [0.060, 0.052, 0.022, 0.94]
        } else {
            [0.016, 0.060, 0.060, 0.94]
        };

        let border = if playing_now {
            rgba(gui_colours::HEAL_GREEN, 1.0)
        } else if selected {
            rgba(gui_colours::GOLD, 1.0)
        } else if is_heavy_slot {
            rgba(gui_colours::AMBER, 0.92)
        } else {
            rgba(gui_colours::NORMAL, 0.85)
        };

        push_chamfered_rect(&mut out.under, r, 4.0, fill);
        push_chamfered_border(&mut out.over, r, 4.0, if selected || playing_now { 1.8 } else { 1.0 }, border);

        let slot_hdr = if is_heavy_slot {
            "5 // HEAVY FINISHER".to_string()
        } else {
            format!("{} // LIGHT STEP {}", idx + 1, idx + 1)
        };
        let hdr_col = if is_heavy_slot {
            rgba(gui_colours::AMBER, 1.0)
        } else {
            rgba(gui_colours::CYAN, 0.94)
        };
        draw_text(&mut out.text, &mut out.over, font, &slot_hdr, r[0] + 7.0, r[1] + 6.0, 7.8, hdr_col, 0.12);

        if let Some(clip) = chain.slots[idx].as_deref()
            && let Some(mv) = state.catalog.get(clip)
        {
            let nm = truncate_text(font, &mv.short_name, 10.2, 0.20, r[2] - 14.0);
            draw_text(&mut out.text, &mut out.over, font, &nm, r[0] + 7.0, r[1] + 22.0, 10.2, rgba(gui_colours::WHITE, 0.98), 0.20);
            let meta = format!("{:.2}X | {:.2}S | {:.1}M", mv.damage_mult, mv.duration_s, mv.reach_m);
            let mfit = truncate_text(font, &meta, 7.8, 0.12, r[2] - 14.0);
            draw_text(&mut out.text, &mut out.over, font, &mfit, r[0] + 7.0, r[1] + r[3] - 15.0, 7.8, rgba(gui_colours::HIGHLIGHT, 0.94), 0.12);
        } else {
            draw_text(&mut out.text, &mut out.over, font, "-- EMPTY --", r[0] + 7.0, r[1] + 24.0, 9.2, rgba(gui_colours::GREY, 0.95), 0.16);
        }

        // Flow arrow `->` into next slot
        if idx + 1 < COMBO_TOTAL_SLOTS {
            let ax0 = r[0] + r[2] + 3.0;
            let ax1 = layout.chain_slot_rects[idx + 1][0] - 3.0;
            let ay = r[1] + r[3] * 0.5;
            let arrow_col = if idx + 1 == COMBO_HEAVY_SLOT {
                rgba(gui_colours::AMBER, 0.92)
            } else {
                rgba(gui_colours::NORMAL, 0.88)
            };
            push_line(&mut out.over, (ax0, ay), (ax1 - 4.0, ay), 1.8, arrow_col);
            push_tri(&mut out.over, (ax1, ay), (ax1 - 5.0, ay - 4.0), (ax1 - 5.0, ay + 4.0), arrow_col);
        }
    }
}

// ============================================================================
// 7. Self-Contained 2D Geometry & Text Primitives
// ============================================================================

fn rect_contains(r: [f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn draw_3d_line_clipped(
    out: &mut ComboUiDrawBuffers,
    a: Vec3,
    b: Vec3,
    view_proj: Mat4,
    vp: [f32; 4],
    width: f32,
    color: [f32; 4],
) {
    let (Some(p0), Some(p1)) = (
        project_point_to_viewport(a, view_proj, vp),
        project_point_to_viewport(b, view_proj, vp),
    ) else {
        return;
    };
    if let Some((c0, c1)) = clip_segment_to_rect(p0, p1, vp) {
        push_line(&mut out.over, (c0[0], c0[1]), (c1[0], c1[1]), width, color);
    }
}

fn clip_segment_to_rect(a: [f32; 2], b: [f32; 2], r: [f32; 4]) -> Option<([f32; 2], [f32; 2])> {
    let x_min = r[0];
    let y_min = r[1];
    let x_max = r[0] + r[2];
    let y_max = r[1] + r[3];
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    let checks = [
        (-dx, a[0] - x_min),
        (dx, x_max - a[0]),
        (-dy, a[1] - y_min),
        (dy, y_max - a[1]),
    ];
    for (p, q) in checks {
        if p.abs() < 1e-7 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return None;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return None;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    Some(([a[0] + t0 * dx, a[1] + t0 * dy], [a[0] + t1 * dx, a[1] + t1 * dy]))
}

fn push_rect(out: &mut Vec<ComboUiVertex>, r: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = ComboUiVertex { pos: [x, y], uv: [0.0, 0.0], color };
    let v1 = ComboUiVertex { pos: [x, y + h], uv: [0.0, 1.0], color };
    let v2 = ComboUiVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color };
    let v3 = ComboUiVertex { pos: [x + w, y], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_textured_rect(out: &mut Vec<ComboUiVertex>, r: [f32; 4], uv: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let [u0, v0t, u1, v1t] = uv;
    let a = ComboUiVertex { pos: [x, y], uv: [u0, v0t], color };
    let b = ComboUiVertex { pos: [x, y + h], uv: [u0, v1t], color };
    let c = ComboUiVertex { pos: [x + w, y + h], uv: [u1, v1t], color };
    let d = ComboUiVertex { pos: [x + w, y], uv: [u1, v0t], color };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_border(out: &mut Vec<ComboUiVertex>, r: [f32; 4], t: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    push_rect(out, [x, y, w, t], color);
    push_rect(out, [x, y + h - t, w, t], color);
    push_rect(out, [x, y, t, h], color);
    push_rect(out, [x + w - t, y, t, h], color);
}

fn push_line(out: &mut Vec<ComboUiVertex>, a: (f32, f32), b: (f32, f32), width: f32, color: [f32; 4]) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let nx = -dy / len * (width * 0.5);
    let ny = dx / len * (width * 0.5);
    let v0 = ComboUiVertex { pos: [a.0 + nx, a.1 + ny], uv: [0.0, 0.0], color };
    let v1 = ComboUiVertex { pos: [a.0 - nx, a.1 - ny], uv: [0.0, 1.0], color };
    let v2 = ComboUiVertex { pos: [b.0 - nx, b.1 - ny], uv: [1.0, 1.0], color };
    let v3 = ComboUiVertex { pos: [b.0 + nx, b.1 + ny], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_tri(out: &mut Vec<ComboUiVertex>, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: [f32; 4]) {
    out.extend_from_slice(&[
        ComboUiVertex { pos: [a.0, a.1], uv: [0.0, 0.0], color },
        ComboUiVertex { pos: [b.0, b.1], uv: [0.0, 0.0], color },
        ComboUiVertex { pos: [c.0, c.1], uv: [0.0, 0.0], color },
    ]);
}

fn push_chamfered_rect(out: &mut Vec<ComboUiVertex>, r: [f32; 4], chamfer: f32, color: [f32; 4]) {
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

fn push_chamfered_border(
    out: &mut Vec<ComboUiVertex>,
    r: [f32; 4],
    chamfer: f32,
    thick: f32,
    color: [f32; 4],
) {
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

fn measure_text(font: Option<WheelFontRef<'_>>, text: &str, height: f32, tracking: f32) -> f32 {
    if let Some(fd) = font {
        let scale = height / fd.font_height.max(1.0);
        let mut w = 0.0f32;
        for b in text.bytes() {
            let idx = b as usize;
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

fn truncate_text(
    font: Option<WheelFontRef<'_>>,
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

fn draw_centered_text(
    out: &mut ComboUiDrawBuffers,
    font: Option<WheelFontRef<'_>>,
    text: &str,
    rect: [f32; 4],
    height: f32,
    color: [f32; 4],
) {
    let w = measure_text(font, text, height, 0.18);
    let x = rect[0] + (rect[2] - w) * 0.5;
    let y = rect[1] + (rect[3] - height) * 0.5;
    draw_text(&mut out.text, &mut out.over, font, text, x, y, height, color, 0.18);
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    text_quads: &mut Vec<ComboUiVertex>,
    fallback_solid: &mut Vec<ComboUiVertex>,
    font: Option<WheelFontRef<'_>>,
    text: &str,
    x: f32,
    y: f32,
    height: f32,
    color: [f32; 4],
    tracking: f32,
) {
    if let Some(fd) = font {
        let scale = height / fd.font_height.max(1.0);
        let mut pen = x;
        for ch in text.bytes() {
            if ch == b' ' {
                pen += height * 0.34 + tracking;
                continue;
            }
            let idx = ch as usize;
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
        b'.' => [0, 0, 0, 0, 0, 0b00100, 0b00100],
        b',' => [0, 0, 0, 0, 0, 0b00100, 0b01000],
        b'*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        _ => [0; 7],
    }
}

// ============================================================================
// 8. Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo_hitbox_preview::UnarmedSubStyle;

    fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
        let eps = 0.5;
        a[0] + a[2] > b[0] + eps
            && b[0] + b[2] > a[0] + eps
            && a[1] + a[3] > b[1] + eps
            && b[1] + b[3] > a[1] + eps
    }

    fn rect_inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
        inner[0] >= outer[0] - 0.5
            && inner[1] >= outer[1] - 0.5
            && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
            && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
    }

    #[test]
    fn layout_has_zero_overlap_at_16_9_and_4_3_resolutions() {
        for (w, h) in [(1280.0, 720.0), (960.0, 720.0), (800.0, 600.0)] {
            let l = ComboBuilderLayout::compute(w, h);
            let canvas = [0.0, 0.0, w, h];

            // Major regions must sit inside frame and never overlap each other
            let top_regions = [
                ("header", l.header_rect),
                ("grid_panel", l.grid_panel_rect),
                ("preview_panel", l.preview_panel_rect),
                ("chain_strip", l.chain_strip_rect),
                ("footer", l.footer_rect),
            ];
            for (name, r) in top_regions {
                assert!(r[2] > 0.0 && r[3] > 0.0, "{w}x{h} {name} degenerate: {r:?}");
                assert!(rect_inside(r, l.frame_rect), "{w}x{h} {name} outside frame");
                assert!(rect_inside(r, canvas), "{w}x{h} {name} outside canvas");
            }
            for i in 0..top_regions.len() {
                for j in (i + 1)..top_regions.len() {
                    assert!(
                        !rects_overlap(top_regions[i].1, top_regions[j].1),
                        "{w}x{h} overlap between {} and {}",
                        top_regions[i].0,
                        top_regions[j].0
                    );
                }
            }

            // Top style tabs strictly disjoint and outside header/mid
            for i in 0..4 {
                assert!(rect_inside(l.tab_rects[i], l.frame_rect));
                assert!(!rects_overlap(l.tab_rects[i], l.header_rect));
                assert!(!rects_overlap(l.tab_rects[i], l.grid_panel_rect));
                assert!(!rects_overlap(l.tab_rects[i], l.preview_panel_rect));
                for j in (i + 1)..4 {
                    assert!(!rects_overlap(l.tab_rects[i], l.tab_rects[j]));
                }
            }

            // Save & Back buttons disjoint inside header
            assert!(!rects_overlap(l.btn_save_rect, l.btn_back_rect));
            assert!(rect_inside(l.btn_save_rect, l.header_rect));
            assert!(rect_inside(l.btn_back_rect, l.header_rect));

            // Left pane tiles strictly disjoint from each other and detail box
            assert!(rect_inside(l.detail_rect, l.grid_panel_rect));
            for i in 0..l.grid_tile_rects.len() {
                let ti = l.grid_tile_rects[i];
                assert!(rect_inside(ti, l.grid_panel_rect));
                assert!(!rects_overlap(ti, l.detail_rect));
                for j in (i + 1)..l.grid_tile_rects.len() {
                    assert!(!rects_overlap(ti, l.grid_tile_rects[j]));
                }
            }

            // Right pane viewport, timeline, metrics strictly disjoint
            let right_parts = [l.viewport_rect, l.timeline_rect, l.metrics_rect];
            for r in right_parts {
                assert!(rect_inside(r, l.preview_panel_rect));
            }
            for i in 0..right_parts.len() {
                for j in (i + 1)..right_parts.len() {
                    assert!(!rects_overlap(right_parts[i], right_parts[j]));
                }
            }

            // Viewport quick-toggle pills disjoint inside viewport
            let pills = [
                l.viewport_btn_mode_rect,
                l.viewport_btn_hitbox_rect,
                l.viewport_btn_speed_rect,
                l.viewport_btn_pause_rect,
            ];
            for i in 0..pills.len() {
                assert!(rect_inside(pills[i], l.viewport_rect));
                for j in (i + 1)..pills.len() {
                    assert!(!rects_overlap(pills[i], pills[j]));
                }
            }

            // Bottom 5 combo chain slots strictly disjoint inside strip
            for i in 0..COMBO_TOTAL_SLOTS {
                assert!(rect_inside(l.chain_slot_rects[i], l.chain_strip_rect));
                for j in (i + 1)..COMBO_TOTAL_SLOTS {
                    assert!(!rects_overlap(l.chain_slot_rects[i], l.chain_slot_rects[j]));
                }
            }
        }
    }

    #[test]
    fn gamepad_navigation_tabs_assign_lock_guard_hitbox_chain_and_save() {
        let catalog = MoveCatalog::default();
        let unlocks = CombatUnlockFlags::starter_default();
        let layout = ComboBuilderLayout::widescreen_16_9();
        let mut ui = ComboBuilderState::new(catalog, unlocks);

        let open_out = ui.open();
        assert!(ui.is_open());
        assert!(open_out.actions.contains(&ComboBuilderAction::Opened));
        assert_eq!(ui.active_category(), ComboStyleCategory::Unarmed);
        assert!(ui.hitbox_overlay_enabled());

        // 1. LB/RB switches style tabs cleanly and wraps around
        let rb = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..PadFrame::default() };
        let out_rb = ui.step_pad(&rb, 0.016, &layout);
        assert_eq!(ui.active_category(), ComboStyleCategory::SingleBlade);
        assert!(out_rb.actions.contains(&ComboBuilderAction::StyleChanged(ComboStyleCategory::SingleBlade)));

        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);
        let lb = PadFrame { buttons: 1 << pad_btn::LEFT_SHOULDER, ..PadFrame::default() };
        let out_lb = ui.step_pad(&lb, 0.016, &layout);
        assert_eq!(ui.active_category(), ComboStyleCategory::Unarmed);
        assert!(out_lb.actions.contains(&ComboBuilderAction::StyleChanged(ComboStyleCategory::Unarmed)));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // 2. X in MoveGrid toggles Hitbox Overlay ON -> OFF -> ON
        let x_pad = PadFrame { buttons: 1 << pad_btn::X, ..PadFrame::default() };
        let out_x = ui.step_pad(&x_pad, 0.016, &layout);
        assert!(!ui.hitbox_overlay_enabled());
        assert!(out_x.actions.contains(&ComboBuilderAction::HitboxOverlayToggled(false)));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);
        let _ = ui.step_pad(&x_pad, 0.016, &layout);
        assert!(ui.hitbox_overlay_enabled());
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // 3. Y toggles SingleMove <-> FullChain, LT/RT steps slow-mo speed, RS rotates turntable!
        let y_pad = PadFrame { buttons: 1 << pad_btn::Y, ..PadFrame::default() };
        let out_y = ui.step_pad(&y_pad, 0.016, &layout);
        assert_eq!(ui.playback_mode(), PreviewPlaybackMode::FullChain);
        assert!(out_y.actions.contains(&ComboBuilderAction::PreviewModeChanged(PreviewPlaybackMode::FullChain)));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        let lt_pad = PadFrame { triggers: (0.9, 0.0), ..PadFrame::default() };
        let out_lt = ui.step_pad(&lt_pad, 0.016, &layout);
        assert_eq!(ui.clock().speed, PreviewSpeed::Half);
        assert!(out_lt.actions.contains(&ComboBuilderAction::SpeedChanged(PreviewSpeed::Half)));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        let yaw_before = ui.camera().orbit_yaw_rad;
        let rs_pad = PadFrame { right: (0.85, 0.0), ..PadFrame::default() };
        let _ = ui.step_pad(&rs_pad, 0.10, &layout);
        assert!((ui.camera().orbit_yaw_rad - yaw_before).abs() > 0.10);

        // 4. D-Pad Right selects an unlocked Echani move (rk_cross) and A assigns it into Slot 1!
        let dpad_r = PadFrame { hat: Some(90), ..PadFrame::default() };
        let _ = ui.step_pad(&dpad_r, 0.016, &layout);
        assert_eq!(ui.focused_move().unwrap().clip_id, "rk_cross");
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        let a_pad = PadFrame { buttons: 1 << pad_btn::A, ..PadFrame::default() };
        let out_assign = ui.step_pad(&a_pad, 0.016, &layout);
        assert_eq!(ui.active_chain().slots[0].as_deref(), Some("rk_cross"));
        assert!(ui.is_dirty());
        assert!(out_assign.actions.iter().any(|a| matches!(
            a,
            ComboBuilderAction::SlotAssigned { slot_index: 0, clip_id, .. } if clip_id == "rk_cross"
        )));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // 5. Navigating onto a locked move (e.g. Teras Kasi / Wing Chun) and pressing A MUST refuse!
        let locked_idx = ui
            .visible_category_moves()
            .iter()
            .position(|m| !ui.is_move_unlocked(m))
            .expect("locked unarmed move exists in starter profile");
        for _ in ui.selected_move_index()..locked_idx {
            let _ = ui.step_pad(&dpad_r, 0.016, &layout);
            let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);
        }
        assert!(!ui.is_move_unlocked(ui.focused_move().unwrap()));
        let locked_attempt = ui.step_pad(&a_pad, 0.016, &layout);
        assert!(locked_attempt.actions.iter().any(|a| matches!(a, ComboBuilderAction::MoveLocked { .. })));
        assert!(locked_attempt.sfx.contains(&ComboBuilderSfx::LockedError));
        assert_eq!(ui.active_chain().slots[0].as_deref(), Some("rk_cross"), "locked move must not overwrite slot");
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // 6. Unlocking Teras Kasi immediately allows assigning Teras Kasi moves!
        let mut earned = *ui.unlocks();
        earned.unlock_unarmed(UnarmedSubStyle::TerasKasiEightLimbs);
        ui.set_unlocks(earned);
        let tk_idx = ui
            .visible_category_moves()
            .iter()
            .position(|m| m.clip_id == "rk_elbow")
            .unwrap();
        ui.selected_move_idx = tk_idx;
        let tk_assign = ui.assign_focused_move_to_selected_slot();
        assert!(tk_assign.actions.iter().any(|a| matches!(
            a,
            ComboBuilderAction::SlotAssigned { clip_id, .. } if clip_id == "rk_elbow"
        )));

        // 7. START saves loadout; B closes screen cleanly!
        let start_pad = PadFrame { buttons: 1 << pad_btn::START, ..PadFrame::default() };
        let out_save = ui.step_pad(&start_pad, 0.016, &layout);
        assert!(!ui.is_dirty());
        assert!(out_save.actions.iter().any(|a| matches!(a, ComboBuilderAction::SaveLoadout { .. })));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        let b_pad = PadFrame { buttons: 1 << pad_btn::B, ..PadFrame::default() };
        let out_close = ui.step_pad(&b_pad, 0.016, &layout);
        assert!(!ui.is_open());
        assert!(out_close.actions.contains(&ComboBuilderAction::Closed { saved: true }));
    }

    #[test]
    fn persistence_round_trips_and_resists_corrupt_or_unknown_clips_with_zero_vanilla_slots() {
        let catalog = MoveCatalog::default();
        let mut loadout = ComboLoadout::default_for(&catalog, &CombatUnlockFlags::all_unlocked());
        loadout.active_category = ComboStyleCategory::DualWield;
        loadout.chain_mut(ComboStyleCategory::Unarmed).slots = [
            Some("rk_elbow".into()),
            Some("rk_knee".into()),
            None,
            Some("rk_spin_heel".into()),
            Some("rk_ua_low_punish".into()),
        ];

        let encoded = encode_combo_loadout(&loadout);
        assert!(encoded.is_ascii(), "payload must be pure 7-bit ASCII: {encoded}");
        assert!(encoded.starts_with("v1|"));

        // Exact deterministic round-trip
        let decoded = decode_combo_loadout(&encoded, &catalog).expect("valid decode");
        assert_eq!(decoded, loadout);
        assert_eq!(encode_combo_loadout(&decoded), encoded);

        // Forward compatibility & unknown clip resilience: unknown clips become None, valid ones preserved!
        let future_payload = "v2|A=U|U=rk_jab,rk_deleted_clip_99,rk_cross,-,rk_roundhouse|FUTURE=abc123";
        let partial = decode_combo_loadout(future_payload, &catalog).expect("resilient decode");
        assert_eq!(partial.active_category, ComboStyleCategory::Unarmed);
        assert_eq!(partial.chain(ComboStyleCategory::Unarmed).slots[0].as_deref(), Some("rk_jab"));
        assert_eq!(partial.chain(ComboStyleCategory::Unarmed).slots[1], None);
        assert_eq!(partial.chain(ComboStyleCategory::Unarmed).slots[2].as_deref(), Some("rk_cross"));
        assert_eq!(partial.chain(ComboStyleCategory::Unarmed).slots[3], None);
        assert_eq!(partial.chain(ComboStyleCategory::Unarmed).slots[4].as_deref(), Some("rk_roundhouse"));

        // Corrupt / non-ASCII / empty payloads return None cleanly without panicking
        assert_eq!(decode_combo_loadout("", &catalog), None);
        assert_eq!(decode_combo_loadout("garbage_no_version", &catalog), None);
        assert_eq!(decode_combo_loadout("v1|A=U|U=non_ascii_\u{00e9}", &catalog), None);
        assert_eq!(decode_combo_loadout("v1|Z=unknown_only", &catalog), None);

        // GLOBALVARS.res compact 20-key Image::extended persistence + REAL binary GFF round-trip!
        let mut globals = nw_globals::Image::default();
        assert!(save_combo_loadout_to_globals(&mut globals, &loadout, &catalog));
        assert_eq!(globals.counts()[nw_globals::KIND_NUMBER as usize], 0, "must consume 0 vanilla KIND_NUMBER slots");
        assert_eq!(globals.counts()[nw_globals::KIND_STRING as usize], 0, "must consume 0 vanilla KIND_STRING slots");
        assert_eq!(globals.counts()[nw_globals::KIND_BOOLEAN as usize], 0, "must consume 0 vanilla KIND_BOOLEAN slots");
        assert!(
            globals.extended.len() <= 20,
            "must write <= 20 compact extended entries, got {}",
            globals.extended.len()
        );
        assert_eq!(globals.outside, 0);

        // Real GLOBALVARS.res GFF binary write_table -> load round-trip!
        let gff_bytes = tsl_world::save::globals::write_table(&globals);
        assert!(gff_bytes.len() > 64, "valid GVT GFF payload expected");
        let mut reloaded_globals = nw_globals::Image::default();
        let report = tsl_world::save::globals::load(&mut reloaded_globals, &gff_bytes)
            .expect("GFF load must succeed");
        assert_eq!(report.past_buffers, 0);
        assert_eq!(report.past_strings, 0);
        assert_eq!(reloaded_globals.counts()[nw_globals::KIND_NUMBER as usize], 0);
        assert_eq!(reloaded_globals.counts()[nw_globals::KIND_STRING as usize], 0);
        assert!(reloaded_globals.extended.len() <= 20);

        let restored = load_combo_loadout_from_globals(&reloaded_globals, &catalog)
            .expect("load from binary round-tripped Image::extended");
        assert_eq!(restored.chains, loadout.chains);

        // Byte 0 in a PR_CMB_* slot resolves to the default starter slot move!
        nw_globals::set_value_number(
            &mut reloaded_globals,
            COMBO_EXT_KEYS[ComboStyleCategory::Unarmed.index()][0].as_bytes(),
            COMBO_SLOT_DEFAULT_BYTE,
        );
        let with_default_slot = load_combo_loadout_from_globals(&reloaded_globals, &catalog)
            .expect("reload with default slot byte 0");
        assert_eq!(
            with_default_slot.chain(ComboStyleCategory::Unarmed).slots[0].as_deref(),
            Some("rk_jab")
        );

        // Also verifies ComboBuilderState::load_from_globals prunes locked moves safely on starter profile!
        let mut starter_ui = ComboBuilderState::new(catalog, CombatUnlockFlags::starter_default());
        assert!(starter_ui.load_from_globals(&globals));
        assert_eq!(starter_ui.loadout().chain(ComboStyleCategory::Unarmed).slots[0], None); // rk_elbow locked on starter
        assert_eq!(starter_ui.loadout().chain(ComboStyleCategory::Unarmed).slots[4], None); // rk_ua_low_punish locked on starter
    }

    #[test]
    fn renderer_emits_finite_vertices_across_modes_and_layouts() {
        for layout in [ComboBuilderLayout::widescreen_16_9(), ComboBuilderLayout::classic_4_3()] {
            let catalog = MoveCatalog::default();
            let mut ui = ComboBuilderState::new(catalog, CombatUnlockFlags::all_unlocked());
            let _ = ui.open();

            let mut bufs = ComboUiDrawBuffers::default();
            draw_combo_builder(&ui, &layout, None, &mut bufs);
            assert!(bufs.total_vertices() > 200);
            assert_eq!(bufs.under.len() % 3, 0);
            assert_eq!(bufs.over.len() % 3, 0);
            assert!(bufs.under.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
            assert!(bufs.over.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));

            // Also verify FullChain playback mode + mouse scrubbing renders cleanly
            let _ = ui.toggle_playback_mode();
            assert_eq!(ui.playback_mode(), PreviewPlaybackMode::FullChain);
            let _ = ui.handle_mouse_click(
                layout.timeline_rect[0] + layout.timeline_rect[2] * 0.45,
                layout.timeline_rect[1] + 24.0,
                false,
                &layout,
            );
            bufs.clear();
            draw_combo_builder(&ui, &layout, None, &mut bufs);
            assert!(bufs.total_vertices() > 200);
            assert!(ui.active_chain_sample().is_some());
        }
    }

    #[test]
    fn dpad_chain_strip_navigation_clear_reassign_and_mouse_interactions() {
        let catalog = MoveCatalog::default();
        let layout = ComboBuilderLayout::widescreen_16_9();
        let mut ui = ComboBuilderState::new(catalog, CombatUnlockFlags::all_unlocked());
        let _ = ui.open();

        // Step down past bottom row of 14 Unarmed moves (5 rows in 3-col grid) into ChainStrip
        let dpad_d = PadFrame { hat: Some(180), ..PadFrame::default() };
        for _ in 0..5 {
            let _ = ui.step_pad(&dpad_d, 0.016, &layout);
            let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);
        }
        assert_eq!(ui.focus(), ComboFocusArea::ChainStrip);
        assert_eq!(ui.selected_slot(), 0);

        // Move right 4 times -> Slot 5 (Heavy/Finisher)
        let dpad_r = PadFrame { hat: Some(90), ..PadFrame::default() };
        for _ in 0..4 {
            let _ = ui.step_pad(&dpad_r, 0.016, &layout);
            let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);
        }
        assert_eq!(ui.selected_slot(), COMBO_HEAVY_SLOT);
        let dur_before = ui.active_chain_metrics().total_duration_s;

        // X in ChainStrip clears Slot 5 and immediately recomputes chain duration!
        let x_pad = PadFrame { buttons: 1 << pad_btn::X, ..PadFrame::default() };
        let clear_out = ui.step_pad(&x_pad, 0.016, &layout);
        assert!(clear_out.actions.iter().any(|a| matches!(
            a,
            ComboBuilderAction::SlotCleared { slot_index: 4, .. }
        )));
        assert_eq!(ui.active_chain().slots[COMBO_HEAVY_SLOT], None);
        assert!(ui.active_chain_metrics().total_duration_s < dur_before);
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // X again on empty slot starts FullChain test preview!
        let test_out = ui.step_pad(&x_pad, 0.016, &layout);
        assert_eq!(ui.playback_mode(), PreviewPlaybackMode::FullChain);
        assert!(test_out.actions.contains(&ComboBuilderAction::PreviewModeChanged(PreviewPlaybackMode::FullChain)));
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // D-Pad Up returns to MoveGrid keeping selected_slot = 4, and A assigns into Slot 5!
        let dpad_u = PadFrame { hat: Some(0), ..PadFrame::default() };
        let _ = ui.step_pad(&dpad_u, 0.016, &layout);
        assert_eq!(ui.focus(), ComboFocusArea::MoveGrid);
        assert_eq!(ui.selected_slot(), COMBO_HEAVY_SLOT);
        let _ = ui.step_pad(&PadFrame::default(), 0.016, &layout);

        // Mouse click on Dual Wield tab, viewport hitbox pill, and turntable drag
        let dw_tab = layout.tab_rects[ComboStyleCategory::DualWield.index()];
        let tab_out = ui.handle_mouse_click(dw_tab[0] + 12.0, dw_tab[1] + 10.0, false, &layout);
        assert_eq!(ui.active_category(), ComboStyleCategory::DualWield);
        assert!(tab_out.actions.contains(&ComboBuilderAction::StyleChanged(ComboStyleCategory::DualWield)));

        let hb_pill = layout.viewport_btn_hitbox_rect;
        let hb_out = ui.handle_mouse_click(hb_pill[0] + 6.0, hb_pill[1] + 6.0, false, &layout);
        assert!(!ui.hitbox_overlay_enabled());
        assert!(hb_out.actions.contains(&ComboBuilderAction::HitboxOverlayToggled(false)));

        let yaw0 = ui.camera().orbit_yaw_rad;
        let vp = layout.viewport_rect;
        let _ = ui.handle_mouse_click(vp[0] + 100.0, vp[1] + 120.0, false, &layout);
        ui.handle_mouse_move(vp[0] + 160.0, vp[1] + 135.0, true, &layout);
        ui.handle_mouse_move(vp[0] + 160.0, vp[1] + 135.0, false, &layout);
        assert!((ui.camera().orbit_yaw_rad - yaw0).abs() > 0.2);

        // Right-click on Chain Slot 1 clears it directly
        let s0 = layout.chain_slot_rects[0];
        let rclick = ui.handle_mouse_click(s0[0] + 10.0, s0[1] + 10.0, true, &layout);
        assert!(rclick.actions.iter().any(|a| matches!(a, ComboBuilderAction::SlotCleared { slot_index: 0, .. })));
        assert_eq!(ui.active_chain().slots[0], None);
    }

    #[test]
    fn tiny_window_and_nan_inputs_stay_finite_without_panics() {
        for (w, h) in [
            (320.0, 200.0),
            (1.0, 1.0),
            (0.0, 0.0),
            (f32::NAN, f32::INFINITY),
        ] {
            let layout = ComboBuilderLayout::compute(w, h);
            let (cw, ch) = layout.virtual_size();
            assert!(cw.is_finite() && cw >= 640.0);
            assert!(ch.is_finite() && ch >= 480.0);
            let canvas = [0.0, 0.0, cw, ch];
            assert!(rect_inside(layout.frame_rect, canvas));
            assert!(rect_inside(layout.viewport_rect, layout.preview_panel_rect));
            assert!(rect_inside(layout.chain_strip_rect, layout.frame_rect));

            // Physical window coordinate mapping into virtual canvas space
            if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
                let mapped = layout
                    .map_window_to_canvas(w * 0.5, h * 0.5, w, h)
                    .expect("valid physical window mapping");
                assert!((mapped.0 - cw * 0.5).abs() < 1e-3);
                assert!((mapped.1 - ch * 0.5).abs() < 1e-3);
            } else {
                assert_eq!(layout.map_window_to_canvas(10.0, 10.0, w, h), None);
            }

            let catalog = MoveCatalog::default();
            let mut ui = ComboBuilderState::new(catalog, CombatUnlockFlags::all_unlocked());
            let _ = ui.open();

            // Non-finite mouse drags/clicks must early-return without poisoning camera or clock!
            let yaw0 = ui.camera().orbit_yaw_rad;
            let time0 = ui.clock().time_s;
            let vp = layout.viewport_rect;
            let _ = ui.handle_mouse_click(vp[0] + 40.0, vp[1] + 40.0, false, &layout);
            ui.handle_mouse_move(f32::NAN, f32::INFINITY, true, &layout);
            ui.handle_mouse_move(f32::NEG_INFINITY, f32::NAN, false, &layout);
            let _ = ui.handle_mouse_click(f32::NAN, 10.0, false, &layout);
            assert!(ui.camera().orbit_yaw_rad.is_finite());
            assert!(ui.camera().orbit_pitch_rad.is_finite());
            assert!((ui.camera().orbit_yaw_rad - yaw0).abs() < 1e-6);
            assert!(ui.clock().time_s.is_finite());
            assert!((ui.clock().time_s - time0).abs() < 1e-6);

            // Full draw pass emits zero NaN vertices and zero panics!
            let mut bufs = ComboUiDrawBuffers::default();
            draw_combo_builder(&ui, &layout, None, &mut bufs);
            assert!(bufs.total_vertices() > 200);
            assert!(bufs.under.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
            assert!(bufs.over.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
        }
    }
}
