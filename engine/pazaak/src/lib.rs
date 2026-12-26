//! KOTOR II's pazaak: CSWPazaak and CPazaakPlayer, offset for
//! offset and step by step with the engine, over a closure for the CRT's `rand`.
//!
//! the game's objects, as this crate lays them out:
//! - a **card** is three DWORDs (`Card`): the kind (-1 none; 0-5 `+1` to `+6`; 6-11 `-1` to `-6`
//! 0xc-0x11 the `+/-` cards; 0x12 the tiebreaker `+/-1T`; 0x13 `D`, the doubler; 0x14 `2&4`, 0x15
//! `3&6`, the flips; 0x16 `+/-1/2`, the value changer; 0x17-0x20 the main deck's 1 to 10), a flag
//! (a `+/-` card's sign, a tiebreaker's sign, a value changer's sign) and a value (the number a
//! card was given when played: a `D` takes the last card's, a value changer 1 or 2, a flip's 1)
//! - a **player** (`CPazaakPlayer`, 0xa4 bytes): the hand (4 cards, +0), the board
//! the stand flag and the sets won
//!
//! `Sequence` is CSWGuiPazaakGame::DoGameSequence's state machine without the screen:
//! what it decides, and the sounds, images and messages it asks for as `Effect`s.

pub mod deck;
pub mod sequence;

pub use sequence::{Effect, HandControl, MsgBox, Onto, Sequence};

/// : each card kind's value.
pub const VALUES: [i32; 33] = [1, 2, 3, 4, 5, 6, -1, -2, -3, -4, -5, -6, 1, 2, 3, 4, 5, 6, 1, 1, 0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

/// A card: kind, flag, value (three DWORDs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Card {
    pub kind: i32,
    pub flag: i32,
    pub value: i32,
}

/// An empty slot: kind -1.
pub const EMPTY: Card = Card { kind: -1, flag: 0, value: 0 };

impl Card {
    pub const fn new(kind: i32) -> Card {
        Card { kind, flag: 0, value: 0 }
    }

    /// : the number the card counts for. A value changer with no value takes 1, in the
    /// card (the only write).
    pub fn value(&mut self) -> i32 {
        if self.kind < 0 {
            0
        } else if ((self.kind < 0xc || self.kind > 0x11) && self.kind != 0x12) || self.flag == 0 {
            if self.kind == 0x13 {
                self.value
            } else if self.kind == 0x16 {
                if self.value == 0 {
                    self.value = 1;
                }
                if self.flag == 0 { self.value } else { -self.value }
            } else if self.kind == 0x14 || self.kind == 0x15 || self.value == 0 {
                table(self.kind)
            } else {
                self.value
            }
        } else {
            -table(self.kind)
        }
    }

    /// Whether the player picks the card's sign before playing it (the `+/-` cards 0xc-0x11, the
    /// tiebreaker 0x12 and the value changer 0x16: test, RefreshDisplay's).
    pub fn has_sign(&self) -> bool {
        (self.kind >= 0xc && self.kind <= 0x11) || self.kind == 0x12 || self.kind == 0x16
    }
}

fn table(kind: i32) -> i32 {
    // the engine indexes its 33-entry table unchecked; no kind the game makes is outside it.
    VALUES.get(kind as usize).copied().unwrap_or(0)
}

/// CPazaakPlayer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub hand: [Card; 4],
    pub board: [Card; 9],
    pub stand: i32,
    pub sets: i32,
}

impl Default for Player {
    fn default() -> Player {
        Player::new()
    }
}

impl Player {
    /// CPazaakPlayer::CPazaakPlayer.
    pub fn new() -> Player {
        Player { hand: [EMPTY; 4], board: [EMPTY; 9], stand: 0, sets: 0 }
    }

    /// : the board's total (cards up to the first empty slot).
    pub fn total(&mut self) -> i32 {
        let mut sum = 0;
        let mut i = 0;
        while i < 9 && self.board[i].kind != -1 {
            sum += self.board[i].value();
            i += 1;
        }
        sum
    }

    /// : the cards on the board (up to the first empty slot).
    pub fn board_len(&self) -> i32 {
        let mut n = 0;
        while n < 9 && self.board[n].kind != -1 {
            n += 1;
        }
        n as i32
    }

    /// : whether a tiebreaker is on the board (any slot).
    pub fn has_tiebreaker(&self) -> bool {
        self.board.iter().any(|c| c.kind == 0x12)
    }

