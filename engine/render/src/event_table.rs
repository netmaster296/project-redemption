//! In order:
//! 1. ClearAllInputEventDescriptions, then the fixed events: the GUI's arrows and Enter (0xb5..
//! 0xbb), the screenshot (0x50, F12), the pad's axes and buttons, the mouse's axes and buttons
//! (0x41.. 0x46), each with its classes and, for the pad's stick buttons, a repeat.
//! 2. The language column: `Language<internal field>`, unless no row 200.. 269 that isn't disabled
//! has a value of 0 or more there: then `Language0`.
//! 3. Events 200.. 269 (rows `ActionNNN` not disabled): the key from the ini's [Keymapping]
//! `ActionNNN` (its value's low byte), else the column's (written back to the ini when not 0)
//! described as a button (or, for EventType 1, kind 0) on device 0.
//! 4. The axes 280.. 286 (rows `ActionNNNA` and `ActionNNNB`): both halves' keys the same way
//! (the column's value used whether or not the cell was found), described as a two-key axis
//! (kind 4) unless both are the same key other than 0.
//! 5. Events 200.. 269 again, and 6. the axes' A rows: for each that exists, its input classes
//! (ICPC 0, ICMiniGame 1, ICPCGUI 2, ICDialog 3, ICFreeLook 4, ICMovie 5), Repeatable's
//! RepeatWait and RepeatRate, Scale's ScaleMag and ScaleExp.
//!
//! the game's table of keys already used (a 256-dword local at, zeroed and never
//! written) reads 0 for every key below 256 (the ini's keys are their low byte); a key of 256 or
//! more from keymap.2da reads past it into the frame ([`used`]): 256 the key being tested itself
//! (local_30), 257 the language fallback's flag, 258 a zeroed local, 259 and up the frame's
//! pointers and the caller's stack (taken as set). No row of the install's keymap.2da has one.

/// What SetEventDescriptions asks of CExoInput.
pub trait Events {
    /// CExoInput::ClearAllInputEventDescriptions.
    fn clear_all(&mut self);
    fn describe(&mut self, event: u32, kind: u32, device: u32, code: u32, code2: u32);
    fn add_event(&mut self, event: u32, class: u32);
    fn set_repeatable(&mut self, event: u32, wait: u32, rate: u32);
    fn set_scale(&mut self, event: u32, magnitude: f32, exponent: f32);
    /// CExoInput::EventExists.
    fn exists(&self, event: u32) -> bool;
}

/// keymap.2da's reads by row label and column name: the found flag, the out value written as
/// the game's reader writes it (a missing row or column: the table's default as a number).
pub trait Keymap {
    fn int(&self, row: &str, column: &str, out: &mut i32) -> bool;
    fn float(&self, row: &str, column: &str, out: &mut f32) -> bool;
}

/// swkotor2.ini's reads (the value after '=', found or not) and writes.
pub trait Ini {
    fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>>;
    fn write(&mut self, section: &str, key: &str, value: &str);
}

pub const KEYMAPPING: &str = "Keymapping";

struct Fixed {
    event: u32,
    kind: u32,
    device: u32,
    code: u32,
    classes: &'static [u32],
    /// after the classes.
    scale: bool,
    /// SetEventRepeatable(event, wait, 20) after the classes.
    repeat: Option<u32>,
}

