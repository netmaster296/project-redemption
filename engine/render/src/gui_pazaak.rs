//! The screen's own logic lives in tsl-render's `pazaak_display.rs` (RefreshDisplay with its cards'
//! caches, SetHandEnabled, the focus links, the activated buttons' pulse, the cards' drag, the hover
//! help) and gui_tutorial.rs; this file puts
//! them on the controls: the windows are message boxes (confirm_p), OK and Cancel by click, Enter and Esc.
//! What is still the standalone's: the sounds by resref (logged; the GUI sound rows play).

use std::collections::HashMap;

use tsl_gui::obj::manager as mgr;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_gui::mem::MemWorld;
use tsl_pazaak::deck;
use tsl_pazaak::{Card, EMPTY, Effect, HandControl, MsgBox, Pazaak, Sequence};
use tsl_render::pazaak_display::{self as pd, Activated, CardDrag, Ctl, Display, Help, Mouse, Update, Up, View};
use tsl_sim::pazaak::Open;
use tsl_sim::script::Runner;

use tsl_render::gui_controls::SpeedButton;

use crate::gui::{Controls, ResHost};
use crate::gui_menu::{self, Panel};
use crate::gui_tutorial::{self, Tutorial};
use crate::menu_data;

const GREY: [f32; 3] = pd::GREY;
const WHITE: [f32; 3] = pd::WHITE;

/// The sign key's event (0x44), which the game's constructor registers on the hand cards.
pub const EV_SIGN: u32 = 0x44;

/// The CRT's rand: the game's numbers.
#[derive(Clone, Debug)]
pub struct Crt(pub u32);

impl Crt {
    pub fn next(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.0 >> 16) & 0x7fff) as i32
    }
}

/// What a message box's OK does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    /// Nothing (a notice).
    Notice,
    /// : the side deck accepted, the game begins.
    Begin,
    Forfeit,
    /// : the set's message read.
    SetOver,
}

struct Message {
    panel: u32,
    ok: u32,
    cancel: u32,
    then: Then,
}

struct Wager {
    p: Panel,
    current: i32,
    max: i32,
    /// BTN_LESS or BTN_MORE held by the mouse: its tag and its CSWGuiSpeedButton words (the constructor's 0.5 s first delay,
    /// then 0x3d888889, a fifteenth of a second, between the steps).
    held: Option<(String, SpeedButton)>,
}

/// The popup's speed buttons after its constructor: the interval 0x3d888889 it sets after the load, the first
/// delay 0.5 (0x3f000000).
fn speed_button() -> SpeedButton {
    SpeedButton { interval: f32::from_bits(0x3d88_8889), delay: 0.5, timer: 0.0, flags: 0 }
}

/// The event a speed button's step (0x16256) sends the popup: BTN_LESS's 0x2f, BTN_MORE's 0x30.
fn speed_event(tag: &str) -> Option<u32> {
    match tag {
        "BTN_LESS" => Some(0x2f),
        "BTN_MORE" => Some(0x30),
        _ => None,
    }
}

struct Start {
    p: Panel,
    /// The cards left to choose from, by kind (the party table's counts; -1: none, shown blank).
    avail: [i32; 24],
    chosen: [Card; 10],
    can_accept: bool,
    game: Pazaak,
    open: Open,
    wager: Option<Wager>,
    /// The control that was active when the hover help last ran (event 0 fires when it changes).
    last_active: u32,
    /// and : the chosen row's and the available row's kept control (the constructor's first chosen card and
    /// first available card), for virtual method's 0x35 and 0x36.
    kept: (u32, u32),
}

struct Game {
    p: Panel,
    seq: Sequence,
    message: Option<u32>,
    display: Display,
    /// End Turn, Stand and the two zones the .gui does not have (0x7b10, 0x7cf0, 0x7ed0, 0x80b0).
    buttons: [Activated; 4],
}

enum Which {
    Start(Box<Start>),
    Game(Box<Game>),
}

/// The tutorial window as ShowHelp and its calls leave it: the buttons' texts, the page shown, and the panel
/// once it is up.
#[derive(Clone, Debug, Default)]
struct Win {
    allow_cancel: bool,
    confirm: Option<u32>,
    cancel: Option<u32>,
    text: u32,
    panel: Option<(u32, u32, u32)>,
}

/// The pazaak screens: one at a time over the scene, the way CGuiInGame adds them (AddPanel(panel, 3, 1)).
pub struct PazaakUi {
    which: Option<Which>,
    msg: Option<Message>,
    /// The Tutorial of the screen up (CSWGuiTutorial: each screen has its own) and the window it shows.
    tut: Tutorial,
    win: Win,
    /// The cards' drag words by control.
    drags: HashMap<u32, CardDrag>,
    rng: Crt,
    pub(crate) log: Vec<String>,
    /// The game's end, for the viewer to hand to `tsl_sim::pazaak::finish`: (won, the wager).
    finished: Option<(bool, i32)>,
}

fn play(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}

const START_LOADS: [&str; 2] = ["LBL_TITLE", "LBL_HELP"];

fn start_tags() -> Vec<String> {
    let mut t: Vec<String> = START_LOADS.iter().map(|s| s.to_string()).collect();
    t.extend(["BTN_ATEXT", "BTN_CLEARCARDS", "LBL_LTEXT", "LBL_RTEXT"].map(String::from));
    for i in 0..10 {
        t.push(format!("BTN_CHOSEN{i}"));
        t.push(format!("LBL_CHOSEN{i}"));
    }
    for i in 0..24 {
        let (r, c) = (i / 6, i % 6);
        t.push(format!("BTN_AVAIL{r}{c}"));
        t.push(format!("LBL_AVAIL{r}{c}"));
        t.push(format!("LBL_AVAILNUM{r}{c}"));
    }
    t
}

fn build(w: &mut MemWorld<ResHost>, gui: &str, tags: &[String]) -> Res<Panel> {
    let loads: Vec<(&str, u32)> = tags.iter().map(|t| (t.as_str(), 1)).collect();
    let p = gui_menu::build(w, gui, &loads)?;
    card_load(w, &p)?;
    Ok(p)
}

/// CSWGuiPazaakCard::Load on the start screen's cards: the button's load, then
/// CSWGuiBorderParams::SetPulsingAlpha(1, 0, 1) on its highlight border's parameters ( + 0x14 = : the framework
/// loaded the cards as buttons; this is what their own class adds). The game screen's cards are CSWGuiPazaakCards whose
/// Load is the class's own (pazaak_card.rs, gui_pazaak_screen.rs).
fn card_load(w: &mut MemWorld<ResHost>, p: &Panel) -> Res<()> {
    for (tag, _, c) in &p.controls {
        if tag.starts_with("BTN_") && card_key(tag).as_deref() == Some(tag.as_str()) {
            w.tcall(0x0041_49f0, c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS, &[1, 0, 1])?;
        }
    }
    w.reset_scratch();
    Ok(())
}

/// : a card control shown as this card: the frame on the button, the face on the label. A kind
/// under 0 or over 0x20 has no text; its frame is empty for -1 and the card's back for any other (the
/// switch's default: -2 is the opponent's hidden hand).
fn set_card(w: &mut MemWorld<ResHost>, p: &Panel, button: &str, label: &str, kind: i32, flag: i32, value: i32) -> Res<()> {
    let (text, frame) = pd::face(kind, flag, value);
    gui_menu::set_text(w, p, label, &text)?;
    gui_menu::set_fill(w, p, button, frame)
}

fn set_enabled(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, on: bool) -> Res<()> {
    if let Some(c) = p.get(tag) {
        w.vcall(c, gui_menu::V_SET_ENABLED, &[u32::from(on)])?;
        w.reset_scratch();
    }
    Ok(())
}

/// The button tag of the card a control belongs to (a card's face label, and a start card's count label, are parts of
/// it), None for any other control.
fn card_key(tag: &str) -> Option<String> {
    let t = tag.to_ascii_uppercase();
    let rest = t.strip_prefix("BTN_").or_else(|| t.strip_prefix("LBL_"))?;
    let rest = match rest.strip_prefix("AVAILNUM") {
        Some(r) => format!("AVAIL{r}"),
        None => rest.to_string(),
    };
    let numbered = |p: &str, digits: usize| rest.strip_prefix(p).is_some_and(|r| r.len() == digits && r.chars().all(|c| c.is_ascii_digit()));
    (numbered("AVAIL", 2) || numbered("CHOSEN", 1) || numbered("PLR", 1) || numbered("NPC", 1) || numbered("PLRSIDE", 1) || numbered("NPCSIDE", 1)).then(|| format!("BTN_{rest}"))
}

/// The button and label tags of a card control.
fn card_tags(ctl: Ctl) -> Option<(String, String)> {
    let b = ctl.tag()?;
    let l = b.replacen("BTN_", "LBL_", 1);
    matches!(ctl, Ctl::PlrBoard(_) | Ctl::NpcBoard(_) | Ctl::Hand(_) | Ctl::NpcHand(_)).then_some((b, l))
}

/// The four activated buttons' places in `Game::buttons`.
fn button_index(ctl: Ctl) -> Option<usize> {
    match ctl {
        Ctl::EndTurn => Some(0),
        Ctl::Stand => Some(1),
        Ctl::PlayZone => Some(2),
        Ctl::FlipZone => Some(3),
        _ => None,
    }
}

