use tsl_gui::mem::MemWorld;
use tsl_nwscript::vm::Value;
use tsl_sim::pazaak::Open;
use tsl_sim::script::Runner;

use crate::gui::ResHost;
use crate::gui_menu;
use crate::gui_pazaak::{PazaakUi, settle};
use crate::menu_data;

const SAVE: &str = "__REDEMPTION_TEST_SAVES__/201TEL";

type Setup = (MemWorld<ResHost>, Runner, PazaakUi, menu_data::Tables);

/// The GUI's world, the save's simulation with its party table's cards set as given, and the
/// screens.
fn setup(cards: &[i64], side: &[i64]) -> Option<Setup> {
    let game = tsl_render::steam_install()?;
    let save = std::path::Path::new(SAVE);
    if !save.is_dir() {
        return None;
    }
    let w = crate::gui::Gui::world(&game, Some("201tel"), 1280, 720).expect("the GUI's world");
    let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
    let t = runner.server.party.table.as_mut().expect("a party table");
    t.pazaak_cards = cards.to_vec();
    t.pazaak_side_deck = side.to_vec();
    Some((w, runner, PazaakUi::new(12345), menu_data::Tables::default()))
}

/// PlayPazaak without the tutorial (showTutorial 0): the game's constructors store it in each screen's tutorial
/// window's enabled word, so no window is ever shown.
fn open(s: &mut Setup, deck: i32, wager: i32) {
    let (w, r, ui, t) = s;
    ui.open(w, r, t, Open { deck, max_wager: wager, tutorial: false, opponent: 0x7f00_0000 }).expect("open");
    assert_eq!(s.2.window(), None, "showTutorial 0: ShowMultipleHelp does nothing");
}

/// PlayPazaak with showTutorial 1: the start screen's tutorial is read first.
fn open_tutorial(s: &mut Setup, deck: i32, wager: i32) {
    let (w, r, ui, t) = s;
    ui.open(w, r, t, Open { deck, max_wager: wager, tutorial: true, opponent: 0x7f00_0000 }).expect("open");
    assert_eq!(s.2.window(), Some(0x96e3));
    dismiss(s);
}

/// The tutorial windows closed with their OK, page by page, the way a player does.
fn dismiss(s: &mut Setup) {
    for _ in 0..30 {
        if s.2.window().is_none() {
            return;
        }
        let (w, r, ui, _) = s;
        ui.click_tag(w, r, "BTN_OK").unwrap();
    }
    panic!("a tutorial window that does not end");
}

/// The side deck accepted: the game begins (with showTutorial, StartNewGame's two pages are the first window).
fn begin(s: &mut Setup) {
    click(s, "BTN_ATEXT");
    click(s, "BTN_OK");
    dismiss(s);
}

fn click(s: &mut Setup, tag: &str) {
    let (w, r, ui, _) = s;
    assert!(ui.click_tag(w, r, tag).unwrap(), "{tag}");
}

#[test]
fn the_start_screen_counts_the_cards_and_moves_them_to_the_side_deck() {
    let mut cards = vec![0i64; 23];
    cards[..10].fill(1);
    cards[0] = 3;
    let Some(mut s) = setup(&cards, &[-1; 10]) else { return };
    open(&mut s, 12, 0);
    let (chosen, avail) = s.2.start_state().expect("the start screen");
    assert_eq!(chosen, vec![-1; 10]);
    // A count of 0 is -1 (a card the player does not own); the 24th word is the side deck's first.
    assert_eq!(avail[0], 3);
    assert_eq!(avail[10], -1);
    assert_eq!(avail[23], -1);
    assert_eq!(s.2.text(&mut s.0, "LBL_AVAILNUM00"), "3");
    assert_eq!(s.2.text(&mut s.0, "LBL_AVAILNUM14"), "");
    // Accept without ten cards: the message about ten cards, only an OK.
    click(&mut s, "BTN_ATEXT");
    assert!(s.2.take_log().join("\n").contains("You must select ten cards"));
    click(&mut s, "BTN_OK");
    // A click on a card takes it: the first free slot, the count down.
    click(&mut s, "BTN_AVAIL00");
    click(&mut s, "LBL_AVAIL01");
    let (chosen, avail) = s.2.start_state().unwrap();
    assert_eq!(&chosen[..2], &[0, 1]);
    assert_eq!((avail[0], avail[1]), (2, 0));
    assert_eq!(s.2.text(&mut s.0, "LBL_AVAILNUM01"), "0");
    assert_eq!(s.2.text(&mut s.0, "LBL_CHOSEN1"), "+2");
    // A card whose count is 0 can't be taken again.
    click(&mut s, "BTN_AVAIL01");
    assert_eq!(s.2.start_state().unwrap().0[2], -1);
    // A chosen card goes back.
    click(&mut s, "BTN_CHOSEN0");
    let (chosen, avail) = s.2.start_state().unwrap();
    assert_eq!((chosen[0], avail[0]), (-1, 3));
    // Clear Cards empties the row.
    click(&mut s, "BTN_CLEARCARDS");
    assert_eq!(s.2.start_state().unwrap().0, vec![-1; 10]);
    assert_eq!(s.2.start_state().unwrap().1[1], 1);
}

