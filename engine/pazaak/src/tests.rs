use super::*;
use crate::deck::{card_of_cell, label, load_initial_side_deck};
use crate::sequence::{Effect, Sequence};

fn c(kind: i32) -> Card {
    Card::new(kind)
}

fn board(p: &mut Player, kinds: &[i32]) {
    for (i, &k) in kinds.iter().enumerate() {
        p.board[i] = c(k);
    }
}

#[test]
fn card_values_follow_expected_table() {
    assert_eq!(c(0).value(), 1);
    assert_eq!(c(5).value(), 6);
    assert_eq!(c(6).value(), -1);
    assert_eq!(c(0x17).value(), 1);
    assert_eq!(c(0x20).value(), 10);
    assert_eq!(c(-1).value(), 0);
    // A +/- card: positive with the flag clear, negative with it set.
    assert_eq!(Card { kind: 0xe, flag: 0, value: 0 }.value(), 3);
    assert_eq!(Card { kind: 0xe, flag: 1, value: 0 }.value(), -3);
    // A value changer without a value takes 1, in the card.
    let mut v = Card { kind: 0x16, flag: 1, value: 0 };
    assert_eq!(v.value(), -1);
    assert_eq!(v.value, 1);
    // A doubler counts the value it was given.
    assert_eq!(Card { kind: 0x13, flag: 0, value: 4 }.value(), 4);
}

#[test]
fn the_deck_is_shuffled_with_forty_rand_calls_and_swap_with_last() {
    let mut g = Pazaak::new();
    let mut calls = 0;
    g.shuffle(&mut || {
        calls += 1;
        0
    });
    assert_eq!(calls, 40);
    // rand % 40 = 0 takes pool[0] (the 1), then pool[0] is the old last (a 10), then a 9...
    let kinds: Vec<i32> = g.deck.iter().take(4).map(|c| c.kind).collect();
    assert_eq!(kinds, [0x17, 0x20, 0x1f, 0x1e]);
    assert_eq!(g.top, 0x27);
}

#[test]
fn a_draw_takes_the_top_and_a_used_up_deck_reshuffles_first() {
    let mut g = Pazaak::new();
    let mut calls = 0;
    let mut rand = || {
        calls += 1;
        0
    };
    let first = g.draw(&mut rand);
    assert_eq!(g.top, 0x26);
    assert_eq!(first, g.deck[0x27]);
    g.top = -1;
    g.draw(&mut rand);
    assert_eq!(calls, 80);
}

#[test]
fn choosing_a_side_deck_takes_four_of_ten_at_random() {
    let mut ten: [Card; 10] = std::array::from_fn(|i| c(i as i32));
    let mut p = Player::new();
    let mut seq = [9, 0, 5, 3].into_iter();
    p.choose_sidedeck(&mut ten, &mut || seq.next().unwrap());
    // rand % 10 = 9 -> card 9; % 9 = 0 -> card 0; % 8 = 5 -> card 5; % 7 = 3 -> card 3.
    assert_eq!(p.hand.map(|c| c.kind), [9, 0, 5, 3]);
    assert!(ten.iter().filter(|c| c.kind == -1).count() == 4);
}

#[test]
fn a_player_stands_at_twenty_or_with_a_full_board() {
    let mut p = Player::new();
    board(&mut p, &[0x20, 0x20]);
    p.add_to_board(0x17 + 7, 0, 0); // an 8 on 20 over: busts, but the stand is from the full check
    assert_eq!(p.stand, 0, "20+8 isn't 20 and the board isn't full");
    let mut q = Player::new();
    board(&mut q, &[0x20, 0x20]);
    q.add_to_board(0x16 + 1, 0, 0); // 10 + 10 + 1 = 21
    assert_eq!(q.stand, 0);
    let mut r = Player::new();
    board(&mut r, &[0x20, 0x20]);
    r.add_to_board(0x0, 0, 0);
    r.add_to_board(0x0, 0, 0);
    // 10 + 10 + 1 + 1 = 22.
    let mut s = Player::new();
    board(&mut s, &[0x20, 0x1f]);
    s.add_to_board(0x17 + 0, 0, 0); // 10 + 9 + 1 = 20
    assert_eq!(s.stand, 1);
}

