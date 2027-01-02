//! Radial Force & Useable Items Wheel and 6-Button Prepared Hotkey System (`Hold RB`).
//!
//! Replaces the cluttered bottom-left Force power slots (`BUFF | STUN | OFF | DEBUF`) with:
//! 1. **Hold `RB` (`RightShoulder`) Radial Force & Items Wheel** (`1.00 s` default arm threshold, configurable `0.05..=2.00 s` -> `0.20x` slow-mo):
//!    - **Zero-flash `< threshold` grace window (`1.00 s` default):** Brief `RB` tap (`< threshold`) emits silent
//!      `QuickTapNextTarget` with zero wheel flash, slow-mo lurch, or `gui_open`/`gui_close` SFX;
//!      instant `RB + X/A/B/LT/RT/Y` quick-cast / quick-use fires immediately even during the grace window!
//!    - **`D-Pad Left / Right`** cycles cleanly across 3 menus: **`FORCE ATTACK`**, **`FORCE SUPPORT`**,
//!      and **`USEABLE ITEMS`** (Medpacs, Repair Kits, Antidotes, Stims/Adrenals, Equipped Energy Shields,
//!      Grenades, Wrist Rockets, Mines), preserving neutral-stick `highlighted_wedge = None` so swapping
//!      pages never accidentally overwrites a quick-action slot! Non-Force companions (Atton, Bao-Dur,
//!      Mira, HK-47, T3-M4, Mandalore, G0-T0) open straight onto **`USEABLE ITEMS`**.
//!    - **Right Stick** (deadzone `0.38`, leaving Left Stick free to keep running!) + **`D-Pad Up/Down`**
//!      stepping + mouse hover highlights any radial wedge.
//!    - **Zero-Accident Mixed Quick-Cast / Quick-Use vs. Live Assignment (`X, A, B, LT, RT, Y`):**
//!      - Neutral stick (no wedge highlighted): `Hold RB + X/A/B/LT/RT/Y` **instantly activates**
//!        the bound Force power OR useable item (validating FP cost, cooldowns, live stock `xN`,
//!        gracefully refusing `x0` without losing the binding, and supporting speeder saddle casting!).
//!      - Highlighted wedge (Right Stick tilted onto a wedge, `D-Pad Up/Down` stepped, or mouse
//!        hovered): `Hold RB + X/A/B/LT/RT/Y` **immediately assigns** that Force power or useable
//!        item to that button (swapping cleanly if already bound elsewhere so there are zero duplicates!).
//!      - Sticky-during-hold highlight: once Right Stick selects a wedge while `RB` is held, lifting
//!        the right thumb from the Right Stick onto `X/A/B/Y` keeps that wedge highlighted until
//!        `RB` is released or `R3` is pressed.
//!      - **Release-suppression latch (`suppressed_combat_buttons_mask` / `mask_pad_frame`):** Every
//!        `X/A/B/LT/RT/Y`, `D-Pad`, or `R3` button pressed while `RB` was active stays suppressed
//!        until physically released (even if `RB` is released first!), preventing accidental dodge
//!        (`B`), parry (`LT`), or party-switch (`RT`) leaks.
//! 2. **Sleek KOTOR II Visual Primitives (`draw_force_wheel_overlay` & `draw_compact_prepared_dock`):**
//!    - Emits `WheelVertex` quads with exact binary parity to `redeemed_hud::UiVertex` on the
//!      `1280 x 720` virtual canvas, using `KotorIconAtlas` `ip_*` / `ii_*` / `iw_*` icons,
//!      `FontAtlasData` text, and authentic KOTOR II sea-teal & gold chamfered framing.
//!    - The compact bottom-left `RB` dock (`246 x 94 px` at `(266, 618)`) sits flush beside the
//!      preserved non-Force utility slots (`MED | SABER | FORCE | MINE`) and clears the
//!      bottom-center posture bar (`x = 519`).
//! 3. **Save Persistence (`<= 21`-byte `GLOBALVARS.res` `KIND_STRING` + TOML serializer):**
//!    - `PR_FW_LOADOUT` (`13 B <= 21`) uses a single lossless `KIND_STRING` slot in `GLOBALVARS.res`
//!      (retail `globalcat.2da` uses only 2 of 5 `STRING_SLOTS`, leaving 3 free slots) storing pure
//!      ASCII e.g. `"A:26,I:g_i_medeqpmnt01,37,28,9,35"` or `"I:I:g_i_medeqpmnt01,0,..."` -- strictly
//!      backwards-compatible with legacy `"A:26,29,37,28,9,35"` / `"B:269,0,..."` saves, zero new globals!
//!
//! ## Clean Wiring Hooks (10-line integration into `lib.rs`, `redeemed_playtest.rs`, `redeemed_hud.rs`, `play_input.rs`)
//!
//! 1. `engine/render/src/lib.rs`:
//!    ```ignore
//!    pub mod force_wheel;
//!    ```
//! 2. `engine/render/src/redeemed_playtest.rs`:
//!    - Field on `RedeemedPlaytest`: `force_wheel: tsl_render::force_wheel::ForceWheelState`
//!    - On party/sheet sync: `self.force_wheel.sync_known_powers(&self.campaign_raw_known_powers);`
//!    - In `time_scale()`: include `|| self.force_wheel.is_open()` -> `tsl_render::force_wheel::FORCE_WHEEL_TIME_SCALE` (`0.20`)
//!    - In gamepad handler (replacing the old `if rb_down` 5-slot chord):
//!      ```ignore
//!      let out = self.force_wheel.step_pad(&now, real_dt, &fw_ctx);
//!      for sfx in out.sfx { tsl_render::sound_calls::push_ui_one_shot(sfx.resref()); }
//!      for act in out.actions {
//!          match act {
//!              ForceWheelAction::CastPrepared { slot, spell_id, from_speeder, .. } => {
//!                  if from_speeder {
//!                      speeder_combat_in.force_power_slot = Some(slot.to_speeder_power_slot());
//!                  } else if let Some((idx, _tier)) = spell_to_redeemed_power(spell_id) {
//!                      self.cast_force_power(ForcePower::ALL[idx as usize], scene, play.as_deref_mut());
//!                  }
//!              }
//!              ForceWheelAction::QuickTapNextTarget => { self.cycle_target_lock_dir_with_scene(1, scene, play.as_deref()); }
//!              _ => {}
//!          }
//!      }
//!      if out.consumed_pad { return true; }
//!      ```
//!    - Persistence on save/load: persist losslessly into `GLOBALVARS.res` `KIND_STRING`
//!      (`GLOBAL_FW_LOADOUT = "PR_FW_LOADOUT"`) via `force_wheel.save_to_globals_image(&mut globals)`
//!      and `force_wheel.load_from_globals_image(&globals, &known)`.
//! 3. `engine/render/src/redeemed_hud.rs`:
//!    - Keep non-Force utility slots (`Medical`, `LightsaberForm`, optional `ForceForm`, `Mine`) on
//!      the far bottom-left (`x = 10..261.5`) and drop old Force slots `1..=4` (`Buff/Stun/Off/Debuf`).
//!    - Call `draw_compact_prepared_dock(&hud.force_wheel, &fw_ctx, COMPACT_DOCK_DEFAULT_ORIGIN, font_ref, atlas_ref, &mut fw_bufs)`
//!      and when `hud.force_wheel.is_visible()` call `draw_force_wheel_overlay(...)`, then append
//!      `bytemuck::cast_slice(&fw_bufs.{under,icons,over,text})` into `RedeemedUiRenderer`'s batches.
//! 4. `engine/render/src/play_input.rs`:
//!    - When `force_wheel.is_open()` or `force_wheel.is_rb_held()` is true, skip vanilla `RB` /
//!      `D-Pad` / `X/A/B/Y/LT/RT` forwarding, and pass `let pad = force_wheel.mask_pad_frame(&now);`
//!      (or query `force_wheel.suppressed_combat_buttons_mask()` / `is_button_suppressed(...)`) so
//!      releasing `RB` before `B`/`LT`/`RT` never leaks a dodge, parry, or party switch!

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::atomic::{AtomicU32, Ordering};

use bytemuck::{Pod, Zeroable};
use tsl_nwscript::commands::globals as nw_globals;

use crate::gamepad::{PadFrame, button as pad_btn};

// ============================================================================
// 1. Public Constants & Persistence Invariants
// ============================================================================

/// Virtual 16:9 UI coordinate space matching `redeemed_hud.rs` (`1280 x 720`).
pub const UI_W: f32 = 1280.0;
pub const UI_H: f32 = 720.0;

/// Tactical bullet-time slow-mo scale requested while `Hold RB` Radial Force Wheel is open.
pub const FORCE_WHEEL_TIME_SCALE: f32 = 0.20;

/// Right Stick radial selection deadzone (leaves slight stick drift neutral so quick-cast stays safe).
pub const RIGHT_STICK_DEADZONE: f32 = 0.38;

/// Analog trigger (`LT` / `RT`) press threshold matching `redeemed_playtest::PadBind`.
pub const TRIGGER_PRESS_THRESHOLD: f32 = 0.35;

/// Analog trigger (`LT` / `RT`) release threshold (hysteresis preventing chatter near `0.35`).
pub const TRIGGER_RELEASE_THRESHOLD: f32 = 0.20;

/// Default hold duration in milliseconds (`1000 ms` = `1.00 s`) before `Hold RB` opens the wheel.
pub const RB_HOLD_ARM_THRESHOLD_DEFAULT_MS: u32 = 1000;

/// Minimum allowed configurable `RB` wheel hold delay in milliseconds (`50 ms` = `0.05 s`).
pub const RB_HOLD_ARM_THRESHOLD_MIN_MS: u32 = 50;

/// Maximum allowed configurable `RB` wheel hold delay in milliseconds (`2000 ms` = `2.00 s`).
pub const RB_HOLD_ARM_THRESHOLD_MAX_MS: u32 = 2000;

/// Default hold duration (seconds) `RB` must be held before blooming the radial wheel open, engaging
/// `0.20x` slow-mo, or playing `gui_open` (eliminates flash/SFX spam on quick taps & fast chords).
pub const RB_HOLD_ARM_THRESHOLD_S: f32 = 1.00;

/// Default maximum `RB` tap duration (seconds) with zero browse/cast/assign to emit silent `QuickTapNextTarget`.
pub const RB_TAP_CYCLE_MAX_S: f32 = RB_HOLD_ARM_THRESHOLD_S;

/// Selectable UI presets (milliseconds) for the `RB Wheel Hold Delay` option:
/// `0.25s, 0.50s, 0.75s, 1.00s (Default), 1.25s, 1.50s`.
pub const RB_WHEEL_HOLD_PRESETS_MS: [u32; 6] = [250, 500, 750, 1000, 1250, 1500];

/// Process-wide live `RB` wheel hold delay (milliseconds) driven by `[Redemption Options] RbWheelHoldMs`.
/// Updated live whenever `ClientOptions` is loaded or changed in Options so active `ForceWheelState`
/// instances immediately adopt the new hold delay without restarting.
static LIVE_RB_HOLD_THRESHOLD_MS: AtomicU32 = AtomicU32::new(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);

/// Clamps a raw millisecond hold delay cleanly into `50..=2000 ms` (`0.05..=2.00 s`).
#[inline]
pub const fn clamp_rb_hold_ms(ms: u32) -> u32 {
    if ms < RB_HOLD_ARM_THRESHOLD_MIN_MS {
        RB_HOLD_ARM_THRESHOLD_MIN_MS
    } else if ms > RB_HOLD_ARM_THRESHOLD_MAX_MS {
        RB_HOLD_ARM_THRESHOLD_MAX_MS
    } else {
        ms
    }
}

/// Normalizes any raw INI integer (milliseconds) into `50..=2000 ms` (`<= 0` falls back to `1000 ms`).
#[inline]
pub const fn normalize_rb_hold_ms(raw: i32) -> u32 {
    if raw <= 0 {
        RB_HOLD_ARM_THRESHOLD_DEFAULT_MS
    } else {
        clamp_rb_hold_ms(raw as u32)
    }
}

/// Steps cyclically through [`RB_WHEEL_HOLD_PRESETS_MS`] (`250 -> 500 -> 750 -> 1000 -> 1250 -> 1500 -> 250`
/// when `forward == true`, or in reverse when `forward == false`). Custom INI values between presets
/// step cleanly to the next preset in the requested direction.
pub fn step_rb_hold_ms(cur_ms: u32, forward: bool) -> u32 {
    let clamped = clamp_rb_hold_ms(cur_ms);
    if let Some(idx) = RB_WHEEL_HOLD_PRESETS_MS.iter().position(|&p| p == clamped) {
        let len = RB_WHEEL_HOLD_PRESETS_MS.len();
        let next = if forward { (idx + 1) % len } else { (idx + len - 1) % len };
        return RB_WHEEL_HOLD_PRESETS_MS[next];
    }
    if forward {
        RB_WHEEL_HOLD_PRESETS_MS
            .iter()
            .copied()
            .find(|&p| p > clamped)
            .unwrap_or(RB_WHEEL_HOLD_PRESETS_MS[0])
    } else {
        RB_WHEEL_HOLD_PRESETS_MS
            .iter()
            .rev()
            .copied()
            .find(|&p| p < clamped)
            .unwrap_or(RB_WHEEL_HOLD_PRESETS_MS[RB_WHEEL_HOLD_PRESETS_MS.len() - 1])
    }
}

/// Pure-ASCII human-readable label for a hold delay in milliseconds (e.g. `"1.00s (Default)"`, `"0.50s"`).
pub fn rb_hold_label(ms: u32) -> String {
    let clamped = clamp_rb_hold_ms(ms);
    let secs = clamped as f32 / 1000.0;
    if clamped == RB_HOLD_ARM_THRESHOLD_DEFAULT_MS {
        format!("{secs:.2}s (Default)")
    } else {
        format!("{secs:.2}s")
    }
}

/// Returns the live configured `RB` wheel hold threshold in milliseconds (`50..=2000`, default `1000`).
#[inline]
pub fn live_rb_hold_threshold_ms() -> u32 {
    clamp_rb_hold_ms(LIVE_RB_HOLD_THRESHOLD_MS.load(Ordering::Relaxed))
}

/// Returns the live configured `RB` wheel hold threshold in seconds (`0.05..=2.00`, default `1.00`).
#[inline]
pub fn live_rb_hold_threshold_secs() -> f32 {
    live_rb_hold_threshold_ms() as f32 / 1000.0
}

/// Updates the live `RB` wheel hold threshold in milliseconds (clamped to `50..=2000 ms`).
#[inline]
pub fn set_live_rb_hold_threshold_ms(ms: u32) -> u32 {
    let clamped = clamp_rb_hold_ms(ms);
    LIVE_RB_HOLD_THRESHOLD_MS.store(clamped, Ordering::Relaxed);
    clamped
}

/// Updates the live `RB` wheel hold threshold in seconds (clamped to `0.05..=2.00 s`).
#[inline]
pub fn set_live_rb_hold_threshold_secs(secs: f32) -> f32 {
    let ms = if secs.is_finite() {
        (secs * 1000.0).round().clamp(
            RB_HOLD_ARM_THRESHOLD_MIN_MS as f32,
            RB_HOLD_ARM_THRESHOLD_MAX_MS as f32,
        ) as u32
    } else {
        RB_HOLD_ARM_THRESHOLD_DEFAULT_MS
    };
    set_live_rb_hold_threshold_ms(ms) as f32 / 1000.0
}

/// Bitmask flags for [`ForceWheelState::suppressed_combat_buttons_mask`] / [`ForceWheelState::is_button_suppressed`].
/// Any button pressed while `RB` is active stays latched here until physically released (even after `RB`
/// is released first!) so downstream combat/input code never leaks a dodge (`B`), parry (`LT`), or switch (`RT`).
pub mod suppress_bit {
    pub const X: u16 = 1 << 0;
    pub const A: u16 = 1 << 1;
    pub const B: u16 = 1 << 2;
    pub const LT: u16 = 1 << 3;
    pub const RT: u16 = 1 << 4;
    pub const Y: u16 = 1 << 5;
    pub const DPAD_UP: u16 = 1 << 6;
    pub const DPAD_RIGHT: u16 = 1 << 7;
    pub const DPAD_DOWN: u16 = 1 << 8;
    pub const DPAD_LEFT: u16 = 1 << 9;
    pub const R3: u16 = 1 << 10;
}

/// Maximum radial wedges displayed per category page (30 deg minimum arc per wedge = crisp readability).
pub const MAX_WHEEL_WEDGES: usize = 12;

/// Radial Force Wheel center and ring radii in `1280 x 720` virtual coordinates.
pub const WHEEL_CX: f32 = 640.0;
pub const WHEEL_CY: f32 = 368.0;
pub const WHEEL_INNER_R: f32 = 96.0;
pub const WHEEL_OUTER_R: f32 = 228.0;

/// Top category header tabs (`< FORCE ATTACK | FORCE SUPPORT | USEABLE ITEMS >`) in `1280 x 720` virtual coordinates.
pub const TAB_FORCE_ATTACK_RECT: [f32; 4] = [367.0, 76.0, 174.0, 34.0];
pub const TAB_FORCE_SUPPORT_RECT: [f32; 4] = [553.0, 76.0, 174.0, 34.0];
pub const TAB_USEABLE_ITEMS_RECT: [f32; 4] = [739.0, 76.0, 174.0, 34.0];

/// Bottom-left compact `RB` 6-button prepared dock default origin & size (`x = 266..512`, `y = 618..712`).
/// Sits cleanly beside preserved non-Force utility slots (`MED | SABER | FORCE | MINE`, ending at `x = 261.5`)
/// and clears the bottom-center posture bar (`x = 519`).
pub const COMPACT_DOCK_DEFAULT_ORIGIN: (f32, f32) = (266.0, 618.0);
pub const COMPACT_DOCK_W: f32 = 246.0;
pub const COMPACT_DOCK_H: f32 = 94.0;

/// `GLOBALVARS.res` `KIND_STRING` variable name storing the 6 prepared Force Wheel spell slots
/// and active page (`13` bytes `<= 21`, compile-time asserted!).
///
/// NOTE: `GLOBALVARS.res` `KIND_NUMBER` is a single byte (`u8`), so multi-slot `u16` spell IDs
/// (including `269` `Droid Confusion > 255`) MUST be persisted in `KIND_STRING` rather than
/// `KIND_NUMBER`. Retail `globalcat.2da` uses only 2 of 5 `STRING_SLOTS`, leaving 3 free slots.
pub const GLOBAL_FW_LOADOUT: &str = "PR_FW_LOADOUT";

const _: () = assert!(GLOBAL_FW_LOADOUT.len() <= 21);

/// Sentinel bit (bit 30) used only by the non-`GLOBALVARS` packed binary `(i32, i32)` helper.
const PACKED_SENTINEL_BIT: i32 = 1 << 30;
const PACKED_PAGE_BIT: i32 = 1 << 30;
const SPELL_ID_MASK: u32 = 0x3FF; // 10 bits -> 0..=1023 (all retail spells.2da IDs <= 273)

/// Retail `spells.2da` `ForbidItemMask` bitmask covering all 6 restricting torso armor tiers
/// (`item_type` `0x1f..=0x24` = Armor Class 4..9 & Armored Flight Suit -> bits `0x01..=0x20`).
pub const ARMOR_FORBID_ITEM_MASK: u32 = 0x003f;

/// Pure-ASCII HUD label / banner emitted when chest armor blocks a Force power (Entry #144).
pub const RESTRICTED_BY_ARMOR_LABEL: &str = "RESTRICTED BY ARMOR";

/// Verified retail KOTOR II `spells.2da` row IDs whose `ForbidItemMask` is `0x003f` (restricted by
/// torso armor in slot `0x02`; Jedi robes, Jal Shey / Zeison Sha armor, and clothing stay castable).
pub const RETAIL_ARMOR_FORBID_SPELL_IDS: &[u16] = &[
    3, 8, 11, 15, 17, 18, 19, 20, 21, 22, 24, 25, 33, 34, 35, 36, 37, 38, 41, 43, 44, 48, 138,
    139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 153, 154, 155, 156, 157, 158, 167,
    168, 169, 170, 171, 172, 173, 174, 175, 177, 179, 180,
];

/// Parses a `spells.2da` `ForbidItemMask` cell (`"0x003f"`, `"63"`, `"****"`).
pub fn parse_forbid_item_mask_cell(cell: &str) -> u32 {
    let s = cell.trim();
    if s.is_empty() || s == "****" {
        return 0;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        s.parse::<u32>().unwrap_or(0)
    }
}

/// Returns the verified retail `spells.2da` `ForbidItemMask` fallback for `spell_id` when no live
/// `spells.2da` table is loaded (e.g. standalone unit tests).
#[inline]
pub fn default_spell_forbid_item_mask(spell_id: u16) -> u32 {
    if RETAIL_ARMOR_FORBID_SPELL_IDS.binary_search(&spell_id).is_ok() {
        ARMOR_FORBID_ITEM_MASK
    } else {
        0
    }
}

/// Maps a KOTOR II `baseitems.2da` `ItemType` value to its `ForbidItemMask` bit (matching
/// `tsl_world::cast_view::item_type_bit`):
/// - `0x1f..=0x24` (`31..=36`, Armor Class 4..9 & Armored Flight Suit) -> bits `0x01..=0x20` (`0x003f`)
/// - `37` (Basic Clothing / Miner Uniform / Slave Outfit) & `38` (Jedi Robes / Zeison Sha / Revan) -> `0`!
#[inline]
pub const fn armor_item_type_bit(item_type: u8) -> u32 {
    match item_type {
        0x1f => 0x01,
        0x20 => 0x02,
        0x21 => 0x04,
        0x22 => 0x08,
        0x23 => 0x10,
        0x24 => 0x20,
        _ => 0,
    }
}

/// Resolves the `ForbidItemMask` bit for a torso item equipped in slot `0x02` (`base_item` row ID),
/// honoring live `baseitems.2da` `ItemType` when provided and falling back to verified retail rows.
#[inline]
pub fn armor_item_mask_from_base_item(base_item: u32, live_item_type: Option<u8>) -> u32 {
    if let Some(it) = live_item_type {
        return armor_item_type_bit(it);
    }
    match base_item {
        38 => 0x01,      // Armor_Class_4 (itemtype 31)
        39 | 98 => 0x02, // Armor_Class_5 / Armor_Armd_Flight_Suit (itemtype 32)
        40 => 0x04,      // Armor_Class_6 (itemtype 33)
        41 => 0x08,      // Armor_Class_7 (itemtype 34)
        42 => 0x10,      // Armor_Class_8 (itemtype 35)
        43 => 0x20,      // Armor_Class_9 (itemtype 36)
        _ => 0,          // Jedi Robes (35..37,99), Zeison Sha (102), Revan (89), Clothing/Miner (85,100,103)
    }
}

/// Infers the torso armor `ForbidItemMask` bit directly from a live humanoid PC body model name
/// (`pmb[a-n]*` / `pfb[a-n]*`) when `PlaySim::player_redraw` swaps chest equipment.
///
/// - Jedi Robes (`I`, `N`), Jal Shey / Zeison Sha (`M`), Revan (`J`), Clothing (`B`), Underwear (`A`),
///   and Slave Outfit (`L`) ALWAYS return `0` (100% Force-castable).
/// - Armor Class 5..9 (`D..H`) and Armored Flight Suit (`K`) ALWAYS return their restricting bit.
/// - Shared body letter `C` (`Armor_Class_4` AC 4 vs `Miner_Uniform` AC 1) uses `estimated_armor_ac`
///   (`>= 3` -> restricting `0x01`, `< 3` -> non-restricting `0`).
pub fn armor_item_mask_from_body_model(model_name: &str, estimated_armor_ac: Option<i32>) -> u32 {
    let lower = model_name.trim().to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("pmb") {
        r
    } else if let Some(r) = lower.strip_prefix("pfb") {
        r
    } else {
        return 0;
    };
    let Some(body_var) = rest.as_bytes().first().copied() else {
        return 0;
    };
    match body_var {
        b'c' => {
            if estimated_armor_ac.is_none_or(|ac| ac >= 3) {
                0x01
            } else {
                0
            }
        }
        b'd' | b'k' => 0x02,
        b'e' => 0x04,
        b'f' => 0x08,
        b'g' => 0x10,
        b'h' => 0x20,
        _ => 0, // a, b, i, j, l, m, n -> unarmored / clothing / Jedi robes / Zeison Sha
    }
}

/// Computes the equipped torso armor `ForbidItemMask` bit from a `tsl_world::Creature`'s slot `0x02`
/// (`ARMOR`), using optional live `baseitems.2da` (`ItemType` column) with verified retail fallback.
pub fn armor_item_mask_from_creature_slot02(
    creature: &tsl_world::Creature,
    baseitems_2da: Option<&tsl_formats::twoda::TwoDA>,
) -> u32 {
    let Some((_, item)) = creature.equipment.iter().rev().find(|(slot, _)| *slot == 0x02) else {
        return 0;
    };
    let live_item_type = baseitems_2da
        .and_then(|t| t.get(item.base_item as usize, "ItemType"))
        .and_then(|s| s.trim().parse::<u8>().ok());
    armor_item_mask_from_base_item(item.base_item, live_item_type)
}

/// All verified retail `chitin.key` / `sounds.bif` WAV resrefs used by the Force Wheel.
pub const FORCE_WHEEL_SFX_ALL: &[&str] = &[
    "gui_open",
    "gui_close",
    "gui_actscroll",
    "gui_click",
    "gui_actqueue",
    "gui_actuse",
    "v_useforce",
    "gui_error",
];

// ============================================================================
// 2. Core Enums: Pages, Useable Items, Slot Bindings, Prepared Slots, SFX, Actions
// ============================================================================

/// The 3 category pages cycled via `D-Pad Left` / `D-Pad Right` while holding `RB`:
/// `FORCE ATTACK`, `FORCE SUPPORT` (Buffs/Debuffs), and `USEABLE ITEMS` (Medpacs, Stims, Shields, Grenades, Mines).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ForceWheelPage {
    #[default]
    ForceAttack,
    ForceSupport,
    UseableItems,
}

impl ForceWheelPage {
    pub const ALL: [Self; 3] = [Self::ForceAttack, Self::ForceSupport, Self::UseableItems];

    /// Advances forward (`D-Pad Right`): `ForceAttack -> ForceSupport -> UseableItems -> ForceAttack`.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::ForceAttack => Self::ForceSupport,
            Self::ForceSupport => Self::UseableItems,
            Self::UseableItems => Self::ForceAttack,
        }
    }

    /// Steps backward (`D-Pad Left`): `ForceAttack -> UseableItems -> ForceSupport -> ForceAttack`.
    #[inline]
    pub const fn prev(self) -> Self {
        match self {
            Self::ForceAttack => Self::UseableItems,
            Self::ForceSupport => Self::ForceAttack,
            Self::UseableItems => Self::ForceSupport,
        }
    }

    #[inline]
    pub const fn title(self) -> &'static str {
        match self {
            Self::ForceAttack => "FORCE ATTACK",
            Self::ForceSupport => "FORCE SUPPORT",
            Self::UseableItems => "USEABLE ITEMS",
        }
    }

    #[inline]
    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::ForceAttack => "ATK",
            Self::ForceSupport => "SUP",
            Self::UseableItems => "ITM",
        }
    }

    /// Pure-ASCII 1-char page tag stored in `PR_FW_LOADOUT` (`A`, `B`, `I`).
    /// Preserves 100% backwards compatibility with legacy `"A:..."` and `"B:..."` saves!
    #[inline]
    pub const fn persist_tag(self) -> char {
        match self {
            Self::ForceAttack => 'A',
            Self::ForceSupport => 'B',
            Self::UseableItems => 'I',
        }
    }
}

/// Sentinel item count for infinite/rechargeable entries (e.g. Playable Droid Tech modules and
/// Training Arena rechargeable shield gadget) that obey per-entry cooldowns without consuming stock.
pub const UNLIMITED_ITEM_COUNT: u32 = u32::MAX;

/// Tactical category of a useable item browseable & bindable on the `USEABLE ITEMS` wheel page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UseableItemKind {
    DroidTech,
    Medpac,
    RepairKit,
    Antidote,
    Stim,
    EnergyShield,
    Grenade,
    WristRocket,
    Mine,
}

impl UseableItemKind {
    pub const ALL: [Self; 9] = [
        Self::DroidTech,
        Self::Medpac,
        Self::RepairKit,
        Self::Antidote,
        Self::Stim,
        Self::EnergyShield,
        Self::Grenade,
        Self::WristRocket,
        Self::Mine,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::DroidTech => "DROID TECH",
            Self::Medpac => "MEDPAC",
            Self::RepairKit => "REPAIR",
            Self::Antidote => "ANTIDOTE",
            Self::Stim => "STIM",
            Self::EnergyShield => "SHIELD",
            Self::Grenade => "GRENADE",
            Self::WristRocket => "ROCKET",
            Self::Mine => "MINE",
        }
    }

    #[inline]
    pub const fn tagline(self) -> &'static str {
        match self {
            Self::DroidTech => "RECHARGEABLE DROID CHASSIS MODULE",
            Self::Medpac => "RESTORES VITALITY IN COMBAT",
            Self::RepairKit => "REPAIRS DROID CHASSIS VITALITY",
            Self::Antidote => "PURGES POISON AND BURN EFFECTS",
            Self::Stim => "BOOSTS COMBAT ATTRIBUTES AND SPEED",
            Self::EnergyShield => "ACTIVATES EQUIPPED ENERGY SHIELD",
            Self::Grenade => "THROWS TACTICAL EXPLOSIVE AT FOES",
            Self::WristRocket => "FIRES WRIST LAUNCHER ORDNANCE",
            Self::Mine => "ARMS PROXIMITY MINE AT YOUR FEET",
        }
    }

    #[inline]
    pub const fn accent_rgba(self) -> [f32; 4] {
        match self {
            Self::DroidTech => [0.32, 0.90, 1.00, 1.0],
            Self::Medpac | Self::RepairKit => [0.24, 0.94, 0.56, 1.0],
            Self::Antidote => [0.30, 0.94, 0.84, 1.0],
            Self::Stim => [0.98, 0.80, 0.28, 1.0],
            Self::EnergyShield => [0.26, 0.82, 1.00, 1.0],
            Self::Grenade | Self::WristRocket => [0.98, 0.44, 0.26, 1.0],
            Self::Mine => [0.96, 0.64, 0.22, 1.0],
        }
    }

    #[inline]
    pub const fn fallback_icon_resref(self) -> &'static str {
        match self {
            Self::DroidTech => "ii_drdutldev_002",
            Self::Medpac => "ii_medeqpmnt_001",
            Self::RepairKit => "ii_drdrepeqp_001",
            Self::Antidote => "ii_medeqpmnt_004",
            Self::Stim => "ii_adrnaline_001",
            Self::EnergyShield => "ii_frarmbnds_001",
            Self::Grenade => "iw_fraggren_001",
            Self::WristRocket => "iw_rocket_001",
            Self::Mine => "ii_trapkit_001",
        }
    }
}

/// Live snapshot of one stackable or chargeable useable item for the `USEABLE ITEMS` wheel page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseableItemEntry {
    /// Canonical lowercase ASCII item resref/tag (e.g. `"g_i_medeqpmnt01"`, `"g_w_iongren01"`).
    pub resref: String,
    /// Full uppercase pure-ASCII display name (e.g. `"MEDPAC"`, `"ION GRENADE"`, `"ENERGY SHIELD"`).
    pub name: String,
    /// Concise pure-ASCII wheel wedge label (`<= 9` chars, e.g. `"MEDPAC"`, `"ION GRN"`).
    pub short_name: String,
    /// Compact `<= 6`-char dock label (e.g. `"MEDPAC"`, `"ION"`, `"SHIELD"`).
    pub dock_short_name: String,
    /// Lowercase KOTOR II icon atlas resref (e.g. `"ii_medeqpmnt_001"`, `"iw_iongren_001"`).
    pub icon_resref: String,
    /// Tactical category driving sorting, tint, procedural fallback glyph, and tagline.
    pub kind: UseableItemKind,
    /// Remaining stack count or shield charges (`0` = out of stock, `UNLIMITED_ITEM_COUNT` = rechargeable).
    pub count: u32,
}

impl UseableItemEntry {
    /// True when this entry is rechargeable/unlimited (e.g., Droid Tech modules or Arena Shield)
    /// and should never decrement stock counts or display `"X4294967295"`.
    #[inline]
    pub const fn is_unlimited(&self) -> bool {
        matches!(self.kind, UseableItemKind::DroidTech) || self.count == UNLIMITED_ITEM_COUNT
    }

    /// Compact pure-ASCII badge displayed on wedges & dock slots (`"TECH"`, `"RDY"`, or `"X3"`).
    pub fn qty_badge(&self) -> String {
        if self.is_unlimited() {
            if self.count == 0 {
                "OFF".to_string()
            } else if matches!(self.kind, UseableItemKind::DroidTech) {
                "TECH".to_string()
            } else {
                "RDY".to_string()
            }
        } else {
            format!("X{}", self.count)
        }
    }
}

/// Sanitizes an item resref/tag into pure lowercase ASCII `[a-z0-9_-]` (`<= 32` chars).
pub fn sanitize_item_resref(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Builds a pure-ASCII fallback [`UseableItemEntry`] (`count = 0`) from a saved resref so out-of-stock
/// bound item hotkeys always render cleanly (`X0`, icon, label) even before looting more!
pub fn infer_useable_item_fallback(resref: &str) -> UseableItemEntry {
    let clean = sanitize_item_resref(resref).unwrap_or_else(|| "item".to_string());
    let (kind, name, short_name, dock_short_name, icon_resref) =
        if clean == "pr_droid_tech_0" {
            (
                UseableItemKind::DroidTech,
                "SHOCK ARM (ION STUN)",
                "SHOCK ARM",
                "SHOCK",
                "ii_drdutldev_002",
            )
        } else if clean == "pr_droid_tech_1" {
            (
                UseableItemKind::DroidTech,
                "FLAMETHROWER (BURN)",
                "FLAME",
                "FLAME",
                "ii_drdutldev_003",
            )
        } else if clean == "pr_droid_tech_2" {
            (
                UseableItemKind::DroidTech,
                "SHIELD OVERDRIVE",
                "OVERDRV",
                "SHLD",
                "ii_drdshld_001",
            )
        } else if clean == "pr_droid_tech_3" {
            (
                UseableItemKind::DroidTech,
                "SELF-REPAIR PROTOCOL",
                "SELF RPR",
                "REPR",
                "ii_drdrepeqp_001",
            )
        } else if clean.contains("drdrepeqp") || clean.contains("repair") || clean.contains("construct") {
            let is_const = clean.contains("construct") || clean.ends_with("003") || clean.ends_with("03");
            (
                UseableItemKind::RepairKit,
                if is_const { "CONSTRUCTION KIT" } else { "REPAIR KIT" },
                if is_const { "CONSTRCT" } else { "REPAIR" },
                if is_const { "CONST" } else { "REPAIR" },
                if is_const { "ii_drdrepeqp_003" } else { "ii_drdrepeqp_001" },
            )
        } else if clean.contains("antidote") || clean == "g_i_medeqpt04" || clean == "g_i_medeqpmnt08" {
            (
                UseableItemKind::Antidote,
                "ANTIDOTE KIT",
                "ANTIDOTE",
                "ANTID",
                "ii_medeqpmnt_004",
            )
        } else if clean.contains("adrnaline")
            || clean.contains("adrenal")
            || clean.contains("stim")
            || clean.contains("alacrity")
            || clean.contains("cmbtshot")
        {
            (
                UseableItemKind::Stim,
                "COMBAT STIMULANT",
                "STIM",
                "STIM",
                "ii_adrnaline_001",
            )
        } else if clean.contains("shield") || clean.contains("armband") || clean.contains("shld") {
            (
                UseableItemKind::EnergyShield,
                "ENERGY SHIELD",
                "SHIELD",
                "SHIELD",
                "ii_frarmbnds_001",
            )
        } else if clean.contains("rocket") || clean.contains("dart") || clean.starts_with("w_rok") {
            (
                UseableItemKind::WristRocket,
                "WRIST ROCKET",
                "ROCKET",
                "ROCKET",
                "iw_rocket_001",
            )
        } else if clean.contains("trapkit") || clean.contains("mine") {
            (
                UseableItemKind::Mine,
                "PROXIMITY MINE",
                "MINE",
                "MINE",
                "ii_trapkit_001",
            )
        } else if clean.contains("gren") || clean.contains("therm") {
            let (nm, sh, dk, ic) = if clean.contains("ion") {
                ("ION GRENADE", "ION GRN", "ION", "iw_iongren_001")
            } else if clean.contains("therm") {
                ("THERMAL DETONATOR", "THERMAL", "THERM", "iw_thermdet_001")
            } else if clean.contains("cryo") {
                ("CRYOBAN GRENADE", "CRYOBAN", "CRYO", "iw_cryobgren_001")
            } else if clean.contains("plasma") || clean.contains("fire") {
                ("PLASMA GRENADE", "PLASMA", "PLASM", "iw_firegren_001")
            } else if clean.contains("stun") || clean.contains("concuss") {
                ("CONCUSSION GRENADE", "CONCUSS", "CONC", "iw_stungren_001")
            } else if clean.contains("sonic") {
                ("SONIC GRENADE", "SONIC", "SONIC", "iw_sonicgren_001")
            } else if clean.contains("pois") {
                ("POISON GRENADE", "POISON", "POISN", "iw_poisngren_001")
            } else if clean.contains("adhsv") || clean.contains("adhes") {
                ("ADHESIVE GRENADE", "ADHESV", "ADHES", "iw_adhsvgren_001")
            } else if clean.contains("flash") {
                ("FLASH GRENADE", "FLASH", "FLASH", "iw_flashgren_001")
            } else {
                ("FRAG GRENADE", "FRAG GRN", "FRAG", "iw_fraggren_001")
            };
            (UseableItemKind::Grenade, nm, sh, dk, ic)
        } else if clean.contains("lifesup") || clean.ends_with("medeqpmnt03") {
            (
                UseableItemKind::Medpac,
                "LIFE SUPPORT PACK",
                "LIFE PK",
                "LIFE",
                "ii_medeqpmnt_003",
            )
        } else if clean.contains("adv") || clean.ends_with("medeqpmnt02") {
            (
                UseableItemKind::Medpac,
                "ADVANCED MEDPAC",
                "ADV MED",
                "A.MED",
                "ii_medeqpmnt_002",
            )
        } else {
            (
                UseableItemKind::Medpac,
                "MEDPAC",
                "MEDPAC",
                "MEDPAC",
                "ii_medeqpmnt_001",
            )
        };
    UseableItemEntry {
        resref: clean,
        name: name.to_string(),
        short_name: short_name.to_string(),
        dock_short_name: dock_short_name.to_string(),
        icon_resref: icon_resref.to_string(),
        kind,
        count: 0,
    }
}

/// One mixed hotkey binding stored on any of the 6 `RB + [X, A, B, LT, RT, Y]` quick-action slots.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WheelSlotBinding {
    /// Retail `spells.2da` Force Power ID (e.g. `26` = Force Wave, `35` = Force Lightning).
    ForcePower(u16),
    /// Canonical lowercase item resref/tag (e.g. `"g_i_medeqpmnt01"`, `"g_w_iongren01"`).
    UseableItem(String),
}

