use crate::Pazaak;

/// The GUI's static colours a flash takes (their addresses, the game's ):
/// the red (0.74, 0.11, 0) for the opponent's play and turn's end, the cyan (0.4, 1
/// 1) for the player's.
pub const RED: u32 = 0x00a7_fdd0;
pub const CYAN: u32 = 0x00a7_fdf4;

/// The activated buttons' offsets in the screen: End Turn, Stand and the two zones the .gui has not.
pub const END_TURN: u32 = 0x7b10;
pub const STAND: u32 = 0x7cf0;
pub const PLAY_ZONE: u32 = 0x7ed0;
pub const FLIP_ZONE: u32 = 0x80b0;
/// The player's first board card and the fourth hand card (cards are 0x334 bytes).
pub const PLR_BOARD: u32 = 0x1258;
pub const HAND: u32 = 0x2f2c;
pub const CARD: u32 = 0x334;

/// The functions the screen gives its message boxes as callbacks: the set-over message closed
/// and the forfeit answered.
pub const SET_OVER: u32 = 0x0088_ea10;
pub const FORFEIT: u32 = 0x0088_ed70;

/// The forfeit question (0xa5b9, "Are you sure you want to forfeit?").
pub const FORFEIT_STRREF: u32 = 0xa5b9;

/// A message box the screen speaks to: its own or the in-game
/// GUI's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgBox {
    Own,
    InGame,
}

/// What the screen is asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The turn lights: SetFillImage on LBL_PLRTURN's and LBL_NPCTURN's border, the two names of
    /// [`light_fills`].
    Lights(bool),
    /// CExoSound::PlayOneShotSound(resref, 0xb, 0, 0, 0, 0.0).
    Sound(&'static str),
    /// CSWGuiManager::PlayGuiSound(row).
    GuiSound(u32),
    /// CSWGuiTutorial::ShowHelp(strref, the buttons of [`help_buttons`]): nothing unless the tutorial
    /// window is on.
    Tutorial(u32),
    /// : the tutorial window placed beside the control at this offset in the screen.
    TutorialBeside(u32),
    /// CSWGuiTutorial::ShowMultipleHelp(strrefs): the pages of one window.
    TutorialPages(&'static [u32]),
    /// CSWGuiPazaakGame::SetHandEnabled(mode): the four activated buttons set to mode == 0, then RefreshDisplay.
    HandEnabled(i32),
    /// The active control set again: the panel's virtual method, then
    /// SetActiveControl (+8) with 0 and with the one that was.
    Refocus,
    /// RefreshDisplay.
    Refresh,
    /// : the hand cards' focus links.
    FocusLinks,
    /// SetActiveControl with the control at this offset in the screen, 0.
    Activate(u32),
    /// Hand card `n` played: its selectable word 0, then its SetActive(0).
    Unselect(i32),
    /// on the activated button at this offset in the screen with the colour at this
    /// address ([`RED`], [`CYAN`]): it pulses for 0.8 s.
    Flash(u32, u32),
    /// CClientExoApp::GetInGameGui: the in-game GUI, whose message box ([`MsgBox::InGame`]) the next calls use.
    InGameGui,
    /// CSWGuiMessageBox::SetAllowCancel.
    AllowCancel(MsgBox, bool),
    /// CSWGuiMessageBox::SetCallback(the screen, the function, 0).
    Callback(MsgBox, u32),
    /// The box's text by strref.
    Message(MsgBox, u32),
    BoxColours(MsgBox),
    /// CSWGuiManager::AddPanel(box, 1, 1): the box put up.
    ShowMessage(MsgBox),
    /// : "achievement_32", a nine-card win.
    Achievement(u32),
    /// The panel's flags: bit 7 cleared, bits 8 and 9 set to 2 (the panel to be taken away).
    RemovePending,
    /// DoHillClimbing(won, wager, 0, opponent) on the client app: the game is over.
    Finish { won: bool },
    /// virtual method's name on LBL_PLRNAME: the player creature's (GetPlayerCreatureId
    /// GetCreatureByGameObjectID, GetFullName, SetText on the label's text).
    PlayerName,
    /// CSWGuiPanel::virtual method, the panel's own (OnPanelAdded).
    PanelAdded,
    /// CSWGuiPanel::HandleInputEvent(event, down), the panel's own.
    PanelInput(u32, u32),
    /// CSWGuiPanel::Draw(dt), the panel's own, at the end of the frame update.
    PanelDraw(f32),
}

/// The two fills of [`Effect::Lights`]: (LBL_PLRTURN's, LBL_NPCTURN's) as DoGameSequence names
/// them (state 1 the player's turn, state 6 the opponent's: the off light is spelt in capitals in one
/// and not the other, and ).
pub fn light_fills(player: bool) -> (&'static str, &'static str) {
    if player { ("pz_playerliteon", "PZ_PLAYERLITEOFF") } else { ("pz_playerliteoff", "pz_playerliteon") }
}

/// The confirm and cancel strrefs each ShowHelp call of the game screen passes with its text: (-1,
/// 0x96e1) for 0x96f8, the confirmations' own texts for 0x96f1 (End Turn), 0x96f0 (Stand) and 0x96f2 (a
/// card), (-1, 0x96e2) for the rest.
pub fn help_buttons(id: u32) -> (i32, u32) {
    match id {
        0x96f8 => (-1, 0x96e1),
        0x96f1 => (0x7e4c, 0x96e2),
        0x96f0 => (0x7e4d, 0x96e2),
        0x96f2 => (0x7e4a, 0x96e2),
        _ => (-1, 0x96e2),
    }
}

/// The control an event names, or the panel's active control, as the handlers read it: its id
/// and whether it is the hand card with that id (`this + 0x2f2c + id * 0x334`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandControl {
    pub id: i32,
    pub is_card: bool,
}

