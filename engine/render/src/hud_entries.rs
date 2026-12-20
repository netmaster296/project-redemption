//! Running an entry of the HUD's menus: the personal action bar
//! and the target menu, their callers and, as the
//! list of things each does in the game's order ([`Effect`]); the host applies them (redemption `State::activate` takes the
//! sounds, the message and the flash, and runs the entry's callback through play_input.rs `run_entry`).
//!
//! The target menu also starts combat mode after the callback when it was off and the menu's kind is 3 (a hostile
//! power or item) and says "Combat mode engaged." (0x1b2c7) for kind 3 and the door's or container's Bash (kind 0, id 0x3f5).

/// The effects, in the order the engine does them. The writes are the HUD's or the menu's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// on the HUD: the prompt for an item's party member put away.
    CloseHelp,
    Cancel,
    /// = the slot (the personal bar's selected slot).
    Select(u32),
    /// on the player character: the combat round's actions removed.
    ClearRound,
    /// The HUD's = -1.0, then SetCombatMessage(0x1b2c7).
    CombatMessage,
    /// GetInGameGui(1, 10) then on it: the auto-pause resumed.
    ResumeAutoPause,
    /// CSWGuiManager::PlayGuiSound(row).
    Sound(u32),
    /// The entry's callback, called with its id and the player character.
    Callback { id: u32 },
    /// on the slot: its flash starts.
    Flash,
    /// CSWCCreature::SetCombatMode(on) on the player character.
    SetCombatMode(bool),
    /// CSWSObject::ClearAllActions(0) on the player's server creature.
    ClearAllActions,
    /// CSWCObject::ClearAllActions on the player character.
    ClearClientActions,
    Message(Option<u32>),
    ResetTimers,
}

/// An entry as the functions read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// +8.
    pub id: u32,
    /// : bit 0 usable, bits 1-4 the reason it is not.
    pub flags: u32,
    /// is not 0.
    pub callback: bool,
    pub object: bool,
}

/// What the slot's list and the game say.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    pub list: &'a [Entry],
    /// The id the slot remembers (-1: none).
    pub remembered: i32,
    /// CSWParty::GetPlayerCharacter is not null.
    pub player: bool,
    /// The player character's bit 0.
    pub combat: bool,
    /// CClientExoApp::GetCombatMode (the target menu asks it out of combat mode).
    pub combat_mode: bool,
    /// CClientExoApp::GetAutoPaused.
    pub auto_paused: bool,
    /// The menu's kind.
    pub kind: i8,
    /// The player's server creature exists (GetServerCreature after the callback).
    pub server: bool,
    pub prompt: bool,
    /// The target menu's (its HUD) is set.
    pub linked: bool,
}

/// The entry a slot runs: the remembered id's first match, else the first.
fn pick(c: &Context) -> Option<Entry> {
    if c.list.is_empty() {
        return None;
    }
    let found = (c.remembered != -1).then(|| c.list.iter().find(|e| e.id as i32 == c.remembered)).flatten();
    Some(*found.unwrap_or(&c.list[0]))
}

/// The unusable entry's message.
fn message(flags: u32) -> Option<u32> {
    match (flags >> 1) & 0xf {
        1 => Some(0x96d5),
        2 => Some(0x96d6),
        3 => Some(0x96d7),
        4 => Some(0xa5b6),
        5 => Some(0xa602),
        6 => Some(0xbb40),
        _ => None,
    }
}

/// The refusal after a slot found its entry: the reason's message and the timer when there is a reason, then sound 2.
fn refuse(out: &mut Vec<Effect>, flags: u32) {
    if (flags >> 1) & 0xf != 0 {
        out.push(Effect::Message(message(flags)));
    }
    out.push(Effect::Sound(2));
}

/// : the personal bar's slot (0-6; anything else does nothing).
pub fn personal(slot: i32, c: &Context) -> Vec<Effect> {
    let mut out = Vec::new();
    if !(0..7).contains(&slot) {
        return out;
    }
    if c.prompt {
        out.push(Effect::Cancel);
    }
    out.push(Effect::CloseHelp);
    out.push(Effect::Select(slot as u32));
    let Some(e) = pick(c) else { return out };
    if !c.player || !e.object {
        return out;
    }
    if e.flags & 1 != 0 && e.callback {
        if !c.combat {
            out.push(Effect::ClearRound);
            out.push(Effect::Sound(6));
        } else if c.auto_paused {
            out.push(Effect::ResumeAutoPause);
        }
        out.push(Effect::Callback { id: e.id });
        out.push(Effect::Flash);
        if !c.combat && c.server {
            out.push(Effect::ClearAllActions);
        }
        return out;
    }
    refuse(&mut out, e.flags);
    out
}