impl WheelSlotBinding {
    #[inline]
    pub fn force_spell_id(&self) -> Option<u16> {
        match self {
            Self::ForcePower(id) => Some(*id),
            Self::UseableItem(_) => None,
        }
    }

    #[inline]
    pub fn item_resref(&self) -> Option<&str> {
        match self {
            Self::ForcePower(_) => None,
            Self::UseableItem(r) => Some(r.as_str()),
        }
    }

    #[inline]
    pub fn matches_item(&self, resref: &str) -> bool {
        matches!(self, Self::UseableItem(r) if r.eq_ignore_ascii_case(resref))
    }
}

/// Tactical sub-role within a page (distinguishes Self/Party Buffs from Enemy Debuffs on `BuffDebuff`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForceSubRole {
    Attack,
    Buff,
    Debuff,
}

/// KOTOR II Force alignment color affinity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForceSpellAlignment {
    Light,
    Universal,
    Dark,
}

impl ForceSpellAlignment {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "LIGHT",
            Self::Universal => "UNIV",
            Self::Dark => "DARK",
        }
    }

    #[inline]
    pub const fn accent_rgba(self) -> [f32; 4] {
        match self {
            Self::Light => [0.24, 0.88, 0.98, 1.0],
            Self::Universal => [0.22, 0.90, 0.78, 1.0],
            Self::Dark => [0.94, 0.30, 0.44, 1.0],
        }
    }
}

/// The 6 gamepad buttons that hold prepared Force spells (`X, A, B, LT, RT, Y`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PreparedSlot {
    X = 0,
    A = 1,
    B = 2,
    Lt = 3,
    Rt = 4,
    Y = 5,
}

impl PreparedSlot {
    /// Canonical order matching the user's spec (`X, A, B, LT, RT, Y`).
    pub const ALL: [Self; 6] = [Self::X, Self::A, Self::B, Self::Lt, Self::Rt, Self::Y];

    /// Visual 2x3 compact dock grid order mirroring physical gamepad ergonomics:
    /// top row `[LT, Y, RT]`, bottom row `[X, A, B]`.
    pub const DOCK_GRID_ORDER: [Self; 6] = [Self::Lt, Self::Y, Self::Rt, Self::X, Self::A, Self::B];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::X),
            1 => Some(Self::A),
            2 => Some(Self::B),
            3 => Some(Self::Lt),
            4 => Some(Self::Rt),
            5 => Some(Self::Y),
            _ => None,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::A => "A",
            Self::B => "B",
            Self::Lt => "LT",
            Self::Rt => "RT",
            Self::Y => "Y",
        }
    }

    #[inline]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::X => "[X]",
            Self::A => "[A]",
            Self::B => "[B]",
            Self::Lt => "[LT]",
            Self::Rt => "[RT]",
            Self::Y => "[Y]",
        }
    }

    #[inline]
    pub const fn token(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::A => "a",
            Self::B => "b",
            Self::Lt => "lt",
            Self::Rt => "rt",
            Self::Y => "y",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "x" => Some(Self::X),
            "a" => Some(Self::A),
            "b" => Some(Self::B),
            "lt" => Some(Self::Lt),
            "rt" => Some(Self::Rt),
            "y" => Some(Self::Y),
            _ => None,
        }
    }

    /// Crisp controller-faithful button tint harmonized with KOTOR II's teal/gold palette.
    #[inline]
    pub const fn accent_rgba(self) -> [f32; 4] {
        match self {
            Self::X => [0.34, 0.80, 1.00, 1.0],  // Xbox X cyan-blue
            Self::A => [0.30, 0.94, 0.56, 1.0],  // Xbox A emerald
            Self::B => [0.98, 0.40, 0.36, 1.0],  // Xbox B crimson-coral
            Self::Lt => [0.28, 0.96, 0.88, 1.0], // KOTOR sea-teal
            Self::Rt => [0.80, 0.56, 1.00, 1.0], // Force violet
            Self::Y => [0.98, 0.84, 0.34, 1.0],  // Xbox Y gold
        }
    }

    /// Maps 1:1 into `player_speeder::SpeederCombatInput::force_power_slot` (`Some(0..=5)`).
    #[inline]
    pub const fn to_speeder_power_slot(self) -> u8 {
        self as u8
    }

    /// Corresponding release-suppression mask bit in [`suppress_bit`].
    #[inline]
    pub const fn suppress_bit(self) -> u16 {
        match self {
            Self::X => suppress_bit::X,
            Self::A => suppress_bit::A,
            Self::B => suppress_bit::B,
            Self::Lt => suppress_bit::LT,
            Self::Rt => suppress_bit::RT,
            Self::Y => suppress_bit::Y,
        }
    }
}

/// Verified retail KOTOR II UI & Force SFX emitted by the wheel state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForceWheelSfx {
    Open,
    Close,
    PageSwap,
    HoverTick,
    Assign,
    Cast,
    ForceChannel,
    Error,
}

impl ForceWheelSfx {
    /// Retail `chitin.key` / `sounds.bif` WAV resref.
    #[inline]
    pub const fn resref(self) -> &'static str {
        match self {
            Self::Open => "gui_open",
            Self::Close => "gui_close",
            Self::PageSwap => "gui_actscroll",
            Self::HoverTick => "gui_click",
            Self::Assign => "gui_actqueue",
            Self::Cast => "gui_actuse",
            Self::ForceChannel => "v_useforce",
            Self::Error => "gui_error",
        }
    }
}

/// Why a neutral-stick `RB + button` quick-cast or quick-use was denied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CastDenyReason {
    SlotEmpty,
    Blocked,
    RestrictedByArmor,
    OnCooldown { remaining_s: f32 },
    InsufficientFp { required: f32, available: f32 },
    ItemOutOfStock,
}

/// Semantic gameplay & UI events emitted by [`ForceWheelState::step_pad`] and mouse handlers.
#[derive(Clone, Debug, PartialEq)]
pub enum ForceWheelAction {
    Opened {
        page: ForceWheelPage,
    },
    Closed,
    /// Brief `RB` tap (`< hold_threshold_secs()`) with no cast, browse, or assignment -> cycle target.
    QuickTapNextTarget,
    PageSwapped {
        page: ForceWheelPage,
    },
    HighlightChanged {
        page: ForceWheelPage,
        wedge_index: Option<usize>,
        binding: Option<WheelSlotBinding>,
    },
    Assigned {
        slot: PreparedSlot,
        binding: WheelSlotBinding,
        swapped_from: Option<PreparedSlot>,
    },
    CastPrepared {
        slot: PreparedSlot,
        spell_id: u16,
        fp_cost: f32,
        from_speeder: bool,
    },
    UsePreparedItem {
        slot: PreparedSlot,
        resref: String,
        kind: UseableItemKind,
        remaining_after: u32,
    },
    CastDenied {
        slot: PreparedSlot,
        binding: Option<WheelSlotBinding>,
        reason: CastDenyReason,
    },
}

/// Per-frame output returned by [`ForceWheelState::step_pad`] and [`ForceWheelState::click_mouse`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForceWheelStepOutput {
    pub actions: Vec<ForceWheelAction>,
    pub sfx: Vec<ForceWheelSfx>,
    pub time_scale: f32,
    pub consumed_pad: bool,
    /// Bitmask of [`suppress_bit`] buttons latched during `RB` chord use that have not yet physically released.
    pub suppressed_buttons_mask: u16,
}

/// Live caster & inventory context passed into `step_pad`, `click_mouse`, and the HUD renderers.
#[derive(Clone, Debug)]
pub struct ForceWheelCastContext {
    pub current_fp: f32,
    pub max_fp: f32,
    /// Force Form FP cost multiplier (`1.0` standard, `< 1.0` Force Mastery/Affinity discount, etc.).
    pub fp_cost_mult: f32,
    /// Remaining global Force cast cooldown in seconds.
    pub gcd_remaining_s: f32,
    /// True when Force casting is disallowed (player dead, knocked down, unarmed cage match, or non-Jedi).
    pub force_blocked: bool,
    /// True when useable item activation is disallowed (player dead, dialog, or modal UI capture).
    pub items_blocked: bool,
    /// True when mounted on `@party-speeder`'s Old Republic utility speeder (casts directly from saddle!).
    pub mounted_on_speeder: bool,
    /// Active chest armor `ForbidItemMask` bit from slot `0x02` (`0` = robes/unarmored, `0x01..=0x20` = armor).
    pub equipped_armor_item_mask: u32,
    /// Optional live `spells.2da` `ForbidItemMask` lookup (`spell_id -> mask`); falls back to
    /// [`default_spell_forbid_item_mask`] when a spell ID is absent from the map.
    pub spell_forbid_masks: HashMap<u16, u32>,
    /// Optional per-spell remaining cooldowns in seconds (`spell_id -> remaining_s`).
    pub spell_cooldowns: HashMap<u16, f32>,
    /// Optional per-item-category remaining cooldowns in seconds (e.g. grenade throw cooldown).
    pub item_cooldowns: HashMap<UseableItemKind, f32>,
    /// Optional per-item-resref remaining cooldowns in seconds (e.g. individual Droid Tech modules `pr_droid_tech_0..3`).
    pub item_resref_cooldowns: HashMap<String, f32>,
}

impl Default for ForceWheelCastContext {
    fn default() -> Self {
        Self {
            current_fp: 140.0,
            max_fp: 180.0,
            fp_cost_mult: 1.0,
            gcd_remaining_s: 0.0,
            force_blocked: false,
            items_blocked: false,
            mounted_on_speeder: false,
            equipped_armor_item_mask: 0,
            spell_forbid_masks: HashMap::new(),
            spell_cooldowns: HashMap::new(),
            item_cooldowns: HashMap::new(),
            item_resref_cooldowns: HashMap::new(),
        }
    }
}

impl ForceWheelCastContext {
    /// Returns the active `spells.2da` `ForbidItemMask` for `spell_id` (live table override if
    /// present, otherwise verified retail KOTOR II fallback).
    pub fn spell_forbid_mask(&self, spell_id: u16) -> u32 {
        self.spell_forbid_masks
            .get(&spell_id)
            .copied()
            .unwrap_or_else(|| default_spell_forbid_item_mask(spell_id))
    }

    /// True when the currently equipped torso armor in slot `0x02` forbids casting `spell_id`
    /// (`equipped_armor_item_mask & spell_forbid_mask(spell_id) != 0`).
    pub fn is_spell_restricted_by_armor(&self, spell_id: u16) -> bool {
        let armor_mask = self.equipped_armor_item_mask & ARMOR_FORBID_ITEM_MASK;
        armor_mask != 0 && (self.spell_forbid_mask(spell_id) & armor_mask) != 0
    }
    /// Effective Force Point cost of `spell_id` after Force Form scaling (minimum `0.0`).
    pub fn effective_fp_cost(&self, spell_id: u16) -> f32 {
        let base = lookup_force_spell(spell_id).map_or(20.0, |m| f32::from(m.base_fp_cost));
        if base <= 0.0 {
            return 0.0;
        }
        (base * self.fp_cost_mult.max(0.25)).round().max(1.0)
    }

    /// Remaining cooldown (seconds) for `spell_id`, taking both per-spell CD and GCD into account.
    pub fn cooldown_remaining_s(&self, spell_id: u16) -> f32 {
        let per = self.spell_cooldowns.get(&spell_id).copied().unwrap_or(0.0);
        per.max(self.gcd_remaining_s).max(0.0)
    }

    /// Remaining cooldown (seconds) for activating a useable item of `kind`.
    pub fn item_cooldown_remaining_s(&self, kind: UseableItemKind) -> f32 {
        self.item_cooldowns.get(&kind).copied().unwrap_or(0.0).max(0.0)
    }

    /// Remaining cooldown (seconds) for a specific useable item entry (`resref` or category CD).
    pub fn item_cooldown_for_entry(&self, resref: &str, kind: UseableItemKind) -> f32 {
        let by_kind = self.item_cooldown_remaining_s(kind);
        let by_resref = self.item_resref_cooldowns.get(resref).copied().unwrap_or(0.0);
        by_kind.max(by_resref).max(0.0)
    }
}

// ============================================================================
// 3. Verified Retail KOTOR II `spells.2da` Force Power Catalog & Deduplication
// ============================================================================

/// Upgrade family for automatic highest-tier deduplication (so obsolete lower tiers never clutter the wheel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ForcePowerChain {
    // --- Attack Page Chains (canonical display order) ---
    Push,
    Lightning,
    WoundKill,
    DrainLife,
    ThrowSaber,
    ForceScream,
    DestroyDroid,
    ForceCrush,
    CrushOpposition,

    // --- Buff / Debuff Page Chains (canonical display order) ---
    Speed,
    Heal,
    Valor,
    ForceAura,
    EnergyResist,
    ForceBarrier,
    ForceResist,
    BattleMeditation,
    Stasis,
    Insanity,
    Plague,
    ForceBreach,
    DrainForce,
    MindTrick,
    BeastTrick,
    DroidTrick,
    ForceSight,
    ForceEnlightenment,
    Revitalize,
    Fury,
    ForceBody,
    InspireFollowers,
}

/// Static retail KOTOR II `spells.2da` metadata for one castable Force power.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForceSpellMeta {
    pub spell_id: u16,
    pub chain: ForcePowerChain,
    pub tier: u8,
    pub max_tier: u8,
    pub page: ForceWheelPage,
    pub sub_role: ForceSubRole,
    pub alignment: ForceSpellAlignment,
    pub name: &'static str,
    pub short_name: &'static str,
    pub tagline: &'static str,
    pub icon_resref: &'static str,
    pub base_fp_cost: u16,
    pub base_cooldown_s: f32,
    /// Optional index into `redeemed_playtest::ForcePower::ALL` (`0..16`) for immediate combat wiring.
    pub redeemed_power_index: Option<u8>,
}

const fn atk(
    spell_id: u16,
    chain: ForcePowerChain,
    tier: u8,
    max_tier: u8,
    alignment: ForceSpellAlignment,
    name: &'static str,
    short_name: &'static str,
    tagline: &'static str,
    icon_resref: &'static str,
    base_fp_cost: u16,
    base_cooldown_s: f32,
    redeemed_power_index: Option<u8>,
) -> ForceSpellMeta {
    ForceSpellMeta {
        spell_id,
        chain,
        tier,
        max_tier,
        page: ForceWheelPage::ForceAttack,
        sub_role: ForceSubRole::Attack,
        alignment,
        name,
        short_name,
        tagline,
        icon_resref,
        base_fp_cost,
        base_cooldown_s,
        redeemed_power_index,
    }
}

const fn buff(
    spell_id: u16,
    chain: ForcePowerChain,
    tier: u8,
    max_tier: u8,
    alignment: ForceSpellAlignment,
    name: &'static str,
    short_name: &'static str,
    tagline: &'static str,
    icon_resref: &'static str,
    base_fp_cost: u16,
    base_cooldown_s: f32,
    redeemed_power_index: Option<u8>,
) -> ForceSpellMeta {
    ForceSpellMeta {
        spell_id,
        chain,
        tier,
        max_tier,
        page: ForceWheelPage::ForceSupport,
        sub_role: ForceSubRole::Buff,
        alignment,
        name,
        short_name,
        tagline,
        icon_resref,
        base_fp_cost,
        base_cooldown_s,
        redeemed_power_index,
    }
}

const fn debuff(
    spell_id: u16,
    chain: ForcePowerChain,
    tier: u8,
    max_tier: u8,
    alignment: ForceSpellAlignment,
    name: &'static str,
    short_name: &'static str,
    tagline: &'static str,
    icon_resref: &'static str,
    base_fp_cost: u16,
    base_cooldown_s: f32,
    redeemed_power_index: Option<u8>,
) -> ForceSpellMeta {
    ForceSpellMeta {
        spell_id,
        chain,
        tier,
        max_tier,
        page: ForceWheelPage::ForceSupport,
        sub_role: ForceSubRole::Debuff,
        alignment,
        name,
        short_name,
        tagline,
        icon_resref,
        base_fp_cost,
        base_cooldown_s,
        redeemed_power_index,
    }
}

impl ForceSpellMeta {
    /// Compact `<= 6`-character label guaranteed to fit inside the `75 x 33 px` bottom-left dock
    /// tiles without awkward mid-word truncation.
    pub const fn dock_short_name(&self) -> &'static str {
        match self.spell_id {
            35 => "LIGHTN",
            27 => "WHIRL",
            4 => "A.THRW",
            160 => "I.SCRM",
            161 => "M.SCRM",
            144..=149 => "CRUSH",
            8 => "B.SPD",
            34 => "K.SPD",
            37 => "M.SPD",
            33 => "K.VAL",
            36 => "M.VAL",
            42 => "E.RES",
            20 => "F.IMM",
            44 => "ST.FLD",
            31 => "INSAN",
            7 => "AFFLCT",
            48 => "SUPPR",
            181 => "M.TRK",
            200 => "CONFUS",
            182 => "B.TRK",
            176 => "SIGHT",
            180 => "ENLGT",
            174 => "I.REV",
            175 => "M.REV",
            _ => self.short_name,
        }
    }
}

/// Complete catalog of active castable KOTOR II `spells.2da` Force powers (`86` verified entries).
/// Strictly excludes pure passives (`162/163` Deflection/Redirection, `156..158` Camouflage,
/// `178/179` Precognition), dialog-only persuasion (`6/14` Affect/Dominate Mind), enemy-only
/// rows (`141..143`), unused rows (`183`), and non-Force species abilities (`270..273`).
pub const FORCE_SPELLS: &[ForceSpellMeta] = &[
    // ==================== ATTACK PAGE ====================
    // Push chain: 23 -> 27 -> 26 (redeemed ForcePower::Push = 0)
    atk(23, ForcePowerChain::Push, 1, 3, ForceSpellAlignment::Universal, "FORCE PUSH", "PUSH", "TELEKINETIC BLAST KNOCKS FOE BACK", "ip_push", 20, 2.5, Some(0)),
    atk(27, ForcePowerChain::Push, 2, 3, ForceSpellAlignment::Universal, "FORCE WHIRLWIND", "WHIRLWIND", "CYCLONE LIFTS AND STUNS TARGET", "ip_whirlwind", 25, 3.5, Some(0)),
    atk(26, ForcePowerChain::Push, 3, 3, ForceSpellAlignment::Universal, "FORCE WAVE", "WAVE", "360 SHOCKWAVE HURLS ALL NEARBY FOES", "ip_wave", 25, 4.8, Some(0)),

    // Lightning chain: 43 -> 35 -> 25 (redeemed ForcePower::Lightning = 1)
    atk(43, ForcePowerChain::Lightning, 1, 3, ForceSpellAlignment::Dark, "SHOCK", "SHOCK", "SITH SPARK BOLT STRIKES ONE FOE", "ip_shock", 20, 2.5, Some(1)),
    atk(35, ForcePowerChain::Lightning, 2, 3, ForceSpellAlignment::Dark, "FORCE LIGHTNING", "LIGHTNING", "ARCING DARK SIDE LIGHTNING CONE", "ip_lightning", 20, 4.0, Some(1)),
    atk(25, ForcePowerChain::Lightning, 3, 3, ForceSpellAlignment::Dark, "FORCE STORM", "STORM", "TEMPEST OF DARK LIGHTNING HITS ALL", "ip_storm", 20, 6.0, Some(1)),

    // Wound / Choke / Kill chain: 50 -> 9 -> 32 (redeemed ForcePower::ForceKill = 7)
    atk(50, ForcePowerChain::WoundKill, 1, 3, ForceSpellAlignment::Dark, "WOUND", "WOUND", "CRUSHING INTERNAL GRIP HARMS TARGET", "ip_wound", 20, 3.5, Some(7)),
    atk(9, ForcePowerChain::WoundKill, 2, 3, ForceSpellAlignment::Dark, "FORCE CHOKE", "CHOKE", "TELEKINETIC STRANGLE WEAKENS FOE", "ip_choke", 20, 4.5, Some(7)),
    atk(32, ForcePowerChain::WoundKill, 3, 3, ForceSpellAlignment::Dark, "FORCE KILL", "KILL", "LETHAL DARK GRIP CRUSHES TARGET", "ip_kill", 20, 5.5, Some(7)),

    // Drain Life / Death Field chain: 15 -> 11 (redeemed ForcePower::DeathField = 12)
    atk(15, ForcePowerChain::DrainLife, 1, 2, ForceSpellAlignment::Dark, "DRAIN LIFE", "DRAIN", "SIPHONS VITALITY FROM ONE TARGET", "ip_drainlife", 25, 4.5, Some(12)),
    atk(11, ForcePowerChain::DrainLife, 2, 2, ForceSpellAlignment::Dark, "DEATH FIELD", "D.FIELD", "AOE VITALITY LEECH HEALS CASTER", "ip_deathfield", 25, 6.0, Some(12)),

    // Throw Lightsaber chain: 49 -> 4
    atk(49, ForcePowerChain::ThrowSaber, 1, 2, ForceSpellAlignment::Universal, "THROW LIGHTSABER", "THROW", "HURLS SPINNING BLADE AT RANGED FOE", "ip_lsthrow", 20, 3.5, None),
    atk(4, ForcePowerChain::ThrowSaber, 2, 2, ForceSpellAlignment::Universal, "ADV THROW SABER", "ADV.THROW", "RICOCHETING BLADE STRIKES 3 FOES", "ip_advlsthrow", 20, 4.0, None),

    // Force Scream chain: 159 -> 160 -> 161 (maps into Insanity/Scream slot 6)
    atk(159, ForcePowerChain::ForceScream, 1, 3, ForceSpellAlignment::Dark, "FORCE SCREAM", "SCREAM", "SONIC SHOCKWAVE HARMS AND WEAKENS", "ip_frcscream01", 25, 4.0, Some(6)),
    atk(160, ForcePowerChain::ForceScream, 2, 3, ForceSpellAlignment::Dark, "IMP FORCE SCREAM", "I.SCREAM", "WIDE SONIC BLAST SHATTERS ATTRIBUTES", "ip_frcscream02", 25, 4.5, Some(6)),
    atk(161, ForcePowerChain::ForceScream, 3, 3, ForceSpellAlignment::Dark, "MASTER SCREAM", "M.SCREAM", "DEVASTATING DARK SONIC WAVE AOE", "ip_frcscream03", 25, 5.5, Some(6)),

    // Destroy Droid chain: 47 -> 12 -> 13 (redeemed ForcePower::DestroyDroid = 13)
    atk(47, ForcePowerChain::DestroyDroid, 1, 3, ForceSpellAlignment::Light, "STUN DROID", "S.DROID", "ION SURGE OVERLOADS ONE DROID", "ip_droidstun", 15, 4.5, Some(13)),
    atk(12, ForcePowerChain::DestroyDroid, 2, 3, ForceSpellAlignment::Light, "DISABLE DROID", "D.DROID", "AOE ION PULSE SHUTS DOWN DROIDS", "ip_droiddisable", 15, 4.5, Some(13)),
    atk(13, ForcePowerChain::DestroyDroid, 3, 3, ForceSpellAlignment::Light, "DESTROY DROID", "X.DROID", "MASSIVE ION BLAST SHATTERS DROIDS", "ip_droiddestroy", 15, 4.5, Some(13)),

    // Force Crush: 177 (maps into ForceKill = 7)
    atk(177, ForcePowerChain::ForceCrush, 1, 1, ForceSpellAlignment::Dark, "FORCE CRUSH", "CRUSH", "LIFT AND IMPLODE FOE WITH DARK FORCE", "ip_forcecrush", 60, 6.5, Some(7)),

    // Crush Opposition I..VI: 144..149
    atk(144, ForcePowerChain::CrushOpposition, 1, 6, ForceSpellAlignment::Dark, "CRUSH OPPOSITION", "CRUSH I", "SITH LORD AURA ERODES FOE MORALE", "ip_crushop01", 20, 5.0, None),
    atk(145, ForcePowerChain::CrushOpposition, 2, 6, ForceSpellAlignment::Dark, "CRUSH OPP II", "CRUSH II", "DARK PRESENCE SAPS ENEMY WILL", "ip_crushop02", 20, 5.0, None),
    atk(146, ForcePowerChain::CrushOpposition, 3, 6, ForceSpellAlignment::Dark, "CRUSH OPP III", "CRUSH III", "CRUSHING DREAD PENALIZES ALL FOES", "ip_crushop03", 20, 5.0, None),
    atk(147, ForcePowerChain::CrushOpposition, 4, 6, ForceSpellAlignment::Dark, "CRUSH OPP IV", "CRUSH IV", "GREATER DARK DREAD BREAKS ENEMIES", "ip_crushop04", 20, 5.0, None),
    atk(148, ForcePowerChain::CrushOpposition, 5, 6, ForceSpellAlignment::Dark, "CRUSH OPP V", "CRUSH V", "OVERWHELMING SITH PRESENCE AOE", "ip_crushop05", 20, 5.0, None),
    atk(149, ForcePowerChain::CrushOpposition, 6, 6, ForceSpellAlignment::Dark, "CRUSH OPP VI", "CRUSH VI", "SUPREME SITH DREAD CRIPPLES FOES", "ip_crushop06", 20, 5.0, None),

    // ==================== BUFF / DEBUFF PAGE ====================
    // Speed chain: 8 -> 34 -> 37 (redeemed ForcePower::Speed = 2)
    buff(8, ForcePowerChain::Speed, 1, 3, ForceSpellAlignment::Universal, "BURST OF SPEED", "B.SPEED", "DOUBLES MOVEMENT SPEED AND DEFENSE", "ip_speedburst", 25, 3.5, Some(2)),
    buff(34, ForcePowerChain::Speed, 2, 3, ForceSpellAlignment::Universal, "KNIGHT SPEED", "K.SPEED", "+1 EXTRA ATTACK AND +4 DEFENSE", "ip_knightspeed", 25, 3.5, Some(2)),
    buff(37, ForcePowerChain::Speed, 3, 3, ForceSpellAlignment::Universal, "MASTER SPEED", "M.SPEED", "+2 EXTRA ATTACKS AND MAX VELOCITY", "ip_masterspeed", 25, 3.5, Some(2)),

    // Cure / Heal / Master Heal chain: 10 -> 28 -> 134 (redeemed ForcePower::Heal = 4)
    buff(10, ForcePowerChain::Heal, 1, 3, ForceSpellAlignment::Light, "CURE", "CURE", "RESTORES PARTY VITALITY VIA FORCE", "ip_cure", 30, 5.0, Some(4)),
    buff(28, ForcePowerChain::Heal, 2, 3, ForceSpellAlignment::Light, "HEAL", "HEAL", "HEALS PARTY AND CLEARS POISON", "ip_heal", 30, 5.0, Some(4)),
    buff(134, ForcePowerChain::Heal, 3, 3, ForceSpellAlignment::Light, "MASTER HEAL", "M.HEAL", "MAJOR PARTY VITALITY RESTORATION", "ip_masterheal", 25, 5.0, Some(4)),

    // Valor chain: 22 -> 33 -> 36 (redeemed ForcePower::Valor = 3)
    buff(22, ForcePowerChain::Valor, 1, 3, ForceSpellAlignment::Light, "FORCE VALOR", "VALOR", "+2 ALL ATTRIBUTES AND SAVES FOR PARTY", "ip_mind", 25, 3.5, Some(3)),
    buff(33, ForcePowerChain::Valor, 2, 3, ForceSpellAlignment::Light, "KNIGHT VALOR", "K.VALOR", "+3 ALL ATTRIBUTES AND POISON IMMUNITY", "ip_knightmind", 25, 3.5, Some(3)),
    buff(36, ForcePowerChain::Valor, 3, 3, ForceSpellAlignment::Light, "MASTER VALOR", "M.VALOR", "+5 ALL ATTRIBUTES AND SAVES FOR PARTY", "ip_mastermind", 25, 3.5, Some(3)),

    // Force Aura / Shield / Armor chain: 18 -> 24 -> 17 (redeemed EnergyRes = 9)
    buff(18, ForcePowerChain::ForceAura, 1, 3, ForceSpellAlignment::Light, "FORCE AURA", "AURA", "+2 DEFENSE AND SAVES WARDING FIELD", "ip_aura", 20, 4.0, Some(9)),
    buff(24, ForcePowerChain::ForceAura, 2, 3, ForceSpellAlignment::Light, "FORCE SHIELD", "SHIELD", "+4 DEFENSE AND SAVES FORCE WARD", "ip_shield", 20, 4.0, Some(9)),
    buff(17, ForcePowerChain::ForceAura, 3, 3, ForceSpellAlignment::Light, "FORCE ARMOR", "ARMOR", "+6 DEFENSE AND SAVES FULL BARRIER", "ip_armor", 20, 4.0, Some(9)),

    // Energy Resistance chain: 42 -> 40 -> 133 (redeemed EnergyRes = 9)
    buff(42, ForcePowerChain::EnergyResist, 1, 3, ForceSpellAlignment::Universal, "ENERGY RESIST", "E.RESIST", "ABSORBS ENERGY AND ELEMENTAL HITS", "ip_resistenergy1", 20, 4.0, Some(9)),
    buff(40, ForcePowerChain::EnergyResist, 2, 3, ForceSpellAlignment::Universal, "IMP ENERGY RES", "I.ERES", "PARTY-WIDE ENERGY DAMAGE ABSORPTION", "ip_resistenergy2", 20, 4.0, Some(9)),
    buff(133, ForcePowerChain::EnergyResist, 3, 3, ForceSpellAlignment::Universal, "MASTER ENRG RES", "M.ERES", "LONG PARTY ENERGY AND HEAT SHIELD", "ip_resistenergy3", 15, 4.0, Some(9)),

    // Force Barrier chain: 135 -> 136 -> 137 (redeemed EnergyRes = 9)
    buff(135, ForcePowerChain::ForceBarrier, 1, 3, ForceSpellAlignment::Light, "FORCE BARRIER", "BARRIER", "ABSORBS PHYSICAL MELEE DAMAGE", "ip_frcbarrier01", 20, 4.0, Some(9)),
    buff(136, ForcePowerChain::ForceBarrier, 2, 3, ForceSpellAlignment::Light, "IMP BARRIER", "I.BARR", "STRONGER KINETIC DAMAGE REDUCTION", "ip_frcbarrier02", 20, 4.0, Some(9)),
    buff(137, ForcePowerChain::ForceBarrier, 3, 3, ForceSpellAlignment::Light, "MASTER BARRIER", "M.BARR", "HEAVY KINETIC SHIELD FOR CASTER", "ip_frcbarrier03", 20, 4.0, Some(9)),

    // Force Resistance / Immunity chain: 41 -> 20 (redeemed ForceRes = 10)
    buff(41, ForcePowerChain::ForceResist, 1, 2, ForceSpellAlignment::Universal, "FORCE RESIST", "F.RES", "WARDS AGAINST HOSTILE FORCE POWERS", "ip_resistforce", 25, 4.0, Some(10)),
    buff(20, ForcePowerChain::ForceResist, 2, 2, ForceSpellAlignment::Universal, "FORCE IMMUNITY", "F.IMMUNE", "HIGH RESISTANCE TO ALL FORCE ATTACKS", "ip_immunity", 25, 4.0, Some(10)),

    // Battle Meditation chain: 138 -> 139 -> 140 (redeemed Valor = 3)
    buff(138, ForcePowerChain::BattleMeditation, 1, 3, ForceSpellAlignment::Universal, "BATTLE MEDITATE", "B.MED", "BOLSTERS ALLIES AND SAPS ENEMY WILL", "ip_battlemed01", 35, 4.5, Some(3)),
    buff(139, ForcePowerChain::BattleMeditation, 2, 3, ForceSpellAlignment::Universal, "IMP BATTLE MED", "I.BMED", "STRONG PARTY ATTACK AND REGEN AURA", "ip_battlemed02", 35, 4.5, Some(3)),
    buff(140, ForcePowerChain::BattleMeditation, 3, 3, ForceSpellAlignment::Universal, "MASTER BAT MED", "M.BMED", "SUPREME BATTLEFIELD COORDINATION", "ip_battlemed03", 35, 4.5, Some(3)),

    // Stun / Stasis / Stasis Field chain: 46 -> 29 -> 44 (redeemed ForcePower::Stasis = 5)
    debuff(46, ForcePowerChain::Stasis, 1, 3, ForceSpellAlignment::Light, "STUN", "STUN", "PARALYZES ONE ORGANIC OPPONENT", "ip_stun", 25, 3.5, Some(5)),
    debuff(29, ForcePowerChain::Stasis, 2, 3, ForceSpellAlignment::Light, "STASIS", "STASIS", "LOCKS TARGET IN FORCE IMMOBILITY", "ip_hold", 25, 4.5, Some(5)),
    debuff(44, ForcePowerChain::Stasis, 3, 3, ForceSpellAlignment::Light, "STASIS FIELD", "ST.FIELD", "AOE PARALYSIS FREEZES ENEMY GROUP", "ip_sleep", 25, 6.0, Some(5)),

    // Fear / Horror / Insanity chain: 16 -> 30 -> 31 (redeemed ForcePower::Insanity = 6)
    debuff(16, ForcePowerChain::Insanity, 1, 3, ForceSpellAlignment::Dark, "FEAR", "FEAR", "TERRIFIES ONE FOE IN PLACE", "ip_fear", 15, 3.5, Some(6)),
    debuff(30, ForcePowerChain::Insanity, 2, 3, ForceSpellAlignment::Dark, "HORROR", "HORROR", "SPREADS DARK TERROR TO SMALL GROUP", "ip_horror", 15, 4.5, Some(6)),
    debuff(31, ForcePowerChain::Insanity, 3, 3, ForceSpellAlignment::Dark, "INSANITY", "INSANITY", "WIDE AOE PANIC SHATTERS ALL FOES", "ip_insanity", 15, 6.0, Some(6)),

    // Slow / Affliction / Plague chain: 45 -> 7 -> 38 (redeemed ForcePower::Plague = 8)
    debuff(45, ForcePowerChain::Plague, 1, 3, ForceSpellAlignment::Dark, "SLOW", "SLOW", "DULLS ENEMY REFLEXES AND DEFENSE", "ip_slow", 20, 5.0, Some(8)),
    debuff(7, ForcePowerChain::Plague, 2, 3, ForceSpellAlignment::Dark, "AFFLICTION", "AFFLICT", "POISONS AND ERODES TARGET STATS", "ip_affliction", 20, 5.0, Some(8)),
    debuff(38, ForcePowerChain::Plague, 3, 3, ForceSpellAlignment::Dark, "PLAGUE", "PLAGUE", "UNRESISTIBLE STAT DRAIN AND SLOW", "ip_plague", 20, 5.0, Some(8)),

    // Force Suppression / Force Breach chain: 48 -> 19 (redeemed ForcePower::ForceBreach = 11)
    debuff(48, ForcePowerChain::ForceBreach, 1, 2, ForceSpellAlignment::Universal, "FORCE SUPPRESS", "SUPPRESS", "CANCELS ENEMY DEFENSIVE FORCE BUFFS", "ip_surpress", 30, 4.5, Some(11)),
    debuff(19, ForcePowerChain::ForceBreach, 2, 2, ForceSpellAlignment::Universal, "FORCE BREACH", "BREACH", "SHATTERS ALL ENEMY FORCE PROTECTIONS", "ip_breach", 30, 4.5, Some(11)),

    // Drain Force chain: 153 -> 154 -> 155 (redeemed DeathField = 12)
    debuff(153, ForcePowerChain::DrainForce, 1, 3, ForceSpellAlignment::Dark, "DRAIN FORCE", "DRN.FP", "STEALS FORCE POINTS FROM TARGET", "ip_drainforce01", 5, 4.0, Some(12)),
    debuff(154, ForcePowerChain::DrainForce, 2, 3, ForceSpellAlignment::Dark, "IMP DRAIN FORCE", "I.DRNFP", "DRAINS FORCE FROM NEARBY ENEMIES", "ip_drainforce02", 5, 4.5, Some(12)),
    debuff(155, ForcePowerChain::DrainForce, 3, 3, ForceSpellAlignment::Dark, "MSTR DRAIN FRC", "M.DRNFP", "AOE FORCE SIPHON REPLENISHES CASTER", "ip_drainforce03", 5, 5.0, Some(12)),

    // Combat Mind Trick / Force Confusion: 181 -> 200 (redeemed ForcePower::MindTrick = 14)
    debuff(181, ForcePowerChain::MindTrick, 1, 2, ForceSpellAlignment::Universal, "MIND TRICK", "M.TRICK", "DAZES FOE INTO BRIEF ALLIANCE", "ip_mindtrick", 20, 5.0, Some(14)),
    debuff(200, ForcePowerChain::MindTrick, 2, 2, ForceSpellAlignment::Universal, "FORCE CONFUSION", "CONFUSE", "TURNS ENEMY AGAINST THEIR ALLIES", "ip_confusion", 30, 5.0, Some(14)),

    // Beast Trick / Beast Confusion: 182 -> 184 (redeemed ForcePower::BeastTrick = 15)
    debuff(182, ForcePowerChain::BeastTrick, 1, 2, ForceSpellAlignment::Universal, "BEAST TRICK", "B.TRICK", "CALMS HOSTILE CREATURES IN COMBAT", "ip_beasttrick", 20, 5.0, Some(15)),
    debuff(184, ForcePowerChain::BeastTrick, 2, 2, ForceSpellAlignment::Universal, "BEAST CONFUSION", "B.CONF", "TURNS HOSTILE BEASTS ON FOES", "ip_beastconf", 30, 5.0, Some(15)),

    // Droid Trick / Droid Confusion: 201 -> 269 (redeemed DestroyDroid = 13)
    debuff(201, ForcePowerChain::DroidTrick, 1, 2, ForceSpellAlignment::Universal, "DROID TRICK", "SCRAM.1", "SCRAMBLES DROID TARGETING LOGIC", "ip_scram01", 0, 4.5, Some(13)),
    debuff(269, ForcePowerChain::DroidTrick, 2, 2, ForceSpellAlignment::Universal, "DROID CONFUSION", "SCRAM.2", "TURNS ENEMY DROID AGAINST ALLIES", "ip_scram03", 0, 5.0, Some(13)),

    // Force Sight: 176
    buff(176, ForcePowerChain::ForceSight, 1, 1, ForceSpellAlignment::Universal, "FORCE SIGHT", "F.SIGHT", "REVEALS ALIGNMENT AND HIDDEN FOES", "ip_forcesight", 15, 3.0, None),

    // Force Enlightenment: 180 (redeemed Valor = 3)
    buff(180, ForcePowerChain::ForceEnlightenment, 1, 1, ForceSpellAlignment::Light, "ENLIGHTENMENT", "ENLIGHT", "CASTS SPEED, ARMOR, AND VALOR AT ONCE", "ip_frcenlight", 30, 6.0, Some(3)),

    // Revitalize chain: 173 -> 174 -> 175 (redeemed Heal = 4)
    buff(173, ForcePowerChain::Revitalize, 1, 3, ForceSpellAlignment::Light, "REVITALIZE", "REVIVE", "REVIVES FALLEN ALLY WITH FORCE", "ip_revital01", 50, 6.0, Some(4)),
    buff(174, ForcePowerChain::Revitalize, 2, 3, ForceSpellAlignment::Light, "IMP REVITALIZE", "I.REVIV", "REVIVES ALLY WITH HIGHER VITALITY", "ip_revital02", 50, 6.0, Some(4)),
    buff(175, ForcePowerChain::Revitalize, 3, 3, ForceSpellAlignment::Light, "MSTR REVITALIZE", "M.REVIV", "REVIVES ALL FALLEN PARTY MEMBERS", "ip_revital03", 50, 6.0, Some(4)),

    // Fury chain: 164 -> 165 -> 166
    buff(164, ForcePowerChain::Fury, 1, 3, ForceSpellAlignment::Dark, "FURY", "FURY", "SITH MARAUDER RAGE BOOSTS MELEE", "ip_fury01", 30, 4.5, None),
    buff(165, ForcePowerChain::Fury, 2, 3, ForceSpellAlignment::Dark, "IMPROVED FURY", "I.FURY", "EXTRA ATTACK AND DARK MELEE POWER", "ip_fury02", 30, 4.5, None),
    buff(166, ForcePowerChain::Fury, 3, 3, ForceSpellAlignment::Dark, "MASTER FURY", "M.FURY", "SUPREME RAGE DAMAGE AND EXTRA STRIKE", "ip_fury03", 30, 4.5, None),

    // Force Body chain: 150 -> 151 -> 152
    buff(150, ForcePowerChain::ForceBody, 1, 3, ForceSpellAlignment::Universal, "FORCE BODY", "F.BODY", "PAYS PART OF FORCE COSTS WITH HP", "ip_forcebody01", 0, 4.0, None),
    buff(151, ForcePowerChain::ForceBody, 2, 3, ForceSpellAlignment::Universal, "IMP FORCE BODY", "I.FBODY", "CHANNELS MORE VITALITY INTO FORCE", "ip_forcebody02", 0, 4.0, None),
    buff(152, ForcePowerChain::ForceBody, 3, 3, ForceSpellAlignment::Universal, "MSTR FORCE BODY", "M.FBODY", "UNLIMITED FORCE VIA VITALITY DRAIN", "ip_forcebody03", 0, 4.0, None),

    // Inspire Followers I..VI: 167..172
    buff(167, ForcePowerChain::InspireFollowers, 1, 6, ForceSpellAlignment::Light, "INSPIRE I", "INSP I", "JEDI MASTER AURA LIFTS PARTY RESOLVE", "ip_inspfol01", 20, 5.0, None),
    buff(168, ForcePowerChain::InspireFollowers, 2, 6, ForceSpellAlignment::Light, "INSPIRE II", "INSP II", "BOLSTERS PARTY ATTACK AND SAVES", "ip_inspfol02", 20, 5.0, None),
    buff(169, ForcePowerChain::InspireFollowers, 3, 6, ForceSpellAlignment::Light, "INSPIRE III", "INSP III", "STRONGER PARTY ACCURACY AND WILL", "ip_inspfol03", 20, 5.0, None),
    buff(170, ForcePowerChain::InspireFollowers, 4, 6, ForceSpellAlignment::Light, "INSPIRE IV", "INSP IV", "RADIANT COMMAND BOOSTS ALL ALLIES", "ip_inspfol04", 20, 5.0, None),
    buff(171, ForcePowerChain::InspireFollowers, 5, 6, ForceSpellAlignment::Light, "INSPIRE V", "INSP V", "GREATER JEDI MASTER AURA FOR PARTY", "ip_inspfol05", 20, 5.0, None),
    buff(172, ForcePowerChain::InspireFollowers, 6, 6, ForceSpellAlignment::Light, "INSPIRE VI", "INSP VI", "SUPREME LIGHT SIDE BATTLE INSPIRATION", "ip_inspfol06", 20, 5.0, None),
];