const FIXED: &[Fixed] = &[
    Fixed { event: 0xb5, kind: 1, device: 0, code: 6, classes: &[2, 3, 4], scale: false, repeat: None },
    Fixed { event: 0xb6, kind: 1, device: 0, code: 9, classes: &[2, 3], scale: false, repeat: None },
    Fixed { event: 0xb7, kind: 1, device: 0, code: 10, classes: &[2, 3], scale: false, repeat: None },
    Fixed { event: 0xb8, kind: 1, device: 0, code: 7, classes: &[2, 3], scale: false, repeat: None },
    Fixed { event: 0xb9, kind: 1, device: 0, code: 8, classes: &[2, 3], scale: false, repeat: None },
    Fixed { event: 0xbb, kind: 1, device: 0, code: 88, classes: &[2, 3], scale: false, repeat: None },
    Fixed { event: 0x50, kind: 1, device: 0, code: 38, classes: &[0, 2, 3, 4, 1], scale: false, repeat: None },
    Fixed { event: 7, kind: 3, device: 2, code: 111, classes: &[0], scale: true, repeat: None },
    Fixed { event: 4, kind: 1, device: 2, code: 111, classes: &[4], scale: false, repeat: None },
    Fixed { event: 8, kind: 3, device: 2, code: 110, classes: &[0], scale: true, repeat: None },
    Fixed { event: 3, kind: 1, device: 2, code: 110, classes: &[4], scale: false, repeat: None },
    Fixed { event: 0xc, kind: 3, device: 2, code: 113, classes: &[0, 4], scale: true, repeat: None },
    Fixed { event: 0xd, kind: 3, device: 2, code: 114, classes: &[0, 4], scale: true, repeat: None },
    Fixed { event: 0x33, kind: 1, device: 2, code: 111, classes: &[2, 3], scale: false, repeat: Some(500) },
    Fixed { event: 0x34, kind: 1, device: 2, code: 110, classes: &[2, 3], scale: false, repeat: Some(500) },
    Fixed { event: 0x37, kind: 1, device: 2, code: 117, classes: &[2, 3], scale: false, repeat: Some(250) },
    Fixed { event: 0x38, kind: 1, device: 2, code: 116, classes: &[2, 3], scale: false, repeat: Some(500) },
    Fixed { event: 0x17, kind: 3, device: 1, code: 3, classes: &[1], scale: false, repeat: None },
    Fixed { event: 0x18, kind: 3, device: 1, code: 4, classes: &[1], scale: false, repeat: None },
    Fixed { event: 0x19, kind: 1, device: 1, code: 0, classes: &[1], scale: false, repeat: None },
    Fixed { event: 0x1a, kind: 1, device: 1, code: 1, classes: &[1], scale: false, repeat: None },
    Fixed { event: 0x41, kind: 3, device: 1, code: 3, classes: &[2, 0, 3, 4], scale: false, repeat: None },
    Fixed { event: 0x42, kind: 3, device: 1, code: 4, classes: &[2, 0, 3, 4], scale: false, repeat: None },
    Fixed { event: 0x43, kind: 1, device: 1, code: 0, classes: &[0, 2, 3, 4], scale: false, repeat: None },
    Fixed { event: 0x44, kind: 1, device: 1, code: 1, classes: &[0, 2, 3, 4], scale: false, repeat: None },
    Fixed { event: 0x45, kind: 1, device: 1, code: 2, classes: &[2, 4, 0], scale: false, repeat: None },
    Fixed { event: 0x46, kind: 1, device: 1, code: 5, classes: &[2, 0, 3, 4], scale: false, repeat: None },
];

/// The flags every description gets.
pub const FLAGS: u32 = 0x86;

/// The input classes' columns, in the game's order, with the class AddEvent gets.
pub const CLASSES: [(&str, u32); 6] = [("ICPC", 0), ("ICMiniGame", 1), ("ICPCGUI", 2), ("ICDialog", 3), ("ICFreeLook", 4), ("ICMovie", 5)];

/// The used-keys table at `index` as the engine reads it ( + 4 x index): 0 below 256
/// past it the frame: local_30 (`local_30`, the key the test was given or the axis' A half)
/// local_2c (`fallback`: the language column fell back to Language0), local_28 (0); 259.. 261
/// three out values not yet written (the caller's leftovers), 262.. 268 the row label's buffer
/// and length, the exception frame, its handler, its state, the saved ebp and the return address
/// (all nonzero), 269 and up the caller's stack. The unknown ones are taken as nonzero.
pub fn used(index: i32, local_30: i32, fallback: bool) -> bool {
    match index {
        i if i < 256 => false,
        256 => local_30 != 0,
        257 => fallback,
        258 => false,
        _ => true,
    }
}

fn disabled<K: Keymap + ?Sized>(map: &K, row: &str) -> bool {
    let mut v = 0;
    map.int(row, "Disabled", &mut v) && v == 1
}

pub fn as_int(text: &[u8]) -> i32 {
    let s = std::str::from_utf8(text).unwrap_or("");
    let t = s.trim_start();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let mut n: i64 = 0;
    for c in digits.bytes().take_while(u8::is_ascii_digit) {
        n = (n * 10 + i64::from(c - b'0')).min(i64::from(u32::MAX) + 1);
    }
    let n = if neg { -n } else { n };
    n as i32
}

/// The event's EventType (0 when the cell isn't found).
fn event_type<K: Keymap + ?Sized>(map: &K, row: &str) -> i32 {
    let mut v = 0;
    if map.int(row, "EventType", &mut v) { v } else { 0 }
}

