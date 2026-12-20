//! - the update's reads of the member and the per-frame
//! function's two pad prompts and its pulsing borders.
//!
//! The screens' numbering is CGuiInGame's: equipment 0, inventory 1, character 2, abilities 3, party selection 4, journal
//! 5, map 6, options 7.

use crate::hud_rules::{self, Member};

/// The screen index each tab button's handler hands, as the handlers' own bytes give it
/// (`mov`/`push` of the constant before the call), in the order the constructor registers them: (the handler's
/// address, the button's tag, the screen).
pub const TAB_HANDLERS: [(u32, &str, u32); 8] = [
    (0x0075_7a50, "BTN_EQU", 0),
    (0x0075_7a80, "BTN_INV", 1),
    (0x0075_7ab0, "BTN_CHAR", 2),
    (0x0075_7ae0, "BTN_MAP", 6),
    (0x0075_7b10, "BTN_ABI", 3),
    (0x0075_7b40, "BTN_JOU", 5),
    (0x0075_7b70, "BTN_OPT", 7),
    (0x0075_7ba0, "BTN_MSG", 4),
];

/// The screen a tab button opens (its handler's constant).
pub fn tab_screen(button: &str) -> Option<u32> {
    TAB_HANDLERS.iter().find(|t| t.1.eq_ignore_ascii_case(button)).map(|t| t.2)
}

/// guard: a switch to `to` happens when it is a screen (0 to 7), is not the one up and the in-game
/// GUI's is set (the menu may be used). Anything else does nothing.
pub fn switch_allowed(current: i32, to: i32, enabled: bool) -> bool {
    (0..8).contains(&to) && to != current && enabled
}

/// (back) and (forward): the screen index one step on, wrapping at the ends (-1 is 7, 8 is 0).
/// Both do nothing while the in-game GUI's is clear (`enabled`).
pub fn step_screen(current: i32, forward: bool, enabled: bool) -> Option<i32> {
    if !enabled {
        return None;
    }
    // compares only above 7 after the step on, only below 0 after the step back.
    Some(if forward {
        let n = current + 1;
        if n > 7 { 0 } else { n }
    } else {
        let n = current - 1;
        if n < 0 { 7 } else { n }
    })
}

/// The menu panel's events for the two keys that step the screens: 0xf3 (Q) goes
/// on as 0x35 and 0xf4 (E) as 0x36, only while the key is down (the second argument's bit 0); both then reach
/// CSWGuiPanel::HandleInputEvent as they came. Returns the event the panel's own handler is run with first.
pub fn key_step_event(event: u32, value: u32) -> Option<u32> {
    if value & 1 == 0 {
        return None;
    }
    match event {
        0xf3 => Some(0x35),
        0xf4 => Some(0x36),
        _ => None,
    }
}

/// and (the 0x35 and 0x36 handlers): they act only for an event whose value
/// is not zero; 0x35 steps back, 0x36 forward.
pub fn step_handler(event: u32, value: u32) -> Option<bool> {
    if value == 0 {
        return None;
    }
    match event {
        0x35 => Some(false),
        0x36 => Some(true),
        _ => None,
    }
}

// --- the other members' portrait buttons --------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Portrait {
    Change2,
    Change3,
}

impl Portrait {
    /// How many living members ahead of the controlled one it asks for: the third argument of
    /// ChangeCharacterToNextLivingPartyMember.
    pub fn steps(self) -> u8 {
        match self {
            Portrait::Change2 => 1,
            Portrait::Change3 => 2,
        }
    }
}

/// The box a locked portrait puts up: the talk table's 0x1d45f, no Cancel, no callback.
pub const LOCKED_MESSAGE: u32 = 0x1_d45f;
/// The GUI sound a successful change plays (CSWGuiManager::PlayGuiSound(1)).
pub const SELECT_SOUND: u32 = 1;