#[test]
fn a_doubler_takes_the_last_cards_value_and_a_flip_the_value_one() {
    let mut p = Player::new();
    board(&mut p, &[0x17 + 4]);
    p.add_to_board(0x13, 0, 0);
    assert_eq!(p.board[1].value, 5);
    assert_eq!(p.total(), 10);
    p.add_to_board(0x14, 0, 9);
    assert_eq!(p.board[2].value, 1);
}

#[test]
fn a_flip_turns_the_matching_cards_negative() {
    let mut p = Player::new();
    board(&mut p, &[1, 3, 0x17 + 1, 0x17 + 2]); // +2, +4, 2, 3
    p.flip(2, 4);
    assert_eq!(p.total(), -2 - 4 - 2 + 3);
    // The +/- card flips by its flag.
    let mut q = Player::new();
    q.board[0] = Card { kind: 0xd, flag: 0, value: 0 };
    q.flip(2, 4);
    assert_eq!(q.board[0].flag, 1);
}

#[test]
fn the_set_goes_to_the_higher_total_a_bust_loses_and_a_tie_to_the_tiebreaker() {
    let mut g = Pazaak::new();
    board(&mut g.a, &[0x17 + 8, 0x17 + 8]); // 18
    board(&mut g.b, &[0x17 + 7, 0x17 + 7]); // 16
    g.a.stand = 1;
    assert_eq!(g.result(), 0, "the opponent hasn't stood");
    g.b.stand = 1;
    assert_eq!(g.result(), 1);
    board(&mut g.b, &[0x17 + 9, 0x17 + 9, 0x17]); // 21: a bust, both stand
    g.b.stand = 0;
    assert_eq!(g.result(), 1);
    assert_eq!(g.b.stand, 1);
    // A tie: equal totals, a tiebreaker (+/-1T) decides.
    let mut t = Pazaak::new();
    board(&mut t.a, &[0x17 + 8, 0x12]); // 9 + 1
    board(&mut t.b, &[0x17 + 9]); // 10
    t.a.stand = 1;
    t.b.stand = 1;
    assert_eq!(t.result(), 1);
    board(&mut t.a, &[0x17 + 9]);
    t.a.board[1] = EMPTY;
    assert_eq!(t.result(), 3);
}

#[test]
fn nine_cards_without_a_bust_win_the_set() {
    let mut g = Pazaak::new();
    board(&mut g.a, &[0, 0, 0, 0, 0, 0, 0, 0, 0]); // nine +1s: 9
    board(&mut g.b, &[0x17 + 9, 0x17 + 8]); // 19
    g.a.stand = 1;
    g.b.stand = 1;
    assert_eq!(g.result(), 1);
}

#[test]
fn the_ai_draws_first_then_stands_on_eighteen_or_more() {
    let mut g = Pazaak::new();
    g.shuffle(&mut || 0);
    let mut none = || -> i32 { panic!("no rand") };
    // State 0, not standing: a draw (the deck's top: 0x27 is a 6 after the zero shuffle's order).
    let s = g.ai_step(0, &mut none);
    assert_eq!(s, 1);
    assert_eq!(g.b.board_len(), 1);
    // State 1 with a total of 18 and an empty hand: nothing to play, 18 >= 0x12: stand.
    let mut h = Pazaak::new();
    board(&mut h.b, &[0x17 + 8, 0x17 + 8]);
    board(&mut h.a, &[0x17 + 4]);
    assert_eq!(h.ai_step(1, &mut none), 3);
    assert_eq!(h.b.stand, 1);
    // With 12 and no hand, it ends the turn without standing (the lowest play is under 16).
    let mut k = Pazaak::new();
    board(&mut k.b, &[0x17 + 5, 0x17 + 5]);
    board(&mut k.a, &[0x17 + 4]);
    assert_eq!(k.ai_step(1, &mut none), 4);
    assert_eq!(k.b.stand, 0);
    // States 3 and 4 are over.
    assert_eq!(k.ai_step(3, &mut none), 0);
    assert_eq!(k.ai_step(4, &mut none), 0);
}

#[test]
fn the_ai_plays_a_hand_card_that_makes_nineteen_or_twenty() {
    let mut g = Pazaak::new();
    board(&mut g.b, &[0x17 + 7, 0x17 + 6]); // 8 + 7 = 15
    g.b.hand[0] = c(3); // +4: 19
    board(&mut g.a, &[0x17 + 3]);
    let mut none = || -> i32 { panic!("no rand") };
    // 19 >= 0x12 and low (the smallest play) is 19, over 0xb: the card is played.
    assert_eq!(g.ai_step(1, &mut none), 2);
    assert_eq!(g.b.hand[0], EMPTY);
    assert_eq!(g.b.total(), 19);
}