/// Applies one of RefreshDisplay's (or SetHandEnabled's, or the focus links') calls to the controls.
fn apply_update(w: &mut MemWorld<ResHost>, g: &mut Game, u: &Update) -> Res<()> {
    match u {
        Update::Face { ctl, card } => {
            if let Some((b, l)) = card_tags(*ctl) {
                set_card(w, &g.p, &b, &l, card.kind, card.flag, card.value)?;
            }
        }
        Update::Tint { ctl, grey } => {
            if let Some((b, l)) = card_tags(*ctl) {
                gui_menu::set_color(w, &g.p, &l, if *grey { GREY } else { WHITE })?;
                if let Some(btn) = g.p.get(&b) {
                    let card_tint = if *grey { [0.46, 0.46, 0.46] } else { WHITE };
                    for (i, v) in card_tint.into_iter().enumerate() {
                        w.wf32(btn + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * i as u32, v)?;
                    }
                }
            }
        }
        Update::Enabled { ctl, on } => {
            if let Some(i) = button_index(*ctl) {
                let tag = ctl.tag();
                if let Some(tag) = &tag {
                    set_enabled(w, &g.p, tag, *on)?;
                }
                let hover = w.r32(w.manager + mgr::HOVER)?;
                let under = tag.as_ref().and_then(|t| g.p.get(t)).is_some_and(|c| c == hover);
                let idle = g.buttons[i].set_enabled(*on, under);
                if !idle.is_empty() {
                    if let (Some(tag), Some(colour)) = (&tag, g.buttons[i].colour) {
                        gui_menu::set_color(w, &g.p, tag, colour)?;
                    }
                    // virtual method: on when the button is enabled and under the mouse.
                    if let Some(c) = tag.as_ref().and_then(|t| g.p.get(t)) {
                        for call in &idle {
                            let pd::ActivatedCall::Highlight(on) = call;
                            w.vcall(c, gui_menu::V_SET_ACTIVE, &[u32::from(*on)])?;
                            w.reset_scratch();
                        }
                    }
                }
            } else if let Some(tag) = ctl.tag() {
                set_enabled(w, &g.p, &tag, *on)?;
            }
        }
        Update::Visible { ctl, on } => {
            if let Some(tag) = ctl.tag() {
                gui_menu::set_visible(w, &g.p, &tag, *on)?;
            }
        }
        Update::Number { ctl, number } => {
            if let Some(tag) = ctl.tag() {
                gui_menu::set_text(w, &g.p, &tag, number.to_string().as_bytes())?;
            }
        }
        Update::Fill { ctl, resref } => {
            if let Some(tag) = ctl.tag() {
                gui_menu::set_fill(w, &g.p, &tag, resref)?;
            }
        }
        Update::Active(c) => {
            let at = c.and_then(|c| c.tag()).and_then(|t| g.p.get(&t)).unwrap_or(0);
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, g.p.panel, &[at, 0])?;
            w.reset_scratch();
        }
        Update::Link { from, dir, to } => {
            let f = from.tag().and_then(|t| g.p.get(&t));
            if let Some(f) = f {
                let at = to.and_then(|c| c.tag()).and_then(|t| g.p.get(&t)).unwrap_or(0);
                w.w32(f + tsl_gui::obj::navigable::MOVE + 4 * u32::from(*dir), at)?;
            }
        }
        Update::Highlights(c) => {
            if let Some(f) = c.tag().and_then(|t| g.p.get(&t)) {
                w.wbits(f + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::HIGHLIGHTS, tsl_gui::obj::control::HIGHLIGHTS)?;
            }
        }
        Update::Selectable { slot, on } => {
            if let Some(card) = Ctl::Hand(*slot).tag().and_then(|t| g.p.get(&t)) {
                w.w32(card + pd::at::SELECTABLE, u32::from(*on))?;
            }
        }
    }
    Ok(())
}

/// The panel's active control as one of the ones RefreshDisplay and the links name.
fn active_ctl(w: &mut MemWorld<ResHost>, g: &Game) -> Res<Option<Ctl>> {
    let a = w.r32(g.p.panel + tsl_gui::obj::panel::ACTIVE)?;
    if a == 0 {
        return Ok(None);
    }
    let mut named = vec![Ctl::EndTurn, Ctl::Stand];
    named.extend((0..4).map(Ctl::Hand));
    named.extend((0..4).map(Ctl::Flip));
    for c in named {
        if c.tag().and_then(|t| g.p.get(&t)) == Some(a) {
            return Ok(Some(c));
        }
    }
    Ok(Some(Ctl::Other))
}

impl PazaakUi {
    pub fn new(seed: u32) -> PazaakUi {
        PazaakUi { which: None, msg: None, tut: gui_tutorial::tutorial().0, win: Win::default(), drags: HashMap::new(), rng: Crt(seed), log: Vec::new(), finished: None }
    }

    pub fn is_open(&self) -> bool {
        self.which.is_some()
    }

    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The game's end once there is one: (won, wager).
    pub fn take_finished(&mut self) -> Option<(bool, i32)> {
        self.finished.take()
    }

    pub fn panels(&self) -> Vec<u32> {
        let mut v = match &self.which {
            Some(Which::Start(s)) => {
                let mut v = vec![s.p.panel];
                if let Some(wg) = &s.wager {
                    v.push(wg.p.panel);
                }
                v
            }
            Some(Which::Game(g)) => vec![g.p.panel],
            None => Vec::new(),
        };
        if let Some(m) = &self.msg {
            v.push(m.panel);
        }
        if let Some((p, _, _)) = self.win.panel {
            v.push(p);
        }
        v
    }

    /// The controls of the panel on top.
    pub fn controls(&self) -> Controls {
        if let Some((_, ok, cancel)) = self.win.panel {
            return vec![("BTN_OK".into(), Class::Button, ok), ("BTN_CANCEL".into(), Class::Button, cancel)];
        }
        if let Some(m) = &self.msg {
            return vec![("BTN_OK".into(), Class::Button, m.ok), ("BTN_CANCEL".into(), Class::Button, m.cancel)];
        }
        match &self.which {
            Some(Which::Start(s)) => match &s.wager {
                Some(wg) => wg.p.controls.clone(),
                None => s.p.controls.clone(),
            },
            Some(Which::Game(g)) => g.p.controls.clone(),
            None => Vec::new(),
        }
    }

    fn top_panel(&self) -> u32 {
        self.panels().last().copied().unwrap_or(0)
    }

    // --- opening ---------------------------------------------------------------------------