pub fn set_event_descriptions<E: Events + ?Sized, K: Keymap + ?Sized, I: Ini + ?Sized>(events: &mut E, map: &K, ini: &mut I, language: i32) {
    events.clear_all();
    for f in FIXED {
        events.describe(f.event, f.kind, f.device, f.code, FLAGS);
        for &c in f.classes {
            events.add_event(f.event, c);
        }
        if f.scale {
            events.set_scale(f.event, 1.0, 1.0);
        }
        if let Some(wait) = f.repeat {
            events.set_repeatable(f.event, wait, 20);
        }
    }
    let mut column = format!("Language{language}");
    let mut none = true;
    for e in 200..=0x10d {
        let row = format!("Action{e}");
        let mut v = 0;
        if !disabled(map, &row) && map.int(&row, &column, &mut v) && v >= 0 {
            none = false;
            break;
        }
    }
    if none {
        column = "Language0".to_string();
    }
    // The keys of events 200 .. 269.
    for e in 200u32..=0x10d {
        let row = format!("Action{e}");
        if disabled(map, &row) {
            continue;
        }
        match ini.read(KEYMAPPING, &row) {
            None => {
                let mut code = 0;
                if map.int(&row, &column, &mut code) && code >= 0 {
                    if !used(code, code, none) || code == 0 {
                        let kind = if event_type(map, &row) == 1 { 0 } else { 1 };
                        events.describe(e, kind, 0, code as u32, FLAGS);
                    }
                    if code != 0 {
                        ini.write(KEYMAPPING, &row, &code.to_string());
                    }
                }
            }
            Some(text) => {
                let code = as_int(&text) as u32 & 0xff;
                let kind = if event_type(map, &row) == 1 { 0 } else { 1 };
                events.describe(e, kind, 0, code, FLAGS);
            }
        }
    }
    // The axes 280 .. 286, both halves.
    for e in 0x118u32..=0x11e {
        let a_row = format!("Action{e}A");
        if disabled(map, &a_row) {
            continue;
        }
        let half = |ini: &mut I, row: &str| -> i32 {
            match ini.read(KEYMAPPING, row) {
                None => {
                    let mut code = -1;
                    map.int(row, &column, &mut code);
                    if code != 0 {
                        ini.write(KEYMAPPING, row, &code.to_string());
                    }
                    code
                }
                Some(text) => (as_int(&text) as u32 & 0xff) as i32,
            }
        };
        let a = half(ini, &a_row);
        let b = half(ini, &format!("Action{e}B"));
        if a >= 0 && b >= 0 && ((!used(a, a, none) && !used(b, a, none) && a != b) || (a == 0 && b == 0)) {
            events.describe(e, 4, 0, b as u32, a as u32);
        }
    }
    // The classes, repeats and scales.
    let rows = (200u32..=0x10d).map(|e| (e, format!("Action{e}"))).chain((0x118u32..=0x11e).map(|e| (e, format!("Action{e}A"))));
    for (e, row) in rows {
        if disabled(map, &row) || !events.exists(e) {
            continue;
        }
        for (c, class) in CLASSES {
            let mut v = 0;
            if map.int(&row, c, &mut v) && v != 0 {
                events.add_event(e, class);
            }
        }
        let mut v = 0;
        if map.int(&row, "Repeatable", &mut v) && v != 0 {
            let (mut wait, mut rate) = (0, 0);
            if map.int(&row, "RepeatWait", &mut wait) && map.int(&row, "RepeatRate", &mut rate) {
                events.set_repeatable(e, wait as u32, rate as u32);
            }
        }
        if map.int(&row, "Scale", &mut v) && v != 0 {
            let (mut magnitude, mut exponent) = (0.0, 0.0);
            if map.float(&row, "ScaleMag", &mut magnitude) && map.float(&row, "ScaleExp", &mut exponent) {
                events.set_scale(e, magnitude, exponent);
            }
        }
    }
}

/// keymap.2da through tsl-world's C2DA (the game's own readers: GetINTEntry and GetFLOATEntry
/// by row label: the first row whose label matches without case, then the column by name).
pub struct C2daKeymap<'a>(pub &'a tsl_world::c2da::C2da);

