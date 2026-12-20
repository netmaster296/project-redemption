use tsl_pazaak::{Card, EMPTY, Pazaak};

/// The grey of a standing player's cards (RefreshDisplay's own constant, 0x3f2ac083 three times) and white.
pub const GREY: [f32; 3] = [f32::from_bits(0x3f2a_c083); 3];
pub const WHITE: [f32; 3] = [1.0; 3];

/// Byte offsets in CSWGuiPazaakGame (0x9668 bytes).
pub mod at {
    pub const SIZE: u32 = 0x9668;
    pub const CARD: u32 = 0x334;
    pub const BUTTON: u32 = 0x1d0;
    pub const PLR_BOARD: u32 = 0x1258;
    pub const HAND: u32 = 0x2f2c;
    pub const NPC_BOARD: u32 = 0x3bfc;
    pub const NPC_HAND: u32 = 0x58d0;
    pub const FLIP: u32 = 0x65a0;
    pub const CHANGE: u32 = 0x6ce0;
    pub const END_TURN: u32 = 0x7b10;
    pub const STAND: u32 = 0x7cf0;
    /// The two activated buttons the .gui does not have (the hand mode's and the opponent's flashes).
    pub const PLAY_ZONE: u32 = 0x7ed0;
    pub const FLIP_ZONE: u32 = 0x80b0;
    pub const TUTORIAL: u32 = 0x8c58;
    pub const FLIP_ICON: u32 = 0x75f0;
    pub const FLIP_LEGEND: u32 = 0x7738;
    pub const CHANGE_ICON: u32 = 0x7880;
    pub const CHANGE_LEGEND: u32 = 0x79c8;
    pub const GAME: u32 = 0x964c;
    pub const STATE: u32 = 0x9650;
    pub const TIMER: u32 = 0x9654;
    pub const BITS: u32 = 0x9658;
    pub const SELECTED: u32 = 0x965c;
    pub const MODE: u32 = 0x9660;
    pub const STARTER: u32 = 0x9664;
    /// A card's cache of the face it shows, and its own words.
    pub const FACE: u32 = 0x318;
    pub const DOWN: u32 = 0x324;
    pub const DRAGGABLE: u32 = 0x32c;
    pub const SELECTABLE: u32 = 0x330;
    /// The border parameters' fill resref inside a button (0x70 + 0x14 + 0x44): a card with a face has a name.
    pub const FILL_NAME: u32 = 0xc8;
}

/// The controls RefreshDisplay and the handlers address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ctl {
    PlrBoard(u8),
    NpcBoard(u8),
    Hand(u8),
    NpcHand(u8),
    Flip(u8),
    Change(u8),
    FlipIcon,
    FlipLegend,
    ChangeIcon,
    ChangeLegend,
    PlrTotal,
    NpcTotal,
    PlrScore(u8),
    NpcScore(u8),
    EndTurn,
    Stand,
    PlayZone,
    FlipZone,
    /// Any other control the panel can have active (RefreshDisplay only asks whether there is one).
    Other,
}

impl Ctl {
    /// The control's offset in the game object, for the controls that have one worked out (the labels
    /// the text goes to are found by tag in the standalone).
    pub fn offset(self) -> Option<u32> {
        use at::*;
        Some(match self {
            Ctl::PlrBoard(i) => PLR_BOARD + u32::from(i) * CARD,
            Ctl::NpcBoard(i) => NPC_BOARD + u32::from(i) * CARD,
            Ctl::Hand(i) => HAND + u32::from(i) * CARD,
            Ctl::NpcHand(i) => NPC_HAND + u32::from(i) * CARD,
            Ctl::Flip(i) => FLIP + u32::from(i) * BUTTON,
            Ctl::Change(i) => CHANGE + u32::from(i) * BUTTON,
            Ctl::FlipIcon => FLIP_ICON,
            Ctl::FlipLegend => FLIP_LEGEND,
            Ctl::ChangeIcon => CHANGE_ICON,
            Ctl::ChangeLegend => CHANGE_LEGEND,
            Ctl::EndTurn => END_TURN,
            Ctl::Stand => STAND,
            Ctl::PlayZone => PLAY_ZONE,
            Ctl::FlipZone => FLIP_ZONE,
            _ => return None,
        })
    }

    /// The .gui tag the standalone's panel loads the control by (None for the two zones the .gui has not).
    pub fn tag(self) -> Option<String> {
        Some(match self {
            Ctl::PlrBoard(i) => format!("BTN_PLR{i}"),
            Ctl::NpcBoard(i) => format!("BTN_NPC{i}"),
            Ctl::Hand(i) => format!("BTN_PLRSIDE{i}"),
            Ctl::NpcHand(i) => format!("BTN_NPCSIDE{i}"),
            Ctl::Flip(i) => format!("BTN_FLIP{i}"),
            Ctl::Change(i) => format!("BTN_CHANGE{i}"),
            Ctl::FlipIcon => "LBL_FLIPICON".into(),
            Ctl::FlipLegend => "LBL_FLIPLEGEND".into(),
            Ctl::ChangeIcon => "LBL_CHANGEICON".into(),
            Ctl::ChangeLegend => "LBL_CHANGELEGEND".into(),
            Ctl::PlrTotal => "LBL_PLRTOTAL".into(),
            Ctl::NpcTotal => "LBL_NPCTOTAL".into(),
            Ctl::PlrScore(i) => format!("LBL_PLRSCORE{i}"),
            Ctl::NpcScore(i) => format!("LBL_NPCSCORE{i}"),
            Ctl::EndTurn => "BTN_XTEXT".into(),
            Ctl::Stand => "BTN_YTEXT".into(),
            Ctl::PlayZone | Ctl::FlipZone | Ctl::Other => return None,
        })
    }
}

/// What the engine does to a control, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// on a card: the face set and the cache kept. Kind -2 is the card's
    /// back (the opponent's hidden hand), -1 and anything over 0x20 blank.
    Face { ctl: Ctl, card: Card },
    /// The colour words at card : grey for a standing player's cards, white otherwise.
    Tint { ctl: Ctl, grey: bool },
    /// The virtual (SetEnabled).
    Enabled { ctl: Ctl, on: bool },
    /// The visible bit (flags bit 1) written straight.
    Visible { ctl: Ctl, on: bool },
    /// CExoString(int) put in the label's text.
    Number { ctl: Ctl, number: i32 },
    /// CSWGuiBorderParams::SetFillImage(resref) on a score label.
    Fill { ctl: Ctl, resref: &'static str },
    /// The panel's dispatch table +8: the active control set (None: cleared), without the sound.
    Active(Option<Ctl>),
    /// : a navigable's link (0 up, 1 left, 2 down, 3 right).
    Link { from: Ctl, dir: u8, to: Option<Ctl> },
    /// The highlights bit (flags bit 2) set.
    Highlights(Ctl),
    /// The card's selectable word.
    Selectable { slot: u8, on: bool },
}

/// The cards' caches and bits, as the controls hold them between refreshes.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub plr_board: [Card; 9],
    pub npc_board: [Card; 9],
    pub hand: [Card; 4],
    pub npc_hand: [Card; 4],
    /// of the hand cards (the card constructor sets 1).
    pub selectable: [bool; 4],
}

impl Default for Display {
    fn default() -> Display {
        Display::new()
    }
}