    /// CSWGuiPazaakStart: the game made, the opponent's side deck picked, the
    /// panel built, the wager popup up first when there is a wager.
    pub fn open(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, tables: &mut menu_data::Tables, open: Open) -> Res<()> {
        if self.which.is_some() {
            return Ok(());
        }
        let mut game = Pazaak::new();
        game.wager = open.max_wager;
        game.opponent = open.opponent;
        if open.max_wager > 0 {
            game.wager = 1;
        }
        // CSWPazaak::LoadInitialSideDeck(opponentPazaakDeck, ten), then ChooseSidedeck on the opponent.
        let rows = tables.rows(&w.host, "pazaakdecks");
        let cells: Vec<Vec<String>> = (0..rows.max(0)).map(|row| (0..10).map(|i| String::from_utf8_lossy(&tables.string(&w.host, "pazaakdecks", row, &format!("card{i}"))).into_owned()).collect()).collect();
        let cell = |row: i32, i: usize| cells.get(row as usize).and_then(|r| r.get(i)).cloned().unwrap_or_default();
        let mut rng = self.rng.clone();
        let mut ten = deck::load_initial_side_deck(open.deck, rows, &cell, &mut || rng.next());
        game.b.choose_sidedeck(&mut ten, &mut || rng.next());
        self.rng = rng;
        let p = build(w, "pazaaksetup_p", &start_tags())?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, 3, 1])?;
        play(w, 4);
        w.reset_scratch();
        let kept = (p.get("BTN_CHOSEN0").unwrap_or(0), p.get("BTN_AVAIL00").unwrap_or(0));
        let mut s = Start { p, avail: [0; 24], chosen: [EMPTY; 10], can_accept: false, game, open: open.clone(), wager: None, last_active: 0, kept };
        if open.max_wager > 0 {
            let wp = build(w, "pazaakwager_p", &["LBL_TITLE", "LBL_MAXIMUM", "LBL_WAGERVAL", "BTN_LESS", "BTN_MORE", "BTN_WAGER", "BTN_QUIT", "LBL_BAR1", "LBL_BG"].map(String::from))?;
            w.tcall(gui_menu::F_ADD_PANEL, m, &[wp.panel, 1, 1])?;
            w.reset_scratch();
            let credits = party_credits(runner);
            let mut lead = w.host.talk(0x96c8);
            if !lead.ends_with(b" ") {
                lead.push(b' ');
            }
            let text = [lead, credits.to_string().into_bytes(), b" ".to_vec(), { let mut t = w.host.talk(0x7e41); if !t.ends_with(b" ") { t.push(b' '); } t }, open.max_wager.to_string().into_bytes()].concat();
            gui_menu::set_text(w, &wp, "LBL_MAXIMUM", &text)?;
            gui_menu::set_text(w, &wp, "LBL_WAGERVAL", open.max_wager.to_string().as_bytes())?;
            s.wager = Some(Wager { p: wp, current: open.max_wager, max: open.max_wager, held: None });
            self.log.push(format!("pazaak: wager popup, up to {} (credits {credits})", open.max_wager));
        }
        self.which = Some(Which::Start(Box::new(s)));
        self.tut = gui_tutorial::tutorial().0;
        self.tut.enabled = open.tutorial;
        self.win = Win::default();
        self.fill_start(w, runner)?;
        // virtual method ends with ShowMultipleHelp(0x96e3, 0x96e4, 0x96e5) on the screen's own
        // CSWGuiTutorial: ShowMultipleHelp does nothing while the enabled word is 0.
        self.show_multiple(w, runner, &[0x96e3, 0x96e4, 0x96e5])?;
        Ok(())
    }

    /// CSWGuiPazaakStart::virtual method's fill: the party table's counts and side deck.
    fn fill_start(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner) -> Res<()> {
        let Some(Which::Start(s)) = &mut self.which else { return Ok(()) };
        let (counts, side): (Vec<i64>, Vec<i64>) = match runner.server.party.table.as_ref() {
            Some(t) => (t.pazaak_cards.clone(), t.pazaak_side_deck.clone()),
            None => (vec![0; 23], vec![-1; 10]),
        };
        let side_at = |i: usize| side.get(i).copied().unwrap_or(-1) as i32;
        for i in 0..24 {
            // Only 23 side-deck card kinds (0..23) exist; slot 23 (BTN_AVAIL35) is unused and
            // must stay blank/disabled rather than leaking `side_at(0)` as a bogus main-deck card.
            let n = if i < 23 { counts.get(i).copied().unwrap_or(0) as i32 } else { 0 };
            s.avail[i] = if n == 0 { -1 } else { n };
            if n == 0 {
                // on the card: a card the player doesn't own is blank.
                let (r, c) = (i / 6, i % 6);
                set_card(w, &s.p, &format!("BTN_AVAIL{r}{c}"), &format!("LBL_AVAIL{r}{c}"), -1, 0, 0)?;
            }
        }
        s.can_accept = true;
        for i in 0..10 {
            let kind = side_at(i);
            s.chosen[i] = Card::new(kind);
            if !(0..23).contains(&kind) || s.avail.get(kind as usize).is_none_or(|&n| n < 1) {
                s.chosen[i] = EMPTY;
            } else {
                s.avail[kind as usize] -= 1;
            }
            if s.chosen[i].kind < 0 {
                s.can_accept = false;
            }
        }
        let p = &s.p;
        for i in 0..24 {
            let (r, c) = (i / 6, i % 6);
            let n = s.avail[i];
            let text = if n < 0 { Vec::new() } else { n.to_string().into_bytes() };
            gui_menu::set_text(w, p, &format!("LBL_AVAILNUM{r}{c}"), &text)?;
            if n <= 0 {
                gui_menu::set_color(w, p, &format!("LBL_AVAIL{r}{c}"), GREY)?;
                set_enabled(w, p, &format!("BTN_AVAIL{r}{c}"), false)?;
            }
        }
        for i in 0..10 {
            let c = s.chosen[i];
            set_card(w, p, &format!("BTN_CHOSEN{i}"), &format!("LBL_CHOSEN{i}"), c.kind, 0, 0)?;
        }
        self.accept_button(w)
    }

    /// : the Accept button follows whether ten cards are chosen.
    fn accept_button(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(Which::Start(s)) = &self.which else { return Ok(()) };
        set_enabled(w, &s.p, "BTN_ATEXT", s.can_accept)?;
        let colour = if s.can_accept { WHITE } else { GREY };
        gui_menu::set_color(w, &s.p, "BTN_ATEXT", colour)
    }

    /// : the card of kind `kind` into chosen slot `at` (the first free when negative).
    fn choose(&mut self, w: &mut MemWorld<ResHost>, kind: usize, at: i32) -> Res<bool> {
        let Some(Which::Start(s)) = &mut self.which else { return Ok(false) };
        if kind >= 23 || s.avail[kind] <= 0 {
            return Ok(false);
        }
        let mut at = at;
        if at < 0 {
            at = s.chosen.iter().position(|c| c.kind < 0).map_or(10, |i| i as i32);
        }
        if at >= 10 {
            return Ok(false);
        }
        s.chosen[at as usize] = Card::new(kind as i32);
        s.avail[kind] -= 1;
        let (r, c) = (kind / 6, kind % 6);
        let n = s.avail[kind];
        gui_menu::set_text(w, &s.p, &format!("LBL_AVAILNUM{r}{c}"), n.to_string().as_bytes())?;
        if n == 0 {
            gui_menu::set_color(w, &s.p, &format!("LBL_AVAIL{r}{c}"), GREY)?;
            set_enabled(w, &s.p, &format!("BTN_AVAIL{r}{c}"), false)?;
        }
        set_card(w, &s.p, &format!("BTN_CHOSEN{at}"), &format!("LBL_CHOSEN{at}"), kind as i32, 0, 0)?;
        s.can_accept = s.chosen.iter().all(|c| c.kind >= 0);
        self.accept_button(w)?;
        Ok(true)
    }

    /// : chosen slot `at` emptied, its card back among the available ones.
    fn unchoose(&mut self, w: &mut MemWorld<ResHost>, at: usize) -> Res<bool> {
        let Some(Which::Start(s)) = &mut self.which else { return Ok(false) };
        let kind = s.chosen[at].kind;
        if !(0..23).contains(&kind) {
            return Ok(false);
        }
        s.can_accept = false;
        s.chosen[at] = EMPTY;
        s.avail[kind as usize] += 1;
        let (r, c) = (kind as usize / 6, kind as usize % 6);
        gui_menu::set_text(w, &s.p, &format!("LBL_AVAILNUM{r}{c}"), s.avail[kind as usize].to_string().as_bytes())?;
        gui_menu::set_color(w, &s.p, &format!("LBL_AVAIL{r}{c}"), WHITE)?;
        set_enabled(w, &s.p, &format!("BTN_AVAIL{r}{c}"), true)?;
        set_card(w, &s.p, &format!("BTN_CHOSEN{at}"), &format!("LBL_CHOSEN{at}"), -1, 0, 0)?;
        self.accept_button(w)?;
        Ok(true)
    }

    // --- the game --------------------------------------------------------------------------

    /// : the side deck stored in the party table, the four cards drawn from it, the
    /// start screen away, CSWGuiPazaakGame made and added.
    fn begin(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner) -> Res<()> {
        let Some(Which::Start(s)) = self.which.take() else { return Ok(()) };
        let mut s = *s;
        if let Some(t) = runner.server.party.table.as_mut() {
            t.pazaak_side_deck = s.chosen.iter().map(|c| i64::from(c.kind)).collect();
        }
        let mut rng = self.rng.clone();
        let mut ten = s.chosen;
        s.game.a.choose_sidedeck(&mut ten, &mut || rng.next());
        self.rng = rng;
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[s.p.panel])?;
        w.reset_scratch();
        // ~CSWGuiPazaakCard clears the manager's when it holds the card: no id of a removed card stays.
        self.put_dragged(w, 0)?;
        // CSWGuiPazaakGame's constructor (pazaak_ctor.rs: the cards are CSWGuiPazaakCards, the player's nine board
        // cards disabled and not draggable, the opponent's mouse-transparent, the hand cards' events).
        let p = crate::gui_pazaak_screen::build_game(w, s.open.tutorial, s.open.opponent)?;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[p.panel, 3, 1])?;
        w.reset_scratch();
        self.log.push(format!("pazaak: game begins, wager {}, hand {:?}, opponent's hand {:?}", s.game.wager, s.game.a.hand.map(|c| c.kind), s.game.b.hand.map(|c| c.kind)));
        let mut seq = Sequence::new(s.game, s.open.tutorial);
        let mut fx = Vec::new();
        // virtual method: StartNewGame, the fourth hand card active, the name, the focus links (the panel's own
        // virtual method ran in AddPanel: the game's dispatch table has the base class's there).
        seq.open(&mut fx);
        self.tut = gui_tutorial::tutorial().0;
        // The game's constructor stores PlayPazaak's showTutorial, which is the
        // tutorial's enabled word (0x8c58 + 0x9d8): ShowHelp and ShowMultipleHelp do nothing while it is 0.
        self.tut.enabled = s.open.tutorial;
        self.win = Win::default();
        self.which = Some(Which::Game(Box::new(Game { p, seq, message: None, display: Display::new(), buttons: [Activated::new(); 4] })));
        self.apply(w, runner, fx)?;
        if let Some(Which::Game(g)) = &self.which
            && s.open.opponent != 0x7f00_0000
        {
            let n = gui_menu::member_name(runner, s.open.opponent);
            if !n.is_empty() {
                gui_menu::set_text(w, &g.p, "LBL_NPCNAME", n.as_bytes())?;
            }
        }
        Ok(())
    }

    fn focus_links(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(Which::Game(g)) = &mut self.which else { return Ok(()) };
        let active = active_ctl(w, g)?;
        let ups = g.display.focus_links(active, g.seq.mode);
        for u in &ups {
            apply_update(w, g, u)?;
        }
        Ok(())
    }

    /// RefreshDisplay: the boards, the hands, the totals, the sets won and the buttons, as the
    /// game's dirty-block update (pazaak_display.rs).
    fn refresh(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(Which::Game(g)) = &mut self.which else { return Ok(()) };
        let active = active_ctl(w, g)?;
        let view = View { state: g.seq.state, mode: g.seq.mode, active, shows_hand: false };
        let ups = g.display.refresh(&mut g.seq.game, &view);
        for u in &ups {
            apply_update(w, g, u)?;
        }
        Ok(())
    }

    /// SetHandEnabled: the empty slots unselectable, the four buttons set, the display refreshed.
    fn hand_enabled(&mut self, w: &mut MemWorld<ResHost>, mode: i32) -> Res<()> {
        let Some(Which::Game(g)) = &mut self.which else { return Ok(()) };
        let ups = g.display.set_hand_enabled(mode);
        for u in &ups {
            apply_update(w, g, u)?;
        }
        self.refresh(w)
    }

    /// Effects applied: sounds played, lights set, messages put up, the tutorial windows shown.
    fn apply(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, fx: Vec<Effect>) -> Res<()> {
        for e in fx {
            match e {
                Effect::Lights(player) => {
                    if let Some(Which::Game(g)) = &self.which {
                        let (plr, npc) = tsl_pazaak::sequence::light_fills(player);
                        gui_menu::set_fill(w, &g.p, "LBL_PLRTURN", plr)?;
                        gui_menu::set_fill(w, &g.p, "LBL_NPCTURN", npc)?;
                    }
                }
                Effect::Sound(name) => {
                    self.log.push(format!("pazaak: sound {name}"));
                    crate::ui_audio::with(|a| {
                        a.one_shot_2d(name, tsl_audio::levels::group::SINGLE_SHOT_GLOBAL);
                    });
                }
                Effect::GuiSound(row) => play(w, row),
                Effect::Tutorial(id) => self.show_help(w, runner, id)?,
                Effect::TutorialBeside(at) => self.tut_beside(w, at)?,
                Effect::TutorialPages(pages) => self.show_multiple(w, runner, pages)?,
                Effect::HandEnabled(mode) => self.hand_enabled(w, mode)?,
                Effect::Refocus => {
                    // The panel's virtual method, then SetActiveControl (+8) with 0 and with it.
                    if let Some(Which::Game(g)) = &self.which {
                        let p = g.p.panel;
                        let was = w.vcall(p, 0x44, &[])?;
                        w.vcall(p, 8, &[0, 0])?;
                        w.vcall(p, 8, &[was, 0])?;
                        w.reset_scratch();
                    }
                }
                Effect::Refresh => self.refresh(w)?,
                Effect::FocusLinks => self.focus_links(w)?,
                Effect::Activate(at) => {
                    if let Some(Which::Game(g)) = &self.which {
                        let p = g.p.panel;
                        w.vcall(p, 8, &[p + at, 0])?;
                        w.reset_scratch();
                    }
                }
                Effect::Unselect(slot) => {
                    // The card's (the display keeps it: Update::Selectable), then its SetActive(0).
                    if let Some(Which::Game(g)) = &mut self.which
                        && let Ok(i) = usize::try_from(slot)
                        && i < 4
                    {
                        g.display.selectable[i] = false;
                        let card = g.p.panel + pd::at::HAND + slot as u32 * pd::at::CARD;
                        w.w32(card + pd::at::SELECTABLE, 0)?;
                        w.vcall(card, gui_menu::V_SET_ACTIVE, &[0])?;
                        w.reset_scratch();
                    }
                }
                Effect::Flash(at, colour) => {
                    if let Some(Which::Game(g)) = &mut self.which {
                        let i = [pd::at::END_TURN, pd::at::STAND, pd::at::PLAY_ZONE, pd::at::FLIP_ZONE].iter().position(|&o| o == at);
                        if let Some(i) = i {
                            g.buttons[i].flash(if colour == tsl_pazaak::sequence::RED { tsl_render::gui_colours::RED } else { pd::FLASH });
                        }
                    }
                }
                Effect::Message(_, strref) => {
                    if let Some(Which::Game(g)) = &mut self.which {
                        g.message = Some(strref);
                    }
                }
                // The box is built when it goes up (`message`): its colours, callback and cancel button there.
                // The viewer draws its panels itself.
                Effect::InGameGui | Effect::AllowCancel(..) | Effect::Callback(..) | Effect::BoxColours(_) | Effect::PanelAdded | Effect::PanelDraw(_) => {}
                Effect::ShowMessage(b) => {
                    let strref = match &mut self.which {
                        Some(Which::Game(g)) => g.message.take(),
                        _ => None,
                    };
                    if let Some(s) = strref {
                        self.message(w, s, if b == MsgBox::Own { Then::SetOver } else { Then::Forfeit })?;
                    }
                }
                Effect::RemovePending => {
                    if let Some(Which::Game(g)) = &self.which {
                        w.wbits(g.p.panel + tsl_gui::obj::panel::FLAGS, 0x380, 0x200)?;
                    }
                }
                Effect::PlayerName => {
                    let name = menu_data::party(runner).first().map(|&id| gui_menu::member_name(runner, id)).unwrap_or_default();
                    if let Some(Which::Game(g)) = &self.which {
                        gui_menu::set_text(w, &g.p, "LBL_PLRNAME", name.as_bytes())?;
                    }
                }
                Effect::PanelInput(e, d) => {
                    if let Some(Which::Game(g)) = &self.which {
                        let p = g.p.panel;
                        w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, p, &[e, d])?;
                        w.reset_scratch();
                    }
                }
                Effect::Achievement(n) => self.log.push(format!("pazaak: achievement_{n}")),
                Effect::Finish { won } => self.finish(w, won)?,
            }
        }
        Ok(())
    }

    /// The match over: DoHillClimbing(won, wager, 0, opponent) in the engine, the result for the script here.
    fn finish(&mut self, w: &mut MemWorld<ResHost>, won: bool) -> Res<()> {
        let wager = match &self.which {
            Some(Which::Game(g)) => g.seq.game.wager,
            _ => 0,
        };
        self.log.push(format!("pazaak: game over, {}", if won { "won" } else { "lost" }));
        self.finished = Some((won, wager));
        self.close(w)
    }

    // --- the tutorial window (CSWGuiTutorial: ShowHelp, ShowMultipleHelp, the page keys) --------------

    /// CSWGuiTutorial::ShowHelp(id, a, b) with the buttons the game's call passes.
    fn show_help(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, id: u32) -> Res<()> {
        let (a, b) = gui_tutorial::help_buttons(id);
        let fx = self.tut.show_help(id, a, b);
        self.tut_apply(w, runner, fx)
    }

    fn show_multiple(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, pages: &[u32]) -> Res<()> {
        let fx = self.tut.show_multiple_help(pages);
        self.tut_apply(w, runner, fx)
    }

    fn tut_apply(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, fx: Vec<gui_tutorial::Effect>) -> Res<()> {
        let _ = runner;
        let mut dirty = false;
        let mut add = false;
        for e in fx {
            match e {
                gui_tutorial::Effect::RemovePanel => self.tut_remove(w)?,
                gui_tutorial::Effect::AllowCancel(on) => {
                    self.win.allow_cancel = on;
                    dirty = true;
                }
                gui_tutorial::Effect::ConfirmText(s) => {
                    self.win.confirm = Some(s);
                    dirty = true;
                }
                gui_tutorial::Effect::CancelText(s) => {
                    self.win.cancel = Some(s);
                    dirty = true;
                }
                gui_tutorial::Effect::ShowText(s) => {
                    self.win.text = s;
                    dirty = true;
                }
                gui_tutorial::Effect::AddPanel { .. } => {
                    add = true;
                    self.tut.pending_removal = true;
                }
                gui_tutorial::Effect::GuiSound(row) => play(w, row),
                gui_tutorial::Effect::Place(_) => dirty = true,
            }
        }
        if (add || self.win.panel.is_some()) && dirty {
            self.tut_build(w)?;
        }
        Ok(())
    }

    /// The window's panel (a message box, confirm_p) made from what ShowHelp left, over the old one when a page
    /// was stepped.
    fn tut_build(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.tut_remove_panel(w)?;
        let text = w.host.talk(self.win.text);
        // SetStrRef(-1) stores the -1 and leaves the button's text as it was.
        let button = |w: &mut MemWorld<ResHost>, s: Option<u32>| s.filter(|&s| s != u32::MAX).map(|s| w.host.talk(s));
        let (ok_text, cancel_text) = (button(w, self.win.confirm), button(w, self.win.cancel));
        self.log.push(format!("pazaak: help {:#x}: {}", self.win.text, String::from_utf8_lossy(&text)));
        let (panel, ok, cancel) = crate::gui_chargen::build_message_box_with(w, &text, self.win.allow_cancel, ok_text.as_deref(), cancel_text.as_deref())?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[panel, 1, 1])?;
        w.reset_scratch();
        self.win.panel = Some((panel, ok, cancel));
        self.tut_place(w)
    }

    /// : the window to the right of the control at `at` in the game screen, its middle on the control's (the
    /// game panel's offset added); no anchor is kept.
    fn tut_beside(&mut self, w: &mut MemWorld<ResHost>, at: u32) -> Res<()> {
        let (Some((panel, _, _)), Some(Which::Game(g))) = (self.win.panel, &self.which) else { return Ok(()) };
        let e = w.rext(g.p.panel + tsl_gui::obj::panel::EXTENT)?;
        let offset = Some(gui_tutorial::Rect { left: e.left, top: e.top, width: e.width, height: e.height });
        let c = w.rext(g.p.panel + at + tsl_gui::obj::control::EXTENT)?;
        let own = w.rext(panel + tsl_gui::obj::panel::EXTENT)?;
        let to = gui_tutorial::place_beside(gui_tutorial::Rect { left: c.left, top: c.top, width: c.width, height: c.height }, offset, own.width, own.height);
        let x = w.scratch(16)?;
        w.wext(x, tsl_gui::Extent::new(to.left, to.top, to.width, to.height))?;
        w.vcall(panel, gui_menu::V_SET_EXTENT, &[x])?;
        w.reset_scratch();
        Ok(())
    }

    /// : the window above the control it is anchored to (its left on the control's, its bottom on
    /// the control's top, the game panel's offset added).
    fn tut_place(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let (Some((panel, _, _)), anchor) = (self.win.panel, self.tut.anchor) else { return Ok(()) };
        if anchor == 0 {
            return Ok(());
        }
        let offset = match &self.which {
            Some(Which::Game(g)) => {
                let e = w.rext(g.p.panel + tsl_gui::obj::panel::EXTENT)?;
                Some(gui_tutorial::Rect { left: e.left, top: e.top, width: e.width, height: e.height })
            }
            _ => None,
        };
        let c = w.rext(anchor + tsl_gui::obj::control::EXTENT)?;
        let own = w.rext(panel + tsl_gui::obj::panel::EXTENT)?;
        let at = gui_tutorial::place_above(gui_tutorial::Rect { left: c.left, top: c.top, width: c.width, height: c.height }, offset, own.width, own.height);
        let e = w.scratch(16)?;
        w.wext(e, tsl_gui::Extent::new(at.left, at.top, at.width, at.height))?;
        w.vcall(panel, gui_menu::V_SET_EXTENT, &[e])?;
        w.reset_scratch();
        Ok(())
    }

    fn tut_remove_panel(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if let Some((panel, _, _)) = self.win.panel.take() {
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
            w.reset_scratch();
        }
        Ok(())
    }

    fn tut_remove(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.tut_remove_panel(w)?;
        self.tut.pending_removal = false;
        Ok(())
    }

    /// An event for the tutorial window: the page keys step, else the message
    /// box's own: accept closes with OK, a back key with Cancel when the window has one.
    fn tut_event(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, event: u32) -> Res<()> {
        if let Some(fx) = self.tut.input(event, true) {
            return self.tut_apply(w, runner, fx);
        }
        if event == gui_menu::EV_ACCEPT {
            self.tut_close(w, runner, true)
        } else if gui_menu::closes(event) && self.win.allow_cancel {
            self.tut_close(w, runner, false)
        } else {
            Ok(())
        }
    }

    /// The window closed: the panel away, then the screen's callback
    fn tut_close(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, ok: bool) -> Res<()> {
        let last = self.tut.current();
        self.tut_remove(w)?;
        self.log.push(format!("pazaak: help closed on {last:#x}, {}", if ok { "ok" } else { "cancel" }));
        let steps = match &mut self.which {
            Some(Which::Game(g)) => gui_tutorial::step(&mut g.seq, last, ok),
            _ => return Ok(()),
        };
        for s in steps {
            match s {
                gui_tutorial::Step::Help { pages, anchor } => {
                    let fx = self.tut.show_multiple_help(&pages);
                    self.tut_apply(w, runner, fx)?;
                    let at = match (&self.which, anchor) {
                        (Some(Which::Game(g)), a) if a == pd::at::HAND => g.p.get("BTN_PLRSIDE0"),
                        (Some(Which::Game(g)), a) if a == pd::at::END_TURN => g.p.get("BTN_XTEXT"),
                        _ => None,
                    };
                    self.tut.anchor_to(at.unwrap_or(0));
                    self.tut_place(w)?;
                }
                gui_tutorial::Step::Refresh => self.refresh(w)?,
                gui_tutorial::Step::Sound(name) => {
                    self.log.push(format!("pazaak: sound {name}"));
                    crate::ui_audio::with(|a| {
                        a.one_shot_2d(name, tsl_audio::levels::group::SINGLE_SHOT_GLOBAL);
                    });
                }
                gui_tutorial::Step::FocusLinks => self.focus_links(w)?,
                gui_tutorial::Step::RemovePending => {
                    if let Some(Which::Game(g)) = &self.which {
                        w.wbits(g.p.panel + tsl_gui::obj::panel::FLAGS, 0x380, 0x200)?;
                    }
                }
                gui_tutorial::Step::Finish { won } => self.finish(w, won)?,
            }
        }
        Ok(())
    }

    // --- messages ----------------------------------------------------------------------------

    /// A message box with the talk table's `strref`: OK, and Cancel when its OK does something.
    fn message(&mut self, w: &mut MemWorld<ResHost>, strref: u32, then: Then) -> Res<()> {
        if self.msg.is_some() {
            return Ok(());
        }
        let text = w.host.talk(strref);
        self.log.push(format!("pazaak: message {strref:#x}: {}", String::from_utf8_lossy(&text)));
        let cancel_on = matches!(then, Then::Begin | Then::Forfeit) && strref != 0x7e4e;
        let (panel, ok, cancel) = crate::gui_chargen::build_message_box(w, &text, cancel_on && !matches!(then, Then::SetOver))?;
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[panel, 1, 1])?;
        w.reset_scratch();
        self.msg = Some(Message { panel, ok, cancel, then });
        Ok(())
    }

    fn message_done(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, ok: bool) -> Res<()> {
        let Some(m) = self.msg.take() else { return Ok(()) };
        let mg = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, mg, &[m.panel])?;
        w.reset_scratch();
        if !ok && m.then != Then::SetOver {
            return Ok(());
        }
        match m.then {
            Then::Notice => {}
            Then::Begin => self.begin(w, runner)?,
            Then::Forfeit if matches!(self.which, Some(Which::Game(_))) => {
                // with OK: the panel's removal pending, then DoHillClimbing(lost).
                let mut fx = Vec::new();
                if let Some(Which::Game(g)) = &mut self.which {
                    g.seq.forfeit_answered(true, &mut fx);
                }
                self.log.push("pazaak: forfeit".into());
                self.apply(w, runner, fx)?;
            }
            Then::Forfeit => {
                // Quitting from the Wager Popup (before confirming any wager) must not deduct credits.
                let wager = match &self.which {
                    Some(Which::Start(s)) if s.wager.is_some() => 0,
                    Some(Which::Start(s)) => s.game.wager,
                    Some(Which::Game(g)) => g.seq.game.wager,
                    None => 0,
                };
                self.log.push("pazaak: forfeit".into());
                self.finished = Some((false, wager));
                self.close(w)?;
            }
            Then::SetOver => {
                // : the set-over window (or the match-over one) and the state, no refresh.
                let mut fx = Vec::new();
                if let Some(Which::Game(g)) = &mut self.which {
                    g.seq.message_closed(&mut fx);
                }
                self.apply(w, runner, fx)?;
            }
        }
        Ok(())
    }

    /// The screen away.
    pub fn close(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let m = w.manager;
        for p in self.panels() {
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[p])?;
        }
        w.reset_scratch();
        // ~CSWGuiPazaakCard clears the manager's when it holds the card: no id of a removed card stays.
        self.put_dragged(w, 0)?;
        self.which = None;
        self.msg = None;
        self.win = Win::default();
        self.tut.pending_removal = false;
        self.drags.clear();
        Ok(())
    }

    // --- the frame and the input ---------------------------------------------------------------

    /// virtual method for the game, `dt` seconds since the last frame.
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, dt: f32) -> Res<()> {
        self.advance(w, runner, dt.min(0.25))
    }

    /// The game's turn machine run for `dt` seconds (frames, or a headless drive's steps): the activated
    /// buttons' Draw (the pulse), then virtual method: while the timer is below zero DoGameSequence runs
    /// for as long as the panel is the front one, else the timer runs down and RefreshDisplay
    /// runs when it passes zero.
    pub fn advance(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, dt: f32) -> Res<()> {
        self.pulse(w, dt)?;
        self.help_hover(w)?;
        self.speed_repeat(w, runner, dt)?;
        let front = match &self.which {
            Some(Which::Game(g)) => w.tcall(0x0041_2300, w.manager, &[g.p.panel])? != 0,
            _ => return Ok(()),
        };
        w.reset_scratch();
        let tut_on = self.tut.enabled;
        let (fx, sync_ai_lights) = {
            let Some(Which::Game(g)) = &mut self.which else { return Ok(()) };
            let prev_state = g.seq.state;
            let prev_starter = g.seq.starter;
            let mut rng = self.rng.clone();
            // A window a step puts up (ShowHelp does nothing while the tutorial is off) stops the next step: the game's front test sees it at once.
            let fx = g.seq.update_front(dt, &mut || rng.next(), &mut |fx| front && !fx.iter().any(|e| matches!(e, Effect::Tutorial(_) | Effect::TutorialPages(_) if tut_on) || matches!(e, Effect::ShowMessage(_))));
            self.rng = rng;
            // Defensive Set 2+ turn-light sync if sequence jumped 0 -> >=6 on AI start without emitting Lights(false).
            let sync_ai_lights = prev_state == 0 && prev_starter == 0 && g.seq.state >= 6 && !fx.iter().any(|e| matches!(e, Effect::Lights(_)));
            (fx, sync_ai_lights)
        };
        if sync_ai_lights {
            if let Some(Which::Game(g)) = &self.which {
                let (plr, npc) = tsl_pazaak::sequence::light_fills(false);
                gui_menu::set_fill(w, &g.p, "LBL_PLRTURN", plr)?;
                gui_menu::set_fill(w, &g.p, "LBL_NPCTURN", npc)?;
            }
        }
        self.apply(w, runner, fx)
    }

    /// CSWGuiActivatedButton::Draw of End Turn and Stand: a flash's colour on the button's text.
    fn pulse(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        let Some(Which::Game(g)) = &mut self.which else { return Ok(()) };
        for ctl in [Ctl::EndTurn, Ctl::Stand] {
            let Some(i) = button_index(ctl) else { continue };
            if let (Some(colour), Some(tag)) = (g.buttons[i].draw(dt), ctl.tag()) {
                gui_menu::set_color(w, &g.p, &tag, colour)?;
            }
        }
        // The two zones have no control: their timers run all the same.
        for i in 2..4 {
            g.buttons[i].draw(dt);
        }
        Ok(())
    }

    /// A click on a control by tag (headless drives, tests, and the mouse once it hit one).
    pub fn click_tag(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, tag: &str) -> Res<bool> {
        if self.which.is_none() {
            return Ok(false);
        }
        if self.win.panel.is_some() {
            match tag.to_ascii_uppercase().as_str() {
                "BTN_OK" => self.tut_event(w, runner, gui_menu::EV_ACCEPT)?,
                "BTN_CANCEL" => self.tut_event(w, runner, gui_menu::EV_BACK)?,
                _ => return Ok(false),
            }
            return Ok(true);
        }
        if self.msg.is_some() {
            match tag.to_ascii_uppercase().as_str() {
                "BTN_OK" => self.message_done(w, runner, true)?,
                "BTN_CANCEL" => self.message_done(w, runner, false)?,
                _ => return Ok(false),
            }
            return Ok(true);
        }
        // A card's face label sits over its button (the label is loaded after it, so it takes the
        // mouse): a click on either is the card's.
        let tag = card_key(tag).unwrap_or_else(|| tag.to_ascii_uppercase());
        if matches!(&self.which, Some(Which::Start(s)) if s.wager.is_some()) {
            return self.wager_click(w, runner, &tag);
        }
        match self.which {
            Some(Which::Start(_)) => self.start_click(w, runner, &tag),
            Some(Which::Game(_)) => self.game_click(w, runner, &tag),
            None => Ok(false),
        }
    }

    fn wager_click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, tag: &str) -> Res<bool> {
        let event = match tag {
            "BTN_WAGER" => 0x2d,
            "BTN_QUIT" => 0x28,
            t => match speed_event(t) {
                Some(e) => e,
                None => return Ok(false),
            },
        };
        self.wager_event(w, runner, event)?;
        Ok(true)
    }

    fn wager_event(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, event: u32) -> Res<()> {
        let _ = runner;
        let Some(Which::Start(s)) = &mut self.which else { return Ok(()) };
        let Some(wg) = &mut s.wager else { return Ok(()) };
        let acts = pd::wager_input(event, 1, &mut wg.current, wg.max);
        let (popup, current) = (wg.p.panel, wg.current);
        for act in acts {
            match act {
                pd::ScreenAct::Sound(n) => play(w, n),
                pd::ScreenAct::SetWager(v) => {
                    if let Some(Which::Start(s)) = &mut self.which {
                        s.game.wager = v;
                        let first = s.p.get("BTN_AVAIL00").unwrap_or(0);
                        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, s.p.panel, &[first, 0])?;
                        w.reset_scratch();
                    }
                    self.log.push(format!("pazaak: wager {v}"));
                }
                pd::ScreenAct::PopModal => {}
                pd::ScreenAct::Remove => {
                    // PopModalPanel, then RemovePanel(popup): the popup was added modal (layer 1).
                    if let Some(Which::Start(s)) = &mut self.which {
                        s.wager = None;
                    }
                    let m = w.manager;
                    w.tcall(gui_menu::F_REMOVE_PANEL, m, &[popup])?;
                    w.reset_scratch();
                }
                pd::ScreenAct::AskQuit => self.message(w, pd::QUIT_STRREF, Then::Forfeit)?,
                pd::ScreenAct::WagerText => {
                    if let Some(Which::Start(s)) = &self.which
                        && let Some(wg) = &s.wager
                    {
                        gui_menu::set_text(w, &wg.p, "LBL_WAGERVAL", current.to_string().as_bytes())?;
                    }
                }
                pd::ScreenAct::Panel(e, d) => {
                    w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, popup, &[e, d])?;
                    w.reset_scratch();
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn start_event(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, event: u32) -> Res<()> {
        let Some(Which::Start(s)) = &mut self.which else { return Ok(()) };
        let panel = s.p.panel;
        let active = w.r32(panel + tsl_gui::obj::panel::ACTIVE)?;
        let tag = s.p.tag(active).unwrap_or("").to_ascii_uppercase();
        let (chosen, avail) = (tag.strip_prefix("BTN_CHOSEN").is_some_and(|n| n.len() == 1), tag.strip_prefix("BTN_AVAIL").is_some_and(|n| n.len() == 2));
        let acts = pd::start_input(event, 1, chosen, avail);
        for act in acts {
            match act {
                pd::ScreenAct::Sound(n) => play(w, n),
                pd::ScreenAct::AskQuit => self.message(w, pd::QUIT_STRREF, Then::Forfeit)?,
                pd::ScreenAct::ClearChosen => {
                    for i in 0..10 {
                        self.unchoose(w, i)?;
                    }
                }
                pd::ScreenAct::KeepChosen | pd::ScreenAct::KeepAvail | pd::ScreenAct::FocusAvail | pd::ScreenAct::FocusChosen => {
                    let Some(Which::Start(s)) = &mut self.which else { continue };
                    match act {
                        pd::ScreenAct::KeepChosen => s.kept.0 = active,
                        pd::ScreenAct::KeepAvail => s.kept.1 = active,
                        f => {
                            let to = if f == pd::ScreenAct::FocusAvail { s.kept.1 } else { s.kept.0 };
                            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, panel, &[to, 0])?;
                            w.reset_scratch();
                        }
                    }
                }
                pd::ScreenAct::Panel(e, d) => {
                    w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, panel, &[e, d])?;
                    w.reset_scratch();
                }
                _ => {}
            }
        }
        // Accept on the active control: its click (the panel hands 0x27 to it; the screen acts on the tag).
        if event == gui_menu::EV_ACCEPT && self.msg.is_none() {
            let active = w.r32(panel + tsl_gui::obj::panel::ACTIVE)?;
            let tag = self.controls().iter().find(|t| t.2 == active).map(|t| t.0.clone());
            if let Some(tag) = tag {
                self.click_tag(w, runner, &tag)?;
            }
        }
        self.help_hover(w)
    }

    /// CSWGuiSpeedButton::Draw of the held BTN_LESS or BTN_MORE: while it holds the mouse the
    /// timer runs down and each time it passes zero the step is sent again.
    fn speed_repeat(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, dt: f32) -> Res<()> {
        let capture = w.r32(w.manager + mgr::CAPTURE)?;
        let Some(Which::Start(s)) = &mut self.which else { return Ok(()) };
        let Some(wg) = &mut s.wager else { return Ok(()) };
        let Some((tag, button)) = &mut wg.held else { return Ok(()) };
        let captured = wg.p.get(tag) == Some(capture) && capture != 0;
        let steps = button.draw(dt, captured);
        let event = speed_event(tag);
        if !captured {
            wg.held = None;
        }
        for step in steps {
            if step == tsl_render::gui_controls::STEP_UP
                && let Some(e) = event
            {
                self.wager_event(w, runner, e)?;
            }
        }
        Ok(())
    }

    fn start_click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, tag: &str) -> Res<bool> {
        let _ = runner;
        if let Some(n) = tag.strip_prefix("BTN_AVAIL") {
            let (r, c) = (n.as_bytes()[0] - b'0', n.as_bytes()[1] - b'0');
            play(w, 0);
            if self.choose(w, usize::from(r) * 6 + usize::from(c), -1)? {
                play(w, 0);
            }
            return Ok(true);
        }
        if let Some(n) = tag.strip_prefix("BTN_CHOSEN") {
            play(w, 0);
            let i: usize = n.parse().unwrap_or(0);
            if self.unchoose(w, i)? {
                play(w, 0);
            }
            return Ok(true);
        }
        match tag {
            "BTN_CLEARCARDS" => {
                play(w, 0);
                for i in 0..10 {
                    self.unchoose(w, i)?;
                }
            }
            "BTN_ATEXT" => {
                play(w, 0);
                let can = matches!(&self.which, Some(Which::Start(s)) if s.can_accept);
                if can {
                    self.message(w, 0x7e42, Then::Begin)?;
                } else {
                    self.message(w, 0x96e6, Then::Notice)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn game_click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, tag: &str) -> Res<bool> {
        let mut fx = Vec::new();
        let mut hand_click = false;
        {
            let Some(Which::Game(g)) = &mut self.which else { return Ok(false) };
            if let Some(n) = tag.strip_prefix("BTN_PLRSIDE") {
                // Guard against playing a hand card on top of an auto-stood 20 during the 0.4s delay.
                if g.seq.game.a.stand == 0 {
                    g.seq.play_card(n.parse().unwrap_or(9), &mut fx);
                    hand_click = true;
                }
            } else if let Some(n) = tag.strip_prefix("BTN_FLIP") {
                g.seq.flip_button(HandControl { id: n.parse::<i32>().unwrap_or(0).min(3), is_card: true }, &mut fx);
            } else if let Some(n) = tag.strip_prefix("BTN_CHANGE") {
                g.seq.change_button(HandControl { id: n.parse::<i32>().unwrap_or(0).min(3), is_card: true }, &mut fx);
            } else {
                // A click is a press: the button's last-event word is not 0.
                match tag {
                    "BTN_XTEXT" => g.seq.end_turn(true, &mut fx),
                    "BTN_YTEXT" => g.seq.stand(true, &mut fx),
                    "BTN_FORFEITGAME" => g.seq.forfeit_button(&mut fx),
                    _ => return Ok(false),
                }
            }
        }
        self.apply(w, runner, fx)?;
        if hand_click {
            if let Some(Which::Game(g)) = &mut self.which {
                g.seq.mode = 0;
            }
            self.hand_enabled(w, 0)?;
        }
        Ok(true)
    }

    /// and (the hand mode's buttons, the two zones the.gui does not have, so nothing on the
    /// screen reaches them): a press (the control's last-event word is not 0, or no control) sets the hand mode 1 or
    /// 2 and SetHandEnabled(1).
    #[allow(dead_code)]
    pub fn press_zone(&mut self, w: &mut MemWorld<ResHost>, mode: i32, pressed: bool) -> Res<()> {
        let mut fx = Vec::new();
        if let Some(Which::Game(g)) = &mut self.which {
            g.seq.zone_press(mode, pressed, &mut fx);
        }
        for e in fx {
            if let Effect::HandEnabled(m) = e {
                self.hand_enabled(w, m)?;
            }
        }
        Ok(())
    }

    /// An input event (a key): Enter on the message box, Esc and the back key ask to quit
    pub fn input(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, event: u32) -> Res<()> {
        if self.which.is_none() {
            return Ok(());
        }
        if self.win.panel.is_some() {
            return self.tut_event(w, runner, event);
        }
        if self.msg.is_some() {
            match event {
                gui_menu::EV_ACCEPT => self.message_done(w, runner, true)?,
                e if gui_menu::closes(e) => self.message_done(w, runner, false)?,
                _ => {}
            }
            return Ok(());
        }
        // The GUI manager hands Escape's 0xdf to the panel as back (0x28), and arrow keys
        // EV_LEFT/EV_RIGHT (0x33/0x34 from gui_menu::menu_event) translate to Pazaak's 0x2f/0x30.
        let event = match event {
            gui_menu::EV_ESCAPE => gui_menu::EV_BACK,
            gui_menu::EV_LEFT => 0x2f,
            gui_menu::EV_RIGHT => 0x30,
            e => e,
        };
        if matches!(&self.which, Some(Which::Start(s)) if s.wager.is_some()) {
            return self.wager_event(w, runner, event);
        }
        if matches!(self.which, Some(Which::Start(_))) {
            return self.start_event(w, runner, event);
        }
        let panel = self.top_panel();
        // CSWGuiPazaakGame::virtual method: back (0x28) or 0x2e leaves a hand mode or, in mode 0, asks to forfeit
        // the panel's own handler (to the active control) after.
        let mut fx = Vec::new();
        if let Some(Which::Game(g)) = &mut self.which {
            g.seq.input(event, 1, &mut fx);
        }
        self.apply(w, runner, fx)?;
        if self.msg.is_some() {
            return Ok(());
        }
        if event == EV_SIGN {
            // : the sign of the active hand card.
            let active = match &self.which {
                Some(Which::Game(g)) => active_ctl(w, g)?,
                _ => None,
            };
            if let Some(Ctl::Hand(i)) = active {
                let mut fx = Vec::new();
                if let Some(Which::Game(g)) = &mut self.which {
                    g.seq.sign_key(Some(HandControl { id: i32::from(i), is_card: true }), &mut fx);
                }
                self.apply(w, runner, fx)?;
            }
            return Ok(());
        }
        if event == gui_menu::EV_ACCEPT {
            let active = w.r32(panel + tsl_gui::obj::panel::ACTIVE)?;
            if active != 0 {
                let tag = self.controls().iter().find(|t| t.2 == active).map(|t| t.0.clone());
                if let Some(tag) = tag {
                    self.click_tag(w, runner, &tag)?;
                }
            }
        }
        self.help_hover(w)
    }

    // --- the mouse: the cards' drag and drop (CSWGuiPazaakCard) and the hover help -------------------

    /// The manager's slots the drag reads.
    fn mouse(&self, w: &mut MemWorld<ResHost>) -> Res<Mouse> {
        let m = w.manager;
        Ok(Mouse { x: w.ri32(m + mgr::MOUSE_X)?, y: w.ri32(m + mgr::MOUSE_Y)?, hover: w.r32(m + mgr::HOVER)?, capture_kind: w.r32(m + mgr::CAPTURE_KIND)?, capture: w.r32(m + mgr::CAPTURE)?, dragged: w.r32(m + mgr::DRAGGED)? })
    }

    fn put_dragged(&self, w: &mut MemWorld<ResHost>, dragged: u32) -> Res<()> {
        let m = w.manager;
        w.w32(m + mgr::DRAGGED, dragged)
    }

    /// The card a control belongs to: its button's address
    /// and tag.
    fn card_of(&self, c: u32) -> Option<(u32, String)> {
        let tag = self.controls().iter().find(|t| t.2 == c).map(|t| t.0.clone())?;
        let key = card_key(&tag)?;
        let panel = match &self.which {
            Some(Which::Start(s)) => &s.p,
            Some(Which::Game(g)) => &g.p,
            None => return None,
        };
        panel.get(&key).map(|b| (b, key))
    }

    fn card_state(&mut self, w: &mut MemWorld<ResHost>, c: u32) -> Res<CardDrag> {
        let has_face = w.r8(c + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::PARAMS + tsl_gui::obj::border::P_FILL)? != 0;
        // A game screen's CSWGuiPazaakCard has its own word.
        let draggable = if crate::gui_pazaak_screen::is_card(w, c) { Some(w.r32(c + pd::at::DRAGGABLE)? != 0) } else { None };
        let e = self.drags.entry(c).or_default();
        e.has_face = has_face;
        if let Some(d) = draggable {
            e.draggable = d;
        }
        Ok(*e)
    }

    /// The mouse moved: the manager has run its HandleMouseMove (the hover and the capture), so a card that holds the left
    /// capture runs HandleMouseCapturedMovement; then the hover help.
    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.win.panel.is_none() && self.msg.is_none() {
            let mut m = self.mouse(w)?;
            if let Some((card_id, _)) = (m.capture != 0 && m.capture_kind == 1).then(|| self.card_of(m.capture)).flatten() {
                let card = self.card_state(w, card_id)?;
                m.capture = card_id;
                let (x, y) = (m.x, m.y);
                pd::captured_movement(card_id, &card, &mut m, x, y);
                self.put_dragged(w, m.dragged)?;
            }
        }
        self.help_hover(w)
    }

    /// The left button on the control under the mouse; the release acts. A card's press keeps the mouse position
    /// its release drops the card when it was dragged, else clicks.
    pub fn click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, down: bool) -> Res<Option<String>> {
        let m = w.manager;
        let held = w.r32(m + mgr::CAPTURE)?;
        let hover = w.r32(m + mgr::HOVER)?;
        let c = if !down && held != 0 { held } else { hover };
        if c == 0 {
            return Ok(None);
        }
        let tag = self.controls().iter().find(|t| t.2 == c).map(|t| t.0.clone());
        let card = if self.win.panel.is_none() && self.msg.is_none() { self.card_of(c) } else { None };
        let mut released = false;
        // The popup's speed buttons: the press sends the step at once and arms
        // the timer; held, the frames repeat it (`speed_repeat`); the release is no click of theirs.
        let speed = match (&self.which, &tag) {
            (Some(Which::Start(s)), Some(t)) if s.wager.is_some() && self.msg.is_none() => speed_event(t).map(|_| t.clone()),
            _ => None,
        };
        if let Some(t) = &speed {
            if down {
                let mut b = speed_button();
                b.l_mouse_down();
                if let Some(Which::Start(s)) = &mut self.which
                    && let Some(wg) = &mut s.wager
                {
                    wg.held = Some((t.clone(), b));
                }
                if let Some(e) = speed_event(t) {
                    self.wager_event(w, runner, e)?;
                }
            } else if let Some(Which::Start(s)) = &mut self.which
                && let Some(wg) = &mut s.wager
            {
                wg.held = None;
            }
        }
        if let Some((id, _)) = &card {
            if down {
                let mouse = self.mouse(w)?;
                let mut state = self.card_state(w, *id)?;
                pd::mouse_down(&mut state, &mouse);
                self.drags.insert(*id, state);
            } else if crate::gui_pazaak_screen::is_card(w, *id) {
                // The game screen's card: its HandleLMouseUp drops the card the manager draws at
                // the mouse through the card's event table, releases the mouse and calls
                // virtual method; any other release is the control's own. The world kept the events: a drop is acted on here.
                w.take_events();
                w.vcall(*id, crate::gui::V_LMOUSE_UP, &[])?;
                w.reset_scratch();
                let dropped = w.take_events().iter().any(|e| e.0 == *id && e.1 == pd::EV_DROP);
                if dropped {
                    let under = card.as_ref().map(|c| c.1.clone()).unwrap_or_default();
                    let target = self.controls().iter().find(|t| t.2 == hover).map(|t| t.0.clone());
                    self.drop_card(w, runner, &under, target.as_deref())?;
                    return Ok(tag);
                }
                released = true;
            } else {
                let mut mouse = self.mouse(w)?;
                if pd::mouse_up(*id, &mut mouse) == Up::Drop {
                    self.put_dragged(w, 0)?;
                    // The drop event 0x17feb on the card, the mouse released, the control under it asked.
                    let under = card.as_ref().map(|c| c.1.clone()).unwrap_or_default();
                    let target = self.controls().iter().find(|t| t.2 == hover).map(|t| t.0.clone());
                    w.tcall(tsl_gui::funcs::core::F_RELEASE_MOUSE, m, &[held])?;
                    w.reset_scratch();
                    self.drop_card(w, runner, &under, target.as_deref())?;
                    return Ok(tag);
                }
            }
        }
        if !released {
            let slot = if down { crate::gui::V_LMOUSE_DOWN } else { crate::gui::V_LMOUSE_UP };
            w.vcall(c, slot, &[])?;
            w.reset_scratch();
        }
        let Some(tag) = tag else { return Ok(None) };
        if !down {
            // A release with the mouse off the control it pressed is no click.
            let hover_tag = self.controls().iter().find(|t| t.2 == hover).map(|t| t.0.clone()).unwrap_or_default();
            let same = held == 0 || hover == held || card_key(&hover_tag).is_some_and(|k| card_key(&tag).as_deref() == Some(k.as_str()));
            if same && speed.is_none() {
                self.click_tag(w, runner, &tag)?;
            }
        }
        Ok(Some(tag))
    }

    /// The drop event (0x17feb) of a dragged card on the control under the mouse: the start screen's
    /// (an available card onto a chosen slot) and (a chosen card onto a slot, or back among the
    /// available ones), the game's (a hand card onto the board plays it).
    pub fn drop_card(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, dragged: &str, onto: Option<&str>) -> Res<()> {
        let onto_key = onto.map(|t| card_key(t).unwrap_or_else(|| t.to_ascii_uppercase()));
        let onto = onto_key.as_deref();
        let slot_of = |t: &str, p: &str| t.strip_prefix(p).and_then(|n| n.parse::<usize>().ok());
        if self.msg.is_some() || self.win.panel.is_some() {
            return Ok(());
        }
        match &self.which {
            Some(Which::Start(_)) => {
                if let Some(n) = dragged.strip_prefix("BTN_AVAIL").filter(|n| n.len() == 2) {
                    let kind = usize::from(n.as_bytes()[0] - b'0') * 6 + usize::from(n.as_bytes()[1] - b'0');
                    if let Some(slot) = onto.and_then(|t| slot_of(t, "BTN_CHOSEN")).filter(|&s| s < 10) {
                        self.unchoose(w, slot)?;
                        self.choose(w, kind, slot as i32)?;
                    }
                } else if let Some(slot) = slot_of(dragged, "BTN_CHOSEN").filter(|&s| s < 10) {
                    let mine = match &self.which {
                        Some(Which::Start(s)) => s.chosen[slot].kind,
                        _ => -1,
                    };
                    let class = match onto {
                        Some(t) if slot_of(t, "BTN_CHOSEN").is_some_and(|s| s < 10) => 2,
                        Some(t) if t.starts_with("BTN_AVAIL") => 1,
                        _ => 0,
                    };
                    if class != 0 {
                        self.unchoose(w, slot)?;
                    }
                    if class == 2 {
                        let other = onto.and_then(|t| slot_of(t, "BTN_CHOSEN")).unwrap_or(0);
                        let theirs = match &self.which {
                            Some(Which::Start(s)) => s.chosen[other].kind,
                            _ => -1,
                        };
                        self.unchoose(w, other)?;
                        if theirs > -1 {
                            self.choose(w, theirs as usize, slot as i32)?;
                        }
                        if mine > -1 {
                            self.choose(w, mine as usize, other as i32)?;
                        }
                    }
                }
            }
            Some(Which::Game(_)) => {
                // : onto the sign zone (no control in the.gui: `ZONE_FLIP` stands for it) the dragged card's
                // sign flips whatever the state; in state 3, onto the play zone (`ZONE_PLAY`) or any of the player's
                // nine board cards, the hand card played.
                if let (Some(slot), Some(onto)) = (slot_of(dragged, "BTN_PLRSIDE"), onto) {
                    let onto = if onto == "ZONE_FLIP" {
                        tsl_pazaak::Onto::FlipZone
                    } else if onto == "ZONE_PLAY" {
                        tsl_pazaak::Onto::PlayZone
                    } else if slot_of(onto, "BTN_PLR").is_some_and(|i| i < 9) {
                        tsl_pazaak::Onto::Board
                    } else {
                        tsl_pazaak::Onto::Other
                    };
                    let mut fx = Vec::new();
                    if let Some(Which::Game(g)) = &mut self.which {
                        if onto == tsl_pazaak::Onto::FlipZone || g.seq.game.a.stand == 0 {
                            g.seq.hand_drop(HandControl { id: slot.min(3) as i32, is_card: true }, onto, &mut fx);
                        }
                    }
                    self.apply(w, runner, fx)?;
                }
            }
            None => {}
        }
        Ok(())
    }

    /// The floating card of a drag, drawn after the panels: its border and
    /// face label at the mouse, the extents put back. What it drew, for the viewer to add.
    pub fn drag_overlay(&mut self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        if let Err(e) = self.drag_draw(w) {
            eprintln!("pazaak: the dragged card: {e}");
        }
        w.take_draws()
    }

    fn drag_draw(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let mut m = self.mouse(w)?;
        let card = m.dragged;
        if card == 0 {
            return Ok(());
        }
        if crate::gui_pazaak_screen::is_card(w, card) {
            // The game screen's card: CSWGuiPazaakCard::DrawDragDrop at the mouse, as
            // the GUI manager's draw calls it on its.
            let (x, y) = (m.x, m.y);
            w.vcall(card, 0x94, &[x as u32, y as u32])?;
            w.reset_scratch();
            return Ok(());
        }
        let tag = self.card_of(card).map(|c| c.1).unwrap_or_default();
        let panel = match &self.which {
            Some(Which::Start(s)) => &s.p,
            Some(Which::Game(g)) => &g.p,
            None => return Ok(()),
        };
        let label = panel.get(&tag.replacen("BTN_", "LBL_", 1));
        let border = card + tsl_gui::obj::button::BORDER;
        let b = w.rext(border + tsl_gui::obj::border::EXTENT)?;
        let l = match label {
            Some(l) => w.rext(l + tsl_gui::obj::control::EXTENT)?,
            None => tsl_gui::Extent::new(0, 0, 0, 0),
        };
        // The capture is held by the card's button or, where its face label sits over it, by the label: the card's own
        // part in the engine.
        m.capture = self.card_of(m.capture).map_or(0, |c| c.0);
        let (x, y) = (m.x, m.y);
        let Some((at, shifted)) = pd::drag_extents(card, &mut m, [b.left, b.top, b.width, b.height], [l.left, l.top, l.width, l.height], x, y) else {
            return self.put_dragged(w, 0);
        };
        let set = |w: &mut MemWorld<ResHost>, o: u32, e: [i32; 4]| -> Res<()> {
            let p = w.scratch(16)?;
            w.wext(p, tsl_gui::Extent::new(e[0], e[1], e[2], e[3]))?;
            w.vcall(o, gui_menu::V_SET_EXTENT, &[p])?;
            Ok(())
        };
        set(w, border, at)?;
        w.vcall(border, 0x0c, &[0])?;
        if let Some(label) = label {
            set(w, label, shifted)?;
            w.vcall(label, 0x38, &[0])?;
            set(w, label, [l.left, l.top, l.width, l.height])?;
        }
        set(w, border, [b.left, b.top, b.width, b.height])?;
        w.reset_scratch();
        Ok(())
    }

    /// The start screen's hover help (event 0 on an available or chosen card, : and
    /// the Accept button): run when the panel's active control changes.
    fn help_hover(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        if self.win.panel.is_some() || self.msg.is_some() || !matches!(self.which, Some(Which::Start(_))) {
            return Ok(());
        }
        // The card under the mouse takes the focus (its face label is part of it in the engine; here it is a sibling that
        // takes the mouse, so the hover stands in for the highlight the card would get).
        let hover = w.r32(w.manager + mgr::HOVER)?;
        let under = self.card_of(hover).map(|c| c.0);
        let Some(Which::Start(s)) = &mut self.which else { return Ok(()) };
        let active = under.unwrap_or(w.r32(s.p.panel + tsl_gui::obj::panel::ACTIVE)?);
        if active == s.last_active {
            return Ok(());
        }
        s.last_active = active;
        let Some(tag) = s.p.tag(active).and_then(card_key) else { return Ok(()) };
        let (kind, avail, chosen) = if let Some(n) = tag.strip_prefix("BTN_AVAIL").filter(|n| n.len() == 2) {
            (i32::from(n.as_bytes()[0] - b'0') * 6 + i32::from(n.as_bytes()[1] - b'0'), true, false)
        } else if let Some(n) = tag.strip_prefix("BTN_CHOSEN") {
            (n.parse().unwrap_or(0), false, true)
        } else {
            return Ok(());
        };
        let count = usize::try_from(kind).ok().and_then(|k| s.avail.get(k).copied());
        let help = pd::hover_help(kind, avail, count, chosen);
        let text = match help {
            Help::Strref(r) => w.host.talk(r),
            Help::Blank => Vec::new(),
        };
        gui_menu::set_text(w, &s.p, "LBL_HELP", &text)?;
        self.accept_button(w)
    }

    // --- what the tests read -------------------------------------------------------------------

    /// The game, once it is on.
    #[cfg(test)]
    pub fn game(&self) -> Option<&Sequence> {
        match &self.which {
            Some(Which::Game(g)) => Some(&g.seq),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn game_mut(&mut self) -> Option<&mut Sequence> {
        match &mut self.which {
            Some(Which::Game(g)) => Some(&mut g.seq),
            _ => None,
        }
    }

    /// The tutorial window's text, when one is up.
    #[cfg(test)]
    pub fn window(&self) -> Option<u32> {
        self.win.panel.map(|_| self.win.text)
    }

    /// The start screen's chosen cards and counts.
    #[cfg(test)]
    pub fn start_state(&self) -> Option<(Vec<i32>, Vec<i32>)> {
        match &self.which {
            Some(Which::Start(s)) => Some((s.chosen.iter().map(|c| c.kind).collect(), s.avail.to_vec())),
            _ => None,
        }
    }

    /// A control's text as drawn.
    #[cfg(test)]
    pub fn text(&self, w: &mut MemWorld<ResHost>, tag: &str) -> String {
        let controls = self.controls();
        let all: Controls = match &self.which {
            Some(Which::Start(s)) => s.p.controls.iter().chain(s.wager.iter().flat_map(|x| x.p.controls.iter())).cloned().collect(),
            Some(Which::Game(g)) => g.p.controls.clone(),
            None => controls,
        };
        all.iter().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| gui_menu::text_of(w, t.1, t.2)).unwrap_or_default()
    }
}

/// The party's credits (the table's PT_GOLD).
fn party_credits(runner: &Runner) -> i64 {
    runner.server.party.table.as_ref().map_or(0, |t| t.credits)
}

/// The seed of the CRT's rand: `PAZAAK_SEED` (decimal), else the clock as the engine seeds from `time`, but not for a headless
/// run (the clock rule, frame_clock.rs): there it is 1, the CRT's own seed before any `srand` (the C runtime starts with
/// `rand`'s state seeded 1), so a drive's pazaak game is the same on every run. A window (`headless` false) keeps the clock.
pub fn seed(headless: bool) -> u32 {
    std::env::var("PAZAAK_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| {
        if headless { HEADLESS_SEED } else { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs() as u32) }
    })
}