#[test]
fn the_ai_gives_up_a_bust_when_the_human_stands_high_with_sets_to_spare() {
    let mut g = Pazaak::new();
    board(&mut g.b, &[0x20, 0x20, 0x17 + 4]); // 25
    board(&mut g.a, &[0x20, 0x17 + 7]); // 18
    let mut none = || -> i32 { panic!("no rand") };
    assert_eq!(g.ai_step(1, &mut none), 4);
}

#[test]
fn the_turn_machine_alternates_who_starts_and_plays_a_set() {
    let mut s = Sequence::new(Pazaak::new(), false);
    let mut rand = || 0;
    let mut fx = Vec::new();
    // State 0: the toggle (1) means the player starts, and the toggle flips.
    assert!(s.step(&mut rand, &mut fx));
    assert_eq!((s.state, s.starter), (1, 0));
    assert!(!s.step(&mut rand, &mut fx));
    assert_eq!(s.state, 2);
    assert_eq!(fx, [Effect::Lights(true), Effect::Sound("mgs_startturn")]);
    assert_eq!(s.timer, 0.1);
    // The timer runs out in a frame, then the draw.
    let fx = s.update(0.2, &mut rand);
    assert_eq!(fx, [Effect::Refresh, Effect::PanelDraw(0.2)]);
    let fx = s.update(0.0, &mut rand);
    assert!(fx.contains(&Effect::Sound("mgs_drawmain")));
    assert_eq!(s.state, 3);
    assert_eq!(s.game.a.board_len(), 1);
    // A new game: the other player starts via state 6 (turn lights, sound, 0.1s delay).
    let mut t = Sequence::new(Pazaak::new(), false);
    t.starter = 0;
    t.step(&mut rand, &mut Vec::new());
    assert_eq!(t.state, 6);
    let mut fx2 = Vec::new();
    t.step(&mut rand, &mut fx2);
    assert_eq!(t.state, 7);
    assert_eq!(t.timer, 0.1);
    assert_eq!(fx2[0..2], [Effect::Lights(false), Effect::Sound("mgs_startturn")]);
}

#[test]
fn ending_the_turn_and_standing_follow_expected_conditions() {
    let mut s = Sequence::new(Pazaak::new(), false);
    let mut fx = Vec::new();
    s.end_turn(true, &mut fx);
    assert!(fx.is_empty(), "not the player's turn");
    s.state = 3;
    s.end_turn(false, &mut fx);
    assert!(fx.is_empty(), "the button's is 0: no press");
    s.end_turn(true, &mut fx);
    assert_eq!(s.state, 5);
    assert_eq!(s.timer, 0.4);
    let mut t = Sequence::new(Pazaak::new(), false);
    t.state = 4;
    t.stand(true, &mut Vec::new());
    assert_eq!(t.game.a.stand, 1);
    assert_eq!(t.state, 5);
}

#[test]
fn a_won_set_counts_and_three_end_the_match() {
    let mut s = Sequence::new(Pazaak::new(), false);
    let mut rand = || 0;
    board(&mut s.game.a, &[0x20, 0x17 + 7]); // 18
    board(&mut s.game.b, &[0x17 + 7]); // 8
    s.game.a.stand = 1;
    s.game.b.stand = 1;
    s.state = 5;
    let mut fx = Vec::new();
    assert!(s.step(&mut rand, &mut fx));
    assert_eq!(s.state, 8);
    s.step(&mut rand, &mut fx);
    assert_eq!(s.game.a.sets, 1);
    assert!(fx.contains(&Effect::Message(MsgBox::Own, 0x7e4e)));
    assert_eq!(s.state, 9);
    s.step(&mut rand, &mut fx);
    assert!(fx.contains(&Effect::Sound("mgs_winset")));
    assert_eq!(s.state, 10);
    s.message_closed(&mut fx);
    assert_eq!(s.state, 0xb);
    s.game.a.sets = 2;
    s.state = 8;
    s.game.a.board = [EMPTY; 9];
    board(&mut s.game.a, &[0x20, 0x17 + 7]);
    s.step(&mut rand, &mut fx);
    assert!(fx.contains(&Effect::Message(MsgBox::Own, 0x7e50)));
    s.state = 9;
    s.step(&mut rand, &mut fx);
    s.message_closed(&mut fx);
    assert_eq!(s.state, 0xc);
    fx.clear();
    s.step(&mut rand, &mut fx);
    assert_eq!(fx, [Effect::RemovePending, Effect::Finish { won: true }]);
}