/// Looks up retail metadata for an active castable KOTOR II Force power `spell_id`.
/// Returns `None` for passives, dialog-only persuasion, enemy-only rows, or unknown IDs.
pub fn lookup_force_spell(spell_id: u16) -> Option<&'static ForceSpellMeta> {
    FORCE_SPELLS.iter().find(|m| m.spell_id == spell_id)
}

/// Maps a `spells.2da` row ID to `(redeemed_playtest::ForcePower::index() as u8, tier)` for
/// direct dispatch into `RedeemedPlaytest::cast_force_power`.
pub fn spell_to_redeemed_power(spell_id: u16) -> Option<(u8, u8)> {
    let meta = lookup_force_spell(spell_id)?;
    let idx = meta.redeemed_power_index?;
    Some((idx, meta.tier.clamp(1, 3)))
}

/// Deduplicates a character's raw `SimPartySnapshot::known_powers` list to the highest unlocked
/// tier per [`ForcePowerChain`], discarding passives and dialog-only powers, sorted canonically.
pub fn dedupe_known_powers(known_spell_ids: &[u16]) -> Vec<&'static ForceSpellMeta> {
    let mut best_by_chain: HashMap<ForcePowerChain, &'static ForceSpellMeta> = HashMap::new();
    for &id in known_spell_ids {
        let Some(meta) = lookup_force_spell(id) else {
            continue;
        };
        best_by_chain
            .entry(meta.chain)
            .and_modify(|cur| {
                if meta.tier > cur.tier {
                    *cur = meta;
                }
            })
            .or_insert(meta);
    }
    let mut out: Vec<&'static ForceSpellMeta> = best_by_chain.into_values().collect();
    out.sort_by_key(|m| m.chain);
    out
}

/// Categorizes deduplicated highest-tier known powers into `(attack_spell_ids, support_spell_ids)`,
/// keeping any currently prepared spells prioritized if a page ever exceeds [`MAX_WHEEL_WEDGES`].
pub fn partition_wheel_pages(
    known_spell_ids: &[u16],
    prepared: &[Option<WheelSlotBinding>; 6],
) -> (Vec<u16>, Vec<u16>) {
    let deduped = dedupe_known_powers(known_spell_ids);
    let is_prepared_spell = |id: u16| {
        prepared
            .iter()
            .any(|slot| matches!(slot, Some(WheelSlotBinding::ForcePower(s)) if *s == id))
    };
    let cap_page = |page: ForceWheelPage| -> Vec<u16> {
        let all: Vec<u16> = deduped
            .iter()
            .filter(|m| m.page == page)
            .map(|m| m.spell_id)
            .collect();
        if all.len() <= MAX_WHEEL_WEDGES {
            return all;
        }
        // Keep prepared spells guaranteed visible, then fill remaining slots in canonical chain order.
        let mut selected: Vec<u16> = Vec::with_capacity(MAX_WHEEL_WEDGES);
        for &id in &all {
            if is_prepared_spell(id) && selected.len() < MAX_WHEEL_WEDGES {
                selected.push(id);
            }
        }
        for &id in &all {
            if !selected.contains(&id) && selected.len() < MAX_WHEEL_WEDGES {
                selected.push(id);
            }
        }
        // Restore canonical chain order around the dial.
        selected.sort_by_key(|&id| lookup_force_spell(id).map(|m| m.chain));
        selected
    };
    (cap_page(ForceWheelPage::ForceAttack), cap_page(ForceWheelPage::ForceSupport))
}

/// Deduplicates live useable items by sanitized resref, sorts canonically by `(kind, resref)`,
/// and caps cleanly to [`MAX_WHEEL_WEDGES`] while guaranteeing every bound item AND at least one
/// representative of every owned [`UseableItemKind`] category remains browseable on the wheel.
pub fn build_balanced_item_wedges(
    items: &[UseableItemEntry],
    prepared: &[Option<WheelSlotBinding>; 6],
) -> Vec<UseableItemEntry> {
    let mut merged: HashMap<String, UseableItemEntry> = HashMap::new();
    for item in items {
        if item.count == 0 {
            continue;
        }
        let Some(clean) = sanitize_item_resref(&item.resref) else {
            continue;
        };
        merged
            .entry(clean.clone())
            .and_modify(|cur| {
                if cur.is_unlimited() || item.is_unlimited() {
                    cur.count = UNLIMITED_ITEM_COUNT;
                } else {
                    cur.count = cur.count.saturating_add(item.count);
                }
            })
            .or_insert_with(|| UseableItemEntry {
                resref: clean,
                name: item.name.clone(),
                short_name: item.short_name.clone(),
                dock_short_name: item.dock_short_name.clone(),
                icon_resref: item.icon_resref.to_ascii_lowercase(),
                kind: item.kind,
                count: item.count,
            });
    }
    let mut all: Vec<UseableItemEntry> = merged.into_values().collect();
    all.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.resref.cmp(&b.resref)));
    if all.len() <= MAX_WHEEL_WEDGES {
        return all;
    }

    let is_prepared_item = |resref: &str| {
        prepared
            .iter()
            .any(|slot| slot.as_ref().is_some_and(|b| b.matches_item(resref)))
    };

    let mut selected: Vec<UseableItemEntry> = Vec::with_capacity(MAX_WHEEL_WEDGES);
    // Tier 1: Currently bound useable items stay guaranteed visible on the wheel.
    for entry in &all {
        if is_prepared_item(&entry.resref) && selected.len() < MAX_WHEEL_WEDGES {
            selected.push(entry.clone());
        }
    }
    // Tier 2: Guarantee at least one representative from every owned UseableItemKind category.
    for entry in &all {
        if selected.len() >= MAX_WHEEL_WEDGES {
            break;
        }
        if !selected.iter().any(|s| s.kind == entry.kind) {
            selected.push(entry.clone());
        }
    }
    // Tier 3: Fill remaining slots up to MAX_WHEEL_WEDGES in canonical order.
    for entry in &all {
        if selected.len() >= MAX_WHEEL_WEDGES {
            break;
        }
        if !selected.iter().any(|s| s.resref == entry.resref) {
            selected.push(entry.clone());
        }
    }
    selected.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.resref.cmp(&b.resref)));
    selected
}

// ============================================================================
// 4. Persistence (`GLOBALVARS.res` `KIND_STRING` + TOML + Binary Packet Codec)
// ============================================================================

/// Encodes the 6 prepared bindings (`X, A, B, LT, RT, Y`) and active page into a compact pure-ASCII
/// string suitable for `GLOBALVARS.res` `KIND_STRING` (`PR_FW_LOADOUT`).
///
/// Format: `"<A|B|I>:<slot0>,<slot1>,<slot2>,<slot3>,<slot4>,<slot5>"` where each slot is:
/// - `"0"` (empty)
/// - `"<u16>"` (Force power `spells.2da` row ID, e.g. `"26"`, `"269"`)
/// - `"I:<resref>"` (Useable item lowercase resref, e.g. `"I:g_i_medeqpmnt01"`, `"I:g_w_iongren01"`)
///
/// 100% backwards-compatible with legacy `"A:26,29,37,28,9,35"` and `"B:269,0,..."` saves!
pub fn encode_prepared_slots_global_string(
    slots: &[Option<WheelSlotBinding>; 6],
    page: ForceWheelPage,
) -> String {
    let tag = page.persist_tag();
    let mut parts: Vec<String> = Vec::with_capacity(6);
    for slot in slots {
        let tok = match slot {
            None => "0".to_string(),
            Some(WheelSlotBinding::ForcePower(id)) => id.to_string(),
            Some(WheelSlotBinding::UseableItem(resref)) => {
                if let Some(clean) = sanitize_item_resref(resref) {
                    format!("I:{clean}")
                } else {
                    "0".to_string()
                }
            }
        };
        parts.push(tok);
    }
    format!("{tag}:{}", parts.join(","))
}

fn parse_global_slot_token(raw: &str) -> Option<Option<WheelSlotBinding>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0" {
        return Some(None);
    }
    if let Some(rest) = trimmed
        .strip_prefix("I:")
        .or_else(|| trimmed.strip_prefix("i:"))
        .or_else(|| trimmed.strip_prefix("item:"))
        .or_else(|| trimmed.strip_prefix("ITEM:"))
    {
        return Some(sanitize_item_resref(rest).map(WheelSlotBinding::UseableItem));
    }
    let id = trimmed.parse::<u16>().ok()?;
    if id == 0 {
        Some(None)
    } else {
        Some(lookup_force_spell(id).map(|_| WheelSlotBinding::ForcePower(id)))
    }
}

/// One party member's serialized 6-button hotkey loadout + active wheel page.
pub type WheelLoadoutEntry = ([Option<WheelSlotBinding>; 6], ForceWheelPage);

/// Sanitizes a stable party member key (`"exile"`, `"kreia"`, `"atton"`, `"t3m4"`, etc.) into
/// pure lowercase ASCII `[a-z0-9_]` (`<= 16` chars).
pub fn sanitize_member_key(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(16)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

/// Decodes a single-character `PR_FW_LOADOUT` payload produced by [`encode_prepared_slots_global_string`]
/// (including legacy Force-only `"A:26,29,37,28,9,35"` / `"B:269,0,..."` strings AND segment 0 of
/// multi-member `"A:...;kreia=B:...;atton=I:..."` strings!).
/// Returns `None` on empty/uninitialized strings or the `"-"` empty-Exile placeholder (so fresh
/// saves run smart auto-fill).
pub fn decode_prepared_slots_global_string(
    raw: &str,
) -> Option<([Option<WheelSlotBinding>; 6], ForceWheelPage)> {
    let primary = raw.split(';').next().unwrap_or("").trim();
    if primary.is_empty() || primary == "-" {
        return None;
    }
    let (prefix, rest) = primary.split_once(':')?;
    let page = match prefix.trim() {
        "A" | "a" => ForceWheelPage::ForceAttack,
        "B" | "b" => ForceWheelPage::ForceSupport,
        "I" | "i" => ForceWheelPage::UseableItems,
        _ => return None,
    };
    let parts: Vec<&str> = rest.split(',').collect();
    if parts.len() != 6 {
        return None;
    }
    let mut slots: [Option<WheelSlotBinding>; 6] = std::array::from_fn(|_| None);
    for (idx, part) in parts.into_iter().enumerate() {
        slots[idx] = parse_global_slot_token(part)?;
    }
    Some((slots, page))
}

/// Encodes the Exile's loadout (segment 0, exact legacy format or `"-"` if not yet initialized)
/// PLUS any configured party members' sticky loadouts (`";<member>=<page>:<slot0..5>"`) into one
/// pure-ASCII `PR_FW_LOADOUT` `KIND_STRING` with ZERO extra globals and 100% legacy compatibility!
pub fn encode_party_loadouts_global_string(
    exile: Option<&WheelLoadoutEntry>,
    companions: &BTreeMap<String, WheelLoadoutEntry>,
) -> String {
    let mut out = match exile {
        Some((slots, page)) => encode_prepared_slots_global_string(slots, *page),
        None => "-".to_string(),
    };
    for (member, (slots, page)) in companions {
        let Some(clean_key) = sanitize_member_key(member) else {
            continue;
        };
        if clean_key == "exile" {
            continue;
        }
        out.push(';');
        out.push_str(&clean_key);
        out.push('=');
        out.push_str(&encode_prepared_slots_global_string(slots, *page));
    }
    out
}

/// Decodes a multi-member `PR_FW_LOADOUT` string (or any legacy single-Exile `"A:..."` / `"B:..."`
/// string) into `(exile_loadout, companion_loadouts)` keyed by stable lowercase member keys
/// (`"kreia"`, `"atton"`, `"t3m4"`, `"baodur"`, `"visas"`, `"mira"`, `"hk47"`, etc.).
pub fn decode_party_loadouts_global_string(
    raw: &str,
) -> (Option<WheelLoadoutEntry>, BTreeMap<String, WheelLoadoutEntry>) {
    let mut segs = raw.split(';');
    let mut exile = segs
        .next()
        .and_then(decode_prepared_slots_global_string);
    let mut companions = BTreeMap::new();
    for seg in segs {
        let trimmed = seg.trim();
        let Some((k_raw, payload)) = trimmed.split_once('=') else {
            continue;
        };
        let Some(key) = sanitize_member_key(k_raw) else {
            continue;
        };
        let Some(decoded) = decode_prepared_slots_global_string(payload) else {
            continue;
        };
        if key == "exile" {
            if exile.is_none() {
                exile = Some(decoded);
            }
        } else {
            companions.insert(key, decoded);
        }
    }
    (exile, companions)
}

/// Writes the Exile + all configured party members' sticky wheel loadouts into `GLOBALVARS.res`
/// under the single `KIND_STRING` key [`GLOBAL_FW_LOADOUT`] (`PR_FW_LOADOUT`, zero new globals).
pub fn save_party_loadouts_to_globals(
    globals: &mut nw_globals::Image,
    exile: Option<&WheelLoadoutEntry>,
    companions: &BTreeMap<String, WheelLoadoutEntry>,
) -> bool {
    if exile.is_none() && companions.is_empty() {
        return false;
    }
    let name = GLOBAL_FW_LOADOUT.as_bytes();
    if nw_globals::find(globals, name).is_none()
        && nw_globals::add(globals, name, nw_globals::KIND_STRING).is_none()
    {
        return false;
    }
    let encoded = encode_party_loadouts_global_string(exile, companions);
    matches!(
        nw_globals::set_value_string(globals, name, encoded.as_bytes()),
        nw_globals::Found::Index(idx) if idx < nw_globals::STRING_SLOTS
    )
}

/// Reads the Exile + all saved party members' sticky wheel loadouts from `GLOBALVARS.res` under
/// [`GLOBAL_FW_LOADOUT`] (`PR_FW_LOADOUT`).
pub fn load_party_loadouts_from_globals(
    globals: &nw_globals::Image,
) -> (Option<WheelLoadoutEntry>, BTreeMap<String, WheelLoadoutEntry>) {
    let (_, bytes_opt) = nw_globals::get_value_string(globals, GLOBAL_FW_LOADOUT.as_bytes());
    let Some(bytes) = bytes_opt else {
        return (None, BTreeMap::new());
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return (None, BTreeMap::new());
    };
    decode_party_loadouts_global_string(text)
}

/// Writes the 6 prepared bindings & page directly into a live `GLOBALVARS.res` table
/// (`tsl_nwscript::commands::globals::Image`) under `KIND_STRING` key [`GLOBAL_FW_LOADOUT`].
/// Allocates the `KIND_STRING` slot if not yet present; returns `true` if stored cleanly.
pub fn save_prepared_slots_to_globals(
    globals: &mut nw_globals::Image,
    slots: &[Option<WheelSlotBinding>; 6],
    page: ForceWheelPage,
) -> bool {
    let name = GLOBAL_FW_LOADOUT.as_bytes();
    if nw_globals::find(globals, name).is_none()
        && nw_globals::add(globals, name, nw_globals::KIND_STRING).is_none()
    {
        return false;
    }
    let encoded = encode_prepared_slots_global_string(slots, page);
    matches!(
        nw_globals::set_value_string(globals, name, encoded.as_bytes()),
        nw_globals::Found::Index(idx) if idx < nw_globals::STRING_SLOTS
    )
}

/// Reads the 6 prepared bindings & page directly from a live `GLOBALVARS.res` table
/// (`tsl_nwscript::commands::globals::Image`) under `KIND_STRING` key [`GLOBAL_FW_LOADOUT`].
/// Returns `None` if absent or empty (fresh save -> run smart auto-fill).
pub fn load_prepared_slots_from_globals(
    globals: &nw_globals::Image,
) -> Option<([Option<WheelSlotBinding>; 6], ForceWheelPage)> {
    let (_, bytes_opt) = nw_globals::get_value_string(globals, GLOBAL_FW_LOADOUT.as_bytes());
    let bytes = bytes_opt?;
    let text = std::str::from_utf8(&bytes).ok()?;
    decode_prepared_slots_global_string(text)
}

/// Compact non-`GLOBALVARS` binary encoder packing Force spell IDs (`X, A, B, LT, RT, Y`)
/// and active Force page into `(i32, i32)` (e.g. for co-op network packets or binary sidecar state).
/// Do NOT pass these 31-bit ints to `GLOBALVARS.res` `KIND_NUMBER` (which is 1 byte); use
/// [`save_prepared_slots_to_globals`] / [`load_prepared_slots_from_globals`] (`KIND_STRING`) instead!
pub fn encode_prepared_slots(slots: [Option<u16>; 6], page: ForceWheelPage) -> (i32, i32) {
    let pack3 = |s0: Option<u16>, s1: Option<u16>, s2: Option<u16>| -> i32 {
        let v0 = u32::from(s0.unwrap_or(0)) & SPELL_ID_MASK;
        let v1 = (u32::from(s1.unwrap_or(0)) & SPELL_ID_MASK) << 10;
        let v2 = (u32::from(s2.unwrap_or(0)) & SPELL_ID_MASK) << 20;
        (v0 | v1 | v2) as i32
    };
    let a = pack3(slots[0], slots[1], slots[2]) | PACKED_SENTINEL_BIT;
    let mut b = pack3(slots[3], slots[4], slots[5]);
    if page == ForceWheelPage::ForceSupport {
        b |= PACKED_PAGE_BIT;
    }
    (a, b)
}

/// Decodes a compact binary `(i32, i32)` pair produced by [`encode_prepared_slots`].
/// Returns `None` if uninitialized (`0, 0`).
pub fn decode_prepared_slots(a: i32, b: i32) -> Option<([Option<u16>; 6], ForceWheelPage)> {
    if a == 0 && b == 0 {
        return None;
    }
    if (a & PACKED_SENTINEL_BIT) == 0 {
        return None;
    }
    let unpack = |word: i32, shift: u32| -> Option<u16> {
        let raw = ((word as u32) >> shift) & SPELL_ID_MASK;
        if raw == 0 {
            None
        } else {
            let id = raw as u16;
            lookup_force_spell(id).map(|_| id)
        }
    };
    let slots = [
        unpack(a, 0),
        unpack(a, 10),
        unpack(a, 20),
        unpack(b, 0),
        unpack(b, 10),
        unpack(b, 20),
    ];
    let page = if (b & PACKED_PAGE_BIT) != 0 {
        ForceWheelPage::ForceSupport
    } else {
        ForceWheelPage::ForceAttack
    };
    Some((slots, page))
}

/// Serializes the 6 prepared bindings & page into clean pure-ASCII TOML section text.
pub fn encode_prepared_slots_toml(
    slots: &[Option<WheelSlotBinding>; 6],
    page: ForceWheelPage,
) -> String {
    let mut out = String::from("[force_wheel]\n");
    out.push_str(match page {
        ForceWheelPage::ForceAttack => "page = \"force_attack\"\n",
        ForceWheelPage::ForceSupport => "page = \"force_support\"\n",
        ForceWheelPage::UseableItems => "page = \"useable_items\"\n",
    });
    for slot in PreparedSlot::ALL {
        match &slots[slot.index()] {
            None => out.push_str(&format!("slot_{} = 0\n", slot.token())),
            Some(WheelSlotBinding::ForcePower(id)) => {
                out.push_str(&format!("slot_{} = {}\n", slot.token(), id));
            }
            Some(WheelSlotBinding::UseableItem(resref)) => {
                if let Some(clean) = sanitize_item_resref(resref) {
                    out.push_str(&format!("slot_{} = \"item:{}\"\n", slot.token(), clean));
                } else {
                    out.push_str(&format!("slot_{} = 0\n", slot.token()));
                }
            }
        }
    }
    out
}

/// Parses a `[force_wheel]` TOML block produced by [`encode_prepared_slots_toml`] (including
/// legacy `"attack"` / `"buff_debuff"` page names and numeric Force spell slots).
pub fn decode_prepared_slots_toml(
    text: &str,
) -> Option<([Option<WheelSlotBinding>; 6], ForceWheelPage)> {
    let mut in_section = false;
    let mut saw_any = false;
    let mut page = ForceWheelPage::ForceAttack;
    let mut slots: [Option<WheelSlotBinding>; 6] = std::array::from_fn(|_| None);
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line.eq_ignore_ascii_case("[force_wheel]");
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().trim_matches('"');
        if key == "page" {
            saw_any = true;
            page = if val.eq_ignore_ascii_case("buff_debuff") || val.eq_ignore_ascii_case("force_support") {
                ForceWheelPage::ForceSupport
            } else if val.eq_ignore_ascii_case("useable_items") || val.eq_ignore_ascii_case("items") {
                ForceWheelPage::UseableItems
            } else {
                ForceWheelPage::ForceAttack
            };
        } else if let Some(tok) = key.strip_prefix("slot_")
            && let Some(slot) = PreparedSlot::parse_token(tok)
            && let Some(parsed) = parse_global_slot_token(val)
        {
            saw_any = true;
            slots[slot.index()] = parsed;
        }
    }
    saw_any.then_some((slots, page))
}

// ============================================================================
// 5. Hold-`RB` Radial Force & Useable Items Wheel State Machine
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
struct SlotFlash {
    slot: PreparedSlot,
    binding: WheelSlotBinding,
    remaining_s: f32,
}

/// Complete state machine for the Hold-`RB` Radial Force & Useable Items Wheel and 6-button hotkey dock.
#[derive(Clone, Debug)]
pub struct ForceWheelState {
    rb_held: bool,
    open: bool,
    bloom_01: f32,
    page: ForceWheelPage,
    attack_wedges: Vec<u16>,
    support_wedges: Vec<u16>,
    item_wedges: Vec<UseableItemEntry>,
    live_items: HashMap<String, UseableItemEntry>,
    remembered_items: HashMap<String, UseableItemEntry>,
    prepared: [Option<WheelSlotBinding>; 6],
    initialized_loadout: bool,
    highlighted_wedge: Option<usize>,
    stick_aim_dir: Option<(f32, f32)>,
    hold_elapsed_s: f32,
    /// Optional per-instance hold delay override in milliseconds (`None` follows live option).
    hold_threshold_override_ms: Option<u32>,
    browsed_this_hold: bool,
    action_taken_this_hold: bool,
    /// Latches any `X/A/B/LT/RT/Y`, `D-Pad`, or `R3` button pressed while `RB` was active until
    /// that button physically releases (preventing early-`RB`-release combat leaks!).
    suppressed_release_mask: u16,
    // Previous gamepad state for crisp edge detection
    prev_rb: bool,
    prev_buttons: u32,
    prev_lt: bool,
    prev_rt: bool,
    prev_hat: Option<u16>,
    // Visual animation timers
    assign_flash: Option<SlotFlash>,
    cast_flash: Option<SlotFlash>,
    page_flip_flash_s: f32,
    clock_s: f32,
}

impl Default for ForceWheelState {
    fn default() -> Self {
        Self::new()
    }
}

impl ForceWheelState {
    pub fn new() -> Self {
        Self {
            rb_held: false,
            open: false,
            bloom_01: 0.0,
            page: ForceWheelPage::ForceAttack,
            attack_wedges: Vec::new(),
            support_wedges: Vec::new(),
            item_wedges: Vec::new(),
            live_items: HashMap::new(),
            remembered_items: HashMap::new(),
            prepared: std::array::from_fn(|_| None),
            initialized_loadout: false,
            highlighted_wedge: None,
            stick_aim_dir: None,
            hold_elapsed_s: 0.0,
            hold_threshold_override_ms: None,
            browsed_this_hold: false,
            action_taken_this_hold: false,
            suppressed_release_mask: 0,
            prev_rb: false,
            prev_buttons: 0,
            prev_lt: false,
            prev_rt: false,
            prev_hat: None,
            assign_flash: None,
            cast_flash: None,
            page_flip_flash_s: 0.0,
            clock_s: 0.0,
        }
    }

    /// Effective `RB` hold arm threshold in milliseconds (per-instance override if set, else live option).
    #[inline]
    pub fn hold_threshold_ms(&self) -> u32 {
        self.hold_threshold_override_ms
            .map(clamp_rb_hold_ms)
            .unwrap_or_else(live_rb_hold_threshold_ms)
    }

    /// Effective `RB` hold arm threshold in seconds (`0.05..=2.00`, default `1.00`).
    #[inline]
    pub fn hold_threshold_secs(&self) -> f32 {
        self.hold_threshold_ms() as f32 / 1000.0
    }

    /// Overrides this wheel instance's `RB` hold arm threshold in milliseconds (`50..=2000`).
    #[inline]
    pub fn set_hold_threshold_ms(&mut self, ms: u32) {
        self.hold_threshold_override_ms = Some(clamp_rb_hold_ms(ms));
    }

    /// Overrides this wheel instance's `RB` hold arm threshold in seconds (`0.05..=2.00`).
    #[inline]
    pub fn set_hold_threshold_secs(&mut self, secs: f32) {
        let ms = if secs.is_finite() {
            (secs * 1000.0).round().clamp(
                RB_HOLD_ARM_THRESHOLD_MIN_MS as f32,
                RB_HOLD_ARM_THRESHOLD_MAX_MS as f32,
            ) as u32
        } else {
            RB_HOLD_ARM_THRESHOLD_DEFAULT_MS
        };
        self.hold_threshold_override_ms = Some(clamp_rb_hold_ms(ms));
    }

    /// Clears any per-instance override so this wheel follows the live global option again.
    #[inline]
    pub fn clear_hold_threshold_override(&mut self) {
        self.hold_threshold_override_ms = None;
    }

    /// True while `RB` is physically held (including the `< threshold` zero-flash quick-cast grace window).
    #[inline]
    pub fn is_rb_held(&self) -> bool {
        self.rb_held
    }

    /// True once the Radial Wheel has armed open (`>= hold_threshold_secs()` hold).
    #[inline]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// True when the active character knows at least one castable Force power.
    #[inline]
    pub fn has_force_powers(&self) -> bool {
        !self.attack_wedges.is_empty() || !self.support_wedges.is_empty()
    }

    /// True when at least one Force power OR useable item is available on any wheel page.
    #[inline]
    pub fn has_any_wedges(&self) -> bool {
        self.has_force_powers() || !self.item_wedges.is_empty()
    }

    /// True when at least one of the 6 quick-action buttons holds a Force power or useable item binding.
    #[inline]
    pub fn has_any_bound_slots(&self) -> bool {
        self.prepared.iter().any(Option::is_some)
    }

    /// Bitmask of [`suppress_bit`] buttons pressed while `RB` was active that are still physically
    /// held down (safe to query after `RB` is released to block leaked `B`/`LT`/`RT`/`D-Pad` actions).
    #[inline]
    pub fn suppressed_combat_buttons_mask(&self) -> u16 {
        self.suppressed_release_mask
    }

    /// Returns `true` if any button in `bit_mask` (from [`suppress_bit`]) is currently release-suppressed.
    #[inline]
    pub fn is_button_suppressed(&self, bit_mask: u16) -> bool {
        (self.suppressed_release_mask & bit_mask) != 0
    }

    /// Convenience check for whether a specific prepared button (`X, A, B, LT, RT, Y`) is release-suppressed.
    #[inline]
    pub fn is_slot_suppressed(&self, slot: PreparedSlot) -> bool {
        self.is_button_suppressed(slot.suppress_bit())
    }

    /// Returns a sanitized copy of `frame` with every release-suppressed button, analog trigger
    /// (`LT`/`RT`), `R3`, and `D-Pad` direction zeroed out so downstream combat/input code (`play_input.rs`
    /// / `redeemed_playtest.rs`) never sees a leaked dodge (`B`), parry (`LT`), or party-switch (`RT`).
    pub fn mask_pad_frame(&self, frame: &PadFrame) -> PadFrame {
        let m = self.suppressed_release_mask;
        if m == 0 {
            return *frame;
        }
        let mut out = *frame;
        if (m & suppress_bit::X) != 0 {
            out.buttons &= !(1 << pad_btn::X);
        }
        if (m & suppress_bit::A) != 0 {
            out.buttons &= !(1 << pad_btn::A);
        }
        if (m & suppress_bit::B) != 0 {
            out.buttons &= !(1 << pad_btn::B);
        }
        if (m & suppress_bit::Y) != 0 {
            out.buttons &= !(1 << pad_btn::Y);
        }
        if (m & suppress_bit::R3) != 0 {
            out.buttons &= !(1 << pad_btn::RIGHT_STICK);
        }
        if (m & suppress_bit::LT) != 0 {
            out.triggers.0 = 0.0;
        }
        if (m & suppress_bit::RT) != 0 {
            out.triggers.1 = 0.0;
        }
        if let Some(h) = out.hat {
            let up = matches!(h, 0 | 45 | 315) && (m & suppress_bit::DPAD_UP) == 0;
            let right = matches!(h, 45 | 90 | 135) && (m & suppress_bit::DPAD_RIGHT) == 0;
            let down = matches!(h, 135 | 180 | 225) && (m & suppress_bit::DPAD_DOWN) == 0;
            let left = matches!(h, 225 | 270 | 315) && (m & suppress_bit::DPAD_LEFT) == 0;
            out.hat = match (up, right, down, left) {
                (true, false, false, false) => Some(0),
                (true, true, false, false) => Some(45),
                (false, true, false, false) => Some(90),
                (false, true, true, false) => Some(135),
                (false, false, true, false) => Some(180),
                (false, false, true, true) => Some(225),
                (false, false, false, true) => Some(270),
                (true, false, false, true) => Some(315),
                _ => None,
            };
        }
        out
    }

    /// True while open or smoothly closing its bloom fade (`bloom_01 > 0.01`).
    #[inline]
    pub fn is_visible(&self) -> bool {
        self.open || self.bloom_01 > 0.01
    }

    /// Smooth `0.0..=1.0` bloom factor for overlay rendering.
    #[inline]
    pub fn bloom_01(&self) -> f32 {
        self.bloom_01
    }

    /// Tactical time-dilation scale (`0.20x` while open, `1.0x` once `RB` is released).
    #[inline]
    pub fn requested_time_scale(&self) -> f32 {
        if self.open { FORCE_WHEEL_TIME_SCALE } else { 1.0 }
    }

    #[inline]
    pub fn active_page(&self) -> ForceWheelPage {
        self.page
    }

    /// Force spell IDs on `ForceAttack` or `ForceSupport` (`&[]` on `UseableItems`).
    #[inline]
    pub fn wedges_for_page(&self, page: ForceWheelPage) -> &[u16] {
        match page {
            ForceWheelPage::ForceAttack => &self.attack_wedges,
            ForceWheelPage::ForceSupport => &self.support_wedges,
            ForceWheelPage::UseableItems => &[],
        }
    }

    /// Owned useable item entries currently displayed on the `USEABLE ITEMS` wheel page.
    #[inline]
    pub fn item_wedges(&self) -> &[UseableItemEntry] {
        &self.item_wedges
    }

    /// Number of radial wedges on `page`.
    #[inline]
    pub fn wedge_count_for_page(&self, page: ForceWheelPage) -> usize {
        match page {
            ForceWheelPage::ForceAttack => self.attack_wedges.len(),
            ForceWheelPage::ForceSupport => self.support_wedges.len(),
            ForceWheelPage::UseableItems => self.item_wedges.len(),
        }
    }

    /// Number of radial wedges on the currently active page.
    #[inline]
    pub fn active_wedge_count(&self) -> usize {
        self.wedge_count_for_page(self.page)
    }

    #[inline]
    pub fn highlighted_wedge(&self) -> Option<usize> {
        self.highlighted_wedge
    }

    #[inline]
    pub fn highlighted_spell(&self) -> Option<u16> {
        let idx = self.highlighted_wedge?;
        self.wedges_for_page(self.page).get(idx).copied()
    }

    #[inline]
    pub fn highlighted_item(&self) -> Option<&UseableItemEntry> {
        if self.page != ForceWheelPage::UseableItems {
            return None;
        }
        let idx = self.highlighted_wedge?;
        self.item_wedges.get(idx)
    }

    /// Returns the highlighted Force power OR Useable item on the currently active wheel page.
    pub fn highlighted_binding(&self) -> Option<WheelSlotBinding> {
        match self.page {
            ForceWheelPage::ForceAttack | ForceWheelPage::ForceSupport => {
                self.highlighted_spell().map(WheelSlotBinding::ForcePower)
            }
            ForceWheelPage::UseableItems => self
                .highlighted_item()
                .map(|it| WheelSlotBinding::UseableItem(it.resref.clone())),
        }
    }

    #[inline]
    pub fn stick_aim_dir(&self) -> Option<(f32, f32)> {
        self.stick_aim_dir
    }