    /// CPazaakPlayer::ChooseSidedeck: four cards from the ten at random (each pick
    /// replaced by the last one left, that slot emptied).
    pub fn choose_sidedeck(&mut self, ten: &mut [Card; 10], rand: &mut dyn FnMut() -> i32) {
        let mut left = 10;
        for i in 0..4 {
            let r = rand().rem_euclid(left) as usize;
            self.hand[i] = ten[r];
            ten[r] = ten[(left - 1) as usize];
            ten[(left - 1) as usize] = EMPTY;
            left -= 1;
        }
    }

    /// : a card onto the board, in the first empty slot. A flip card takes the value 1
    /// a doubler takes the value of the last card on the board (the zero card, which counts 1, when
    /// the board is empty). The player stands when the board is full or the total is 20.
    pub fn add_to_board(&mut self, kind: i32, flag: i32, mut value: i32) {
        if kind == 0x14 || kind == 0x15 {
            value = 1;
        }
        let mut last = Card { kind: 0, flag: 0, value: 0 };
        let mut i = 0;
        while i < 9 {
            if self.board[i].kind == -1 {
                if kind == 0x13 {
                    value = last.value();
                }
                self.board[i] = Card { kind, flag, value };
                break;
            }
            last = self.board[i];
            i += 1;
        }
        if i < 8 && self.total() != 0x14 {
            return;
        }
        self.stand = 1;
    }

    /// : a flip card played: every card on the board that counts `a` or `b` turns
    /// negative (a plain card's value is set to minus its count; a `+/-` card's or tiebreaker's flag
    /// toggles).
    pub fn flip(&mut self, a: i32, b: i32) {
        let mut i = 0;
        while i < 9 && self.board[i].kind != -1 {
            let v = self.board[i].value();
            if v == a || self.board[i].value() == b {
                let k = self.board[i].kind;
                if !(0xc..=0x11).contains(&k) && k != 0x12 {
                    let v = self.board[i].value();
                    self.board[i].value = -v;
                } else {
                    self.board[i].flag = i32::from(self.board[i].flag == 0);
                }
            }
            i += 1;
        }
    }

    /// : the board's total if the flip in hand slot `i` were played, on a copy.
    pub fn total_with_flip(&self, i: usize) -> i32 {
        let (mut a, mut b) = (0, 0);
        match self.hand[i].kind {
            0x14 => {
                a = 2;
                b = 4;
            }
            0x15 => {
                a = 3;
                b = 6;
            }
            _ => {}
        }
        let mut copy = [EMPTY; 9];
        for (k, slot) in copy.iter_mut().enumerate() {
            let mut c = self.board[k];
            if c.value() == a || c.value() == b {
                let v = c.value();
                c.value = -v;
            }
            *slot = c;
        }
        let mut sum = 0;
        for c in copy.iter_mut() {
            sum += c.value();
        }
        sum
    }

    /// : the board's total plus the last card's value again (a doubler played).
    pub fn total_with_double(&mut self) -> i32 {
        let mut last = Card { kind: 0, flag: 0, value: 0 };
        for k in 0..9 {
            if self.board[k].kind == -1 {
                break;
            }
            last = self.board[k];
        }
        let total = self.total();
        last.value() + total
    }

    /// : the total with the value changer in hand slot `i`, choosing its value and sign
    /// (`out` is set to 1 when the choice is a negative one; the hand card keeps the value and
    /// flag chosen). `mode` 0 looks for the largest total, anything else the smallest.
    pub fn total_with_changer(&mut self, i: usize, out: &mut u32, mode: i32) -> i32 {
        let total = self.total();
        if mode == 0 {
            self.hand[i].value = 2;
            self.hand[i].flag = 0;
            let mut t = self.hand[i].value() + total;
            if t > 0x14 {
                self.hand[i].value = 1;
                t = self.hand[i].value() + total;
                if t > 0x14 {
                    self.hand[i].flag = 1;
                    *out = 1;
                    t = self.hand[i].value() + total;
                    if t > 0x14 {
                        self.hand[i].value = 2;
                        t = self.hand[i].value() + total;
                    }
                }
            }
            t
        } else {
            self.hand[i].value = 2;
            self.hand[i].flag = 1;
            *out = 1;
            self.hand[i].value() + total
        }
    }

