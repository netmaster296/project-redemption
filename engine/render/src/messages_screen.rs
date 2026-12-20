//! The modes are the in-game GUI's byte : 0 dialogue, 1 feedback, 2 combat, 3 effects.

use crate::indicators::IconEntry;

pub const LISTS: [&str; 7] = ["LB_MESSAGES", "LB_DIALOG", "LB_COMBAT", "LB_EFFECTS_GOOD", "LB_EFFECTS_BAD", "LBL_EFFECTS_GOOD", "LBL_EFFECTS_BAD"];

pub const BUTTONS: [&str; 4] = ["BTN_DIALOG", "BTN_FEEDBACK", "BTN_COMBAT", "BTN_EFFECTS"];

/// The visible bit each builder writes for `LISTS`: the dialogue builder (mode 0) shows LB_DIALOG, the feedback one (1)
/// LB_MESSAGES, the combat one (2) LB_COMBAT, the effects one (3) the two effects lists and their labels.
pub fn shown_lists(mode: u8) -> [bool; 7] {
    match mode {
        0 => [false, true, false, false, false, false, false],
        1 => [true, false, false, false, false, false, false],
        2 => [false, false, true, false, false, false, false],
        3 => [false, false, false, true, true, true, true],
        _ => [false; 7],
    }
}

/// Whether a mode's builder gives the panel's active control to its list (SetActiveControl(list, 0)): the three logs do,
/// the effects mode does not.
pub fn activates_list(mode: u8) -> Option<&'static str> {
    match mode {
        0 => Some("LB_DIALOG"),
        1 => Some("LB_MESSAGES"),
        2 => Some("LB_COMBAT"),
        _ => None,
    }
}

/// The colour of a button's text after a builder: the chosen mode's button (the highlight, 0.7 0.7 0.6), the
/// others (0.1 0.7 0.55), both through SetDefaultColor.
pub fn button_colours(mode: u8) -> [[u32; 3]; 4] {
    let normal = [0x3dcc_cccd, 0x3f33_3333, 0x3f0c_cccd];
    let highlight = [0x3f33_3333, 0x3f33_3333, 0x3f19_999a];
    let mut out = [normal; 4];
    if let Some(c) = out.get_mut(usize::from(mode)) {
        *c = highlight;
    }
    out
}

/// HandleInputEvent's 0x2f and 0x30 (left and right): the mode the GUI holds less one, 3 below 0, or more one, 0
/// above 3. Anything else leaves it. The keys act on the press only.
pub fn step_mode(mode: u8, event: u32, value: u32) -> Option<u8> {
    if value == 0 {
        return None;
    }
    match event {
        0x2f => Some(if mode == 0 { 3 } else { mode.wrapping_sub(1) }),
        0x30 => Some(if mode >= 3 { 0 } else { mode + 1 }),
        _ => None,
    }
}

/// The events that close the screen: 0x28, 0x29, 0x2d, 0x2e and 0xdf clear bit 7 of the panel's and set its bits 8 and
/// 9 to 1 unless they read 2 (the panel is to be taken down); only on a press.
pub fn closes(event: u32, value: u32) -> bool {
    value != 0 && matches!(event, 0x28 | 0x29 | 0x2d | 0x2e | 0xdf)
}

/// The panel's after a close key: bit 7 cleared, and bits 8 and 9 made 1 unless they are 2.
pub fn close_flags(flags: u32) -> u32 {
    let flags = flags & !0x80;
    if flags >> 8 & 3 != 2 { flags & !0x300 | 0x100 } else { flags }
}

/// The key sequence the screen watches for: 0x2a, 0x2f, 0x27, 0x2a.
pub const SEQUENCE: [u32; 4] = [0x2a, 0x2f, 0x27, 0x2a];

/// How far along the sequence the keys are, which lives across screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sequence(pub u32);

impl Sequence {
    /// A key press: a key that is not the next of the sequence sends the count back to 0, and then counts if it is the
    /// first; after the fourth the count is 0 again and the answer is true.
    pub fn press(&mut self, event: u32) -> bool {
        let next = |at: u32| SEQUENCE.get(at as usize).copied();
        if next(self.0) != Some(event) {
            self.0 = 0;
        }
        if next(self.0) == Some(event) {
            self.0 += 1;
            if self.0 == 4 {
                self.0 = 0;
                return true;
            }
        }
        false
    }
}

/// The text the sequence puts in the feedback buffer: 17 bytes of "Pvpfh!kw,!Ekexkh!", each less (its index & 3).
pub fn hidden_line() -> String {
    let scrambled = b"Pvpfh!kw,!Ekexkh!";
    scrambled.iter().enumerate().map(|(i, &b)| char::from(b.wrapping_sub((i & 3) as u8))).collect()
}

/// The channel and flag AppendToMsgBuffer gets for it.
pub const HIDDEN_CHANNEL: u32 = 0x80;
pub const HIDDEN_FLAG: u8 = 0;

