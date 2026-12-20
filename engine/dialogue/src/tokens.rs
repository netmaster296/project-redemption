//! The talk table's tokens, as the client's CSWTlkTable (the 100-byte object CClientExoApp makes
//! at and ) keeps and answers them:

use tsl_world::c2da::C2da;

/// "<UNRECOGNIZED TOKEN>": a `<name>` with no value.
pub const UNRECOGNIZED: &[u8] = b"<UNRECOGNIZED TOKEN>";

/// CResGFFFieldIDHash::Initialize: each byte's remainder, the reflected polynomial
/// 0xedb88320 eight times.
pub fn hash_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut v = i as u32;
        for _ in 0..8 {
            v = if v & 1 == 0 { v >> 1 } else { (v >> 1) ^ 0xedb8_8320 };
        }
        *slot = v;
    }
    table
}

/// CResGFFFieldIDHash::Hash: up to `name.len` characters, stopping at a NUL
/// `crc >> 8 ^ table[(c ^ crc) & 0xff]` from 0, no inversion (the character is sign-extended
/// first, which the mask undoes).
pub fn hash(name: &[u8]) -> u32 {
    let table = hash_table();
    let mut crc = 0u32;
    for &c in name.iter().take_while(|&&c| c != 0) {
        crc = (crc >> 8) ^ table[((c as i8 as i32 as u32 ^ crc) & 0xff) as usize];
    }
    crc
}

/// One StringTokens.2da row as OpenFile keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// +0: Hash of the name.
    pub hash: u32,
    /// +4.
    pub name: Vec<u8>,
    /// : GetTokenValue's case.
    pub action: i32,
    pub default: i32,
    pub strrefs: [i32; 4],
}

/// The action codes GetTokenValue switches on (StringTokens.2da's actioncode column).
pub mod action {
    pub const GUI_STRING: i32 = 0;
    pub const GENDER: i32 = 1;
    pub const FULL_NAME: i32 = 2;
    pub const FIRST_NAME: i32 = 3;
    pub const LAST_NAME: i32 = 4;
    pub const RACE: i32 = 5;
    pub const RACE_LOWER: i32 = 6;
    pub const SUBRACE: i32 = 7;
    pub const CLASS: i32 = 8;
    pub const CLASS_LOWER: i32 = 9;
    pub const LEVEL: i32 = 10;
    pub const ALIGNMENT: i32 = 0xb;
    pub const ALIGNMENT_LOWER: i32 = 0xc;
    pub const GOOD_EVIL: i32 = 0xe;
    pub const YEAR: i32 = 0xf;
    pub const HOUR: i32 = 0x10;
    pub const MONTH: i32 = 0x11;
    pub const QUARTER_DAY: i32 = 0x12;
    pub const START_ACTION: i32 = 0x13;
    pub const START_CHECK: i32 = 0x14;
    pub const START_HIGHLIGHT: i32 = 0x15;
    pub const END: i32 = 0x16;
    pub const PLAYER_NAME: i32 = 0x17;
    pub const GLYPH: i32 = 0x18;
    pub const KEY: i32 = 0x19;
    pub const MOUSE: i32 = 0x1a;
    pub const BOUNTY: i32 = 0x1b;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub named: Vec<Token>,
    pub custom: Vec<(u32, Vec<u8>)>,
    pub skip: bool,
    pub gender: u8,
    pub check_bit: bool,
}

impl Tokens {
    /// OpenFile's table from StringTokens.2da's rows (`load`), or from rows given as (name,
    /// [action, default, strref1..4]).
    pub fn from_rows(rows: impl IntoIterator<Item = (Vec<u8>, [i32; 6])>) -> Tokens {
        let mut named: Vec<Token> = Vec::new();
        for (name, v) in rows {
            named.push(Token { hash: hash(&name), name, action: v[0], default: v[1], strrefs: [v[2], v[3], v[4], v[5]] });
            let mut k = named.len() - 1;
            while k != 0 && named[k].hash < named[k - 1].hash {
                named.swap(k, k - 1);
                k -= 1;
            }
        }
        Tokens { named, ..Tokens::default() }
    }

    /// OpenFile's reads of StringTokens.2da: column 0 the name, 1 the action code, 2 the default,
    /// 3 to 6 the strrefs, by index; an INT cell that isn't a number keeps the value read before.
    pub fn load(table: &C2da) -> Tokens {
        let mut last = 0i32;
        let mut rows = Vec::new();
        for row in 0..table.rows() {
            let name = table.cell_text(row, 0).unwrap_or_default().to_vec();
            let mut v = [0i32; 6];
            for (k, slot) in v.iter_mut().enumerate() {
                if let (Some(n), _) = table.int_entry_at(row, k as i32 + 1) {
                    last = n;
                }
                *slot = last;
            }
            rows.push((name, v));
        }
        Tokens::from_rows(rows)
    }

