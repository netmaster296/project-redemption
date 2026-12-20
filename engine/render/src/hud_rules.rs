//! The in-game HUD's per-frame rules, as plain
//! functions over what the game reads, for redemption gui_hud.rs to apply to the panel. Each is
//! one of the game's steps with its constants:
//!
//! - the toggles: virtual method.
//!
//! The float steps follow tsl_gui::fpu (x87 at 53 bits, to f32, _ftol2).

use tsl_gui::fpu::ftol;

// --- the party slots --------------------------------------------------------------------------

pub const VITALITY_COLOR: [u32; 3] = [0x3f3d_70a4, 0x3de1_47ae, 0];
pub const POISONED_COLOR: [u32; 3] = [0x3e8f_5c29, 0x3f6b_851f, 0x3de1_47ae];

/// What reads of a party member's server creature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Member {
    pub hp: (i16, i16),
    pub force: (i16, i16),
    pub poisoned: bool,
    /// GetDead.
    pub dead: bool,
    /// the party member flag.
    pub party_member: bool,
    /// CSWSCreatureStats::CanLevelUp.
    pub can_level_up: bool,
    /// The level up isn't the player's to make: the client option +8 bit 0 (auto level up) for a
    /// creature other than the player's own, without ( levels it).
    pub auto_level: bool,
    /// CSWSCreature::IsDebilitated(0).
    pub debilitated: bool,
    pub good_icons: u8,
    pub bad_icons: u8,
}

/// flags: LBL_DISABLED (1: dead or a party member below 1 hit point)
/// LBL_DEBILATATED (2), LBL_LEVELUP (4).
pub const DISABLED: u8 = 1;
pub const DEBILITATED: u8 = 2;
pub const LEVEL_UP: u8 = 4;

/// flags for one member, in its order: dead or dying first, else a level up to
/// make (none when it levels itself), else debilitated, else none (the icon counts count only
/// then).
pub fn member_flags(m: &Member) -> u8 {
    if m.dead || (m.party_member && m.hp.0 < 1) {
        DISABLED
    } else if m.can_level_up {
        if m.auto_level { 0 } else { LEVEL_UP }
    } else if m.debilitated {
        DEBILITATED
    } else {
        0
    }
}

pub fn member_icons(m: &Member, flags: u8) -> (u8, u8) {
    if flags != 0 || m.dead || (m.party_member && m.hp.0 < 1) || m.can_level_up || m.debilitated { (0, 0) } else { (m.good_icons, m.bad_icons) }
}

/// slot for party member `i` (CSWParty::GetCharacter(i)) and whether slot `i`
/// stays shown: with no swap running and a party of two (CSWParty +0, the count), member 1 goes
/// to slot 2 and slot 1 is hidden; slot 2 stays shown. (During the swap's slide, > 0
/// the slots rotate: not modelled, redemption has no slide.)
pub fn slot_of(i: usize, party_count: i32) -> (usize, bool) {
    match (party_count, i) {
        (2, 1) => (2, false),
        (2, 2) => (2, true),
        _ => (i, true),
    }
}

/// : the Force bar's (max, current), max 0 shown as (1, 0).
pub fn force_bar(cur: i16, max: i16) -> (i32, i32) {
    if max == 0 { (1, 0) } else { (max as i32, cur as i32) }
}

