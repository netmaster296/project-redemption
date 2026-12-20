/// Strrefs of the buttons' texts.
pub const CONTINUE: u32 = 0x96df;
pub const BACK: u32 = 0x96e0;
pub const CANCEL: u32 = 0x96e2;
pub const OK: u32 = 0x62c;
/// The panel flag bits RemovePanel's pending state uses (bits 8 and 9) and the one it clears (7).
pub const REMOVE_BITS: u32 = 0x300;
pub const BIT_7: u32 = 0x80;

/// What a call asks the screen for, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The panel taken down (it was pending removal): its flags cleared, RemovePanel.
    RemovePanel,
    /// CSWGuiMessageBox::SetAllowCancel.
    AllowCancel(bool),
    ConfirmText(u32),
    CancelText(u32),
    /// The page's text (the virtual at 0x70).
    ShowText(u32),
    /// AddPanel(panel, layer, modal).
    AddPanel { layer: u32, modal: bool },
    /// PlayGuiSound.
    GuiSound(u32),
    /// The box placed against its anchor (`place_beside` / `place_above`).
    Place(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tutorial {
    pub pages: Vec<u32>,
    /// : the page shown.
    pub page: i32,
    /// : tutorials are on.
    pub enabled: bool,
    /// : the control the box sits against (0: none).
    pub anchor: u32,
    /// The panel is up with a removal pending (the flags' bits 8-9).
    pub pending_removal: bool,
}

/// The constructor.
pub fn tutorial() -> (Tutorial, Vec<Effect>) {
    (Tutorial { pages: Vec::new(), page: 0, enabled: true, anchor: 0, pending_removal: false }, vec![Effect::AllowCancel(false)])
}

impl Tutorial {
    /// CSWGuiTutorial::ShowHelp(text, a, b).
    pub fn show_help(&mut self, text: u32, a: i32, b: u32) -> Vec<Effect> {
        self.pages.clear();
        self.page = 0;
        self.anchor = 0;
        let mut fx = Vec::new();
        if self.pending_removal {
            self.pending_removal = false;
            fx.push(Effect::RemovePanel);
        }
        if !self.enabled {
            return fx;
        }
        self.pages.push(text);
        if a == -1 && b == CANCEL {
            fx.push(Effect::AllowCancel(false));
            fx.push(Effect::ConfirmText(CONTINUE));
        } else {
            fx.push(Effect::AllowCancel(true));
            fx.push(Effect::ConfirmText(a as u32));
            fx.push(Effect::CancelText(b));
        }
        fx.push(Effect::ShowText(text));
        fx.push(Effect::AddPanel { layer: 1, modal: true });
        fx
    }

    /// CSWGuiTutorial::ShowMultipleHelp(texts).
    pub fn show_multiple_help(&mut self, texts: &[u32]) -> Vec<Effect> {
        if !self.enabled || texts.is_empty() {
            return Vec::new();
        }
        let mut fx = self.show_help(texts[0], -1, CANCEL);
        self.pages.extend_from_slice(&texts[1..]);
        fx.push(Effect::CancelText(BACK));
        fx
    }

    /// : the shown page's text (0 past the list).
    pub fn current(&self) -> u32 {
        usize::try_from(self.page).ok().and_then(|i| self.pages.get(i)).copied().unwrap_or(0)
    }

    fn shown(&self) -> Vec<Effect> {
        let mut fx = vec![Effect::ShowText(self.current())];
        if self.anchor != 0 {
            fx.push(Effect::Place(self.anchor));
        }
        fx
    }

    /// virtual method for an event and its flag: Some(effects) when the window took it, None when the
    /// message box's own handler does.
    pub fn input(&mut self, event: u32, pressed: bool) -> Option<Vec<Effect>> {
        if !pressed {
            return None;
        }
        match event {
            0x27 | 0x1f6 if self.page < self.pages.len() as i32 - 1 => {
                self.page += 1;
                let mut fx = vec![Effect::GuiSound(0), Effect::AllowCancel(true)];
                fx.extend(self.shown());
                Some(fx)
            }
            0x28 | 0x2e | 0x1f7 if self.page > 0 => {
                self.page -= 1;
                let mut fx = vec![Effect::GuiSound(0)];
                if self.page == 0 {
                    fx.push(Effect::AllowCancel(false));
                }
                fx.extend(self.shown());
                Some(fx)
            }
            _ => None,
        }
    }

    /// : the box is against `anchor`, which stays its anchor.
    pub fn anchor_to(&mut self, anchor: u32) {
        self.anchor = anchor;
    }
}

/// The extent a control has in the screen: its own, moved by its parent panel's offset when it has
/// a parent that asks for one (the left and top added).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// : the box (`width` x `height`) to the right of the control, its middle on the
/// control's: left = control.left + control.width (+ the panel offset's left), top =
/// control.top + control.height / 2 (+ the offset's top) - height / 2. `offset` is the parent's
/// extent origin when the control has a parent whose virtual 0x28 answers true.
pub fn place_beside(control: Rect, offset: Option<Rect>, width: i32, height: i32) -> Rect {
    let mut x = control.left + control.width;
    let mut y = control.height / 2 + control.top;
    if let Some(o) = offset {
        x += o.left;
        y += o.top;
    }
    Rect { left: x, top: y - height / 2, width, height }
}

/// : the box above the control, its left on the control's and its bottom on the
/// control's top.
pub fn place_above(control: Rect, offset: Option<Rect>, width: i32, height: i32) -> Rect {
    let mut x = control.left;
    let mut y = control.top;
    if let Some(o) = offset {
        x += o.left;
        y += o.top;
    }
    Rect { left: x, top: y - height, width, height }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TutorialBox {
    pub ids: [u32; 2],
    pub words: [u32; 2],
    pub byte_10: u8,
    pub byte_11: u8,
    pub font: &'static str,
    pub panel_60: u32,
}

pub fn tutorial_box() -> TutorialBox {
    TutorialBox { ids: [0x7f00_0000; 2], words: [0, 0], byte_10: 0xff, byte_11: 0, font: "fnt_d16x16", panel_60: 0xf }
}

/// CSWGuiTutorialBox::virtual method: for a press of 0x27, 0x28, 0x2d, 0x2e or 0x1f6 the
/// page reader runs and, when it answers a row's page (non-zero), takes the event
/// else the message box's handler gets it. Returns whether the box swallowed the event.
pub fn box_takes(event: u32, pressed: bool, page_reader: impl FnOnce() -> u32) -> bool {
    if !pressed {
        return false;
    }
    let listed = matches!(event, 0x27 | 0x28 | 0x2d | 0x2e | 0x1f6);
    listed && page_reader() != 0
}

// The tutorial box's kinds, its page reader and its callbacks

/// tutorial.2da as the box reads it (CSWRules table : C2DA::GetINTEntry and
/// GetCExoStringEntry by row and column name; None when the cell is not there).
pub trait Tutorial2da {
    fn int(&self, row: u8, column: &str) -> Option<i32>;
    fn string(&self, row: u8, column: &str) -> Option<String>;
}

/// : the row has a `Message_PC0` entry, so there is a message to show. the engine
/// answers `local_15 == 0` where local_15 = 1 - (GetINTEntry!= 0).
pub fn row_has_message(table: &dyn Tutorial2da, row: u8) -> bool {
    table.int(row, "Message_PC0").is_some()
}

/// The column a page is read from: `Format("Message_PC%i", page)`.
pub fn message_column(page: u8) -> String {
    format!("Message_PC{page}")
}

/// The fourteen Icon names the page reader leaves alone (CompareNoCase answers 1 for equal): the
/// controller buttons, down to. Any other name is set as the box's icon.
pub const BUTTON_ICONS: [&str; 14] = ["WHITEBUTTON", "STARTBUTTON", "XBUTTON", "YBUTTON", "Abutton", "Backbutton", "Bbutton", "Blbutton", "Whbutton", "Xbutton", "Ybutton", "uibut_Start", "uibut_X", "uibut_Y"];

/// The callbacks sets by kind (CSWGuiMessageBox::SetCallback(box, fn, 0)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callback {
    /// kind 0: a feat attack.
    FeatAttack,
    /// kind 1: a grenade or other item thrown at a target.
    Grenade,
    /// kind 2: an item used.
    UseItem,
    /// kinds 3 and 4: a power cast.
    Cast,
    /// every other kind: the pause let go and nothing else.
    Release,
    /// kinds 0x1d and 0x1e: the pause let go, the in-game GUI fetched and left alone.
    ReleaseHud,
    DrawWeapons,
    RemoveLastAction,
    /// kind 0x21: a placeable or a door used.
    UseObject,
    /// kind 0x22: an attack.
    Attack,
    ReturnToEbonHawk,
}

/// switch.
pub fn callback_for(kind: u8) -> Callback {
    match kind {
        0 => Callback::FeatAttack,
        1 => Callback::Grenade,
        2 => Callback::UseItem,
        3 | 4 => Callback::Cast,
        0x1d | 0x1e => Callback::ReleaseHud,
        0x1f => Callback::DrawWeapons,
        0x20 => Callback::RemoveLastAction,
        0x21 => Callback::UseObject,
        0x22 => Callback::Attack,
        0x27 => Callback::ReturnToEbonHawk,
        _ => Callback::Release,
    }
}

/// What a callback asks the client to do after the pause is let go; the ids are game object ids as
/// the box holds them. An object that is not there ends the callback quietly, as
/// the game's null test does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// : the 6/2 attack message with the feat, and the creature's
    /// combat mode on.
    FeatAttack { creature: u32, feat: u16 },
    /// : combat mode on when the target is there, then.
    Grenade { user: u32, word: u32, target: u32 },
    /// : the 6/9 use-item message at the creature's place.
    UseItem { creature: u32, item: u32 },
    /// : the 6/0x12 cast at the creature.
    Cast { creature: u32, spell: u32, class: u8 },
    /// on the placeable.
    UsePlaceable { creature: u32, placeable: u32 },
    /// on the door.
    UseDoor { creature: u32, door: u32 },
    /// on the target creature.
    Attack { attacker: u32, target: u32 },
    /// : the player's weapons drawn.
    DrawWeapons,
    /// on the HUD.
    RemoveLastAction,
    /// on the map screen the in-game GUI answers for 6.
    ReturnToEbonHawk,
}

