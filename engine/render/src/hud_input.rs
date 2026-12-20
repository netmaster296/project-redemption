//! virtual method handles only the pad's events 0x27..0x32 (its switch at over event - 0x27
//! 12 cases): the slot keys, Tab and V are the key handler's
//! not the HUD's.

use crate::gamepad_menu::{HudFocus, HudPadHost, SlotFlags};

pub use crate::hud_ctor::{F_MENU_HIT, F_PANEL_HIT, hit_check};

/// What virtual method does to the game, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// : the refusal sound.
    Refuse,
    /// CSWGuiManager::PlayGuiSound(7).
    Click,
    /// on a slot (0..5 the action slots, 6..8 the target menu's).
    Focus { slot: i32, on: bool },
    /// (an action slot) or (a target slot, its
    /// number in the menu), with = 1 around it.
    Run { target: bool, slot: i32 },
    Entry { target: bool, slot: i32, back: bool },
    /// The cancel-combat button with no pad focus and the fight not stepping back: on the player
    /// character's server creature CSWSCombatRound's cancel, CClientExoApp::
    /// SetCombatMode(0), CSWSCreature::SetCombatMode(0, 0), ClearAllActions(1), and the HUD's
    /// combat reticle pulse and action bar timer to -1.0. A guest's client must send these to the host (BNXC op 4
    /// coop_orders.rs).
    CancelFight,
    /// alone: the combat round's last queued attack cancelled (more than one queued).
    StepBack,
    /// CClientExoApp::ChangeCharacter(1, 1).
    ChangeCharacter,
    /// : the custom panel's gate and opening.
    OpenCustomPanel,
    /// The HUD's virtual method(control, 0): the pad focus to the slot's LBL, or none.
    FocusControl(Option<i32>),
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    /// The nine slots: None where finds none.
    pub slots: [Option<SlotFlags>; 9],
    pub has_player_character: bool,
    /// The player character's server creature exists.
    pub has_server_creature: bool,
    pub fight: Option<u32>,
    pub effects: Vec<Effect>,
}

impl HudPadHost for Input {
    fn slot(&self, slot: i32) -> Option<SlotFlags> {
        usize::try_from(slot).ok().and_then(|i| self.slots.get(i).copied().flatten())
    }
    fn set_slot_focus(&mut self, slot: i32, on: bool) {
        if let Some(Some(s)) = usize::try_from(slot).ok().and_then(|i| self.slots.get_mut(i)) {
            s.focused = on;
        }
        self.effects.push(Effect::Focus { slot, on });
    }
    fn play_click(&mut self) {
        self.effects.push(Effect::Click);
    }
    fn play_refusal(&mut self) {
        self.effects.push(Effect::Refuse);
    }
    fn run_slot(&mut self, target: bool, slot: i32) {
        self.effects.push(Effect::Run { target, slot });
    }
    fn slot_entry(&mut self, target: bool, slot: i32, back: bool) {
        self.effects.push(Effect::Entry { target, slot, back });
    }
    fn fight_count(&self) -> Option<u32> {
        self.fight
    }
    fn cancel_fight(&mut self) {
        self.effects.push(Effect::CancelFight);
    }
    fn step_back(&mut self) {
        self.effects.push(Effect::StepBack);
    }
    fn change_character(&mut self) {
        self.effects.push(Effect::ChangeCharacter);
    }
    fn focus_control(&mut self, slot: Option<i32>) {
        self.effects.push(Effect::FocusControl(slot));
    }
    fn open_custom_panel(&mut self) {
        self.effects.push(Effect::OpenCustomPanel);
    }
    fn has_player_character(&self) -> bool {
        self.has_player_character
    }
    fn has_server_creature(&self) -> bool {
        self.has_server_creature
    }
}

pub fn handle_event(input: &mut Input, focus: &mut HudFocus, event: u32) -> bool {
    focus.handle_event(input, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad_menu::ev;

    fn input() -> Input {
        let mut i = Input { has_player_character: true, has_server_creature: true, ..Default::default() };
        for s in 0..6 {
            i.slots[s] = Some(SlotFlags { focused: false, hidden: s >= 4 });
        }
        i
    }

    #[test]
    fn the_cancel_button() {
        let mut i = input();
        let mut f = HudFocus(-1);
        assert!(handle_event(&mut i, &mut f, ev::BACK));
        assert_eq!(i.effects, vec![Effect::CancelFight]);
        let mut i = Input { fight: Some(2), ..input() };
        handle_event(&mut i, &mut f, ev::BACK);
        assert_eq!(i.effects, vec![Effect::StepBack]);
        let mut i = Input { fight: Some(1), ..input() };
        handle_event(&mut i, &mut f, ev::BACK);
        assert_eq!(i.effects, vec![Effect::CancelFight]);
        let mut i = Input { has_server_creature: false, fight: Some(2), ..input() };
        handle_event(&mut i, &mut f, ev::BACK);
        assert!(i.effects.is_empty());
    }

    /// Without a player character nothing happens, and an event outside
    /// 0x27..0x32 is not the pad's.
    #[test]
    fn no_player_character_and_other_events() {
        let mut i = Input { has_player_character: false, ..input() };
        let mut f = HudFocus(-1);
        assert!(!handle_event(&mut i, &mut f, ev::BACK));
        assert!(i.effects.is_empty());
        let mut i = input();
        assert!(!handle_event(&mut i, &mut f, 0x33));
        assert!(i.effects.is_empty());
    }

    /// Right from no focus walks to slot 0 (the first shown), the click first.
    #[test]
    fn right_moves_the_focus() {
        let mut i = input();
        let mut f = HudFocus(-1);
        handle_event(&mut i, &mut f, ev::RIGHT);
        assert_eq!(f.0, 0);
        assert_eq!(i.effects, vec![Effect::Click, Effect::Focus { slot: 0, on: true }, Effect::FocusControl(Some(0))]);
    }
}