/// What RefreshDisplay reads besides the game: the screen's state and mode, the control the panel
/// has active and (the developer switch that shows the opponent's hand; 0 in the shipped game).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub state: i32,
    pub mode: i32,
    pub active: Option<Ctl>,
    pub shows_hand: bool,
}

/// : what a card control shows for (kind, flag, value): the face text (empty for a kind under 0 or over 0x20)
/// and the frame image (empty for -1, the card's back for any other kind out of range).
pub fn face(kind: i32, flag: i32, value: i32) -> (Vec<u8>, &'static str) {
    (tsl_pazaak::deck::label(kind, flag, value), tsl_pazaak::deck::frame(kind, flag))
}

/// The first of the three tests the engine applies to a hand card: a sign it can take.
fn signed(kind: i32) -> bool {
    (0xc..=0x11).contains(&kind) || kind == 0x12 || kind == 0x16
}

impl Display {
    /// The card constructor: every cache -1, 0, 0; selectable and draggable 1.
    pub fn new() -> Display {
        Display { plr_board: [EMPTY; 9], npc_board: [EMPTY; 9], hand: [EMPTY; 4], npc_hand: [EMPTY; 4], selectable: [true; 4] }
    }

    /// CSWGuiPazaakGame::RefreshDisplay.
    pub fn refresh(&mut self, game: &mut Pazaak, view: &View) -> Vec<Update> {
        let mut out = Vec::new();
        let (mut a_stand, mut b_stand) = (game.a.stand, game.b.stand);
        if view.state > 9 {
            a_stand = 0;
            b_stand = 0;
        }
        let mut plr_total = false;
        let mut npc_total = false;
        for i in 0..9usize {
            let cur = game.a.board[i];
            if self.plr_board[i] != cur || cur.value != 0 {
                out.push(Update::Face { ctl: Ctl::PlrBoard(i as u8), card: cur });
                self.plr_board[i] = cur;
                plr_total = true;
            }
            out.push(Update::Tint { ctl: Ctl::PlrBoard(i as u8), grey: a_stand != 0 });
            let cur = game.b.board[i];
            if self.npc_board[i] != cur {
                out.push(Update::Face { ctl: Ctl::NpcBoard(i as u8), card: cur });
                self.npc_board[i] = cur;
                npc_total = true;
            }
            out.push(Update::Tint { ctl: Ctl::NpcBoard(i as u8), grey: b_stand != 0 });
        }
        let mut any_hand = false;
        let mut sign = false;
        let mut changer = false;
        for i in 0..4usize {
            let cur = game.a.hand[i];
            sign = sign || signed(cur.kind);
            changer = changer || cur.kind == 0x16;
            if self.hand[i] != cur {
                out.push(Update::Face { ctl: Ctl::Hand(i as u8), card: cur });
                self.hand[i] = cur;
                out.push(Update::Enabled { ctl: Ctl::Flip(i as u8), on: signed(cur.kind) });
                out.push(Update::Visible { ctl: Ctl::Flip(i as u8), on: signed(cur.kind) });
                out.push(Update::Visible { ctl: Ctl::Change(i as u8), on: cur.kind == 0x16 });
            }
            out.push(Update::Tint { ctl: Ctl::Hand(i as u8), grey: view.state != 3 });
            if self.hand[i].kind >= 0 {
                any_hand = true;
            }
            // The opponent's hand shows backs: -2 for a card, the slot as it is for an empty one.
            let mut shown = game.b.hand[i];
            if !view.shows_hand && shown.kind >= 0 {
                shown = Card { kind: -2, flag: 0, value: 0 };
            }
            if self.npc_hand[i] != shown {
                out.push(Update::Face { ctl: Ctl::NpcHand(i as u8), card: shown });
                self.npc_hand[i] = shown;
            }
        }
        out.push(Update::Visible { ctl: Ctl::FlipIcon, on: sign });
        out.push(Update::Visible { ctl: Ctl::FlipLegend, on: sign });
        out.push(Update::Visible { ctl: Ctl::ChangeIcon, on: changer });
        out.push(Update::Visible { ctl: Ctl::ChangeLegend, on: changer });
        if plr_total {
            out.push(Update::Number { ctl: Ctl::PlrTotal, number: game.a.total() });
        }
        if npc_total {
            out.push(Update::Number { ctl: Ctl::NpcTotal, number: game.b.total() });
        }
        if view.state == 10 {
            let sets = game.a.sets - 1;
            if (0..3).contains(&sets) {
                out.push(Update::Fill { ctl: Ctl::PlrScore(sets as u8), resref: "pz_rounds_on" });
            }
            let sets = game.b.sets - 1;
            if (0..3).contains(&sets) {
                out.push(Update::Fill { ctl: Ctl::NpcScore(sets as u8), resref: "pz_rounds_on" });
            }
        }
        out.push(Update::Enabled { ctl: Ctl::PlayZone, on: view.state == 3 && view.active.is_some() && view.mode == 0 && any_hand });
        out.push(Update::Enabled { ctl: Ctl::FlipZone, on: any_hand && view.mode == 0 });
        let turn = game.a.stand == 0 && (view.state == 3 || view.state == 4) && view.mode == 0;
        out.push(Update::Enabled { ctl: Ctl::EndTurn, on: turn });
        out.push(Update::Enabled { ctl: Ctl::Stand, on: turn });
        if view.active == Some(Ctl::EndTurn) && view.state != 6 && view.state != 7 {
            out.push(Update::Active(None));
            out.push(Update::Active(Some(Ctl::EndTurn)));
        }
        out
    }

    /// CSWGuiPazaakGame::SetHandEnabled: an empty hand slot made unselectable, the four
    /// activated buttons enabled when `hand_mode` is 0; the caller then runs RefreshDisplay.
    pub fn set_hand_enabled(&mut self, hand_mode: i32) -> Vec<Update> {
        let mut out = Vec::new();
        for i in (0..4usize).rev() {
            if self.hand[i].kind < 0 {
                self.selectable[i] = false;
                out.push(Update::Selectable { slot: i as u8, on: false });
            }
        }
        for ctl in [Ctl::EndTurn, Ctl::Stand, Ctl::PlayZone, Ctl::FlipZone] {
            out.push(Update::Enabled { ctl, on: hand_mode == 0 });
        }
        out
    }