/// What finds under the mouse (the GUI manager's +8) when a hand card is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onto {
    Nothing,
    FlipZone,
    PlayZone,
    /// One of the player's nine board cards.
    Board,
    Other,
}

/// CSWGuiPazaakGame's state.
#[derive(Clone, Debug)]
pub struct Sequence {
    pub game: Pazaak,
    pub state: i32,
    pub timer: f32,
    pub flags: u32,
    /// : the tutorial argument PlayPazaak was given.
    pub tutorial: bool,
    pub selected: i32,
    pub mode: i32,
    pub starter: i32,
    /// : the sound to play when the message box goes up.
    pub pending: Option<&'static str>,
}

impl Sequence {
    /// The constructor's values: state 0, timer -1, nothing selected, the player first.
    pub fn new(game: Pazaak, tutorial: bool) -> Sequence {
        Sequence { game, state: 0, timer: -1.0, flags: 0, tutorial, selected: -1, mode: 0, starter: 1, pending: None }
    }

    /// CSWGuiPazaakGame::StartNewGame.
    pub fn start_new_game(&mut self, fx: &mut Vec<Effect>) {
        self.game.clear_game_board();
        self.state = 0;
        fx.push(Effect::Refresh);
        self.flags &= !0x10;
        if self.flags & 8 == 0 {
            self.flags |= 8;
            fx.push(Effect::TutorialPages(&[0x96e7, 0x96e8]));
        }
        self.mode = 0;
        fx.push(Effect::HandEnabled(1));
    }

    /// CSWGuiPazaakGame::virtual method, when the panel is added: StartNewGame, the fourth hand
    /// card made the active control, the player's name, the focus links, the panel's own virtual method.
    pub fn open(&mut self, fx: &mut Vec<Effect>) {
        self.start_new_game(fx);
        fx.push(Effect::Activate(HAND + 3 * CARD));
        fx.push(Effect::PlayerName);
        fx.push(Effect::FocusLinks);
        fx.push(Effect::PanelAdded);
    }

    /// virtual method (the frame update): while the timer is below zero (or not a number: the x87 compare's
    /// C0), DoGameSequence runs until it answers 0; otherwise the timer runs down and the display refreshes
    /// when it passes zero. Then the panel's own Draw.
    pub fn update(&mut self, dt: f32, rand: &mut dyn FnMut() -> i32) -> Vec<Effect> {
        self.update_front(dt, rand, &mut |_| true)
    }