impl Keymap for C2daKeymap<'_> {
    fn int(&self, row: &str, column: &str, out: &mut i32) -> bool {
        let r = self.0.row_by_label(row.as_bytes()).unwrap_or(-1);
        let (value, found) = self.0.int_entry(r, column.as_bytes());
        if let Some(v) = value {
            *out = v;
        }
        found
    }

    fn float(&self, row: &str, column: &str, out: &mut f32) -> bool {
        let r = self.0.row_by_label(row.as_bytes()).unwrap_or(-1);
        let (value, found) = self.0.float_entry(r, column.as_bytes());
        *out = value;
        found
    }
}

/// One event as the calls described it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub kind: u32,
    pub device: u32,
    pub code: u32,
    pub code2: u32,
    /// The input classes it was added to, in order.
    pub classes: Vec<u32>,
    pub repeat: Option<(u32, u32)>,
    pub scale: Option<(f32, f32)>,
}

/// What the calls built: each event (a later description replaces an earlier one) in the order
/// first described.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub events: Vec<(u32, Event)>,
}

impl Table {
    pub fn get(&self, event: u32) -> Option<&Event> {
        self.events.iter().find(|(e, _)| *e == event).map(|(_, v)| v)
    }

    fn entry(&mut self, event: u32) -> &mut Event {
        if let Some(i) = self.events.iter().position(|(e, _)| *e == event) {
            return &mut self.events[i].1;
        }
        self.events.push((event, Event::default()));
        &mut self.events.last_mut().unwrap().1
    }

    /// The events of input class `class` a key code fires (a two-key axis: either half), with the
    /// half ('a', 'b') for an axis.
    pub fn events_of(&self, code: u32, class: u32) -> Vec<(u32, Option<char>)> {
        let mut out = Vec::new();
        for (e, v) in &self.events {
            if v.device != 0 || !v.classes.contains(&class) {
                continue;
            }
            if v.kind == 4 {
                if v.code2 == code {
                    out.push((*e, Some('a')));
                }
                if v.code == code {
                    out.push((*e, Some('b')));
                }
            } else if v.code == code {
                out.push((*e, None));
            }
        }
        out
    }
}

impl Events for Table {
    fn clear_all(&mut self) {
        self.events.clear();
    }
    fn describe(&mut self, event: u32, kind: u32, device: u32, code: u32, code2: u32) {
        let e = self.entry(event);
        e.kind = kind;
        e.device = device;
        e.code = code;
        e.code2 = code2;
    }
    fn add_event(&mut self, event: u32, class: u32) {
        let e = self.entry(event);
        if !e.classes.contains(&class) {
            e.classes.push(class);
        }
    }
    fn set_repeatable(&mut self, event: u32, wait: u32, rate: u32) {
        self.entry(event).repeat = Some((wait, rate));
    }
    fn set_scale(&mut self, event: u32, magnitude: f32, exponent: f32) {
        self.entry(event).scale = Some((magnitude, exponent));
    }
    fn exists(&self, event: u32) -> bool {
        self.events.iter().any(|(e, _)| *e == event)
    }
}

/// An ini held in memory as CExoIni reads and writes it (client_options.rs `write_entry`): the
/// sections and keys compared as WriteIniEntry compares them (with case), the value after the
/// first '='.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IniText {
    pub text: String,
    /// The writes, in order: (section, key, value).
    pub written: Vec<(String, String, String)>,
}

impl IniText {
    pub fn new(text: &str) -> IniText {
        IniText { text: text.to_string(), written: Vec::new() }
    }

    /// The value of `key` under `[section]` (the first line whose text before '=' is the key).
    pub fn value(text: &str, section: &str, key: &str) -> Option<String> {
        let mut inside = false;
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if let Some(rest) = line.strip_prefix('[') {
                inside = rest.split(']').next() == Some(section);
                continue;
            }
            if inside && let Some((k, v)) = line.split_once('=') && k == key {
                return Some(v.to_string());
            }
        }
        None
    }
}

impl Ini for IniText {
    fn read(&mut self, section: &str, key: &str) -> Option<Vec<u8>> {
        IniText::value(&self.text, section, key).map(String::into_bytes)
    }

    fn write(&mut self, section: &str, key: &str, value: &str) {
        self.written.push((section.to_string(), key.to_string(), value.to_string()));
        self.text = write_entry(&self.text, section, key, value);
    }
}