#[test]
fn the_wager_popup_steps_by_one_to_the_maximum_and_quitting_the_game_forfeits_it() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 3);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "3");
    click(&mut s, "BTN_MORE");
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "3", "no more than the maximum");
    for _ in 0..4 {
        click(&mut s, "BTN_LESS");
    }
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "1");
    click(&mut s, "BTN_MORE");
    click(&mut s, "BTN_WAGER");
    click(&mut s, "BTN_ATEXT");
    // The side deck is full: the confirmation, then the game, the wager 2.
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.game().expect("the game").game.wager, 2);
    dismiss(&mut s);
    // Esc asks, OK forfeits: the game is lost and the wager is the game's.
    let (w, r, ui, _) = &mut s;
    ui.input(w, r, gui_menu::EV_ESCAPE).unwrap();
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.take_finished(), Some((false, 2)));
    assert!(!s.2.is_open());
}

#[test]
fn the_game_deals_the_chosen_cards_and_the_opponents_deck_from_pazaakdecks() {
    let cards = vec![1i64; 23];
    let side = [0i64, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let Some(mut s) = setup(&cards, &side) else { return };
    // Row 12 (Kotor2_Deck_Average): *1 *2 +3 +4 +5 +6 *5 -6 *4 $$.
    open(&mut s, 12, 0);
    begin(&mut s);
    let g = s.2.game().expect("the game");
    let mine: Vec<i32> = g.game.a.hand.iter().map(|c| c.kind).collect();
    assert!(mine.iter().all(|k| (0..10).contains(k)));
    let theirs: Vec<i32> = g.game.b.hand.iter().map(|c| c.kind).collect();
    let deck = [0xc, 0xd, 2, 3, 4, 5, 0x10, 11, 0xf, 0x13];
    assert!(theirs.iter().all(|k| deck.contains(k)), "{theirs:?}");
    // The side deck is kept in the party table for the next game.
    assert_eq!(s.1.server.party.table.as_ref().unwrap().pazaak_side_deck, side.to_vec());
    // Frames deal the player's first card (the toggle starts with the player) after the 0.1 s light.
    for _ in 0..30 {
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
    }
    let g = s.2.game().unwrap();
    assert_eq!(g.state, 3);
    assert_eq!(g.game.a.board_len(), 1);
    let total = g.game.a.board[0].clone().value();
    assert_eq!(s.2.text(&mut s.0, "LBL_PLRTOTAL"), total.to_string());
}

#[test]
fn a_match_played_to_the_end_pays_or_takes_the_wager_and_tells_the_script() {
    let mut cards = vec![1i64; 23];
    cards[..6].fill(5);
    let side = [0i64, 0, 0, 1, 1, 2, 2, 3, 4, 5];
    let Some(mut s) = setup(&cards, &side) else { return };
    let have = s.1.server.party.table.as_ref().unwrap().credits;
    // PlayPazaak as a script calls it, then the screens it opens.
    let pc = s.1.server.party.controlled_creature();
    s.1.engine_call("PlayPazaak", &[Value::Int(14), Value::String(String::new()), Value::Int(10)], pc);
    for o in tsl_sim::pazaak::take_opens(&mut s.1) {
        let (w, r, ui, t) = &mut s;
        ui.open(w, r, t, o).unwrap();
    }
    dismiss(&mut s);
    click(&mut s, "BTN_WAGER");
    click(&mut s, "BTN_ATEXT");
    click(&mut s, "BTN_OK");
    // The player stands on every turn; the sets run until one side has three.
    for _ in 0..3000 {
        if !s.2.is_open() {
            break;
        }
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
        let state = ui.game().map(|g| g.state);
        if ui.controls().iter().any(|c| c.0 == "BTN_OK") {
            ui.click_tag(w, r, "BTN_OK").unwrap();
        } else if state == Some(3) || state == Some(4) {
            ui.click_tag(w, r, "BTN_YTEXT").unwrap();
        }
        settle(ui, r);
    }
    let dbg = s.2.game().map(|g| (g.state, g.game.a.sets, g.game.b.sets, g.timer, g.game.a.stand, g.game.b.stand));
    assert!(!s.2.is_open(), "the match ended: {dbg:?} {:?}", s.2.take_log());
    let result = match s.1.engine_call("GetLastPazaakResult", &[], pc) {
        tsl_sim::script::Answer::Push(v) => v,
        other => panic!("{other:?}"),
    };
    let now = s.1.server.party.table.as_ref().unwrap().credits;
    match result[0] {
        Value::Int(1) => assert_eq!(now, have + 10),
        Value::Int(0) => assert_eq!(now, have - 10),
        ref v => panic!("{v:?}"),
    }
    let log = s.2.take_log().join("\n");
    assert!(log.contains("game over") && log.contains("result"), "{log}");
}

/// The mouse on the middle of a control of the screen up (the manager's HandleMouseMove, then the screen's).
fn mouse_to(s: &mut Setup, tag: &str) {
    use tsl_gui::world::Mem;
    let (w, _, ui, _) = s;
    let c = ui.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap_or_else(|| panic!("no {tag}"));
    let e = w.rext(c + tsl_gui::obj::control::EXTENT).unwrap();
    let origin = w.rext(ui.panels()[0] + tsl_gui::obj::panel::EXTENT).unwrap();
    let (x, y) = (e.left + origin.left + e.width / 2, e.top + origin.top + e.height / 2);
    let m = w.manager;
    w.tcall(0x0041_2c00, m, &[x as u32, y as u32]).unwrap();
    w.reset_scratch();
    ui.mouse_moved(w).unwrap();
}

fn press(s: &mut Setup, down: bool) {
    let (w, r, ui, _) = s;
    ui.click(w, r, down).unwrap();
}

fn dragged(s: &mut Setup) -> u32 {
    use tsl_gui::world::Mem;
    let m = s.0.manager;
    s.0.r32(m + tsl_gui::obj::manager::DRAGGED).unwrap()
}

#[test]
fn a_card_dragged_in_the_start_screen_is_dropped_where_it_lands() {
    let mut cards = vec![0i64; 23];
    cards[..4].fill(2);
    let Some(mut s) = setup(&cards, &[-1; 10]) else { return };
    open(&mut s, 12, 0);
    // A press and release on the spot is the click: the first free slot.
    mouse_to(&mut s, "BTN_AVAIL00");
    press(&mut s, true);
    assert_eq!(dragged(&mut s), 0);
    press(&mut s, false);
    assert_eq!(s.2.start_state().unwrap().0[0], 0);
    // A drag of the second kind onto slot 3.
    mouse_to(&mut s, "BTN_AVAIL01");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_CHOSEN3");
    assert_ne!(dragged(&mut s), 0, "far enough from the press: the card is the one dragged");
    assert_eq!(s.2.start_state().unwrap().0[3], -1, "nothing is dropped before the release");
    press(&mut s, false);
    assert_eq!(dragged(&mut s), 0);
    let (chosen, avail) = s.2.start_state().unwrap();
    assert_eq!((chosen[0], chosen[1], chosen[3]), (0, -1, 1));
    assert_eq!((avail[0], avail[1]), (1, 1));
    // Dropped on a slot that holds a card: that card goes back among the available ones.
    mouse_to(&mut s, "BTN_AVAIL02");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_CHOSEN3");
    press(&mut s, false);
    let (chosen, avail) = s.2.start_state().unwrap();
    assert_eq!(chosen[3], 2);
    assert_eq!((avail[1], avail[2]), (2, 1));
    // A chosen card dragged onto another slot swaps them.
    mouse_to(&mut s, "BTN_CHOSEN0");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_CHOSEN3");
    press(&mut s, false);
    let chosen = s.2.start_state().unwrap().0;
    assert_eq!((chosen[0], chosen[3]), (2, 0));
    // A chosen card dragged onto the available cards goes back (class 1).
    mouse_to(&mut s, "BTN_CHOSEN3");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_AVAIL03");
    press(&mut s, false);
    let (chosen, avail) = s.2.start_state().unwrap();
    assert_eq!(chosen[3], -1);
    assert_eq!(avail[0], 2);
    // A drag onto nothing that takes it leaves the card where it was.
    mouse_to(&mut s, "BTN_CHOSEN0");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_CLEARCARDS");
    press(&mut s, false);
    assert_eq!(s.2.start_state().unwrap().0[0], 2);
}

/// and : the card under the mouse (the active control) sets LBL_HELP by its kind (0x1f5a2 the plus
/// cards), a card the player does not own sets none, a chosen card none.
#[test]
fn the_start_screens_help_follows_the_card_under_the_mouse() {
    let mut cards = vec![0i64; 23];
    cards[..3].fill(1);
    let Some(mut s) = setup(&cards, &[0, -1, -1, -1, -1, -1, -1, -1, -1, -1]) else { return };
    open(&mut s, 12, 0);
    mouse_to(&mut s, "BTN_AVAIL01");
    let want = String::from_utf8_lossy(&s.0.host.talk(0x1f5a2)).into_owned();
    assert!(!want.is_empty());
    assert_eq!(s.2.text(&mut s.0, "LBL_HELP"), want);
    mouse_to(&mut s, "BTN_AVAIL10");
    assert_eq!(s.2.text(&mut s.0, "LBL_HELP"), "", "a card the player does not own");
    mouse_to(&mut s, "BTN_AVAIL02");
    assert_eq!(s.2.text(&mut s.0, "LBL_HELP"), want);
    mouse_to(&mut s, "BTN_CHOSEN0");
    assert_eq!(s.2.text(&mut s.0, "LBL_HELP"), "", "a chosen card");
}

/// The tutorial windows of a game: StartNewGame's two pages, the first card's, then the five pages
/// anchored at the hand and the End Turn pages three, each closed by its OK.
#[test]
fn the_games_tutorial_windows_walk_their_pages() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open_tutorial(&mut s, 12, 0);
    click(&mut s, "BTN_ATEXT");
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.window(), Some(0x96e7));
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.window(), Some(0x96e8), "the second page: ShowMultipleHelp's list");
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.window(), None);
    // The player's first turn: 0.1 s of light, then the card drawn and the window (the first time).
    for _ in 0..12 {
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
    }
    assert_eq!(s.2.window(), Some(0x96e9));
    // OK on its last (only) page: the five pages, the hand anchored.
    let mut seen = vec![];
    click(&mut s, "BTN_OK");
    for _ in 0..5 {
        seen.push(s.2.window().expect("a page"));
        click(&mut s, "BTN_OK");
    }
    assert_eq!(seen, [0x96ea, 0x96eb, 0x96ec, 0x96f3, 0x96f4]);
    // Closed on 0x96f4: the three pages of End Turn.
    let mut seen = vec![];
    for _ in 0..3 {
        seen.push(s.2.window().expect("a page"));
        click(&mut s, "BTN_OK");
    }
    assert_eq!(seen, [0x96ed, 0x96ee, 0x96ef]);
    assert_eq!(s.2.window(), None);
    assert_eq!(s.2.game().unwrap().state, 3);
    // While a window was up the sequence stood still (the panel was not the front one).
    let log = s.2.take_log().join("\n");
    assert!(log.contains("help closed on 0x96f4, ok"), "{log}");
}