    /// Returns the 6 mixed prepared hotkey bindings (`X, A, B, LT, RT, Y`).
    #[inline]
    pub fn prepared_bindings(&self) -> &[Option<WheelSlotBinding>; 6] {
        &self.prepared
    }

    /// Resolves live metadata & stack count (`0` if out of stock) for any bound useable item resref.
    pub fn resolve_item_entry(&self, resref: &str) -> UseableItemEntry {
        let key = sanitize_item_resref(resref).unwrap_or_else(|| resref.to_ascii_lowercase());
        if let Some(live) = self.live_items.get(&key) {
            return live.clone();
        }
        if let Some(rem) = self.remembered_items.get(&key) {
            let mut copy = rem.clone();
            copy.count = 0;
            return copy;
        }
        infer_useable_item_fallback(&key)
    }

    /// Returns live remaining stack/charge count (`0` when out of stock) for `resref`.
    pub fn resolve_item_count(&self, resref: &str) -> u32 {
        let key = sanitize_item_resref(resref).unwrap_or_else(|| resref.to_ascii_lowercase());
        self.live_items.get(&key).map_or(0, |it| it.count)
    }

    /// Returns which prepared button (`X, A, B, LT, RT, Y`), if any, currently holds `spell_id`
    /// (or any tier of the same Force power chain).
    pub fn slot_for_spell(&self, spell_id: u16) -> Option<PreparedSlot> {
        let target_chain = lookup_force_spell(spell_id).map(|m| m.chain);
        for slot in PreparedSlot::ALL {
            if let Some(WheelSlotBinding::ForcePower(bound)) = &self.prepared[slot.index()] {
                if *bound == spell_id {
                    return Some(slot);
                }
                if let (Some(tc), Some(bm)) = (target_chain, lookup_force_spell(*bound))
                    && bm.chain == tc
                {
                    return Some(slot);
                }
            }
        }
        None
    }

    /// Returns which prepared button (`X, A, B, LT, RT, Y`), if any, currently holds useable item `resref`.
    pub fn slot_for_item(&self, resref: &str) -> Option<PreparedSlot> {
        for slot in PreparedSlot::ALL {
            if self.prepared[slot.index()]
                .as_ref()
                .is_some_and(|b| b.matches_item(resref))
            {
                return Some(slot);
            }
        }
        None
    }

    /// Returns which prepared button (`X, A, B, LT, RT, Y`) currently holds `binding` (matching Force chains or item resref).
    pub fn slot_for_binding(&self, binding: &WheelSlotBinding) -> Option<PreparedSlot> {
        match binding {
            WheelSlotBinding::ForcePower(id) => self.slot_for_spell(*id),
            WheelSlotBinding::UseableItem(resref) => self.slot_for_item(resref),
        }
    }

    /// True once this wheel's 6-slot loadout has been initialized (auto-filled or loaded).
    #[inline]
    pub fn is_initialized_loadout(&self) -> bool {
        self.initialized_loadout
    }

    /// Captures the current 6-slot loadout + active page for per-party-member switching.
    pub fn save_loadout_snapshot(&self) -> ([Option<WheelSlotBinding>; 6], ForceWheelPage, bool) {
        (self.prepared.clone(), self.page, self.initialized_loadout)
    }

    /// Restores a previously saved per-party-member loadout snapshot (or resets fresh when `initialized == false`).
    pub fn restore_loadout_snapshot(
        &mut self,
        slots: [Option<WheelSlotBinding>; 6],
        page: ForceWheelPage,
        initialized: bool,
    ) {
        self.prepared = slots;
        self.page = page;
        self.initialized_loadout = initialized;
        self.attack_wedges.clear();
        self.support_wedges.clear();
        self.item_wedges.clear();
        self.live_items.clear();
        self.highlighted_wedge = None;
        self.stick_aim_dir = None;
    }

    fn ingest_useable_items(&mut self, items: &[UseableItemEntry]) {
        // Zero out counts on previously remembered items; live inventory will refresh owned entries.
        for rem in self.remembered_items.values_mut() {
            rem.count = 0;
        }
        self.live_items.clear();
        for item in items {
            let Some(clean) = sanitize_item_resref(&item.resref) else {
                continue;
            };
            let normalized = UseableItemEntry {
                resref: clean.clone(),
                name: item.name.clone(),
                short_name: item.short_name.clone(),
                dock_short_name: item.dock_short_name.clone(),
                icon_resref: item.icon_resref.to_ascii_lowercase(),
                kind: item.kind,
                count: item.count,
            };
            self.remembered_items.insert(clean.clone(), normalized.clone());
            if normalized.count > 0 {
                self.live_items
                    .entry(clean)
                    .and_modify(|cur| {
                        if cur.is_unlimited() || normalized.is_unlimited() {
                            cur.count = UNLIMITED_ITEM_COUNT;
                        } else {
                            cur.count = cur.count.saturating_add(normalized.count);
                        }
                    })
                    .or_insert(normalized);
            }
        }
    }

    /// Atomically syncs both known Force powers AND owned useable items for the active character.
    /// Preferred on full snapshot / party-switch syncs so smart first-time auto-fill sees BOTH
    /// the character's Force powers and their useable items at once without any cross-character bleed.
    pub fn sync_known_powers_and_items(
        &mut self,
        known_spell_ids: &[u16],
        items: &[UseableItemEntry],
    ) {
        self.ingest_useable_items(items);
        let deduped = dedupe_known_powers(known_spell_ids);
        let chain_best: HashMap<ForcePowerChain, u16> =
            deduped.iter().map(|m| (m.chain, m.spell_id)).collect();

        // Upgrade or prune ForcePower bindings cleanly; preserve UseableItem bindings untouched!
        for slot in PreparedSlot::ALL {
            if let Some(WheelSlotBinding::ForcePower(bound_id)) = self.prepared[slot.index()] {
                self.prepared[slot.index()] = lookup_force_spell(bound_id)
                    .and_then(|m| chain_best.get(&m.chain).copied())
                    .map(WheelSlotBinding::ForcePower);
            }
        }

        let all_live: Vec<UseableItemEntry> = self.live_items.values().cloned().collect();
        self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);

        if !self.initialized_loadout {
            if !deduped.is_empty() {
                self.auto_fill_prepared_from(&deduped);
                self.fill_empty_slots_from_items();
                self.initialized_loadout = true;
            } else if !self.item_wedges.is_empty() {
                self.fill_empty_slots_from_items();
                self.initialized_loadout = true;
            }
        } else if deduped.is_empty()
            && !self.item_wedges.is_empty()
            && self.prepared.iter().all(Option::is_none)
        {
            self.fill_empty_slots_from_items();
        }

        let (atk, sup) = partition_wheel_pages(known_spell_ids, &self.prepared);
        self.attack_wedges = atk;
        self.support_wedges = sup;
        self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);

        if !self.has_force_powers() && !self.item_wedges.is_empty() {
            self.page = ForceWheelPage::UseableItems;
        }
        self.clamp_highlight_to_active_page();
    }

    /// Syncs the Force wheel pages and Force-power bindings with the active character's `known_powers`.
    /// - Automatically upgrades any Force binding whose chain gained a higher tier (e.g., Push -> Wave).
    /// - Removes any Force binding no longer known by the active character, while **strictly preserving**
    ///   all bound [`WheelSlotBinding::UseableItem`] slots!
    /// - On first initialization (`!initialized_loadout`), runs smart auto-fill across `X, A, B, LT, RT, Y`.
    /// - When a non-Force character (`known_spell_ids` has 0 castable Force powers) owns useable items,
    ///   defaults cleanly onto [`ForceWheelPage::UseableItems`].
    pub fn sync_known_powers(&mut self, known_spell_ids: &[u16]) {
        let deduped = dedupe_known_powers(known_spell_ids);
        let chain_best: HashMap<ForcePowerChain, u16> =
            deduped.iter().map(|m| (m.chain, m.spell_id)).collect();

        // Upgrade or prune ForcePower bindings cleanly; preserve UseableItem bindings untouched!
        for slot in PreparedSlot::ALL {
            if let Some(WheelSlotBinding::ForcePower(bound_id)) = self.prepared[slot.index()] {
                self.prepared[slot.index()] = lookup_force_spell(bound_id)
                    .and_then(|m| chain_best.get(&m.chain).copied())
                    .map(WheelSlotBinding::ForcePower);
            }
        }

        let (atk, sup) = partition_wheel_pages(known_spell_ids, &self.prepared);
        self.attack_wedges = atk;
        self.support_wedges = sup;

        if !self.initialized_loadout && !deduped.is_empty() {
            self.auto_fill_prepared_from(&deduped);
            self.fill_empty_slots_from_items();
            self.initialized_loadout = true;
            let (atk2, sup2) = partition_wheel_pages(known_spell_ids, &self.prepared);
            self.attack_wedges = atk2;
            self.support_wedges = sup2;
            if !self.live_items.is_empty() {
                let all_live: Vec<UseableItemEntry> = self.live_items.values().cloned().collect();
                self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);
            }
        }

        if !self.has_force_powers() && !self.item_wedges.is_empty() {
            self.page = ForceWheelPage::UseableItems;
        }
        self.clamp_highlight_to_active_page();
    }

    /// Syncs the `USEABLE ITEMS` wheel page and live stack/charge counts (`xN`) from inventory.
    /// - Bound useable items that reach `x0` remain bound in `prepared` (greyed out via `remembered_items`)
    ///   so looting more later immediately restores the hotkey!
    /// - Non-Force companions (Atton, Bao-Dur, Mira, HK-47, T3-M4, Mandalore, G0-T0) default straight onto
    ///   [`ForceWheelPage::UseableItems`] and auto-fill smart item hotkeys on first sync!
    pub fn sync_useable_items(&mut self, items: &[UseableItemEntry]) {
        self.ingest_useable_items(items);

        let all_live: Vec<UseableItemEntry> = self.live_items.values().cloned().collect();
        self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);

        if !self.initialized_loadout && !self.item_wedges.is_empty() {
            self.fill_empty_slots_from_items();
            self.initialized_loadout = true;
            self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);
        } else if !self.has_force_powers()
            && !self.item_wedges.is_empty()
            && self.prepared.iter().all(Option::is_none)
        {
            self.fill_empty_slots_from_items();
            self.item_wedges = build_balanced_item_wedges(&all_live, &self.prepared);
        }

        if !self.has_force_powers() && !self.item_wedges.is_empty() {
            self.page = ForceWheelPage::UseableItems;
        }
        self.clamp_highlight_to_active_page();
    }

    fn clamp_highlight_to_active_page(&mut self) {
        if let Some(idx) = self.highlighted_wedge {
            let count = self.active_wedge_count();
            if count == 0 {
                self.highlighted_wedge = None;
            } else if idx >= count {
                self.highlighted_wedge = Some(count - 1);
            }
        }
    }

    /// Smart default auto-fill across `X, A, B, LT, RT, Y` from the active character's known powers
    /// (and owned useable items for any remaining empty slots).
    pub fn auto_fill_prepared(&mut self, known_spell_ids: &[u16]) {
        let deduped = dedupe_known_powers(known_spell_ids);
        self.auto_fill_prepared_from(&deduped);
        self.fill_empty_slots_from_items();
        self.initialized_loadout = true;
        let (atk, sup) = partition_wheel_pages(known_spell_ids, &self.prepared);
        self.attack_wedges = atk;
        self.support_wedges = sup;
    }

    fn auto_fill_prepared_from(&mut self, deduped: &[&'static ForceSpellMeta]) {
        self.prepared = std::array::from_fn(|_| None);
        let mut used_chains: Vec<ForcePowerChain> = Vec::with_capacity(6);

        let mut pick_first = |preferred: &[ForcePowerChain]| -> Option<WheelSlotBinding> {
            for &chain in preferred {
                if !used_chains.contains(&chain)
                    && let Some(meta) = deduped.iter().find(|m| m.chain == chain)
                {
                    used_chains.push(chain);
                    return Some(WheelSlotBinding::ForcePower(meta.spell_id));
                }
            }
            for meta in deduped {
                if !used_chains.contains(&meta.chain) {
                    used_chains.push(meta.chain);
                    return Some(WheelSlotBinding::ForcePower(meta.spell_id));
                }
            }
            None
        };

        // X: Primary offensive strike
        self.prepared[PreparedSlot::X.index()] = pick_first(&[
            ForcePowerChain::Lightning,
            ForcePowerChain::Push,
            ForcePowerChain::WoundKill,
            ForcePowerChain::ThrowSaber,
            ForcePowerChain::ForceScream,
            ForcePowerChain::DestroyDroid,
            ForcePowerChain::DrainLife,
            ForcePowerChain::ForceCrush,
        ]);
        // Y: Secondary offensive / AoE strike
        self.prepared[PreparedSlot::Y.index()] = pick_first(&[
            ForcePowerChain::Push,
            ForcePowerChain::Lightning,
            ForcePowerChain::DrainLife,
            ForcePowerChain::WoundKill,
            ForcePowerChain::ForceCrush,
            ForcePowerChain::ThrowSaber,
            ForcePowerChain::ForceScream,
            ForcePowerChain::DestroyDroid,
        ]);
        // A: Crowd control or core combat tempo buff
        self.prepared[PreparedSlot::A.index()] = pick_first(&[
            ForcePowerChain::Stasis,
            ForcePowerChain::Insanity,
            ForcePowerChain::Speed,
            ForcePowerChain::ForceBreach,
            ForcePowerChain::MindTrick,
            ForcePowerChain::Plague,
        ]);
        // B: Speed / defensive ward
        self.prepared[PreparedSlot::B.index()] = pick_first(&[
            ForcePowerChain::Speed,
            ForcePowerChain::ForceAura,
            ForcePowerChain::EnergyResist,
            ForcePowerChain::ForceBarrier,
            ForcePowerChain::ForceResist,
            ForcePowerChain::Valor,
        ]);
        // LT: Heal / party sustain
        self.prepared[PreparedSlot::Lt.index()] = pick_first(&[
            ForcePowerChain::Heal,
            ForcePowerChain::Valor,
            ForcePowerChain::BattleMeditation,
            ForcePowerChain::Revitalize,
            ForcePowerChain::ForceEnlightenment,
            ForcePowerChain::ForceSight,
        ]);
        // RT: Finisher / heavy debuff
        self.prepared[PreparedSlot::Rt.index()] = pick_first(&[
            ForcePowerChain::WoundKill,
            ForcePowerChain::DrainLife,
            ForcePowerChain::DestroyDroid,
            ForcePowerChain::Plague,
            ForcePowerChain::Insanity,
            ForcePowerChain::ForceBreach,
            ForcePowerChain::ForceCrush,
            ForcePowerChain::DrainForce,
        ]);
    }

    /// Fills any currently empty prepared slots (`None`) with distinct owned useable items in
    /// ergonomic order (LT=Heal/Repair, B=Shield/Stim, A=Stim/Antidote, X/Y=Grenade/Rocket, RT=Mine).
    fn fill_empty_slots_from_items(&mut self) {
        if self.item_wedges.is_empty() {
            return;
        }
        let mut used: Vec<String> = self
            .prepared
            .iter()
            .filter_map(|s| s.as_ref().and_then(WheelSlotBinding::item_resref).map(str::to_string))
            .collect();
        let candidates = self.item_wedges.clone();
        // Playable Droids (T3-M4, HK-47, G0-T0): pin canonical 4 Droid Tech abilities onto
        // `X = Shock Arm`, `Y = Flamethrower`, `A = Shield Overdrive`, `B = Self-Repair` so
        // controller muscle memory matches the classic Droid Tech layout while `LT`/`RT` bind
        // Repair Kits, Droid Shields, Grenades, and Mines!
        for (slot, tech_resref) in [
            (PreparedSlot::X, "pr_droid_tech_0"),
            (PreparedSlot::Y, "pr_droid_tech_1"),
            (PreparedSlot::A, "pr_droid_tech_2"),
            (PreparedSlot::B, "pr_droid_tech_3"),
        ] {
            if self.prepared[slot.index()].is_none()
                && !used.iter().any(|u| u == tech_resref)
                && candidates.iter().any(|it| it.count > 0 && it.resref == tech_resref)
            {
                used.push(tech_resref.to_string());
                self.prepared[slot.index()] =
                    Some(WheelSlotBinding::UseableItem(tech_resref.to_string()));
            }
        }
        let mut pick = |preferred: &[UseableItemKind]| -> Option<WheelSlotBinding> {
            for &kind in preferred {
                if let Some(it) = candidates
                    .iter()
                    .find(|it| it.count > 0 && it.kind == kind && !used.iter().any(|u| u == &it.resref))
                {
                    used.push(it.resref.clone());
                    return Some(WheelSlotBinding::UseableItem(it.resref.clone()));
                }
            }
            if let Some(it) = candidates
                .iter()
                .find(|it| it.count > 0 && !used.iter().any(|u| u == &it.resref))
            {
                used.push(it.resref.clone());
                return Some(WheelSlotBinding::UseableItem(it.resref.clone()));
            }
            None
        };

        let slot_prefs: [(PreparedSlot, &[UseableItemKind]); 6] = [
            (
                PreparedSlot::Lt,
                &[UseableItemKind::Medpac, UseableItemKind::RepairKit, UseableItemKind::Antidote],
            ),
            (
                PreparedSlot::B,
                &[UseableItemKind::EnergyShield, UseableItemKind::Stim, UseableItemKind::Antidote],
            ),
            (
                PreparedSlot::A,
                &[UseableItemKind::Stim, UseableItemKind::Antidote, UseableItemKind::EnergyShield],
            ),
            (
                PreparedSlot::X,
                &[UseableItemKind::Grenade, UseableItemKind::WristRocket, UseableItemKind::Mine],
            ),
            (
                PreparedSlot::Y,
                &[UseableItemKind::WristRocket, UseableItemKind::Grenade, UseableItemKind::Mine],
            ),
            (
                PreparedSlot::Rt,
                &[UseableItemKind::Mine, UseableItemKind::Grenade, UseableItemKind::Stim],
            ),
        ];
        for (slot, prefs) in slot_prefs {
            if self.prepared[slot.index()].is_none() {
                self.prepared[slot.index()] = pick(prefs);
            }
        }
    }

    /// Saves prepared bindings + active page losslessly into a `GLOBALVARS.res` `Image` under
    /// `KIND_STRING` key [`GLOBAL_FW_LOADOUT`] (`PR_FW_LOADOUT`).
    pub fn save_to_globals_image(&self, globals: &mut nw_globals::Image) -> bool {
        save_prepared_slots_to_globals(globals, &self.prepared, self.page)
    }

    /// Restores prepared bindings + active page from a `GLOBALVARS.res` `Image` (`KIND_STRING` key
    /// [`GLOBAL_FW_LOADOUT`]) and validates/upgrades Force bindings against `known_spell_ids`
    /// while preserving all bound Useable Items cleanly. Returns `true` if a saved loadout was loaded.
    pub fn load_from_globals_image(
        &mut self,
        globals: &nw_globals::Image,
        known_spell_ids: &[u16],
    ) -> bool {
        if let Some((slots, page)) = load_prepared_slots_from_globals(globals) {
            self.prepared = slots;
            self.page = page;
            self.initialized_loadout = true;
            self.sync_known_powers(known_spell_ids);
            true
        } else {
            self.initialized_loadout = false;
            self.sync_known_powers(known_spell_ids);
            false
        }
    }

    /// Exports prepared Force spell slots + active Force page as a compact non-`GLOBALVARS` binary `(i32, i32)` pair.
    pub fn to_packed_pair(&self) -> (i32, i32) {
        let spells: [Option<u16>; 6] =
            std::array::from_fn(|i| self.prepared[i].as_ref().and_then(WheelSlotBinding::force_spell_id));
        encode_prepared_slots(spells, self.page)
    }

    /// Restores prepared Force spell slots + active page from a compact non-`GLOBALVARS` binary `(i32, i32)`
    /// pair and validates against `known_spell_ids`.
    pub fn load_from_packed_pair(&mut self, a: i32, b: i32, known_spell_ids: &[u16]) -> bool {
        if let Some((slots, page)) = decode_prepared_slots(a, b) {
            self.prepared = std::array::from_fn(|i| slots[i].map(WheelSlotBinding::ForcePower));
            self.page = page;
            self.initialized_loadout = true;
            self.sync_known_powers(known_spell_ids);
            true
        } else {
            self.initialized_loadout = false;
            self.sync_known_powers(known_spell_ids);
            false
        }
    }

    /// Immediately closes the wheel cleanly (call on dialog entry, pause menu, death, or area transition).
    pub fn force_close(&mut self) {
        self.rb_held = false;
        self.open = false;
        self.bloom_01 = 0.0;
        self.highlighted_wedge = None;
        self.stick_aim_dir = None;
        self.hold_elapsed_s = 0.0;
        self.browsed_this_hold = false;
        self.action_taken_this_hold = false;
        self.suppressed_release_mask = 0;
        self.prev_rb = false;
        self.prev_buttons = 0;
        self.prev_lt = false;
        self.prev_rt = false;
        self.prev_hat = None;
    }

    /// Explicitly sets the active page (`ForceAttack`, `ForceSupport`, or `UseableItems`).
    /// Preserves `highlighted_wedge = None` when neutral so swapping pages never breaks neutral-stick
    /// quick-cast/use; only clamps `Some(idx)` when a wedge was already explicitly highlighted!
    pub fn set_page(&mut self, page: ForceWheelPage) -> Option<(ForceWheelAction, ForceWheelSfx)> {
        if self.page == page {
            return None;
        }
        self.page = page;
        self.page_flip_flash_s = 0.25;
        self.browsed_this_hold = true;
        if let Some(idx) = self.highlighted_wedge {
            let new_len = self.active_wedge_count();
            self.highlighted_wedge = if new_len == 0 {
                None
            } else {
                Some(idx.min(new_len - 1))
            };
        }
        Some((ForceWheelAction::PageSwapped { page }, ForceWheelSfx::PageSwap))
    }

    fn step_page_direction(&self, forward: bool) -> ForceWheelPage {
        // Non-Force companions with useable items stay cleanly on UseableItems instead of flipping
        // onto empty Force Attack / Force Support pages.
        if !self.has_force_powers() && !self.item_wedges.is_empty() {
            return ForceWheelPage::UseableItems;
        }
        if forward {
            self.page.next()
        } else {
            self.page.prev()
        }
    }

    /// Assigns the currently highlighted wedge (Force power OR Useable item) to `slot`, swapping
    /// cleanly if that power chain or item resref is already bound to another button.
    pub fn assign_highlighted_to_slot(
        &mut self,
        slot: PreparedSlot,
    ) -> Option<(ForceWheelAction, ForceWheelSfx)> {
        let binding = self.highlighted_binding()?;
        let old_in_slot = self.prepared[slot.index()].clone();
        let existing_slot = self.slot_for_binding(&binding);
        let swapped_from = if let Some(other) = existing_slot
            && other != slot
        {
            self.prepared[other.index()] = old_in_slot;
            Some(other)
        } else {
            None
        };
        self.prepared[slot.index()] = Some(binding.clone());
        self.initialized_loadout = true;
        self.action_taken_this_hold = true;
        self.assign_flash = Some(SlotFlash {
            slot,
            binding: binding.clone(),
            remaining_s: 0.65,
        });
        Some((
            ForceWheelAction::Assigned {
                slot,
                binding,
                swapped_from,
            },
            ForceWheelSfx::Assign,
        ))
    }

    /// Attempts an instant neutral-stick quick-cast (Force power) or quick-use (Useable item)
    /// for the binding in `slot`, validating blocked state, cooldowns, FP cost, or live stack count `xN`.
    pub fn try_cast_prepared(
        &mut self,
        slot: PreparedSlot,
        ctx: &ForceWheelCastContext,
    ) -> (ForceWheelAction, Vec<ForceWheelSfx>) {
        let Some(binding) = self.prepared[slot.index()].clone() else {
            return (
                ForceWheelAction::CastDenied {
                    slot,
                    binding: None,
                    reason: CastDenyReason::SlotEmpty,
                },
                vec![ForceWheelSfx::Error],
            );
        };
        match binding {
            WheelSlotBinding::ForcePower(spell_id) => {
                if ctx.force_blocked {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::ForcePower(spell_id)),
                            reason: CastDenyReason::Blocked,
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                if ctx.is_spell_restricted_by_armor(spell_id) {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::ForcePower(spell_id)),
                            reason: CastDenyReason::RestrictedByArmor,
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                let cd = ctx.cooldown_remaining_s(spell_id);
                if cd > 0.02 {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::ForcePower(spell_id)),
                            reason: CastDenyReason::OnCooldown { remaining_s: cd },
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                let cost = ctx.effective_fp_cost(spell_id);
                if ctx.current_fp + 0.001 < cost {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::ForcePower(spell_id)),
                            reason: CastDenyReason::InsufficientFp {
                                required: cost,
                                available: ctx.current_fp,
                            },
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                self.action_taken_this_hold = true;
                self.cast_flash = Some(SlotFlash {
                    slot,
                    binding: WheelSlotBinding::ForcePower(spell_id),
                    remaining_s: 0.35,
                });
                (
                    ForceWheelAction::CastPrepared {
                        slot,
                        spell_id,
                        fp_cost: cost,
                        from_speeder: ctx.mounted_on_speeder,
                    },
                    vec![ForceWheelSfx::Cast, ForceWheelSfx::ForceChannel],
                )
            }
            WheelSlotBinding::UseableItem(resref) => {
                if ctx.items_blocked {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::UseableItem(resref)),
                            reason: CastDenyReason::Blocked,
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                let entry = self.resolve_item_entry(&resref);
                if entry.count == 0 {
                    // Gracefully refuse out-of-stock item WITHOUT removing the hotkey binding!
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::UseableItem(resref)),
                            reason: CastDenyReason::ItemOutOfStock,
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                let cd = ctx.item_cooldown_for_entry(&entry.resref, entry.kind);
                if cd > 0.02 {
                    return (
                        ForceWheelAction::CastDenied {
                            slot,
                            binding: Some(WheelSlotBinding::UseableItem(resref)),
                            reason: CastDenyReason::OnCooldown { remaining_s: cd },
                        },
                        vec![ForceWheelSfx::Error],
                    );
                }
                let remaining_after = if entry.is_unlimited() {
                    entry.count
                } else {
                    let rem_after = entry.count.saturating_sub(1);
                    // Optimistically decrement live count so rapid presses & HUD show accurate xN -> x0 immediately.
                    if let Some(live) = self.live_items.get_mut(&entry.resref) {
                        live.count = rem_after;
                        if rem_after == 0 {
                            self.live_items.remove(&entry.resref);
                        }
                    }
                    if let Some(rem) = self.remembered_items.get_mut(&entry.resref) {
                        rem.count = rem_after;
                    }
                    if let Some(wedge) = self.item_wedges.iter_mut().find(|w| w.resref == entry.resref) {
                        wedge.count = rem_after;
                    }
                    rem_after
                };
                self.action_taken_this_hold = true;
                self.cast_flash = Some(SlotFlash {
                    slot,
                    binding: WheelSlotBinding::UseableItem(entry.resref.clone()),
                    remaining_s: 0.35,
                });
                (
                    ForceWheelAction::UsePreparedItem {
                        slot,
                        resref: entry.resref,
                        kind: entry.kind,
                        remaining_after,
                    },
                    vec![ForceWheelSfx::Cast],
                )
            }
        }
    }

    /// Steps the Radial Force & Useable Items Wheel from one live gamepad [`PadFrame`] and real-time `dt` (seconds).
    ///
    /// **Zero-accident design:**
    /// - Left Stick is NEVER read by the wheel, so the player can keep running freely while holding `RB`.
    /// - **Configurable hold arm-threshold (`1.00 s` default, `0.05..=2.00 s`):** Quick `< threshold` `RB` taps emit silent
    ///   `QuickTapNextTarget` with zero wheel flash, slow-mo, or `gui_open`/`gui_close` SFX (even while
    ///   panning the camera with Right Stick); instant `RB + X/A/B/LT/RT/Y` quick-cast/use fires immediately
    ///   even during the grace window!
    /// - Holding `RB` with Right Stick neutral + tapping `X/A/B/LT/RT/Y` **instantly activates** (even
    ///   after swapping pages with `D-Pad Left/Right`!).
    /// - Once armed open (`>= threshold`), tilting Right Stick (`>= 0.38`) onto a wedge OR stepping
    ///   `D-Pad Up/Down` highlights a Force power or Useable item wedge; pressing `X/A/B/LT/RT/Y` then
    ///   **immediately assigns** that Force power or item to that button!
    /// - Every `X/A/B/LT/RT/Y`, `D-Pad`, or `R3` pressed while `RB` is active stays latched in
    ///   [`suppressed_combat_buttons_mask`] until physically released (even if `RB` is released first!).
    pub fn step_pad(
        &mut self,
        frame: &PadFrame,
        dt: f32,
        ctx: &ForceWheelCastContext,
    ) -> ForceWheelStepOutput {
        let dt = dt.clamp(0.0, 0.25);
        self.clock_s += dt;
        self.tick_timers(dt);
        let hold_threshold_s = self.hold_threshold_secs();

        let rb_down = frame.pressed(pad_btn::RIGHT_SHOULDER);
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
        let dpad_up_now = matches!(frame.hat, Some(0 | 45 | 315));
        let dpad_right_now = matches!(frame.hat, Some(45 | 90 | 135));
        let dpad_down_now = matches!(frame.hat, Some(135 | 180 | 225));
        let dpad_left_now = matches!(frame.hat, Some(225 | 270 | 315));

        // Clear any release-suppression bit whose physical button has now been released!
        let mut live_down_mask: u16 = 0;
        if frame.pressed(pad_btn::X) {
            live_down_mask |= suppress_bit::X;
        }
        if frame.pressed(pad_btn::A) {
            live_down_mask |= suppress_bit::A;
        }
        if frame.pressed(pad_btn::B) {
            live_down_mask |= suppress_bit::B;
        }
        if lt_down {
            live_down_mask |= suppress_bit::LT;
        }
        if rt_down {
            live_down_mask |= suppress_bit::RT;
        }
        if frame.pressed(pad_btn::Y) {
            live_down_mask |= suppress_bit::Y;
        }
        if dpad_up_now {
            live_down_mask |= suppress_bit::DPAD_UP;
        }
        if dpad_right_now {
            live_down_mask |= suppress_bit::DPAD_RIGHT;
        }
        if dpad_down_now {
            live_down_mask |= suppress_bit::DPAD_DOWN;
        }
        if dpad_left_now {
            live_down_mask |= suppress_bit::DPAD_LEFT;
        }
        if frame.pressed(pad_btn::RIGHT_STICK) {
            live_down_mask |= suppress_bit::R3;
        }
        self.suppressed_release_mask &= live_down_mask;

        let mut out = ForceWheelStepOutput {
            actions: Vec::new(),
            sfx: Vec::new(),
            time_scale: 1.0,
            consumed_pad: false,
            suppressed_buttons_mask: self.suppressed_release_mask,
        };

        // Rising edge on RB: start zero-flash grace window (wheel does NOT open/slow-mo until >= hold_threshold_s!).
        if rb_down && !self.prev_rb {
            self.rb_held = true;
            self.open = false;
            self.highlighted_wedge = None; // Neutral on open -> instant quick-cast/use safe!
            self.stick_aim_dir = None;
            self.hold_elapsed_s = 0.0;
            self.browsed_this_hold = false;
            self.action_taken_this_hold = false;
        } else if !rb_down && self.prev_rb && self.rb_held {
            // Falling edge on RB: either close an open wheel OR emit silent QuickTapNextTarget (< hold_threshold_s).
            let was_open = self.open;
            let quick_tap = !was_open
                && !self.action_taken_this_hold
                && !self.browsed_this_hold
                && self.hold_elapsed_s < hold_threshold_s;
            self.rb_held = false;
            self.open = false;
            self.highlighted_wedge = None;
            self.stick_aim_dir = None;
            if was_open {
                out.actions.push(ForceWheelAction::Closed);
                out.sfx.push(ForceWheelSfx::Close);
            } else if quick_tap {
                out.actions.push(ForceWheelAction::QuickTapNextTarget);
            }
            out.consumed_pad = true;
        }

        if self.rb_held {
            self.hold_elapsed_s += dt;
            out.consumed_pad = true;

            // Arm wheel open strictly once RB has been held >= configured hold threshold (default 1.00 s).
            if !self.open && self.hold_elapsed_s + 1e-6 >= hold_threshold_s {
                self.arm_wheel_open(&mut out);
            }

            if self.open {
                let dpad_left_prev = matches!(self.prev_hat, Some(225 | 270 | 315));
                let dpad_right_prev = matches!(self.prev_hat, Some(45 | 90 | 135));
                let dpad_up_prev = matches!(self.prev_hat, Some(0 | 45 | 315));
                let dpad_down_prev = matches!(self.prev_hat, Some(135 | 180 | 225));
                let dpad_left_just = dpad_left_now && !dpad_left_prev;
                let dpad_right_just = dpad_right_now && !dpad_right_prev;
                // Pure cardinal Up/Down stepping avoids diagonal double-triggers with Left/Right page swaps
                let dpad_up_just = matches!(frame.hat, Some(0)) && !matches!(self.prev_hat, Some(0));
                let dpad_down_just = matches!(frame.hat, Some(180)) && !matches!(self.prev_hat, Some(180));

                // 1. D-Pad Left / Right -> cycle FORCE ATTACK <-> FORCE SUPPORT <-> USEABLE ITEMS (preserves neutral highlight!)
                if dpad_left_just {
                    self.suppressed_release_mask |= suppress_bit::DPAD_LEFT;
                }
                if dpad_right_just {
                    self.suppressed_release_mask |= suppress_bit::DPAD_RIGHT;
                }
                if dpad_left_just || dpad_right_just {
                    let prev_hl = self.highlighted_wedge;
                    let next_page = self.step_page_direction(dpad_right_just);
                    if let Some((act, sfx)) = self.set_page(next_page) {
                        out.actions.push(act);
                        out.sfx.push(sfx);
                        if prev_hl.is_some() || self.highlighted_wedge.is_some() {
                            out.actions.push(ForceWheelAction::HighlightChanged {
                                page: self.page,
                                wedge_index: self.highlighted_wedge,
                                binding: self.highlighted_binding(),
                            });
                        }
                    }
                }

                // 2. D-Pad Up / Down -> step radial wedge selection cleanly (fallback & precision step)
                if dpad_up_now && !dpad_up_prev {
                    self.suppressed_release_mask |= suppress_bit::DPAD_UP;
                }
                if dpad_down_now && !dpad_down_prev {
                    self.suppressed_release_mask |= suppress_bit::DPAD_DOWN;
                }
                let wedge_count = self.active_wedge_count();
                if wedge_count > 0 {
                    if dpad_down_just {
                        let next = match self.highlighted_wedge {
                            None => 0,
                            Some(cur) => (cur + 1) % wedge_count,
                        };
                        self.set_highlight_wedge(Some(next), &mut out);
                    } else if dpad_up_just {
                        let next = match self.highlighted_wedge {
                            None => wedge_count - 1,
                            Some(cur) => (cur + wedge_count - 1) % wedge_count,
                        };
                        self.set_highlight_wedge(Some(next), &mut out);
                    }
                }

                // 3. Right Stick (ONLY Right Stick, never Left Stick!) radial wedge selection (deadzone 0.38)
                let (rx, ry) = (frame.right.0, -frame.right.1); // screen-space Y-down
                let right_mag = (rx * rx + ry * ry).sqrt();
                if right_mag >= RIGHT_STICK_DEADZONE && wedge_count > 0 {
                    let nx = rx / right_mag;
                    let ny = ry / right_mag;
                    self.stick_aim_dir = Some((nx, ny));
                    let wedge_idx = radial_vector_to_wedge(nx, ny, wedge_count);
                    self.set_highlight_wedge(Some(wedge_idx), &mut out);
                } else {
                    // Hide aiming needle when stick rests at center, but keep latched highlight
                    // so the right thumb can move from Right Stick to X/A/B/Y without dropping selection!
                    self.stick_aim_dir = None;
                }

                // 4. R3 click clears latched highlight back to neutral quick-cast/use mode without releasing RB
                let r3_pressed =
                    frame.pressed(pad_btn::RIGHT_STICK) && ((self.prev_buttons >> pad_btn::RIGHT_STICK) & 1 == 0);
                if r3_pressed {
                    self.suppressed_release_mask |= suppress_bit::R3;
                    if self.highlighted_wedge.is_some() {
                        self.highlighted_wedge = None;
                        self.stick_aim_dir = None;
                        out.actions.push(ForceWheelAction::HighlightChanged {
                            page: self.page,
                            wedge_index: None,
                            binding: None,
                        });
                        out.sfx.push(ForceWheelSfx::HoverTick);
                    }
                }
            }

            // 5. Six prepared buttons (`X, A, B, LT, RT, Y`) rising edges:
            //    - Wedge highlighted -> ASSIGN highlighted Force power or Useable item to that button!
            //    - No wedge highlighted -> INSTANT QUICK-CAST / QUICK-USE (even during < threshold grace)!
            let btn_just_pressed = |bit: u32| -> bool {
                frame.pressed(bit) && ((self.prev_buttons >> bit) & 1 == 0)
            };
            let triggered_slots: [(PreparedSlot, bool); 6] = [
                (PreparedSlot::X, btn_just_pressed(pad_btn::X)),
                (PreparedSlot::A, btn_just_pressed(pad_btn::A)),
                (PreparedSlot::B, btn_just_pressed(pad_btn::B)),
                (PreparedSlot::Lt, lt_down && !self.prev_lt),
                (PreparedSlot::Rt, rt_down && !self.prev_rt),
                (PreparedSlot::Y, btn_just_pressed(pad_btn::Y)),
            ];

            for (slot, pressed) in triggered_slots {
                if !pressed {
                    continue;
                }
                // Latch button until physically released so early RB release never leaks into combat!
                self.suppressed_release_mask |= slot.suppress_bit();
                if self.highlighted_wedge.is_some() {
                    if let Some((act, sfx)) = self.assign_highlighted_to_slot(slot) {
                        out.actions.push(act);
                        out.sfx.push(sfx);
                    }
                } else {
                    let (act, sfxs) = self.try_cast_prepared(slot, ctx);
                    out.actions.push(act);
                    out.sfx.extend(sfxs);
                }
            }
        }

        // Smooth bloom interpolation (`0.12 s` open, `0.09 s` close).
        if self.open {
            self.bloom_01 = (self.bloom_01 + dt / 0.12).min(1.0);
        } else {
            self.bloom_01 = (self.bloom_01 - dt / 0.09).max(0.0);
        }

        // Update previous-frame edge trackers unconditionally.
        self.prev_rb = rb_down;
        self.prev_buttons = frame.buttons;
        self.prev_lt = lt_down;
        self.prev_rt = rt_down;
        self.prev_hat = frame.hat;

        out.time_scale = self.requested_time_scale();
        out.suppressed_buttons_mask = self.suppressed_release_mask;
        out
    }

    fn arm_wheel_open(&mut self, out: &mut ForceWheelStepOutput) {
        if self.open {
            return;
        }
        // If active page is empty, open straight onto the first populated page
        // (so non-Jedi companions automatically open straight onto USEABLE ITEMS!).
        if self.active_wedge_count() == 0 {
            for candidate in ForceWheelPage::ALL {
                if self.wedge_count_for_page(candidate) > 0 {
                    self.page = candidate;
                    break;
                }
            }
        }
        self.open = true;
        out.actions.push(ForceWheelAction::Opened { page: self.page });
        out.sfx.push(ForceWheelSfx::Open);
    }

    /// Updates radial wedge highlight from a mouse cursor position `(vx, vy)` in `1280 x 720` virtual space.
    /// Moving into the center hub clears the highlight back to neutral.
    pub fn update_mouse_hover(&mut self, vx: f32, vy: f32) -> Option<ForceWheelSfx> {
        if !self.open {
            return None;
        }
        let dx = vx - WHEEL_CX;
        let dy = vy - WHEEL_CY;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < WHEEL_INNER_R - 8.0 {
            if self.highlighted_wedge.is_some() {
                self.highlighted_wedge = None;
                self.stick_aim_dir = None;
                return Some(ForceWheelSfx::HoverTick);
            }
            return None;
        }
        let count = self.active_wedge_count();
        if let Some(wedge) = hit_test_wheel_wedge(vx, vy, count) {
            self.browsed_this_hold = true;
            if self.highlighted_wedge != Some(wedge) {
                self.highlighted_wedge = Some(wedge);
                let mag = dist.max(1.0);
                self.stick_aim_dir = Some((dx / mag, dy / mag));
                return Some(ForceWheelSfx::HoverTick);
            }
        }
        None
    }

    /// Handles a mouse click `(vx, vy)` in `1280 x 720` virtual coordinates while the wheel is open
    /// (tab switch click on `< FORCE ATTACK | FORCE SUPPORT | USEABLE ITEMS >` or clicking a slot on the bottom assignment strip).
    pub fn click_mouse(
        &mut self,
        vx: f32,
        vy: f32,
        ctx: &ForceWheelCastContext,
    ) -> ForceWheelStepOutput {
        let mut out = ForceWheelStepOutput {
            actions: Vec::new(),
            sfx: Vec::new(),
            time_scale: self.requested_time_scale(),
            consumed_pad: self.open,
            suppressed_buttons_mask: self.suppressed_release_mask,
        };
        if !self.open {
            return out;
        }
        if let Some(tab) = hit_test_page_tabs(vx, vy) {
            if let Some((act, sfx)) = self.set_page(tab) {
                out.actions.push(act);
                out.sfx.push(sfx);
            }
            return out;
        }
        if let Some(slot) = hit_test_wheel_bottom_strip(vx, vy) {
            if self.highlighted_wedge.is_some() {
                if let Some((act, sfx)) = self.assign_highlighted_to_slot(slot) {
                    out.actions.push(act);
                    out.sfx.push(sfx);
                }
            } else {
                let (act, sfxs) = self.try_cast_prepared(slot, ctx);
                out.actions.push(act);
                out.sfx.extend(sfxs);
            }
        }
        out
    }

    fn set_highlight_wedge(&mut self, next: Option<usize>, out: &mut ForceWheelStepOutput) {
        self.browsed_this_hold = true;
        if self.highlighted_wedge != next {
            self.highlighted_wedge = next;
            out.actions.push(ForceWheelAction::HighlightChanged {
                page: self.page,
                wedge_index: next,
                binding: self.highlighted_binding(),
            });
            out.sfx.push(ForceWheelSfx::HoverTick);
        }
    }

    fn tick_timers(&mut self, dt: f32) {
        if let Some(ref mut f) = self.assign_flash {
            f.remaining_s -= dt;
            if f.remaining_s <= 0.0 {
                self.assign_flash = None;
            }
        }
        if let Some(ref mut f) = self.cast_flash {
            f.remaining_s -= dt;
            if f.remaining_s <= 0.0 {
                self.cast_flash = None;
            }
        }
        if self.page_flip_flash_s > 0.0 {
            self.page_flip_flash_s = (self.page_flip_flash_s - dt).max(0.0);
        }
    }
}