/// What does, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortraitEffect {
    /// CClientExoApp::ChangeCharacterToNextLivingPartyMember(0, 0, steps): the second argument is 0, so the function itself
    /// plays no select sound; its answer is what the handler goes by.
    ChangeToNextLiving { steps: u8 },
    /// CSWGuiManager::PlayGuiSound.
    PlayGuiSound(u32),
    RefreshScreens,
    /// CSWGuiMessageBox::SetAllowCancel(0), SetCallback(0, 0, 0), virtual method(strref), AddPanel(box, 1, 1).
    Message { strref: u32, allow_cancel: bool },
}

/// : nothing for an event with a zero value (a release); with the menu bar's clear the
/// controlled character moves on `steps` living members, the select sound plays when it did, and the two screens refresh
/// (whatever the answer); with set (the party selection is up) the box 0x1d45f goes up instead.
/// `change` runs the character change and says whether it did something (ChangeCharacterToNextLivingPartyMember's answer).
pub fn portrait_click(button: Portrait, value: u32, locked: bool, change: impl FnOnce(u8) -> bool) -> Vec<PortraitEffect> {
    if value == 0 {
        return Vec::new();
    }
    if locked {
        return vec![PortraitEffect::Message { strref: LOCKED_MESSAGE, allow_cancel: false }];
    }
    let steps = button.steps();
    let mut out = vec![PortraitEffect::ChangeToNextLiving { steps }];
    if change(steps) {
        out.push(PortraitEffect::PlayGuiSound(SELECT_SOUND));
    }
    out.push(PortraitEffect::RefreshScreens);
    out
}

/// on the in-game GUI's menu bar (+8): the flag is `on == 0`: the party selection's
/// OnPanelAdded calls it with 0 (locking the portraits), its OnPanelRemoved with 1. Nothing without a menu bar.
pub fn lock_flag(has_menu: bool, on: u32) -> Option<u32> {
    has_menu.then_some(u32::from(on == 0))
}

/// The visible bit of a control's flags: bit 1.
pub const VISIBLE_BIT: u32 = 2;

/// : the visible bit of both portrait buttons (their flag word's bit 1) is `on & 1`; the rest of the word
/// is kept.
pub fn portrait_buttons_flags(flags: u32, on: u32) -> u32 {
    flags & !VISIBLE_BIT | (on & 1) << 1
}

/// What CClientExoAppInternal::ChangeCharacterToNextLivingPartyMember does to the controlled member with
/// `param_1` zero (the menu's and the messages screen's calls), `steps` its third argument, over a party of `size`
/// whose controlled member is `start`: ChangeCharacter(-2) moves the controlled member on one place at a time; a member
/// that is not living (`living`) spends one of the 3 x `steps` moves the function allows, a living one counts as a step
/// it stops at `steps` living members or when the moves run out. Returns where the controlled member is afterwards and
/// the function's answer: 1 only when it got `steps` living members, with a move to spare, and the member is another one
/// (0 when it came round to itself; 0 when the moves ran out, though the member has moved on all the same). `steps` 0
/// answers 1 and changes nothing.
pub fn next_living(size: usize, start: usize, steps: u8, living: impl Fn(usize) -> bool) -> (usize, bool) {
    if steps == 0 {
        return (start, true);
    }
    if size == 0 {
        return (start, false);
    }
    let mut at = start;
    let mut counted = 0u8;
    let mut moves = i32::from(steps) * 3;
    while counted != steps && moves > 0 {
        at = (at + 1) % size;
        if living(at) {
            counted += 1;
        } else {
            moves -= 1;
        }
    }
    if counted == steps && moves > 0 { (at, at != start) } else { (at, false) }
}

/// The party indexes the two other slots show (CSWParty::GetCharacter(1) and (2)) with the member at `at` shown: CSWParty::SetLeader
/// turns the party array left until the new leader is first, so the slots after the one shown are the members that
/// follow it, round the end (a change of one living member is the next slot's, as `next_living` steps).
pub fn slot_order(size: usize, at: usize) -> Vec<usize> {
    if size == 0 {
        return Vec::new();
    }
    (1..size).map(|k| (at % size + k) % size).collect()
}