pub fn slot_controls(visible: bool, flags: u8) -> [(&'static str, bool); 8] {
    [
        ("LBL_CHAR", visible),
        ("LBL_BACK", visible),
        ("PB_VIT", visible),
        ("PB_FORCE", visible),
        ("BTN_CHAR", visible),
        ("LBL_DEBILATATED", visible && flags & DEBILITATED != 0),
        ("LBL_DISABLED", visible && flags & DISABLED != 0),
        ("LBL_LEVELUP", visible && flags & LEVEL_UP != 0),
    ]
}

// --- the combat message -----------------------------------------------------------------------

/// "Player debilitated. Cancelling combat actions." (47915) and "Combat mode engaged." (111303).
pub const MSG_DEBILITATED: u32 = 0xbb2b;
pub const MSG_COMBAT_ENGAGED: u32 = 0x1_b2c7;
/// The messages SetCombatMessage shows without a timer, and the ones it drops while the game is
/// auto-paused (0xbaf3 "The path to your target is blocked.", 0xa5ec "Player moving...", 0xa5ed
/// "Closing to attack range.").
const UNTIMED: [u32; 4] = [0xa5ec, 0xa5ed, MSG_DEBILITATED, MSG_COMBAT_ENGAGED];
const DROPPED_AUTO_PAUSED: [u32; 3] = [0xbaf3, 0xa5ec, 0xa5ed];
/// A timed message's seconds.
pub const MESSAGE_SECONDS: f32 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatMessage {
    pub total: f32,
    pub left: f32,
    pub strref: u32,
    pub alpha: f32,
}

impl Default for CombatMessage {
    fn default() -> CombatMessage {
        CombatMessage { total: 0.0, left: -1.0, strref: 0, alpha: 1.0 }
    }
}

impl CombatMessage {
    /// SetCombatMessage: ignored while a timed one runs; dropped when auto-paused for
    /// three of them; else shown (the text set, alpha 1, the highlight colour), with a 2.5 s
    /// timer unless it is one of the untimed four. Returns whether the text changed.
    pub fn set(&mut self, strref: u32, auto_paused: bool) -> bool {
        if self.left != -1.0 {
            return false;
        }
        if auto_paused && DROPPED_AUTO_PAUSED.contains(&strref) {
            return false;
        }
        if !UNTIMED.contains(&strref) {
            self.total = MESSAGE_SECONDS;
            self.left = MESSAGE_SECONDS;
        }
        self.strref = strref;
        self.alpha = 1.0;
        true
    }

    /// virtual method's step: a timed message's time runs down; at 0 or below the time
    /// is -1 and the leader's party data takes "Combat mode engaged." (CSWPartyMemberData::
    /// SetCombatMessage, which reaches SetCombatMessage again: returned as Some); meanwhile the
    /// alpha is min(1, 2 x left / total).
    pub fn step(&mut self, dt: f32) -> Option<u32> {
        if self.left == -1.0 {
            return None;
        }
        self.left = (self.left as f64 - dt as f64) as f32;
        if self.left <= 0.0 {
            self.left = -1.0;
            return Some(MSG_COMBAT_ENGAGED);
        }
        let r = (self.left as f64 / self.total as f64) as f32;
        self.alpha = if r < 0.5 { (r as f64 + r as f64) as f32 } else { 1.0 };
        None
    }

    /// ShowActionQueue leaving combat mode: the timer is cleared.
    pub fn clear_timer(&mut self) {
        self.left = -1.0;
    }

    pub fn party_update(&mut self, members: [Option<&Member>; 3]) {
        for (i, m) in members.iter().enumerate() {
            let Some(m) = m else { continue };
            if i == 0 && member_flags(m) == DEBILITATED {
                self.set(MSG_DEBILITATED, false);
            }
            if !m.debilitated && self.strref == MSG_DEBILITATED {
                self.set(MSG_COMBAT_ENGAGED, false);
            }
        }
    }
}

// --- the target -------------------------------------------------------------------------------

/// GetReticlePoint's and answer: nothing to point at (0), on screen
/// (1) or behind the camera (2), with the projected point in GUI pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projected {
    Nothing,
    Front(f32, f32),
    Behind(f32, f32),
}

/// What CSWCCreature::GetReticlePoint asks of the creature's models: GetModel(part) through the
/// anim base answers a model or
/// none; a model's node by name and that node's world position (the node's dispatch table
/// given the identity orientation (1, 0, 0, 0), w first).
pub trait ReticleModels {
    fn model(&mut self, part: u8) -> bool;
    fn node(&mut self, part: u8, name: &str) -> Option<[f32; 3]>;
}

