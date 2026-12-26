//! CSWPazaak::LoadInitialSideDeck: the opponent's ten side deck cards from
//! pazaakdecks.2da, and the card labels CSWGuiPazaakCard's loader shows.

use crate::{Card, EMPTY};

/// One 2da cell ("+3", "-2", "*4", "$$", "F1", "F2", "TT", "VV") as a card.
/// Empty cells, "****" 2DA placeholders, and unrecognized/out-of-range cells return `EMPTY`.
pub fn card_of_cell(cell: &str) -> Card {
    let cell = cell.trim();
    if cell.is_empty() || cell == "****" {
        return EMPTY;
    }
    let b = cell.as_bytes();
    let c0 = b[0];
    let c1 = b.get(1).copied().unwrap_or(0);
    let kind = match c0 {
        b'+' if (b'1'..=b'6').contains(&c1) => i32::from(c1 - b'1'),
        b'-' if (b'1'..=b'6').contains(&c1) => i32::from(c1 - b'1') + 6,
        b'*' if (b'1'..=b'6').contains(&c1) => i32::from(c1 - b'1') + 0xc,
        b'$' => 0x13,
        b'F' | b'f' => if c1 == b'1' { 0x14 } else { 0x15 },
        b'T' | b't' => 0x12,
        b'V' | b'v' => 0x16,
        _ => return EMPTY,
    };
    Card::new(kind)
}

/// LoadInitialSideDeck over a table of `rows` rows whose cells `card0` to `card9` `cell(row, i)`
/// returns. A negative `deck` picks a row with `rand.rem_euclid(rows)` (the one `rand` call).
pub fn load_initial_side_deck(deck: i32, rows: i32, cell: &dyn Fn(i32, usize) -> String, rand: &mut dyn FnMut() -> i32) -> [Card; 10] {
    let mut row = deck;
    if row < 0 {
        row = if rows > 0 { rand().rem_euclid(rows) } else { 0 };
    }
    let mut out = [EMPTY; 10];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = card_of_cell(&cell(row, i));
    }
    out
}

/// The text a card shows for a card of this kind with this flag and value, in the
/// `display value` mode (`param_4` 0 shows the type's name, a value shows the number). Cp1252
/// bytes: 0xb1 is the plus-minus sign.
pub fn label(kind: i32, flag: i32, value: i32) -> Vec<u8> {
    const NAMES: [&str; 33] = [
        "+1", "+2", "+3", "+4", "+5", "+6", "-1", "-2", "-3", "-4", "-5", "-6", "\u{b1}1", "\u{b1}2", "\u{b1}3", "\u{b1}4", "\u{b1}5", "\u{b1}6", "\u{b1}1T", "D", "2|4", "3|6",
        "\u{b1}1|2", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
    ];
    let latin1 = |s: &str| s.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>();
    if !(0..=0x20).contains(&kind) {
        return Vec::new();
    }
    if (0x12..=0x16).contains(&kind) {
        let mut c = Card { kind, flag, value };
        return match kind {
            0x12 => latin1(if flag == 0 { "+1T" } else { "-1T" }),
            0x13 => {
                if c.value() == 0 {
                    latin1("D")
                } else {
                    latin1(&c.value().to_string())
                }
            }
            0x14 => latin1(if value == 0 { "2&4" } else { "0" }),
            0x15 => latin1(if value == 0 { "3&6" } else { "0" }),
            0x16 => {
                if value == 0 && flag == 0 {
                    latin1(NAMES[0x16])
                } else {
                    latin1(&c.value().to_string())
                }
            }
            _ => latin1(&c.value().to_string()),
        };
    }
    if value != 0 {
        return latin1(&value.to_string());
    }
    if (0xc..=0x11).contains(&kind) {
        let n = (kind - 0xc + 1) as usize;
        return latin1(&format!("{}{}", if flag == 0 { '+' } else { '-' }, n));
    }
    latin1(NAMES[kind as usize])
}

/// The frame a card kind is drawn on.
pub fn frame(kind: i32, flag: i32) -> &'static str {
    match kind {
        0..=5 => "PCARDS_POS_P",
        6..=11 => "PCARDS_NEG_P",
        0xc..=0x11 => {
            if flag == 0 {
                "PCARDS_DBLPOS_P"
            } else {
                "PCARDS_DBLNEG_P"
            }
        }
        0x12..=0x16 => "PCARDS_GOLD_P",
        0x17..=0x20 => "PCARDS_GENERIC_P",
        -1 => "",
        _ => "PCARDS_BACK_P",
    }
}