/// The CRT's seed when nothing has called `srand`.
pub const HEADLESS_SEED: u32 = 1;

impl PazaakUi {
    /// A window starts (frame_clock.rs): the CRT's rand is seeded again from `seed`, as the engine seeds from `time` at its start.
    pub fn reseed(&mut self, seed: u32) {
        self.rng = Crt(seed);
    }
}

/// Ends the game on the simulation if the screens have finished one.
pub fn settle(ui: &mut PazaakUi, runner: &mut Runner) {
    if let Some((won, wager)) = ui.take_finished() {
        let before = party_credits(runner);
        tsl_sim::pazaak::finish(runner, won, wager);
        ui.log.push(format!("pazaak: result {} for the script, credits {before} -> {}", i32::from(won), party_credits(runner)));
    }
}

#[cfg(test)]
mod seed_tests {
    use super::*;

    /// The clock rule (frame_clock.rs): a headless run seeds the CRT's rand with 1 (what the C runtime holds before any srand), the
    /// same on every run, unless PAZAAK_SEED names one; a window's reseed puts the clock's seed in.
    #[test]
    fn a_headless_seed_is_the_same_on_every_run_and_a_window_reseeds() {
        if std::env::var_os("PAZAAK_SEED").is_none() {
            assert_eq!((seed(true), seed(true)), (HEADLESS_SEED, HEADLESS_SEED));
            assert_eq!(HEADLESS_SEED, 1);
        }
        let mut ui = PazaakUi::new(seed(true));
        ui.reseed(1_700_000_000);
        assert_eq!(ui.rng.0, 1_700_000_000);
    }
}