/// dotProd: `(a.x b.x + a.y b.y) + a.z b.z` at 53 bits
/// stored as a float.
fn dot_prod(a: [f32; 3], b: [f32; 3]) -> f32 {
    let w = |v: f32| v as f64;
    (w(a[0]) * w(b[0]) + w(a[1]) * w(b[1]) + w(a[2]) * w(b[2])) as f32
}

pub fn reticle_point(m: &mut dyn ReticleModels, camera: &crate::aur_camera::AurCamera, gl: [i32; 4], snap: bool, gui: (i16, i16)) -> (u8, Option<[f32; 3]>) {
    if !m.model(0xff) {
        return (0, None);
    }
    let mut node = m.node(0xff, "head_g");
    if node.is_none() && m.model(0xfe) {
        node = m.node(0xfe, "head_g");
    }
    if node.is_none() {
        node = m.node(0xff, "rootdummy");
    }
    let Some(p) = node else { return (0, None) };
    let (side, point) = camera_point(camera, p, gl, snap, gui);
    (side, Some(point))
}

pub fn camera_point(camera: &crate::aur_camera::AurCamera, p: [f32; 3], gl: [i32; 4], snap: bool, gui: (i16, i16)) -> (u8, [f32; 3]) {
    let z = crate::skin::axes(camera.get_orientation());
    let forward = [-z[6], -z[7], -z[8]];
    let ahead = dot_prod(p, forward);
    let eye = dot_prod(camera.get_position(), forward);
    let side = if eye < ahead { 1 } else { 2 };
    let s = camera.world_to_screen(p, true, gl, snap);
    let x = (f64::from(gui.0) * s[0] as f64) as f32;
    let y = (f64::from(gui.1) * s[1] as f64) as f32;
    (side, [x, y, s[2]])
}

/// What the target is to the HUD (UpdateIndicator's switch on the object's type byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    /// 5: a creature, hostile when the client creature's is 2 (CSWCCreature::IsHostile).
    Creature,
    /// 7, 9, 10: an item, a placeable or a door (trapped and found, a hostile door, a placeable
    /// of reputation below 11: hostile).
    Object,
}

/// The reticle UpdateIndicator sets on its label: the picture, its extent and the fill
/// angle.
#[derive(Clone, Debug, PartialEq)]
pub struct Reticle {
    pub image: &'static str,
    pub extent: (i32, i32, i32, i32),
    pub angle: f32,
}

/// The arrow's size at the margin.
pub const ARROW_SIZE: i32 = 0x20;

/// A creature's reticle size by its squared distance from the player (f32, dotProd): 16 from
/// 30 m (900), 64 within 5 m (25), else 64 - ftol((sqrt(d2) as a float - 5) / 25 x 48).
pub fn creature_reticle_size(d2: f32) -> i32 {
    if d2 >= 900.0 {
        0x10
    } else if d2 > 25.0 {
        let d = (d2 as f64).sqrt() as f32;
        0x40 - ftol((d as f64 - 5.0) / 25.0 * 48.0)
    } else {
        0x40
    }
}

/// An object's: 32 from 10 m (100), 64 within 5 m, else 64 - ftol((sqrt(d2) - 5) / 5 x 32).
pub fn object_reticle_size(d2: f32) -> i32 {
    if d2 >= 100.0 {
        0x20
    } else if d2 > 25.0 {
        let d = (d2 as f64).sqrt() as f32;
        0x40 - ftol((d as f64 - 5.0) / 5.0 * 32.0)
    } else {
        0x40
    }
}