/// What virtual method does, in the game's order, for the caller to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEffect {
    /// CSWGuiManager::PlayGuiSound(n).
    PlayGuiSound(u32),
    /// CClientExoApp::ChangeCharacterToNextLivingPartyMember(0, 0, steps).
    ChangeCharacter { steps: u8 },
    ShowMode,
    /// CGuiInGame::AppendToMsgBuffer(text, channel, flag).
    Append { text: String, channel: u32, flag: u8 },
    /// = 1.
    NavigateCamera,
    /// on the in-game GUI: the lists rebuilt from the buffers when the argument is not 0.
    RefreshLists(u32),
    /// CSWGuiPanel::HandleInputEvent(event, value), last, whatever the event.
    Panel(u32, u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub gui_mode: u8,
    pub local_mode: u32,
    pub flags: u32,
    pub sequence: Sequence,
}

/// CSWGuiInGameMessages::virtual method: on a press (`value` not 0) the close keys mark the panel for removal
/// (`close_flags`), 0x2a plays sound 1 and changes the character to the next living one, 0x2f and 0x30 set the panel's mode
/// from the GUI's, one less or one more with the wrap, and run the builder; then the hidden sequence is watched (a press
/// only), and finally the panel's own HandleInputEvent gets the event, a release too.
pub fn input(st: &mut State, event: u32, value: u32) -> Vec<InputEffect> {
    let mut out = Vec::new();
    if value != 0 {
        if closes(event, value) {
            st.flags = close_flags(st.flags);
        } else if event == 0x2a {
            out.push(InputEffect::PlayGuiSound(1));
            out.push(InputEffect::ChangeCharacter { steps: 1 });
        } else if let Some(m) = step_mode(st.gui_mode, event, value) {
            st.local_mode = u32::from(m);
            out.push(InputEffect::ShowMode);
        }
        if st.sequence.press(event) {
            out.push(InputEffect::Append { text: hidden_line(), channel: HIDDEN_CHANNEL, flag: HIDDEN_FLAG });
            out.push(InputEffect::NavigateCamera);
            out.push(InputEffect::RefreshLists(0));
        }
    }
    out.push(InputEffect::Panel(event, value));
    out
}