    /// `update` with in front of each step: the step runs only while the panel is the front one
    /// (`front` is asked with the effects the frame has made so far, so a window the previous step put up
    /// stops the next one).
    pub fn update_front(&mut self, dt: f32, rand: &mut dyn FnMut() -> i32, front: &mut dyn FnMut(&[Effect]) -> bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.timer < 0.0 || self.timer.is_nan() {
            while front(&fx) && self.step(rand, &mut fx) {}
        } else {
            self.timer -= dt;
            if self.timer < 0.0 {
                fx.push(Effect::Refresh);
            }
        }
        fx.push(Effect::PanelDraw(dt));
        fx
    }

    fn standing_ahead(&mut self) -> bool {
        // B stands, B's total is under A's, both under 20: A stands too.
        let b_stand = self.game.b.stand != 0;
        let tb = self.game.b.total();
        let ta = self.game.a.total();
        b_stand && tb < ta && tb > -1_000_000 && ta < 0x14 && tb < 0x14
    }

    /// DoGameSequence: one step; true when it should run again at once.
    pub fn step(&mut self, rand: &mut dyn FnMut() -> i32, fx: &mut Vec<Effect>) -> bool {
        let mut again = false;
        let mut state = self.state;
        loop {
            match state {
                0 => {
                    if self.starter == 0 {
                        self.state = 7;
                        self.starter = 1;
                    } else {
                        self.state = 1;
                        self.starter = 0;
                    }
                    return true;
                }
                1 => {
                    if self.game.a.stand == 0 {
                        fx.push(Effect::Lights(true));
                        fx.push(Effect::Sound("mgs_startturn"));
                        self.timer = 0.1;
                        self.state = 2;
                    } else {
                        self.state = 5;
                        again = true;
                    }
                    return again;
                }
                2 => {
                    let c = self.game.draw(rand);
                    self.game.a.add_to_board(c.kind, c.flag, c.value);
                    fx.push(Effect::Sound("mgs_drawmain"));
                    if self.flags & 2 == 0 {
                        self.flags |= 2;
                        fx.push(Effect::Tutorial(0x96e9));
                        fx.push(Effect::TutorialBeside(PLR_BOARD));
                    }
                    if self.game.a.stand != 0 {
                        self.timer = 0.4;
                    }
                    let ta = self.game.a.total();
                    if ta > 0x14 {
                        fx.push(Effect::Sound("mgs_warnbust"));
                    }
                    let b_stand = self.game.b.stand != 0;
                    let tb = self.game.b.total();
                    if b_stand && tb < ta && tb > -1_000_000 && ta < 0x14 && tb < 0x14 {
                        self.game.a.stand = 1;
                    }
                    self.state = 3;
                    fx.push(Effect::Refocus);
                    fx.push(Effect::Refresh);
                    return false;
                }
                3 => {
                    let b_stand = self.game.b.stand != 0;
                    let tb = self.game.b.total();
                    let ta = self.game.a.total();
                    if b_stand && tb < ta && tb > -1_000_000 && ta < 0x14 && tb < 0x14 {
                        self.game.a.stand = 1;
                    }
                    state = 4;
                    continue;
                }
                4 => {
                    if self.game.a.stand != 0 {
                        self.state = 5;
                        return true;
                    }
                    return false;
                }
                5 => {
                    let ta = self.game.a.total();
                    if ta < 0x15 {
                        if ta == 0x14 && self.flags & 0x10 == 0 {
                            self.flags |= 0x10;
                            fx.push(Effect::Tutorial(0x96f6));
                        }
                    } else {
                        fx.push(Effect::Tutorial(0x96f7));
                    }
                    if self.game.result() != 0 {
                        self.state = 8;
                        return true;
                    }
                    self.state = 6;
                    state = 6;
                    continue;
                }
                6 => {
                    if self.game.b.stand == 0 {
                        fx.push(Effect::Lights(false));
                        fx.push(Effect::Sound("mgs_startturn"));
                        self.timer = 0.1;
                        self.state = 7;
                        if self.flags & 4 == 0 {
                            self.flags |= 4;
                            fx.push(Effect::Tutorial(0x96f5));
                        }
                    } else {
                        self.state = 8;
                        again = true;
                    }
                    return again;
                }
                7 => {
                    let r = self.game.ai_step(self.game.ai_state, rand);
                    self.game.ai_state = r;
                    match r {
                        1 => {
                            fx.push(Effect::Sound("mgs_drawmain"));
                            if self.game.b.total() > 0x14 {
                                fx.push(Effect::Sound("mgs_warnbust"));
                            }
                        }
                        2 => {
                            fx.push(Effect::Flash(PLAY_ZONE, RED));
                            fx.push(Effect::Sound("mgs_playside"));
                        }
                        3 => fx.push(Effect::GuiSound(0)),
                        4 => {
                            fx.push(Effect::Flash(END_TURN, RED));
                            fx.push(Effect::GuiSound(0));
                        }
                        _ => {}
                    }
                    if r == 1 || r == 2 {
                        self.timer = 0.2;
                        if self.game.b.total() == 0x14 && self.flags & 0x10 == 0 {
                            self.flags |= 0x10;
                            fx.push(Effect::Tutorial(0x96f6));
                        }
                    }
                    if r != 0 {
                        fx.push(Effect::Refresh);
                        return false;
                    }
                    self.timer = 0.4;
                    self.state = 8;
                    state = 8;
                    continue;
                }
                8 => {
                    let r = self.game.result();
                    if r == 0 {
                        self.state = 1;
                    } else {
                        fx.push(Effect::AllowCancel(MsgBox::Own, false));
                        if r == 1 {
                            if self.game.a.board_len() == 9 {
                                fx.push(Effect::Achievement(0x20));
                            }
                            self.game.a.sets += 1;
                            if self.game.a.sets < 3 {
                                fx.push(Effect::Message(MsgBox::Own, 0x7e4e));
                                self.pending = Some("mgs_winset");
                            } else {
                                fx.push(Effect::Message(MsgBox::Own, 0x7e50));
                                self.pending = Some("mgs_winmatch");
                            }
                        } else if r == 2 {
                            self.game.b.sets += 1;
                            if self.game.b.sets < 3 {
                                fx.push(Effect::Message(MsgBox::Own, 0x7e4f));
                                self.pending = Some("mgs_loseset");
                            } else {
                                fx.push(Effect::Message(MsgBox::Own, 0x7e51));
                                self.pending = Some("mgs_losematch");
                            }
                        } else {
                            fx.push(Effect::Message(MsgBox::Own, 0x7e52));
                        }
                        self.state = 9;
                    }
                    fx.push(Effect::Refresh);
                    return false;
                }
                9 => {
                    if let Some(s) = self.pending.take() {
                        fx.push(Effect::Sound(s));
                    }
                    fx.push(Effect::BoxColours(MsgBox::Own));
                    fx.push(Effect::Callback(MsgBox::Own, SET_OVER));
                    fx.push(Effect::ShowMessage(MsgBox::Own));
                    self.state = 10;
                    fx.push(Effect::Refresh);
                    return false;
                }
                0xb => {
                    self.start_new_game(fx);
                    return false;
                }
                0xc => {
                    fx.push(Effect::RemovePending);
                    fx.push(Effect::Finish { won: self.game.b.sets < self.game.a.sets });
                    return false;
                }
                _ => return false,
            }
        }
    }