/// the game's constructors store PlayPazaak's showTutorial in the tutorial window's enabled word ( on the
/// start screen, on the game), and ShowHelp and ShowMultipleHelp do nothing while it is 0: with no tutorial
/// not one window comes up, on either screen, through the game's first turn.
#[test]
fn without_the_tutorial_no_window_comes_up() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 0);
    click(&mut s, "BTN_ATEXT");
    click(&mut s, "BTN_OK");
    assert_eq!(s.2.window(), None, "StartNewGame's ShowMultipleHelp(0x96e7, 0x96e8)");
    for _ in 0..40 {
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
        assert_eq!(ui.window(), None, "the first card's 0x96e9 window");
        if ui.game().unwrap().state == 3 {
            break;
        }
    }
    assert_eq!(s.2.game().unwrap().state, 3);
}

/// : a hand card dragged onto one of the player's board cards, in state 3, is played; click on it
/// does the same and sets the mode back and the buttons.
#[test]
fn a_hand_card_dropped_on_the_board_is_played() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 0);
    begin(&mut s);
    for _ in 0..12 {
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
    }
    dismiss(&mut s);
    for _ in 0..12 {
        let (w, r, ui, _) = &mut s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
        if ui.window().is_some() {
            dismiss(&mut s);
        }
    }
    assert_eq!(s.2.game().unwrap().state, 3);
    let before = s.2.game().unwrap().game.a.board_len();
    // A drop on the opponent's board does nothing; on the player's, the card is played.
    {
        let (w, r, ui, _) = &mut s;
        ui.drop_card(w, r, "BTN_PLRSIDE0", Some("BTN_NPC1")).unwrap();
        assert_eq!(ui.game().unwrap().game.a.board_len(), before);
        ui.drop_card(w, r, "BTN_PLRSIDE0", Some("LBL_PLR1")).unwrap();
    }
    let g = s.2.game().unwrap();
    assert_eq!((g.game.a.board_len(), g.state), (before + 1, 4));
    assert_eq!(g.game.a.hand[0].kind, -1, "the card left the hand");
}