/// Maps a normalized 2D screen-space aim vector `(nx, ny)` (`+x` right, `+y` down) onto radial
/// wedge index `0..wedge_count`, where wedge `0` is centered at 12 o'clock `(0, -1)` clockwise.
pub fn radial_vector_to_wedge(nx: f32, ny: f32, wedge_count: usize) -> usize {
    if wedge_count <= 1 {
        return 0;
    }
    let span = TAU / wedge_count as f32;
    let angle = (ny.atan2(nx) + FRAC_PI_2).rem_euclid(TAU);
    (((angle + span * 0.5) / span).floor() as usize) % wedge_count
}

/// Hit-tests `(vx, vy)` against the top `< FORCE ATTACK | FORCE SUPPORT | USEABLE ITEMS >` category tabs.
pub fn hit_test_page_tabs(vx: f32, vy: f32) -> Option<ForceWheelPage> {
    if rect_contains(TAB_FORCE_ATTACK_RECT, vx, vy) {
        Some(ForceWheelPage::ForceAttack)
    } else if rect_contains(TAB_FORCE_SUPPORT_RECT, vx, vy) {
        Some(ForceWheelPage::ForceSupport)
    } else if rect_contains(TAB_USEABLE_ITEMS_RECT, vx, vy) {
        Some(ForceWheelPage::UseableItems)
    } else {
        None
    }
}

/// Hit-tests `(vx, vy)` against the radial wheel ring (`WHEEL_INNER_R..=WHEEL_OUTER_R + 28`).
pub fn hit_test_wheel_wedge(vx: f32, vy: f32, wedge_count: usize) -> Option<usize> {
    if wedge_count == 0 {
        return None;
    }
    let dx = vx - WHEEL_CX;
    let dy = vy - WHEEL_CY;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < WHEEL_INNER_R || dist > WHEEL_OUTER_R + 28.0 {
        return None;
    }
    Some(radial_vector_to_wedge(dx / dist, dy / dist, wedge_count))
}

/// Bounding rectangle `[x, y, w, h]` of the bottom-left compact `RB` dock at `origin`.
pub fn compact_dock_rect(origin: (f32, f32)) -> [f32; 4] {
    [origin.0, origin.1, COMPACT_DOCK_W, COMPACT_DOCK_H]
}

/// Bounding rectangle `[x, y, w, h]` of one mini-tile inside the bottom-left compact `RB` dock.
pub fn compact_dock_slot_rect(origin: (f32, f32), slot: PreparedSlot) -> [f32; 4] {
    let grid_pos = PreparedSlot::DOCK_GRID_ORDER
        .iter()
        .position(|&s| s == slot)
        .unwrap_or(0);
    let col = grid_pos % 3;
    let row = grid_pos / 3;
    let tile_w = 75.0;
    let tile_h = 33.0;
    let gap_x = 4.0;
    let gap_y = 4.0;
    let x = origin.0 + 6.5 + col as f32 * (tile_w + gap_x);
    let y = origin.1 + 21.0 + row as f32 * (tile_h + gap_y);
    [x, y, tile_w, tile_h]
}

/// Hit-tests `(vx, vy)` against the 6 mini-tiles of the bottom-left compact `RB` dock.
pub fn hit_test_compact_dock_slot(vx: f32, vy: f32, origin: (f32, f32)) -> Option<PreparedSlot> {
    if !rect_contains(compact_dock_rect(origin), vx, vy) {
        return None;
    }
    PreparedSlot::ALL
        .into_iter()
        .find(|&slot| rect_contains(compact_dock_slot_rect(origin, slot), vx, vy))
}

fn wheel_bottom_strip_slot_rect(slot: PreparedSlot) -> [f32; 4] {
    let slot_w = 102.0;
    let gap = 7.0;
    let total_w = 6.0 * slot_w + 5.0 * gap; // 647 px
    let x0 = WHEEL_CX - total_w * 0.5;
    let x = x0 + slot.index() as f32 * (slot_w + gap);
    [x, 618.0, slot_w, 44.0]
}

fn hit_test_wheel_bottom_strip(vx: f32, vy: f32) -> Option<PreparedSlot> {
    PreparedSlot::ALL
        .into_iter()
        .find(|&slot| rect_contains(wheel_bottom_strip_slot_rect(slot), vx, vy))
}

// ============================================================================
// 6. Sleek KOTOR II 2D Renderer (`draw_force_wheel_overlay` & `draw_compact_prepared_dock`)
// ============================================================================

/// 2D UI vertex with exact binary layout parity to `redeemed_hud::UiVertex` (`pos, uv, color`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct WheelVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Borrowed view of `redeemed_hud::FontAtlasData` for zero-copy proportional KOTOR II text.
#[derive(Clone, Copy, Debug)]
pub struct WheelFontRef<'a> {
    pub width: u32,
    pub height: u32,
    pub ul: &'a [[f32; 2]],
    pub lr: &'a [[f32; 2]],
    pub font_height: f32,
}

/// Borrowed view of `redeemed_hud::KotorIconAtlas` for authentic 2004 KOTOR II `ip_*` spell icons.
#[derive(Clone, Copy, Debug)]
pub struct WheelIconAtlasRef<'a> {
    pub uv_rects: &'a HashMap<String, [f32; 4]>,
    pub spell_icons: &'a HashMap<u16, String>,
}

impl<'a> WheelIconAtlasRef<'a> {
    fn resolve_spell_uv(&self, spell_id: u16) -> Option<[f32; 4]> {
        if let Some(resref) = self.spell_icons.get(&spell_id)
            && let Some(&uv) = self.uv_rects.get(resref)
        {
            return Some(uv);
        }
        let meta = lookup_force_spell(spell_id)?;
        self.uv_rects.get(meta.icon_resref).copied()
    }

    fn resolve_item_uv(&self, entry: &UseableItemEntry) -> Option<[f32; 4]> {
        let lower = entry.icon_resref.trim().to_ascii_lowercase();
        if !lower.is_empty()
            && let Some(&uv) = self.uv_rects.get(&lower)
        {
            return Some(uv);
        }
        if let Some(&uv) = self.uv_rects.get(entry.kind.fallback_icon_resref()) {
            return Some(uv);
        }
        if entry.kind == UseableItemKind::EnergyShield {
            return self
                .uv_rects
                .get("ii_drdshld_001")
                .or_else(|| self.uv_rects.get("ip_shield"))
                .copied();
        }
        None
    }
}

/// Output 4-layer vertex batches matching `RedeemedUiRenderer::submit_pass` (`under, icons, over, text`).
#[derive(Clone, Debug, Default)]
pub struct WheelDrawBuffers {
    pub under: Vec<WheelVertex>,
    pub icons: Vec<WheelVertex>,
    pub over: Vec<WheelVertex>,
    pub text: Vec<WheelVertex>,
}

impl WheelDrawBuffers {
    pub fn clear(&mut self) {
        self.under.clear();
        self.icons.clear();
        self.over.clear();
        self.text.clear();
    }

    pub fn total_vertices(&self) -> usize {
        self.under.len() + self.icons.len() + self.over.len() + self.text.len()
    }
}

/// Renders the centered Hold-`RB` KOTOR II Radial Force & Useable Items Wheel overlay into `out` (`1280 x 720` space).
///
/// Features:
/// - KOTOR II sea-teal & gold chamfered holographic framing + tactical atmospheric vignette.
/// - Glowing top category header tabs (`< FORCE ATTACK | FORCE SUPPORT | USEABLE ITEMS >`) showing live counts.
/// - Dynamic polar wedges (`1..=12` Force powers or owned useable items) with authentic `ip_*` / `ii_*` / `iw_*`
///   icons, tier diamonds (Force) or live stack counts `X3` (Items), bound button badges (`[X]`, `[A]`, `[B]`,
///   `[LT]`, `[RT]`, `[Y]`), and popped highlight arc.
/// - Center terminal hub showing full spell or item details in Assign Mode, or FP / ready items readout in Quick-Use Mode.
/// - Bottom 6-button mixed prepared loadout strip (`[X] [A] [B] [LT] [RT] [Y]`) with live flash feedback.
pub fn draw_force_wheel_overlay(
    state: &ForceWheelState,
    ctx: &ForceWheelCastContext,
    font: Option<WheelFontRef<'_>>,
    icon_atlas: Option<WheelIconAtlasRef<'_>>,
    out: &mut WheelDrawBuffers,
) {
    if !state.is_visible() {
        return;
    }
    let raw_t = state.bloom_01.clamp(0.0, 1.0);
    // Ease-out cubic bloom for snappy radial emergence (`0.82 -> 1.00` scale).
    let ease = 1.0 - (1.0 - raw_t).powi(3);
    let scale = 0.82 + 0.18 * ease;
    let alpha = ease;

    let inner_r = WHEEL_INNER_R * scale;
    let outer_r = WHEEL_OUTER_R * scale;

    // Authentic KOTOR II sea-teal & gold palette
    let teal = [0.16, 0.78, 0.76, alpha];
    let cyan_hi = [0.34, 0.98, 0.92, alpha];
    let emerald = [0.30, 0.94, 0.56, alpha];
    let gold_hi = [0.98, 0.84, 0.34, alpha];
    let text_hi = [0.94, 1.00, 0.98, alpha];
    let text_mid = [0.64, 0.92, 0.90, alpha * 0.96];
    let text_dim = [0.46, 0.62, 0.66, alpha * 0.82];
    let crimson = [0.96, 0.30, 0.30, alpha];
    let shadow = [0.0, 0.0, 0.0, alpha * 0.90];

    // 1. Deep KOTOR II atmospheric focus backdrop + subtle vignette
    push_rect(&mut out.under, [0.0, 0.0, UI_W, UI_H], [0.008, 0.024, 0.030, 0.60 * alpha]);
    let vig_edge = [0.003, 0.012, 0.016, 0.52 * alpha];
    let vig_zero = [0.003, 0.012, 0.016, 0.0];
    push_grad_rect(&mut out.under, [0.0, 0.0, UI_W, 160.0], vig_edge, vig_zero);
    push_grad_rect(&mut out.under, [0.0, UI_H - 160.0, UI_W, 160.0], vig_zero, vig_edge);

    // Concentric holographic aura discs & calibration rings
    push_disc(&mut out.under, (WHEEL_CX, WHEEL_CY), outer_r + 48.0, [0.06, 0.38, 0.40, 0.10 * alpha], 56);
    push_disc(&mut out.under, (WHEEL_CX, WHEEL_CY), outer_r + 18.0, [0.10, 0.54, 0.54, 0.14 * alpha], 56);
    push_ring(&mut out.over, (WHEEL_CX, WHEEL_CY), outer_r + 13.0, 1.4, [0.22, 0.82, 0.80, 0.34 * alpha], 64);
    push_ring(&mut out.over, (WHEEL_CX, WHEEL_CY), outer_r + 4.5, 2.0, [0.20, 0.84, 0.80, 0.58 * alpha], 64);
    push_ring(&mut out.over, (WHEEL_CX, WHEEL_CY), inner_r - 3.0, 1.6, [0.20, 0.84, 0.80, 0.65 * alpha], 48);

    // 4 subtle cardinal gold ticks on the outer calibration ring
    for k in 0..4 {
        let ang = -FRAC_PI_2 + k as f32 * FRAC_PI_2;
        let p0 = (WHEEL_CX + ang.cos() * (outer_r + 6.0), WHEEL_CY + ang.sin() * (outer_r + 6.0));
        let p1 = (WHEEL_CX + ang.cos() * (outer_r + 16.0), WHEEL_CY + ang.sin() * (outer_r + 16.0));
        push_line(&mut out.over, p0, p1, 2.0, [gold_hi[0], gold_hi[1], gold_hi[2], 0.72 * alpha]);
    }

    // 2. Top Category Header Tabs (`< FORCE ATTACK | FORCE SUPPORT | USEABLE ITEMS >`)
    draw_category_tabs(state, alpha, font, out);

    // 3. Radial Polar Wedges (`1..=12` Force powers OR owned Useable Items on active page)
    let count = state.active_wedge_count();
    if count > 0 {
        let span = TAU / count as f32;
        let gap = if count <= 4 { 0.042 } else if count <= 8 { 0.028 } else { 0.020 };
        let segs = (24 / count.max(1)).clamp(6, 20);

        for idx in 0..count {
            let mid_ang = -FRAC_PI_2 + idx as f32 * span;
            let a0 = if count == 1 { -FRAC_PI_2 } else { mid_ang - span * 0.5 + gap };
            let a1 = if count == 1 { -FRAC_PI_2 + TAU } else { mid_ang + span * 0.5 - gap };
            let is_hl = state.highlighted_wedge == Some(idx);
            let r_out = if is_hl { outer_r + 8.0 * scale } else { outer_r };

            if state.page == ForceWheelPage::UseableItems {
                let Some(item) = state.item_wedges.get(idx) else {
                    continue;
                };
                let bound_slot = state.slot_for_item(&item.resref);
                let cd = ctx.item_cooldown_for_entry(&item.resref, item.kind);
                let usable = !ctx.items_blocked && item.count > 0 && cd <= 0.02;
                let assign_pulse = state
                    .assign_flash
                    .as_ref()
                    .filter(|f| f.binding.matches_item(&item.resref))
                    .map_or(0.0, |f| (f.remaining_s / 0.65).clamp(0.0, 1.0));
                let accent_col = item.kind.accent_rgba();
                let fill = if !usable {
                    if is_hl {
                        [0.09, 0.12, 0.14, 0.90 * alpha]
                    } else {
                        [0.024, 0.046, 0.056, 0.84 * alpha]
                    }
                } else if assign_pulse > 0.05 {
                    [
                        0.18 + 0.28 * assign_pulse,
                        0.16 + 0.22 * assign_pulse,
                        0.05 + 0.04 * assign_pulse,
                        0.96 * alpha,
                    ]
                } else if is_hl {
                    [0.07, 0.34, 0.36, 0.96 * alpha]
                } else if bound_slot.is_some() {
                    [0.036, 0.17, 0.19, 0.92 * alpha]
                } else {
                    [0.020, 0.074, 0.088, 0.88 * alpha]
                };

                push_arc_sector(&mut out.under, (WHEEL_CX, WHEEL_CY), inner_r, r_out, a0, a1, fill, segs);
                draw_wedge_rim(out, inner_r, r_out, a0, a1, segs, is_hl, assign_pulse, bound_slot.is_some(), accent_col, gold_hi, cyan_hi, alpha);

                let mid_r = (inner_r + r_out) * 0.50;
                let wx = WHEEL_CX + mid_ang.cos() * mid_r;
                let wy = WHEEL_CY + mid_ang.sin() * mid_r;
                let icon_dim = if count > 8 { 28.0 * scale } else { 34.0 * scale };
                let icon_cx = wx;
                let icon_cy = wy - 10.0 * scale;
                let well = [
                    icon_cx - icon_dim * 0.5,
                    icon_cy - icon_dim * 0.5,
                    icon_dim,
                    icon_dim,
                ];
                push_chamfered_rect(&mut out.under, well, 3.0, [0.012, 0.036, 0.048, 0.94 * alpha]);
                let icon_alpha = if usable { alpha } else { 0.42 * alpha };
                if let Some(uv) = icon_atlas.and_then(|ia| ia.resolve_item_uv(item)) {
                    push_textured_rect(
                        &mut out.icons,
                        [well[0] + 1.5, well[1] + 1.5, well[2] - 3.0, well[3] - 3.0],
                        uv,
                        [1.0, 1.0, 1.0, icon_alpha],
                    );
                } else {
                    draw_procedural_item_glyph(
                        &mut out.over,
                        item.kind,
                        (icon_cx, icon_cy),
                        icon_dim * 0.36,
                        icon_alpha,
                    );
                }
                push_chamfered_border(
                    &mut out.over,
                    well,
                    3.0,
                    if is_hl { 1.4 } else { 0.9 },
                    if is_hl {
                        gold_hi
                    } else {
                        [accent_col[0], accent_col[1], accent_col[2], 0.72 * alpha]
                    },
                );

                // Short item label beneath icon
                let name_sz = if count > 8 { 9.0 * scale } else { 10.4 * scale };
                let nw = measure_text(font, &item.short_name, name_sz, 0.22);
                let nx = wx - nw * 0.5;
                let ny = icon_cy + icon_dim * 0.5 + 3.5 * scale;
                draw_text(&mut out.text, &mut out.over, font, &item.short_name, nx + 1.0, ny + 1.0, name_sz, shadow, 0.22);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &item.short_name,
                    nx,
                    ny,
                    name_sz,
                    if !usable {
                        text_dim
                    } else if is_hl {
                        text_hi
                    } else {
                        text_mid
                    },
                    0.22,
                );

                // Live remaining stack/charge count (`X3`, `TECH`, or crimson `X0`) cleanly under label
                let qty_txt = if cd > 0.02 {
                    format!("{:.1}S", cd)
                } else {
                    item.qty_badge()
                };
                let qty_sz = 8.8 * scale;
                let qw = measure_text(font, &qty_txt, qty_sz, 0.16);
                let qx = wx - qw * 0.5;
                let qy = ny + name_sz + 2.5 * scale;
                draw_text(&mut out.text, &mut out.over, font, &qty_txt, qx + 0.8, qy + 0.8, qty_sz, shadow, 0.16);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &qty_txt,
                    qx,
                    qy,
                    qty_sz,
                    if item.count == 0 {
                        crimson
                    } else if is_hl {
                        gold_hi
                    } else {
                        emerald
                    },
                    0.16,
                );

                if let Some(slot) = bound_slot {
                    draw_wedge_bound_badge(out, font, mid_ang, r_out, scale, slot, assign_pulse, is_hl, gold_hi, alpha);
                }
            } else {
                let Some(&spell_id) = state.wedges_for_page(state.page).get(idx) else {
                    continue;
                };
                let Some(meta) = lookup_force_spell(spell_id) else {
                    continue;
                };
                let bound_slot = state.slot_for_spell(spell_id);
                let cost = ctx.effective_fp_cost(spell_id);
                let cd = ctx.cooldown_remaining_s(spell_id);
                let armor_restricted = ctx.is_spell_restricted_by_armor(spell_id);
                let affordable =
                    !ctx.force_blocked && !armor_restricted && ctx.current_fp + 0.001 >= cost && cd <= 0.02;
                let assign_pulse = state
                    .assign_flash
                    .as_ref()
                    .filter(|f| f.binding == WheelSlotBinding::ForcePower(spell_id))
                    .map_or(0.0, |f| (f.remaining_s / 0.65).clamp(0.0, 1.0));

                let align_col = meta.alignment.accent_rgba();
                let fill = if armor_restricted {
                    if is_hl {
                        [0.14, 0.08, 0.09, 0.90 * alpha]
                    } else {
                        [0.040, 0.042, 0.048, 0.84 * alpha]
                    }
                } else if !affordable {
                    if is_hl {
                        [0.09, 0.12, 0.14, 0.90 * alpha]
                    } else {
                        [0.024, 0.046, 0.056, 0.84 * alpha]
                    }
                } else if assign_pulse > 0.05 {
                    [
                        0.18 + 0.28 * assign_pulse,
                        0.16 + 0.22 * assign_pulse,
                        0.05 + 0.04 * assign_pulse,
                        0.96 * alpha,
                    ]
                } else if is_hl {
                    [0.07, 0.34, 0.36, 0.96 * alpha]
                } else if bound_slot.is_some() {
                    [0.036, 0.17, 0.19, 0.92 * alpha]
                } else {
                    [0.020, 0.074, 0.088, 0.88 * alpha]
                };

                push_arc_sector(&mut out.under, (WHEEL_CX, WHEEL_CY), inner_r, r_out, a0, a1, fill, segs);
                draw_wedge_rim(out, inner_r, r_out, a0, a1, segs, is_hl, assign_pulse, bound_slot.is_some(), align_col, gold_hi, cyan_hi, alpha);

                // Wedge content anchor along mid-radius
                let mid_r = (inner_r + r_out) * 0.50;
                let wx = WHEEL_CX + mid_ang.cos() * mid_r;
                let wy = WHEEL_CY + mid_ang.sin() * mid_r;

                let icon_dim = if count > 8 { 28.0 * scale } else { 34.0 * scale };
                let icon_cx = wx;
                let icon_cy = wy - 10.0 * scale;
                let well = [
                    icon_cx - icon_dim * 0.5,
                    icon_cy - icon_dim * 0.5,
                    icon_dim,
                    icon_dim,
                ];
                push_chamfered_rect(&mut out.under, well, 3.0, [0.012, 0.036, 0.048, 0.94 * alpha]);
                let icon_alpha = if armor_restricted {
                    0.26 * alpha
                } else if affordable {
                    alpha
                } else {
                    0.42 * alpha
                };
                if let Some(uv) = icon_atlas.and_then(|ia| ia.resolve_spell_uv(spell_id)) {
                    push_textured_rect(
                        &mut out.icons,
                        [well[0] + 1.5, well[1] + 1.5, well[2] - 3.0, well[3] - 3.0],
                        uv,
                        if armor_restricted {
                            [0.55, 0.55, 0.58, icon_alpha]
                        } else {
                            [1.0, 1.0, 1.0, icon_alpha]
                        },
                    );
                } else {
                    draw_procedural_force_glyph(
                        &mut out.over,
                        meta,
                        (icon_cx, icon_cy),
                        icon_dim * 0.36,
                        icon_alpha,
                    );
                }
                push_chamfered_border(
                    &mut out.over,
                    well,
                    3.0,
                    if is_hl { 1.4 } else { 0.9 },
                    if armor_restricted {
                        [crimson[0], crimson[1], crimson[2], 0.72 * alpha]
                    } else if is_hl {
                        gold_hi
                    } else {
                        [align_col[0], align_col[1], align_col[2], 0.72 * alpha]
                    },
                );

                // Crisp pure-ASCII short spell name beneath icon
                let name_sz = if count > 8 { 9.2 * scale } else { 10.6 * scale };
                let nw = measure_text(font, meta.short_name, name_sz, 0.25);
                let nx = wx - nw * 0.5;
                let ny = icon_cy + icon_dim * 0.5 + 3.5 * scale;
                draw_text(&mut out.text, &mut out.over, font, meta.short_name, nx + 1.0, ny + 1.0, name_sz, shadow, 0.25);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    meta.short_name,
                    nx,
                    ny,
                    name_sz,
                    if !affordable {
                        text_dim
                    } else if is_hl {
                        text_hi
                    } else {
                        text_mid
                    },
                    0.25,
                );

                // Armor-restriction tag OR tier pips (1..=3 compact diamonds under spell label)
                if armor_restricted {
                    let ar_lbl = "ARMOR";
                    let ar_sz = 8.2 * scale;
                    let aw = measure_text(font, ar_lbl, ar_sz, 0.16);
                    let ax = wx - aw * 0.5;
                    let ay = ny + name_sz + 2.5 * scale;
                    draw_text(&mut out.text, &mut out.over, font, ar_lbl, ax + 0.8, ay + 0.8, ar_sz, shadow, 0.16);
                    draw_text(&mut out.text, &mut out.over, font, ar_lbl, ax, ay, ar_sz, crimson, 0.16);
                } else {
                    let pips = meta.tier.min(3);
                    let pip_y = ny + name_sz + 4.5 * scale;
                    let pip_step = 7.0 * scale;
                    let pip_x0 = wx - ((pips.saturating_sub(1)) as f32 * pip_step) * 0.5;
                    for p in 0..pips {
                        let px = pip_x0 + p as f32 * pip_step;
                        let pr = 2.1 * scale;
                        let pc = if is_hl { gold_hi } else { [align_col[0], align_col[1], align_col[2], 0.86 * alpha] };
                        push_quad(
                            &mut out.over,
                            (px, pip_y - pr),
                            (px + pr, pip_y),
                            (px, pip_y + pr),
                            (px - pr, pip_y),
                            pc,
                        );
                    }
                }

                if let Some(slot) = bound_slot {
                    draw_wedge_bound_badge(out, font, mid_ang, r_out, scale, slot, assign_pulse, is_hl, gold_hi, alpha);
                }
            }
        }
    } else {
        // Empty category ring background
        push_arc_sector(
            &mut out.under,
            (WHEEL_CX, WHEEL_CY),
            inner_r,
            outer_r,
            0.0,
            TAU,
            [0.018, 0.048, 0.058, 0.78 * alpha],
            48,
        );
    }

    // 4. Center KOTOR II Terminal Hub (Spell/Item details in Assign Mode, or Force/Items readout in Quick-Use Mode)
    push_disc(&mut out.over, (WHEEL_CX, WHEEL_CY), inner_r - 5.0, [0.014, 0.050, 0.060, 0.96 * alpha], 48);
    push_ring(
        &mut out.over,
        (WHEEL_CX, WHEEL_CY),
        inner_r - 5.0,
        2.0,
        if state.highlighted_wedge.is_some() { gold_hi } else { teal },
        48,
    );
    push_ring(
        &mut out.over,
        (WHEEL_CX, WHEEL_CY),
        inner_r - 10.0,
        0.9,
        [0.18, 0.72, 0.72, 0.38 * alpha],
        48,
    );

    // Aim pointer needle when Right Stick is deflected
    if let Some((ax, ay)) = state.stick_aim_dir {
        let p0 = (WHEEL_CX + ax * (inner_r - 9.0), WHEEL_CY + ay * (inner_r - 9.0));
        let p1 = (WHEEL_CX + ax * (inner_r + 9.0), WHEEL_CY + ay * (inner_r + 9.0));
        push_line(&mut out.over, p0, p1, 3.0, gold_hi);
    }

    if let Some(item) = state.highlighted_item() {
        let cd = ctx.item_cooldown_for_entry(&item.resref, item.kind);
        let usable = !ctx.items_blocked && item.count > 0 && cd <= 0.02;

        let mode_lbl = "ASSIGN ITEM // 0.20X";
        let mw = measure_text(font, mode_lbl, 8.8, 0.35);
        draw_text(&mut out.text, &mut out.over, font, mode_lbl, WHEEL_CX - mw * 0.5, WHEEL_CY - 52.0, 8.8, gold_hi, 0.35);

        let title = truncate_text_to_width(font, &item.name, 12.6, 0.35, (inner_r - 14.0) * 1.9);
        let tw = measure_text(font, &title, 12.6, 0.35);
        draw_text(&mut out.text, &mut out.over, font, &title, WHEEL_CX - tw * 0.5, WHEEL_CY - 33.0, 12.6, text_hi, 0.35);

        let stat_line = if item.count == 0 {
            format!("OUT OF STOCK | {}", item.kind.label())
        } else if cd > 0.02 {
            if item.is_unlimited() {
                format!("CD {:.1}S | {}", cd, item.kind.label())
            } else {
                format!("CD {:.1}S | QTY X{}", cd, item.count)
            }
        } else if item.is_unlimited() {
            format!("READY | {}", item.kind.label())
        } else {
            format!("QTY X{} | {}", item.count, item.kind.label())
        };
        let sw = measure_text(font, &stat_line, 9.4, 0.22);
        let scol = if usable { emerald } else { crimson };
        draw_text(&mut out.text, &mut out.over, font, &stat_line, WHEEL_CX - sw * 0.5, WHEEL_CY - 12.0, 9.4, scol, 0.22);

        let (line1, line2) = split_two_lines(item.kind.tagline(), 20);
        let l1w = measure_text(font, &line1, 8.2, 0.16);
        draw_text(&mut out.text, &mut out.over, font, &line1, WHEEL_CX - l1w * 0.5, WHEEL_CY + 7.0, 8.2, text_mid, 0.16);
        if !line2.is_empty() {
            let l2w = measure_text(font, &line2, 8.2, 0.16);
            draw_text(&mut out.text, &mut out.over, font, &line2, WHEEL_CX - l2w * 0.5, WHEEL_CY + 19.0, 8.2, text_mid, 0.16);
        }

        let prompt = "PRESS X A B LT RT Y";
        let pw = measure_text(font, prompt, 8.8, 0.22);
        draw_text(&mut out.text, &mut out.over, font, prompt, WHEEL_CX - pw * 0.5, WHEEL_CY + 38.0, 8.8, gold_hi, 0.22);
    } else if let Some(spell_id) = state.highlighted_spell()
        && let Some(meta) = lookup_force_spell(spell_id)
    {
        let cost = ctx.effective_fp_cost(spell_id);
        let cd = ctx.cooldown_remaining_s(spell_id);
        let armor_restricted = ctx.is_spell_restricted_by_armor(spell_id);
        let affordable =
            !ctx.force_blocked && !armor_restricted && ctx.current_fp + 0.001 >= cost && cd <= 0.02;

        let mode_lbl = if armor_restricted {
            RESTRICTED_BY_ARMOR_LABEL
        } else {
            "ASSIGN MODE // 0.20X"
        };
        let mw = measure_text(font, mode_lbl, 8.8, 0.35);
        draw_text(
            &mut out.text,
            &mut out.over,
            font,
            mode_lbl,
            WHEEL_CX - mw * 0.5,
            WHEEL_CY - 52.0,
            8.8,
            if armor_restricted { crimson } else { gold_hi },
            0.35,
        );

        let title = truncate_text_to_width(font, meta.name, 13.0, 0.40, (inner_r - 14.0) * 1.9);
        let tw = measure_text(font, &title, 13.0, 0.40);
        draw_text(
            &mut out.text,
            &mut out.over,
            font,
            &title,
            WHEEL_CX - tw * 0.5,
            WHEEL_CY - 33.0,
            13.0,
            if armor_restricted { text_dim } else { text_hi },
            0.40,
        );

        let stat_line = if armor_restricted {
            RESTRICTED_BY_ARMOR_LABEL.to_string()
        } else if cd > 0.02 {
            format!("CD {:.1}S | {} FP", cd, cost.round() as i32)
        } else {
            format!("{} FP | T{} | {}", cost.round() as i32, meta.tier, meta.alignment.label())
        };
        let sw = measure_text(font, &stat_line, 9.4, 0.25);
        let scol = if affordable { cyan_hi } else { crimson };
        draw_text(&mut out.text, &mut out.over, font, &stat_line, WHEEL_CX - sw * 0.5, WHEEL_CY - 12.0, 9.4, scol, 0.25);

        // Concise tagline (split cleanly across 2 short lines inside hub)
        let (line1, line2) = split_two_lines(meta.tagline, 20);
        let l1w = measure_text(font, &line1, 8.2, 0.16);
        draw_text(&mut out.text, &mut out.over, font, &line1, WHEEL_CX - l1w * 0.5, WHEEL_CY + 7.0, 8.2, text_mid, 0.16);
        if !line2.is_empty() {
            let l2w = measure_text(font, &line2, 8.2, 0.16);
            draw_text(&mut out.text, &mut out.over, font, &line2, WHEEL_CX - l2w * 0.5, WHEEL_CY + 19.0, 8.2, text_mid, 0.16);
        }

        let prompt = "PRESS X A B LT RT Y";
        let pw = measure_text(font, prompt, 8.8, 0.22);
        draw_text(&mut out.text, &mut out.over, font, prompt, WHEEL_CX - pw * 0.5, WHEEL_CY + 38.0, 8.8, gold_hi, 0.22);
    } else {
        // Neutral / Instant Quick-Cast or Quick-Use center hub
        let on_items = state.page == ForceWheelPage::UseableItems || !state.has_force_powers();
        let mode_lbl = if ctx.mounted_on_speeder {
            "SADDLE WHEEL // 0.20X"
        } else if on_items {
            "QUICK-USE // 0.20X"
        } else {
            "QUICK-CAST // 0.20X"
        };
        let mw = measure_text(font, mode_lbl, 8.8, 0.32);
        draw_text(&mut out.text, &mut out.over, font, mode_lbl, WHEEL_CX - mw * 0.5, WHEEL_CY - 48.0, 8.8, cyan_hi, 0.32);

        let heading = if count == 0 {
            if state.page == ForceWheelPage::UseableItems {
                "NO USEABLE ITEMS"
            } else {
                "NO KNOWN POWERS"
            }
        } else if on_items {
            "ITEMS WHEEL"
        } else {
            "FORCE WHEEL"
        };
        let hw = measure_text(font, heading, 13.0, 0.40);
        draw_text(&mut out.text, &mut out.over, font, heading, WHEEL_CX - hw * 0.5, WHEEL_CY - 27.0, 13.0, text_hi, 0.40);

        if state.has_force_powers() && ctx.max_fp > 1.0 && !on_items {
            // Mini FP bar inside hub for Force pages
            let fp_frac = (ctx.current_fp / ctx.max_fp.max(1.0)).clamp(0.0, 1.0);
            let bar = [WHEEL_CX - 54.0, WHEEL_CY - 4.0, 108.0, 7.0];
            push_rect(&mut out.over, bar, [0.04, 0.10, 0.18, 0.90 * alpha]);
            push_rect(&mut out.over, [bar[0], bar[1], bar[2] * fp_frac, bar[3]], [0.22, 0.78, 0.96, alpha]);
            push_border(&mut out.over, bar, 0.9, [0.22, 0.80, 0.82, 0.75 * alpha]);
            let fp_txt = format!("FP {} / {}", ctx.current_fp.floor() as i32, ctx.max_fp.round() as i32);
            let fw = measure_text(font, &fp_txt, 9.2, 0.25);
            draw_text(&mut out.text, &mut out.over, font, &fp_txt, WHEEL_CX - fw * 0.5, WHEEL_CY + 8.0, 9.2, text_mid, 0.25);
        } else {
            let stock_txt = format_item_wheel_stock_summary(&state.item_wedges);
            let sw = measure_text(font, &stock_txt, 8.8, 0.20);
            draw_text(&mut out.text, &mut out.over, font, &stock_txt, WHEEL_CX - sw * 0.5, WHEEL_CY + 2.0, 8.8, emerald, 0.20);
        }

        let p1 = if on_items {
            "TAP X A B LT RT Y: USE"
        } else {
            "TAP X A B LT RT Y: CAST"
        };
        let p1w = measure_text(font, p1, 8.2, 0.16);
        draw_text(&mut out.text, &mut out.over, font, p1, WHEEL_CX - p1w * 0.5, WHEEL_CY + 26.0, 8.2, gold_hi, 0.16);

        let p2 = "R-STICK / D-PAD: BIND";
        let p2w = measure_text(font, p2, 8.0, 0.14);
        draw_text(&mut out.text, &mut out.over, font, p2, WHEEL_CX - p2w * 0.5, WHEEL_CY + 39.0, 8.0, text_dim, 0.14);
    }

    // 5. Bottom 6-Button Mixed Prepared Loadout Strip (`[X] [A] [B] [LT] [RT] [Y]`) + Controls Footer
    draw_wheel_bottom_prepared_strip(state, ctx, alpha, font, icon_atlas, out);
}