/// CExoIniInternal::WriteIniEntry for one key (exo_ini.rs holds the port).
pub fn write_entry(text: &str, section: &str, key: &str, value: &str) -> String {
    crate::exo_ini::write_text(text, section, key, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table made by hand: rows by label, cells by column.
    struct Rows(Vec<(&'static str, Vec<(&'static str, &'static str)>)>);

    impl Keymap for Rows {
        fn int(&self, row: &str, column: &str, out: &mut i32) -> bool {
            let Some((_, cells)) = self.0.iter().find(|(r, _)| r.eq_ignore_ascii_case(row)) else {
                *out = 0;
                return false;
            };
            match cells.iter().find(|(c, _)| c.eq_ignore_ascii_case(column)) {
                Some((_, v)) if !v.is_empty() => {
                    *out = v.parse().unwrap_or(0);
                    true
                }
                _ => {
                    *out = 0;
                    false
                }
            }
        }
        fn float(&self, row: &str, column: &str, out: &mut f32) -> bool {
            let mut v = 0;
            let found = self.int(row, column, &mut v);
            *out = v as f32;
            found
        }
    }

    fn rows() -> Rows {
        Rows(vec![
            ("Action239", vec![("Language0", "68"), ("ICPC", "1"), ("ICPCGUI", "0")]),
            ("Action240", vec![("Language0", "56"), ("Disabled", "1"), ("ICPC", "1")]),
            ("Action241", vec![("Language0", "87"), ("ICPC", "1"), ("EventType", "1"), ("Repeatable", "1"), ("RepeatWait", "300"), ("RepeatRate", "40")]),
            ("Action280A", vec![("Language0", "73"), ("ICPC", "1"), ("Scale", "1"), ("ScaleMag", "2"), ("ScaleExp", "3")]),
            ("Action280B", vec![("Language0", "69")]),
            ("Action281A", vec![("Language0", "76")]),
            ("Action281B", vec![("Language0", "76")]),
        ])
    }

    #[test]
    fn the_table_and_the_ini() {
        let mut t = Table::default();
        let mut ini = IniText::new("[Keymapping]\nAction241=344\n");
        set_event_descriptions(&mut t, &rows(), &mut ini, 0);
        // 239, 241, 280 and the axes 282.. 286, whose missing rows read 0 for both halves (the
        // reader's default): described with keys 0, as the engine does.
        assert_eq!(t.events.len(), FIXED.len() + 8);
        assert_eq!(t.get(283).map(|e| (e.kind, e.code, e.code2)), Some((4, 0, 0)));
        let r = t.get(239).unwrap();
        assert_eq!((r.kind, r.device, r.code, &r.classes[..]), (1, 0, 68, &[0u32][..]));
        assert!(t.get(240).is_none(), "disabled");
        // 344 & 0xff = 88; EventType 1: kind 0; its repeat.
        let space = t.get(241).unwrap();
        assert_eq!((space.kind, space.code, space.repeat), (0, 88, Some((300, 40))));
        let axis = t.get(280).unwrap();
        assert_eq!((axis.kind, axis.code, axis.code2, axis.scale), (4, 69, 73, Some((2.0, 3.0))));
        assert!(t.get(281).is_none(), "both halves the same key");
        assert_eq!(
            ini.written,
            vec![
                ("Keymapping".into(), "Action239".into(), "68".into()),
                ("Keymapping".into(), "Action280A".into(), "73".into()),
                ("Keymapping".into(), "Action280B".into(), "69".into()),
                ("Keymapping".into(), "Action281A".into(), "76".into()),
                ("Keymapping".into(), "Action281B".into(), "76".into()),
            ]
        );
        assert_eq!(t.events_of(73, 0), vec![(280, Some('a'))]);
        assert_eq!(t.events_of(69, 0), vec![(280, Some('b'))]);
    }

    /// A language column no enabled row has a value in falls back to Language0; one that some row
    /// has is used as it is.
    #[test]
    fn the_language_column() {
        let mut t = Table::default();
        set_event_descriptions(&mut t, &rows(), &mut IniText::default(), 3);
        assert_eq!(t.get(239).map(|e| e.code), Some(68));
        let with = Rows(vec![("Action239", vec![("Language0", "68"), ("Language3", "51"), ("ICPC", "1")])]);
        let mut t = Table::default();
        set_event_descriptions(&mut t, &with, &mut IniText::default(), 3);
        assert_eq!(t.get(239).map(|e| e.code), Some(51));
    }
}