/// The game up to the player's first turn (state 3): the side deck accepted, every tutorial window read.
fn first_turn(s: &mut Setup) {
    open(s, 12, 0);
    begin(s);
    for _ in 0..40 {
        let (w, r, ui, _) = s;
        ui.advance(w, r, 1.0 / 30.0).unwrap();
        if ui.window().is_some() {
            dismiss(s);
        }
        if s.2.game().unwrap().state == 3 {
            return;
        }
    }
    panic!("no first turn: state {}", s.2.game().unwrap().state);
}

/// The panel's active control set to the control with this tag.
fn activate(s: &mut Setup, tag: &str) {
    use tsl_gui::world::Mem;
    let (w, _, ui, _) = s;
    let c = ui.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap();
    let panel = ui.panels()[0];
    w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, panel, &[c, 0]).unwrap();
    w.reset_scratch();
}

/// CSWGuiPazaakCard::Load: every card's highlight border pulses its alpha (SetPulsingAlpha(1, 0, 1) on : flags
/// bits 2 and 4) on the start screen and the game (the game's cards by their class's Load, pazaak_card.rs).
#[test]
fn the_cards_borders_pulse() {
    use tsl_gui::world::Mem;
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 0);
    let flags = |s: &mut Setup, tag: &str| {
        let c = s.2.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap();
        s.0.r32(c + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::PARAMS + 0x20).unwrap() & 0x1c
    };
    assert_eq!(flags(&mut s, "BTN_AVAIL00"), 0x14);
    assert_eq!(flags(&mut s, "BTN_CHOSEN9"), 0x14);
    // The buttons that are not cards keep the .gui's.
    assert_ne!(flags(&mut s, "BTN_ATEXT"), 0x14);
    begin(&mut s);
    assert_eq!(flags(&mut s, "BTN_PLRSIDE0"), 0x14);
    assert_eq!(flags(&mut s, "BTN_NPC8"), 0x14);
}

