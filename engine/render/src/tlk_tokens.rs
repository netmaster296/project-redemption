//! CSWTlkTable::GetTokenValue and CSWTlkTable::GetObjectGender
//! : the value of a `<token>` in a talk table string, whole ( "The talk
//! table's tokens", section 5).
//!
//! The finished value has the spaces trimmed from both ends, one at a time (Right(len - 1)
//! Left(len - 1)).

/// The string the out argument holds when a token has no case.
pub const UNRECOGNIZED: &[u8] = b"<UNRECOGNIZED TOKEN>";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub action: i32,
    pub strref: [i32; 4],
    pub default: i32,
}

/// The table's fields the cases touch: the gender byte, the skip flag and
/// the flag word whose bit 0 the codes 19 and 20 copy into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableState {
    pub gender: u8,
    pub skip: u32,
    pub flags: u32,
}

/// What the table's object is: the creature GetObjectGender and the name cases ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Object {
    /// No object set.
    None,
    /// dispatch table answers 0.
    Invalid,
    /// dispatch table (the creature cast) answers 0.
    NotCreature,
    /// A creature whose stats pointer is 0.
    NoStats,
    Creature(Stats),
}

/// The creature stats fields the cases read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Race.
    pub race: u16,
    /// Subrace name.
    pub subrace: Vec<u8>,
    /// Gender.
    pub gender: u8,
    /// Alignment.
    pub alignment: i16,
    pub class: u8,
    pub level: u8,
}

/// A key event of CExoInput (GetEvent(id, -1)): whether its dispatch table +4 answers, and the two
/// key codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub bound: bool,
    pub key: i32,
    pub key_alternate: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Module {
    pub a4: u32,
    pub a8: u32,
    pub b0: u32,
    pub first: u8,
    pub last: u8,
}

/// What the cases read of the world.
pub trait TokenWorld {
    /// CClientExoApp::GetGUIString(strref): the talk table's text, parsed (tokens inside it
    /// substituted); a strref that is not in the table is "".
    fn gui_string(&mut self, strref: u32) -> Vec<u8>;
    /// CTlkTable::GetSimpleString(strref).
    fn simple_string(&mut self, strref: u32) -> Vec<u8>;
    /// CTlkTable::Fetch(strref) of the entry's text (the race and class strings).
    fn fetch(&mut self, strref: u32) -> Vec<u8>;
    /// The table's object.
    fn object(&mut self) -> Object;
    /// The party table's PT_PCNAME.
    fn pc_name(&mut self) -> Vec<u8>;
    /// CSWRules' race at `race`: Name (+0), ConverName (+4) and
    /// ConverNameLower (+8) strrefs (racialtypes.2da).
    fn race(&mut self, race: u16) -> [u32; 3];
    /// CSWRules' class at `class`: Name (+0) and Lower (+4) strrefs
    /// (classes.2da).
    fn class(&mut self, class: u8) -> [u32; 2];
    fn module(&mut self) -> Module;
    /// g_pExoInput->GetEvent(id, -1).
    fn key_event(&mut self, id: i32) -> Option<KeyEvent>;
    /// CClientExoApp::GetDisplayCharacterForKey(key).
    fn display_key(&mut self, key: i32) -> Vec<u8>;
    /// The client options' word.
    fn option_5c(&mut self) -> u32;
    /// The global NUMBER 300NAR_Bounty (a byte, 0 when it is not in the catalogue).
    fn bounty(&mut self) -> u8;
}

/// CSWTlkTable::GetObjectGender: the table's object's gender byte, 0 when
/// there is none or it is above 1.
pub fn object_gender(object: &Object) -> u8 {
    match object {
        Object::Creature(s) if s.gender <= 1 => s.gender,
        _ => 0,
    }
}

/// `%i` / `%d` of a number.
fn int(v: impl std::fmt::Display) -> Vec<u8> {
    v.to_string().into_bytes()
}

/// GetGUIString of a strref column as the cases use it: the column read as unsigned.
fn gui(world: &mut impl TokenWorld, strref: i32) -> Vec<u8> {
    world.gui_string(strref as u32)
}