/// What the box's calls ask of the screen and the client, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoxEffect {
    /// The OK button's text (the virtual at 0x78).
    ConfirmText(u32),
    /// (CResRef(Icon)): the icon image.
    Icon(String),
    /// CSWGuiMessageBox::SetAllowCancel.
    AllowCancel(bool),
    /// The text shown (the virtual at 0x70).
    ShowText(u32),
    /// CSWGuiMessageBox::SetCallback(box, callback, 0).
    SetCallback(Callback),
    /// CClientExoApp::SetPausedByCombat(on, 2, 0).
    PausedByCombat(bool),
    Act(Act),
}

/// The client facts the box reads: GetPausedByCombat, and which object ids are creatures,
/// placeables and doors there.
pub trait BoxWorld {
    fn paused_by_combat(&self) -> u32;
    fn creature(&self, id: u32) -> bool;
    fn placeable(&self, id: u32) -> bool;
    fn door(&self, id: u32) -> bool;
}

impl TutorialBox {
    /// The kind the box was set to and the page the reader is on.
    pub fn kind(&self) -> u8 {
        self.byte_10
    }

    pub fn page(&self) -> u8 {
        self.byte_11
    }

    /// : the ids and the word the callback acts on.
    pub fn set_up(&mut self, a: u32, b: u32, c: u32) {
        self.ids = [a, b];
        self.words[0] = c;
    }

