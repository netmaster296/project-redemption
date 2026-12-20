//! The HUD shell's small state machines, each
//! one of the game's functions over the fields it touches, with the float steps as the game's x87
//! unit takes them (53-bit intermediates, to f32; tsl_gui::fpu):
//!
//! - the party slots' effect icons: (the GUI scale), and
//! (how many labels, where, in which order)
//! - the slot slide after a leader change: (the offset every control of a slot takes).

use tsl_gui::fpu::ftol;

// --- the action slots' flash -------------------------------------------------------------------

/// The flash's phase length: 0x3dcccccd, 0.1 as an f32, and the same value
/// as a double.
pub const FLASH_SECONDS: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotFlash {
    pub left: f32,
    pub phase: u8,
    pub alpha: f32,
}

impl Default for SlotFlash {
    fn default() -> SlotFlash {
        SlotFlash { left: 0.0, phase: 0, alpha: 1.0 }
    }
}

impl SlotFlash {
    pub fn start(&mut self, on: u32) {
        if on == 0 {
            self.phase = 0;
            self.alpha = 1.0;
        } else {
            self.phase = 2;
            self.left = FLASH_SECONDS;
        }
    }

    pub fn step(&mut self, dt: f32) {
        if self.phase == 0 {
            return;
        }
        self.left = (self.left as f64 - dt as f64) as f32;
        if self.left <= 0.0 {
            self.phase = self.phase.wrapping_sub(1);
            self.left = FLASH_SECONDS;
        }
        let mut alpha = 1.0f32;
        if self.phase != 0 {
            alpha = ((FLASH_SECONDS as f64 - self.left as f64) / FLASH_SECONDS as f64) as f32;
            if self.phase == 2 {
                alpha = (1.0f64 - alpha as f64) as f32;
            }
        }
        self.alpha = alpha;
    }
}

// --- the notification indicators ---------------------------------------------------------------

/// How many indicator objects the HUD holds.
pub const INDICATORS: usize = 13;
/// How long a shown indicator stays.
pub const SHOWN_SECONDS: f32 = 4.0;

/// The label each indicator's Initialize loads: 0 the journal, 1 credits, 2 plot XP
/// 3 stealth XP, 4 dark side, 5 light side, 7 item received, 8 item lost. 6 returns before
/// loading anything and 9-12 load no tag (the default of its switch): those have no label.
pub const INDICATOR_TAGS: [Option<&str>; INDICATORS] = [
    Some("LBL_JOURNAL"),
    Some("LBL_CASH"),
    Some("LBL_PLOTXP"),
    Some("LBL_STEALTHXP"),
    Some("LBL_DARKSHIFT"),
    Some("LBL_LIGHTSHIFT"),
    None,
    Some("LBL_ITEMRCVD"),
    Some("LBL_ITEMLOST"),
    None,
    None,
    None,
    None,
];

/// The GUI sound the first frame of an indicator asks for ( kind 0x65 through the
/// in-game GUI, which raises the status summary's flag for sound 0xd), unless it is the journal's.
pub const INDICATOR_SOUND_KIND: u8 = 0x65;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    pub shown: bool,
    pub left: f32,
    pub fresh: bool,
    pub kind: u8,
}

impl Indicator {
    pub fn new(kind: u8) -> Indicator {
        Indicator { shown: false, left: 0.0, fresh: false, kind }
    }