#[test]
fn the_2da_cells_become_cards() {
    assert_eq!(card_of_cell("+3"), c(2));
    assert_eq!(card_of_cell("-4"), c(9));
    assert_eq!(card_of_cell("*6"), c(0x11));
    assert_eq!(card_of_cell("$$"), c(0x13));
    assert_eq!(card_of_cell("F1"), c(0x14));
    assert_eq!(card_of_cell("F2"), c(0x15));
    assert_eq!(card_of_cell("TT"), c(0x12));
    assert_eq!(card_of_cell("VV"), c(0x16));
}

#[test]
fn a_negative_deck_number_picks_a_row_with_one_rand_call() {
    let mut calls = 0;
    let deck = load_initial_side_deck(-1, 15, &|row, i| if row == 12 { format!("+{}", i % 6 + 1) } else { "VV".into() }, &mut || {
        calls += 1;
        27 // 27 % 15 = 12
    });
    assert_eq!(calls, 1);
    assert_eq!(deck[0], c(0));
    assert_eq!(deck[6], c(0));
    let mut none = || -> i32 { panic!("a given row needs no rand") };
    let deck = load_initial_side_deck(3, 15, &|_, _| "F1".into(), &mut none);
    assert_eq!(deck[9], c(0x14));
}

#[test]
fn card_labels_and_frames() {
    assert_eq!(label(0, 0, 0), b"+1");
    assert_eq!(label(8, 0, 0), b"-3");
    assert_eq!(label(0xe, 0, 0), b"+3");
    assert_eq!(label(0xe, 1, 0), b"-3");
    assert_eq!(label(0x12, 1, 0), b"-1T");
    assert_eq!(label(0x13, 0, 0), b"D");
    assert_eq!(label(0x13, 0, 6), b"6");
    assert_eq!(label(0x14, 0, 0), b"2&4");
    assert_eq!(label(0x20, 0, 0), b"10");
    assert_eq!(deck::frame(2, 0), "PCARDS_POS_P");
    assert_eq!(deck::frame(0xc, 1), "PCARDS_DBLNEG_P");
    assert_eq!(deck::frame(0x13, 0), "PCARDS_GOLD_P");
    assert_eq!(deck::frame(0x17, 0), "PCARDS_GENERIC_P");
    assert_eq!(deck::frame(-1, 0), "");
}

#[test]
fn new_players_and_games_are_empty() {
    let p = Player::new();
    assert!(p.hand.iter().chain(p.board.iter()).all(|c| *c == EMPTY));
    assert_eq!((p.stand, p.sets), (0, 0));
    let g = Pazaak::new();
    assert_eq!((g.wager, g.opponent, g.top, g.ai_state), (0, 0x7f00_0000, -1, 0));
}