    /// : the next page. The page counter goes up whether or not the row has the cell; a
    /// cell there sets the OK text (0x96df "Continue" while a further page's cell exists, else 0x62c
    /// "OK"), the icon (unless it names a controller button), no cancel, and shows the text. Answers
    /// the page's strref, 0 for none.
    pub fn read_page(&mut self, table: &dyn Tutorial2da, fx: &mut Vec<BoxEffect>) -> u32 {
        let row = self.byte_10;
        let page = self.byte_11;
        self.byte_11 = page.wrapping_add(1);
        let Some(text) = table.int(row, &message_column(page)) else { return 0 };
        let more = table.int(row, &message_column(self.byte_11)).is_some();
        fx.push(BoxEffect::ConfirmText(if more { CONTINUE } else { OK }));
        if let Some(icon) = table.string(row, "Icon").filter(|icon| !BUTTON_ICONS.iter().any(|b| b.eq_ignore_ascii_case(icon))) {
            fx.push(BoxEffect::Icon(icon));
        }
        fx.push(BoxEffect::AllowCancel(false));
        fx.push(BoxEffect::ShowText(text as u32));
        text as u32
    }

    /// : the kind kept, the page back to 0, the first page read; when the row has
    /// no page the answer is false and no callback is set, else the callback of the kind is.
    pub fn set_kind(&mut self, kind: u8, table: &dyn Tutorial2da, fx: &mut Vec<BoxEffect>) -> bool {
        self.byte_10 = kind;
        self.byte_11 = 0;
        if self.read_page(table, fx) == 0 {
            return false;
        }
        fx.push(BoxEffect::SetCallback(callback_for(kind)));
        true
    }

    /// virtual method: a press of the accept or page keys reads the next page, and the
    /// event is swallowed when there was one (`box_takes`).
    pub fn key(&mut self, event: u32, pressed: bool, table: &dyn Tutorial2da, fx: &mut Vec<BoxEffect>) -> bool {
        box_takes(event, pressed, || self.read_page(table, fx))
    }

    /// from virtual method once the panel is added: keeps GetPausedByCombat and
    /// pauses by combat (2) when it was not.
    pub fn added(&mut self, world: &dyn BoxWorld, fx: &mut Vec<BoxEffect>) {
        self.words[1] = world.paused_by_combat();
        if self.words[1] == 0 {
            fx.push(BoxEffect::PausedByCombat(true));
        }
    }

    /// : lets the pause go when this box set it; the kept value cleared.
    pub fn release(&mut self, fx: &mut Vec<BoxEffect>) {
        if self.words[1] == 0 {
            fx.push(BoxEffect::PausedByCombat(false));
        }
        self.words[1] = 0;
    }

    /// The OK button's callback: what the game's function does, in its order (the creature looked up
    /// first, the pause let go, then the act when the objects are there).
    pub fn run_callback(&mut self, callback: Callback, world: &dyn BoxWorld, fx: &mut Vec<BoxEffect>) {
        let [id0, id1] = self.ids;
        let word = self.words[0];
        let creature = world.creature(id0);
        match callback {
            Callback::Release | Callback::ReleaseHud => self.release(fx),
            Callback::FeatAttack => {
                self.release(fx);
                if creature {
                    fx.push(BoxEffect::Act(Act::FeatAttack { creature: id0, feat: word as u16 }));
                }
            }
            Callback::Grenade => {
                let target = world.creature(id1);
                self.release(fx);
                if creature {
                    fx.push(BoxEffect::Act(Act::Grenade { user: id0, word, target: if target { id1 } else { 0 } }));
                }
            }
            Callback::UseItem => {
                self.release(fx);
                if creature || world.door(id0) || world.placeable(id0) {
                    fx.push(BoxEffect::Act(Act::UseItem { creature: id0, item: id1 }));
                }
            }
            Callback::Cast => {
                self.release(fx);
                if creature {
                    fx.push(BoxEffect::Act(Act::Cast { creature: id0, spell: word, class: id1 as u8 }));
                }
            }
            Callback::DrawWeapons => {
                self.release(fx);
                fx.push(BoxEffect::Act(Act::DrawWeapons));
            }
            Callback::RemoveLastAction => {
                self.release(fx);
                fx.push(BoxEffect::Act(Act::RemoveLastAction));
            }
            Callback::ReturnToEbonHawk => {
                self.release(fx);
                fx.push(BoxEffect::Act(Act::ReturnToEbonHawk));
            }
            Callback::UseObject => {
                self.release(fx);
                if creature {
                    // A word of 0 is a placeable, anything else a door.
                    if word == 0 {
                        if world.placeable(id1) {
                            fx.push(BoxEffect::Act(Act::UsePlaceable { creature: id0, placeable: id1 }));
                        }
                    } else if world.door(id1) {
                        fx.push(BoxEffect::Act(Act::UseDoor { creature: id0, door: id1 }));
                    }
                }
            }
            Callback::Attack => {
                self.release(fx);
                if creature && world.creature(id1) {
                    fx.push(BoxEffect::Act(Act::Attack { attacker: id0, target: id1 }));
                }
            }
        }
    }
}