    pub fn show(&mut self, on: u32) {
        if on == 0 {
            self.shown = false;
        } else {
            self.shown = true;
            self.left = SHOWN_SECONDS;
            self.fresh = true;
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !self.shown {
            return false;
        }
        let mut sound = false;
        if self.fresh && dt > 0.0 {
            sound = self.kind != 0;
            self.fresh = false;
        }
        self.left = (self.left as f64 - dt as f64) as f32;
        if self.left <= 0.0 {
            self.shown = false;
        }
        sound
    }
}

pub fn show_hides(kind: u8) -> Option<usize> {
    match kind {
        2 => Some(3),
        3 => Some(2),
        4 => Some(5),
        5 => Some(4),
        _ => None,
    }
}

/// The whole of over the indicators: the opposite one hidden, `kind` shown. The
/// game does no range check (kind is a byte); here a kind past the 13 objects does nothing.
pub fn show_indicator(list: &mut [Indicator; INDICATORS], kind: u8) {
    if let Some(other) = show_hides(kind) {
        list[other].show(0);
    }
    if let Some(i) = list.get_mut(kind as usize) {
        i.show(1);
    }
}

// --- the party slots' effect icons -------------------------------------------------------------

/// : the GUI scale the effect icons' steps are multiplied by, from the GUI width
/// : 1.0 up to 0x3fe + 0x3ff, then half a unit more for each 1024 pixels past 0x3fe
/// (`(max(0, width - 0x3fe) >> 10) x 0.5 + 1.0`, the product in f64, the sum stored as an f32).
pub fn gui_scale(width: i32) -> f32 {
    let over = if width - 0x3fe < 0 { 0 } else { width - 0x3fe };
    let steps = (over + ((over >> 31) & 0x3ff)) >> 10;
    ((steps as f64) * (0.5f32 as f64) + 1.0) as f32
}

/// `fild b; fmul dword scale; fistp` with the control word's rounding set to truncate, the
/// low byte kept.
fn scaled_step(base: u8, scale: f32) -> u8 {
    ftol(base as f64 * scale as f64) as u8
}

/// drawing: how many icons a slot shows, and the y each label is drawn at.
///
/// - `count`: the slot's good or bad icon count, the byte kept
/// - `leader`: the slot is the first: at most 9
/// icons, else 5
/// - `good`: the "increase" label stacked downward from the top, else
/// the "reduction" one stacked upward from the bottom
/// - `char_h`: the height of LBL_CHAR's extent, which the icons are clipped to
/// - `base_y`: the icon label's own y from the.gui.
///
/// Fewer than 5 icons are centred on the label's own place (a step of 5 or 10, scaled, half of it
/// between neighbours), 5 or more start at the top (good) or the bottom (bad) of LBL_CHAR with
/// a step that shrinks for a leader with more icons (10, 8, 7, 6, 5 for 5 to 9), scaled; 7 and
/// 8 icons take one pixel back after the first and the third.
pub fn effect_icon_ys(count: u8, leader: bool, good: bool, char_h: i32, base_y: i32, scale: f32) -> Vec<i32> {
    let n = count.min(if leader { 9 } else { 5 }) as i32;
    let size = if leader { 16 } else { 8 };
    let mut y;
    let step;
    if n < 5 {
        step = scaled_step(if leader { 10 } else { 5 }, scale) as i32;
        let half = step >> 1;
        y = if good { base_y - (n - 1) * half } else { base_y + (n - 1) * half };
    } else {
        y = if good { 1 } else { char_h - size - 1 };
        let base = if leader {
            match n {
                5 => 10,
                6 => 8,
                7 => 7,
                8 => 6,
                _ => 5,
            }
        } else {
            5
        };
        step = scaled_step(base, scale) as i32;
    }
    let mut ys = Vec::with_capacity(n.max(0) as usize);
    for i in 0..n {
        ys.push(y);
        y += if good { step } else { -step };
        if (n == 7 || n == 8) && (i == 0 || i == 2) {
            y += if good { -1 } else { 1 };
        }
    }
    ys
}

// --- the creature's effect icon list ------------------------------------------------------------

/// What effecticon.2da gives for an icon row, once IconResRef, Good, Priority and NameStrRef are
/// all there: the Good flag and the priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconRow {
    pub good: i32,
    pub priority: u16,
}

/// One entry of the server creature's icon list: its icon and the two fields the HUD
/// counts by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconEntry {
    pub icon: u16,
    pub good: bool,
    pub priority: u16,
}

/// The list builds as the type-67 effects are applied in the creature's effect
/// order: (icon, the effect's duration type, bits 0-2 of its subtype). An instant effect is not
/// kept, an icon already listed (as shorts) adds nothing, a row the table lacks is not kept
/// a new entry goes in after every leading entry whose priority is not above its own.
pub fn icon_list(effects: impl IntoIterator<Item = (i16, u16)>, row: &dyn Fn(i32) -> Option<IconRow>) -> Vec<IconEntry> {
    let mut list: Vec<IconEntry> = Vec::new();
    for (icon, duration) in effects {
        if duration & 7 == ICON_INSTANT {
            continue;
        }
        if list.iter().any(|e| e.icon as i16 == icon) {
            continue;
        }
        let Some(r) = row(icon as i32) else { continue };
        let at = list.iter().take_while(|e| e.priority <= r.priority).count();
        list.insert(at, IconEntry { icon: icon as u16, good: r.good != 0, priority: r.priority });
    }
    list
}

pub const ICON_INSTANT: u16 = 0;
/// The effect type of an icon effect.
pub const ICON_EFFECT_TYPE: u16 = 0x43;