    /// : the best hand card to play and the total it gives. `mode` 0: the largest
    /// total not over 20; otherwise the smallest. Returns (the total, the hand slot or -1). The
    /// signs of the `+/-` cards, the tiebreaker and the value changer are left in the hand as the
    /// search sets them (each such card is tried positive, then negative).
    pub fn best_play(&mut self, mode: i32) -> (i32, i32) {
        let current = self.total();
        let mut best_total = if current > 0x14 { -1_000_000 } else { current };
        let mut best = -1i32;
        let mut best_flag = 0u32;
        let mut after_dual = false;
        for c in 0..4 {
            if self.hand[c].kind < 0 {
                continue;
            }
            let mut pass = 2;
            while pass != 0 {
                let mut flag = 0u32;
                let k = self.hand[c].kind;
                let mut t;
                if k == 0x13 {
                    t = self.total_with_double();
                    pass = 1;
                } else if k == 0x14 || k == 0x15 {
                    t = self.total_with_flip(c);
                    pass = 1;
                } else if k == 0x16 {
                    t = self.total_with_changer(c, &mut flag, mode);
                    pass = 1;
                } else {
                    if !(0xc..=0x11).contains(&k) && k != 0x12 {
                        pass = 1;
                    } else {
                        flag = u32::from(pass == 2);
                        self.hand[c].flag = flag as i32;
                    }
                    t = current + self.hand[c].value();
                }
                if t > 0x14 {
                    t = -1_000_000;
                }
                if (mode == 0 && best_total < t) || (mode != 0 && (t < best_total || best_total == -1_000_000) && -1_000_000 < t) || (t == best_total && after_dual) {
                    best_total = t;
                    best = c as i32;
                    best_flag = flag;
                    after_dual = (0xc..=0x11).contains(&self.hand[c].kind);
                }
                pass -= 1;
            }
        }
        if best >= 0 {
            let k = self.hand[best as usize].kind;
            if (0xb < k && k < 0x12) || k == 0x12 || k == 0x16 {
                self.hand[best as usize].flag = best_flag as i32;
            }
        }
        (best_total, best)
    }
}

/// CSWPazaak.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pazaak {
    pub wager: i32,
    pub opponent: u32,
    /// The human player (+8).
    pub a: Player,
    /// The opponent.
    pub b: Player,
    /// The 40-card main deck.
    pub deck: [Card; 40],
    /// The deck's top.
    pub top: i32,
    /// The AI's state.
    pub ai_state: i32,
}

impl Default for Pazaak {
    fn default() -> Pazaak {
        Pazaak::new()
    }
}

impl Pazaak {
    /// CSWPazaak::CSWPazaak. The deck's kinds are left as the allocation held them in
    /// the engine; zero here (a shuffle fills them before any draw: the top starts at -1).
    pub fn new() -> Pazaak {
        Pazaak { wager: 0, opponent: 0x7f00_0000, a: Player::new(), b: Player::new(), deck: [Card::new(0); 40], top: -1, ai_state: 0 }
    }

    /// CSWPazaak::ClearGameBoard: both boards emptied and both stand flags cleared
    /// (the hands and the sets stay).
    pub fn clear_game_board(&mut self) {
        for i in 0..9 {
            self.a.board[i] = EMPTY;
            self.b.board[i] = EMPTY;
        }
        self.a.stand = 0;
        self.b.stand = 0;
    }

    /// : the 40 cards (1 to 10, four times) shuffled with 40 `rand` calls.
    pub fn shuffle(&mut self, rand: &mut dyn FnMut() -> i32) {
        let mut pool = [EMPTY; 40];
        for (i, c) in pool.iter_mut().enumerate() {
            *c = Card::new((i % 10) as i32 + 0x17);
        }
        let mut left = 40;
        for i in 0..40 {
            let r = rand().rem_euclid(left) as usize;
            self.deck[i] = pool[r];
            pool[r] = pool[(left - 1) as usize];
            pool[(left - 1) as usize] = EMPTY;
            left -= 1;
        }
        self.top = 0x27;
    }

    /// : the next card of the deck (a new shuffle first when it is used up).
    pub fn draw(&mut self, rand: &mut dyn FnMut() -> i32) -> Card {
        if self.top < 0 {
            self.shuffle(rand);
        }
        let c = self.deck[self.top as usize];
        self.top -= 1;
        c
    }

    /// : whether the human's hand slot holds a card.
    pub fn hand_filled(&self, slot: usize) -> bool {
        self.a.hand[slot].kind > -1
    }