/// The client messages three of the acts send (input.rs's frames over tsl-net's senders)
/// `position` is the creature's place for the item use.
pub fn act_frame(act: &Act, position: [f32; 3]) -> Option<Vec<u8>> {
    match *act {
        Act::FeatAttack { creature, feat } => Some(tsl_render::input::attack_frame(creature, feat)),
        Act::UseItem { item, .. } => Some(tsl_render::input::use_item_frame(item, 0x7f00_0000, position)),
        Act::Cast { creature, spell, class } => Some(tsl_render::input::cast_frame(spell, class, creature)),
        _ => None,
    }
}

// The Pazaak tutorial's step machine and the help windows' buttons

pub fn help_buttons(id: u32) -> (i32, u32) {
    tsl_pazaak::sequence::help_buttons(id)
}

/// What the step machine asks of the screen, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// CSWGuiTutorial::ShowMultipleHelp(pages), then against the control at this offset in the screen.
    Help { pages: Vec<u32>, anchor: u32 },
    /// RefreshDisplay.
    Refresh,
    /// CExoSound::PlayOneShotSound.
    Sound(&'static str),
    /// the focus links.
    FocusLinks,
    /// The game panel's flags: bit 7 cleared, bits 8-9 set to 2 (RemovePanel pending).
    RemovePending,
    /// The client call internal names DoHillClimbing: the game is over (won = the opponent's sets < the player's).
    Finish { won: bool },
}