/// : the target menu's slot (the callers pass 0-2).
pub fn target(c: &Context) -> Vec<Effect> {
    let mut out = Vec::new();
    if c.linked {
        out.push(Effect::CloseHelp);
    }
    let Some(e) = pick(c) else { return out };
    if !c.player || !e.object {
        return out;
    }
    if e.flags & 1 != 0 && e.callback {
        let mut start_combat = false;
        if !c.combat {
            start_combat = !c.combat_mode && c.kind == 3;
            out.push(Effect::ClearRound);
            if (c.kind == 0 && e.id == 0x3f5) || c.kind == 3 {
                out.push(Effect::CombatMessage);
            }
        } else if c.auto_paused {
            out.push(Effect::ResumeAutoPause);
        }
        out.push(Effect::Sound(6));
        out.push(Effect::Callback { id: e.id });
        out.push(Effect::Flash);
        if !c.combat {
            if start_combat {
                out.push(Effect::SetCombatMode(true));
            }
            if c.server {
                out.push(Effect::ClearAllActions);
            }
        }
        return out;
    }
    refuse(&mut out, e.flags);
    out
}

pub fn click_target(slot: i32, c: &Context) -> Vec<Effect> {
    let mut out = Vec::new();
    if (0..3).contains(&slot) {
        if c.prompt {
            out.push(Effect::Cancel);
        }
        out.extend(target(c));
    }
    out
}

pub fn slot_control(active: bool, number: i32, personal_slot: &Context, target_slot: &Context) -> Vec<Effect> {
    if !active {
        return Vec::new();
    }
    if (0..6).contains(&number) { personal(number, personal_slot) } else { click_target(number.wrapping_sub(6), target_slot) }
}

/// : with a player character, combat mode off, its client actions cleared, GUI sound 0 and the two timers idle.
pub fn cancel(player: bool) -> Vec<Effect> {
    if player { vec![Effect::SetCombatMode(false), Effect::ClearClientActions, Effect::Sound(0), Effect::ResetTimers] } else { Vec::new() }
}

/// What the HUD's button handlers do, in the game's order (the writes are the HUD's words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// on the HUD.
    CloseHelp,
    /// CClientExoApp::SetAutoPaused(on, reason).
    SetAutoPaused { on: u32, reason: u32 },
    /// : the tutorial pop-up of that kind queued.
    QueueTutorial(u32),
    ScrollTarget { slot: i32, up: bool },
    /// CClientExoApp::SetPausedByCombat(on, 4, 0).
    SetPausedByCombat(bool),
    /// on the HUD ([`cancel`]).
    Cancel,
    /// on the player's combat round: its last action taken off.
    RemoveLastAction,
    /// CSWSObject::ClearAllActions(1) on the player's server creature.
    ClearAllActions,
    /// = the slot (the personal bar's selected slot).
    SelectSlot(i32),
    TargetSlot(i8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    pub active: bool,
    pub number: i32,
}

pub fn arrow(c: Control, up: bool, auto_pause_option: bool) -> Vec<Button> {
    let mut out = Vec::new();
    if !c.active {
        return out;
    }
    out.push(Button::CloseHelp);
    if auto_pause_option {
        out.push(Button::SetAutoPaused { on: 1, reason: 7 });
    }
    out.push(Button::QueueTutorial(5));
    out.push(Button::ScrollTarget { slot: c.number.wrapping_sub(6), up });
    out
}

pub fn pause_toggle(c: Control, paused_by_combat: bool, auto_paused: bool) -> Vec<Button> {
    let mut out = Vec::new();
    if !c.active {
        return out;
    }
    out.push(Button::SetPausedByCombat(!paused_by_combat));
    if auto_paused {
        out.push(Button::SetAutoPaused { on: 0, reason: 0 });
    }
    out.push(Button::QueueTutorial(6));
    out
}