#[test]
fn the_screens_calls_match_expected() {
    use crate::sequence::{self, CYAN, END_TURN, FLIP_ZONE, PLAY_ZONE, RED};
    let mut s = Sequence::new(Pazaak::new(), false);
    s.state = 3;
    s.game.a.hand[1] = c(0xc);
    let mut fx = Vec::new();
    assert!(s.play_card(1, &mut fx));
    assert_eq!(fx, [Effect::Flash(PLAY_ZONE, CYAN), Effect::Sound("mgs_playside"), Effect::Unselect(1), Effect::Refresh, Effect::FocusLinks]);
    s.game.a.hand[2] = c(0x12);
    let mut fx = Vec::new();
    s.flip_button(HandControl { id: 2, is_card: true }, &mut fx);
    assert_eq!(fx, [Effect::Flash(FLIP_ZONE, CYAN), Effect::GuiSound(0), Effect::Refresh]);
    assert_eq!(s.game.a.hand[2].flag, 1);
    // The active control must be the hand card its id names.
    let mut fx = Vec::new();
    s.toggle_active(Some(HandControl { id: 2, is_card: false }), &mut fx);
    assert!(fx.is_empty());
    // The opponent's turn's end flashes End Turn red (AI state 2: behind a standing player, it ends its turn: 4).
    let mut t = Sequence::new(Pazaak::new(), false);
    t.state = 7;
    board(&mut t.game.a, &[0x17 + 9, 0x17 + 7]); // 18
    board(&mut t.game.b, &[0x17 + 9]); // 10
    t.game.a.stand = 1;
    t.game.ai_state = 2;
    let mut fx = Vec::new();
    assert!(!t.step(&mut || 0, &mut fx));
    assert_eq!(fx, [Effect::Flash(END_TURN, RED), Effect::GuiSound(0), Effect::Refresh]);
    // State 8 with a result: the own box without a cancel button, then its text.
    let mut u = Sequence::new(Pazaak::new(), false);
    board(&mut u.game.a, &[0x17 + 9, 0x17 + 7]);
    u.game.a.stand = 1;
    u.game.b.stand = 1;
    u.state = 8;
    let mut fx = Vec::new();
    u.step(&mut || 0, &mut fx);
    assert_eq!(fx, [Effect::AllowCancel(MsgBox::Own, false), Effect::Message(MsgBox::Own, 0x7e4e), Effect::Refresh]);
    let mut fx = Vec::new();
    u.step(&mut || 0, &mut fx);
    assert_eq!(fx, [Effect::Sound("mgs_winset"), Effect::BoxColours(MsgBox::Own), Effect::Callback(MsgBox::Own, sequence::SET_OVER), Effect::ShowMessage(MsgBox::Own), Effect::Refresh]);
    // The first draw's window beside the first board card.
    let mut v = Sequence::new(Pazaak::new(), true);
    v.state = 2;
    let mut fx = Vec::new();
    v.step(&mut || 0, &mut fx);
    assert_eq!(&fx[1..3], [Effect::Tutorial(0x96e9), Effect::TutorialBeside(sequence::PLR_BOARD)]);
    assert_eq!(sequence::light_fills(true), ("pz_playerliteon", "PZ_PLAYERLITEOFF"));
    assert_eq!(sequence::light_fills(false), ("pz_playerliteoff", "pz_playerliteon"));
    // virtual method's compare takes a timer that is not a number as below zero.
    let mut w = Sequence::new(Pazaak::new(), false);
    w.timer = f32::NAN;
    w.state = 0xa;
    assert_eq!(w.update(0.1, &mut || 0), [Effect::PanelDraw(0.1)]);
    assert!(w.timer.is_nan(), "the steps ran: the timer is not run down");
}

#[test]
fn the_screens_open_input_and_forfeit() {
    use crate::sequence::{FORFEIT, FORFEIT_STRREF};
    let mut s = Sequence::new(Pazaak::new(), false);
    let mut fx = Vec::new();
    s.open(&mut fx);
    assert_eq!(fx, [Effect::Refresh, Effect::TutorialPages(&[0x96e7, 0x96e8]), Effect::HandEnabled(1), Effect::Activate(0x38c8), Effect::PlayerName, Effect::FocusLinks, Effect::PanelAdded]);
    let ask = |text_first: bool| {
        let mut v = vec![Effect::GuiSound(0), Effect::InGameGui, Effect::AllowCancel(MsgBox::InGame, true), Effect::Callback(MsgBox::InGame, FORFEIT)];
        let (t, b) = (Effect::Message(MsgBox::InGame, FORFEIT_STRREF), Effect::BoxColours(MsgBox::InGame));
        if text_first {
            v.extend([t, b]);
        } else {
            v.extend([b, t]);
        }
        v.push(Effect::ShowMessage(MsgBox::InGame));
        v
    };
    let mut fx = Vec::new();
    s.input(0x28, 1, &mut fx);
    let mut want = ask(true);
    want.push(Effect::PanelInput(0x28, 1));
    assert_eq!(fx, want);
    let mut fx = Vec::new();
    s.forfeit_button(&mut fx);
    assert_eq!(fx, ask(false));
    s.mode = 2;
    let mut fx = Vec::new();
    s.input(0x2e, 1, &mut fx);
    assert_eq!((fx, s.mode), (vec![Effect::HandEnabled(0), Effect::PanelInput(0x2e, 1)], 0));
    let mut fx = Vec::new();
    s.input(0x28, 0, &mut fx);
    assert_eq!(fx, [Effect::PanelInput(0x28, 0)]);
    let mut fx = Vec::new();
    s.forfeit_answered(true, &mut fx);
    assert_eq!(fx, [Effect::InGameGui, Effect::RemovePending, Effect::Finish { won: false }]);
}