    /// (the focus links): the hand cards and their neighbours, in the game's order. `active`
    /// is the panel's active control and `mode` the hand mode.
    pub fn focus_links(&mut self, active: Option<Ctl>, mode: i32) -> Vec<Update> {
        let mut out = Vec::new();
        let h = |i: usize| Ctl::Hand(i as u8);
        let mut prev: Option<usize> = None;
        let mut lost = false;
        for c in (0..4usize).rev() {
            out.push(Update::Link { from: h(c), dir: 0, to: None });
            out.push(Update::Link { from: h(c), dir: 2, to: None });
            if self.hand[c].kind >= 0 {
                prev = Some(c);
            }
        }
        for c in (0..4usize).rev() {
            if self.hand[c].kind < 0 {
                if active == Some(h(c)) {
                    lost = true;
                }
            } else {
                if let Some(p) = prev {
                    out.push(Update::Link { from: h(c), dir: 3, to: Some(h(p)) });
                    out.push(Update::Link { from: h(p), dir: 1, to: Some(h(c)) });
                }
                prev = Some(c);
            }
        }
        if lost && mode != 0 {
            out.push(Update::Active(prev.map(h)));
        }
        for c in 0..4usize {
            let before = (c > 0).then(|| h(c - 1));
            let after = (c < 3).then(|| h(c + 1));
            out.push(Update::Highlights(h(c)));
            self.selectable[c] = true;
            out.push(Update::Selectable { slot: c as u8, on: true });
            out.push(Update::Link { from: Ctl::Flip(c as u8), dir: 0, to: Some(h(c)) });
            out.push(Update::Link { from: h(c), dir: 2, to: Some(Ctl::Flip(c as u8)) });
            if c == 0 {
                out.push(Update::Link { from: Ctl::Flip(0), dir: 1, to: Some(Ctl::Stand) });
                out.push(Update::Link { from: h(0), dir: 1, to: Some(Ctl::Stand) });
                out.push(Update::Link { from: Ctl::Stand, dir: 3, to: Some(h(0)) });
                out.push(Update::Link { from: Ctl::Stand, dir: 3, to: Some(h(0)) });
            } else if c == 3 {
                out.push(Update::Link { from: Ctl::Flip(3), dir: 3, to: Some(Ctl::EndTurn) });
                out.push(Update::Link { from: h(3), dir: 3, to: Some(Ctl::EndTurn) });
                out.push(Update::Link { from: Ctl::EndTurn, dir: 1, to: Some(h(3)) });
                out.push(Update::Link { from: Ctl::EndTurn, dir: 1, to: Some(h(3)) });
            }
            if let Some(b) = before {
                out.push(Update::Link { from: h(c), dir: 1, to: Some(b) });
            }
            if let Some(a) = after {
                out.push(Update::Link { from: h(c), dir: 3, to: Some(a) });
            }
        }
        out
    }
}


/// The gold an enabled button's text has, the grey a disabled one's and the
/// cyan a flash pulses to: the GUI's static colours (gui_colours.rs).
pub const BUTTON_ON: [f32; 3] = crate::gui_colours::GOLD;
pub const BUTTON_OFF: [f32; 3] = crate::gui_colours::GREY;
pub const FLASH: [f32; 3] = crate::gui_colours::CYAN;
/// How long a flash lasts (0x3f4ccccd, 0.8 as an f32).
pub const FLASH_SECONDS: f32 = f32::from_bits(0x3f4c_cccd);

/// A CSWGuiActivatedButton: the timer, the colour it pulses to and the
/// enabled bit (flags bit 3), with the text colour the Draw and SetEnabled left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Activated {
    pub timer: f32,
    pub pulse: [f32; 3],
    pub enabled: bool,
    /// The colour words written (and handed to SetColor): None before the first one.
    pub colour: Option<[f32; 3]>,
}

impl Default for Activated {
    fn default() -> Activated {
        Activated::new()
    }
}

/// The two virtual calls SetEnabled ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivatedCall {
    /// virtual method: on (the button is enabled and under the mouse) or off.
    Highlight(bool),
}

impl Activated {
    /// : the timer -1, the pulse colour zero, enabled.
    pub fn new() -> Activated {
        Activated { timer: -1.0, pulse: [0.0; 3], enabled: true, colour: None }
    }

    /// : a flash, 0.8 s in that colour.
    pub fn flash(&mut self, colour: [f32; 3]) {
        self.timer = FLASH_SECONDS;
        self.pulse = colour;
    }

    /// CSWGuiActivatedButton::Draw before CSWGuiButton::Draw: while the timer is not below
    /// zero the colour is the grey, the timer runs down by `dt` and, while it stays at or above zero
    /// the grey and the pulse colour are mixed by (sin(((t / 0.8) * 2) * pi * 3) + 1) / 2; the frame it
    /// runs out the colour is the enabled one when the button is. The colour is set and written to.
    pub fn draw(&mut self, dt: f32) -> Option<[f32; 3]> {
        if self.timer < 0.0 {
            return None;
        }
        let mut colour = BUTTON_OFF;
        self.timer = (f64::from(self.timer) - f64::from(dt)) as f32;
        if self.timer >= 0.0 {
            // fld timer; fdiv 0.8 (the double of 0x3f4ccccd's neighbour: 0.800000011920929); fadd st0,st0;
            // fmul pi (the double of the f32); fmul 3.0; fstp dword; then the CRT's sin.
            let angle = ((f64::from(self.timer) / 0.800_000_011_920_929 * 2.0) * 3.141_592_741_012_573_2 * 3.0) as f32;
            let s = f64::from(angle).sin() as f32;
            let k = ((f64::from(s) + 1.0) / 2.0) as f32;
            let from = scale(BUTTON_OFF, (1.0 - f64::from(k)) as f32);
            let to = scale(self.pulse, k);
            colour = [(f64::from(from[0]) + f64::from(to[0])) as f32, (f64::from(from[1]) + f64::from(to[1])) as f32, (f64::from(from[2]) + f64::from(to[2])) as f32];
        } else if self.enabled {
            colour = BUTTON_ON;
        }
        self.colour = Some(colour);
        Some(colour)
    }

    /// CSWGuiActivatedButton::SetEnabled: CSWGuiButton::SetEnabled, then, when no flash is
    /// running, the text colour (enabled gold, else grey) set and written, and the highlight call.
    pub fn set_enabled(&mut self, on: bool, hovered: bool) -> Vec<ActivatedCall> {
        self.enabled = on;
        let mut calls = Vec::new();
        if self.timer < 0.0 {
            self.colour = Some(if self.enabled { BUTTON_ON } else { BUTTON_OFF });
            calls.push(ActivatedCall::Highlight(self.enabled && hovered));
        }
        calls
    }
}

/// operator*(vector, float): each component multiplied as an f32 product (the unit rounds to
/// 53 bits and fstp dword to 24, so the f64 product narrowed is the same).
fn scale(v: [f32; 3], k: f32) -> [f32; 3] {
    [(f64::from(k) * f64::from(v[0])) as f32, (f64::from(k) * f64::from(v[1])) as f32, (f64::from(k) * f64::from(v[2])) as f32]
}


/// The manager's slots the drag uses: the mouse (+0, +4), the control under it (+8), which button
/// captured it and the control that did, and the control drawn at the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mouse {
    pub x: i32,
    pub y: i32,
    pub hover: u32,
    pub capture_kind: u32,
    pub capture: u32,
    pub dragged: u32,
}

/// A card's words the drag reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardDrag {
    pub down: (i32, i32),
    /// 1 from the constructor.
    pub draggable: bool,
    /// The border's fill resref is not empty: the card has a face.
    pub has_face: bool,
}

impl CardDrag {
    pub fn new() -> CardDrag {
        CardDrag { down: (0, 0), draggable: true, has_face: false }
    }
}

impl Default for CardDrag {
    fn default() -> CardDrag {
        CardDrag::new()
    }
}

/// HandleLMouseDown: the press position kept, then CSWGuiControl::HandleLMouseDown
/// (which captures the mouse, kind 1: the caller's framework does that).
pub fn mouse_down(card: &mut CardDrag, m: &Mouse) {
    card.down = (m.x, m.y);
}