/// : the player's server creature (GetServerCreature of the player character) and its round, when
/// both are there, have the round's last action taken off; when that answers 0 the creature's actions are cleared (ClearAllActions(1)).
pub fn remove_last(server: bool, round: bool, removed: i32) -> Vec<Button> {
    let mut out = Vec::new();
    if server && round {
        out.push(Button::RemoveLastAction);
        if removed == 0 {
            out.push(Button::ClearAllActions);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clear {
    pub shown: bool,
    pub tutorial_taken: bool,
    pub server: bool,
    pub round: bool,
    pub removed: i32,
}

/// : with the clear button shown, the tutorial pop-up 0x20 queued and, unless that took the click, the round's
/// last action removed.
pub fn clear_actions(c: &Clear) -> Vec<Button> {
    let mut out = Vec::new();
    if c.shown {
        out.push(Button::QueueTutorial(0x20));
        if !c.tutorial_taken {
            out.extend(remove_last(c.server, c.round, c.removed));
        }
    }
    out
}

pub fn clear_button(c: Control, clear: &Clear) -> Vec<Button> {
    if c.active { clear_actions(clear) } else { Vec::new() }
}

pub fn cancel_button(c: Control) -> Vec<Button> {
    if c.active { vec![Button::Cancel] } else { Vec::new() }
}

pub fn select_slot(c: Control, selected: i32) -> Vec<Button> {
    if c.active && c.number != selected { vec![Button::SelectSlot(c.number)] } else { Vec::new() }
}

pub fn enter_target_slot(c: Control) -> Vec<Button> {
    if c.active { vec![Button::TargetSlot(c.number.wrapping_sub(6) as i8)] } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usable(id: u32) -> Entry {
        Entry { id, flags: 1, callback: true, object: true }
    }

    fn context<'a>(list: &'a [Entry]) -> Context<'a> {
        Context { list, remembered: -1, player: true, combat: false, combat_mode: false, auto_paused: false, kind: 0, server: true, prompt: false, linked: true }
    }

    #[test]
    fn a_personal_slot_outside_the_bar_does_nothing() {
        let list = [usable(1)];
        assert!(personal(-1, &context(&list)).is_empty());
        assert!(personal(7, &context(&list)).is_empty());
        // An empty list: the slot is still selected.
        assert_eq!(personal(2, &context(&[])), [Effect::CloseHelp, Effect::Select(2)]);
    }

    #[test]
    fn a_usable_personal_entry_runs_out_of_combat_mode() {
        let list = [usable(1), usable(5)];
        let mut c = context(&list);
        c.remembered = 5;
        assert_eq!(personal(3, &c), [Effect::CloseHelp, Effect::Select(3), Effect::ClearRound, Effect::Sound(6), Effect::Callback { id: 5 }, Effect::Flash, Effect::ClearAllActions]);
        // In combat mode there is no sound, the auto-pause resumes, and the actions stay.
        c.combat = true;
        c.auto_paused = true;
        assert_eq!(personal(3, &c), [Effect::CloseHelp, Effect::Select(3), Effect::ResumeAutoPause, Effect::Callback { id: 5 }, Effect::Flash]);
        c.prompt = true;
        assert_eq!(personal(0, &c)[0], Effect::Cancel);
    }

    #[test]
    fn an_unusable_entry_gives_its_reason_and_sound_two() {
        let list = [Entry { id: 9, flags: (3 << 1), callback: true, object: true }];
        assert_eq!(personal(0, &context(&list)), [Effect::CloseHelp, Effect::Select(0), Effect::Message(Some(0x96d7)), Effect::Sound(2)]);
        // A reason without a message (7) still shows the old text for 5 s; none at all gives the sound only.
        let list = [Entry { id: 9, flags: (7 << 1), callback: true, object: true }];
        assert_eq!(personal(0, &context(&list))[2], Effect::Message(None));
        let list = [Entry { id: 9, flags: 0, callback: true, object: true }];
        assert_eq!(personal(0, &context(&list))[2..], [Effect::Sound(2)]);
        // A usable entry without a callback is refused the same way.
        let list = [Entry { id: 9, flags: 1, callback: false, object: true }];
        assert_eq!(personal(0, &context(&list))[2..], [Effect::Sound(2)]);
    }

    #[test]
    fn no_player_or_no_object_does_nothing_after_selecting() {
        let list = [usable(1)];
        let mut c = context(&list);
        c.player = false;
        assert_eq!(personal(1, &c), [Effect::CloseHelp, Effect::Select(1)]);
        let list = [Entry { object: false, ..usable(1) }];
        assert_eq!(personal(1, &context(&list)), [Effect::CloseHelp, Effect::Select(1)]);
        assert_eq!(target(&context(&list)), [Effect::CloseHelp]);
    }

    #[test]
    fn the_target_menu_starts_combat_mode_for_a_hostile_kind_and_says_so() {
        let list = [usable(0x3f5)];
        let mut c = context(&list);
        c.kind = 3;
        assert_eq!(target(&c), [Effect::CloseHelp, Effect::ClearRound, Effect::CombatMessage, Effect::Sound(6), Effect::Callback { id: 0x3f5 }, Effect::Flash, Effect::SetCombatMode(true), Effect::ClearAllActions]);
        // Combat mode already on (the game's): no start.
        c.combat_mode = true;
        assert!(!target(&c).contains(&Effect::SetCombatMode(true)));
        // Kind 0 says it for the door's Bash only.
        c.kind = 0;
        assert!(target(&c).contains(&Effect::CombatMessage));
        let list = [usable(0x3f4)];
        assert!(!target(&context(&list)).contains(&Effect::CombatMessage));
        // In combat mode the target menu plays sound 6 too and leaves the actions.
        let mut c = context(&list);
        c.combat = true;
        assert_eq!(target(&c), [Effect::CloseHelp, Effect::Sound(6), Effect::Callback { id: 0x3f4 }, Effect::Flash]);
    }

    #[test]
    fn clicks_close_the_prompt_and_pick_the_slot_by_control_number() {
        let list = [usable(1)];
        let mut c = context(&list);
        c.prompt = true;
        assert!(click_target(3, &c).is_empty());
        assert_eq!(click_target(0, &c)[0], Effect::Cancel);
        assert_eq!(slot_control(false, 2, &c, &c), []);
        assert_eq!(slot_control(true, 2, &c, &c)[0], Effect::Cancel);
        assert_eq!(slot_control(true, 2, &c, &c)[2], Effect::Select(2));
        // 6 and up are the target menu's: slot number - 6; below 0 the same test (it is out of range there).
        assert_eq!(slot_control(true, 6, &c, &c)[0], Effect::Cancel);
        assert!(slot_control(true, 9, &c, &c).is_empty());
        assert!(slot_control(true, -1, &c, &c).is_empty());
    }

    #[test]
    fn the_arrows_close_the_prompt_queue_a_tutorial_and_scroll_the_slot() {
        let c = Control { active: true, number: 8 };
        assert_eq!(arrow(c, true, true), [Button::CloseHelp, Button::SetAutoPaused { on: 1, reason: 7 }, Button::QueueTutorial(5), Button::ScrollTarget { slot: 2, up: true }]);
        assert_eq!(arrow(c, false, false), [Button::CloseHelp, Button::QueueTutorial(5), Button::ScrollTarget { slot: 2, up: false }]);
        assert!(arrow(Control { active: false, ..c }, true, true).is_empty());
    }

    #[test]
    fn the_clear_button_removes_the_last_action_unless_the_tutorial_takes_the_click() {
        let all = Clear { shown: true, tutorial_taken: false, server: true, round: true, removed: 0 };
        assert_eq!(clear_actions(&all), [Button::QueueTutorial(0x20), Button::RemoveLastAction, Button::ClearAllActions]);
        assert_eq!(clear_actions(&Clear { removed: 1, ..all }), [Button::QueueTutorial(0x20), Button::RemoveLastAction]);
        assert_eq!(clear_actions(&Clear { tutorial_taken: true, ..all }), [Button::QueueTutorial(0x20)]);
        assert!(clear_actions(&Clear { shown: false, ..all }).is_empty());
        assert_eq!(clear_actions(&Clear { round: false, ..all }), [Button::QueueTutorial(0x20)]);
        assert!(clear_button(Control { active: false, number: 0 }, &all).is_empty());
    }

    #[test]
    fn a_slot_entered_is_the_number_less_six_as_a_byte() {
        assert_eq!(enter_target_slot(Control { active: true, number: 7 }), [Button::TargetSlot(1)]);
        assert_eq!(enter_target_slot(Control { active: true, number: 2 }), [Button::TargetSlot(-4)]);
        assert_eq!(select_slot(Control { active: true, number: 3 }, 3), []);
        assert_eq!(select_slot(Control { active: true, number: 3 }, 1), [Button::SelectSlot(3)]);
        assert_eq!(pause_toggle(Control { active: true, number: 0 }, false, true), [Button::SetPausedByCombat(true), Button::SetAutoPaused { on: 0, reason: 0 }, Button::QueueTutorial(6)]);
        assert_eq!(cancel_button(Control { active: true, number: 0 }), [Button::Cancel]);
    }

    #[test]
    fn cancel_needs_a_player_character() {
        assert!(cancel(false).is_empty());
        assert_eq!(cancel(true), [Effect::SetCombatMode(false), Effect::ClearClientActions, Effect::Sound(0), Effect::ResetTimers]);
    }
}