/// (the sign key, event 0x44, on the active hand card) and : a card with a sign has it flipped
/// another card is left alone.
#[test]
fn the_sign_key_flips_the_active_hand_card() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    {
        let g = s.2.game_mut().unwrap();
        g.game.a.hand[0] = tsl_pazaak::Card::new(0xc);
        g.game.a.hand[1] = tsl_pazaak::Card::new(2);
    }
    let sign = |s: &Setup, i: usize| s.2.game().unwrap().game.a.hand[i].flag;
    activate(&mut s, "BTN_PLRSIDE0");
    let (w, r, ui, _) = &mut s;
    ui.input(w, r, crate::gui_pazaak::EV_SIGN).unwrap();
    assert_eq!(sign(&s, 0), 1);
    let (w, r, ui, _) = &mut s;
    ui.input(w, r, crate::gui_pazaak::EV_SIGN).unwrap();
    assert_eq!(sign(&s, 0), 0);
    activate(&mut s, "BTN_PLRSIDE1");
    let (w, r, ui, _) = &mut s;
    ui.input(w, r, crate::gui_pazaak::EV_SIGN).unwrap();
    assert_eq!(sign(&s, 1), 0, "a plain +2 has no sign");
}

/// and set the hand mode 1 and 2 (a press only), and virtual method takes Esc as
/// "leave the mode" while one is set, as "forfeit?" only in mode 0.
#[test]
fn the_hand_mode_is_left_by_the_back_key_before_it_asks_to_forfeit() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    {
        let (w, _, ui, _) = &mut s;
        ui.press_zone(w, 1, false).unwrap();
    }
    assert_eq!(s.2.game().unwrap().mode, 0, "a release is not a press");
    for mode in [1, 2] {
        let (w, _, ui, _) = &mut s;
        ui.press_zone(w, mode, true).unwrap();
        assert_eq!(ui.game().unwrap().mode, mode);
        // The buttons are off in a mode: nothing but a hand card acts.
        let mut fx = Vec::new();
        let sq = ui.game_mut().unwrap();
        sq.end_turn(true, &mut fx);
        assert_eq!(sq.state, 3, "End Turn needs mode 0");
        let (w, r, ui, _) = &mut s;
        ui.input(w, r, gui_menu::EV_ESCAPE).unwrap();
        assert_eq!(ui.game().unwrap().mode, 0);
        assert!(ui.controls().iter().all(|c| c.0 != "BTN_OK"), "no forfeit box");
    }
    let (w, r, ui, _) = &mut s;
    ui.input(w, r, gui_menu::EV_ESCAPE).unwrap();
    assert!(ui.take_log().join("\n").contains("message 0xa5b9"), "mode 0: asks to forfeit");
}