// --- the update ----------------------------------------------------------------------------------

/// flags for the member the menu bar shows, as CSWGuiInGameMenu::virtual method works them out: dead or a
/// party member below 1 hit point 1; else a level up to make 4 (the HUD's version drops this one when the client
/// option levels the member itself; here it does not); else debilitated 2; else none.
pub fn member_status(m: &Member) -> u8 {
    let mut m = *m;
    m.auto_level = false;
    hud_rules::member_flags(&m)
}

/// The three counts virtual method hands : the flags, the icons the server creature's icon list holds that are
/// not good and the ones that are, both only while no flag is set (the loop runs inside the
/// last `else`). Returns (flags, good, bad) as second to fourth arguments.
pub fn member_slot_args(m: &Member) -> (u8, u8, u8) {
    let flags = member_status(m);
    let (good, bad) = if flags == 0 { (m.good_icons, m.bad_icons) } else { (0, 0) };
    (flags, good, bad)
}

/// What one of the two other members' slots shows (the controls LBL_CHAR, LBL_LEVELUP, LBL_BACK and BTN_CHANGE of the
/// number 2 or 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OtherSlot {
    pub portrait: bool,
    pub level_up: bool,
    pub back: bool,
    pub change: bool,
}

/// virtual method's switch on the party's size (CSWParty +0): 0 or 1 hides both slots; 2 shows the first (a level-up mark
/// when CanLevelUp holds for member 1) and hides the second; 3 shows both (member 2's mark for the second). Any other size
/// touches nothing (None).
pub fn other_slots(party_size: i32, can_level_up: [bool; 2]) -> Option<[OtherSlot; 2]> {
    let shown = |level_up| OtherSlot { portrait: true, level_up, back: true, change: true };
    match party_size {
        0 | 1 => Some([OtherSlot::default(); 2]),
        2 => Some([shown(can_level_up[0]), OtherSlot::default()]),
        3 => Some([shown(can_level_up[0]), shown(can_level_up[1])]),
        _ => None,
    }
}

// --- the per-frame function -----------------------------------------------------------------------

/// What virtual method reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// The app manager's server (+8) exists and the module's name is "003EBO", the prologue on the Ebon Hawk
    pub prologue: bool,
    /// The app has a client (+4) and a party: its size (CSWParty +0); None when either is missing.
    pub party_size: Option<i32>,
    /// The screen up.
    pub screen: i32,
    /// The party table's item list (CSWPartyTable::GetPartyItems +4) is not empty.
    pub has_party_items: bool,
    /// on the client's journal: an active entry has its
    /// CHANGED flag (journal_client.rs).
    pub journal_changed: bool,
}

pub fn pad_prompts(f: &Frame) -> (bool, bool) {
    let mut first = f.party_size.is_none_or(|n| n > 1);
    let mut second = false;
    if f.screen == 0 && f.prologue {
        first = false;
        second = true;
    }
    (first, second)
}

/// CSWGuiBorderParams::SetPulsingAlpha's call for a tab's border: the arguments of the call virtual method makes, if any
/// (none when the border pulses already).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulse {
    /// SetPulsingAlpha(0, 0, 0): stop.
    Stop,
    /// SetPulsingAlpha(1, 0, 1): start (the border's bit 2 was clear).
    Start,
    /// Nothing is called: it pulses already.
    Keep,
}

fn pulse(alert: bool, pulsing: bool) -> Pulse {
    match (alert, pulsing) {
        (false, _) => Pulse::Stop,
        (true, false) => Pulse::Start,
        (true, true) => Pulse::Keep,
    }
}