    /// : the set-over message closed.
    pub fn message_closed(&mut self, fx: &mut Vec<Effect>) {
        if self.game.a.sets < 3 && self.game.b.sets < 3 {
            fx.push(Effect::Tutorial(0x96f8));
            self.state = 0xb;
        } else {
            fx.push(Effect::Tutorial(0x96f9));
            self.state = 0xc;
        }
    }

    /// The forfeit question on the in-game GUI's message box, in the order of virtual method (`text_first`:
    /// the text before the colours) or of the Forfeit button.
    fn ask_forfeit(fx: &mut Vec<Effect>, text_first: bool) {
        fx.push(Effect::GuiSound(0));
        fx.push(Effect::InGameGui);
        fx.push(Effect::AllowCancel(MsgBox::InGame, true));
        fx.push(Effect::Callback(MsgBox::InGame, FORFEIT));
        if text_first {
            fx.push(Effect::Message(MsgBox::InGame, FORFEIT_STRREF));
            fx.push(Effect::BoxColours(MsgBox::InGame));
        } else {
            fx.push(Effect::BoxColours(MsgBox::InGame));
            fx.push(Effect::Message(MsgBox::InGame, FORFEIT_STRREF));
        }
        fx.push(Effect::ShowMessage(MsgBox::InGame));
    }