/// : the Tutorial's window was closed with `ok` (the message box's bit 0: the confirm
/// button; the cancel button clears it) on the page `last`.
/// Moves the game on as the engine does and answers what to show and refresh.
pub fn step(seq: &mut tsl_pazaak::Sequence, last: u32, ok: bool) -> Vec<Step> {
    use tsl_render::pazaak_display::at;
    let mut out = Vec::new();
    if !ok {
        // A set over (0x96f8) or the match (0x96f9) declined: on to DoGameSequence's end (state 0xc).
        if last == 0x96f8 || last == 0x96f9 {
            seq.state = 0xc;
        }
        return out;
    }
    match last {
        0x96e9 => out.push(Step::Help { pages: vec![0x96ea, 0x96eb, 0x96ec, 0x96f3, 0x96f4], anchor: at::HAND }),
        0x96ec | 0x96f4 => out.push(Step::Help { pages: vec![0x96ed, 0x96ee, 0x96ef], anchor: at::END_TURN }),
        0x96f0 => {
            seq.game.a.stand = 1;
            seq.state = 5;
            seq.timer = f32::from_bits(0x3ecc_cccd);
            out.push(Step::Refresh);
        }
        0x96f1 => {
            seq.state = 5;
            seq.timer = f32::from_bits(0x3ecc_cccd);
            out.push(Step::Refresh);
        }
        0x96f2 => {
            if seq.selected >= 0 {
                seq.game.play_hand_card(seq.selected as usize);
            }
            seq.selected = -1;
            out.push(Step::Sound("mgs_playside"));
            seq.state = 4;
            out.push(Step::Refresh);
            out.push(Step::FocusLinks);
        }
        0x96f9 => {
            out.push(Step::RemovePending);
            out.push(Step::Finish { won: seq.game.b.sets < seq.game.a.sets });
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// : tutorials on, (-1, 0x96e2): no cancel button, the confirm text "Continue", the
    /// text shown, the panel added at layer 1, modal; the pages, page and anchor were reset first.
    #[test]
    fn show_help_with_the_default_buttons() {
        let (mut t, ctor) = tutorial();
        assert_eq!(ctor, [Effect::AllowCancel(false)]);
        t.anchor = 9;
        t.page = 3;
        t.pages = vec![1, 2];
        let fx = t.show_help(100, -1, CANCEL);
        assert_eq!(fx, [Effect::AllowCancel(false), Effect::ConfirmText(CONTINUE), Effect::ShowText(100), Effect::AddPanel { layer: 1, modal: true }]);
        assert_eq!((t.pages.clone(), t.page, t.anchor), (vec![100], 0, 0));
    }

    /// : other texts: the cancel button allowed, the confirm and cancel texts the arguments'.
    #[test]
    fn show_help_with_its_own_buttons() {
        let (mut t, _) = tutorial();
        let fx = t.show_help(100, 0x62c, 0x1234);
        assert_eq!(fx[..3], [Effect::AllowCancel(true), Effect::ConfirmText(0x62c), Effect::CancelText(0x1234)]);
        // (-1, other) is not the default pair.
        assert_eq!(t.show_help(1, -1, 5)[0], Effect::AllowCancel(true));
    }

    /// : a panel pending removal is taken down first; tutorials off ends there
    /// (nothing shown); ShowMultipleHelp checks first.
    #[test]
    fn a_pending_panel_goes_and_tutorials_off_show_nothing() {
        let (mut t, _) = tutorial();
        t.pending_removal = true;
        t.enabled = false;
        assert_eq!(t.show_help(1, -1, CANCEL), [Effect::RemovePanel]);
        assert!(!t.pending_removal && t.pages.is_empty());
        assert!(t.show_multiple_help(&[1, 2]).is_empty());
    }

    /// : the first text through ShowHelp, the rest appended, the cancel button's text "Back".
    #[test]
    fn show_multiple_help_keeps_the_pages_and_names_the_back_button() {
        let (mut t, _) = tutorial();
        let fx = t.show_multiple_help(&[10, 11, 12]);
        assert_eq!(fx.last(), Some(&Effect::CancelText(BACK)));
        assert!(fx.contains(&Effect::ShowText(10)));
        assert_eq!(t.pages, [10, 11, 12]);
        assert_eq!(t.current(), 10);
    }

    /// : the next keys step on while a page follows (with the sound, cancel allowed, the
    /// text shown), the back keys step back (cancel off on page 0); at the ends the box's own.
    #[test]
    fn the_page_keys() {
        let (mut t, _) = tutorial();
        t.show_multiple_help(&[10, 11, 12]);
        assert_eq!(t.input(0x27, true), Some(vec![Effect::GuiSound(0), Effect::AllowCancel(true), Effect::ShowText(11)]));
        assert_eq!(t.input(0x1f6, true).unwrap().last(), Some(&Effect::ShowText(12)));
        // The last page: the accept key is the message box's (it closes).
        assert_eq!(t.input(0x27, true), None);
        assert_eq!(t.input(0x28, true), Some(vec![Effect::GuiSound(0), Effect::ShowText(11)]));
        assert_eq!(t.input(0x1f7, true), Some(vec![Effect::GuiSound(0), Effect::AllowCancel(false), Effect::ShowText(10)]));
        // The first page: back is the box's.
        assert_eq!(t.input(0x2e, true), None);
        // Not a press, or another event.
        assert_eq!(t.input(0x27, false), None);
        assert_eq!(t.input(0x31, true), None);
    }

    /// An anchored box is placed again after each step.
    #[test]
    fn a_step_places_the_box_again_at_its_anchor() {
        let (mut t, _) = tutorial();
        t.show_multiple_help(&[1, 2]);
        t.anchor_to(77);
        assert_eq!(t.input(0x27, true).unwrap().last(), Some(&Effect::Place(77)));
        assert_eq!(t.current(), 2);
        t.page = 9;
        assert_eq!(t.current(), 0);
    }

    /// and : the box's own width and height kept, the origin from the control.
    #[test]
    fn placement_against_a_control() {
        let c = Rect { left: 100, top: 200, width: 50, height: 30 };
        assert_eq!(place_beside(c, None, 300, 80), Rect { left: 150, top: 175, width: 300, height: 80 });
        let o = Rect { left: 10, top: 20, width: 640, height: 480 };
        assert_eq!(place_beside(c, Some(o), 300, 80), Rect { left: 160, top: 195, width: 300, height: 80 });
        assert_eq!(place_above(c, None, 300, 80), Rect { left: 100, top: 120, width: 300, height: 80 });
        assert_eq!(place_above(c, Some(o), 300, 80), Rect { left: 110, top: 140, width: 300, height: 80 });
    }

    /// : the invalid ids, the zeros, 0xff, the font and the panel's 0xf.
    #[test]
    fn the_tutorial_boxs_constructor() {
        let b = tutorial_box();
        assert_eq!((b.ids, b.words, b.byte_10, b.byte_11, b.font, b.panel_60), ([0x7f00_0000; 2], [0, 0], 0xff, 0, "fnt_d16x16", 0xf));
    }

    /// : the reader only runs for a press of the listed events, and a row's page (non-zero)
    /// is swallowed.
    #[test]
    fn the_tutorial_box_hands_its_events_to_the_page_reader() {
        for e in [0x27, 0x28, 0x2d, 0x2e, 0x1f6] {
            assert!(box_takes(e, true, || 5));
            assert!(!box_takes(e, true, || 0));
            assert!(!box_takes(e, false, || panic!("not read without a press")));
        }
        for e in [0x1f7, 0x29, 0x2f, 0x31] {
            assert!(!box_takes(e, true, || panic!("not read for {e:#x}")));
        }
    }


    /// A tutorial.2da of rows with their cells.
    #[derive(Default)]
    struct Table(Vec<(u8, &'static str, i32)>, Vec<(u8, &'static str, &'static str)>);

    impl Tutorial2da for Table {
        fn int(&self, row: u8, column: &str) -> Option<i32> {
            self.0.iter().find(|(r, c, _)| *r == row && *c == column).map(|t| t.2)
        }
        fn string(&self, row: u8, column: &str) -> Option<String> {
            self.1.iter().find(|(r, c, _)| *r == row && *c == column).map(|t| t.2.to_string())
        }
    }

    #[derive(Default)]
    struct World {
        paused: u32,
        creatures: Vec<u32>,
        placeables: Vec<u32>,
        doors: Vec<u32>,
    }

    impl BoxWorld for World {
        fn paused_by_combat(&self) -> u32 {
            self.paused
        }
        fn creature(&self, id: u32) -> bool {
            self.creatures.contains(&id)
        }
        fn placeable(&self, id: u32) -> bool {
            self.placeables.contains(&id)
        }
        fn door(&self, id: u32) -> bool {
            self.doors.contains(&id)
        }
    }

    /// : a row is wanted when Message_PC0 is in it.
    #[test]
    fn a_row_with_a_first_message_is_wanted() {
        let t = Table(vec![(3, "Message_PC0", 77), (4, "Message_PC1", 9)], vec![]);
        assert!(row_has_message(&t, 3));
        assert!(!row_has_message(&t, 4));
        assert!(!row_has_message(&t, 5));
    }

    /// switch: 0, 1, 2, 3 and 4, 0x1d and 0x1e, 0x1f, 0x20, 0x21, 0x22 and 0x27 have their own
    /// callbacks; every other byte (the default arm) gets.
    #[test]
    fn the_kinds_pick_their_callbacks() {
        use Callback::*;
        let want = [(0, FeatAttack), (1, Grenade), (2, UseItem), (3, Cast), (4, Cast), (0x1d, ReleaseHud), (0x1e, ReleaseHud), (0x1f, DrawWeapons), (0x20, RemoveLastAction), (0x21, UseObject), (0x22, Attack), (0x27, ReturnToEbonHawk)];
        for (kind, callback) in want {
            assert_eq!(callback_for(kind), callback, "kind {kind:#x}");
        }
        for kind in (5u8..0x1d).chain(0x23..0x27).chain(0x28..=0xff) {
            assert_eq!(callback_for(kind), Release, "kind {kind:#x}");
        }
    }

    /// : the page counter goes up on every read, the OK text is 0x96df while the next
    /// page's cell exists, else 0x62c; no cancel; the text shown; the icon set unless it names one of the
    /// fourteen controller buttons (CompareNoCase answers 1 for equal, and `jne` skips the icon).
    #[test]
    fn the_page_reader_walks_the_rows_pages() {
        let t = Table(vec![(5, "Message_PC0", 100), (5, "Message_PC1", 101)], vec![(5, "Icon", "uibut_hint")]);
        let mut b = tutorial_box();
        let mut fx = Vec::new();
        assert!(b.set_kind(5, &t, &mut fx));
        assert_eq!(fx, [BoxEffect::ConfirmText(CONTINUE), BoxEffect::Icon("uibut_hint".into()), BoxEffect::AllowCancel(false), BoxEffect::ShowText(100), BoxEffect::SetCallback(Callback::Release)]);
        assert_eq!((b.kind(), b.page()), (5, 1));
        // The accept key reads the second page, the last one: OK.
        let mut fx = Vec::new();
        assert!(b.key(0x27, true, &t, &mut fx));
        assert_eq!(fx, [BoxEffect::ConfirmText(OK), BoxEffect::Icon("uibut_hint".into()), BoxEffect::AllowCancel(false), BoxEffect::ShowText(101)]);
        // Past the last page the reader answers 0 and the key is the message box's, but the counter went up.
        let mut fx = Vec::new();
        assert!(!b.key(0x27, true, &t, &mut fx));
        assert!(fx.is_empty());
        assert_eq!(b.page(), 3);
        // Other keys and releases do not read at all.
        assert!(!b.key(0x31, true, &t, &mut fx) && !b.key(0x27, false, &t, &mut fx));
        assert_eq!(b.page(), 3);
    }

    /// The icon of a controller button is left out, in any case; a row without an Icon cell sets none.
    #[test]
    fn a_button_icon_is_not_set() {
        for name in BUTTON_ICONS.iter().copied().chain(["xbutton", "UIBUT_START", "whitebutton"]) {
            let t = Table(vec![(1, "Message_PC0", 7)], vec![(1, "Icon", Box::leak(name.to_string().into_boxed_str()))]);
            let mut b = tutorial_box();
            let mut fx = Vec::new();
            assert!(b.set_kind(1, &t, &mut fx));
            assert!(!fx.iter().any(|e| matches!(e, BoxEffect::Icon(_))), "{name}");
        }
        let t = Table(vec![(1, "Message_PC0", 7)], vec![]);
        let mut fx = Vec::new();
        assert!(tutorial_box().set_kind(1, &t, &mut fx));
        assert_eq!(fx, [BoxEffect::ConfirmText(OK), BoxEffect::AllowCancel(false), BoxEffect::ShowText(7), BoxEffect::SetCallback(Callback::Grenade)]);
    }

    /// : a row without a first page answers 0, sets no callback and shows nothing, but the kind
    /// and the counter are kept (the counter at 1 after the failed read).
    #[test]
    fn a_kind_without_a_page_sets_nothing() {
        let t = Table::default();
        let mut b = tutorial_box();
        let mut fx = Vec::new();
        assert!(!b.set_kind(0x21, &t, &mut fx));
        assert!(fx.is_empty());
        assert_eq!((b.kind(), b.page()), (0x21, 1));
    }

    /// and : the pause by combat is taken when none was on (the kept word 0) and
    /// let go again only then; the kept word cleared either way.
    #[test]
    fn the_pause_is_kept_and_let_go() {
        let mut b = tutorial_box();
        let mut fx = Vec::new();
        b.added(&World { paused: 0, ..Default::default() }, &mut fx);
        assert_eq!(fx, [BoxEffect::PausedByCombat(true)]);
        let mut fx = Vec::new();
        b.release(&mut fx);
        assert_eq!(fx, [BoxEffect::PausedByCombat(false)]);
        // Another pause was on: the box keeps its value, takes none and lets none go.
        let mut fx = Vec::new();
        b.added(&World { paused: 1, ..Default::default() }, &mut fx);
        assert!(fx.is_empty());
        assert_eq!(b.words[1], 1);
        b.release(&mut fx);
        assert!(fx.is_empty());
        assert_eq!(b.words[1], 0);
    }

    /// : the two ids and the word.
    #[test]
    fn the_setup_keeps_what_the_callback_acts_on() {
        let mut b = tutorial_box();
        b.set_up(11, 22, 33);
        assert_eq!((b.ids, b.words[0]), ([11, 22], 33));
    }

    fn run(kind: Callback, ids: (u32, u32), word: u32, w: &World) -> Vec<BoxEffect> {
        let mut b = tutorial_box();
        b.set_up(ids.0, ids.1, word);
        let mut fx = Vec::new();
        b.run_callback(kind, w, &mut fx);
        fx
    }

    /// : each callback lets the pause go (the box set it: the kept word is 0) and then
    /// does its act when the creature is there; a missing creature ends it after the release.
    #[test]
    fn the_callbacks_release_then_act() {
        let w = World { creatures: vec![5, 6], placeables: vec![40], doors: vec![50], ..Default::default() };
        let rel = BoxEffect::PausedByCombat(false);
        // 0: the feat is the word's low 16 bits.
        assert_eq!(run(Callback::FeatAttack, (5, 0), 0x1_0042, &w), [rel.clone(), BoxEffect::Act(Act::FeatAttack { creature: 5, feat: 0x42 })]);
        assert_eq!(run(Callback::FeatAttack, (9, 0), 3, &w), std::slice::from_ref(&rel));
        // 1: the grenade's target is looked up too; none there is passed as 0.
        assert_eq!(run(Callback::Grenade, (5, 6), 8, &w), [rel.clone(), BoxEffect::Act(Act::Grenade { user: 5, word: 8, target: 6 })]);
        assert_eq!(run(Callback::Grenade, (5, 9), 8, &w), [rel.clone(), BoxEffect::Act(Act::Grenade { user: 5, word: 8, target: 0 })]);
        assert_eq!(run(Callback::Grenade, (9, 6), 8, &w), std::slice::from_ref(&rel));
        // 2: the item is the second id (accepts creatures, doors, and placeables for mine placement, R2-50).
        assert_eq!(run(Callback::UseItem, (5, 0x77), 0, &w), [rel.clone(), BoxEffect::Act(Act::UseItem { creature: 5, item: 0x77 })]);
        assert_eq!(run(Callback::UseItem, (50, 0x77), 0, &w), [rel.clone(), BoxEffect::Act(Act::UseItem { creature: 50, item: 0x77 })]);
        assert_eq!(run(Callback::UseItem, (40, 0x77), 0, &w), [rel.clone(), BoxEffect::Act(Act::UseItem { creature: 40, item: 0x77 })]);
        assert_eq!(run(Callback::UseItem, (99, 0x77), 0, &w), std::slice::from_ref(&rel));
        // 3 and 4: the spell is the word, the class byte the second id's low byte.
        assert_eq!(run(Callback::Cast, (6, 0x1_03), 0x99, &w), [rel.clone(), BoxEffect::Act(Act::Cast { creature: 6, spell: 0x99, class: 3 })]);
        assert_eq!(run(Callback::Cast, (1, 3), 0x99, &w), std::slice::from_ref(&rel));
        // 0x1f, 0x20 and 0x27 act whether or not there is a creature; 0x1d and the default only release.
        assert_eq!(run(Callback::DrawWeapons, (1, 1), 0, &w), [rel.clone(), BoxEffect::Act(Act::DrawWeapons)]);
        assert_eq!(run(Callback::RemoveLastAction, (1, 1), 0, &w), [rel.clone(), BoxEffect::Act(Act::RemoveLastAction)]);
        assert_eq!(run(Callback::ReturnToEbonHawk, (1, 1), 0, &w), [rel.clone(), BoxEffect::Act(Act::ReturnToEbonHawk)]);
        assert_eq!(run(Callback::ReleaseHud, (1, 1), 0, &w), std::slice::from_ref(&rel));
        assert_eq!(run(Callback::Release, (1, 1), 0, &w), std::slice::from_ref(&rel));
        // 0x21: the word 0 is a placeable, another a door; the object must be there.
        assert_eq!(run(Callback::UseObject, (5, 40), 0, &w), [rel.clone(), BoxEffect::Act(Act::UsePlaceable { creature: 5, placeable: 40 })]);
        assert_eq!(run(Callback::UseObject, (5, 50), 1, &w), [rel.clone(), BoxEffect::Act(Act::UseDoor { creature: 5, door: 50 })]);
        assert_eq!(run(Callback::UseObject, (5, 50), 0, &w), std::slice::from_ref(&rel));
        assert_eq!(run(Callback::UseObject, (5, 40), 1, &w), std::slice::from_ref(&rel));
        assert_eq!(run(Callback::UseObject, (9, 40), 0, &w), std::slice::from_ref(&rel));
        // 0x22 needs both creatures.
        assert_eq!(run(Callback::Attack, (5, 6), 0, &w), [rel.clone(), BoxEffect::Act(Act::Attack { attacker: 5, target: 6 })]);
        assert_eq!(run(Callback::Attack, (5, 9), 0, &w), std::slice::from_ref(&rel));
        assert_eq!(run(Callback::Attack, (9, 6), 0, &w), [rel]);
    }

    /// A callback after another pause was kept lets nothing go.
    #[test]
    fn a_callback_after_another_pause_releases_nothing() {
        let w = World { creatures: vec![5], ..Default::default() };
        let mut b = tutorial_box();
        b.set_up(5, 0, 1);
        let mut fx = Vec::new();
        b.added(&World { paused: 1, ..Default::default() }, &mut fx);
        b.run_callback(Callback::FeatAttack, &w, &mut fx);
        assert_eq!(fx, [BoxEffect::Act(Act::FeatAttack { creature: 5, feat: 1 })]);
    }

    /// The three acts that send a message build the standalone frames; the others send none here.
    #[test]
    fn the_acts_that_send_build_their_frames() {
        assert_eq!(act_frame(&Act::FeatAttack { creature: 0x1234, feat: 7 }, [0.0; 3]), Some(tsl_render::input::attack_frame(0x1234, 7)));
        assert_eq!(act_frame(&Act::UseItem { creature: 1, item: 9 }, [1.0, 2.0, 3.0]), Some(tsl_render::input::use_item_frame(9, 0x7f00_0000, [1.0, 2.0, 3.0])));
        assert_eq!(act_frame(&Act::Cast { creature: 4, spell: 0x10, class: 1 }, [0.0; 3]), Some(tsl_render::input::cast_frame(0x10, 1, 4)));
        assert_eq!(act_frame(&Act::DrawWeapons, [0.0; 3]), None);
        assert_eq!(act_frame(&Act::Attack { attacker: 1, target: 2 }, [0.0; 3]), None);
    }

    // --- the Pazaak step machine -------------------------------------------------------

    fn sequence() -> tsl_pazaak::Sequence {
        tsl_pazaak::Sequence::new(tsl_pazaak::Pazaak::new(), true)
    }

    /// The ShowHelp calls' button texts: only 0x96f8, 0x96f1, 0x96f0 and 0x96f2 pass anything but (-1, 0x96e2).
    #[test]
    fn the_help_windows_buttons() {
        assert_eq!(help_buttons(0x96f8), (-1, 0x96e1));
        assert_eq!(help_buttons(0x96f1), (0x7e4c, CANCEL));
        assert_eq!(help_buttons(0x96f0), (0x7e4d, CANCEL));
        assert_eq!(help_buttons(0x96f2), (0x7e4a, CANCEL));
        for id in [0x96e7, 0x96e9, 0x96f5, 0x96f6, 0x96f7, 0x96f9, 0x96e3] {
            assert_eq!(help_buttons(id), (-1, CANCEL), "{id:#x}");
        }
    }

    /// and : the first window's last page leads to the five pages anchored at the hand's first
    /// card; the End Turn pages (0x96ec, or 0x96f4 the fifth's last) to the three anchored at End Turn.
    #[test]
    fn the_first_pages_lead_on() {
        let mut s = sequence();
        assert_eq!(step(&mut s, 0x96e9, true), [Step::Help { pages: vec![0x96ea, 0x96eb, 0x96ec, 0x96f3, 0x96f4], anchor: 0x2f2c }]);
        for last in [0x96ec, 0x96f4] {
            assert_eq!(step(&mut s, last, true), [Step::Help { pages: vec![0x96ed, 0x96ee, 0x96ef], anchor: 0x7b10 }]);
        }
        // Nothing of the game moved.
        assert_eq!((s.state, s.timer, s.game.a.stand), (0, -1.0, 0));
    }

    /// : Stand confirmed: the player stands, state 5, the timer 0.4 (0x3ecccccd), the display refreshed.
    /// : End Turn confirmed: the same without the stand.
    #[test]
    fn stand_and_end_turn_confirmed() {
        let mut s = sequence();
        s.state = 3;
        assert_eq!(step(&mut s, 0x96f0, true), [Step::Refresh]);
        assert_eq!((s.game.a.stand, s.state, s.timer.to_bits()), (1, 5, 0x3ecc_cccd));
        let mut s = sequence();
        s.state = 3;
        assert_eq!(step(&mut s, 0x96f1, true), [Step::Refresh]);
        assert_eq!((s.game.a.stand, s.state, s.timer.to_bits()), (0, 5, 0x3ecc_cccd));
    }

    /// : the card chosen is played, the selection cleared, the sound, state 4 and the
    /// display and links; the timer is left as it was.
    #[test]
    fn the_selected_card_is_played() {
        let mut s = sequence();
        s.state = 3;
        s.game.a.hand[2] = tsl_pazaak::Card::new(1);
        s.selected = 2;
        assert_eq!(step(&mut s, 0x96f2, true), [Step::Sound("mgs_playside"), Step::Refresh, Step::FocusLinks]);
        assert_eq!((s.state, s.selected, s.timer), (4, -1, -1.0));
        assert_eq!(s.game.a.hand[2].kind, -1);
        assert_eq!(s.game.a.board_len(), 1);
    }

    /// and the 0x96f9 case: a refused set-over or match-over window ends the game (state 0xc); a
    /// confirmed 0x96f9 hands the finish to the client at once, the panel marked for removal; a confirmed 0x96f8
    /// leaves the state for the next set (0xb).
    #[test]
    fn the_end_of_the_match() {
        let mut s = sequence();
        s.state = 0xb;
        assert!(step(&mut s, 0x96f8, true).is_empty());
        assert_eq!(s.state, 0xb);
        assert!(step(&mut s, 0x96f8, false).is_empty());
        assert_eq!(s.state, 0xc);
        let mut s = sequence();
        s.state = 0xb;
        assert!(step(&mut s, 0x96f9, false).is_empty());
        assert_eq!(s.state, 0xc);
        // Another page declined does nothing.
        let mut s = sequence();
        s.state = 3;
        for last in [0x96e9, 0x96f0, 0x96f7, 0x96fa, 0] {
            assert!(step(&mut s, last, false).is_empty());
        }
        assert_eq!(s.state, 3);
        // The match won: the player's sets over the opponent's.
        let mut s = sequence();
        s.game.a.sets = 3;
        s.game.b.sets = 1;
        assert_eq!(step(&mut s, 0x96f9, true), [Step::RemovePending, Step::Finish { won: true }]);
        s.game.a.sets = 0;
        s.game.b.sets = 3;
        assert_eq!(step(&mut s, 0x96f9, true), [Step::RemovePending, Step::Finish { won: false }]);
        s.game.a.sets = 3;
        s.game.b.sets = 3;
        assert_eq!(step(&mut s, 0x96f9, true)[1], Step::Finish { won: false });
    }

    /// The pages the switch leaves alone (0x96ea .. 0x96eb, 0x96ed .., 0x96f3, 0x96f5 .. 0x96f7, 0x96f8 confirmed,
    /// and anything else) do nothing.
    #[test]
    fn the_other_pages_do_nothing() {
        let mut s = sequence();
        s.state = 3;
        for last in [0x96e7, 0x96e8, 0x96ea, 0x96eb, 0x96ed, 0x96ee, 0x96ef, 0x96f3, 0x96f5, 0x96f6, 0x96f7, 0x96f8, 0x96fa, 0x1234, 0] {
            assert!(step(&mut s, last, true).is_empty(), "{last:#x}");
        }
        assert_eq!((s.state, s.timer, s.game.a.stand), (3, -1.0, 0));
    }
}