/// Formats the neutral center-hub stock readout for the `UseableItems` page without ever
/// summing `UNLIMITED_ITEM_COUNT` (`u32::MAX`) into finite consumable charges.
fn format_item_wheel_stock_summary(item_wedges: &[UseableItemEntry]) -> String {
    let mut unlimited_cnt: usize = 0;
    let mut droid_tech_cnt: usize = 0;
    let mut consumable_cnt: usize = 0;
    let mut total_charges: u32 = 0;
    for item in item_wedges {
        if item.is_unlimited() {
            if item.count > 0 {
                unlimited_cnt += 1;
                if item.kind == UseableItemKind::DroidTech {
                    droid_tech_cnt += 1;
                }
            }
        } else {
            consumable_cnt += 1;
            total_charges = total_charges.saturating_add(item.count);
        }
    }
    if unlimited_cnt > 0 {
        if droid_tech_cnt == unlimited_cnt {
            if consumable_cnt > 0 {
                format!("{unlimited_cnt} TECH | {total_charges} CHARGES")
            } else {
                format!("{unlimited_cnt} TECH READY")
            }
        } else if consumable_cnt > 0 {
            format!("{unlimited_cnt} READY | {total_charges} CHARGES")
        } else {
            format!("{unlimited_cnt} RECHARGEABLE")
        }
    } else {
        format!("{} ITEMS | {} CHARGES", item_wedges.len(), total_charges)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wedge_rim(
    out: &mut WheelDrawBuffers,
    inner_r: f32,
    r_out: f32,
    a0: f32,
    a1: f32,
    segs: usize,
    is_hl: bool,
    assign_pulse: f32,
    is_bound: bool,
    accent_col: [f32; 4],
    gold_hi: [f32; 4],
    cyan_hi: [f32; 4],
    alpha: f32,
) {
    if is_hl || assign_pulse > 0.05 {
        let rim = if assign_pulse > 0.05 {
            [1.0, 0.96, 0.68, alpha]
        } else {
            gold_hi
        };
        push_arc_sector(&mut out.over, (WHEEL_CX, WHEEL_CY), r_out - 5.0, r_out, a0, a1, rim, segs);
        push_arc_sector(&mut out.over, (WHEEL_CX, WHEEL_CY), inner_r, inner_r + 2.5, a0, a1, cyan_hi, segs);
    } else if is_bound {
        push_arc_sector(
            &mut out.over,
            (WHEEL_CX, WHEEL_CY),
            r_out - 3.0,
            r_out,
            a0,
            a1,
            [accent_col[0], accent_col[1], accent_col[2], 0.82 * alpha],
            segs,
        );
    } else {
        push_arc_sector(
            &mut out.over,
            (WHEEL_CX, WHEEL_CY),
            r_out - 1.5,
            r_out,
            a0,
            a1,
            [0.16, 0.58, 0.62, 0.45 * alpha],
            segs,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wedge_bound_badge(
    out: &mut WheelDrawBuffers,
    font: Option<WheelFontRef<'_>>,
    mid_ang: f32,
    r_out: f32,
    scale: f32,
    slot: PreparedSlot,
    assign_pulse: f32,
    is_hl: bool,
    gold_hi: [f32; 4],
    alpha: f32,
) {
    let badge_r = r_out - 20.0 * scale;
    let bx = WHEEL_CX + mid_ang.cos() * badge_r;
    let by = WHEEL_CY + mid_ang.sin() * badge_r;
    let lbl = slot.badge();
    let bsz = 9.4 * scale;
    let bw = (measure_text(font, lbl, bsz, 0.15) + 8.0).max(24.0 * scale);
    let bh = 15.5 * scale;
    let br = [bx - bw * 0.5, by - bh * 0.5, bw, bh];
    let slot_col = slot.accent_rgba();
    push_chamfered_rect(&mut out.over, br, 2.5, [0.015, 0.045, 0.058, 0.96 * alpha]);
    push_chamfered_border(
        &mut out.over,
        br,
        2.5,
        if assign_pulse > 0.05 || is_hl { 1.5 } else { 1.05 },
        if assign_pulse > 0.05 {
            gold_hi
        } else {
            [slot_col[0], slot_col[1], slot_col[2], alpha]
        },
    );
    let tw = measure_text(font, lbl, bsz, 0.15);
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        lbl,
        bx - tw * 0.5,
        by - bsz * 0.5 - 0.3,
        bsz,
        [slot_col[0], slot_col[1], slot_col[2], alpha],
        0.15,
    );
}

fn draw_category_tabs(
    state: &ForceWheelState,
    alpha: f32,
    font: Option<WheelFontRef<'_>>,
    out: &mut WheelDrawBuffers,
) {
    let gold_hi = [0.98, 0.84, 0.34, alpha];
    let cyan_hi = [0.34, 0.98, 0.92, alpha];
    let teal = [0.16, 0.72, 0.74, 0.88 * alpha];
    let text_hi = [0.94, 1.00, 0.98, alpha];
    let text_dim = [0.54, 0.72, 0.74, 0.76 * alpha];

    // Left / Right D-Pad chevrons flanking the 3 category tabs
    let chev_col = if state.page_flip_flash_s > 0.02 { gold_hi } else { cyan_hi };
    let lx = TAB_FORCE_ATTACK_RECT[0] - 24.0;
    let cy = TAB_FORCE_ATTACK_RECT[1] + TAB_FORCE_ATTACK_RECT[3] * 0.5;
    push_tri(&mut out.over, (lx - 7.0, cy), (lx + 4.0, cy - 8.0), (lx + 4.0, cy + 8.0), chev_col);
    let rx = TAB_USEABLE_ITEMS_RECT[0] + TAB_USEABLE_ITEMS_RECT[2] + 24.0;
    push_tri(&mut out.over, (rx + 7.0, cy), (rx - 4.0, cy - 8.0), (rx - 4.0, cy + 8.0), chev_col);

    let dpad_hint = "D-PAD L / R";
    let dhw = measure_text(font, dpad_hint, 8.2, 0.20);
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        dpad_hint,
        WHEEL_CX - dhw * 0.5,
        TAB_FORCE_ATTACK_RECT[1] - 14.0,
        8.2,
        text_dim,
        0.20,
    );

    let tabs = [
        (ForceWheelPage::ForceAttack, TAB_FORCE_ATTACK_RECT, state.attack_wedges.len()),
        (ForceWheelPage::ForceSupport, TAB_FORCE_SUPPORT_RECT, state.support_wedges.len()),
        (ForceWheelPage::UseableItems, TAB_USEABLE_ITEMS_RECT, state.item_wedges.len()),
    ];
    for (page, rect, count) in tabs {
        let active = state.page == page;
        let fill = if active {
            [0.055, 0.22, 0.24, 0.94 * alpha]
        } else {
            [0.018, 0.054, 0.066, 0.84 * alpha]
        };
        let border = if active {
            gold_hi
        } else if count == 0 {
            [0.14, 0.36, 0.40, 0.52 * alpha]
        } else {
            teal
        };
        push_chamfered_rect(&mut out.under, rect, 5.0, fill);
        push_chamfered_border(&mut out.over, rect, 5.0, if active { 1.6 } else { 1.0 }, border);
        if active {
            push_rect(
                &mut out.over,
                [rect[0] + 10.0, rect[1] + rect[3] - 3.0, rect[2] - 20.0, 2.6],
                gold_hi,
            );
        }
        let lbl = format!("{} ({})", page.title(), count);
        let lw = measure_text(font, &lbl, 10.2, 0.26);
        draw_text(
            &mut out.text,
            &mut out.over,
            font,
            &lbl,
            rect[0] + (rect[2] - lw) * 0.5,
            rect[1] + 11.0,
            10.2,
            if active { text_hi } else { text_dim },
            0.26,
        );
    }
}

fn draw_wheel_bottom_prepared_strip(
    state: &ForceWheelState,
    ctx: &ForceWheelCastContext,
    alpha: f32,
    font: Option<WheelFontRef<'_>>,
    icon_atlas: Option<WheelIconAtlasRef<'_>>,
    out: &mut WheelDrawBuffers,
) {
    let gold_hi = [0.98, 0.84, 0.34, alpha];
    let cyan_hi = [0.34, 0.98, 0.92, alpha];
    let emerald = [0.30, 0.94, 0.56, alpha];
    let crimson = [0.96, 0.34, 0.32, alpha];
    let teal = [0.16, 0.68, 0.72, 0.82 * alpha];
    let text_hi = [0.94, 1.00, 0.98, alpha];
    let text_dim = [0.46, 0.62, 0.66, 0.80 * alpha];

    for slot in PreparedSlot::ALL {
        let r = wheel_bottom_strip_slot_rect(slot);
        let bound = state.prepared[slot.index()].as_ref();
        let slot_col = slot.accent_rgba();
        let assign_flash = state
            .assign_flash
            .as_ref()
            .filter(|f| f.slot == slot)
            .map_or(0.0, |f| (f.remaining_s / 0.65).clamp(0.0, 1.0));
        let cast_flash = state
            .cast_flash
            .as_ref()
            .filter(|f| f.slot == slot)
            .map_or(0.0, |f| (f.remaining_s / 0.35).clamp(0.0, 1.0));

        let fill = if assign_flash > 0.05 {
            [0.24 * assign_flash + 0.04, 0.22 * assign_flash + 0.08, 0.04, 0.95 * alpha]
        } else if cast_flash > 0.05 {
            [0.04, 0.26 * cast_flash + 0.08, 0.30 * cast_flash + 0.10, 0.95 * alpha]
        } else {
            [0.018, 0.056, 0.070, 0.92 * alpha]
        };
        let border = if assign_flash > 0.05 {
            gold_hi
        } else if cast_flash > 0.05 {
            cyan_hi
        } else if bound.is_some() {
            teal
        } else {
            [0.16, 0.34, 0.38, 0.55 * alpha]
        };
        push_chamfered_rect(&mut out.under, r, 4.0, fill);
        push_chamfered_border(
            &mut out.over,
            r,
            4.0,
            if assign_flash > 0.05 || cast_flash > 0.05 { 1.6 } else { 1.0 },
            border,
        );

        // Mini 28x28 icon on left
        let icon_r = [r[0] + 6.0, r[1] + 8.0, 28.0, 28.0];
        push_rect(&mut out.under, icon_r, [0.010, 0.032, 0.044, 0.94 * alpha]);
        match bound {
            Some(WheelSlotBinding::ForcePower(spell_id)) => {
                if let Some(meta) = lookup_force_spell(*spell_id) {
                    let cost = ctx.effective_fp_cost(*spell_id);
                    let cd = ctx.cooldown_remaining_s(*spell_id);
                    let armor_restricted = ctx.is_spell_restricted_by_armor(*spell_id);
                    let usable =
                        !ctx.force_blocked && !armor_restricted && ctx.current_fp + 0.001 >= cost && cd <= 0.02;
                    let ia = if armor_restricted {
                        0.26 * alpha
                    } else if usable {
                        alpha
                    } else {
                        0.40 * alpha
                    };
                    if let Some(uv) = icon_atlas.and_then(|a| a.resolve_spell_uv(*spell_id)) {
                        push_textured_rect(
                            &mut out.icons,
                            icon_r,
                            uv,
                            if armor_restricted {
                                [0.55, 0.55, 0.58, ia]
                            } else {
                                [1.0, 1.0, 1.0, ia]
                            },
                        );
                    } else {
                        draw_procedural_force_glyph(
                            &mut out.over,
                            meta,
                            (icon_r[0] + 14.0, icon_r[1] + 14.0),
                            10.5,
                            ia,
                        );
                    }
                    draw_text(
                        &mut out.text,
                        &mut out.over,
                        font,
                        slot.badge(),
                        r[0] + 38.0,
                        r[1] + 6.0,
                        9.2,
                        [slot_col[0], slot_col[1], slot_col[2], alpha],
                        0.18,
                    );
                    let fp_str = if armor_restricted {
                        "ARMOR".to_string()
                    } else {
                        format!("{}", cost.round() as i32)
                    };
                    let fpw = measure_text(font, &fp_str, 8.6, 0.14);
                    draw_text(
                        &mut out.text,
                        &mut out.over,
                        font,
                        &fp_str,
                        r[0] + r[2] - fpw - 6.0,
                        r[1] + 6.5,
                        8.6,
                        if usable { text_dim } else { crimson },
                        0.14,
                    );
                    let nm = truncate_text_to_width(font, meta.short_name, 9.2, 0.16, r[2] - 42.0);
                    draw_text(
                        &mut out.text,
                        &mut out.over,
                        font,
                        &nm,
                        r[0] + 38.0,
                        r[1] + 24.0,
                        9.2,
                        if usable { text_hi } else { text_dim },
                        0.16,
                    );
                }
            }
            Some(WheelSlotBinding::UseableItem(resref)) => {
                let item = state.resolve_item_entry(resref);
                let cd = ctx.item_cooldown_for_entry(&item.resref, item.kind);
                let usable = !ctx.items_blocked && item.count > 0 && cd <= 0.02;
                let ia = if usable { alpha } else { 0.36 * alpha };
                if let Some(uv) = icon_atlas.and_then(|a| a.resolve_item_uv(&item)) {
                    push_textured_rect(&mut out.icons, icon_r, uv, [1.0, 1.0, 1.0, ia]);
                } else {
                    draw_procedural_item_glyph(
                        &mut out.over,
                        item.kind,
                        (icon_r[0] + 14.0, icon_r[1] + 14.0),
                        10.5,
                        ia,
                    );
                }
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    slot.badge(),
                    r[0] + 38.0,
                    r[1] + 6.0,
                    9.2,
                    [slot_col[0], slot_col[1], slot_col[2], alpha],
                    0.18,
                );
                let qty_str = if cd > 0.02 {
                    format!("{:.1}S", cd)
                } else {
                    item.qty_badge()
                };
                let qw = measure_text(font, &qty_str, 8.6, 0.14);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &qty_str,
                    r[0] + r[2] - qw - 6.0,
                    r[1] + 6.5,
                    8.6,
                    if item.count > 0 { emerald } else { crimson },
                    0.14,
                );
                let nm = truncate_text_to_width(font, &item.short_name, 9.0, 0.14, r[2] - 42.0);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &nm,
                    r[0] + 38.0,
                    r[1] + 24.0,
                    9.0,
                    if usable { text_hi } else { text_dim },
                    0.14,
                );
            }
            None => {
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    slot.badge(),
                    r[0] + 38.0,
                    r[1] + 6.0,
                    9.2,
                    [slot_col[0], slot_col[1], slot_col[2], 0.75 * alpha],
                    0.18,
                );
                draw_text(&mut out.text, &mut out.over, font, "EMPTY", r[0] + 38.0, r[1] + 24.0, 8.8, text_dim, 0.16);
            }
        }
    }

    let footer = if state.highlighted_wedge.is_some() {
        "PRESS X / A / B / LT / RT / Y TO ASSIGN  |  D-PAD L/R: SWAP MENU  |  R3: NEUTRAL  |  RELEASE RB: CLOSE"
    } else {
        "D-PAD L/R: FORCE / ITEMS  |  R-STICK: HIGHLIGHT TO ASSIGN  |  X A B LT RT Y: QUICK-USE  |  RELEASE RB: CLOSE"
    };
    let fw = measure_text(font, footer, 8.8, 0.18);
    draw_text(&mut out.text, &mut out.over, font, footer, WHEEL_CX - fw * 0.5, 670.0, 8.8, text_dim, 0.18);
}

/// Renders the sleek bottom-left compact `RB` 6-Button Prepared Hotkey Dock (`246 x 94 px`) that
/// replaces the 4 bulky Force power slots (`BUFF | STUN | OFF | DEBUF`) for both Force users and
/// non-Force companions while leaving utility slots (`MED | SABER/IMPLT | FORCE | MINE`) unobstructed!
pub fn draw_compact_prepared_dock(
    state: &ForceWheelState,
    ctx: &ForceWheelCastContext,
    origin: (f32, f32),
    font: Option<WheelFontRef<'_>>,
    icon_atlas: Option<WheelIconAtlasRef<'_>>,
    out: &mut WheelDrawBuffers,
) {
    let tray = compact_dock_rect(origin);
    let tray_bg = [0.024, 0.070, 0.088, 0.88];
    let tile_bg = [0.016, 0.048, 0.062, 0.92];
    let border_teal = [0.16, 0.68, 0.72, 0.92];
    let cyan_hi = [0.34, 0.98, 0.92, 1.0];
    let emerald = [0.30, 0.94, 0.56, 1.0];
    let gold_hi = [0.98, 0.84, 0.34, 1.0];
    let amber = [0.96, 0.78, 0.30, 0.98];
    let crimson = [0.96, 0.32, 0.32, 0.96];
    let text_hi = [0.94, 1.00, 0.98, 1.0];
    let text_mid = [0.64, 0.92, 0.90, 0.96];
    let text_dim = [0.46, 0.60, 0.64, 0.80];

    let rb_active = state.is_open();
    let has_force = state.has_force_powers();
    let has_droid_tech = state
        .item_wedges
        .iter()
        .any(|it| it.kind == UseableItemKind::DroidTech);
    push_chamfered_rect(&mut out.under, tray, 5.0, tray_bg);
    push_chamfered_border(
        &mut out.over,
        tray,
        5.0,
        if rb_active { 1.5 } else { 1.1 },
        if rb_active { cyan_hi } else { border_teal },
    );

    // Header strip (`y = origin.1 + 3 .. origin.1 + 17`)
    let badge_w = if has_force || has_droid_tech { 104.0 } else { 96.0 };
    let badge_r = [origin.0 + 6.5, origin.1 + 3.5, badge_w, 14.0];
    push_chamfered_rect(
        &mut out.over,
        badge_r,
        2.5,
        if rb_active { [0.08, 0.30, 0.32, 0.96] } else { [0.03, 0.12, 0.15, 0.94] },
    );
    push_chamfered_border(&mut out.over, badge_r, 2.5, 0.85, if rb_active { gold_hi } else { border_teal });
    let badge_lbl = if has_force {
        "[RB] FORCE / ITEMS"
    } else if has_droid_tech {
        "[RB] DROID / ITEMS"
    } else {
        "[RB] ITEMS WHEEL"
    };
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        badge_lbl,
        badge_r[0] + 4.5,
        badge_r[1] + 2.5,
        7.8,
        if rb_active { gold_hi } else { cyan_hi },
        0.12,
    );

    let right_hdr = if has_force && ctx.max_fp > 1.0 {
        format!(
            "FP {}/{} | {}",
            ctx.current_fp.floor() as i32,
            ctx.max_fp.round() as i32,
            state.page.short_tag()
        )
    } else {
        format!("ITEMS ({}) | {}", state.item_wedges.len(), state.page.short_tag())
    };
    let fhw = measure_text(font, &right_hdr, 7.8, 0.12);
    draw_text(
        &mut out.text,
        &mut out.over,
        font,
        &right_hdr,
        origin.0 + COMPACT_DOCK_W - fhw - 7.0,
        origin.1 + 6.0,
        7.8,
        text_mid,
        0.12,
    );

    // 2x3 Mixed Prepared Mini-Tiles (`[LT] [Y] [RT]` over `[X] [A] [B]`)
    for slot in PreparedSlot::DOCK_GRID_ORDER {
        let r = compact_dock_slot_rect(origin, slot);
        let bound = state.prepared[slot.index()].as_ref();
        let slot_col = slot.accent_rgba();
        let assign_flash = state
            .assign_flash
            .as_ref()
            .filter(|f| f.slot == slot)
            .map_or(0.0, |f| (f.remaining_s / 0.65).clamp(0.0, 1.0));
        let cast_flash = state
            .cast_flash
            .as_ref()
            .filter(|f| f.slot == slot)
            .map_or(0.0, |f| (f.remaining_s / 0.35).clamp(0.0, 1.0));

        let fill = if assign_flash > 0.05 {
            [0.24 * assign_flash + 0.04, 0.20 * assign_flash + 0.08, 0.04, 0.96]
        } else if cast_flash > 0.05 {
            [0.04, 0.26 * cast_flash + 0.06, 0.30 * cast_flash + 0.08, 0.96]
        } else {
            tile_bg
        };
        let border = if assign_flash > 0.05 {
            gold_hi
        } else if cast_flash > 0.05 {
            cyan_hi
        } else if bound.is_some() {
            [0.14, 0.50, 0.54, 0.72]
        } else {
            [0.16, 0.28, 0.32, 0.45]
        };
        push_chamfered_rect(&mut out.under, r, 2.5, fill);
        push_chamfered_border(&mut out.over, r, 2.5, if assign_flash > 0.05 { 1.3 } else { 0.85 }, border);

        // 22x22 icon well on the left of each mini-tile
        let well = [r[0] + 3.5, r[1] + 5.5, 22.0, 22.0];
        push_rect(&mut out.under, well, [0.008, 0.026, 0.036, 0.96]);

        match bound {
            Some(WheelSlotBinding::ForcePower(spell_id)) => {
                if let Some(meta) = lookup_force_spell(*spell_id) {
                    let cost = ctx.effective_fp_cost(*spell_id);
                    let cd = ctx.cooldown_remaining_s(*spell_id);
                    let cooling = cd > 0.02;
                    let armor_restricted = ctx.is_spell_restricted_by_armor(*spell_id);
                    let usable =
                        !ctx.force_blocked && !armor_restricted && ctx.current_fp + 0.001 >= cost && !cooling;
                    let ia = if armor_restricted {
                        0.26
                    } else if usable {
                        1.0
                    } else {
                        0.38
                    };

                    if let Some(uv) = icon_atlas.and_then(|a| a.resolve_spell_uv(*spell_id)) {
                        push_textured_rect(
                            &mut out.icons,
                            well,
                            uv,
                            if armor_restricted {
                                [0.55, 0.55, 0.58, ia]
                            } else {
                                [1.0, 1.0, 1.0, ia]
                            },
                        );
                    } else {
                        draw_procedural_force_glyph(
                            &mut out.over,
                            meta,
                            (well[0] + 11.0, well[1] + 11.0),
                            8.5,
                            ia,
                        );
                    }
                    if cooling {
                        let cd_frac = (cd / meta.base_cooldown_s.max(0.5)).clamp(0.0, 1.0);
                        let sh = well[3] * cd_frac;
                        push_rect(&mut out.over, [well[0], well[1] + well[3] - sh, well[2], sh], [0.01, 0.02, 0.04, 0.72]);
                        push_rect(&mut out.over, [well[0], well[1] + well[3] - sh, well[2], 1.5], amber);
                    }

                    // Top-right: button label + FP cost (or ARMOR badge when armor-restricted)
                    draw_text(&mut out.text, &mut out.over, font, slot.label(), r[0] + 28.0, r[1] + 4.5, 8.2, slot_col, 0.14);
                    let cost_str = if armor_restricted {
                        "ARMOR".to_string()
                    } else {
                        format!("{}", cost.round() as i32)
                    };
                    let cw = measure_text(font, &cost_str, 7.6, 0.10);
                    draw_text(
                        &mut out.text,
                        &mut out.over,
                        font,
                        &cost_str,
                        r[0] + r[2] - cw - 3.5,
                        r[1] + 4.8,
                        7.6,
                        if !armor_restricted && ctx.current_fp + 0.001 >= cost {
                            text_dim
                        } else {
                            crimson
                        },
                        0.10,
                    );

                    // Bottom-right: crisp dock-sized spell name (or live CD countdown)
                    let bot_txt = if cooling {
                        format!("{:.1}S", cd)
                    } else {
                        truncate_text_to_width(font, meta.dock_short_name(), 8.2, 0.10, r[2] - 31.0)
                    };
                    draw_text(
                        &mut out.text,
                        &mut out.over,
                        font,
                        &bot_txt,
                        r[0] + 28.0,
                        r[1] + 18.0,
                        8.2,
                        if armor_restricted {
                            text_dim
                        } else if cooling {
                            amber
                        } else if usable {
                            text_hi
                        } else {
                            text_dim
                        },
                        0.10,
                    );
                }
            }
            Some(WheelSlotBinding::UseableItem(resref)) => {
                let item = state.resolve_item_entry(resref);
                let cd = ctx.item_cooldown_for_entry(&item.resref, item.kind);
                let cooling = cd > 0.02;
                let usable = !ctx.items_blocked && item.count > 0 && !cooling;
                let ia = if usable { 1.0 } else { 0.34 };

                if let Some(uv) = icon_atlas.and_then(|a| a.resolve_item_uv(&item)) {
                    push_textured_rect(&mut out.icons, well, uv, [1.0, 1.0, 1.0, ia]);
                } else {
                    draw_procedural_item_glyph(
                        &mut out.over,
                        item.kind,
                        (well[0] + 11.0, well[1] + 11.0),
                        8.5,
                        ia,
                    );
                }
                if cooling {
                    let cd_frac = (cd / 1.0).clamp(0.0, 1.0);
                    let sh = well[3] * cd_frac;
                    push_rect(&mut out.over, [well[0], well[1] + well[3] - sh, well[2], sh], [0.01, 0.02, 0.04, 0.72]);
                    push_rect(&mut out.over, [well[0], well[1] + well[3] - sh, well[2], 1.5], amber);
                }

                // Top-right: button label + live stack count (`X3`/`TECH` emerald or `X0` crimson)
                draw_text(&mut out.text, &mut out.over, font, slot.label(), r[0] + 28.0, r[1] + 4.5, 8.2, slot_col, 0.14);
                let qty_str = item.qty_badge();
                let qw = measure_text(font, &qty_str, 7.6, 0.10);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &qty_str,
                    r[0] + r[2] - qw - 3.5,
                    r[1] + 4.8,
                    7.6,
                    if item.count > 0 { emerald } else { crimson },
                    0.10,
                );

                // Bottom-right: crisp dock-sized item name (or live CD countdown)
                let bot_txt = if cooling {
                    format!("{:.1}S", cd)
                } else {
                    truncate_text_to_width(font, &item.dock_short_name, 8.0, 0.10, r[2] - 31.0)
                };
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    &bot_txt,
                    r[0] + 28.0,
                    r[1] + 18.0,
                    8.0,
                    if cooling { amber } else if usable { text_hi } else { text_dim },
                    0.10,
                );
            }
            None => {
                // Empty slot: subtle neutral cross + dimmed button tag
                let cx = well[0] + 11.0;
                let cy = well[1] + 11.0;
                push_line(&mut out.over, (cx - 5.0, cy - 5.0), (cx + 5.0, cy + 5.0), 1.6, [0.34, 0.42, 0.46, 0.65]);
                push_line(&mut out.over, (cx + 5.0, cy - 5.0), (cx - 5.0, cy + 5.0), 1.6, [0.34, 0.42, 0.46, 0.65]);
                draw_text(
                    &mut out.text,
                    &mut out.over,
                    font,
                    slot.label(),
                    r[0] + 28.0,
                    r[1] + 4.5,
                    8.2,
                    [slot_col[0], slot_col[1], slot_col[2], 0.65],
                    0.14,
                );
                draw_text(&mut out.text, &mut out.over, font, "---", r[0] + 28.0, r[1] + 18.0, 8.0, text_dim, 0.14);
            }
        }
    }
}

// ============================================================================
// 7. Self-Contained 2D Geometry, Vector Glyphs & Text Primitives
// ============================================================================