    /// CSWGuiPazaakGame::virtual method: a pressed back key (0x28) or 0x2e leaves a hand mode
    /// (SetHandEnabled(0)), or in mode 0 asks to forfeit; the panel's own handler after, whatever the event.
    pub fn input(&mut self, event: u32, down: u32, fx: &mut Vec<Effect>) {
        if down != 0 && (event == 0x28 || event == 0x2e) {
            if self.mode == 0 {
                Self::ask_forfeit(fx, true);
            } else {
                self.mode = 0;
                fx.push(Effect::HandEnabled(0));
            }
        }
        fx.push(Effect::PanelInput(event, down));
    }

    /// BTN_FORFEITGAME: the forfeit question.
    pub fn forfeit_button(&mut self, fx: &mut Vec<Effect>) {
        Self::ask_forfeit(fx, false);
    }

    /// the forfeit question's callback: with OK the panel
    /// goes and the game is lost.
    pub fn forfeit_answered(&mut self, ok: bool, fx: &mut Vec<Effect>) {
        fx.push(Effect::InGameGui);
        if ok {
            fx.push(Effect::RemovePending);
            fx.push(Effect::Finish { won: false });
        }
    }

    /// End Turn.
    pub fn end_turn(&mut self, pressed: bool, fx: &mut Vec<Effect>) {
        if pressed && self.game.a.stand == 0 && (self.state == 3 || self.state == 4) && self.mode == 0 {
            fx.push(Effect::Flash(END_TURN, CYAN));
            fx.push(Effect::GuiSound(0));
            if !self.tutorial || self.game.a.total() < 0x10 {
                self.state = 5;
                self.timer = 0.4;
                fx.push(Effect::Refresh);
            } else {
                fx.push(Effect::Tutorial(0x96f1));
            }
        }
    }

    /// Stand (`pressed` as End Turn's).
    pub fn stand(&mut self, pressed: bool, fx: &mut Vec<Effect>) {
        if pressed && self.game.a.stand == 0 && (self.state == 3 || self.state == 4) {
            fx.push(Effect::GuiSound(0));
            if !self.tutorial || self.game.a.total() > 0xd {
                self.game.a.stand = 1;
                self.state = 5;
                self.timer = 0.4;
                fx.push(Effect::Refresh);
            } else {
                fx.push(Effect::Tutorial(0x96f0));
            }
        }
    }

    /// (`mode` 1) and (`mode` 2), the two zones' handlers: when pressed (`pressed`
    /// as End Turn's), the hand mode and SetHandEnabled(1).
    pub fn zone_press(&mut self, mode: i32, pressed: bool, fx: &mut Vec<Effect>) {
        if pressed {
            self.mode = mode;
            fx.push(Effect::HandEnabled(1));
        }
    }

    /// : the player plays hand card `slot`. Returns whether it was played.
    pub fn play_card(&mut self, slot: i32, fx: &mut Vec<Effect>) -> bool {
        if !(self.state == 3 && (0..4).contains(&slot) && self.game.hand_filled(slot as usize)) {
            return false;
        }
        fx.push(Effect::Flash(PLAY_ZONE, CYAN));
        if self.tutorial && self.game.a.total() < 0xd {
            self.selected = slot;
            fx.push(Effect::GuiSound(0));
            fx.push(Effect::Tutorial(0x96f2));
            return false;
        }
        self.game.play_hand_card(slot as usize);
        if self.standing_ahead() {
            self.game.a.stand = 1;
        }
        fx.push(Effect::Sound("mgs_playside"));
        self.state = 4;
        self.timer = 0.4;
        fx.push(Effect::Unselect(slot));
        fx.push(Effect::Refresh);
        fx.push(Effect::FocusLinks);
        true
    }