/// two zones (the.gui has no controls for them, so the drop is told which): the sign zone flips the dragged
/// card's sign in any state; the play zone plays it in state 3.
#[test]
fn a_hand_card_dropped_on_the_zones_flips_or_plays() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    s.2.game_mut().unwrap().game.a.hand[2] = tsl_pazaak::Card::new(0xd);
    let before = s.2.game().unwrap().game.a.board_len();
    {
        let (w, r, ui, _) = &mut s;
        ui.drop_card(w, r, "BTN_PLRSIDE2", Some("ZONE_FLIP")).unwrap();
        assert_eq!(ui.game().unwrap().game.a.hand[2].flag, 1);
        ui.game_mut().unwrap().state = 4;
        ui.drop_card(w, r, "BTN_PLRSIDE2", Some("ZONE_FLIP")).unwrap();
        assert_eq!(ui.game().unwrap().game.a.hand[2].flag, 0, "any state");
        // The play zone needs state 3.
        ui.drop_card(w, r, "BTN_PLRSIDE2", Some("ZONE_PLAY")).unwrap();
        assert_eq!(ui.game().unwrap().game.a.board_len(), before);
        ui.game_mut().unwrap().state = 3;
        ui.drop_card(w, r, "BTN_PLRSIDE2", Some("ZONE_PLAY")).unwrap();
    }
    assert_eq!(s.2.game().unwrap().game.a.board_len(), before + 1);
}