/// HandleMouseCapturedMovement: a draggable card under the left capture that is not the one
/// already drawn at the mouse and has a face becomes the dragged one once the mouse is 13 pixels or
/// more from the press in either direction. Always answers 0 (the movement goes on).
pub fn captured_movement(card_id: u32, card: &CardDrag, m: &mut Mouse, x: i32, y: i32) -> u32 {
    if card.draggable && m.capture_kind == 1 && m.dragged != card_id && card.has_face {
        let (dx, dy) = ((x.wrapping_sub(card.down.0)).wrapping_abs(), (y.wrapping_sub(card.down.1)).wrapping_abs());
        if dx < 0xd && dy < 0xd {
            return 0;
        }
        m.dragged = card_id;
    }
    0
}

/// What HandleLMouseUp does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    /// The card was the one dragged: the slot cleared, the drop event 0x17feb sent to the card itself
    /// (virtual method(0x17feb, 1)), the mouse released and virtual method called.
    Drop,
    /// Not dragged: CSWGuiControl::HandleLMouseUp, the click.
    Click,
}

pub const EV_DROP: u32 = 0x17feb;

pub fn mouse_up(card_id: u32, m: &mut Mouse) -> Up {
    if m.dragged == card_id {
        m.dragged = 0;
        Up::Drop
    } else {
        Up::Click
    }
}

/// An extent (left, top, width, height).
pub type Extent = [i32; 4];

/// DrawDragDrop: while the card holds the left capture it is drawn centred on the mouse
/// (x - width / 2, y - height / 2, C division), and its label by the same shift; the extents are put
/// back after. Answers the two extents to draw at, or None (and the dragged slot cleared) when the card
/// is not the one holding the capture.
pub fn drag_extents(card_id: u32, m: &mut Mouse, border: Extent, label: Extent, x: i32, y: i32) -> Option<(Extent, Extent)> {
    if m.capture == card_id && m.capture_kind == 1 {
        let at = [x.wrapping_sub(border[2] / 2), y.wrapping_sub(border[3] / 2), border[2], border[3]];
        let shifted = [at[0].wrapping_sub(border[0]).wrapping_add(label[0]), at[1].wrapping_sub(border[1]).wrapping_add(label[1]), label[2], label[3]];
        Some((at, shifted))
    } else {
        m.dragged = 0;
        None
    }
}

// The start screen's hover help

/// What the help label is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help {
    /// CSWGuiTextParams::SetStrRef.
    Strref(u32),
    /// SetText("").
    Blank,
}