    /// ParseStr's search for `<name>`: the hashes' binary search; the entry it lands
    /// on with an equal hash answers when its name has the length and the bytes, else nothing.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let h = hash(name);
        let (mut low, mut high) = (0usize, self.named.len());
        while low < high {
            let mid = (low + high) >> 1;
            let at = self.named[mid].hash;
            if at <= h {
                if h <= at {
                    let n = &self.named[mid].name;
                    return (n.len() == name.len() && n[..] == name[..]).then_some(mid);
                }
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        None
    }

    /// CTlkTable::SetCustomToken: a number below 0 (signed) does nothing; one held
    /// gets the text; another is inserted where the search ended.
    pub fn set_custom(&mut self, number: i32, text: &[u8]) {
        if number < 0 {
            return;
        }
        let n = number as u32;
        let (mut low, mut high) = (0usize, self.custom.len());
        while low < high {
            let mid = (low + high) >> 1;
            let at = self.custom[mid].0;
            if at <= n {
                if n <= at {
                    self.custom[mid].1 = text.to_vec();
                    return;
                }
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        self.custom.insert(low, (n, text.to_vec()));
    }

    /// ParseStr's search for `<CUSTOMn>`.
    pub fn custom(&self, number: u32) -> Option<&[u8]> {
        let (mut low, mut high) = (0usize, self.custom.len());
        while low < high {
            let mid = (low + high) >> 1;
            let at = self.custom[mid].0;
            if at <= number {
                if number <= at {
                    return Some(&self.custom[mid].1);
                }
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        None
    }

    /// CTlkTable::ClearCustomTokens.
    pub fn clear_custom(&mut self) {
        self.custom.clear();
    }

    /// SetCustomToken's script routine: only a number above 9 (signed).
    pub fn script_set_custom(&mut self, number: i32, text: &[u8]) -> bool {
        if number > 9 {
            self.set_custom(number, text);
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    None,
    NoObject,
    NotCreature,
    NoStats,
    Creature(Facts),
}

/// What the cases read of the token object's creature (its client stats, CSWCCreatureStats).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The race's ConverName and ConverNameLower strrefs (CSWRace +4, +8) and Name (+0).
    pub race_conver: i32,
    pub race_conver_lower: i32,
    pub race_name: i32,
    /// The stats' subrace.
    pub subrace: Vec<u8>,
    /// Class slot 0: the class's Name and Lower strrefs (CSWClass +0, +4; None for no class:
    /// GetClass(0) gives 0xff) and its level.
    pub class: Option<(i32, i32)>,
    pub level: u8,
    /// a short.
    pub good_evil: i16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calendar {
    pub year: u32,
    pub month: u32,
    pub hour: u32,
    pub dawn: u8,
    pub dusk: u8,
}

/// What GetTokenValue reads beyond the table.
pub trait TokenWorld {
    /// The token object.
    fn subject(&mut self) -> Subject;
    /// CTlkTable::GetSimpleString: the talk table's text for a strref (empty for one
    /// it doesn't hold).
    fn simple_string(&mut self, strref: u32) -> Vec<u8>;
    /// The party table's (the player's name: CreateParty sets it from the player's first
    /// and last names when empty; a save's PT_PCNAME).
    fn pc_name(&mut self) -> Vec<u8>;
    /// The client module's calendar.
    fn calendar(&mut self) -> Calendar;
    fn bounty(&mut self) -> i32;
    /// CClientOptions : the mouse buttons swapped.
    fn mouse_swapped(&mut self) -> bool;
    /// The key action `event`'s display text for case 0x19 (CExoInput::GetEvent and
    /// CClientExoApp::GetDisplayCharacterForKey, the client's key map); None when not known.
    fn key_text(&mut self, event: i32, which: i32) -> Option<Vec<u8>>;
}

/// : the name up to its first space (all of it without one).
fn first_name(name: &[u8]) -> Vec<u8> {
    match name.iter().position(|&b| b == b' ') {
        Some(at) => name[..at].to_vec(),
        None => name.to_vec(),
    }
}

/// : the name after its first space; the whole name when that is empty (no space
/// or a space at the end).
fn last_name(name: &[u8]) -> Vec<u8> {
    let rest = match name.iter().position(|&b| b == b' ') {
        Some(at) => &name[at + 1..],
        None => name,
    };
    if rest.is_empty() { name.to_vec() } else { rest.to_vec() }
}

/// GetGUIString: the text for a strref (GetSimpleString, cached), then
/// ParseStr on it, which clears the skip flag first.
pub fn gui_string(tokens: &mut Tokens, world: &mut dyn TokenWorld, strref: i32) -> Vec<u8> {
    let text = world.simple_string(strref as u32);
    parse_str(&text, tokens, world).unwrap_or(text)
}

/// CSWTlkTable::GetTokenValue (0x7fefb0) for the named token at `index`: `value` holds what
/// ParseStr gave it ("<UNRECOGNIZED TOKEN>") and keeps it for an action code no case takes
/// (13, Lawful/Chaotic, and any above 27). Leading and trailing spaces are trimmed at the end.
pub fn token_value(tokens: &mut Tokens, index: usize, world: &mut dyn TokenWorld, value: &mut Vec<u8>) {
    let Some(t) = tokens.named.get(index).cloned() else { return };
    use action::*;
    match t.action {
        GUI_STRING => *value = gui_string(tokens, world, t.strrefs[0]),
        // The gender byte indexes the strrefs ( + gender * 4: 4 is the default's; the
        // setters keep it at 0 or 1).
        GENDER => {
            let strref = t.strrefs.get(tokens.gender as usize).copied().unwrap_or(t.default);
            *value = gui_string(tokens, world, strref);
        }
        FULL_NAME..=CLASS_LOWER | LEVEL | ALIGNMENT | ALIGNMENT_LOWER | GOOD_EVIL | PLAYER_NAME => {
            match world.subject() {
                Subject::None | Subject::NotCreature => *value = gui_string(tokens, world, t.default),
                Subject::NoObject => *value = b"NO OBJECT".to_vec(),
                Subject::NoStats => *value = b"NO STATS".to_vec(),
                Subject::Creature(f) => {
                    let gender = tokens.gender;
                    *value = match t.action {
                        FULL_NAME | PLAYER_NAME => world.pc_name(),
                        FIRST_NAME => first_name(&world.pc_name()),
                        LAST_NAME => last_name(&world.pc_name()),
                        RACE => world.simple_string(f.race_conver as u32),
                        RACE_LOWER => world.simple_string(f.race_conver_lower as u32),
                        // CSWCCreatureStats::GetRaceString: the subrace, or the race's
                        // name when it is empty.
                        SUBRACE => {
                            if f.subrace.is_empty() {
                                world.simple_string(f.race_name as u32)
                            } else {
                                f.subrace.clone()
                            }
                        }
                        CLASS => f.class.map_or_else(Vec::new, |(name, _)| world.simple_string(name as u32)),
                        CLASS_LOWER => f.class.map_or_else(Vec::new, |(_, lower)| world.simple_string(lower as u32)),
                        LEVEL => f.level.to_string().into_bytes(),
                        ALIGNMENT | ALIGNMENT_LOWER => world.simple_string(0),
                        // The good-evil value: below 41 the third strref, above 59 the first,
                        // else the second.
                        _ => {
                            let k = if f.good_evil < 0x29 {
                                2
                            } else if f.good_evil > 0x3b {
                                0
                            } else {
                                1
                            };
                            gui_string(tokens, world, t.strrefs[k])
                        }
                    };
                    // The gender byte is put back, 0 above 1.
                    tokens.gender = if gender > 1 { 0 } else { gender };
                }
            }
        }
        // CExoString(int) formats "%i": the year and the month are signed.
        YEAR => *value = (world.calendar().year as i32).to_string().into_bytes(),
        HOUR => *value = ((world.calendar().hour.wrapping_add(0xb)) % 0xc + 1).to_string().into_bytes(),
        MONTH => *value = (world.calendar().month as i32).to_string().into_bytes(),
        QUARTER_DAY => {
            let c = world.calendar();
            let k = if c.hour < c.dawn as u32 || (c.dusk as u32) < c.hour {
                0
            } else {
                ((c.hour.wrapping_sub(c.dawn as u32).wrapping_mul(3)) / ((c.dusk as u32).wrapping_sub(c.dawn as u32).wrapping_add(1))) as u8 as usize + 1
            };
            *value = gui_string(tokens, world, t.strrefs.get(k).copied().unwrap_or(t.default));
        }
        START_ACTION | START_CHECK => {
            tokens.skip = tokens.check_bit;
            value.clear();
        }
        START_HIGHLIGHT => value.clear(),
        END => {
            value.clear();
            tokens.skip = false;
        }
        GLYPH => *value = if t.default as u8 == 0 { Vec::new() } else { vec![t.default as u8] },
        KEY => {
            *value = world.simple_string(0);
            if let Some(text) = world.key_text(t.default, t.strrefs[0]) {
                *value = text;
            }
        }
        MOUSE => {
            let k = t.default;
            let strref = match (world.mouse_swapped(), k) {
                (false, 0) | (true, 1) => 0xbe56,
                (false, 1) | (true, 0) => 0xbe55,
                (false, 2) | (true, 3) => 0xbe58,
                (false, 3) | (true, 2) => 0xbe57,
                _ => 0,
            };
            *value = world.simple_string(strref);
        }
        // Format("%d", GetGlobalNumber("300NAR_Bounty") as a char * 500).
        BOUNTY => *value = ((world.bounty() as i8 as i32) * 500).to_string().into_bytes(),
        _ => {}
    }
    let start = value.iter().position(|&b| b != b' ').unwrap_or(value.len());
    let end = value.iter().rposition(|&b| b != b' ').map_or(start, |e| e + 1);
    *value = value[start..end.max(start)].to_vec();
}

/// What ParseStr asks of its table as it goes.
pub trait Parse {
    /// : plain text is dropped while it is set.
    fn skipping(&self) -> bool;
    /// ParseStr's first step: = 0.
    fn clear_skip(&mut self);
    /// `<name>` (not a custom token): the value GetTokenValue leaves, None when the table has no
    /// such name (the value stays "<UNRECOGNIZED TOKEN>").
    fn named(&mut self, name: &[u8]) -> Option<Vec<u8>>;
    /// `<CUSTOMn>`: custom token n's text, None when it isn't set.
    fn custom(&mut self, number: u32) -> Option<Vec<u8>>;
}

/// CTlkTable::ParseStr: `<<` and `{{` stand for `<` and `{`, a `{comment}` is
/// dropped, a `<name>` is replaced by its value (`<CUSTOMn>`, seven characters or more with
/// digits after "CUSTOM", by custom token n; any other name by GetTokenValue; either
/// "<UNRECOGNIZED TOKEN>" when there is none). The skip flag is cleared first; while it is set
/// plain text is dropped but the tokens' values still go in. None: the text held none of these
/// and is left as it was. The game's loop runs past the NUL of an unterminated `<` or `{`
/// (reading whatever follows the buffer); this stops there. (The DBCS lead-byte skip
/// sits behind, never taken.)
pub fn parse_with(s: &[u8], p: &mut dyn Parse) -> Option<Vec<u8>> {
    p.clear_skip();
    let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let s = &s[..end];
    let at = |k: usize| s.get(k).copied().unwrap_or(0);
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    loop {
        match at(i) {
            0 => {
                if start == 0 {
                    return None;
                }
                if start < i && !p.skipping() {
                    out.extend_from_slice(&s[start..i]);
                }
                return Some(out);
            }
            b'<' if at(i + 1) == b'<' => {
                i += 1;
                if !p.skipping() {
                    out.extend_from_slice(&s[start..i]);
                }
                start = i + 1;
            }
            b'<' => {
                if !p.skipping() {
                    out.extend_from_slice(&s[start..i]);
                }
                let mut value = UNRECOGNIZED.to_vec();
                let name_at = i + 1;
                loop {
                    i += 1;
                    if at(i) == 0 || at(i) == b'>' {
                        break;
                    }
                }
                if at(i) == b'>' && name_at < i {
                    let name = &s[name_at..i];
                    if name.len() < 7 || &name[..6] != b"CUSTOM" {
                        if let Some(v) = p.named(name) {
                            value = v;
                        }
                    } else {
                        // The digits from the last back to the seventh character.
                        let mut n = 0u32;
                        let mut scale = 1u32;
                        for &d in name[6..].iter().rev() {
                            if !d.is_ascii_digit() {
                                n = u32::MAX;
                                break;
                            }
                            n = ((d - b'0') as u32).wrapping_mul(scale).wrapping_add(n);
                            scale = scale.wrapping_mul(10);
                        }
                        if n != u32::MAX
                            && let Some(v) = p.custom(n)
                        {
                            value = v;
                        }
                    }
                }
                start = i + 1;
                out.extend_from_slice(&value);
                if at(i) == 0 {
                    return Some(out);
                }
            }
            b'{' if at(i + 1) == b'{' => {
                i += 1;
                if !p.skipping() {
                    out.extend_from_slice(&s[start..i]);
                }
                start = i + 1;
            }
            b'{' => {
                if !p.skipping() {
                    out.extend_from_slice(&s[start..i]);
                }
                loop {
                    let before = i;
                    i = before + 1;
                    if at(i) == 0 || at(i) == b'}' {
                        start = before + 2;
                        break;
                    }
                }
                if at(i) == 0 {
                    return Some(out);
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// ParseStr's table: the client's CSWTlkTable over a world.
struct Over<'a> {
    tokens: &'a mut Tokens,
    world: &'a mut dyn TokenWorld,
}

impl Parse for Over<'_> {
    fn skipping(&self) -> bool {
        self.tokens.skip
    }
    fn clear_skip(&mut self) {
        self.tokens.skip = false;
    }
    fn named(&mut self, name: &[u8]) -> Option<Vec<u8>> {
        let k = self.tokens.find(name)?;
        let mut value = UNRECOGNIZED.to_vec();
        token_value(self.tokens, k, self.world, &mut value);
        Some(value)
    }
    fn custom(&mut self, number: u32) -> Option<Vec<u8>> {
        self.tokens.custom(number).map(<[u8]>::to_vec)
    }
}

/// ParseStr over the table's tokens and a world (`parse_with`).
pub fn parse_str(s: &[u8], tokens: &mut Tokens, world: &mut dyn TokenWorld) -> Option<Vec<u8>> {
    parse_with(s, &mut Over { tokens, world })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world whose every answer the test sets.
    struct World {
        subject: Subject,
        strings: Vec<(u32, &'static str)>,
        pc_name: &'static str,
        calendar: Calendar,
        bounty: i32,
        swapped: bool,
    }

    impl Default for World {
        fn default() -> World {
            World { subject: Subject::Creature(Facts::default()), strings: Vec::new(), pc_name: "Meetra Surik", calendar: Calendar::default(), bounty: 0, swapped: false }
        }
    }

    impl TokenWorld for World {
        fn subject(&mut self) -> Subject {
            self.subject.clone()
        }
        fn simple_string(&mut self, strref: u32) -> Vec<u8> {
            self.strings.iter().find(|s| s.0 == strref).map(|s| s.1.as_bytes().to_vec()).unwrap_or_default()
        }
        fn pc_name(&mut self) -> Vec<u8> {
            self.pc_name.as_bytes().to_vec()
        }
        fn calendar(&mut self) -> Calendar {
            self.calendar
        }
        fn bounty(&mut self) -> i32 {
            self.bounty
        }
        fn mouse_swapped(&mut self) -> bool {
            self.swapped
        }
        fn key_text(&mut self, _: i32, _: i32) -> Option<Vec<u8>> {
            None
        }
    }

    fn row(name: &str, v: [i32; 6]) -> (Vec<u8>, [i32; 6]) {
        (name.as_bytes().to_vec(), v)
    }

    /// Rows of StringTokens.2da as the install has them (token, actioncode, default, strref1-4).
    fn table() -> Tokens {
        Tokens::from_rows([
            row("Alignment", [11, -1, -1, -1, -1, -1]),
            row("Boy/Girl", [1, -1, 32081, 32083, -1, -1]),
            row("boy/girl", [1, -1, 32082, 32084, -1, -1]),
            row("Class", [8, -1, -1, -1, -1, -1]),
            row("class", [9, -1, -1, -1, -1, -1]),
            row("Day/Night", [18, -1, -1, -1, -1, -1]),
            row("Deity", [0, -1, -1, -1, -1, -1]),
            row("FirstName", [3, -1, -1, -1, -1, -1]),
            row("FullName", [2, -1, -1, -1, -1, -1]),
            row("GameMonth", [17, -1, -1, -1, -1, -1]),
            row("GameTime", [16, -1, -1, -1, -1, -1]),
            row("GameYear", [15, -1, -1, -1, -1, -1]),
            row("Good/Evil", [14, -1, -1, -1, -1, -1]),
            row("LastName", [4, -1, -1, -1, -1, -1]),
            row("Lawful/Chaotic", [13, -1, -1, -1, -1, -1]),
            row("Level", [10, -1, -1, -1, -1, -1]),
            row("PlayerName", [23, -1, -1, -1, -1, -1]),
            row("Race", [5, -1, -1, -1, -1, -1]),
            row("race", [6, -1, -1, -1, -1, -1]),
            row("Sir/Madam", [1, -1, 32105, 32107, -1, -1]),
            row("StartAction", [19, -1, -1, -1, -1, -1]),
            row("StartCheck", [20, -1, -1, -1, -1, -1]),
            row("StartHighlight", [21, -1, -1, -1, -1, -1]),
            row("/Start", [22, -1, -1, -1, -1, -1]),
            row("Subrace", [7, -1, -1, -1, -1, -1]),
            row("abutton", [24, 16, -1, -1, -1, -1]),
            row("L_CAPMouseButton", [26, 1, -1, -1, -1, -1]),
            row("BountyValue", [27, -1, -1, -1, -1, -1]),
        ])
    }

    fn parse(text: &str, tokens: &mut Tokens, world: &mut World) -> String {
        String::from_utf8(parse_str(text.as_bytes(), tokens, world).unwrap_or_else(|| text.as_bytes().to_vec())).unwrap()
    }

    /// CResGFFFieldIDHash: Initialize's table is the reflected CRC-32 one; Hash starts at 0 and
    /// doesn't invert (so it isn't the zlib CRC of the text).
    #[test]
    fn the_hash_is_the_field_id_crc() {
        let t = hash_table();
        assert_eq!((t[0], t[1], t[0x80], t[0xff]), (0, 0x7707_3096, 0xedb8_8320, 0x2d02_ef8d));
        assert_eq!(hash(b""), 0);
        assert_eq!(hash(b"a"), t[0x61]);
        assert_eq!(hash(b"ab"), (t[0x61] >> 8) ^ t[((0x62 ^ t[0x61]) & 0xff) as usize]);
        // A NUL ends the name; a high byte hashes by its low eight bits.
        assert_eq!(hash(b"ab\0cd"), hash(b"ab"));
        assert_eq!(hash(&[0xe9]), t[0xe9]);
    }

    /// OpenFile sorts the rows by hash, stably; ParseStr's search is by hash, then the name's
    /// length and bytes (case matters).
    #[test]
    fn the_named_tokens_are_found_by_hash_then_name() {
        let t = table();
        assert!(t.named.windows(2).all(|w| w[0].hash <= w[1].hash));
        for (i, e) in t.named.iter().enumerate() {
            assert_eq!(t.find(&e.name), Some(i), "{}", String::from_utf8_lossy(&e.name));
        }
        assert_eq!(t.find(b"fullname"), None);
        assert_eq!(t.find(b"FullNam"), None);
        assert_eq!(t.find(b"Nope"), None);
        // An equal hash whose name differs ends the search unrecognized.
        let mut c = Tokens::from_rows([row("A", [2, -1, -1, -1, -1, -1])]);
        c.named[0].name = b"B".to_vec();
        assert_eq!(c.find(b"A"), None);
        // Equal hashes keep their rows' order (the insertion sort moves only past greater ones).
        let d = Tokens::from_rows([row("x", [1, 0, 0, 0, 0, 0]), row("x", [2, 0, 0, 0, 0, 0])]);
        assert_eq!(d.named.iter().map(|e| e.action).collect::<Vec<_>>(), [1, 2]);
    }

    /// CTlkTable::SetCustomToken keeps the numbers in order, replaces a number it holds and
    /// refuses a negative one; the script routine only sets numbers above 9.
    #[test]
    fn custom_tokens_are_kept_in_order() {
        let mut t = Tokens::default();
        t.set_custom(30, b"thirty");
        t.set_custom(12, b"twelve");
        t.set_custom(20, b"twenty");
        t.set_custom(12, b"twelve again");
        t.set_custom(-1, b"no");
        assert_eq!(t.custom.iter().map(|c| c.0).collect::<Vec<_>>(), [12, 20, 30]);
        assert_eq!(t.custom(12), Some(&b"twelve again"[..]));
        assert_eq!(t.custom(13), None);
        assert!(!t.script_set_custom(9, b"nine"));
        assert!(t.script_set_custom(10, b"ten"));
        assert_eq!(t.custom(9), None);
        assert_eq!(t.custom(10), Some(&b"ten"[..]));
        t.clear_custom();
        assert!(t.custom.is_empty());
    }

    /// GetTokenValue's cases over a creature: the party table's name and its two halves, the
    /// gender words by the gender byte, the race and class names, the level, the good-evil band.
    #[test]
    fn token_values_from_the_player() {
        let mut t = table();
        let facts = Facts { race_conver: 100, race_conver_lower: 101, race_name: 102, subrace: Vec::new(), class: Some((200, 201)), level: 7, good_evil: 30 };
        let mut w = World {
            subject: Subject::Creature(facts),
            strings: vec![(32081, "boy"), (32083, "girl"), (32105, "Sir"), (32107, "Madam"), (100, "Human"), (101, "human"), (102, "Humans"), (200, "Soldier"), (201, "soldier"), (0, "Bad Strref")],
            ..World::default()
        };
        assert_eq!(parse("<FullName>, <FirstName> <LastName>.", &mut t, &mut w), "Meetra Surik, Meetra Surik.");
        assert_eq!(parse("<PlayerName>", &mut t, &mut w), "Meetra Surik");
        t.gender = 1;
        assert_eq!(parse("Yes, <Sir/Madam>; a <Boy/Girl>.", &mut t, &mut w), "Yes, Madam; a girl.");
        t.gender = 0;
        assert_eq!(parse("<Sir/Madam>", &mut t, &mut w), "Sir");
        assert_eq!(parse("<Race> <race> <Subrace> <Class> <class> <Level>", &mut t, &mut w), "Human human Humans Soldier soldier 7");
        // always gives strref 0.
        assert_eq!(parse("<Alignment>", &mut t, &mut w), "Bad Strref");
        // Lawful/Chaotic has no case: the value stays unrecognized.
        assert_eq!(parse("<Lawful/Chaotic>", &mut t, &mut w), "<UNRECOGNIZED TOKEN>");
        // A name without a space: the last name is the whole name; FirstName too.
        w.pc_name = "Exile";
        assert_eq!(parse("<FirstName>|<LastName>", &mut t, &mut w), "Exile|Exile");
        w.pc_name = "Meetra ";
        assert_eq!(parse("[<LastName>]", &mut t, &mut w), "[Meetra]");
        // No object: the default strref's text (-1: nothing); a bad one, a creature without stats.
        w.subject = Subject::None;
        assert_eq!(parse("[<FullName>]", &mut t, &mut w), "[]");
        w.subject = Subject::NoObject;
        assert_eq!(parse("<FullName>", &mut t, &mut w), "NO OBJECT");
        w.subject = Subject::NoStats;
        assert_eq!(parse("<FirstName>", &mut t, &mut w), "NO STATS");
        // The gender words don't need the object.
        assert_eq!(parse("<Sir/Madam>", &mut t, &mut w), "Sir");
    }

    #[test]
    fn the_good_evil_bands_and_the_calendar() {
        let mut t = Tokens::from_rows([row("Good/Evil", [14, -1, 1, 2, 3, -1]), row("GameTime", [16, -1, -1, -1, -1, -1]), row("GameYear", [15, -1, -1, -1, -1, -1]), row("GameMonth", [17, -1, -1, -1, -1, -1]), row("QuarterDay", [18, 9, 10, 11, 12, 13]), row("abutton", [24, 16, -1, -1, -1, -1]), row("L_CAPMouseButton", [26, 1, -1, -1, -1, -1]), row("BountyValue", [27, -1, -1, -1, -1, -1])]);
        let mut w = World { strings: vec![(1, "good"), (2, "neutral"), (3, "evil"), (10, "night"), (11, "morning"), (12, "afternoon"), (13, "evening"), (0xbe55, "left"), (0xbe56, "right")], ..World::default() };
        for (value, band) in [(0, "evil"), (40, "evil"), (41, "neutral"), (59, "neutral"), (60, "good"), (100, "good")] {
            w.subject = Subject::Creature(Facts { good_evil: value, ..Facts::default() });
            assert_eq!(parse("<Good/Evil>", &mut t, &mut w), band, "{value}");
        }
        // The hour in twelve: (hour + 11) % 12 + 1.
        for (hour, shown) in [(0, "12"), (1, "1"), (12, "12"), (13, "1"), (23, "11")] {
            w.calendar = Calendar { hour, year: 3951, month: 4, dawn: 6, dusk: 18 };
            assert_eq!(parse("<GameTime>", &mut t, &mut w), shown, "{hour}");
        }
        assert_eq!(parse("<GameYear>/<GameMonth>", &mut t, &mut w), "3951/4");
        // The quarter of the day between dawn and dusk; outside it the first strref.
        // ((hour - dawn) * 3) / (dusk - dawn + 1) + 1: with dawn 6 and dusk 18, 6-10, 11-14 and 15-18.
        for (hour, quarter) in [(5, "night"), (6, "morning"), (10, "morning"), (11, "afternoon"), (14, "afternoon"), (15, "evening"), (18, "evening"), (19, "night")] {
            w.calendar = Calendar { hour, dawn: 6, dusk: 18, ..Calendar::default() };
            assert_eq!(parse("<QuarterDay>", &mut t, &mut w), quarter, "{hour}");
        }
        // A glyph is its default as a character; the mouse buttons follow the options' swap.
        assert_eq!(parse_str(b"<abutton>", &mut t, &mut w), Some(vec![16]));
        assert_eq!(parse("<L_CAPMouseButton>", &mut t, &mut w), "left");
        w.swapped = true;
        assert_eq!(parse("<L_CAPMouseButton>", &mut t, &mut w), "right");
        // The bounty: the global (its low byte) times 500.
        w.bounty = 3;
        assert_eq!(parse("<BountyValue> credits", &mut t, &mut w), "1500 credits");
        w.bounty = 0x101;
        assert_eq!(parse("<BountyValue>", &mut t, &mut w), "500");
    }

    /// 0x7fefb0: the year and the month go through CExoString(int): signed; the glyph is
    /// Format("%c", default), which a NUL character leaves empty.
    #[test]
    fn the_calendar_numbers_are_signed_and_a_nul_glyph_is_nothing() {
        let mut t = Tokens::from_rows([row("GameYear", [15, -1, -1, -1, -1, -1]), row("GameMonth", [17, -1, -1, -1, -1, -1]), row("g", [24, 0, -1, -1, -1, -1]), row("h", [24, 0x100, -1, -1, -1, -1])]);
        let mut w = World { calendar: Calendar { year: 0x8000_0000, month: 0xffff_ffff, ..Calendar::default() }, ..World::default() };
        assert_eq!(parse("<GameYear>/<GameMonth>", &mut t, &mut w), "-2147483648/-1");
        assert_eq!(parse_str(b"[<g>]", &mut t, &mut w), Some(b"[]".to_vec()));
        assert_eq!(parse_str(b"[<h>]", &mut t, &mut w), Some(b"[]".to_vec()));
    }

    /// The skip flag: StartCheck and StartAction set it to the check bit, /Start clears it, and
    /// while it is set the plain text goes but the tokens' values stay. A GUI-string token clears
    /// it (its nested ParseStr starts by clearing it).
    #[test]
    fn the_check_text_is_dropped_while_the_bit_is_set() {
        let mut t = table();
        let mut w = World { strings: vec![(32105, "Sir")], ..World::default() };
        let line = "<StartCheck>[Persuade]</Start> Listen to me.";
        assert_eq!(parse(line, &mut t, &mut w), "[Persuade] Listen to me.");
        t.check_bit = true;
        assert_eq!(parse(line, &mut t, &mut w), " Listen to me.");
        assert_eq!(parse("<StartAction>[Lie]<FullName></Start>", &mut t, &mut w), "Meetra Surik");
        // The gender word's GetGUIString parse clears the flag: the text after it is kept.
        assert_eq!(parse("<StartCheck>a<Sir/Madam>b</Start>c", &mut t, &mut w), "Sirbc");
        // A flag left set at the end drops the tail; the next parse starts clear.
        assert_eq!(parse("x<StartCheck>tail", &mut t, &mut w), "x");
        assert!(t.skip);
        assert_eq!(parse("{c}plain", &mut t, &mut w), "plain");
    }

    /// ParseStr's escapes, comments and custom tokens over the table.
    #[test]
    fn parse_str_over_the_table() {
        let mut t = table();
        t.set_custom(12, b"twelve");
        let mut w = World::default();
        assert_eq!(parse_str(b"plain text", &mut t, &mut w), None);
        assert_eq!(parse("{Gameplay Programmer: the Sith line up.}", &mut t, &mut w), "");
        assert_eq!(parse("a {{brace} and a <<bracket>", &mut t, &mut w), "a {brace} and a <bracket>");
        assert_eq!(parse("[<CUSTOM12>] [<CUSTOM13>] [<CUSTOM1x>] [<CUSTOM>]", &mut t, &mut w), "[twelve] [<UNRECOGNIZED TOKEN>] [<UNRECOGNIZED TOKEN>] [<UNRECOGNIZED TOKEN>]");
        assert_eq!(parse("x<>y <Nope>", &mut t, &mut w), "x<UNRECOGNIZED TOKEN>y <UNRECOGNIZED TOKEN>");
        assert_eq!(parse("cut <FullName", &mut t, &mut w), "cut <UNRECOGNIZED TOKEN>");
        assert_eq!(parse("cut {here", &mut t, &mut w), "cut ");
    }
}