#[test]
fn a_hand_card_dragged_onto_the_board_by_the_mouse_is_played() {
    use tsl_gui::world::Mem;
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    let before = s.2.game().unwrap().game.a.board_len();
    let card = s.2.controls().iter().find(|t| t.0 == "BTN_PLRSIDE0").map(|t| t.2).unwrap();
    // The constructor's card: CSWGuiPazaakCard's dispatch table, its face label, the hand card's four events.
    assert_eq!(s.0.r32(card).unwrap(), tsl_render::pazaak_ctor::CARD_VTABLE);
    assert_eq!(s.2.controls().iter().find(|t| t.0 == "LBL_PLRSIDE0").map(|t| t.2), Some(card + 0x1d0));
    assert_eq!(s.0.r32(card + tsl_gui::obj::control::EVENTS + 4).unwrap(), 4);
    mouse_to(&mut s, "BTN_PLRSIDE0");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_PLR2");
    assert_eq!(dragged(&mut s), card);
    press(&mut s, false);
    assert_eq!(dragged(&mut s), 0);
    let m = s.0.manager;
    assert_eq!(s.0.r32(m + tsl_gui::obj::manager::CAPTURE).unwrap(), 0, "ReleaseMouse");
    let g = s.2.game().unwrap();
    assert_eq!((g.game.a.board_len(), g.state), (before + 1, 4));
    assert_eq!(g.game.a.hand[0].kind, -1, "the card left the hand");
}

/// The constructor's = 0 on the player's nine board cards: a board card with a face is never the one dragged, however
/// far the mouse goes from the press.
#[test]
fn the_players_board_cards_are_not_dragged() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    // The opening draw put the first main-deck card on the board.
    assert!(s.2.game().unwrap().game.a.board_len() >= 1);
    mouse_to(&mut s, "BTN_PLR0");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_XTEXT");
    assert_eq!(dragged(&mut s), 0);
    press(&mut s, false);
}

/// CSWGuiPazaakCard::Draw through the card's dispatch table: an active card draws its border
/// and then its highlight border, and no text; another card is CSWGuiButton::Draw, without the highlight.
#[test]
fn an_active_card_draws_its_border_then_its_highlight() {
    use tsl_gui::world::Mem;
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    let card = s.2.controls().iter().find(|t| t.0 == "BTN_PLRSIDE1").map(|t| t.2).unwrap();
    let w = &mut s.0;
    let names = |w: &mut MemWorld<ResHost>, active: bool| -> (Vec<String>, usize) {
        w.wbits(card + tsl_gui::obj::control::FLAGS, 1, u32::from(active)).unwrap();
        w.take_draws();
        w.vcall(card, 0x38, &[1f32.to_bits()]).unwrap();
        w.reset_scratch();
        let draws = w.take_draws();
        let images = draws.iter().filter_map(|d| if let tsl_gui::mem::Draw::Image { name, .. } = d { Some(String::from_utf8_lossy(name).to_ascii_lowercase()) } else { None }).collect();
        let texts = draws.iter().filter(|d| matches!(d, tsl_gui::mem::Draw::Text { .. })).count();
        (images, texts)
    };
    let (active, active_texts) = names(w, true);
    let (idle, _) = names(w, false);
    assert_eq!(active.len(), 2, "{active:?}");
    assert_eq!(active_texts, 0, "an active card draws no text");
    assert_eq!(active[0], idle[0], "the border first, as the idle card draws it");
    assert!(!idle.contains(&active[1]), "the highlight's fill is the active card's only: {active:?} {idle:?}");
}

/// at the constructor's end: the B button's glyph before
/// the button's text.
#[test]
fn the_forfeit_button_reads_the_b_glyph_first() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 0);
    begin(&mut s);
    let (w, _, ui, _) = &mut s;
    let text = ui.text(w, "BTN_FORFEITGAME");
    assert!(text.starts_with("\u{11} ") && text.len() > 2, "{text:?}");
}

/// The popup's speed buttons (CSWGuiSpeedButton, /, as the popup's constructor sets them: the first delay 0.5
/// s, then 0x3d888889 between the steps): the press takes one off at once (0x16256 -> -> virtual method(0x2f))
/// held past half a second it repeats every fifteenth of a second down to 1, the release is no further step.
#[test]
fn the_wagers_speed_buttons_repeat_while_held() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 40);
    mouse_to(&mut s, "BTN_LESS");
    press(&mut s, true);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "39", "the press steps at once");
    let step = |s: &mut Setup, seconds: f32| {
        let (w, r, ui, _) = s;
        ui.advance(w, r, seconds).unwrap();
    };
    step(&mut s, 0.4);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "39", "before the first delay");
    step(&mut s, 0.1);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "38", "the delay passed: one step (the timer below zero once)");
    // A third of a second: the timer (about -0.0 after the last step) takes the interval back five times.
    step(&mut s, 1.0 / 3.0);
    let after: i32 = s.2.text(&mut s.0, "LBL_WAGERVAL").parse().unwrap();
    assert!((32..=34).contains(&after), "about five steps of a fifteenth of a second: {after}");
    press(&mut s, false);
    step(&mut s, 1.0);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), after.to_string(), "released: no more steps");
    // BTN_MORE held: up to the maximum and no further.
    mouse_to(&mut s, "BTN_MORE");
    press(&mut s, true);
    step(&mut s, 0.5);
    for _ in 0..40 {
        step(&mut s, 1.0 / 15.0);
    }
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "40");
    press(&mut s, false);
}