    pub fn hand_click(&mut self, id: i32, fx: &mut Vec<Effect>) {
        self.play_card(id, fx);
        self.mode = 0;
        fx.push(Effect::HandEnabled(0));
    }

    /// the 0x1f9 event on a hand card: in state 3 the card (its id) played.
    pub fn hand_event_1f9(&mut self, control: Option<i32>, fx: &mut Vec<Effect>) {
        if let Some(id) = control
            && self.state == 3
        {
            self.play_card(id, fx);
        }
    }

    /// : the sign of the hand card that is the active control (none, or not the hand card its
    /// id names: nothing) flips when it has one: the flip zone's flash, the flag, the sound, a refresh.
    pub fn toggle_active(&mut self, active: Option<HandControl>, fx: &mut Vec<Effect>) {
        if let Some(c) = active
            && (0..4).contains(&c.id)
            && c.is_card
        {
            self.toggle_sign(c.id as usize, fx);
        }
    }

    /// work on hand slot `slot`.
    pub fn toggle_sign(&mut self, slot: usize, fx: &mut Vec<Effect>) {
        if self.game.a.hand[slot].has_sign() {
            fx.push(Effect::Flash(FLIP_ZONE, CYAN));
            let c = &mut self.game.a.hand[slot];
            c.flag = i32::from(c.flag == 0);
            fx.push(Effect::GuiSound(0));
            fx.push(Effect::Refresh);
        }
    }

    /// : the value changer that is the active control (as [`Sequence::toggle_active`] reads it)
    /// cycles its value.
    pub fn cycle_active(&mut self, active: Option<HandControl>, fx: &mut Vec<Effect>) {
        if let Some(c) = active
            && (0..4).contains(&c.id)
            && c.is_card
        {
            self.cycle_value(c.id as usize, fx);
        }
    }

    /// work on hand slot `slot`: the value changer's value (2 after 0 or 1, else 1).
    pub fn cycle_value(&mut self, slot: usize, fx: &mut Vec<Effect>) {
        let c = &mut self.game.a.hand[slot];
        if c.kind == 0x16 {
            c.value = if c.value == 1 || c.value == 0 { 2 } else { 1 };
            fx.push(Effect::GuiSound(0));
            fx.push(Effect::Refresh);
        }
    }

    /// the sign key (0x44) on a hand card: the card made the active control for
    /// (and put back after).
    pub fn sign_key(&mut self, control: Option<HandControl>, fx: &mut Vec<Effect>) {
        if control.is_some() {
            self.toggle_active(control, fx);
        }
    }

    /// BTN_FLIPn (its id n): the control at `this + 0x2f2c + n * 0x334` (`card`: its own id
    /// and whether it is the hand card that id names; hand card n with id n on a screen the constructor made)
    /// made the active control for.
    pub fn flip_button(&mut self, card: HandControl, fx: &mut Vec<Effect>) {
        self.toggle_active(Some(card), fx);
    }

    pub fn change_button(&mut self, card: HandControl, fx: &mut Vec<Effect>) {
        self.cycle_active(Some(card), fx);
    }

    /// a hand card (`dragged`) dropped: onto the flip zone it is active control
    /// (whatever the state); in state 3, onto the play zone or one of the player's board cards, it is
    /// played (its id).
    pub fn hand_drop(&mut self, dragged: HandControl, onto: Onto, fx: &mut Vec<Effect>) {
        match onto {
            Onto::Nothing => {}
            Onto::FlipZone => self.toggle_active(Some(dragged), fx),
            Onto::PlayZone | Onto::Board if self.state == 3 => {
                self.play_card(dragged.id, fx);
            }
            _ => {}
        }
    }
}