/// What the effects mode lists for the controlled member: each entry of the server creature's icon list
/// with a name in the list's order, as (the name's strref, good). A good entry
/// goes in the good list, the rest in the bad one.
pub fn effect_rows(list: &[IconEntry], name: &dyn Fn(u16) -> Option<u32>) -> (Vec<u32>, Vec<u32>) {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for e in list {
        let Some(strref) = name(e.icon).filter(|&s| s != 0) else { continue };
        if e.good {
            good.push(strref);
        } else {
            bad.push(strref);
        }
    }
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_shows_its_lists() {
        for mode in 0..4u8 {
            let shown = shown_lists(mode);
            let on: Vec<&str> = LISTS.iter().zip(shown).filter(|(_, s)| *s).map(|p| *p.0).collect();
            let expect: &[&str] = match mode {
                0 => &["LB_DIALOG"],
                1 => &["LB_MESSAGES"],
                2 => &["LB_COMBAT"],
                _ => &["LB_EFFECTS_GOOD", "LB_EFFECTS_BAD", "LBL_EFFECTS_GOOD", "LBL_EFFECTS_BAD"],
            };
            assert_eq!(on, expect, "mode {mode}");
        }
        assert_eq!(shown_lists(9), [false; 7]);
        assert_eq!(activates_list(0), Some("LB_DIALOG"));
        assert_eq!(activates_list(3), None);
    }

    #[test]
    fn the_chosen_button_is_lit() {
        let lit = button_colours(2);
        assert_eq!(lit[2].map(f32::from_bits), [0.7, 0.7, 0.6]);
        for i in [0, 1, 3] {
            assert_eq!(lit[i].map(f32::from_bits), [0.1, 0.7, 0.55]);
        }
        assert_eq!(button_colours(7), [[0x3dcc_cccd, 0x3f33_3333, 0x3f0c_cccd]; 4], "no such mode lights none");
    }

    /// : 0x2f is one less with 3 for -1, 0x30 one more with 0 above 3. Release mode counts: the wraps are compares.
    #[test]
    fn left_and_right_wrap_the_modes() {
        assert_eq!(step_mode(0, 0x2f, 1), Some(3));
        assert_eq!(step_mode(3, 0x30, 1), Some(0));
        assert_eq!(step_mode(2, 0x2f, 1), Some(1));
        assert_eq!(step_mode(2, 0x30, 1), Some(3));
        assert_eq!(step_mode(2, 0x30, 0), None, "a release");
        assert_eq!(step_mode(2, 0x27, 1), None);
        // The byte the engine holds is 0 to 3; one it never holds takes the same compares.
        assert_eq!(step_mode(200, 0x30, 1), Some(0));
        assert_eq!(step_mode(200, 0x2f, 1), Some(199));
        assert_eq!(step_mode(4, 0x30, 1), Some(0));
    }

    /// The flags a close key leaves: bit 7 off, bits 8-9 at 1 unless 2.
    #[test]
    fn a_close_key_marks_the_panel_for_removal() {
        for event in [0x28, 0x29, 0x2d, 0x2e, 0xdf] {
            assert!(closes(event, 1), "{event:#x}");
            assert!(!closes(event, 0));
        }
        assert!(!closes(0x2a, 1));
        assert_eq!(close_flags(0x80), 0x100);
        assert_eq!(close_flags(0x380), 0x100);
        assert_eq!(close_flags(0x280), 0x200, "bits 8 and 9 reading 2 stay");
    }

    /// key sequence: 0x2a, 0x2f, 0x27, 0x2a in a row; a wrong key restarts, and counts again if it is the first.
    #[test]
    fn the_sequence_needs_four_keys_in_a_row() {
        let mut s = Sequence::default();
        let run = |s: &mut Sequence, keys: &[u32]| keys.iter().map(|&k| s.press(k)).collect::<Vec<_>>();
        assert_eq!(run(&mut s, &[0x2a, 0x2f, 0x27, 0x2a]), [false, false, false, true]);
        assert_eq!(s, Sequence(0), "the count starts again");
        assert_eq!(run(&mut s, &[0x2a, 0x2f, 0x2a, 0x2f, 0x27, 0x2a]), [false, false, false, false, false, true], "0x2a in the middle starts it again");
        assert_eq!(run(&mut s, &[0x2a, 0x2f, 0x28, 0x27, 0x2a]), [false; 5]);
        // The count is 1 after the last run (its 0x2a came after a wrong key): the next three finish the sequence, the state
        // living across runs as does.
        assert_eq!(s, Sequence(1));
        assert_eq!(run(&mut s, &[0x2f, 0x27, 0x2a]), [false, false, true]);
        let mut s = Sequence::default();
        assert_eq!(run(&mut s, &[0x2f, 0x27, 0x2a, 0x2a, 0x2f, 0x27]), [false; 6]);
        assert!(s.press(0x2a), "the last of 0x2a, 0x2f, 0x27, 0x2a");
        assert_eq!(run(&mut s, &[0x2a, 0x2a, 0x2a, 0x2a]), [false; 4]);
    }

    /// The scrambled line of, each byte less its index & 3.
    #[test]
    fn the_hidden_line_reads() {
        assert_eq!(hidden_line(), "Punch it, Chewie!");
        assert_eq!((HIDDEN_CHANNEL, HIDDEN_FLAG), (0x80, 0));
    }

    /// : an entry with no name is skipped; good ones to one list, the rest to the other, each in the list's order.
    #[test]
    fn the_effects_split_by_good() {
        let e = |icon, good| IconEntry { icon, good, priority: 0 };
        let list = [e(1, true), e(2, false), e(3, true), e(4, false), e(5, true)];
        let names = |icon: u16| match icon {
            1 => Some(100),
            2 => Some(200),
            3 => Some(0),
            4 => None,
            5 => Some(500),
            _ => None,
        };
        assert_eq!(effect_rows(&list, &names), (vec![100, 500], vec![200]));
        assert_eq!(effect_rows(&[], &names), (vec![], vec![]));
    }
    /// virtual method's order: the case first, the sequence next, the panel's own handler last, a release only the last.
    #[test]
    fn the_input_runs_the_case_then_the_sequence_then_the_panel() {
        let mut st = State { gui_mode: 2, flags: 0x80, ..State::default() };
        assert_eq!(input(&mut st, 0x2a, 1), [InputEffect::PlayGuiSound(1), InputEffect::ChangeCharacter { steps: 1 }, InputEffect::Panel(0x2a, 1)]);
        assert_eq!(input(&mut st, 0x2f, 1), [InputEffect::ShowMode, InputEffect::Panel(0x2f, 1)]);
        assert_eq!(st.local_mode, 1, "from the GUI's mode, 2, less one");
        assert_eq!(input(&mut st, 0x27, 1), [InputEffect::Panel(0x27, 1)]);
        let out = input(&mut st, 0x2a, 1);
        assert_eq!(
            out,
            [
                InputEffect::PlayGuiSound(1),
                InputEffect::ChangeCharacter { steps: 1 },
                InputEffect::Append { text: "Punch it, Chewie!".into(), channel: 0x80, flag: 0 },
                InputEffect::NavigateCamera,
                InputEffect::RefreshLists(0),
                InputEffect::Panel(0x2a, 1)
            ]
        );
        assert_eq!(st.sequence, Sequence(0));
        assert_eq!(input(&mut st, 0x28, 1), [InputEffect::Panel(0x28, 1)]);
        assert_eq!(st.flags, 0x100, "the close key's flags");
        assert_eq!(input(&mut st, 0x2f, 0), [InputEffect::Panel(0x2f, 0)], "a release is only the panel's");
        assert_eq!(st.local_mode, 1);
    }
}