/// The popup's keys through virtual method: down (0x32) and up (0x31) step the wager, Enter (0x27) puts it in the game
/// and takes the popup away.
#[test]
fn the_wagers_keys_step_and_accept() {
    use tsl_gui::world::Mem;
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 5);
    let key = |s: &mut Setup, e: u32| {
        let (w, r, ui, _) = s;
        ui.input(w, r, e).unwrap();
    };
    key(&mut s, gui_menu::EV_DOWN);
    key(&mut s, gui_menu::EV_DOWN);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "3");
    key(&mut s, gui_menu::EV_UP);
    assert_eq!(s.2.text(&mut s.0, "LBL_WAGERVAL"), "4");
    key(&mut s, gui_menu::EV_ACCEPT);
    assert!(s.2.take_log().iter().any(|l| l == "pazaak: wager 4"));
    let panel = s.2.panels()[0];
    let first = s.2.controls().iter().find(|t| t.0 == "BTN_AVAIL00").map(|t| t.2).unwrap();
    assert_eq!(s.0.r32(panel + tsl_gui::obj::panel::ACTIVE).unwrap(), first);
    assert_eq!(s.2.panels().len(), 1, "the popup is gone");
}

/// The start screen's events through virtual method: 0x2a (Tab) empties the side deck; 0x36 on an
/// available card keeps it and takes the focus to the chosen row's kept card (the constructor's first, BTN_CHOSEN0); 0x35
/// there keeps that one and takes the focus back to the kept available card.
#[test]
fn the_start_screens_keys_clear_and_change_rows() {
    use tsl_gui::world::Mem;
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    open(&mut s, 12, 0);
    assert!(s.2.start_state().unwrap().0.iter().all(|&k| k >= 0));
    let key = |s: &mut Setup, e: u32| {
        let (w, r, ui, _) = s;
        ui.input(w, r, e).unwrap();
    };
    key(&mut s, gui_menu::EV_NEXT_MEMBER);
    assert!(s.2.start_state().unwrap().0.iter().all(|&k| k == -1), "0x2a empties the chosen slots");
    let at = |s: &Setup, tag: &str| s.2.controls().iter().find(|t| t.0 == tag).map(|t| t.2).unwrap();
    let panel = s.2.panels()[0];
    activate(&mut s, "BTN_AVAIL12");
    key(&mut s, 0x36);
    assert_eq!(s.0.r32(panel + tsl_gui::obj::panel::ACTIVE).unwrap(), at(&s, "BTN_CHOSEN0"));
    key(&mut s, 0x35);
    assert_eq!(s.0.r32(panel + tsl_gui::obj::panel::ACTIVE).unwrap(), at(&s, "BTN_AVAIL12"), "the kept available card");
}

/// ~CSWGuiPazaakCard clears the manager's when it holds the card: a screen that goes while a card is
/// drawn at the mouse leaves no id of a removed card in the manager.
#[test]
fn a_screen_taken_away_leaves_no_dragged_card_in_the_manager() {
    let cards = vec![1i64; 23];
    let Some(mut s) = setup(&cards, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]) else { return };
    first_turn(&mut s);
    mouse_to(&mut s, "BTN_PLRSIDE0");
    press(&mut s, true);
    mouse_to(&mut s, "BTN_PLR2");
    assert_ne!(dragged(&mut s), 0, "the card is at the mouse");
    let (w, _, ui, _) = &mut s;
    ui.close(w).unwrap();
    assert_eq!(dragged(&mut s), 0);
}