/// The combat reticle's pulse: -1 when a new combat reticle starts (it becomes 0.5 and
/// the size grows by 64 that frame); while above 0 it runs down and the size grows by
/// ftol((1 - (0.5 - t) / 0.5) x 64); at 0 or below it is 0 (no growth). Returns the growth.
pub fn combat_pulse(t: &mut f32, dt: f32) -> i32 {
    if *t > 0.0 {
        *t = (*t as f64 - dt as f64) as f32;
        if *t <= 0.0 {
            *t = 0.0;
            0
        } else {
            ftol((1.0 - (0.5 - *t as f64) / 0.5) * 64.0)
        }
    } else if *t == -1.0 {
        *t = 0.5;
        0x40
    } else {
        0
    }
}

/// The pictures UpdateIndicator picks: friendly (`friendlyreticle2`, `friendlyarrow`), hostile
/// (`hostilereticle2`, `hostilearrow`), or a hostile creature in combat mode (`combatreticle`).
pub fn reticle_images(friendly: bool, combat: bool) -> (&'static str, &'static str) {
    match (friendly, combat) {
        (true, _) => ("friendlyreticle2", "friendlyarrow"),
        (false, true) => ("combatreticle", "hostilearrow"),
        (false, false) => ("hostilereticle2", "hostilearrow"),
    }
}

pub fn place_reticle(at: Projected, size: i32, images: (&'static str, &'static str), margin: (i32, i32, i32, i32), gui: (i32, i32)) -> Option<Reticle> {
    let (bx, by, bw, bh) = margin;
    let half = |v: i32| v / 2;
    // fild edge; fld v; fcompp: the float against the int, exactly.
    let below = |v: f32, edge: i32| (v as f64) < edge as f64;
    let above = |v: f32, edge: i32| (v as f64) > edge as f64;
    let arrow = |x: i32, y: i32, angle: f32| Reticle { image: images.1, extent: (x, y, ARROW_SIZE, ARROW_SIZE), angle };
    match at {
        Projected::Nothing => None,
        Projected::Behind(sx, sy) => {
            let s = ARROW_SIZE;
            let (x, angle) = if below(sx, half(gui.0)) { (bx + bw - s, 180.0) } else { (bx, 0.0) };
            let y = if below(sy, by + 0x20) {
                by + bh - s
            } else if above(sy, by + bh - 0x20) {
                by
            } else if below(sy, half(gui.1)) {
                gui.1 - ftol(half(s) as f64 + sy as f64)
            } else {
                ftol(sy as f64 - half(s) as f64)
            };
            Some(arrow(x, y, angle))
        }
        Projected::Front(sx, sy) => {
            let s = ARROW_SIZE;
            let side_y = |sy: f32| {
                if below(sy, by + 0x20) {
                    by
                } else if above(sy, by + bh - 0x20) {
                    by + bh - s
                } else {
                    ftol(sy as f64 - half(s) as f64)
                }
            };
            if below(sx, bx + 0x20) {
                Some(arrow(bx, side_y(sy), 0.0))
            } else if above(sx, bx + bw - 0x20) {
                Some(arrow(bx + bw - s, side_y(sy), 180.0))
            } else if below(sy, by + 0x20) {
                Some(arrow(ftol(sx as f64 - half(s) as f64), by, 270.0))
            } else if above(sy, by + bh - 0x20) {
                Some(arrow(ftol(sx as f64 - half(s) as f64), by + bh - s, 90.0))
            } else {
                let x = ftol(sx as f64 - half(size) as f64);
                let y = ftol(sy as f64 - half(size) as f64);
                Some(Reticle { image: images.0, extent: (x, y, size, size), angle: 0.0 })
            }
        }
    }
}

/// CSWGuiTargetActionMenu::SetFriend: the health bar's fill picture.
pub fn health_bar_image(friendly: bool, poisoned: bool) -> &'static str {
    match (friendly, poisoned) {
        (_, true) => "POISON_BAR",
        (true, false) => "FRIEND_BAR",
        (false, false) => "ENEMY_BAR",
    }
}