pub fn pulses(f: &Frame, inventory_pulsing: bool, journal_pulsing: bool) -> (Pulse, Pulse) {
    (pulse(f.has_party_items, inventory_pulsing), pulse(f.journal_changed, journal_pulsing))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eight thunks' constants, read from their bytes: 0, 1, 2, 6, 3, 5, 7, 4
    /// for BTN_EQU, BTN_INV, BTN_CHAR, BTN_MAP, BTN_ABI, BTN_JOU, BTN_OPT, BTN_MSG, whose tooltips (strref, key) the
    /// constructor sets in the same order as the screens.
    #[test]
    fn each_tab_button_opens_its_screen() {
        let screens: Vec<u32> = TAB_HANDLERS.iter().map(|t| t.2).collect();
        assert_eq!(screens, [0, 1, 2, 6, 3, 5, 7, 4]);
        let mut sorted = screens.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..8).collect::<Vec<_>>(), "every screen has one button");
        // The handlers are 0x30 bytes apart (43 bytes of code each, then padding).
        for (i, t) in TAB_HANDLERS.iter().enumerate() {
            assert_eq!(t.0, 0x0075_7a50 + 0x30 * i as u32);
        }
        assert_eq!(tab_screen("btn_msg"), Some(4));
        assert_eq!(tab_screen("BTN_NOPE"), None);
    }

    #[test]
    fn a_switch_needs_a_new_screen_and_the_menu_enabled() {
        assert!(switch_allowed(0, 7, true));
        assert!(!switch_allowed(3, 3, true));
        assert!(!switch_allowed(3, 8, true));
        assert!(!switch_allowed(3, -1, true));
        assert!(!switch_allowed(3, 4, false));
    }

    /// : the index less one, 7 below 0; : more one, 0 above 7. Release mode counts too (the wrap is
    /// a match, not a clamp).
    #[test]
    fn stepping_wraps_at_both_ends() {
        assert_eq!(step_screen(0, false, true), Some(7));
        assert_eq!(step_screen(7, true, true), Some(0));
        assert_eq!(step_screen(3, false, true), Some(2));
        assert_eq!(step_screen(3, true, true), Some(4));
        assert_eq!(step_screen(3, true, false), None);
        // An index the engine never holds takes only its own direction's compare: forward tests above 7, back below 0.
        assert_eq!(step_screen(500, true, true), Some(0));
        assert_eq!(step_screen(-500, false, true), Some(7));
        assert_eq!(step_screen(500, false, true), Some(499));
        assert_eq!(step_screen(-500, true, true), Some(-499));
    }

    /// : 0xf3 and 0xf4 with the value's bit 0 become 0x35 and 0x36; / need a non-zero value.
    #[test]
    fn q_and_e_step_the_screens_on_the_press_only() {
        assert_eq!(key_step_event(0xf3, 1), Some(0x35));
        assert_eq!(key_step_event(0xf4, 1), Some(0x36));
        assert_eq!(key_step_event(0xf3, 0), None);
        assert_eq!(key_step_event(0xf3, 2), None, "bit 0 only");
        assert_eq!(key_step_event(0xf3, 3), Some(0x35));
        assert_eq!(key_step_event(0x27, 1), None);
        assert_eq!(step_handler(0x35, 1), Some(false));
        assert_eq!(step_handler(0x36, 1), Some(true));
        assert_eq!(step_handler(0x36, 0), None);
    }

    /// : the button asks for 2, the other 1; a clear changes the character and, when it
    /// did, plays sound 1, then refreshes the two screens; a set one puts the box 0x1d45f up (no Cancel); a release does
    /// nothing at all.
    #[test]
    fn the_portrait_buttons_change_the_character_or_put_a_box_up() {
        let mut asked = Vec::new();
        let out = portrait_click(Portrait::Change2, 1, false, |n| {
            asked.push(n);
            true
        });
        assert_eq!(asked, [1]);
        assert_eq!(out, [PortraitEffect::ChangeToNextLiving { steps: 1 }, PortraitEffect::PlayGuiSound(1), PortraitEffect::RefreshScreens]);
        let out = portrait_click(Portrait::Change3, 1, false, |n| {
            asked.push(n);
            false
        });
        assert_eq!(asked, [1, 2]);
        assert_eq!(out, [PortraitEffect::ChangeToNextLiving { steps: 2 }, PortraitEffect::RefreshScreens], "no sound when nothing changed");
        let out = portrait_click(Portrait::Change2, 1, true, |_| panic!("locked: no change"));
        assert_eq!(out, [PortraitEffect::Message { strref: 0x1d45f, allow_cancel: false }]);
        assert!(portrait_click(Portrait::Change2, 0, false, |_| panic!("a release")).is_empty());
        assert!(portrait_click(Portrait::Change2, 0, true, |_| panic!("a release")).is_empty());
    }

    /// with param_1 = 0: one step goes to the next living member; a dead member spends a move and is passed; a lone
    /// living member answers 0; with every other member dead the moves run out (9 for 3 steps' worth), the member having
    /// moved all the same; steps 0 answers 1 and stays.
    #[test]
    fn the_next_living_member() {
        let all = |_| true;
        assert_eq!(next_living(3, 0, 1, all), (1, true));
        assert_eq!(next_living(3, 0, 2, all), (2, true));
        assert_eq!(next_living(3, 2, 1, all), (0, true));
        // Member 1 is dead: one step from 0 lands on 2.
        let dead1 = |i: usize| i != 1;
        assert_eq!(next_living(3, 0, 1, dead1), (2, true));
        assert_eq!(next_living(3, 0, 2, dead1), (0, false), "two living steps come round to the start");
        // Only the controlled member lives: the moves run out (3 moves for one step, 3 members: the member goes round).
        let only0 = |i: usize| i == 0;
        assert_eq!(next_living(3, 0, 1, only0), (0, false));
        assert_eq!(next_living(3, 1, 1, only0), (0, true));
        // Nobody lives: 3 moves spent, three members passed.
        assert_eq!(next_living(3, 0, 1, |_| false), (0, false));
        assert_eq!(next_living(2, 0, 1, |_| false), (1, false), "three moves over two members end on the other one");
        assert_eq!(next_living(3, 1, 0, all), (1, true));
        assert_eq!(next_living(0, 0, 1, all), (0, false));
        assert_eq!(next_living(1, 0, 1, all), (0, false), "a party of one changes nothing");
    }

    /// : = (on == 0); : bit 1 of the flag word = on & 1, the others kept.
    #[test]
    fn the_lock_and_the_buttons_flags() {
        assert_eq!(lock_flag(true, 0), Some(1));
        assert_eq!(lock_flag(true, 1), Some(0));
        assert_eq!(lock_flag(true, 7), Some(0));
        assert_eq!(lock_flag(false, 0), None);
        assert_eq!(portrait_buttons_flags(0xffff_fffd, 1), 0xffff_ffff);
        assert_eq!(portrait_buttons_flags(0xffff_ffff, 0), 0xffff_fffd);
        assert_eq!(portrait_buttons_flags(0, 3), 2, "only bit 0 of the argument counts");
        assert_eq!(portrait_buttons_flags(0x10, 2), 0x10);
        assert_eq!(portrait_buttons_flags(0x13, 0), 0x11);
    }

    fn member() -> Member {
        Member { hp: (50, 100), force: (10, 20), good_icons: 2, bad_icons: 1, party_member: true, ..Member::default() }
    }

    /// virtual method: dead or below 1 hit point 1, then a level up 4 (even when the client levels the member itself), then
    /// debilitated 2; the icon counts only with no flag.
    #[test]
    fn the_status_flags_go_in_order() {
        assert_eq!(member_slot_args(&member()), (0, 2, 1));
        let mut m = member();
        m.debilitated = true;
        assert_eq!(member_slot_args(&m), (2, 0, 0));
        m.can_level_up = true;
        assert_eq!(member_slot_args(&m), (4, 0, 0));
        m.auto_level = true;
        assert_eq!(member_slot_args(&m), (4, 0, 0), "the menu bar does not look at the auto level up option");
        assert_eq!(hud_rules::member_flags(&m), 0, "the HUD does");
        m.hp.0 = 0;
        assert_eq!(member_slot_args(&m), (1, 0, 0));
        m.hp.0 = 50;
        m.dead = true;
        assert_eq!(member_slot_args(&m), (1, 0, 0));
        let mut npc = member();
        npc.party_member = false;
        npc.hp.0 = 0;
        assert_eq!(member_slot_args(&npc), (0, 2, 1), "below 1 hit point disables only a party member");
    }

    /// SetLeader's left turn: the slots after the member shown follow it round the end of the party.
    #[test]
    fn the_slots_follow_the_member_shown_round_the_party() {
        assert_eq!(slot_order(3, 0), [1, 2]);
        assert_eq!(slot_order(3, 1), [2, 0]);
        assert_eq!(slot_order(3, 2), [0, 1]);
        assert_eq!(slot_order(2, 1), [0]);
        assert_eq!(slot_order(1, 0), Vec::<usize>::new());
        assert_eq!(slot_order(0, 0), Vec::<usize>::new());
        assert_eq!(slot_order(3, 7), [2, 0], "an index past the party wraps (7 % 3 = 1)");
        // The button of the first slot lands on the member it shows: one living step on is the slot's.
        for at in 0..3 {
            assert_eq!(next_living(3, at, 1, |_| true).0, slot_order(3, at)[0]);
            assert_eq!(next_living(3, at, 2, |_| true).0, slot_order(3, at)[1]);
        }
    }

    /// virtual method's switch on CSWParty +0.
    #[test]
    fn the_other_slots_follow_the_party_size() {
        let none = [OtherSlot::default(); 2];
        assert_eq!(other_slots(0, [true, true]), Some(none));
        assert_eq!(other_slots(1, [true, true]), Some(none));
        let two = other_slots(2, [true, true]).expect("two");
        assert_eq!(two[0], OtherSlot { portrait: true, level_up: true, back: true, change: true });
        assert_eq!(two[1], OtherSlot::default(), "the third slot is hidden with two members");
        let three = other_slots(3, [false, true]).expect("three");
        assert!(!three[0].level_up && three[1].level_up);
        assert!(three[0].portrait && three[1].portrait && three[0].change && three[1].change);
        assert_eq!(other_slots(4, [true, true]), None, "a larger party leaves the slots as they were");
        assert_eq!(other_slots(-1, [true, true]), None);
    }

    #[test]
    fn the_pad_prompts() {
        let mut f = Frame { prologue: true, party_size: Some(3), screen: 2, ..Frame::default() };
        assert_eq!(pad_prompts(&f), (true, false));
        f.party_size = Some(1);
        assert_eq!(pad_prompts(&f), (false, false));
        f.party_size = None;
        assert_eq!(pad_prompts(&f), (true, false));
        f.screen = 0;
        assert_eq!(pad_prompts(&f), (false, true));
        f.prologue = false;
        assert_eq!(pad_prompts(&f), (true, false), "outside 003EBO the equipment screen keeps the first");
    }

    #[test]
    fn the_borders_pulse_while_there_is_something_to_look_at() {
        let mut f = Frame::default();
        assert_eq!(pulses(&f, true, true), (Pulse::Stop, Pulse::Stop));
        f.has_party_items = true;
        assert_eq!(pulses(&f, false, false), (Pulse::Start, Pulse::Stop));
        assert_eq!(pulses(&f, true, false), (Pulse::Keep, Pulse::Stop));
        f.journal_changed = true;
        assert_eq!(pulses(&f, true, false), (Pulse::Keep, Pulse::Start));
    }
}