    /// : the human plays the hand card in `slot` (a flip first flips the board), the
    /// slot emptied. False when the slot is empty.
    pub fn play_hand_card(&mut self, slot: usize) -> bool {
        let c = self.a.hand[slot];
        if c.kind < 0 {
            return false;
        }
        if c.kind == 0x14 {
            self.a.flip(2, 4);
        } else if c.kind == 0x15 {
            self.a.flip(3, 6);
        }
        self.a.add_to_board(c.kind, c.flag, c.value);
        self.a.hand[slot] = EMPTY;
        true
    }

    /// The opponent plays the hand card in `slot` (the AI's two copies of the same steps).
    fn play_ai_card(&mut self, slot: usize) {
        let k = self.b.hand[slot].kind;
        if k == 0x14 {
            self.b.flip(2, 4);
        } else if k == 0x15 {
            self.b.flip(3, 6);
        }
        let c = self.b.hand[slot];
        self.b.add_to_board(c.kind, c.flag, c.value);
        self.b.hand[slot] = EMPTY;
    }

    /// : the set's result once both players stand (a total over 20 makes a player
    /// stand): 0 not over, 1 the human, 2 the opponent, 3 a tie. A player over 20 counts as
    /// -1,000,000; a player who filled all nine slots without busting wins over one who didn't; the
    /// higher total wins; a tie is won by the player with a tiebreaker card.
    pub fn result(&mut self) -> i32 {
        let mut ta = self.a.total();
        let mut tb = self.b.total();
        if ta > 0x14 || tb > 0x14 {
            self.a.stand = 1;
            self.b.stand = 1;
        }
        if self.a.stand == 0 || self.b.stand == 0 {
            return 0;
        }
        if ta > 0x14 {
            ta = -1_000_000;
        }
        if tb > 0x14 {
            tb = -1_000_000;
        }
        let la = self.a.board_len();
        let lb = self.b.board_len();
        if la == 9 && lb != 9 {
            if ta != -1_000_000 {
                return 1;
            }
        } else if la != 9 && lb == 9 && tb != -1_000_000 {
            return 2;
        }
        if tb < ta {
            1
        } else if ta < tb {
            2
        } else {
            match (self.a.has_tiebreaker(), self.b.has_tiebreaker()) {
                (true, false) => 1,
                (false, true) => 2,
                _ => 3,
            }
        }
    }

    /// (this = the game, the AI player B, the opponent A): one step of the AI's turn
    /// `state` its AI state (0 at the start of a turn). Returns the next state, which is also what
    /// the step did: 1 drew a card, 2 played a hand card, 3 stood, 4 ended the turn; 0 once the
    /// turn is over (states 3 and 4).
    pub fn ai_step(&mut self, state: i32, rand: &mut dyn FnMut() -> i32) -> i32 {
        let mut opp = self.a.total();
        if opp > 0x14 {
            opp = -1_000_000;
            self.a.stand = 1;
        }
        match state {
            0 => {
                if self.b.stand == 0 {
                    let c = self.draw(rand);
                    self.b.add_to_board(c.kind, c.flag, c.value);
                    1
                } else {
                    0
                }
            }
            1 => {
                let own = self.b.total();
                let more_sets = self.a.sets + 1 < 3;
                if self.a.stand != 0 && ((opp < own && own < 0x15) || self.b.board_len() > 8) {
                    self.b.stand = 1;
                    return 3;
                }
                let (low, _) = self.b.best_play(1);
                let (high, idx) = self.b.best_play(0);
                if high > 0x11 && opp <= high && (high > 0x13 || (high > 0x12 && low > 0xb) || (high > 0x11 && low > 0xd)) && idx > -1 {
                    self.play_ai_card(idx as usize);
                    return 2;
                }
                if own > 0x14 {
                    if more_sets && opp > 0x11 && high < opp {
                        return 4;
                    }
                    if idx > -1 {
                        self.play_ai_card(idx as usize);
                        return 2;
                    }
                }
                self.ai_decide(opp)
            }
            2 => self.ai_decide(opp),
            3 | 4 => 0,
            _ => 4,
        }
    }

    /// The tail shared by AI states 1 and 2: stand, or end the turn.
    fn ai_decide(&mut self, opp: i32) -> i32 {
        let mut own = self.b.total();
        if own > 0x14 {
            own = -1_000_000;
        }
        if self.a.stand != 0 && own < opp {
            return 4;
        }
        if own > 0x11 {
            self.b.stand = 1;
            return 3;
        }
        let (low, _) = self.b.best_play(1);
        if low < 0x10 {
            return 4;
        }
        self.b.stand = 1;
        3
    }
}

#[cfg(test)]
mod tests;