fn rect_contains(r: [f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn split_two_lines(text: &str, max_chars: usize) -> (String, String) {
    if text.len() <= max_chars {
        return (text.to_string(), String::new());
    }
    let mut l1 = String::new();
    let mut l2 = String::new();
    for word in text.split_whitespace() {
        if l2.is_empty() && (l1.is_empty() || l1.len() + 1 + word.len() <= max_chars) {
            if !l1.is_empty() {
                l1.push(' ');
            }
            l1.push_str(word);
        } else {
            if !l2.is_empty() {
                l2.push(' ');
            }
            l2.push_str(word);
        }
    }
    if l2.len() > max_chars + 2 {
        l2.truncate(max_chars);
        l2.push_str("..");
    }
    (l1, l2)
}

fn draw_procedural_item_glyph(
    out: &mut Vec<WheelVertex>,
    kind: UseableItemKind,
    center: (f32, f32),
    r: f32,
    alpha: f32,
) {
    let base = kind.accent_rgba();
    let col = [base[0], base[1], base[2], alpha];
    let hi = [0.95, 0.99, 1.0, alpha];
    let (cx, cy) = center;
    match kind {
        UseableItemKind::DroidTech => {
            push_ring(out, center, r * 0.74, 1.8, col, 6);
            push_line(out, (cx - r * 0.20, cy - r * 0.56), (cx + r * 0.28, cy - r * 0.04), 2.4, hi);
            push_line(out, (cx + r * 0.28, cy - r * 0.04), (cx - r * 0.26, cy + r * 0.58), 2.4, hi);
        }
        UseableItemKind::Medpac => {
            push_rect(out, [cx - r * 0.24, cy - r * 0.74, r * 0.48, r * 1.48], col);
            push_rect(out, [cx - r * 0.74, cy - r * 0.24, r * 1.48, r * 0.48], col);
            push_rect(out, [cx - r * 0.10, cy - r * 0.48, r * 0.20, r * 0.96], hi);
        }
        UseableItemKind::RepairKit => {
            push_ring(out, center, r * 0.62, 2.0, col, 8);
            push_line(out, (cx - r * 0.55, cy + r * 0.55), (cx + r * 0.55, cy - r * 0.55), 2.4, hi);
        }
        UseableItemKind::Antidote => {
            push_quad(
                out,
                (cx - r * 0.36, cy - r * 0.72),
                (cx + r * 0.36, cy - r * 0.72),
                (cx + r * 0.54, cy + r * 0.72),
                (cx - r * 0.54, cy + r * 0.72),
                col,
            );
            push_rect(out, [cx - r * 0.28, cy - r * 0.10, r * 0.56, r * 0.56], hi);
        }
        UseableItemKind::Stim => {
            push_line(out, (cx - r * 0.62, cy + r * 0.62), (cx + r * 0.62, cy - r * 0.62), 3.2, col);
            push_line(out, (cx - r * 0.20, cy + r * 0.20), (cx + r * 0.45, cy - r * 0.45), 1.4, hi);
            push_line(out, (cx - r * 0.80, cy + r * 0.80), (cx - r * 0.55, cy + r * 0.55), 1.6, hi);
        }
        UseableItemKind::EnergyShield => {
            push_quad(
                out,
                (cx - r * 0.62, cy - r * 0.60),
                (cx + r * 0.62, cy - r * 0.60),
                (cx + r * 0.56, cy + r * 0.18),
                (cx - r * 0.56, cy + r * 0.18),
                col,
            );
            push_tri(out, (cx - r * 0.56, cy + r * 0.18), (cx + r * 0.56, cy + r * 0.18), (cx, cy + r * 0.84), hi);
        }
        UseableItemKind::Grenade => {
            push_disc(out, (cx, cy + r * 0.14), r * 0.62, col, 14);
            push_rect(out, [cx - r * 0.22, cy - r * 0.76, r * 0.44, r * 0.34], hi);
            push_ring(out, (cx, cy + r * 0.14), r * 0.34, 1.4, hi, 10);
        }
        UseableItemKind::WristRocket => {
            push_tri(out, (cx + r * 0.82, cy - r * 0.82), (cx + r * 0.10, cy - r * 0.45), (cx + r * 0.45, cy - r * 0.10), hi);
            push_line(out, (cx - r * 0.70, cy + r * 0.70), (cx + r * 0.55, cy - r * 0.55), 3.0, col);
        }
        UseableItemKind::Mine => {
            push_disc(out, center, r * 0.68, col, 8);
            push_disc(out, center, r * 0.26, hi, 8);
        }
    }
}

fn draw_procedural_force_glyph(
    out: &mut Vec<WheelVertex>,
    meta: &ForceSpellMeta,
    center: (f32, f32),
    r: f32,
    alpha: f32,
) {
    let base = meta.alignment.accent_rgba();
    let col = [base[0], base[1], base[2], alpha];
    let hi = [0.95, 0.99, 1.0, alpha];
    let (cx, cy) = center;
    match meta.chain {
        ForcePowerChain::Lightning => {
            push_line(out, (cx + r * 0.25, cy - r * 0.9), (cx - r * 0.30, cy - r * 0.05), 2.4, col);
            push_line(out, (cx - r * 0.30, cy - r * 0.05), (cx + r * 0.25, cy + r * 0.05), 2.4, hi);
            push_line(out, (cx + r * 0.25, cy + r * 0.05), (cx - r * 0.25, cy + r * 0.9), 2.4, col);
        }
        ForcePowerChain::Push | ForcePowerChain::ForceScream => {
            push_disc(out, (cx - r * 0.45, cy), r * 0.22, hi, 8);
            push_arc_sector(out, (cx - r * 0.45, cy), r * 0.42, r * 0.62, -0.95, 0.95, col, 8);
            push_arc_sector(out, (cx - r * 0.45, cy), r * 0.80, r * 1.00, -0.85, 0.85, col, 8);
        }
        ForcePowerChain::Heal | ForcePowerChain::Revitalize => {
            push_rect(out, [cx - r * 0.24, cy - r * 0.72, r * 0.48, r * 1.44], col);
            push_rect(out, [cx - r * 0.72, cy - r * 0.24, r * 1.44, r * 0.48], col);
            push_rect(out, [cx - r * 0.10, cy - r * 0.48, r * 0.20, r * 0.96], hi);
        }
        ForcePowerChain::Speed => {
            for ox in [-r * 0.24, r * 0.22] {
                push_line(out, (cx + ox - r * 0.35, cy - r * 0.60), (cx + ox + r * 0.25, cy), 2.2, col);
                push_line(out, (cx + ox + r * 0.25, cy), (cx + ox - r * 0.35, cy + r * 0.60), 2.2, hi);
            }
        }
        ForcePowerChain::ForceAura | ForcePowerChain::EnergyResist | ForcePowerChain::ForceBarrier | ForcePowerChain::ForceResist => {
            push_quad(
                out,
                (cx - r * 0.62, cy - r * 0.60),
                (cx + r * 0.62, cy - r * 0.60),
                (cx + r * 0.56, cy + r * 0.18),
                (cx - r * 0.56, cy + r * 0.18),
                col,
            );
            push_tri(out, (cx - r * 0.56, cy + r * 0.18), (cx + r * 0.56, cy + r * 0.18), (cx, cy + r * 0.84), hi);
        }
        ForcePowerChain::ThrowSaber => {
            push_line(out, (cx - r * 0.75, cy + r * 0.75), (cx + r * 0.75, cy - r * 0.75), 3.0, col);
            push_line(out, (cx - r * 0.75, cy + r * 0.75), (cx + r * 0.75, cy - r * 0.75), 1.3, hi);
            push_ring(out, center, r * 0.72, 1.4, col, 14);
        }
        _ => {
            // Iconic 4-point Force star + orbital ring
            push_ring(out, center, r * 0.74, 1.6, col, 16);
            push_tri(out, (cx, cy - r * 0.85), (cx - r * 0.20, cy), (cx + r * 0.20, cy), hi);
            push_tri(out, (cx, cy + r * 0.85), (cx + r * 0.20, cy), (cx - r * 0.20, cy), hi);
            push_tri(out, (cx - r * 0.85, cy), (cx, cy + r * 0.20), (cx, cy - r * 0.20), col);
            push_tri(out, (cx + r * 0.85, cy), (cx, cy - r * 0.20), (cx, cy + r * 0.20), col);
        }
    }
}

fn push_rect(out: &mut Vec<WheelVertex>, r: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = WheelVertex { pos: [x, y], uv: [0.0, 0.0], color };
    let v1 = WheelVertex { pos: [x, y + h], uv: [0.0, 1.0], color };
    let v2 = WheelVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color };
    let v3 = WheelVertex { pos: [x + w, y], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_grad_rect(out: &mut Vec<WheelVertex>, r: [f32; 4], top: [f32; 4], bot: [f32; 4]) {
    let [x, y, w, h] = r;
    let v0 = WheelVertex { pos: [x, y], uv: [0.0, 0.0], color: top };
    let v1 = WheelVertex { pos: [x, y + h], uv: [0.0, 1.0], color: bot };
    let v2 = WheelVertex { pos: [x + w, y + h], uv: [1.0, 1.0], color: bot };
    let v3 = WheelVertex { pos: [x + w, y], uv: [1.0, 0.0], color: top };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_textured_rect(out: &mut Vec<WheelVertex>, r: [f32; 4], uv: [f32; 4], color: [f32; 4]) {
    let [x, y, w, h] = r;
    let [u0, v0t, u1, v1t] = uv;
    let a = WheelVertex { pos: [x, y], uv: [u0, v0t], color };
    let b = WheelVertex { pos: [x, y + h], uv: [u0, v1t], color };
    let c = WheelVertex { pos: [x + w, y + h], uv: [u1, v1t], color };
    let d = WheelVertex { pos: [x + w, y], uv: [u1, v0t], color };
    out.extend_from_slice(&[a, b, c, a, c, d]);
}

fn push_border(out: &mut Vec<WheelVertex>, r: [f32; 4], t: f32, color: [f32; 4]) {
    let [x, y, w, h] = r;
    push_rect(out, [x, y, w, t], color);
    push_rect(out, [x, y + h - t, w, t], color);
    push_rect(out, [x, y, t, h], color);
    push_rect(out, [x + w - t, y, t, h], color);
}

fn push_line(out: &mut Vec<WheelVertex>, a: (f32, f32), b: (f32, f32), width: f32, color: [f32; 4]) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let nx = -dy / len * (width * 0.5);
    let ny = dx / len * (width * 0.5);
    let v0 = WheelVertex { pos: [a.0 + nx, a.1 + ny], uv: [0.0, 0.0], color };
    let v1 = WheelVertex { pos: [a.0 - nx, a.1 - ny], uv: [0.0, 1.0], color };
    let v2 = WheelVertex { pos: [b.0 - nx, b.1 - ny], uv: [1.0, 1.0], color };
    let v3 = WheelVertex { pos: [b.0 + nx, b.1 + ny], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_tri(out: &mut Vec<WheelVertex>, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: [f32; 4]) {
    let va = WheelVertex { pos: [a.0, a.1], uv: [0.0, 0.0], color };
    let vb = WheelVertex { pos: [b.0, b.1], uv: [0.0, 0.0], color };
    let vc = WheelVertex { pos: [c.0, c.1], uv: [0.0, 0.0], color };
    out.extend_from_slice(&[va, vb, vc]);
}

fn push_quad(
    out: &mut Vec<WheelVertex>,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    color: [f32; 4],
) {
    let v0 = WheelVertex { pos: [p0.0, p0.1], uv: [0.0, 0.0], color };
    let v1 = WheelVertex { pos: [p1.0, p1.1], uv: [0.0, 1.0], color };
    let v2 = WheelVertex { pos: [p2.0, p2.1], uv: [1.0, 1.0], color };
    let v3 = WheelVertex { pos: [p3.0, p3.1], uv: [1.0, 0.0], color };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn push_disc(out: &mut Vec<WheelVertex>, c: (f32, f32), r: f32, color: [f32; 4], segs: usize) {
    let center = WheelVertex { pos: [c.0, c.1], uv: [0.5, 0.5], color };
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * TAU;
        let p0 = WheelVertex { pos: [c.0 + a0.cos() * r, c.1 + a0.sin() * r], uv: [0.0, 0.0], color };
        let p1 = WheelVertex { pos: [c.0 + a1.cos() * r, c.1 + a1.sin() * r], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[center, p0, p1]);
    }
}

fn push_ring(out: &mut Vec<WheelVertex>, c: (f32, f32), r: f32, thick: f32, color: [f32; 4], segs: usize) {
    let r_in = (r - thick * 0.5).max(0.1);
    let r_out = r + thick * 0.5;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * TAU;
        let i0 = WheelVertex { pos: [c.0 + a0.cos() * r_in, c.1 + a0.sin() * r_in], uv: [0.0, 0.0], color };
        let o0 = WheelVertex { pos: [c.0 + a0.cos() * r_out, c.1 + a0.sin() * r_out], uv: [0.0, 0.0], color };
        let o1 = WheelVertex { pos: [c.0 + a1.cos() * r_out, c.1 + a1.sin() * r_out], uv: [0.0, 0.0], color };
        let i1 = WheelVertex { pos: [c.0 + a1.cos() * r_in, c.1 + a1.sin() * r_in], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_arc_sector(
    out: &mut Vec<WheelVertex>,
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
        let i0 = WheelVertex { pos: [c.0 + a0.cos() * r_in, c.1 + a0.sin() * r_in], uv: [0.0, 0.0], color };
        let o0 = WheelVertex { pos: [c.0 + a0.cos() * r_out, c.1 + a0.sin() * r_out], uv: [0.0, 0.0], color };
        let o1 = WheelVertex { pos: [c.0 + a1.cos() * r_out, c.1 + a1.sin() * r_out], uv: [0.0, 0.0], color };
        let i1 = WheelVertex { pos: [c.0 + a1.cos() * r_in, c.1 + a1.sin() * r_in], uv: [0.0, 0.0], color };
        out.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
    }
}

fn push_chamfered_rect(out: &mut Vec<WheelVertex>, r: [f32; 4], chamfer: f32, color: [f32; 4]) {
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
    out: &mut Vec<WheelVertex>,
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

fn truncate_text_to_width(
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

#[allow(clippy::too_many_arguments)]
fn draw_text(
    text_quads: &mut Vec<WheelVertex>,
    fallback_solid: &mut Vec<WheelVertex>,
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
    // 5x7 crisp bitmap fallback (matches redeemed_hud.rs when font atlas is absent in headless tests)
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
        _ => [0; 7],
    }
}

// ============================================================================
// 8. Comprehensive Unit Tests (State Machine, Dedup, Persistence, UI, Retail WAVs)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_exile_powers() -> Vec<u16> {
        vec![
            // Push chain (T1 + T2 + T3 -> dedupes to Force Wave 26!)
            23, 27, 26,
            // Lightning chain (T1 + T2 -> dedupes to Force Lightning 35!)
            43, 35,
            // Wound/Choke (T1 + T2 -> dedupes to Force Choke 9!)
            50, 9,
            // Drain Life (T1 -> 15)
            15,
            // Throw Lightsaber (T1 -> 49)
            49,
            // Destroy Droid (T1 + T2 -> Disable Droid 12)
            47, 12,
            // Speed chain (T1 + T2 + T3 -> Master Speed 37)
            8, 34, 37,
            // Cure + Heal -> Heal 28
            10, 28,
            // Valor -> Knight Valor 33
            22, 33,
            // Force Aura + Shield -> Force Shield 24
            18, 24,
            // Energy Resist -> 42
            42,
            // Stun + Stasis -> Stasis 29
            46, 29,
            // Fear -> 16
            16,
            // Slow + Affliction -> 7
            45, 7,
            // Force Suppression -> 48
            48,
            // Force Sight -> 176
            176,
            // Passives & dialog-only powers that MUST be filtered out!
            6, 14, 156, 162, 163, 178, 179, 270,
        ]
    }

    static LIVE_HOLD_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct LiveHoldRestoreGuard(u32);
    impl Drop for LiveHoldRestoreGuard {
        fn drop(&mut self) {
            set_live_rb_hold_threshold_ms(self.0);
        }
    }

    fn pad_rb() -> PadFrame {
        PadFrame {
            buttons: 1 << pad_btn::RIGHT_SHOULDER,
            ..PadFrame::default()
        }
    }

    fn hold_rb_open(fw: &mut ForceWheelState, ctx: &ForceWheelCastContext) {
        let mut remaining = fw.hold_threshold_secs() + 0.01;
        while remaining > 0.0 {
            let step = remaining.min(0.20);
            let _ = fw.step_pad(&pad_rb(), step, ctx);
            remaining -= step;
        }
        assert!(fw.is_open(), "wheel must arm open after holding >= hold_threshold_secs");
    }

    fn sample_useable_items() -> Vec<UseableItemEntry> {
        vec![
            UseableItemEntry {
                resref: "g_i_medeqpmnt01".to_string(),
                name: "MEDPAC".to_string(),
                short_name: "MEDPAC".to_string(),
                dock_short_name: "MEDPAC".to_string(),
                icon_resref: "ii_medeqpmnt_001".to_string(),
                kind: UseableItemKind::Medpac,
                count: 3,
            },
            UseableItemEntry {
                resref: "g_i_adrnaline01".to_string(),
                name: "ADRENAL ALACRITY".to_string(),
                short_name: "ALACRIT".to_string(),
                dock_short_name: "ALACR".to_string(),
                icon_resref: "ii_adrnaline_001".to_string(),
                kind: UseableItemKind::Stim,
                count: 2,
            },
            UseableItemEntry {
                resref: "a_shield_01".to_string(),
                name: "ENERGY SHIELD".to_string(),
                short_name: "SHIELD".to_string(),
                dock_short_name: "SHIELD".to_string(),
                icon_resref: "ii_frarmbnds_001".to_string(),
                kind: UseableItemKind::EnergyShield,
                count: 4,
            },
            UseableItemEntry {
                resref: "g_w_iongren01".to_string(),
                name: "ION GRENADE".to_string(),
                short_name: "ION GRN".to_string(),
                dock_short_name: "ION".to_string(),
                icon_resref: "iw_iongren_001".to_string(),
                kind: UseableItemKind::Grenade,
                count: 2,
            },
            UseableItemEntry {
                resref: "g_i_trapkit02".to_string(),
                name: "PLASMA MINE".to_string(),
                short_name: "PLASMA".to_string(),
                dock_short_name: "MINE".to_string(),
                icon_resref: "ii_trapkit_003".to_string(),
                kind: UseableItemKind::Mine,
                count: 1,
            },
        ]
    }

    #[test]
    fn rb_hold_blooms_open_requests_slowmo_and_release_restores_time() {
        let _lock = LIVE_HOLD_TEST_LOCK.lock().unwrap();
        let _restore = LiveHoldRestoreGuard(live_rb_hold_threshold_ms());
        set_live_rb_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);

        let mut fw = ForceWheelState::new();
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        assert_eq!(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS, 1000);
        assert_eq!(RB_HOLD_ARM_THRESHOLD_MAX_MS, 2000);
        assert!((RB_HOLD_ARM_THRESHOLD_S - 1.00).abs() < 1e-6);
        assert_eq!(fw.hold_threshold_ms(), 1000);
        assert!((fw.hold_threshold_secs() - 1.00).abs() < 1e-6);
        assert!(!fw.is_open());
        assert!(!fw.is_rb_held());
        assert_eq!(fw.requested_time_scale(), 1.0);

        // Hold for 0.99 s total (< 1.00 s default arm threshold): NO open, NO visible flash, NO slow-mo, NO SFX!
        for step_s in [0.20f32, 0.20, 0.20, 0.20, 0.19] {
            let grace = fw.step_pad(&pad_rb(), step_s, &ctx);
            assert!(fw.is_rb_held());
            assert!(!fw.is_open());
            assert!(!fw.is_visible());
            assert!(grace.consumed_pad);
            assert_eq!(grace.time_scale, 1.0);
            assert!(grace.actions.is_empty());
            assert!(grace.sfx.is_empty());
        }

        // Cross the 1.00 s arm threshold (+0.01 s -> 1.00 s) -> opens wheel, requests 0.20x slow-mo, plays gui_open
        let armed = fw.step_pad(&pad_rb(), 0.01, &ctx);
        assert!(fw.is_open());
        assert!(armed.consumed_pad);
        assert!((armed.time_scale - FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
        assert!(armed.actions.contains(&ForceWheelAction::Opened {
            page: ForceWheelPage::ForceAttack,
        }));
        assert!(armed.sfx.contains(&ForceWheelSfx::Open));
        assert_eq!(fw.highlighted_wedge(), None, "must start neutral for zero-accident quick-cast");

        // Hold long enough to bloom fully
        for _ in 0..4 {
            let step = fw.step_pad(&pad_rb(), 0.05, &ctx);
            assert!((step.time_scale - FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
        }
        assert!((fw.bloom_01() - 1.0).abs() < 1e-5);

        // Release RB -> closes wheel cleanly, restores 1.0x time, plays gui_close
        let rel = fw.step_pad(&PadFrame::default(), 0.05, &ctx);
        assert!(!fw.is_open());
        assert!(!fw.is_rb_held());
        assert_eq!(rel.time_scale, 1.0);
        assert!(rel.actions.contains(&ForceWheelAction::Closed));
        assert!(!rel.actions.contains(&ForceWheelAction::QuickTapNextTarget));
        assert!(rel.sfx.contains(&ForceWheelSfx::Close));
    }

    #[test]
    fn dpad_left_right_cycles_three_menus_and_deduplicates_highest_tier() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        fw.sync_useable_items(&sample_useable_items());
        let ctx = ForceWheelCastContext::default();

        // Verify highest-tier deduplication & passive/dialog exclusion
        let atk = fw.wedges_for_page(ForceWheelPage::ForceAttack);
        assert_eq!(atk, &[26, 35, 9, 15, 49, 12], "ForceAttack page must keep highest tier per chain only");
        let sup = fw.wedges_for_page(ForceWheelPage::ForceSupport);
        assert_eq!(
            sup,
            &[37, 28, 33, 24, 42, 29, 16, 7, 48, 176],
            "ForceSupport page must keep highest tier per chain and exclude passives/dialog powers"
        );
        for &excluded in &[6u16, 14, 156, 162, 163, 178, 179, 270] {
            assert!(!atk.contains(&excluded) && !sup.contains(&excluded));
        }
        assert_eq!(fw.item_wedges().len(), 5);

        // Hold RB past threshold (1.00 s) then cycle D-Pad Right: ForceAttack -> ForceSupport -> UseableItems -> ForceAttack
        hold_rb_open(&mut fw, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::ForceAttack);

        let mut right_frame = pad_rb();
        right_frame.hat = Some(90);
        let swap1 = fw.step_pad(&right_frame, 0.05, &ctx);
        assert!(fw.is_open());
        assert_eq!(fw.active_page(), ForceWheelPage::ForceSupport);
        assert_eq!(fw.highlighted_wedge(), None, "neutral stick must remain None after page swap");
        assert!(swap1.actions.contains(&ForceWheelAction::PageSwapped {
            page: ForceWheelPage::ForceSupport,
        }));
        assert!(swap1.sfx.contains(&ForceWheelSfx::PageSwap));

        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let swap2 = fw.step_pad(&right_frame, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        assert_eq!(fw.highlighted_wedge(), None);
        assert!(swap2.actions.contains(&ForceWheelAction::PageSwapped {
            page: ForceWheelPage::UseableItems,
        }));

        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let swap3 = fw.step_pad(&right_frame, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::ForceAttack);

        // D-Pad Left from ForceAttack jumps straight to UseableItems in 1 tap!
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut left_frame = pad_rb();
        left_frame.hat = Some(270);
        let swap_left = fw.step_pad(&left_frame, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        assert_eq!(fw.highlighted_wedge(), None);
        assert!(swap3.sfx.contains(&ForceWheelSfx::PageSwap));
        assert!(swap_left.sfx.contains(&ForceWheelSfx::PageSwap));
    }

    #[test]
    fn bug_a_dpad_page_swap_preserves_neutral_quick_cast_and_clamps_existing_highlight() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();
        let initial = fw.prepared_bindings().clone();
        assert_eq!(
            initial[PreparedSlot::X.index()],
            Some(WheelSlotBinding::ForcePower(35))
        );

        // 1. Neutral stick: Hold RB open, swap ForceAttack -> ForceSupport with D-Pad Right, then tap X!
        //    MUST instant quick-cast X (Force Lightning 35) and NEVER overwrite X with Master Speed (37)!
        hold_rb_open(&mut fw, &ctx);
        let mut right_frame = pad_rb();
        right_frame.hat = Some(90);
        let _ = fw.step_pad(&right_frame, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::ForceSupport);
        assert_eq!(fw.highlighted_wedge(), None);

        let mut cast_x = pad_rb();
        cast_x.buttons |= 1 << pad_btn::X;
        let cast_out = fw.step_pad(&cast_x, 0.05, &ctx);
        assert_eq!(
            fw.prepared_bindings(),
            &initial,
            "neutral page swap + X must NEVER overwrite binding"
        );
        assert!(cast_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastPrepared {
                slot: PreparedSlot::X,
                spell_id: 35,
                ..
            }
        )));

        // 2. Explicitly highlighted wedge on ForceSupport (10 wedges -> highlight wedge 9 = Force Sight 176),
        //    then swap back to ForceAttack (6 wedges) -> MUST clamp Some(9) -> Some(5) (Disable Droid 12)!
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut up_frame = pad_rb();
        up_frame.hat = Some(0); // D-Pad Up from None selects last wedge (index 9)
        let _ = fw.step_pad(&up_frame, 0.05, &ctx);
        assert_eq!(fw.highlighted_wedge(), Some(9));
        assert_eq!(fw.highlighted_spell(), Some(176));

        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut left_frame = pad_rb();
        left_frame.hat = Some(270);
        let clamped_swap = fw.step_pad(&left_frame, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::ForceAttack);
        assert_eq!(fw.highlighted_wedge(), Some(5), "explicit highlight must clamp to new page len - 1");
        assert_eq!(fw.highlighted_spell(), Some(12));
        assert!(clamped_swap.actions.contains(&ForceWheelAction::HighlightChanged {
            page: ForceWheelPage::ForceAttack,
            wedge_index: Some(5),
            binding: Some(WheelSlotBinding::ForcePower(12)),
        }));
    }

    #[test]
    fn bug_b_early_rb_release_suppresses_held_buttons_and_dpad_until_physically_released() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        // Hold RB open, then press B + LT + RT + D-Pad Right during RB chord
        hold_rb_open(&mut fw, &ctx);
        let mut chord = pad_rb();
        chord.buttons |= 1 << pad_btn::B;
        chord.triggers = (0.85, 0.90);
        chord.hat = Some(90);
        let out_chord = fw.step_pad(&chord, 0.05, &ctx);
        assert!(fw.is_slot_suppressed(PreparedSlot::B));
        assert!(fw.is_slot_suppressed(PreparedSlot::Lt));
        assert!(fw.is_slot_suppressed(PreparedSlot::Rt));
        assert!(fw.is_button_suppressed(suppress_bit::DPAD_RIGHT));
        assert_eq!(out_chord.suppressed_buttons_mask, fw.suppressed_combat_buttons_mask());

        // Release RB EARLY while B, LT, RT, and D-Pad Right are STILL physically held down!
        let mut leaked_frame = PadFrame {
            buttons: 1 << pad_btn::B,
            triggers: (0.85, 0.90),
            hat: Some(90),
            ..PadFrame::default()
        };
        let after_rb_up = fw.step_pad(&leaked_frame, 0.05, &ctx);
        assert!(!fw.is_rb_held());
        assert!(!fw.is_open());
        assert!(fw.is_slot_suppressed(PreparedSlot::B), "B must stay suppressed until physically released");
        assert!(fw.is_slot_suppressed(PreparedSlot::Lt), "LT must stay suppressed until physically released");
        assert!(fw.is_slot_suppressed(PreparedSlot::Rt), "RT must stay suppressed until physically released");
        assert!(fw.is_button_suppressed(suppress_bit::DPAD_RIGHT));
        assert_ne!(after_rb_up.suppressed_buttons_mask, 0);

        // Sanitized PadFrame strips B, LT, RT, and D-Pad Right so play_input.rs / combat cannot dodge/parry/switch!
        let masked = fw.mask_pad_frame(&leaked_frame);
        assert!(!masked.pressed(pad_btn::B));
        assert_eq!(masked.triggers, (0.0, 0.0));
        assert_eq!(masked.hat, None);

        // Release B & D-Pad Right while LT & RT stay held -> B/D-Pad clear immediately, LT/RT remain suppressed!
        leaked_frame.buttons = 0;
        leaked_frame.hat = None;
        let _ = fw.step_pad(&leaked_frame, 0.05, &ctx);
        assert!(!fw.is_slot_suppressed(PreparedSlot::B));
        assert!(!fw.is_button_suppressed(suppress_bit::DPAD_RIGHT));
        assert!(fw.is_slot_suppressed(PreparedSlot::Lt));
        assert!(fw.is_slot_suppressed(PreparedSlot::Rt));

        // Release LT & RT -> suppression mask clears completely to 0!
        let _ = fw.step_pad(&PadFrame::default(), 0.05, &ctx);
        assert_eq!(fw.suppressed_combat_buttons_mask(), 0);
        let fresh_b = PadFrame { buttons: 1 << pad_btn::B, ..PadFrame::default() };
        assert!(fw.mask_pad_frame(&fresh_b).pressed(pad_btn::B), "fresh B press passes cleanly after release");
    }

    #[test]
    fn bug_c_rb_arm_threshold_prevents_flash_slowmo_and_sfx_on_quick_tap_and_fast_quick_cast() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        // 1. Brief RB tap (0.99 s < 1.00 s default, even while panning Right Stick!):
        //    ZERO open, ZERO bloom, ZERO 0.20x slow-mo, ZERO gui_open/gui_close/gui_click SFX!
        let mut rb_pan = pad_rb();
        rb_pan.right = (0.85, 0.10);
        for step_s in [0.20f32, 0.20, 0.20, 0.20, 0.19] {
            let tap = fw.step_pad(&rb_pan, step_s, &ctx);
            assert!(!fw.is_open() && !fw.is_visible());
            assert_eq!(tap.time_scale, 1.0);
            assert!(tap.sfx.is_empty());
        }
        assert_eq!(fw.highlighted_wedge(), None, "camera pan before 1.00 s must not highlight wedges");

        let tap_rel = fw.step_pad(&PadFrame::default(), 0.02, &ctx);
        assert_eq!(tap_rel.actions, vec![ForceWheelAction::QuickTapNextTarget]);
        assert!(tap_rel.sfx.is_empty(), "quick target tap must emit zero gui_open/gui_close SFX");
        assert_eq!(tap_rel.time_scale, 1.0);

        // 2. Fast muscle-memory RB + X quick-cast during < 1.00 s grace window (even while panning camera):
        //    Instantly casts X with ZERO wheel flash, ZERO 0.20x lurch, ZERO gui_open/gui_close SFX,
        //    and releasing RB does NOT fire QuickTapNextTarget!
        let _ = fw.step_pad(&rb_pan, 0.10, &ctx);
        let mut fast_cast = rb_pan;
        fast_cast.buttons |= 1 << pad_btn::X;
        let cast_out = fw.step_pad(&fast_cast, 0.10, &ctx); // 0.20 s < 1.00 s
        assert!(!fw.is_open() && !fw.is_visible());
        assert_eq!(cast_out.time_scale, 1.0);
        assert!(cast_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastPrepared { slot: PreparedSlot::X, spell_id: 35, .. }
        )));
        assert!(!cast_out.sfx.contains(&ForceWheelSfx::Open));
        assert!(cast_out.sfx.contains(&ForceWheelSfx::Cast));

        let fast_rel = fw.step_pad(&PadFrame::default(), 0.03, &ctx);
        assert!(!fast_rel.actions.contains(&ForceWheelAction::QuickTapNextTarget));
        assert!(!fast_rel.actions.contains(&ForceWheelAction::Closed));
        assert!(fast_rel.sfx.is_empty());
        assert_eq!(fast_rel.time_scale, 1.0);
    }

    #[test]
    fn configurable_rb_hold_threshold_drives_live_behavior_and_presets() {
        let _lock = LIVE_HOLD_TEST_LOCK.lock().unwrap();
        let _restore = LiveHoldRestoreGuard(live_rb_hold_threshold_ms());
        set_live_rb_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);

        // Preset stepping forward & backward + normalization + pure-ASCII labels
        assert_eq!(RB_WHEEL_HOLD_PRESETS_MS, [250, 500, 750, 1000, 1250, 1500]);
        assert_eq!(rb_hold_label(1000), "1.00s (Default)");
        assert_eq!(rb_hold_label(250), "0.25s");
        assert_eq!(rb_hold_label(1500), "1.50s");
        for &ms in &RB_WHEEL_HOLD_PRESETS_MS {
            assert!(rb_hold_label(ms).is_ascii());
        }
        assert_eq!(normalize_rb_hold_ms(0), 1000);
        assert_eq!(normalize_rb_hold_ms(-200), 1000);
        assert_eq!(normalize_rb_hold_ms(10), 50);
        assert_eq!(normalize_rb_hold_ms(450), 450);
        assert_eq!(normalize_rb_hold_ms(5000), 2000);

        let mut cur = 1000;
        let mut fwd = Vec::new();
        for _ in 0..6 {
            cur = step_rb_hold_ms(cur, true);
            fwd.push(cur);
        }
        assert_eq!(fwd, vec![1250, 1500, 250, 500, 750, 1000]);
        let mut rev = Vec::new();
        for _ in 0..6 {
            cur = step_rb_hold_ms(cur, false);
            rev.push(cur);
        }
        assert_eq!(rev, vec![750, 500, 250, 1500, 1250, 1000]);

        // Live setting change (without recreating ForceWheelState!): 0.25 s then 1.50 s
        let mut fw = ForceWheelState::new();
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        // 1. Live custom setting = 0.25 s (250 ms): 0.24 s stays closed, 0.25 s opens cleanly!
        set_live_rb_hold_threshold_ms(250);
        assert_eq!(fw.hold_threshold_ms(), 250);
        let pre25 = fw.step_pad(&pad_rb(), 0.24, &ctx);
        assert!(!fw.is_open() && !fw.is_visible());
        assert_eq!(pre25.time_scale, 1.0);
        assert!(pre25.sfx.is_empty());

        let open25 = fw.step_pad(&pad_rb(), 0.01, &ctx);
        assert!(fw.is_open());
        assert!((open25.time_scale - FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
        assert!(open25.sfx.contains(&ForceWheelSfx::Open));
        let _ = fw.step_pad(&PadFrame::default(), 0.05, &ctx);
        assert!(!fw.is_open());

        // 2. Live custom setting = 1.50 s (1500 ms) on SAME instance: 1.49 s stays closed, 1.50 s opens cleanly!
        set_live_rb_hold_threshold_ms(1500);
        assert_eq!(fw.hold_threshold_ms(), 1500);
        for step_s in [0.20f32, 0.20, 0.20, 0.20, 0.20, 0.20, 0.20, 0.09] {
            let pre = fw.step_pad(&pad_rb(), step_s, &ctx);
            assert!(!fw.is_open() && !fw.is_visible());
            assert_eq!(pre.time_scale, 1.0);
            assert!(pre.sfx.is_empty());
        }
        let open150 = fw.step_pad(&pad_rb(), 0.01, &ctx); // 1.50 s >= 1.50 s
        assert!(fw.is_open());
        assert!((open150.time_scale - FORCE_WHEEL_TIME_SCALE).abs() < 1e-5);
        assert!(open150.sfx.contains(&ForceWheelSfx::Open));

        // 3. Releasing at 1.20 s under 1.50 s setting emits silent QuickTapNextTarget with zero SFX
        let _ = fw.step_pad(&PadFrame::default(), 0.15, &ctx);
        for _ in 0..6 {
            let _ = fw.step_pad(&pad_rb(), 0.20, &ctx); // 1.20 s < 1.50 s
        }
        assert!(!fw.is_open());
        let tap150 = fw.step_pad(&PadFrame::default(), 0.02, &ctx);
        assert_eq!(tap150.actions, vec![ForceWheelAction::QuickTapNextTarget]);
        assert!(tap150.sfx.is_empty());
        assert_eq!(tap150.time_scale, 1.0);

        // 4. Per-instance override takes precedence over live global setting and clears cleanly (up to 2.00 s)
        fw.set_hold_threshold_secs(2.00);
        assert_eq!(fw.hold_threshold_ms(), 2000);
        fw.clear_hold_threshold_override();
        assert_eq!(fw.hold_threshold_ms(), 1500);
    }

    #[test]
    fn right_stick_deadzone_and_left_stick_running_never_overwrite_quick_cast() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        // Smart auto-fill populated all 6 slots (X, A, B, LT, RT, Y)
        let before = fw.prepared_bindings().clone();
        assert!(before.iter().all(Option::is_some), "auto-fill should populate all 6 buttons");
        assert_eq!(before[PreparedSlot::X.index()], Some(WheelSlotBinding::ForcePower(35)));
        assert_eq!(before[PreparedSlot::Y.index()], Some(WheelSlotBinding::ForcePower(26)));

        // Hold RB open while sprinting with Left Stick AND slight Right Stick drift (< 0.38 deadzone)
        let mut run_and_cast = pad_rb();
        run_and_cast.left = (0.95, 0.90);
        run_and_cast.right = (0.20, 0.20); // mag ~0.283 < 0.38 deadzone!
        for _ in 0..6 {
            let _ = fw.step_pad(&run_and_cast, 0.20, &ctx);
        }
        assert!(fw.is_open());
        assert_eq!(fw.highlighted_wedge(), None, "Left stick & sub-deadzone right stick must stay neutral");

        // Tap X while running -> MUST INSTANT QUICK-CAST, NEVER overwrite binding!
        run_and_cast.buttons |= 1 << pad_btn::X;
        let cast_out = fw.step_pad(&run_and_cast, 0.05, &ctx);
        assert_eq!(fw.prepared_bindings(), &before);
        assert!(cast_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastPrepared {
                slot: PreparedSlot::X,
                spell_id: 35,
                from_speeder: false,
                ..
            }
        )));
        assert!(cast_out.sfx.contains(&ForceWheelSfx::Cast));
        assert!(cast_out.sfx.contains(&ForceWheelSfx::ForceChannel));

        // Mounted on @party-speeder utility speeder: RB + RT casts directly from saddle!
        let mut speeder_ctx = ctx.clone();
        speeder_ctx.mounted_on_speeder = true;
        let mut saddle_cast = pad_rb();
        saddle_cast.triggers.1 = 0.85; // RT pressed
        let s_out = fw.step_pad(&saddle_cast, 0.05, &speeder_ctx);
        assert!(s_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastPrepared {
                slot: PreparedSlot::Rt,
                from_speeder: true,
                ..
            }
        )));
        assert_eq!(PreparedSlot::Rt.to_speeder_power_slot(), 4);
    }

    #[test]
    fn highlighted_wedge_assigns_live_with_swap_deduplication_and_right_thumb_ergonomics() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        let ctx = ForceWheelCastContext::default();

        // Initial auto-fill: X = 35 (Lightning), Y = 26 (Force Wave)
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::X.index()],
            Some(WheelSlotBinding::ForcePower(35))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Y.index()],
            Some(WheelSlotBinding::ForcePower(26))
        );

        // Open wheel on ForceAttack (6 wedges: [26, 35, 9, 15, 49, 12], wedge 0 = 26 at 12 o'clock)
        hold_rb_open(&mut fw, &ctx);

        // Tilt Right Stick straight UP (right.1 = +0.90 -> screen dy = -0.90 -> wedge 0 = Force Wave 26!)
        let mut aim_top = pad_rb();
        aim_top.right = (0.0, 0.90);
        let hl_out = fw.step_pad(&aim_top, 0.05, &ctx);
        assert_eq!(fw.highlighted_wedge(), Some(0));
        assert_eq!(fw.highlighted_spell(), Some(26));
        assert!(hl_out.sfx.contains(&ForceWheelSfx::HoverTick));

        // Right-thumb ergonomics: thumb lifts off Right Stick (returns to 0,0) to press X while RB stays held!
        let mut press_x = pad_rb();
        press_x.right = (0.0, 0.0);
        press_x.buttons |= 1 << pad_btn::X;
        let assign_out = fw.step_pad(&press_x, 0.05, &ctx);

        // Force Wave (26) moved onto X, and Lightning (35) swapped cleanly onto Y (zero duplicates!)
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::X.index()],
            Some(WheelSlotBinding::ForcePower(26))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Y.index()],
            Some(WheelSlotBinding::ForcePower(35))
        );
        assert!(assign_out.actions.contains(&ForceWheelAction::Assigned {
            slot: PreparedSlot::X,
            binding: WheelSlotBinding::ForcePower(26),
            swapped_from: Some(PreparedSlot::Y),
        }));
        assert!(assign_out.sfx.contains(&ForceWheelSfx::Assign));

        // Also test LT & RT live assignment: D-Pad Down steps from wedge 0 -> wedge 4 (Throw Saber 49)
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        for _ in 0..4 {
            let mut down = pad_rb();
            down.hat = Some(180);
            let _ = fw.step_pad(&down, 0.03, &ctx);
            let _ = fw.step_pad(&pad_rb(), 0.03, &ctx);
        }
        assert_eq!(fw.highlighted_spell(), Some(49)); // Throw Lightsaber
        let mut press_lt = pad_rb();
        press_lt.triggers.0 = 0.90;
        let lt_out = fw.step_pad(&press_lt, 0.05, &ctx);
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::ForcePower(49))
        );
        assert!(lt_out.actions.contains(&ForceWheelAction::Assigned {
            slot: PreparedSlot::Lt,
            binding: WheelSlotBinding::ForcePower(49),
            swapped_from: None,
        }));
    }

    #[test]
    fn useable_items_mixed_binding_consumption_out_of_stock_and_reloot_restore() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        fw.sync_known_powers(&sample_exile_powers());
        fw.sync_useable_items(&sample_useable_items());
        let ctx = ForceWheelCastContext::default();

        // Hold RB open -> D-Pad Left straight to UseableItems page!
        hold_rb_open(&mut fw, &ctx);
        let mut left = pad_rb();
        left.hat = Some(270);
        let _ = fw.step_pad(&left, 0.05, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);

        // Aim straight UP -> wedge 0 = Medpac (`g_i_medeqpmnt01`, x3) and bind to LT!
        let mut aim_top = pad_rb();
        aim_top.right = (0.0, 0.92);
        let _ = fw.step_pad(&aim_top, 0.05, &ctx);
        assert_eq!(
            fw.highlighted_binding(),
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string()))
        );
        let mut bind_lt = pad_rb();
        bind_lt.triggers.0 = 0.90;
        let b_out = fw.step_pad(&bind_lt, 0.05, &ctx);
        assert!(b_out.actions.contains(&ForceWheelAction::Assigned {
            slot: PreparedSlot::Lt,
            binding: WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string()),
            swapped_from: None,
        }));
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string()))
        );
        // X still holds Force Lightning (35) -> true mixed Force + Item loadout!
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::X.index()],
            Some(WheelSlotBinding::ForcePower(35))
        );

        // Release RB, then fast-tap RB + LT 3 times to consume all 3 Medpacs (x3 -> x2 -> x1 -> x0)!
        let _ = fw.step_pad(&PadFrame::default(), 0.05, &ctx);
        for expect_rem in [2u32, 1, 0] {
            let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
            let mut use_lt = pad_rb();
            use_lt.triggers.0 = 0.90;
            let use_out = fw.step_pad(&use_lt, 0.05, &ctx);
            assert!(
                use_out.actions.contains(&ForceWheelAction::UsePreparedItem {
                    slot: PreparedSlot::Lt,
                    resref: "g_i_medeqpmnt01".to_string(),
                    kind: UseableItemKind::Medpac,
                    remaining_after: expect_rem,
                }),
                "expected UsePreparedItem with remaining_after={expect_rem}, got {:?}",
                use_out.actions
            );
            assert!(use_out.sfx.contains(&ForceWheelSfx::Cast));
            assert!(!use_out.sfx.contains(&ForceWheelSfx::ForceChannel));
            assert_eq!(fw.resolve_item_count("g_i_medeqpmnt01"), expect_rem);
            let _ = fw.step_pad(&PadFrame::default(), 0.05, &ctx);
        }

        // Sync empty Medpac inventory -> binding MUST remain intact on LT at x0!
        let remaining_items: Vec<UseableItemEntry> = sample_useable_items()
            .into_iter()
            .filter(|i| i.resref != "g_i_medeqpmnt01")
            .collect();
        fw.sync_useable_items(&remaining_items);
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
            "out-of-stock item must NOT lose its hotkey binding"
        );
        assert_eq!(fw.resolve_item_count("g_i_medeqpmnt01"), 0);

        // Trying RB + LT at x0 gracefully denies with ItemOutOfStock + gui_error without unbinding!
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut use_lt = pad_rb();
        use_lt.triggers.0 = 0.90;
        let denied = fw.step_pad(&use_lt, 0.05, &ctx);
        assert!(denied.actions.contains(&ForceWheelAction::CastDenied {
            slot: PreparedSlot::Lt,
            binding: Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
            reason: CastDenyReason::ItemOutOfStock,
        }));
        assert!(denied.sfx.contains(&ForceWheelSfx::Error));
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string()))
        );
        let _ = fw.step_pad(&PadFrame::default(), 0.05, &ctx);

        // Loot 2 more Medpacs later -> LT immediately wakes back up at x2 and fires cleanly!
        fw.sync_useable_items(&sample_useable_items());
        assert_eq!(fw.resolve_item_count("g_i_medeqpmnt01"), 3);
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let reloot_use = fw.step_pad(&use_lt, 0.05, &ctx);
        assert!(reloot_use.actions.contains(&ForceWheelAction::UsePreparedItem {
            slot: PreparedSlot::Lt,
            resref: "g_i_medeqpmnt01".to_string(),
            kind: UseableItemKind::Medpac,
            remaining_after: 2,
        }));
    }

    #[test]
    fn non_jedi_companion_defaults_to_useable_items_and_activates_with_force_blocked() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        // Non-Force companion (e.g. Atton / Bao-Dur / Mira / HK-47 / T3-M4 / Mandalore / G0-T0): 0 Force powers!
        fw.sync_known_powers(&[]);
        fw.sync_useable_items(&sample_useable_items());

        assert!(!fw.has_force_powers());
        assert!(fw.has_any_wedges());
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        // Auto-fill populated ergonomic item slots (LT=Medpac, B=Shield, A=Stim, X=Grenade, RT=Mine)
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::B.index()],
            Some(WheelSlotBinding::UseableItem("a_shield_01".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::X.index()],
            Some(WheelSlotBinding::UseableItem("g_w_iongren01".to_string()))
        );

        let ctx = ForceWheelCastContext {
            current_fp: 0.0,
            max_fp: 0.0,
            force_blocked: true, // Non-Jedi cannot cast Force powers, but CAN use items!
            items_blocked: false,
            ..ForceWheelCastContext::default()
        };

        // Hold RB open -> opens straight onto UseableItems, and D-Pad Left/Right stays on UseableItems!
        hold_rb_open(&mut fw, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        let mut right = pad_rb();
        right.hat = Some(90);
        let _ = fw.step_pad(&right, 0.05, &ctx);
        assert_eq!(
            fw.active_page(),
            ForceWheelPage::UseableItems,
            "non-Jedi companion must not flip onto empty Force pages"
        );

        // Press B -> activates Energy Shield even though force_blocked == true!
        let mut use_b = pad_rb();
        use_b.buttons |= 1 << pad_btn::B;
        let shield_out = fw.step_pad(&use_b, 0.05, &ctx);
        assert!(shield_out.actions.contains(&ForceWheelAction::UsePreparedItem {
            slot: PreparedSlot::B,
            resref: "a_shield_01".to_string(),
            kind: UseableItemKind::EnergyShield,
            remaining_after: 3,
        }));

        // Compact dock & wheel overlay render cleanly with finite vertices for non-Jedi companions!
        let mut bufs = WheelDrawBuffers::default();
        draw_compact_prepared_dock(&fw, &ctx, COMPACT_DOCK_DEFAULT_ORIGIN, None, None, &mut bufs);
        draw_force_wheel_overlay(&fw, &ctx, None, None, &mut bufs);
        assert!(bufs.total_vertices() > 1000);
        for v in bufs.under.iter().chain(&bufs.icons).chain(&bufs.over).chain(&bufs.text) {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
        }
    }

    #[test]
    fn droid_tech_unlimited_per_resref_cooldown_and_canonical_autofill() {
        let mut fw = ForceWheelState::new();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        let droid_items = vec![
            UseableItemEntry {
                resref: "pr_droid_tech_0".to_string(),
                name: "SHOCK ARM (ION STUN)".to_string(),
                short_name: "SHOCK ARM".to_string(),
                dock_short_name: "SHOCK".to_string(),
                icon_resref: "ii_drdutldev_002".to_string(),
                kind: UseableItemKind::DroidTech,
                count: UNLIMITED_ITEM_COUNT,
            },
            UseableItemEntry {
                resref: "pr_droid_tech_1".to_string(),
                name: "FLAMETHROWER (BURN)".to_string(),
                short_name: "FLAME".to_string(),
                dock_short_name: "FLAME".to_string(),
                icon_resref: "ii_drdutldev_003".to_string(),
                kind: UseableItemKind::DroidTech,
                count: UNLIMITED_ITEM_COUNT,
            },
            UseableItemEntry {
                resref: "pr_droid_tech_2".to_string(),
                name: "SHIELD OVERDRIVE".to_string(),
                short_name: "OVERDRV".to_string(),
                dock_short_name: "SHLD".to_string(),
                icon_resref: "ii_drdshld_001".to_string(),
                kind: UseableItemKind::DroidTech,
                count: UNLIMITED_ITEM_COUNT,
            },
            UseableItemEntry {
                resref: "pr_droid_tech_3".to_string(),
                name: "SELF-REPAIR PROTOCOL".to_string(),
                short_name: "SELF RPR".to_string(),
                dock_short_name: "REPR".to_string(),
                icon_resref: "ii_drdrepeqp_001".to_string(),
                kind: UseableItemKind::DroidTech,
                count: UNLIMITED_ITEM_COUNT,
            },
            UseableItemEntry {
                resref: "g_i_drdrepeqp001".to_string(),
                name: "REPAIR KIT".to_string(),
                short_name: "REPAIR".to_string(),
                dock_short_name: "REPAIR".to_string(),
                icon_resref: "ii_drdrepeqp_001".to_string(),
                kind: UseableItemKind::RepairKit,
                count: 3,
            },
        ];
        fw.sync_known_powers_and_items(&[], &droid_items);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        // Canonical droid chord mapping: X=Shock, Y=Flame, A=Overdrive, B=Self-Repair, LT=Repair Kit!
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::X.index()],
            Some(WheelSlotBinding::UseableItem("pr_droid_tech_0".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Y.index()],
            Some(WheelSlotBinding::UseableItem("pr_droid_tech_1".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::A.index()],
            Some(WheelSlotBinding::UseableItem("pr_droid_tech_2".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::B.index()],
            Some(WheelSlotBinding::UseableItem("pr_droid_tech_3".to_string()))
        );
        assert_eq!(
            fw.prepared_bindings()[PreparedSlot::Lt.index()],
            Some(WheelSlotBinding::UseableItem("g_i_drdrepeqp001".to_string()))
        );
        assert_eq!(fw.resolve_item_entry("pr_droid_tech_0").qty_badge(), "TECH");

        // Trigger Shock Arm -> emits UsePreparedItem WITHOUT decrementing UNLIMITED_ITEM_COUNT!
        let mut ctx = ForceWheelCastContext {
            force_blocked: true,
            items_blocked: false,
            ..ForceWheelCastContext::default()
        };
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut use_x = pad_rb();
        use_x.buttons |= 1 << pad_btn::X;
        let out_x = fw.step_pad(&use_x, 0.05, &ctx);
        assert!(out_x.actions.contains(&ForceWheelAction::UsePreparedItem {
            slot: PreparedSlot::X,
            resref: "pr_droid_tech_0".to_string(),
            kind: UseableItemKind::DroidTech,
            remaining_after: UNLIMITED_ITEM_COUNT,
        }));
        assert_eq!(fw.resolve_item_count("pr_droid_tech_0"), UNLIMITED_ITEM_COUNT);

        // Per-resref CD on Shock Arm blocks ONLY Shock Arm while Flamethrower (Y) still fires!
        ctx.item_resref_cooldowns
            .insert("pr_droid_tech_0".to_string(), 5.5);
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let deny_x = fw.step_pad(&use_x, 0.05, &ctx);
        assert!(deny_x.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastDenied {
                slot: PreparedSlot::X,
                reason: CastDenyReason::OnCooldown { .. },
                ..
            }
        )));
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        let mut use_y = pad_rb();
        use_y.buttons |= 1 << pad_btn::Y;
        let out_y = fw.step_pad(&use_y, 0.05, &ctx);
        assert!(out_y.actions.contains(&ForceWheelAction::UsePreparedItem {
            slot: PreparedSlot::Y,
            resref: "pr_droid_tech_1".to_string(),
            kind: UseableItemKind::DroidTech,
            remaining_after: UNLIMITED_ITEM_COUNT,
        }));

        // Neutral hub stock summary MUST exclude UNLIMITED_ITEM_COUNT (u32::MAX) and never panic/wrap!
        assert_eq!(format_item_wheel_stock_summary(fw.item_wedges()), "4 TECH | 3 CHARGES");
        assert_eq!(format_item_wheel_stock_summary(&droid_items[..4]), "4 TECH READY");
        let arena_shield_only = [UseableItemEntry {
            resref: "arena_energy_shield".to_string(),
            name: "ENERGY SHIELD".to_string(),
            short_name: "SHIELD".to_string(),
            dock_short_name: "SHLD".to_string(),
            icon_resref: "ii_frarmbnds_001".to_string(),
            kind: UseableItemKind::EnergyShield,
            count: UNLIMITED_ITEM_COUNT,
        }];
        assert_eq!(format_item_wheel_stock_summary(&arena_shield_only), "1 RECHARGEABLE");
        let arena_mixed = [arena_shield_only[0].clone(), droid_items[4].clone()];
        assert_eq!(format_item_wheel_stock_summary(&arena_mixed), "1 READY | 3 CHARGES");
        assert_eq!(format_item_wheel_stock_summary(&droid_items[4..]), "1 ITEMS | 3 CHARGES");

        // Compact dock AND open Radial Wheel overlay (neutral + highlighted) render cleanly without overflow!
        let mut bufs = WheelDrawBuffers::default();
        draw_compact_prepared_dock(&fw, &ctx, COMPACT_DOCK_DEFAULT_ORIGIN, None, None, &mut bufs);
        hold_rb_open(&mut fw, &ctx);
        assert!(fw.is_open());
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        draw_force_wheel_overlay(&fw, &ctx, None, None, &mut bufs);
        let mut aim = pad_rb();
        aim.right = (0.0, 0.9);
        let _ = fw.step_pad(&aim, 0.05, &ctx);
        assert!(fw.highlighted_item().is_some());
        draw_force_wheel_overlay(&fw, &ctx, None, None, &mut bufs);
        assert!(bufs.total_vertices() > 1500);
        for v in bufs.under.iter().chain(&bufs.icons).chain(&bufs.over).chain(&bufs.text) {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
        }
    }

    #[test]
    fn fp_cost_cooldown_and_blocked_validation() {
        let mut fw = ForceWheelState::new();
        fw.sync_known_powers(&sample_exile_powers());

        let mut ctx = ForceWheelCastContext {
            current_fp: 10.0, // Less than 20 FP required for Force Lightning (35)
            max_fp: 180.0,
            ..ForceWheelCastContext::default()
        };
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);

        // Insufficient FP -> CastDenied + gui_error
        let mut px = pad_rb();
        px.buttons |= 1 << pad_btn::X;
        let low_fp = fw.step_pad(&px, 0.05, &ctx);
        assert!(low_fp.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastDenied {
                slot: PreparedSlot::X,
                binding: Some(WheelSlotBinding::ForcePower(35)),
                reason: CastDenyReason::InsufficientFp { required: 20.0, available: 10.0 }
            }
        )));
        assert!(low_fp.sfx.contains(&ForceWheelSfx::Error));

        // Cooldown check
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        ctx.current_fp = 100.0;
        ctx.spell_cooldowns.insert(35, 2.4);
        let cd_out = fw.step_pad(&px, 0.05, &ctx);
        assert!(cd_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastDenied {
                slot: PreparedSlot::X,
                binding: Some(WheelSlotBinding::ForcePower(35)),
                reason: CastDenyReason::OnCooldown { .. }
            }
        )));

        // Blocked check (e.g. unarmed cage match)
        let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        ctx.spell_cooldowns.clear();
        ctx.force_blocked = true;
        let blk_out = fw.step_pad(&px, 0.05, &ctx);
        assert!(blk_out.actions.iter().any(|a| matches!(
            a,
            ForceWheelAction::CastDenied {
                slot: PreparedSlot::X,
                binding: Some(WheelSlotBinding::ForcePower(35)),
                reason: CastDenyReason::Blocked
            }
        )));
    }

    #[test]
    fn persistence_globalvars_res_string_legacy_compat_mixed_items_and_toml_roundtrip() {
        let custom_spells = [Some(23), Some(35), Some(8), Some(10), Some(15), Some(46)];
        let (pa, pb) = encode_prepared_slots(custom_spells, ForceWheelPage::ForceSupport);
        let (decoded, page) = decode_prepared_slots(pa, pb).expect("must decode valid packed pair");
        assert_eq!(decoded, custom_spells);
        assert_eq!(page, ForceWheelPage::ForceSupport);
        assert_eq!(decode_prepared_slots(0, 0), None, "fresh 0/0 pair must trigger auto-fill");

        // 1. Legacy PR_FW_LOADOUT string backwards compatibility ("A:26,29,37,28,9,35" & "B:269,0,...")
        let (leg_a, leg_a_page) = decode_prepared_slots_global_string("A:26,29,37,28,9,35")
            .expect("legacy A: Force-only string must decode cleanly");
        assert_eq!(leg_a_page, ForceWheelPage::ForceAttack);
        assert_eq!(
            leg_a,
            [
                Some(WheelSlotBinding::ForcePower(26)),
                Some(WheelSlotBinding::ForcePower(29)),
                Some(WheelSlotBinding::ForcePower(37)),
                Some(WheelSlotBinding::ForcePower(28)),
                Some(WheelSlotBinding::ForcePower(9)),
                Some(WheelSlotBinding::ForcePower(35)),
            ]
        );
        let (leg_b, leg_b_page) = decode_prepared_slots_global_string("B:269,0,35,28,9,26")
            .expect("legacy B: Force-only string with >255 spell ID must decode cleanly");
        assert_eq!(leg_b_page, ForceWheelPage::ForceSupport);
        assert_eq!(leg_b[0], Some(WheelSlotBinding::ForcePower(269)));
        assert_eq!(leg_b[1], None);

        // 2. Mixed Force + Useable Item TOML round-trip + legacy TOML compatibility!
        let mixed: [Option<WheelSlotBinding>; 6] = [
            Some(WheelSlotBinding::ForcePower(269)),
            Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
            Some(WheelSlotBinding::ForcePower(35)),
            Some(WheelSlotBinding::UseableItem("g_w_iongren01".to_string())),
            None,
            Some(WheelSlotBinding::ForcePower(26)),
        ];
        let toml = encode_prepared_slots_toml(&mixed, ForceWheelPage::UseableItems);
        assert!(toml.is_ascii());
        let (t_slots, t_page) = decode_prepared_slots_toml(&toml).expect("must decode mixed TOML");
        assert_eq!(t_slots, mixed);
        assert_eq!(t_page, ForceWheelPage::UseableItems);

        let legacy_toml = "[force_wheel]\npage = \"buff_debuff\"\nslot_x = 26\nslot_a = 29\nslot_b = 37\nslot_lt = 28\nslot_rt = 9\nslot_y = 35\n";
        let (lt_slots, lt_page) = decode_prepared_slots_toml(legacy_toml).expect("legacy TOML must decode");
        assert_eq!(lt_page, ForceWheelPage::ForceSupport);
        assert_eq!(lt_slots[0], Some(WheelSlotBinding::ForcePower(26)));

        // Loading packed pair into state automatically upgrades saved lower tiers (23 -> 26, 8 -> 37, 10 -> 28, 46 -> 29)
        let mut fw = ForceWheelState::new();
        assert!(fw.load_from_packed_pair(pa, pb, &sample_exile_powers()));
        assert_eq!(fw.active_page(), ForceWheelPage::ForceSupport);
        assert_eq!(
            fw.prepared_bindings(),
            &[
                Some(WheelSlotBinding::ForcePower(26)),
                Some(WheelSlotBinding::ForcePower(35)),
                Some(WheelSlotBinding::ForcePower(37)),
                Some(WheelSlotBinding::ForcePower(28)),
                Some(WheelSlotBinding::ForcePower(15)),
                Some(WheelSlotBinding::ForcePower(29)),
            ]
        );

        // 3. Real GLOBALVARS.res KIND_STRING round-trip with mixed Force (incl. 269 > 255) + Useable Items!
        let mut gtable = tsl_world::save::globals::new_table();
        assert!(nw_globals::add(&mut gtable, b"K_STUNT_MODULE", nw_globals::KIND_STRING).is_some());
        assert!(nw_globals::add(&mut gtable, b"K_LAST_MODULE", nw_globals::KIND_STRING).is_some());
        nw_globals::set_value_string(&mut gtable, b"K_LAST_MODULE", b"231tel");

        // Fresh table without PR_FW_LOADOUT returns false and runs smart auto-fill cleanly
        let all_ids: Vec<u16> = FORCE_SPELLS.iter().map(|m| m.spell_id).collect();
        let mut fw_fresh = ForceWheelState::new();
        assert!(!fw_fresh.load_from_globals_image(&gtable, &all_ids));

        assert!(save_prepared_slots_to_globals(
            &mut gtable,
            &mixed,
            ForceWheelPage::UseableItems,
        ));
        let gff_bytes = tsl_world::save::globals::write_table(&gtable);
        let mut restored = tsl_world::save::globals::new_table();
        let report = tsl_world::save::globals::load(&mut restored, &gff_bytes)
            .expect("GLOBALVARS.res GFF must parse cleanly");
        assert!(report.clean(), "GLOBALVARS.res load report must be clean: {report:?}");
        assert_eq!(restored.outside, 0);
        assert_eq!(
            load_prepared_slots_from_globals(&restored),
            Some((mixed.clone(), ForceWheelPage::UseableItems)),
        );

        // Loading into ForceWheelState preserves UseableItem bindings untouched AND upgrades Force Lightning (35) -> Storm (25)!
        let mut fw_loaded = ForceWheelState::new();
        assert!(fw_loaded.load_from_globals_image(&restored, &all_ids));
        assert_eq!(fw_loaded.active_page(), ForceWheelPage::UseableItems);
        assert_eq!(
            fw_loaded.prepared_bindings(),
            &[
                Some(WheelSlotBinding::ForcePower(269)),
                Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
                Some(WheelSlotBinding::ForcePower(25)),
                Some(WheelSlotBinding::UseableItem("g_w_iongren01".to_string())),
                None,
                Some(WheelSlotBinding::ForcePower(26)),
            ],
        );
        assert!(fw_loaded.save_to_globals_image(&mut restored));
        assert_eq!(
            load_prepared_slots_from_globals(&restored),
            Some((fw_loaded.prepared_bindings().clone(), ForceWheelPage::UseableItems)),
        );

        // 4. Multi-member sticky `PR_FW_LOADOUT` codec (`Exile + Kreia + Atton + T3-M4`)
        //    with full GFF round-trip, legacy single-Exile compat, AND Peragus Prologue `"-;t3m4=..."`!
        let mut comp_map = BTreeMap::new();
        let kreia_entry: WheelLoadoutEntry = (
            [
                Some(WheelSlotBinding::ForcePower(269)),
                Some(WheelSlotBinding::ForcePower(35)),
                Some(WheelSlotBinding::ForcePower(9)),
                Some(WheelSlotBinding::ForcePower(28)),
                Some(WheelSlotBinding::ForcePower(37)),
                Some(WheelSlotBinding::ForcePower(26)),
            ],
            ForceWheelPage::ForceSupport,
        );
        let atton_entry: WheelLoadoutEntry = (
            [
                Some(WheelSlotBinding::UseableItem("g_w_iongren01".to_string())),
                Some(WheelSlotBinding::UseableItem("g_i_adrnaline01".to_string())),
                Some(WheelSlotBinding::UseableItem("a_shield_01".to_string())),
                Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
                Some(WheelSlotBinding::UseableItem("g_i_trapkit02".to_string())),
                None,
            ],
            ForceWheelPage::UseableItems,
        );
        comp_map.insert("kreia".to_string(), kreia_entry.clone());
        comp_map.insert("atton".to_string(), atton_entry.clone());

        let exile_entry: WheelLoadoutEntry = (
            fw_loaded.prepared_bindings().clone(),
            ForceWheelPage::ForceAttack,
        );
        assert!(save_party_loadouts_to_globals(
            &mut restored,
            Some(&exile_entry),
            &comp_map,
        ));
        let multi_gff = tsl_world::save::globals::write_table(&restored);
        let mut multi_rt = tsl_world::save::globals::new_table();
        assert!(tsl_world::save::globals::load(&mut multi_rt, &multi_gff).expect("GFF parse").clean());
        let (rt_exile, rt_comps) = load_party_loadouts_from_globals(&multi_rt);
        assert_eq!(rt_exile, Some(exile_entry.clone()));
        assert_eq!(rt_comps.get("kreia"), Some(&kreia_entry));
        assert_eq!(rt_comps.get("atton"), Some(&atton_entry));
        assert_eq!(load_prepared_slots_from_globals(&multi_rt), Some(exile_entry));

        let mut prologue_comps = BTreeMap::new();
        prologue_comps.insert("t3m4".to_string(), atton_entry.clone());
        let prologue_str = encode_party_loadouts_global_string(None, &prologue_comps);
        assert!(prologue_str.starts_with("-;t3m4=") && prologue_str.is_ascii());
        let (pro_exile, pro_comps) = decode_party_loadouts_global_string(&prologue_str);
        assert!(pro_exile.is_none());
        assert_eq!(pro_comps.get("t3m4"), Some(&atton_entry));
    }

    #[test]
    fn draw_overlay_and_compact_dock_emit_valid_non_overlapping_geometry() {
        let mut fw = ForceWheelState::new();
        fw.sync_known_powers(&sample_exile_powers());
        fw.sync_useable_items(&sample_useable_items());
        let ctx = ForceWheelCastContext::default();

        // Compact dock sits cleanly between non-Force slots (x<=261.5) and bottom-center posture bar (x>=519)
        let dock_r = compact_dock_rect(COMPACT_DOCK_DEFAULT_ORIGIN);
        assert!(dock_r[0] > 261.5, "compact dock must clear preserved utility slots");
        assert!(dock_r[0] + dock_r[2] < 519.0, "compact dock must clear bottom-center posture bar");
        assert!(dock_r[1] + dock_r[3] <= UI_H);

        let mut dock_buf = WheelDrawBuffers::default();
        draw_compact_prepared_dock(&fw, &ctx, COMPACT_DOCK_DEFAULT_ORIGIN, None, None, &mut dock_buf);
        assert!(dock_buf.total_vertices() > 200, "compact dock must emit rich geometry");

        // Open wheel & bloom past 1.00 s threshold
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        hold_rb_open(&mut fw, &ctx);
        for _ in 0..4 {
            let _ = fw.step_pad(&pad_rb(), 0.05, &ctx);
        }
        let mut wheel_buf = WheelDrawBuffers::default();
        draw_force_wheel_overlay(&fw, &ctx, None, None, &mut wheel_buf);
        assert!(wheel_buf.total_vertices() > 1000, "wheel overlay must emit full radial geometry");

        // All emitted vertices stay finite
        for v in wheel_buf
            .under
            .iter()
            .chain(&wheel_buf.icons)
            .chain(&wheel_buf.over)
            .chain(&wheel_buf.text)
        {
            assert!(v.pos[0].is_finite() && v.pos[1].is_finite());
        }

        // Mouse hit-test checks across all 3 category tabs + mouse hover & tab click workflow
        assert_eq!(hit_test_page_tabs(440.0, 92.0), Some(ForceWheelPage::ForceAttack));
        assert_eq!(hit_test_page_tabs(640.0, 92.0), Some(ForceWheelPage::ForceSupport));
        assert_eq!(hit_test_page_tabs(820.0, 92.0), Some(ForceWheelPage::UseableItems));
        assert_eq!(hit_test_wheel_wedge(WHEEL_CX, WHEEL_CY - 160.0, 6), Some(0));

        assert_eq!(fw.update_mouse_hover(WHEEL_CX, WHEEL_CY - 160.0), Some(ForceWheelSfx::HoverTick));
        assert_eq!(fw.highlighted_wedge(), Some(0));
        // Hovering center hub returns cleanly to neutral
        assert_eq!(fw.update_mouse_hover(WHEEL_CX, WHEEL_CY), Some(ForceWheelSfx::HoverTick));
        assert_eq!(fw.highlighted_wedge(), None);
        // Clicking Useable Items tab swaps page cleanly and renders Useable Items wedges!
        let click_tab = fw.click_mouse(820.0, 92.0, &ctx);
        assert_eq!(fw.active_page(), ForceWheelPage::UseableItems);
        assert!(click_tab.sfx.contains(&ForceWheelSfx::PageSwap));
        let mut items_buf = WheelDrawBuffers::default();
        draw_force_wheel_overlay(&fw, &ctx, None, None, &mut items_buf);
        assert!(items_buf.total_vertices() > 800);
        // Compact dock hit-test check
        let x_rect = compact_dock_slot_rect(COMPACT_DOCK_DEFAULT_ORIGIN, PreparedSlot::X);
        assert_eq!(
            hit_test_compact_dock_slot(x_rect[0] + 10.0, x_rect[1] + 10.0, COMPACT_DOCK_DEFAULT_ORIGIN),
            Some(PreparedSlot::X)
        );
    }

    #[test]
    fn r3_clears_latched_highlight_and_page_cap_preserves_prepared_spells_and_item_categories() {
        let mut fw = ForceWheelState::new();
        // Give the character ALL 86 Force powers (ForceSupport has 22 chains -> must cap at MAX_WHEEL_WEDGES = 12!)
        let all_ids: Vec<u16> = FORCE_SPELLS.iter().map(|m| m.spell_id).collect();
        assert_eq!(all_ids.len(), 86);
        fw.sync_known_powers(&all_ids);
        assert!(fw.wedges_for_page(ForceWheelPage::ForceSupport).len() <= MAX_WHEEL_WEDGES);

        // Bind a late-chain spell (Force Sight 176) to B and re-sync -> guaranteed present in capped 12!
        let (pa, pb) = encode_prepared_slots(
            [Some(25), Some(44), Some(176), Some(134), Some(32), Some(26)],
            ForceWheelPage::ForceSupport,
        );
        assert!(fw.load_from_packed_pair(pa, pb, &all_ids));
        assert!(fw.wedges_for_page(ForceWheelPage::ForceSupport).contains(&176));

        // Feed 16 unique useable items across 7 categories -> balanced cap <= 12 preserves EVERY owned category!
        let mut many_items = sample_useable_items();
        for k in 1..=10 {
            many_items.push(UseableItemEntry {
                resref: format!("g_w_gren_{k:02}"),
                name: format!("GRENADE {k}"),
                short_name: format!("GREN {k}"),
                dock_short_name: format!("GRN{k}"),
                icon_resref: "iw_fraggren_001".to_string(),
                kind: UseableItemKind::Grenade,
                count: 2,
            });
        }
        many_items.push(UseableItemEntry {
            resref: "g_i_medeqpt04".to_string(),
            name: "ANTIDOTE KIT".to_string(),
            short_name: "ANTIDOTE".to_string(),
            dock_short_name: "ANTID".to_string(),
            icon_resref: "ii_medeqpmnt_004".to_string(),
            kind: UseableItemKind::Antidote,
            count: 2,
        });
        fw.sync_useable_items(&many_items);
        assert_eq!(fw.item_wedges().len(), MAX_WHEEL_WEDGES);
        for req_kind in [
            UseableItemKind::Medpac,
            UseableItemKind::Antidote,
            UseableItemKind::Stim,
            UseableItemKind::EnergyShield,
            UseableItemKind::Grenade,
            UseableItemKind::Mine,
        ] {
            assert!(
                fw.item_wedges().iter().any(|w| w.kind == req_kind),
                "capped UseableItems wheel must keep at least one {req_kind:?}"
            );
        }

        // Verify R3 click clears a latched highlight back to neutral quick-cast without releasing RB
        let ctx = ForceWheelCastContext::default();
        fw.set_hold_threshold_ms(RB_HOLD_ARM_THRESHOLD_DEFAULT_MS);
        hold_rb_open(&mut fw, &ctx);
        let mut aim = pad_rb();
        aim.right = (0.85, 0.0);
        let _ = fw.step_pad(&aim, 0.05, &ctx);
        assert!(fw.highlighted_wedge().is_some());

        let mut r3 = pad_rb();
        r3.buttons |= 1 << pad_btn::RIGHT_STICK;
        let cleared = fw.step_pad(&r3, 0.05, &ctx);
        assert_eq!(fw.highlighted_wedge(), None);
        assert!(cleared.sfx.contains(&ForceWheelSfx::HoverTick));

        // Verify spell_to_redeemed_power mapping
        assert_eq!(spell_to_redeemed_power(26), Some((0, 3))); // Force Wave -> Push T3
        assert_eq!(spell_to_redeemed_power(35), Some((1, 2))); // Force Lightning -> Lightning T2
        assert_eq!(spell_to_redeemed_power(37), Some((2, 3))); // Master Speed -> Speed T3
        assert_eq!(spell_to_redeemed_power(162), None); // Passive excluded
    }

    #[test]
    fn all_ui_copy_and_spell_metadata_is_pure_ascii() {
        for m in FORCE_SPELLS {
            assert!(m.name.is_ascii(), "non-ASCII name: {}", m.name);
            assert!(m.short_name.is_ascii(), "non-ASCII short_name: {}", m.short_name);
            assert!(m.dock_short_name().is_ascii(), "non-ASCII dock_short_name: {}", m.dock_short_name());
            assert!(m.tagline.is_ascii(), "non-ASCII tagline: {}", m.tagline);
            assert!(m.icon_resref.is_ascii(), "non-ASCII icon_resref: {}", m.icon_resref);
            assert!(!m.name.is_empty() && !m.short_name.is_empty() && !m.icon_resref.is_empty());
        }
        for page in ForceWheelPage::ALL {
            assert!(page.title().is_ascii() && page.short_tag().is_ascii());
        }
        for kind in UseableItemKind::ALL {
            assert!(kind.label().is_ascii() && kind.tagline().is_ascii() && kind.fallback_icon_resref().is_ascii());
        }
        for resref in [
            "g_i_medeqpmnt01",
            "g_i_drdrepeqp001",
            "g_i_medeqpt04",
            "g_i_adrnaline01",
            "a_shield_01",
            "g_w_iongren01",
            "w_rocket_01",
            "g_i_trapkit02",
        ] {
            let fb = infer_useable_item_fallback(resref);
            assert!(fb.resref.is_ascii() && fb.name.is_ascii() && fb.short_name.is_ascii() && fb.dock_short_name.is_ascii() && fb.icon_resref.is_ascii());
        }
        for align in [ForceSpellAlignment::Light, ForceSpellAlignment::Universal, ForceSpellAlignment::Dark] {
            assert!(align.label().is_ascii());
        }
        for slot in PreparedSlot::ALL {
            assert!(slot.label().is_ascii() && slot.badge().is_ascii() && slot.token().is_ascii());
        }
        assert!(GLOBAL_FW_LOADOUT.is_ascii());
        assert!(GLOBAL_FW_LOADOUT.len() <= 21);
        let encoded_str = encode_prepared_slots_global_string(
            &[
                Some(WheelSlotBinding::ForcePower(269)),
                Some(WheelSlotBinding::UseableItem("g_i_medeqpmnt01".to_string())),
                Some(WheelSlotBinding::ForcePower(35)),
                Some(WheelSlotBinding::ForcePower(37)),
                Some(WheelSlotBinding::UseableItem("g_w_iongren01".to_string())),
                Some(WheelSlotBinding::ForcePower(177)),
            ],
            ForceWheelPage::UseableItems,
        );
        assert!(encoded_str.is_ascii());
    }

    #[test]
    fn all_wheel_sfx_and_spell_icons_exist_in_retail_install() {
        let Some(game_dir) = crate::discover_install() else {
            return;
        };
        let mut resman = tsl_resman::ResMan::new(&game_dir);
        resman
            .add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0)
            .expect("must mount retail chitin.key");
        let wav_type = tsl_formats::ResType::from_extension("wav").expect("wav ResType");
        for &sfx in FORCE_WHEEL_SFX_ALL {
            let bytes = resman
                .read(sfx, wav_type)
                .expect("resman read error")
                .unwrap_or_else(|| panic!("missing retail WAV '{sfx}' in chitin.key"));
            assert!(!bytes.is_empty(), "retail WAV '{sfx}' is empty");
        }
        // Verify all 86 spell icons resolve in retail swpc_tex_gui.erf
        resman
            .add("TEXTUREPACKS:swpc_tex_gui", tsl_resman::Kind::Encapsulated, 2)
            .expect("must mount retail swpc_tex_gui.erf");
        let tpc_type = tsl_formats::ResType::from_extension("tpc").expect("tpc ResType");
        let tga_type = tsl_formats::ResType::from_extension("tga").expect("tga ResType");
        for meta in FORCE_SPELLS {
            let found = resman.read(meta.icon_resref, tpc_type).ok().flatten().is_some()
                || resman.read(meta.icon_resref, tga_type).ok().flatten().is_some();
            assert!(
                found,
                "missing retail Force icon '{}' for spell {} ({})",
                meta.icon_resref, meta.spell_id, meta.name
            );
        }
        // Verify all UseableItemKind fallback icons & infer_useable_item_fallback icons exist in retail swpc_tex_gui.erf
        for kind in UseableItemKind::ALL {
            let icon = kind.fallback_icon_resref();
            let found = resman.read(icon, tpc_type).ok().flatten().is_some()
                || resman.read(icon, tga_type).ok().flatten().is_some();
            assert!(
                found,
                "missing retail UseableItemKind fallback icon '{}' for {:?}",
                icon, kind
            );
        }
        for sample_resref in [
            "pr_droid_tech_0",
            "pr_droid_tech_1",
            "pr_droid_tech_2",
            "pr_droid_tech_3",
            "arena_energy_shield",
            "g_i_medeqpmnt01",
            "g_i_medeqpmnt02",
            "g_i_medeqpmnt03",
            "g_i_medeqpt04",
            "g_i_drdrepeqp001",
            "g_i_drdrepeqp003",
            "g_i_adrnaline001",
            "g_a_class4001_shield",
            "w_rok_001",
            "g_i_trapkit001",
            "g_w_fraggren01",
            "g_w_stungren01",
            "g_w_thermdet01",
            "g_w_poisngren01",
            "g_w_flashgren01",
            "g_w_sonicgren01",
            "g_w_adhsvgren01",
            "g_w_cryobgren01",
            "g_w_firegren01",
            "g_w_iongren01",
        ] {
            let entry = infer_useable_item_fallback(sample_resref);
            let found = resman.read(&entry.icon_resref, tpc_type).ok().flatten().is_some()
                || resman.read(&entry.icon_resref, tga_type).ok().flatten().is_some();
            assert!(
                found,
                "missing retail inferred item icon '{}' for resref '{}'",
                entry.icon_resref, sample_resref
            );
        }
    }

    #[test]
    fn entry144_chest_armor_restricts_forbid_mask_powers_while_robes_and_unrestricted_powers_cast() {
        // 1. Verify sorted retail fallback list & exact ForbidItemMask semantics.
        assert!(RETAIL_ARMOR_FORBID_SPELL_IDS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(default_spell_forbid_item_mask(35), ARMOR_FORBID_ITEM_MASK); // Force Lightning
        assert_eq!(default_spell_forbid_item_mask(37), ARMOR_FORBID_ITEM_MASK); // Master Speed
        assert_eq!(default_spell_forbid_item_mask(17), ARMOR_FORBID_ITEM_MASK); // Force Armor
        assert_eq!(default_spell_forbid_item_mask(26), 0); // Force Wave (unrestricted!)
        assert_eq!(default_spell_forbid_item_mask(28), 0); // Heal (unrestricted!)

        // 2. Verify slot 0x02 armor vs Jedi robes / Zeison Sha / Miner Uniform body models.
        assert_eq!(armor_item_mask_from_body_model("pmbim", None), 0); // Jedi Robe
        assert_eq!(armor_item_mask_from_body_model("pmbnm", None), 0); // Jedi Master Robe
        assert_eq!(armor_item_mask_from_body_model("pmbmm", None), 0); // Zeison Sha / Jal Shey
        assert_eq!(armor_item_mask_from_body_model("pmbam", None), 0); // Underwear
        assert_eq!(armor_item_mask_from_body_model("pmbbm", None), 0); // Clothing
        assert_eq!(armor_item_mask_from_body_model("pmbcm", Some(1)), 0); // Miner Uniform (AC 1)
        assert_eq!(armor_item_mask_from_body_model("pmbcm", Some(4)), 0x01); // Armor Class 4
        assert_eq!(armor_item_mask_from_body_model("pmbfm", None), 0x08); // Armor Class 7
        assert_eq!(armor_item_mask_from_body_model("pmbhm", None), 0x20); // Heavy Armor Class 9
        assert_eq!(armor_item_mask_from_body_model("pmbkm", None), 0x02); // Armored Flight Suit

        // 3. Equipping heavy armor blocks Force Lightning (35) & Master Speed (37) with
        //    CastDenyReason::RestrictedByArmor, while Force Wave (26) & Heal (28) stay 100% castable!
        let mut fw = ForceWheelState::new();
        fw.sync_known_powers(&[35, 26, 37, 28]);
        let mut ctx_armor = ForceWheelCastContext {
            equipped_armor_item_mask: armor_item_mask_from_base_item(43, None), // Heavy Armor (0x20)
            ..Default::default()
        };
        assert!(ctx_armor.is_spell_restricted_by_armor(35));
        assert!(ctx_armor.is_spell_restricted_by_armor(37));
        assert!(!ctx_armor.is_spell_restricted_by_armor(26));
        assert!(!ctx_armor.is_spell_restricted_by_armor(28));

        let slot_lightning = fw.slot_for_spell(35).expect("Lightning bound");
        let (act_deny, sfx_deny) = fw.try_cast_prepared(slot_lightning, &ctx_armor);
        assert_eq!(
            act_deny,
            ForceWheelAction::CastDenied {
                slot: slot_lightning,
                binding: Some(WheelSlotBinding::ForcePower(35)),
                reason: CastDenyReason::RestrictedByArmor,
            }
        );
        assert_eq!(sfx_deny, vec![ForceWheelSfx::Error]);

        let slot_wave = fw.slot_for_spell(26).expect("Wave bound");
        let (act_ok, _) = fw.try_cast_prepared(slot_wave, &ctx_armor);
        assert!(matches!(act_ok, ForceWheelAction::CastPrepared { spell_id: 26, .. }));

        // 4. Switching back to Jedi Robes (`equipped_armor_item_mask = 0`) unlocks Lightning cleanly!
        ctx_armor.equipped_armor_item_mask = armor_item_mask_from_base_item(35, None);
        assert_eq!(ctx_armor.equipped_armor_item_mask, 0);
        let (act_robe_ok, _) = fw.try_cast_prepared(slot_lightning, &ctx_armor);
        assert!(matches!(act_robe_ok, ForceWheelAction::CastPrepared { spell_id: 35, .. }));

        // 5. Wheel & dock rendering stay finite with armor restriction active.
        ctx_armor.equipped_armor_item_mask = 0x20;
        let rb_down = PadFrame { buttons: 1 << pad_btn::RIGHT_SHOULDER, ..Default::default() };
        for _ in 0..8 {
            let _ = fw.step_pad(&rb_down, 0.20, &ctx_armor);
        }
        assert!(fw.is_open());
        let mut bufs = WheelDrawBuffers::default();
        draw_force_wheel_overlay(&fw, &ctx_armor, None, None, &mut bufs);
        draw_compact_prepared_dock(&fw, &ctx_armor, COMPACT_DOCK_DEFAULT_ORIGIN, None, None, &mut bufs);
        assert!(bufs.total_vertices() > 100);
        assert!(bufs.under.iter().chain(&bufs.over).chain(&bufs.text).all(|v| {
            v.pos.iter().all(|f| f.is_finite()) && v.color.iter().all(|f| f.is_finite())
        }));

        // 6. Live retail spells.2da parity check when retail KOTOR II is installed.
        if let Some(root) = crate::discover_install() {
            let mut res = crate::resources::Resources::new(&root, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
            if let Some(spells) = res.table("spells") {
                for meta in FORCE_SPELLS {
                    let live = spells
                        .get(meta.spell_id as usize, "ForbidItemMask")
                        .map(parse_forbid_item_mask_cell)
                        .unwrap_or(0);
                    assert_eq!(
                        default_spell_forbid_item_mask(meta.spell_id),
                        live & ARMOR_FORBID_ITEM_MASK,
                        "retail spells.2da ForbidItemMask mismatch on spell {} ({})",
                        meta.spell_id,
                        meta.name
                    );
                }
            }
        }
    }
}