pub fn menu_timers(message: &mut f32, hold: &mut f32, dt: f32) {
    for t in [message, hold] {
        if *t == -1.0 {
            continue;
        }
        *t = (*t as f64 - dt as f64) as f32;
        if *t <= 0.0 {
            *t = -1.0;
        }
    }
}

/// point over a creature: its position 1.75 up (2.0 for "zaalbar" and "hk47").
pub fn menu_anchor(position: [f32; 3], tag: &[u8]) -> [f32; 3] {
    let up = if tag.eq_ignore_ascii_case(b"zaalbar") || tag.eq_ignore_ascii_case(b"hk47") { 2.0 } else { 1.75 };
    [position[0], position[1], (position[2] as f64 + up) as f32]
}

pub fn place_target_menu(at: Projected, size: (i32, i32), last: (i32, i32), bounds: (i32, i32, i32, i32), gui: (i32, i32)) -> (i32, i32) {
    let (w, h) = size;
    let (bx, by, bw, bh) = bounds;
    let (mut x, mut y) = last;
    let top = by + 0x20;
    let bottom = by + bh - 0x20;
    // ftol(sy - 32 - h): fld dword; fsub qword 32; fisub h.
    let over = |sy: f32| ftol(sy as f64 - 32.0 - h as f64);
    let side_y = |sy: f32| if (sy as f64) < top as f64 { by } else if sy as f64 > bottom as f64 { bottom - h } else { over(sy) };
    match at {
        Projected::Nothing => {}
        Projected::Behind(sx, sy) => {
            x = if (gui.0 / 2) as f64 <= sx as f64 { bx } else { bx + bw - w };
            y = if (sy as f64) < top as f64 {
                bottom - h
            } else if sy as f64 > bottom as f64 {
                by
            } else if (sy as f64) < (gui.1 / 2) as f64 {
                gui.1 - ftol(sy as f64 + 32.0 + h as f64)
            } else {
                over(sy)
            };
        }
        Projected::Front(sx, sy) => {
            let half = (w / 2) as f64;
            if (bx as f64) > sx as f64 - half {
                x = bx;
                y = side_y(sy);
            } else if ((bx + bw) as f64) < sx as f64 + half {
                x = bx + bw - w;
                y = side_y(sy);
            } else if (sy as f64) < top as f64 {
                y = by;
                x = ftol(sx as f64 - half);
            } else if sy as f64 > bottom as f64 {
                y = bottom - h;
                x = ftol(sx as f64 - half);
            } else {
                x = ftol(sx as f64) - w / 2;
                y = ftol(sy as f64) - 0x20 - h;
            }
        }
    }
    // The clamps: no further right or down than the bounds allow, then no further left or up.
    x = x.min(bx + bw - w);
    if x < bx {
        x = bx;
    }
    y = y.min(by + bh - h);
    if y < by {
        y = by;
    }
    (x, y)
}

/// The sticky reticle's pictures (UpdateStickyTarget: "friendlyreticle", "hostilereticle",
/// at half alpha).
pub fn sticky_image(friendly: bool) -> &'static str {
    if friendly { "friendlyreticle" } else { "hostilereticle" }
}