/// : the help text of a card kind: the plus cards 0x1f5a2, the minus 0x1f5a3, the
/// plus-or-minus 0x1f5a4, the tiebreaker 0x1f5a7, the doubler 0x1f5a6, the flip cards 0x1f5a8 and
/// 0x1f5a9 and the value changer 0x1f5a5; any other kind, and no card (-1), none. Blank when the focus is
/// on a card the player does not own (its count -1: `count_of_kind`) or on a chosen slot.
pub fn hover_help(kind: i32, focus_is_available_card: bool, count_of_kind: Option<i32>, focus_is_chosen_card: bool) -> Help {
    let mut strref: Option<u32> = None;
    if kind != -1 {
        strref = match kind {
            0..=5 => Some(0x1f5a2),
            6..=0xb => Some(0x1f5a3),
            0xc..=0x11 => Some(0x1f5a4),
            0x12 => Some(0x1f5a7),
            0x13 => Some(0x1f5a6),
            0x14 => Some(0x1f5a8),
            0x15 => Some(0x1f5a9),
            0x16 => Some(0x1f5a5),
            _ => None,
        };
    }
    if focus_is_available_card && count_of_kind == Some(-1) {
        strref = None;
    }
    if focus_is_chosen_card {
        strref = None;
    }
    match strref {
        Some(s) => Help::Strref(s),
        None => Help::Blank,
    }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenAct {
    /// CSWGuiManager::PlayGuiSound(row) on the screen's manager.
    Sound(u32),
    /// on the start screen: the game's wager set, the start screen active.
    SetWager(i32),
    /// CSWGuiManager::PopModalPanel.
    PopModal,
    /// CSWGuiManager::RemovePanel(the popup).
    Remove,
    AskQuit,
    /// CSWGuiWagerPopup::UpdateWagerText.
    WagerText,
    /// : the ten chosen slots emptied.
    ClearChosen,
    KeepChosen,
    KeepAvail,
    /// SetActiveControl on the available row's kept control or the chosen row's, with 0.
    FocusAvail,
    FocusChosen,
    /// CSWGuiPanel::HandleInputEvent(event, down): every event ends there.
    Panel(u32, u32),
}

/// The quit question both screens ask (the message box's text).
pub const QUIT_STRREF: u32 = 0xa5b8;

pub fn wager_input(event: u32, down: u32, current: &mut i32, max: i32) -> Vec<ScreenAct> {
    let mut out = Vec::new();
    if down != 0 {
        match event {
            0x27 | 0x2d => out.extend([ScreenAct::SetWager(*current), ScreenAct::Sound(0), ScreenAct::PopModal, ScreenAct::Remove]),
            0x28 | 0x2e => out.extend([ScreenAct::Sound(0), ScreenAct::AskQuit]),
            0x2f | 0x32 | 0x3a | 0x3b | 0x3e | 0x3f if 1 < *current => {
                out.push(ScreenAct::Sound(1));
                *current -= 1;
                out.push(ScreenAct::WagerText);
            }
            0x30 | 0x31 | 0x39 | 0x3c | 0x3d | 0x40 if *current < max => {
                out.push(ScreenAct::Sound(1));
                *current += 1;
                out.push(ScreenAct::WagerText);
            }
            _ => {}
        }
    }
    out.push(ScreenAct::Panel(event, down));
    out
}

pub fn start_focus(screen: u32, active: u32, id: i32) -> (bool, bool) {
    let at = |base: u32, n: i32| (0..n).contains(&id) && active == screen.wrapping_add(base).wrapping_add((id as u32).wrapping_mul(0x334));
    (at(0x6d50, 10), at(0x1b0, 0x18))
}

/// CSWGuiPazaakStart::virtual method: with the event pressed, 0xba becomes 0x35 on a chosen card and 0x36 elsewhere
/// back (0x28, 0x2e) asks to quit; 0x2a empties the chosen slots; 0x35 keeps a chosen card as the chosen row's and, unless
/// the focus is on an available card, moves it to the available row's kept card with sound 1; 0x36 the other way. Then the
/// panel's own HandleInputEvent with the event as it came. `chosen` and `avail` are [`start_focus`]'s (the engine reads them
/// again after a keep, which does not move the focus).
pub fn start_input(event: u32, down: u32, chosen: bool, avail: bool) -> Vec<ScreenAct> {
    let mut out = Vec::new();
    if down != 0 {
        let e = if event == 0xba {
            if chosen { 0x35 } else { 0x36 }
        } else {
            event
        };
        match e {
            0x28 | 0x2e => out.extend([ScreenAct::Sound(0), ScreenAct::AskQuit]),
            0x2a => out.extend([ScreenAct::Sound(0), ScreenAct::ClearChosen]),
            0x35 => {
                if chosen {
                    out.push(ScreenAct::KeepChosen);
                }
                if !avail {
                    out.extend([ScreenAct::FocusAvail, ScreenAct::Sound(1)]);
                }
            }
            0x36 => {
                if avail {
                    out.push(ScreenAct::KeepAvail);
                }
                if !chosen {
                    out.extend([ScreenAct::FocusChosen, ScreenAct::Sound(1)]);
                }
            }
            _ => {}
        }
    }
    out.push(ScreenAct::Panel(event, down));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_pazaak::Pazaak;

    fn game() -> Pazaak {
        Pazaak::new()
    }

    fn view(state: i32) -> View {
        View { state, mode: 0, active: None, shows_hand: false }
    }

    /// The offsets the game's loops step by: 0x334 a card (0xcd words), 0x1d0 a button (0x74 words).
    #[test]
    fn the_controls_sit_where_the_loops_say() {
        assert_eq!(Ctl::PlrBoard(1).offset(), Some(0x1258 + 0x334));
        assert_eq!(Ctl::Hand(3).offset(), Some(0x2f2c + 3 * 0x334));
        assert_eq!(Ctl::Flip(2).offset(), Some(0x65a0 + 2 * 0x1d0));
        assert_eq!(Ctl::Change(0).offset(), Some(0x6ce0));
        // The cache of a card is : the words RefreshDisplay indexes (param_1[0x55c], 0xc91, 0xfc5, 0x16fa).
        assert_eq!(at::PLR_BOARD + at::FACE, 0x55c * 4);
        assert_eq!(at::HAND + at::FACE, 0xc91 * 4);
        assert_eq!(at::NPC_BOARD + at::FACE, 0xfc5 * 4);
        assert_eq!(at::NPC_HAND + at::FACE, 0x16fa * 4);
        assert_eq!(at::FLIP, 0x1968 * 4);
        assert_eq!(at::CHANGE, 0x1b38 * 4);
        assert_eq!(at::END_TURN, 0x1ec4 * 4);
        assert_eq!(at::STAND, 0x1f3c * 4);
        assert_eq!(at::PLAY_ZONE, 0x1fb4 * 4);
        assert_eq!(at::FLIP_ZONE, 0x202c * 4);
        assert_eq!(at::FLIP_ICON + 0x48, 0x1d8e * 4);
        assert_eq!(at::CHANGE_LEGEND + 0x48, 0x1e84 * 4);
    }

    /// A first refresh of an empty table: the cards' caches are -1, 0, 0 and the game's empty cards are the
    /// same, so no face is set; every board card is tinted white (nobody stands); the hand white only in state 3.
    #[test]
    fn a_first_refresh_of_an_empty_table_sets_no_face() {
        let mut d = Display::new();
        let mut g = game();
        let out = d.refresh(&mut g, &view(0));
        assert!(!out.iter().any(|u| matches!(u, Update::Face { .. })), "{out:?}");
        assert_eq!(out.iter().filter(|u| matches!(u, Update::Tint { grey: false, ctl: Ctl::PlrBoard(_) | Ctl::NpcBoard(_) })).count(), 18);
        assert_eq!(out.iter().filter(|u| matches!(u, Update::Tint { grey: true, ctl: Ctl::Hand(_) })).count(), 4);
        // No totals text and the signs' labels hidden.
        assert!(!out.iter().any(|u| matches!(u, Update::Number { .. })));
        for ctl in [Ctl::FlipIcon, Ctl::FlipLegend, Ctl::ChangeIcon, Ctl::ChangeLegend] {
            assert!(out.contains(&Update::Visible { ctl, on: false }));
        }
        // Not state 3: End Turn and Stand off, the zones off.
        for ctl in [Ctl::EndTurn, Ctl::Stand, Ctl::PlayZone, Ctl::FlipZone] {
            assert!(out.contains(&Update::Enabled { ctl, on: false }), "{ctl:?}");
        }
    }

    /// board loop: a changed card, or one whose value is not 0, has its face set and the player's
    /// total retyped; the opponent's only on a change; the cache then equals the card, so the next refresh sets
    /// the unchanged cards with a 0 value nowhere.
    #[test]
    fn a_board_card_is_set_when_it_changed_or_has_a_value() {
        let mut d = Display::new();
        let mut g = game();
        g.a.add_to_board(2, 0, 3);
        g.b.add_to_board(0xc, 1, 2);
        let out = d.refresh(&mut g, &view(3));
        let faces: Vec<_> = out.iter().filter_map(|u| if let Update::Face { ctl, card } = u { Some((*ctl, *card)) } else { None }).collect();
        assert_eq!(faces, [(Ctl::PlrBoard(0), g.a.board[0]), (Ctl::NpcBoard(0), g.b.board[0])]);
        let tot = |c: Ctl| out.iter().find_map(|u| if let Update::Number { ctl, number } = u { (*ctl == c).then_some(*number) } else { None });
        assert_eq!(tot(Ctl::PlrTotal), Some(g.a.total()));
        assert_eq!(tot(Ctl::NpcTotal), Some(g.b.total()));
        // A second refresh: the player's card still has a value, so it is set again (and the total); the opponent's not.
        let out = d.refresh(&mut g, &view(3));
        let faces: Vec<_> = out.iter().filter_map(|u| if let Update::Face { ctl, .. } = u { Some(*ctl) } else { None }).collect();
        assert_eq!(faces, [Ctl::PlrBoard(0)]);
        assert!(out.iter().any(|u| matches!(u, Update::Number { ctl: Ctl::PlrTotal, .. })));
        assert!(!out.iter().any(|u| matches!(u, Update::Number { ctl: Ctl::NpcTotal, .. })));
    }

    /// A standing player's cards go grey, in any state up to 9; from 10 (the set over) nobody stands.
    #[test]
    fn standing_cards_are_grey_until_the_set_is_over() {
        let mut d = Display::new();
        let mut g = game();
        g.a.stand = 1;
        let grey = |out: &[Update]| out.iter().filter(|u| matches!(u, Update::Tint { grey: true, ctl: Ctl::PlrBoard(_) })).count();
        assert_eq!(grey(&d.refresh(&mut g, &view(3))), 9);
        assert_eq!(grey(&d.refresh(&mut g, &view(9))), 9);
        assert_eq!(grey(&d.refresh(&mut g, &view(10))), 0);
    }

    /// A hand card with a sign: its flip button enabled and shown, the legend labels shown; the value changer
    /// shows its change button and legend; the opponent's hand shows backs (-2), an empty slot as it is.
    #[test]
    fn the_hand_shows_its_signs_and_the_opponents_backs() {
        let mut d = Display::new();
        let mut g = game();
        g.a.hand[0] = Card::new(0xc);
        g.a.hand[1] = Card::new(0x16);
        g.a.hand[2] = Card::new(2);
        g.b.hand[0] = Card::new(3);
        let out = d.refresh(&mut g, &view(3));
        assert!(out.contains(&Update::Enabled { ctl: Ctl::Flip(0), on: true }) && out.contains(&Update::Visible { ctl: Ctl::Flip(0), on: true }));
        assert!(out.contains(&Update::Visible { ctl: Ctl::Change(0), on: false }));
        assert!(out.contains(&Update::Visible { ctl: Ctl::Flip(1), on: true }) && out.contains(&Update::Visible { ctl: Ctl::Change(1), on: true }));
        assert!(out.contains(&Update::Visible { ctl: Ctl::Flip(2), on: false }));
        for ctl in [Ctl::FlipIcon, Ctl::FlipLegend, Ctl::ChangeIcon, Ctl::ChangeLegend] {
            assert!(out.contains(&Update::Visible { ctl, on: true }), "{ctl:?}");
        }
        assert!(out.contains(&Update::Face { ctl: Ctl::NpcHand(0), card: Card { kind: -2, flag: 0, value: 0 } }));
        assert!(!out.iter().any(|u| matches!(u, Update::Face { ctl: Ctl::NpcHand(1), .. })), "an empty slot equals its cache");
        // The tint is white only in state 3.
        assert!(out.contains(&Update::Tint { ctl: Ctl::Hand(0), grey: false }));
        // The developer switch shows the card itself.
        let mut d = Display::new();
        let out = d.refresh(&mut g, &View { shows_hand: true, ..view(3) });
        assert!(out.contains(&Update::Face { ctl: Ctl::NpcHand(0), card: Card::new(3) }));
    }

    /// The buttons: End Turn and Stand when the player has not stood, in state 3 or 4 and mode 0; the play zone
    /// only in state 3 with something in hand and an active control; the flip zone with something in hand.
    #[test]
    fn the_buttons_follow_the_state() {
        let mut g = game();
        g.a.hand[0] = Card::new(1);
        let enabled = |out: &[Update], c: Ctl| out.iter().rev().find_map(|u| if let Update::Enabled { ctl, on } = u { (*ctl == c).then_some(*on) } else { None });
        for (state, turn) in [(2, false), (3, true), (4, true), (5, false)] {
            let mut d = Display::new();
            let out = d.refresh(&mut g, &view(state));
            assert_eq!(enabled(&out, Ctl::EndTurn), Some(turn), "state {state}");
            assert_eq!(enabled(&out, Ctl::Stand), Some(turn));
        }
        let mut d = Display::new();
        let out = d.refresh(&mut g, &View { active: Some(Ctl::Hand(0)), ..view(3) });
        assert_eq!(enabled(&out, Ctl::PlayZone), Some(true));
        assert_eq!(enabled(&out, Ctl::FlipZone), Some(true));
        let out = d.refresh(&mut g, &View { active: None, ..view(3) });
        assert_eq!(enabled(&out, Ctl::PlayZone), Some(false));
        // Mode 1 turns them all off.
        let out = d.refresh(&mut g, &View { mode: 1, active: Some(Ctl::Hand(0)), ..view(3) });
        for c in [Ctl::PlayZone, Ctl::FlipZone, Ctl::EndTurn, Ctl::Stand] {
            assert_eq!(enabled(&out, c), Some(false));
        }
        // A player who stood gets none.
        g.a.stand = 1;
        let out = d.refresh(&mut g, &view(3));
        assert_eq!(enabled(&out, Ctl::EndTurn), Some(false));
    }

    /// The end of RefreshDisplay: the active End Turn is cleared and set again (but not in states 6 and 7).
    #[test]
    fn the_active_end_turn_is_set_again() {
        let mut g = game();
        let mut d = Display::new();
        let out = d.refresh(&mut g, &View { active: Some(Ctl::EndTurn), ..view(3) });
        assert_eq!(&out[out.len() - 2..], [Update::Active(None), Update::Active(Some(Ctl::EndTurn))]);
        for state in [6, 7] {
            let out = d.refresh(&mut g, &View { active: Some(Ctl::EndTurn), ..view(state) });
            assert!(!out.iter().any(|u| matches!(u, Update::Active(_))));
        }
        let out = d.refresh(&mut g, &View { active: Some(Ctl::Stand), ..view(3) });
        assert!(!out.iter().any(|u| matches!(u, Update::Active(_))));
    }

    /// In state 10 the set marks: the score label at (sets won - 1), when it is 0 to 2.
    #[test]
    fn the_set_marks_are_filled_in_state_10() {
        let mut g = game();
        g.a.sets = 1;
        g.b.sets = 3;
        let mut d = Display::new();
        let out = d.refresh(&mut g, &view(10));
        assert!(out.contains(&Update::Fill { ctl: Ctl::PlrScore(0), resref: "pz_rounds_on" }));
        assert!(out.contains(&Update::Fill { ctl: Ctl::NpcScore(2), resref: "pz_rounds_on" }));
        g.a.sets = 0;
        g.b.sets = 4;
        let out = d.refresh(&mut g, &view(10));
        assert!(!out.iter().any(|u| matches!(u, Update::Fill { .. })));
        assert!(!d.refresh(&mut g, &view(9)).iter().any(|u| matches!(u, Update::Fill { .. })));
    }

    /// : the empty hand slots made unselectable (3 down to 0), the four buttons set to mode == 0.
    #[test]
    fn set_hand_enabled_marks_the_empty_slots() {
        let mut d = Display::new();
        d.hand[1] = Card::new(2);
        let out = d.set_hand_enabled(1);
        assert_eq!(d.selectable, [false, true, false, false]);
        assert_eq!(&out[..3], [Update::Selectable { slot: 3, on: false }, Update::Selectable { slot: 2, on: false }, Update::Selectable { slot: 0, on: false }]);
        assert_eq!(&out[3..], [Ctl::EndTurn, Ctl::Stand, Ctl::PlayZone, Ctl::FlipZone].map(|ctl| Update::Enabled { ctl, on: false }));
        let out = d.set_hand_enabled(0);
        assert!(out[3..].iter().all(|u| matches!(u, Update::Enabled { on: true, .. })));
    }

    fn links(out: &[Update], from: Ctl, dir: u8) -> Vec<Option<Ctl>> {
        out.iter().filter_map(|u| if let Update::Link { from: f, dir: d, to } = u { (*f == from && *d == dir).then_some(*to) } else { None }).collect()
    }

    /// : the last link set on each control is the straight row Stand - card 0.. card 3 - End Turn
    /// the flip buttons under their cards, and every card selectable again (SetHandEnabled marks the empty ones after).
    #[test]
    fn the_focus_links_make_a_row() {
        let mut d = Display::new();
        d.hand[0] = Card::new(1);
        d.hand[2] = Card::new(3);
        d.selectable[1] = false;
        let out = d.focus_links(None, 0);
        assert_eq!(d.selectable, [true; 4]);
        let last = |from, dir| links(&out, from, dir).pop().flatten();
        assert_eq!(last(Ctl::Hand(0), 1), Some(Ctl::Stand));
        assert_eq!(last(Ctl::Hand(0), 3), Some(Ctl::Hand(1)));
        assert_eq!(last(Ctl::Hand(1), 1), Some(Ctl::Hand(0)));
        assert_eq!(last(Ctl::Hand(3), 3), Some(Ctl::EndTurn));
        assert_eq!(last(Ctl::Stand, 3), Some(Ctl::Hand(0)));
        assert_eq!(last(Ctl::EndTurn, 1), Some(Ctl::Hand(3)));
        for i in 0..4u8 {
            assert_eq!(last(Ctl::Flip(i), 0), Some(Ctl::Hand(i)));
            assert_eq!(last(Ctl::Hand(i), 2), Some(Ctl::Flip(i)));
        }
        // The first pass cleared up and down links first, in the order 3, 2, 1, 0.
        let firsts: Vec<_> = out.iter().take(8).collect();
        assert_eq!(*firsts[0], Update::Link { from: Ctl::Hand(3), dir: 0, to: None });
        assert_eq!(*firsts[1], Update::Link { from: Ctl::Hand(3), dir: 2, to: None });
        assert_eq!(*firsts[6], Update::Link { from: Ctl::Hand(0), dir: 0, to: None });
    }

    /// The filled cards are linked in a ring first (the highest to the lowest, each to the one above): the
    /// links the straight row then overwrites.
    #[test]
    fn the_focus_links_ring_the_filled_cards_first() {
        let mut d = Display::new();
        d.hand[0] = Card::new(1);
        d.hand[2] = Card::new(3);
        d.hand[3] = Card::new(4);
        let out = d.focus_links(None, 0);
        let ring: Vec<_> = out.iter().filter(|u| matches!(u, Update::Link { dir: 1 | 3, from: Ctl::Hand(_), to: Some(Ctl::Hand(_)) })).take(6).cloned().collect();
        // 3 -> right to the lowest (0), 0's left to 3; then 2's right to 3, 3's left to 2; then 0's right to 2, 2's left to 0.
        assert_eq!(ring[0], Update::Link { from: Ctl::Hand(3), dir: 3, to: Some(Ctl::Hand(0)) });
        assert_eq!(ring[1], Update::Link { from: Ctl::Hand(0), dir: 1, to: Some(Ctl::Hand(3)) });
        assert_eq!(ring[2], Update::Link { from: Ctl::Hand(2), dir: 3, to: Some(Ctl::Hand(3)) });
        assert_eq!(ring[3], Update::Link { from: Ctl::Hand(3), dir: 1, to: Some(Ctl::Hand(2)) });
        assert_eq!(ring[4], Update::Link { from: Ctl::Hand(0), dir: 3, to: Some(Ctl::Hand(2)) });
        assert_eq!(ring[5], Update::Link { from: Ctl::Hand(2), dir: 1, to: Some(Ctl::Hand(0)) });
    }

    /// An active card that was emptied hands the focus to the lowest filled card in a mode other than 0, or to nothing.
    #[test]
    fn an_emptied_active_card_hands_the_focus_on() {
        let mut d = Display::new();
        d.hand[2] = Card::new(3);
        let out = d.focus_links(Some(Ctl::Hand(1)), 1);
        assert!(out.contains(&Update::Active(Some(Ctl::Hand(2)))));
        assert!(!d.focus_links(Some(Ctl::Hand(1)), 0).iter().any(|u| matches!(u, Update::Active(_))));
        let mut d = Display::new();
        assert!(d.focus_links(Some(Ctl::Hand(0)), 2).contains(&Update::Active(None)));
        assert!(!d.focus_links(Some(Ctl::Stand), 2).iter().any(|u| matches!(u, Update::Active(_))));
    }

    /// and : the timer -1, the colour zero; a flash is 0.8 s (0x3f4ccccd) in the colour given.
    #[test]
    fn a_flash_sets_the_timer_and_colour() {
        let mut b = Activated::new();
        assert_eq!((b.timer, b.pulse, b.enabled), (-1.0, [0.0; 3], true));
        b.flash(FLASH);
        assert_eq!(b.timer.to_bits(), 0x3f4c_cccd);
        assert_eq!(b.pulse, [0.4, 1.0, 1.0]);
    }

    /// : nothing while idle; a running flash mixes the grey and the pulse colour by
    /// (sin(t / 0.8 * 2 * pi * 3) + 1) / 2 (every step an f32 store); the last frame is the enabled colour.
    #[test]
    fn a_flash_pulses_then_returns_to_its_colour() {
        let mut b = Activated::new();
        assert_eq!(b.draw(0.016), None);
        b.flash(FLASH);
        let c = b.draw(0.2).expect("a colour");
        let timer = (f64::from(FLASH_SECONDS) - f64::from(0.2f32)) as f32;
        assert_eq!(b.timer, timer);
        let angle = ((f64::from(timer) / 0.800_000_011_920_929 * 2.0) * 3.141_592_741_012_573_2 * 3.0) as f32;
        let k = ((f64::from(f64::from(angle).sin() as f32) + 1.0) / 2.0) as f32;
        assert!((0.0..=1.0).contains(&k));
        for i in 0..3 {
            let want = ((f64::from(k) * f64::from(FLASH[i])) as f32) as f64 + f64::from((f64::from((1.0 - f64::from(k)) as f32) * f64::from(BUTTON_OFF[i])) as f32);
            assert_eq!(c[i], want as f32, "component {i}");
        }
        assert_eq!(b.colour, Some(c));
        // Run it out: the frame the timer goes below zero the enabled gold; then nothing more.
        let c = b.draw(1.0).expect("the last frame");
        assert_eq!(c, BUTTON_ON);
        assert!(b.timer < 0.0);
        assert_eq!(b.draw(0.016), None);
        // A disabled button runs out to the grey.
        let mut b = Activated::new();
        b.set_enabled(false, false);
        b.flash(FLASH);
        assert_eq!(b.draw(5.0), Some(BUTTON_OFF));
    }

    /// : with no flash running SetEnabled sets the colour (gold enabled, grey not) and the highlight call
    /// (on when enabled and under the mouse); during a flash it only sets the bit.
    #[test]
    fn set_enabled_colours_the_idle_button() {
        let mut b = Activated::new();
        assert_eq!(b.set_enabled(true, true), [ActivatedCall::Highlight(true)]);
        assert_eq!(b.colour, Some(BUTTON_ON));
        assert_eq!(b.set_enabled(true, false), [ActivatedCall::Highlight(false)]);
        assert_eq!(b.set_enabled(false, true), [ActivatedCall::Highlight(false)]);
        assert_eq!(b.colour, Some(BUTTON_OFF));
        assert!(!b.enabled);
        b.flash(FLASH);
        let before = b.colour;
        assert!(b.set_enabled(true, true).is_empty());
        assert_eq!(b.colour, before);
        assert!(b.enabled);
    }

    /// : the press position kept; the drag begins at 13 pixels either way
    /// (abs of the difference under 0xd in both axes keeps it a click); a card without a face or not draggable never.
    #[test]
    fn a_card_is_dragged_after_thirteen_pixels() {
        let mut m = Mouse { x: 100, y: 50, hover: 7, capture_kind: 1, capture: 7, dragged: 0 };
        let mut card = CardDrag { has_face: true, ..CardDrag::new() };
        mouse_down(&mut card, &m);
        assert_eq!(card.down, (100, 50));
        assert_eq!(captured_movement(7, &card, &mut m, 112, 62), 0);
        assert_eq!(m.dragged, 0, "12 pixels in both axes is still a click");
        assert_eq!(captured_movement(7, &card, &mut m, 100, 63), 0);
        assert_eq!(m.dragged, 7, "13 in y is a drag");
        // A drag in the other direction too.
        m.dragged = 0;
        captured_movement(7, &card, &mut m, 87, 50);
        assert_eq!(m.dragged, 7);
        // Not with the right button, not for a blank card, not when not draggable.
        for (kind, face, draggable) in [(4, true, true), (1, false, true), (1, true, false)] {
            m.dragged = 0;
            m.capture_kind = kind;
            let c = CardDrag { has_face: face, draggable, ..card };
            captured_movement(7, &c, &mut m, 200, 200);
            assert_eq!(m.dragged, 0);
        }
    }

    /// : the release of the dragged card clears the slot and drops; any other release clicks.
    #[test]
    fn the_release_of_a_dragged_card_drops() {
        let mut m = Mouse { dragged: 7, ..Mouse::default() };
        assert_eq!(mouse_up(7, &mut m), Up::Drop);
        assert_eq!(m.dragged, 0);
        assert_eq!(mouse_up(7, &mut m), Up::Click);
        m.dragged = 9;
        assert_eq!(mouse_up(7, &mut m), Up::Click);
        assert_eq!(m.dragged, 9);
    }

    /// : the card drawn centred on the mouse (C division), its label by the same shift; a card that
    /// does not hold the capture clears the slot instead.
    #[test]
    fn the_dragged_card_is_drawn_under_the_mouse() {
        let mut m = Mouse { capture: 7, capture_kind: 1, dragged: 7, ..Mouse::default() };
        let (button, label) = drag_extents(7, &mut m, [100, 200, 61, 41], [105, 203, 51, 31], 300, 400).expect("drawn");
        assert_eq!(button, [300 - 30, 400 - 20, 61, 41]);
        assert_eq!(label, [270 - 100 + 105, 380 - 200 + 203, 51, 31]);
        assert_eq!(m.dragged, 7);
        assert_eq!(drag_extents(8, &mut m, [0; 4], [0; 4], 1, 2), None);
        assert_eq!(m.dragged, 0);
        // A negative size divides toward zero.
        let mut m = Mouse { capture: 7, capture_kind: 1, ..Mouse::default() };
        assert_eq!(drag_extents(7, &mut m, [0, 0, -5, -7], [0, 0, 1, 1], 0, 0).unwrap().0, [2, 3, -5, -7]);
    }

    /// : the help by kind; blank for no card, an unowned card (count -1) under an available-card focus
    /// and any chosen-card focus.
    #[test]
    fn the_hover_help_by_kind() {
        let want = [(0, 0x1f5a2), (5, 0x1f5a2), (6, 0x1f5a3), (0xb, 0x1f5a3), (0xc, 0x1f5a4), (0x11, 0x1f5a4), (0x12, 0x1f5a7), (0x13, 0x1f5a6), (0x14, 0x1f5a8), (0x15, 0x1f5a9), (0x16, 0x1f5a5)];
        for (kind, strref) in want {
            assert_eq!(hover_help(kind, false, None, false), Help::Strref(strref), "kind {kind}");
        }
        for kind in [-1, -2, 0x17, 0x20, 99] {
            assert_eq!(hover_help(kind, false, None, false), Help::Blank, "kind {kind}");
        }
        assert_eq!(hover_help(3, true, Some(-1), false), Help::Blank);
        assert_eq!(hover_help(3, true, Some(0), false), Help::Strref(0x1f5a2));
        assert_eq!(hover_help(3, false, Some(-1), false), Help::Strref(0x1f5a2));
        assert_eq!(hover_help(3, false, None, true), Help::Blank);
    }

    /// jump table: accept 0x27 and 0x2d, back 0x28 and 0x2e, down 0x2f 0x32 0x3a 0x3b
    /// 0x3e 0x3f, up 0x30 0x31 0x39 0x3c 0x3d 0x40; the steps stop at 1 and at the maximum; a release does only the panel's.
    #[test]
    fn the_wager_popups_events() {
        use ScreenAct::*;
        let mut w = 5;
        assert_eq!(wager_input(0x2d, 1, &mut w, 9), [SetWager(5), Sound(0), PopModal, Remove, Panel(0x2d, 1)]);
        assert_eq!(wager_input(0x2e, 1, &mut w, 9), [Sound(0), AskQuit, Panel(0x2e, 1)]);
        for e in [0x2f, 0x32, 0x3a, 0x3b, 0x3e, 0x3f] {
            let mut w = 5;
            assert_eq!(wager_input(e, 1, &mut w, 9), [Sound(1), WagerText, Panel(e, 1)], "{e:#x}");
            assert_eq!(w, 4);
        }
        for e in [0x30, 0x31, 0x39, 0x3c, 0x3d, 0x40] {
            let mut w = 5;
            assert_eq!(wager_input(e, 1, &mut w, 9), [Sound(1), WagerText, Panel(e, 1)], "{e:#x}");
            assert_eq!(w, 6);
        }
        let mut w = 1;
        assert_eq!(wager_input(0x32, 1, &mut w, 9), [Panel(0x32, 1)]);
        let mut w = 9;
        assert_eq!(wager_input(0x31, 1, &mut w, 9), [Panel(0x31, 1)]);
        assert_eq!(wager_input(0x31, 0, &mut w, 10), [Panel(0x31, 0)]);
        assert_eq!(w, 9);
        // 0x33 and 0x34 (left, right) are no step: the table's 4.
        assert_eq!(wager_input(0x33, 1, &mut w, 10), [Panel(0x33, 1)]);
    }

    /// jump table: back 0x28 and 0x2e, 0x2a the clear, 0x35 and 0x36 the rows; 0xba
    /// picks 0x35 on a chosen card; the panel gets the event as it came.
    #[test]
    fn the_start_screens_events() {
        use ScreenAct::*;
        assert_eq!(start_input(0x28, 1, false, true), [Sound(0), AskQuit, Panel(0x28, 1)]);
        assert_eq!(start_input(0x2a, 1, false, true), [Sound(0), ClearChosen, Panel(0x2a, 1)]);
        assert_eq!(start_input(0x35, 1, true, false), [KeepChosen, FocusAvail, Sound(1), Panel(0x35, 1)]);
        assert_eq!(start_input(0x35, 1, false, true), [Panel(0x35, 1)]);
        assert_eq!(start_input(0x36, 1, false, true), [KeepAvail, FocusChosen, Sound(1), Panel(0x36, 1)]);
        assert_eq!(start_input(0x36, 1, false, false), [FocusChosen, Sound(1), Panel(0x36, 1)]);
        assert_eq!(start_input(0xba, 1, true, false), [KeepChosen, FocusAvail, Sound(1), Panel(0xba, 1)]);
        assert_eq!(start_input(0xba, 1, false, true), [KeepAvail, FocusChosen, Sound(1), Panel(0xba, 1)]);
        assert_eq!(start_input(0x29, 1, false, true), [Panel(0x29, 1)]);
        assert_eq!(start_input(0x28, 0, false, true), [Panel(0x28, 0)]);
        assert_eq!(start_focus(0x1000, 0x1000 + 0x6d50 + 3 * 0x334, 3), (true, false));
        assert_eq!(start_focus(0x1000, 0x1000 + 0x1b0 + 0x17 * 0x334, 0x17), (false, true));
        assert_eq!(start_focus(0x1000, 0x1000 + 0x6d50 + 3 * 0x334, 4), (false, false));
        assert_eq!(start_focus(0x1000, 0x1000 + 0x1b0 + 3 * 0x334, 3), (false, true));
        assert_eq!(start_focus(0x1000, 0x1000 + 0x6d50 + 10 * 0x334, 10), (false, false));
    }
}