#[test]
fn auto_stand_on_natural_twenty_blocks_play_card_during_delay() {
    let mut s = Sequence::new(Pazaak::new(), false);
    // Board already has 10; next draw is a 10 -> hits 20 and auto-stands in State 2.
    board(&mut s.game.a, &[0x20]);
    s.game.deck[0] = c(0x20);
    s.game.top = 0;
    s.game.a.hand[0] = c(0); // +1 card in hand
    s.state = 2;
    let mut fx = Vec::new();
    s.step(&mut || 0, &mut fx);
    assert_eq!(s.state, 3);
    assert_eq!(s.game.a.stand, 1);
    assert_eq!(s.timer, 0.4);
    assert_eq!(s.game.a.total(), 20);
    // Clicking or dropping a hand card during the 0.4s delay must NOT bust the natural 20.
    let mut play_fx = Vec::new();
    assert!(!s.play_card(0, &mut play_fx));
    assert!(play_fx.is_empty());
    assert_eq!(s.game.a.total(), 20);
    assert_eq!(s.game.a.hand[0], c(0));
}

#[test]
fn standing_ahead_in_state_two_sets_delay_and_blocks_play_card() {
    let mut s = Sequence::new(Pazaak::new(), false);
    board(&mut s.game.b, &[0x17 + 9, 0x17 + 4]); // 15
    s.game.b.stand = 1;
    board(&mut s.game.a, &[0x20]); // 10
    s.game.deck[0] = c(0x17 + 7); // 8 -> total 18 > 15
    s.game.top = 0;
    s.game.a.hand[0] = c(5); // +6
    s.state = 2;
    let mut fx = Vec::new();
    s.step(&mut || 0, &mut fx);
    assert_eq!(s.game.a.stand, 1);
    assert_eq!(s.timer, 0.4);
    assert!(!s.play_card(0, &mut Vec::new()));
}

#[test]
fn stand_requires_mode_zero() {
    let mut s = Sequence::new(Pazaak::new(), false);
    s.state = 3;
    s.mode = 1;
    let mut fx = Vec::new();
    s.stand(true, &mut fx);
    assert!(fx.is_empty());
    assert_eq!(s.game.a.stand, 0);
}

#[test]
fn malformed_2da_cells_and_changer_label_and_negative_rand() {
    assert_eq!(card_of_cell(""), EMPTY);
    assert_eq!(card_of_cell("****"), EMPTY);
    assert_eq!(card_of_cell("  "), EMPTY);
    assert_eq!(card_of_cell("+9"), EMPTY);
    assert_eq!(card_of_cell("??"), EMPTY);
    assert_eq!(label(0x16, 0, 0), b"\xb11|2");
    assert_eq!(label(0x16, 1, 0), b"-1");
    assert_eq!(label(0x16, 0, 2), b"2");
    assert_eq!(label(0x16, 1, 2), b"-2");

    // Negative RNG outputs must not panic in deck loading, sidedeck pick, or main deck shuffle.
    let mut neg = || -7;
    let mut ten = load_initial_side_deck(-1, 5, &|row, _| {
        assert!((0..5).contains(&row));
        "+2".into()
    }, &mut neg);
    let mut p = Player::new();
    p.choose_sidedeck(&mut ten, &mut neg);
    assert!(p.hand.iter().all(|&card| card == c(1)));
    let mut g = Pazaak::new();
    g.shuffle(&mut neg);
    assert_eq!(g.top, 39);
}

#[test]
fn best_play_value_changer_does_not_clobber_earlier_best_flag() {
    let mut p = Player::new();
    board(&mut p, &[0x20, 0x20, 0x17 + 2]); // 23 (bust)
    p.hand[0] = Card { kind: 0xf, flag: 0, value: 0 }; // +/-4 -> -4 brings to 19 (flag = 1)
    p.hand[1] = Card { kind: 0x16, flag: 0, value: 0 }; // +/-1|2 -> at best 21 (still bust)
    let (total, idx) = p.best_play(0);
    assert_eq!((total, idx), (19, 0));
    assert_eq!(p.hand[0].flag, 1, "must keep negative flag on chosen +/-4 card");
}