/// : the party name up to its first space (the whole name without one).
fn first_word(name: &[u8]) -> Vec<u8> {
    match name.iter().position(|&b| b == b' ') {
        Some(at) => name[..at].to_vec(),
        None => name.to_vec(),
    }
}

/// : what follows the first space; the name itself when that is empty (also
/// without a space, where the copy is the whole name already).
fn last_word(name: &[u8]) -> Vec<u8> {
    let rest = match name.iter().position(|&b| b == b' ') {
        Some(at) => name[at + 1..].to_vec(),
        None => name.to_vec(),
    };
    if rest.is_empty() { name.to_vec() } else { rest }
}

/// A C string: the bytes up to the first NUL.
fn c_string(text: &[u8]) -> &[u8] {
    &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())]
}

/// CSWTlkTable::GetTokenValue: `out` is the out string (the caller's "<UNRECOGNIZED TOKEN>");
/// the value replaces it, with the spaces trimmed from both ends.
pub fn get_token_value(state: &mut TableState, world: &mut impl TokenWorld, entry: &Entry, out: &mut Vec<u8>) {
    match entry.action {
        0 => *out = gui(world, entry.strref[0]),
        1 => *out = gui(world, entry.strref.get(usize::from(state.gender)).copied().unwrap_or(entry.default)),
        2..=12 | 14 | 23 => {
            *out = match world.object() {
                Object::None => gui(world, entry.default),
                Object::Invalid => b"NO OBJECT".to_vec(),
                Object::NotCreature => gui(world, entry.default),
                Object::NoStats => b"NO STATS".to_vec(),
                Object::Creature(stats) => {
                    let saved = state.gender;
                    let value = match entry.action {
                        2 | 23 => world.pc_name(),
                        3 => first_word(&world.pc_name()),
                        4 => last_word(&world.pc_name()),
                        5 => {
                            let race = world.race(stats.race);
                            world.fetch(race[1])
                        }
                        6 => {
                            let race = world.race(stats.race);
                            world.fetch(race[2])
                        }
                        7 => {
                            // GetRaceString: TypeMatch against "" (an empty or unset subrace).
                            if stats.subrace.first().is_none_or(|&b| b == 0) {
                                let race = world.race(stats.race);
                                world.fetch(race[0])
                            } else {
                                c_string(&stats.subrace).to_vec()
                            }
                        }
                        8 => {
                            let class = world.class(stats.class);
                            world.fetch(class[0])
                        }
                        9 => {
                            let class = world.class(stats.class);
                            world.fetch(class[1])
                        }
                        10 => int(stats.level),
                        11 | 12 => world.fetch(0),
                        _ => {
                            // 14: the alignment's third.
                            let pick = if stats.alignment <= 40 {
                                2
                            } else if stats.alignment >= 60 {
                                0
                            } else {
                                1
                            };
                            gui(world, entry.strref[pick])
                        }
                    };
                    state.gender = saved;
                    if state.gender > 1 {
                        state.gender = 0;
                    }
                    value
                }
            };
        }
        // CExoString(int) formats "%i": the dwords are signed.
        15 => *out = int(world.module().a4 as i32),
        16 => {
            let b0 = world.module().b0;
            *out = int((b0.wrapping_add(11)) % 12 + 1);
        }
        17 => *out = int(world.module().a8 as i32),
        18 => {
            let m = world.module();
            let hour = m.b0;
            let third = if hour < u32::from(m.first) || u32::from(m.last) < hour {
                0
            } else {
                let span = u32::from(m.last) - u32::from(m.first) + 1;
                ((hour - u32::from(m.first)).wrapping_mul(3) / span + 1) as u8
            };
            *out = gui(world, entry.strref[usize::from(third) & 3]);
        }
        19 | 20 => {
            state.skip = state.flags & 1;
            *out = Vec::new();
        }
        21 => *out = Vec::new(),
        22 => {
            *out = Vec::new();
            state.skip = 0;
        }
        24 => {
            let c = (entry.default & 0xff) as u8;
            *out = if c == 0 { Vec::new() } else { vec![c] };
        }
        25 => {
            let mut value = world.simple_string(0);
            let event = world.key_event(entry.default);
            if let Some(e) = event {
                if e.bound && entry.strref[0] > 1 {
                    if e.key != 0 {
                        value = world.display_key(e.key);
                    }
                } else if e.key_alternate != 0 {
                    value = world.display_key(e.key_alternate);
                }
            }
            *out = value;
        }
        26 => {
            let direction = entry.default;
            let mut strref = 0u32;
            if world.option_5c() == 0 {
                strref = match direction {
                    0 => 0xbe56,
                    1 => 0xbe55,
                    2 => 0xbe58,
                    3 => 0xbe57,
                    _ => 0,
                };
            } else {
                strref = match direction {
                    0 => 0xbe55,
                    1 => 0xbe56,
                    2 => 0xbe57,
                    3 => 0xbe58,
                    _ => strref,
                };
            }
            *out = world.simple_string(strref);
        }
        27 => {
            let n = i32::from(world.bounty() as i8) * 500;
            *out = int(n);
        }
        _ => {}
    }
    // The spaces off the front, then off the back (the out string is a C string: its length is
    // up to the first NUL).
    let len = c_string(out).len();
    out.truncate(len);
    while out.first() == Some(&b' ') {
        out.remove(0);
    }
    while out.last() == Some(&b' ') {
        out.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A world with a talk table of "strref N" lines and a creature. The expected values
    /// below are read off 0x7fefb0 (see the module docs), not off this code.
    #[derive(Default)]
    struct Fake {
        object: Option<Object>,
        pc_name: Vec<u8>,
        races: HashMap<u16, [u32; 3]>,
        classes: HashMap<u8, [u32; 2]>,
        module: Module,
        events: HashMap<i32, KeyEvent>,
        option: u32,
        bounty: u8,
        asked: Vec<String>,
    }

    impl TokenWorld for Fake {
        fn gui_string(&mut self, strref: u32) -> Vec<u8> {
            self.asked.push(format!("gui {strref:#x}"));
            if strref == u32::MAX { Vec::new() } else { format!("g{strref}").into_bytes() }
        }
        fn simple_string(&mut self, strref: u32) -> Vec<u8> {
            self.asked.push(format!("simple {strref:#x}"));
            format!("s{strref}").into_bytes()
        }
        fn fetch(&mut self, strref: u32) -> Vec<u8> {
            self.asked.push(format!("fetch {strref}"));
            format!("f{strref}").into_bytes()
        }
        fn object(&mut self) -> Object {
            self.object.clone().unwrap_or(Object::None)
        }
        fn pc_name(&mut self) -> Vec<u8> {
            self.pc_name.clone()
        }
        fn race(&mut self, race: u16) -> [u32; 3] {
            self.races.get(&race).copied().unwrap_or([100 + u32::from(race), 200 + u32::from(race), 300 + u32::from(race)])
        }
        fn class(&mut self, class: u8) -> [u32; 2] {
            self.classes.get(&class).copied().unwrap_or([400 + u32::from(class), 500 + u32::from(class)])
        }
        fn module(&mut self) -> Module {
            self.module
        }
        fn key_event(&mut self, id: i32) -> Option<KeyEvent> {
            self.events.get(&id).copied()
        }
        fn display_key(&mut self, key: i32) -> Vec<u8> {
            format!("key{key}").into_bytes()
        }
        fn option_5c(&mut self) -> u32 {
            self.option
        }
        fn bounty(&mut self) -> u8 {
            self.bounty
        }
    }

    fn entry(action: i32) -> Entry {
        Entry { action, strref: [10, 11, 12, 13], default: -1 }
    }

    fn run(world: &mut Fake, e: Entry) -> Vec<u8> {
        let mut state = TableState::default();
        run_with(world, &mut state, e)
    }

    fn run_with(world: &mut Fake, state: &mut TableState, e: Entry) -> Vec<u8> {
        let mut out = UNRECOGNIZED.to_vec();
        get_token_value(state, world, &e, &mut out);
        out
    }

    fn creature(world: &mut Fake, stats: Stats) {
        world.object = Some(Object::Creature(stats));
        world.pc_name = b"Meetra Surik".to_vec();
    }

    #[test]
    fn a_gui_string_code_asks_the_first_strref_and_the_gender_code_the_gendered_one() {
        let mut w = Fake::default();
        assert_eq!(run(&mut w, entry(0)), b"g10");
        let mut state = TableState { gender: 1, ..Default::default() };
        assert_eq!(run_with(&mut w, &mut state, entry(1)), b"g11");
        state.gender = 0;
        assert_eq!(run_with(&mut w, &mut state, entry(1)), b"g10");
    }

    #[test]
    fn the_name_codes_read_the_party_table_s_name() {
        let mut w = Fake::default();
        creature(&mut w, Stats::default());
        assert_eq!(run(&mut w, entry(2)), b"Meetra Surik");
        assert_eq!(run(&mut w, entry(23)), b"Meetra Surik");
        assert_eq!(run(&mut w, entry(3)), b"Meetra");
        assert_eq!(run(&mut w, entry(4)), b"Surik");
        // No space: the first word and the "last" are the whole name.
        w.pc_name = b"Revan".to_vec();
        assert_eq!(run(&mut w, entry(3)), b"Revan");
        assert_eq!(run(&mut w, entry(4)), b"Revan");
        // A trailing space: the part after the space is empty, so the name itself, then trimmed.
        w.pc_name = b"Meetra ".to_vec();
        assert_eq!(run(&mut w, entry(4)), b"Meetra");
        // Several words: the first word and everything after the first space.
        w.pc_name = b"Meetra Surik Jr".to_vec();
        assert_eq!(run(&mut w, entry(3)), b"Meetra");
        assert_eq!(run(&mut w, entry(4)), b"Surik Jr");
    }

    #[test]
    fn the_object_cases_without_a_usable_object() {
        for action in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 23] {
            let mut w = Fake::default();
            let mut e = entry(action);
            e.default = 77;
            assert_eq!(run(&mut w, e), b"g77", "code {action} without an object asks GetGUIString(default)");
            w.object = Some(Object::NotCreature);
            assert_eq!(run(&mut w, e), b"g77", "code {action} on a non-creature");
            w.object = Some(Object::Invalid);
            assert_eq!(run(&mut w, e), b"NO OBJECT", "code {action}");
            w.object = Some(Object::NoStats);
            assert_eq!(run(&mut w, e), b"NO STATS", "code {action}");
        }
        // The default column's -1 is strref 0xffffffff: an empty string.
        let mut w = Fake::default();
        assert_eq!(run(&mut w, entry(2)), b"");
        assert_eq!(w.asked, ["gui 0xffffffff"]);
    }

    #[test]
    fn the_race_and_class_cases_fetch_their_strrefs() {
        let mut w = Fake::default();
        creature(&mut w, Stats { race: 6, class: 2, level: 9, ..Default::default() });
        assert_eq!(run(&mut w, entry(5)), b"f206");
        assert_eq!(run(&mut w, entry(6)), b"f306");
        assert_eq!(run(&mut w, entry(7)), b"f106", "an empty subrace: the race's name");
        assert_eq!(run(&mut w, entry(8)), b"f402");
        assert_eq!(run(&mut w, entry(9)), b"f502");
        assert_eq!(run(&mut w, entry(10)), b"9");
        // A subrace name is shown as it is (a C string).
        creature(&mut w, Stats { race: 6, subrace: b"Zabrak\0junk".to_vec(), ..Default::default() });
        assert_eq!(run(&mut w, entry(7)), b"Zabrak");
        // Codes 11 and 12 fetch strref 0.
        assert_eq!(run(&mut w, entry(11)), b"f0");
        assert_eq!(run(&mut w, entry(12)), b"f0");
    }

    #[test]
    fn the_alignment_picks_one_of_three_strrefs() {
        let mut w = Fake::default();
        for (alignment, expected) in [(0i16, &b"g12"[..]), (40, b"g12"), (41, b"g11"), (59, b"g11"), (60, b"g10"), (100, b"g10"), (-5, b"g12")] {
            creature(&mut w, Stats { alignment, ..Default::default() });
            assert_eq!(run(&mut w, entry(14)), expected, "alignment {alignment}");
        }
    }

    #[test]
    fn the_object_cases_put_the_gender_back_and_clamp_it() {
        let mut w = Fake::default();
        creature(&mut w, Stats::default());
        let mut state = TableState { gender: 1, ..Default::default() };
        run_with(&mut w, &mut state, entry(2));
        assert_eq!(state.gender, 1);
        state.gender = 5;
        run_with(&mut w, &mut state, entry(2));
        assert_eq!(state.gender, 0, "above 1 reads back as 0");
        // A case that fails before the stats leaves the byte alone.
        state.gender = 5;
        w.object = Some(Object::NoStats);
        run_with(&mut w, &mut state, entry(2));
        assert_eq!(state.gender, 5);
    }

    #[test]
    fn the_calendar_codes() {
        let mut w = Fake { module: Module { a4: 3956, a8: 17, b0: 0, first: 6, last: 18 }, ..Fake::default() };
        assert_eq!(run(&mut w, entry(15)), b"3956");
        assert_eq!(run(&mut w, entry(17)), b"17");
        // The month: (b0 + 11) % 12 + 1.
        for (b0, month) in [(0u32, "12"), (1, "1"), (2, "2"), (12, "12"), (13, "1")] {
            w.module.b0 = b0;
            assert_eq!(run(&mut w, entry(16)), month.as_bytes(), "b0 {b0}");
        }
        // The third of the day: hours 6..18 (13 of them): (h - 6) * 3 / 13 + 1.
        for (h, strref) in [(5u32, "g10"), (6, "g11"), (10, "g11"), (11, "g12"), (14, "g12"), (15, "g13"), (18, "g13"), (19, "g10")] {
            w.module.b0 = h;
            assert_eq!(run(&mut w, entry(18)), strref.as_bytes(), "hour {h}");
        }
    }

    #[test]
    fn the_conditional_codes_set_and_clear_the_skip_flag() {
        let mut w = Fake::default();
        for flags in [0u32, 1, 2, 3] {
            for code in [19, 20] {
                let mut state = TableState { skip: 9, flags, ..Default::default() };
                assert_eq!(run_with(&mut w, &mut state, entry(code)), b"");
                assert_eq!(state.skip, flags & 1, "code {code} flags {flags}");
            }
        }
        let mut state = TableState { skip: 1, flags: 1, ..Default::default() };
        assert_eq!(run_with(&mut w, &mut state, entry(21)), b"");
        assert_eq!(state.skip, 1, "code 21 leaves the flag");
        assert_eq!(run_with(&mut w, &mut state, entry(22)), b"");
        assert_eq!(state.skip, 0);
    }

    #[test]
    fn the_character_the_key_and_the_direction_codes() {
        let mut w = Fake::default();
        let mut e = entry(24);
        e.default = b'X' as i32;
        assert_eq!(run(&mut w, e), b"X");
        e.default = 0;
        assert_eq!(run(&mut w, e), b"");
        // A space is trimmed off.
        e.default = b' ' as i32;
        assert_eq!(run(&mut w, e), b"");

        // Code 25: strref 0's text unless an event gives a key.
        let mut e = entry(25);
        e.default = 5;
        assert_eq!(run(&mut w, e), b"s0", "no event");
        w.events.insert(5, KeyEvent { bound: true, key: 0x20, key_alternate: 0x30 });
        e.strref[0] = 2;
        assert_eq!(run(&mut w, e), b"key32", "bound and more than one:");
        e.strref[0] = 1;
        assert_eq!(run(&mut w, e), b"key48", "one:");
        w.events.insert(5, KeyEvent { bound: false, key: 0x20, key_alternate: 0 });
        e.strref[0] = 2;
        assert_eq!(run(&mut w, e), b"s0", "no alternate key: the default text stays");
        w.events.insert(5, KeyEvent { bound: true, key: 0, key_alternate: 0x30 });
        assert_eq!(run(&mut w, e), b"s0", "bound but is 0: nothing else is tried");

        // Code 26.
        let mut e = entry(26);
        for (option, direction, strref) in [(0u32, 0, 0xbe56u32), (0, 1, 0xbe55), (0, 2, 0xbe58), (0, 3, 0xbe57), (0, 4, 0), (1, 0, 0xbe55), (1, 1, 0xbe56), (1, 2, 0xbe57), (1, 3, 0xbe58), (1, 9, 0), (7, 0, 0xbe55)] {
            w.option = option;
            e.default = direction;
            assert_eq!(run(&mut w, e), format!("s{strref}").into_bytes(), "option {option} direction {direction}");
        }
    }

    #[test]
    fn the_bounty_is_500_a_point_as_a_signed_byte() {
        let mut w = Fake::default();
        for (n, text) in [(0u8, "0"), (3, "1500"), (127, "63500"), (200, "-28000")] {
            w.bounty = n;
            assert_eq!(run(&mut w, entry(27)), text.as_bytes());
        }
    }

    #[test]
    fn a_code_without_a_case_keeps_the_unrecognized_text() {
        let mut w = Fake::default();
        for code in [13, 28, 29, 100, -1] {
            assert_eq!(run(&mut w, entry(code)), UNRECOGNIZED, "code {code}");
        }
    }

    #[test]
    fn values_are_trimmed_of_spaces_at_both_ends_only() {
        let mut w = Fake::default();
        creature(&mut w, Stats::default());
        w.pc_name = b"  Meetra  Surik   ".to_vec();
        assert_eq!(run(&mut w, entry(2)), b"Meetra  Surik");
        w.pc_name = b"    ".to_vec();
        assert_eq!(run(&mut w, entry(2)), b"");
    }

    #[test]
    fn every_action_code_up_to_28_is_covered() {
        // A creature world: every code gives something other than the untouched marker or has
        // its documented empty value; 13 is the one hole.
        let mut w = Fake::default();
        creature(&mut w, Stats { class: 1, level: 1, ..Default::default() });
        w.module = Module { a4: 1, a8: 2, b0: 7, first: 6, last: 18 };
        w.events.insert(-1, KeyEvent { bound: true, key: 9, key_alternate: 8 });
        for code in 0..28 {
            let v = run(&mut w, entry(code));
            if code == 13 {
                assert_eq!(v, UNRECOGNIZED);
            } else {
                assert_ne!(v, UNRECOGNIZED, "code {code}");
            }
        }
    }

    #[test]
    fn gender_4_is_the_default_and_the_calendar_numbers_are_signed() {
        // Code 1 reads + gender * 4: 4 is the entry's, the default column.
        let mut w = Fake::default();
        let mut state = TableState { gender: 4, ..Default::default() };
        let mut e = entry(1);
        e.default = 77;
        assert_eq!(run_with(&mut w, &mut state, e), b"g77");
        // Codes 15 and 17: CExoString(int) formats "%i".
        w.module = Module { a4: 0x8000_0000, a8: 0xffff_fffe, ..Module::default() };
        assert_eq!(run(&mut w, entry(15)), b"-2147483648");
        assert_eq!(run(&mut w, entry(17)), b"-2");
    }

    #[test]
    fn the_object_gender() {
        assert_eq!(object_gender(&Object::None), 0);
        assert_eq!(object_gender(&Object::Invalid), 0);
        assert_eq!(object_gender(&Object::NotCreature), 0);
        assert_eq!(object_gender(&Object::NoStats), 0);
        for (g, expected) in [(0u8, 0u8), (1, 1), (2, 0), (255, 0)] {
            assert_eq!(object_gender(&Object::Creature(Stats { gender: g, ..Default::default() })), expected);
        }
    }
}