/// UpdateStickyTarget's place for the sticky target's reticle: shown only for a point
/// in front of the camera at least 32 pixels inside LBL_ARROW_MARGIN (float compares against
/// the margin's edges), centred on it: (ftol(x - size / 2), ftol(y - size / 2), size, size).
/// No arrow at the edge. `Some(None)` hides it; None (no reticle point) leaves it as it was.
pub fn place_sticky(at: Projected, size: i32, margin: (i32, i32, i32, i32)) -> Option<Option<(i32, i32, i32, i32)>> {
    let (bx, by, bw, bh) = margin;
    match at {
        Projected::Nothing => None,
        Projected::Behind(..) => Some(None),
        Projected::Front(x, y) => {
            let outside = x < (bx + 0x20) as f32 || ((bx - 0x20 + bw) as f32) < x || y < (by + 0x20) as f32 || ((by - 0x20 + bh) as f32) < y;
            if outside {
                return Some(None);
            }
            let half = size / 2;
            Some(Some((ftol(x as f64 - half as f64), ftol(y as f64 - half as f64), size, size)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UpdateStickyTarget's place: 32 pixels inside the margin, centred by size / 2 (an int
    /// division), ftol on the float difference; behind the camera hidden, no point unchanged.
    #[test]
    fn the_sticky_reticle_stays_inside_the_margin() {
        let m = (0, 0, 1280, 720);
        assert_eq!(place_sticky(Projected::Front(640.7, 360.2), 55, m), Some(Some((613, 333, 55, 55))));
        assert_eq!(place_sticky(Projected::Front(32.0, 32.0), 64, m), Some(Some((0, 0, 64, 64))));
        assert_eq!(place_sticky(Projected::Front(31.9, 100.0), 64, m), Some(None));
        assert_eq!(place_sticky(Projected::Front(1248.0, 688.0), 16, m), Some(Some((1240, 680, 16, 16))));
        assert_eq!(place_sticky(Projected::Front(1248.01, 100.0), 16, m), Some(None));
        assert_eq!(place_sticky(Projected::Behind(640.0, 360.0), 64, m), Some(None));
        assert_eq!(place_sticky(Projected::Nothing, 64, m), None);
        assert_eq!((sticky_image(true), sticky_image(false)), ("friendlyreticle", "hostilereticle"));
    }

    #[test]
    fn colours_are_the_static_initializers() {
        assert_eq!(VITALITY_COLOR.map(f32::from_bits), [0.74, 0.11, 0.0]);
        assert_eq!(POISONED_COLOR.map(f32::from_bits), [0.28, 0.92, 0.11]);
    }

    #[test]
    fn flags_in_order() {
        let fine = Member { hp: (10, 20), party_member: true, ..Member::default() };
        assert_eq!(member_flags(&fine), 0);
        // A party member at 0 hit points is down (LBL_DISABLED), before a level up.
        assert_eq!(member_flags(&Member { hp: (0, 20), can_level_up: true, ..fine }), DISABLED);
        // Not a party member: only GetDead counts.
        assert_eq!(member_flags(&Member { hp: (0, 20), party_member: false, ..fine }), 0);
        assert_eq!(member_flags(&Member { can_level_up: true, debilitated: true, ..fine }), LEVEL_UP);
        assert_eq!(member_flags(&Member { can_level_up: true, auto_level: true, ..fine }), 0);
        assert_eq!(member_flags(&Member { debilitated: true, ..fine }), DEBILITATED);
        assert_eq!(member_icons(&Member { good_icons: 2, bad_icons: 1, ..fine }, 0), (2, 1));
        assert_eq!(member_icons(&Member { good_icons: 2, can_level_up: true, auto_level: true, ..fine }, 0), (0, 0));
    }

    #[test]
    fn a_party_of_two_uses_the_outer_slot() {
        assert_eq!(slot_of(0, 2), (0, true));
        assert_eq!(slot_of(1, 2), (2, false));
        assert_eq!(slot_of(2, 2), (2, true));
        assert_eq!(slot_of(1, 3), (1, true));
        assert_eq!(force_bar(5, 0), (1, 0));
        assert_eq!(force_bar(5, 9), (9, 5));
    }

    #[test]
    fn combat_message_timing() {
        let mut m = CombatMessage::default();
        assert!(m.set(0xa5ee, false));
        assert_eq!((m.left, m.total), (2.5, 2.5));
        // A timed message holds the label.
        assert!(!m.set(MSG_DEBILITATED, false));
        assert_eq!(m.step(1.0), None);
        assert_eq!(m.alpha, 1.0);
        // 0.5 s left of 2.5: r = 0.2, alpha 0.4.
        assert_eq!(m.step(1.0), None);
        assert_eq!(m.alpha, (0.2f32 as f64 * 2.0) as f32);
        assert_eq!(m.step(0.5), Some(MSG_COMBAT_ENGAGED));
        assert_eq!(m.left, -1.0);
        assert!(m.set(MSG_COMBAT_ENGAGED, false));
        assert_eq!(m.left, -1.0);
        assert!(!m.set(0xbaf3, true));
        assert!(m.set(0xbaf3, false));
    }

    /// : "Player debilitated." is set for member 0 only, and
    /// every member's own IsDebilitated decides the recovery, in party order.
    #[test]
    fn debilitation_messages_member_by_member() {
        let fine = Member { hp: (10, 20), party_member: true, ..Member::default() };
        let down = Member { debilitated: true, ..fine };
        let run = |members: [Option<&Member>; 3], strref: u32| {
            let mut m = CombatMessage { strref, ..CombatMessage::default() };
            m.party_update(members);
            m.strref
        };
        // The leader alone: debilitated.
        assert_eq!(run([Some(&down), None, None], 0), MSG_DEBILITATED);
        // A companion who isn't debilitated replaces it in the same frame (the untimed message
        // doesn't hold the label).
        assert_eq!(run([Some(&down), Some(&fine), None], 0), MSG_COMBAT_ENGAGED);
        assert_eq!(run([Some(&down), Some(&down), Some(&fine)], 0), MSG_COMBAT_ENGAGED);
        assert_eq!(run([Some(&down), Some(&down), Some(&down)], 0), MSG_DEBILITATED);
        // A debilitated companion never sets it; a recovered leader clears it.
        assert_eq!(run([Some(&fine), Some(&down), None], 0), 0);
        assert_eq!(run([Some(&fine), Some(&down), None], MSG_DEBILITATED), MSG_COMBAT_ENGAGED);
        // A leader at 0 hit points is flagged disabled, not debilitated: no message from it,
        // but its IsDebilitated still counts for the recovery.
        let dying = Member { hp: (0, 20), debilitated: true, ..fine };
        assert_eq!(run([Some(&dying), None, None], 0), 0);
        assert_eq!(run([Some(&dying), None, None], MSG_DEBILITATED), MSG_DEBILITATED);
        // A timed message holds the label against both.
        let mut m = CombatMessage::default();
        m.set(0xa5ee, false);
        m.party_update([Some(&down), Some(&fine), None]);
        assert_eq!(m.strref, 0xa5ee);
    }

    #[test]
    fn reticle_sizes_by_distance() {
        assert_eq!(creature_reticle_size(4.0), 64);
        assert_eq!(creature_reticle_size(25.0), 64);
        // 10 m: 64 - ftol(5 / 25 x 48) = 64 - 9 = 55.
        assert_eq!(creature_reticle_size(100.0), 55);
        // Just under 30 m: 64 - ftol(24.99.. / 25 x 48) = 64 - 47 = 17.
        assert_eq!(creature_reticle_size(899.0), 17);
        assert_eq!(creature_reticle_size(900.0), 16);
        assert_eq!(object_reticle_size(49.0), 64 - ftol(2.0 / 5.0 * 32.0));
        assert_eq!(object_reticle_size(100.0), 32);
        let mut t = -1.0;
        assert_eq!(combat_pulse(&mut t, 0.1), 64);
        assert_eq!(t, 0.5);
        // 0.4 left: ftol((1 - 0.1 / 0.5) x 64) = 51.
        assert_eq!(combat_pulse(&mut t, 0.1), ftol((1.0 - (0.5 - (0.5f32 as f64 - 0.1f32 as f64) as f32 as f64) / 0.5) * 64.0));
        assert_eq!(combat_pulse(&mut t, 1.0), 0);
        assert_eq!(t, 0.0);
        assert_eq!(combat_pulse(&mut t, 1.0), 0);
    }

    #[test]
    fn reticle_on_screen_and_at_the_margin() {
        let margin = (0, 0, 1280, 720);
        let images = reticle_images(false, false);
        let r = place_reticle(Projected::Front(640.0, 360.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!(r, Reticle { image: "hostilereticle2", extent: (620, 340, 40, 40), angle: 0.0 });
        // Left of the margin's 32 pixels: the arrow at the left edge, pointing left (0).
        let r = place_reticle(Projected::Front(10.0, 360.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!(r, Reticle { image: "hostilearrow", extent: (0, 344, 32, 32), angle: 0.0 });
        let r = place_reticle(Projected::Front(1270.0, 5.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!(r.extent, (1248, 0, 32, 32));
        assert_eq!(r.angle, 180.0);
        let r = place_reticle(Projected::Front(640.0, 5.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!((r.extent, r.angle), ((624, 0, 32, 32), 270.0));
        let r = place_reticle(Projected::Front(640.0, 715.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!((r.extent, r.angle), ((624, 688, 32, 32), 90.0));
        // Behind the camera, on the left half: the arrow at the right edge.
        let r = place_reticle(Projected::Behind(100.0, 500.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!((r.extent, r.angle), ((1248, 484, 32, 32), 180.0));
        let r = place_reticle(Projected::Behind(900.0, 100.0), 40, images, margin, (1280, 720)).unwrap();
        assert_eq!((r.extent, r.angle), ((0, 720 - ftol(16.0 + 100.0), 32, 32), 0.0));
        assert_eq!(place_reticle(Projected::Nothing, 40, images, margin, (1280, 720)), None);
    }

    #[test]
    fn health_bar_pictures() {
        assert_eq!(health_bar_image(true, false), "FRIEND_BAR");
        assert_eq!(health_bar_image(false, false), "ENEMY_BAR");
        assert_eq!(health_bar_image(false, true), "POISON_BAR");
        assert_eq!(menu_anchor([1.0, 2.0, 3.0], b"HK47")[2], 5.0);
        assert_eq!(menu_anchor([1.0, 2.0, 3.0], b"p_kreia")[2], 4.75);
    }

    #[test]
    fn target_menu_sits_over_the_point() {
        let bounds = (0, 0, 1280, 720);
        let gui = (1280, 720);
        // Centred, its bottom 32 pixels over the point: (640 - 100, 400 - 32 - 60).
        assert_eq!(place_target_menu(Projected::Front(640.0, 400.0), (200, 60), (0, 0), bounds, gui), (540, 308));
        // Half its width past the left edge: at the left edge, ftol(400 - 32 - 60) down.
        assert_eq!(place_target_menu(Projected::Front(50.0, 400.5), (200, 60), (0, 0), bounds, gui), (0, 308));
        // Within 32 pixels of the top: at the top, ftol(640.5 - 100) across.
        assert_eq!(place_target_menu(Projected::Front(640.5, 20.0), (200, 60), (0, 0), bounds, gui), (540, 0));
        // Near the bottom: bottom - 32 - h.
        assert_eq!(place_target_menu(Projected::Front(640.0, 700.0), (200, 60), (0, 0), bounds, gui), (540, 720 - 32 - 60));
        // Behind, on the right half: at the left; below the middle: ftol(sy - 32 - h).
        assert_eq!(place_target_menu(Projected::Behind(900.0, 500.0), (200, 60), (0, 0), bounds, gui), (0, 408));
        // Behind, on the left half and the upper half: at the right, H - ftol(sy + 32 + h).
        assert_eq!(place_target_menu(Projected::Behind(100.0, 200.0), (200, 60), (0, 0), bounds, gui), (1080, 720 - 292));
        // Nothing to point at: the last place, held inside.
        assert_eq!(place_target_menu(Projected::Nothing, (200, 60), (7, 9), bounds, gui), (7, 9));
        assert_eq!(place_target_menu(Projected::Nothing, (200, 60), (2000, -5), bounds, gui), (1080, 0));
    }
}