/// count over the list: the good icons and the bad ones (the bytes it hands to
pub fn icon_counts(list: &[IconEntry]) -> (u8, u8) {
    let good = list.iter().filter(|e| e.good).count() as u8;
    let bad = list.iter().filter(|e| !e.good).count() as u8;
    (good, bad)
}

// --- the slot slide ----------------------------------------------------------------------------

pub const SLIDE_SECONDS: f32 = 0.25;

pub fn slide_offset(t: f32, s: [i16; 4], x0: i32, y0: i32) -> (i32, i32) {
    let k = 1.0 - (t as f64) / (SLIDE_SECONDS as f64);
    let dx = s[3] as i32 - s[1] as i32;
    let ox = ftol(dx as f64 * k + s[1] as f64 - x0 as f64);
    let dy = s[2] as i32 - s[0] as i32;
    let oy = ftol(dy as f64 * k + s[0] as f64 - y0 as f64);
    (ox, oy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flash_runs_two_phases_of_a_tenth_of_a_second() {
        let mut f = SlotFlash::default();
        f.step(0.05);
        assert_eq!(f, SlotFlash::default(), "idle: nothing moves");
        f.start(7);
        assert_eq!((f.phase, f.left), (2, 0.1));
        // Phase 2 fades the alpha in from 1 - 0 = 1 down to 0 as the time runs.
        f.step(0.05);
        assert_eq!(f.phase, 2);
        assert!((f.alpha - 0.5).abs() < 1e-6, "{}", f.alpha);
        // The time runs out: phase 1 with a fresh tenth, whose alpha starts at 0 and climbs.
        f.step(0.05);
        assert_eq!((f.phase, f.left), (1, FLASH_SECONDS));
        assert_eq!(f.alpha, 0.0);
        f.step(0.025);
        assert!((f.alpha - 0.25).abs() < 1e-6, "{}", f.alpha);
        f.step(0.1);
        assert_eq!((f.phase, f.alpha), (0, 1.0));
        // Starting with 0 ends it with both alphas put back.
        f.start(1);
        f.step(0.01);
        f.start(0);
        assert_eq!((f.phase, f.alpha), (0, 1.0));
    }

    #[test]
    fn a_nan_time_leaves_the_flash_where_it_is() {
        let mut f = SlotFlash::default();
        f.start(1);
        f.step(f32::NAN);
        assert_eq!(f.phase, 2);
        assert!(f.left.is_nan());
    }

    #[test]
    fn an_indicator_shows_four_seconds_and_asks_for_one_sound() {
        let mut i = Indicator::new(1);
        assert!(!i.step(0.5), "hidden: nothing");
        i.show(1);
        assert!(i.shown && i.fresh && i.left == 4.0);
        assert!(!i.step(0.0), "no time passed: not yet fresh-cleared, no sound");
        assert!(i.fresh);
        assert!(i.step(1.0), "the first frame with time asks for the sound");
        assert!(!i.fresh && i.left == 3.0);
        assert!(!i.step(1.0));
        assert!(i.shown);
        i.show(1);
        assert_eq!(i.left, 4.0);
        i.step(4.0);
        assert!(!i.shown, "at 0 it is hidden");
        // The journal's indicator never asks.
        let mut j = Indicator::new(0);
        j.show(1);
        assert!(!j.step(0.1) && !j.fresh);
        // Showing again after hiding.
        j.show(0);
        assert!(!j.shown);
    }

    #[test]
    fn the_shift_and_xp_indicators_hide_their_opposite() {
        let mut l: [Indicator; INDICATORS] = std::array::from_fn(|i| Indicator::new(i as u8));
        show_indicator(&mut l, 4);
        assert!(l[4].shown && !l[5].shown);
        show_indicator(&mut l, 5);
        assert!(l[5].shown && !l[4].shown);
        show_indicator(&mut l, 2);
        show_indicator(&mut l, 3);
        assert!(l[3].shown && !l[2].shown);
        show_indicator(&mut l, 1);
        show_indicator(&mut l, 0);
        assert!(l[0].shown && l[1].shown && l[3].shown && l[5].shown);
        // The offsets in : 0xa908 + i x 0x154.
        for (kind, other, at) in [(2u8, 3usize, 0xad04u32), (3, 2, 0xabb0), (4, 5, 0xafac), (5, 4, 0xae58)] {
            assert_eq!(0xa908 + other as u32 * 0x154, at);
            assert_eq!(show_hides(kind), Some(other));
        }
        show_indicator(&mut l, 200);
    }

    #[test]
    fn the_gui_scale_grows_by_half_for_each_1024_pixels() {
        assert_eq!(gui_scale(1280), 1.0);
        assert_eq!(gui_scale(0x3fe), 1.0);
        assert_eq!(gui_scale(100), 1.0);
        assert_eq!(gui_scale(0x3fe + 0x3ff), 1.0);
        assert_eq!(gui_scale(0x3fe + 0x400), 1.5);
        assert_eq!(gui_scale(2560), 1.5);
        assert_eq!(gui_scale(0x3fe + 0x800), 2.0);
    }

    #[test]
    fn the_effect_icons_stack_as_game_lays_them_out() {
        // A companion (cap 5): 3 good icons are centred on the label's place, 2.5 apart (5 / 2),
        // top down; bad ones are stacked bottom up.
        assert_eq!(effect_icon_ys(3, false, true, 60, 40, 1.0), vec![36, 41, 46]);
        assert_eq!(effect_icon_ys(3, false, false, 60, 40, 1.0), vec![44, 39, 34]);
        // The cap: 9 icons on a companion are 5.
        assert_eq!(effect_icon_ys(9, false, true, 60, 40, 1.0).len(), 5);
        // 5 or more start at the top (good) or 8 above the bottom (bad), step 5.
        assert_eq!(effect_icon_ys(5, false, true, 60, 40, 1.0), vec![1, 6, 11, 16, 21]);
        assert_eq!(effect_icon_ys(5, false, false, 60, 40, 1.0), vec![51, 46, 41, 36, 31]);
        // The leader: 10 apart (a step of 10 and 5 between neighbours), then the shrinking steps.
        assert_eq!(effect_icon_ys(2, true, true, 90, 40, 1.0), vec![35, 45]);
        assert_eq!(effect_icon_ys(5, true, true, 90, 40, 1.0), vec![1, 11, 21, 31, 41]);
        assert_eq!(effect_icon_ys(6, true, true, 90, 40, 1.0), vec![1, 9, 17, 25, 33, 41]);
        // 7 and 8 take a pixel back after the first and third.
        assert_eq!(effect_icon_ys(7, true, true, 90, 40, 1.0), vec![1, 7, 14, 20, 27, 34, 41]);
        assert_eq!(effect_icon_ys(8, true, false, 90, 40, 1.0), vec![73, 68, 62, 57, 51, 45, 39, 33]);
        // The scale multiplies the step, truncated.
        assert_eq!(effect_icon_ys(5, false, true, 60, 40, 1.5), vec![1, 8, 15, 22, 29]);
        assert!(effect_icon_ys(0, true, true, 90, 40, 1.0).is_empty());
    }

    #[test]
    fn the_icon_list_orders_by_priority_and_counts_good_and_bad() {
        let rows = |icon: i32| match icon {
            1 => Some(IconRow { good: 1, priority: 5 }),
            2 => Some(IconRow { good: 0, priority: 3 }),
            3 => Some(IconRow { good: 1, priority: 3 }),
            4 => Some(IconRow { good: 0, priority: 9 }),
            _ => None,
        };
        // An instant effect isn't kept (duration 0), nor is a row the table lacks; a repeat adds
        // nothing; a new entry goes in after the leading entries of equal or lower priority.
        let list = icon_list([(1, 1), (2, 1), (2, 2), (9, 1), (3, 3), (4, 0), (4, 1)], &rows);
        let icons: Vec<u16> = list.iter().map(|e| e.icon).collect();
        assert_eq!(icons, vec![2, 3, 1, 4]);
        assert_eq!(icon_counts(&list), (2, 2));
        assert_eq!(icon_counts(&[]), (0, 0));
        // The leading run stops at the first higher priority: 5, 9 then 7 goes before 9? No, after 5.
        let rows = |icon: i32| Some(IconRow { good: 1, priority: [5u16, 9, 7][icon as usize] });
        let list = icon_list([(0, 1), (1, 1), (2, 1)], &rows);
        assert_eq!(list.iter().map(|e| e.icon).collect::<Vec<_>>(), vec![0, 2, 1]);
        // Duration type is bits 0-2 of the subtype.
        assert!(icon_list([(0, 0x8)], &rows).is_empty());
    }

    #[test]
    fn the_slide_goes_from_one_place_to_the_other() {
        // t = 0.25 (the end of the slide, k = 0): the slot's own place; t = 0: the other.
        let s = [10, 20, 110, 220];
        assert_eq!(slide_offset(0.25, s, 20, 10), (0, 0));
        assert_eq!(slide_offset(0.0, s, 20, 10), (200, 100));
        assert_eq!(slide_offset(0.125, s, 20, 10), (100, 50));
    }
}
