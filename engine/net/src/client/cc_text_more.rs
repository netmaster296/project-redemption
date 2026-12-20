//! The rest of the CC message handler : the seventeen
//! kinds `cc_text` did not lift, as the same steps ([`CcStep`]), and the handler's return value for every kind.

use super::cc_text::{CcStep, Cond, FormatArg, Reg, Src, TokenText};
use super::feedback::{ClientFeedback, Kind5, Kind6};
use super::read::ClientReader;

/// The steps of a decoded message of one of this module's kinds (and the switch's default, which reads and does
/// nothing); None for `cc_text`'s own kinds.
pub fn steps(m: &ClientFeedback) -> Option<Vec<CcStep>> {
    use ClientFeedback::*;
    Some(match m {
        Nothing { .. } => Vec::new(),
        K01 { object, value } => kind_1(object.0, *value),
        K02 { object, words } => kind_2(object.0, words),
        K05(k) => kind_5(k),
        K06(k) => kind_6(k),
        K09 { objects, value, bytes, byte, last, .. } => kind_9([objects[0].0, objects[1].0], *value, *bytes, *byte, *last),
        K0a { object, byte } => kind_a(object.0, *byte),
        K0c { values, .. } => kind_c(*values),
        K0d { objects, bytes, flag, extra } => kind_d([objects[0].0, objects[1].0], *bytes, *flag, *extra),
        K0e { object, bytes } => kind_e(object.0, *bytes),
        K0f { object, words } => kind_f(object.0, words),
        K10 { objects, flag, words } => kind_10([objects[0].0, objects[1].0], *flag, words),
        K11 { objects, bytes } => kind_11([objects[0].0, objects[1].0], *bytes),
        K13 { objects, words } => kind_13([objects[0].0, objects[1].0], *words),
        K19 { object, values } => kind_19(object.0, values),
        K1a { object, values } => kind_1a(object.0, values),
        K1b { object, value } => kind_1b(object.0, *value),
        K03 { .. } | K04 { .. } | K07 { .. } | K08 { .. } | K0b(_) | K12 { .. } | K14 { .. } | K15 { .. } | K16 { .. } | K17 { .. } => return None,
    })
}

pub fn result(kind: u8) -> u32 {
    u32::from((1..=0x13).contains(&kind))
}

/// The return value when the case stops at a failing overflow test: 0, but 1 for kind 8 (
/// stores 1). Kinds 0xc, 0x14 to 0x17, 0x19, 0x1a and 0x1b have no test (a short message is read as zeros).
pub fn result_short(kind: u8) -> u32 {
    u32::from(kind == 8)
}

/// What the handler does with one message: the calls it makes, in order, and its return value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handled {
    pub steps: Vec<CcStep>,
    pub result: u32,
}

/// The whole handler for any body of a kind (the bytes after the three header bytes), one that runs past its end
/// included: the case reads as the engine does (`feedback::read`: zeros past the end, the position moving on), stops at
/// its first overflow test that finds the position beyond the size, after the calls it made before that test (kind
/// 3's main line, kinds 5 and 6's whole line, kind 0xf's spells read so far), and returns `result_short`; a case with
/// no failing test runs to its end on the zeros (kinds 0xc, 0x14 to 0x17 and 0x19 to 0x1b have no test, kind 0xd none
/// after its last BYTE, kind 0xb's sub-kind 0xde none after its DWORD). None for a string length that wraps the read
/// position.
pub fn handle(kind: u8, body: &[u8]) -> Option<Handled> {
    let mut r = ClientReader::new(body);
    let m = super::feedback::read(kind, &mut r);
    if r.wild() {
        return None;
    }
    let steps = super::cc_text::steps(&m)?;
    let reads = r.reads();
    let position = |k: usize| reads.get(k).map_or(r.position(), |read| read.at);
    for (k, before) in tests(&m, reads.len(), &steps) {
        if position(k) > r.size() {
            return Some(Handled { steps: steps[..before].to_vec(), result: result_short(kind) });
        }
    }
    Some(Handled { steps, result: result(kind) })
}

fn tests(m: &ClientFeedback, reads: usize, steps: &[CcStep]) -> Vec<(usize, usize)> {
    use ClientFeedback::*;
    let all = steps.len();
    match m {
        K01 { .. } | K0a { .. } => vec![(2, 0)],
        K02 { words, .. } => {
            // The id, then each BOOL and present WORD is followed by a test; one more after the loop.
            let mut out = Vec::new();
            let mut k = 1;
            for w in words {
                k += 1;
                out.push((k, 0));
                if w.is_some() {
                    k += 1;
                    out.push((k, 0));
                }
            }
            out.push((k, 0));
            out
        }
        K03 { words, log, .. } => {
            // A test after each BOOL (none after a WORD) and one after the loop; the main line is shown before the
            // debug BOOL and its string, each followed by a test.
            let mut out = Vec::new();
            let mut k = 2;
            for w in words {
                k += 1;
                out.push((k, 0));
                if w.is_some() {
                    k += 1;
                }
            }
            out.push((k, 0));
            let main = if log.is_some() { all - 2 } else { all };
            k += 1;
            out.push((k, main));
            if log.is_some() {
                out.push((k + 1, main));
            }
            out
        }
        K04 { .. } => vec![(3, 0)],
        K05(k5) => {
            let extra = usize::from(k5.extra_a.is_some()) + usize::from(k5.extra_b.is_some());
            let mut out = vec![(2, 0), (11, 0), (11 + extra, 0), (12 + extra, all)];
            if k5.text.is_some() {
                out.push((13 + extra, all));
            }
            out
        }
        K06(k6) => {
            let extra = usize::from(k6.extra_a.is_some()) + usize::from(k6.extra_b.is_some());
            let mut out = vec![(10, 0), (10 + extra, 0), (11 + extra, all)];
            if k6.text.is_some() {
                out.push((12 + extra, all));
            }
            out
        }
        K07 { .. } => vec![(7, 0)],
        K08 { .. } | K12 { .. } => vec![(reads, 0)],
        K09 { .. } => vec![(9, 0)],
        K0b(f) => {
            let mut out = vec![(1, 0)];
            if super::cc_text::feedback_data(f).is_some() && f.sub != 0xde {
                out.push((reads, 0));
            }
            out
        }
        K0d { .. } => vec![(6, 0), (7, 0)],
        K0e { .. } => vec![(3, 0)],
        K0f { words, .. } => {
            // The name and the line's head (8 steps), then a test after each WORD, before its spell's pieces.
            let mut out = vec![(2, 0)];
            for i in 0..words.len() {
                out.push((3 + i, 8 + (2 * i).saturating_sub(1)));
            }
            out
        }
        K10 { .. } => vec![(13, 0)],
        K11 { .. } | K13 { .. } => vec![(5, 0)],
        Nothing { .. } | K0c { .. } | K14 { .. } | K15 { .. } | K16 { .. } | K17 { .. } | K19 { .. } | K1a { .. } | K1b { .. } => Vec::new(),
    }
}

/// Kind 0x12's closing phrase table, as kind 0x19 has it at (index `selector - 1`, 19 entries; 0 for a
/// selector outside it or on an entry that jumps to the end).
pub fn k19_phrase(selector: u32) -> u32 {
    const TABLE: [u32; 19] = [0xa42f, 0xa433, 0xa434, 0xa430, 0xa435, 0xa436, 0xa431, 0xa438, 0xa432, 0xa437, 0, 0, 0, 0xbc32, 0xbd9d, 0xa42f, 0, 0x1bc7e, 0x1e582];
    TABLE.get(selector.wrapping_sub(1) as usize).copied().unwrap_or(0)
}

// --- the C-string helpers the steps need ------------------------------------------------------------------------------

/// A CExoString's C string: up to the first NUL.
pub fn c_str(text: &str) -> &str {
    text.split('\0').next().unwrap_or("")
}

/// : the C string's length (the game's text is a byte per character).
pub fn c_len(text: &str) -> usize {
    c_str(text).chars().count()
}

/// A value [`format`] substitutes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatValue {
    Text(String),
    Int(i32),
}

/// What `CExoString::Format` makes of the formats these cases use: `%s` and `%d` in order
/// `%%` as `%`.
pub fn format(text: &str, args: &[FormatValue]) -> String {
    let mut out = String::new();
    let mut next = args.iter();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('s') | Some('d') => match next.next() {
                Some(FormatValue::Text(t)) => out.push_str(t),
                Some(FormatValue::Int(n)) => out.push_str(&n.to_string()),
                None => {}
            },
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

// --- the builder ----------------------------------------------------------------------------------------------------

#[derive(Default)]
struct B(Vec<CcStep>);

impl B {
    fn token(&mut self, slot: u32, text: TokenText) {
        self.0.push(CcStep::Token { slot, text });
    }

    /// Token `slot` is `CExoString(int)` of the value.
    fn number(&mut self, slot: u32, v: i32) {
        self.token(slot, TokenText::Number(v));
    }

    fn set(&mut self, dst: Reg, src: Src) {
        self.0.push(CcStep::Set { dst, src });
    }

    fn add(&mut self, dst: Reg, src: Src) {
        self.0.push(CcStep::Add { dst, src });
    }

    fn prepend(&mut self, dst: Reg, src: Src) {
        self.0.push(CcStep::Prepend { dst, src });
    }

    /// `GetInGameGui->`: the combat buffer.
    fn show(&mut self, channel: u32, flag: u32) {
        self.0.push(CcStep::Show { channel, flag });
    }

    /// `GetInGameGui->AppendToMsgBuffer(message, channel, flag)`: the feedback buffer.
    fn append(&mut self, channel: u32, flag: u32) {
        self.0.push(CcStep::Append { channel, flag });
    }

    fn format_text(&mut self, dst: Reg, text: &'static str, args: Vec<FormatArg>) {
        self.0.push(CcStep::FormatText { dst, text, args });
    }

    fn branch(&mut self, cond: Cond, then: B, otherwise: B) {
        self.0.push(CcStep::If { cond, then: then.0.len(), otherwise: otherwise.0.len() });
        self.0.extend(then.0);
        self.0.extend(otherwise.0);
    }

    fn when(&mut self, cond: Cond, then: B) {
        self.branch(cond, then, B::default());
    }

    /// `GetProperty0x4->` with its answer dropped: the name, or the register as it was.
    fn name_into(&mut self, id: u32, into: Reg) {
        self.when(Cond::NameFound { id, into }, B::default());
    }

    fn names_second_first(&mut self, [a, b]: [u32; 2], first: u32, second: u32) {
        let mut found = B::default();
        found.token(first, TokenText::ObjectName(a));
        found.token(second, TokenText::Reg(Reg::Name));
        let mut missing = B::default();
        missing.set(Reg::Name, Src::Gui(super::cc_text::UNKNOWN_OBJECT_GUI));
        missing.token(first, TokenText::ObjectName(a));
        missing.token(second, TokenText::Reg(Reg::Name));
        self.branch(Cond::NameFound { id: b, into: Reg::Name }, found, missing);
    }

    /// `if (b < 0) { sign = "-"; b = -b; } else sign = "+"` into [`Reg::Sign`] (kinds 5, 9, 0xd and 0xe test `< 0`,
    /// kind 6 `>= 0`: the same); the magnitude.
    fn sign(&mut self, b: i32) -> i32 {
        self.set(Reg::Sign, Src::Literal(if b < 0 { "-" } else { "+" }));
        if b < 0 { b.wrapping_neg() } else { b }
    }

    /// `(GUI string + " : ") + message` (kinds 5 and 6's prefixes).
    fn prefix(&mut self, gui: Option<u32>) {
        self.prepend(Reg::Message, Src::Literal(" : "));
        if let Some(n) = gui {
            self.prepend(Reg::Message, Src::Gui(n));
        }
    }
}

// --- the cases ------------------------------------------------------------------------------------------------------

fn kind_1(object: u32, value: u32) -> Vec<CcStep> {
    let mut s = B::default();
    s.token(0, TokenText::ObjectName(object));
    s.token(1, TokenText::Gui(value));
    s.set(Reg::Message, Src::Resolved(0x579));
    s.append(0x80, 0);
    s.0
}

/// The strings of words 3 to 13 (kinds 2 and 3).
const PIECES: [(usize, u32); 11] = [(3, 0x58e), (4, 0x5a0), (5, 0x5a1), (6, 0x5a2), (7, 0x5a3), (8, 0x5a4), (9, 0x5a5), (10, 0x5a6), (11, 0x5a7), (12, 0x5a8), (13, 0xa3ae)];

fn kind_2(object: u32, words: &[Option<u16>; 15]) -> Vec<CcStep> {
    let arr: [i32; 15] = std::array::from_fn(|i| words[i].map_or(-1, i32::from));
    let mut s = B::default();
    s.token(0, TokenText::ObjectName(object));
    s.number(1, arr[14]);
    s.set(Reg::Message, Src::Resolved(0x57a));
    s.add(Reg::Message, Src::Literal(" ("));
    let mut first = true;
    if arr[0] > -1 || arr[1] > -1 || arr[2] > -1 {
        let sum = arr[..3].iter().filter(|&&w| w > -1).fold(0i32, |a, &w| a.wrapping_add(w));
        s.number(0, sum);
        s.set(Reg::Piece, Src::Resolved(0x58f));
        s.add(Reg::Message, Src::Reg(Reg::Piece));
        first = false;
    }
    for (i, strref) in PIECES {
        if arr[i] > -1 {
            s.number(0, arr[i]);
            s.set(Reg::Piece, Src::Resolved(strref));
            if !first {
                s.add(Reg::Message, Src::Literal(" "));
            }
            s.add(Reg::Message, Src::Reg(Reg::Piece));
            first = false;
        }
    }
    s.add(Reg::Message, Src::Literal(")"));
    s.show(0x80, 0);
    s.0
}

/// The b2 strings of kinds 5 and 6 (the BYTE read with 4 bits): a GUI string, or for 0x11 and 0x10 token 0 the extra
/// BYTE and string 0x58a or 0x58b; anything else leaves the local "".
fn b2_string(s: &mut B, dst: Reg, b2: u8, extra_b: Option<u8>, gui: &[(u8, u32)]) {
    if let Some(&(_, n)) = gui.iter().find(|(b, _)| *b == b2) {
        s.set(dst, Src::Gui(n));
    } else if b2 == 0x11 || b2 == 0x10 {
        s.number(0, i32::from(extra_b.unwrap_or(0)));
        s.set(dst, Src::Resolved(if b2 == 0x11 { 0x58a } else { 0x58b }));
    }
}

fn kind_5(k: &Kind5) -> Vec<CcStep> {
    let [b0, b1, b2, b3] = k.bytes;
    let (b0, b1) = (b0 as i8 as i32, i32::from(b1));
    let [f0, f1, f2, f3, _] = k.flags;
    let mut s = B::default();
    let sum = b1.wrapping_add(b0);
    let mag = s.sign(b0);
    if let Some(extra) = k.extra_a {
        let extra = i32::from(extra);
        let total = if b0 < 0 { extra.wrapping_sub(mag) } else { extra.wrapping_add(mag) };
        s.number(0, extra);
        s.set(Reg::Text1, Src::Resolved(0x589));
        s.format_text(Reg::Text1, "%s %s %d = %d", vec![FormatArg::Text(Reg::Text1), FormatArg::Text(Reg::Sign), FormatArg::Int(mag), FormatArg::Int(total)]);
    }
    b2_string(&mut s, Reg::Text2, b2, k.extra_b, &[(1, 0x55b), (2, 0x56e), (8, 0), (4, 0x55d), (3, 0x588)]);
    s.names_second_first([k.objects[0].0, k.objects[1].0], 0, 1);
    s.token(2, TokenText::Reg(Reg::Text2));
    s.number(3, b1);
    s.token(4, TokenText::Reg(Reg::Sign));
    s.number(5, mag);
    s.number(6, sum);
    s.token(7, if k.extra_a.is_some() { TokenText::Reg(Reg::Text1) } else { TokenText::Empty });
    s.set(Reg::Message, Src::Resolved(0x57c));
    if f3 == 1 {
        s.prefix(Some(0));
    }
    if f1 == 1 {
        s.prefix(Some(0x56f));
    }
    if b3 != 0 {
        s.prefix(b3_gui(b3));
    }
    if f2 == 1 {
        s.prefix(Some(0));
    }
    if f0 == 1 {
        s.prefix(Some(0));
    }
    s.0
}

/// The GUI string of kinds 5 and 6's b3 prefix (2 0xb2, 3 0xa7, 5 0xa0, 6 0xb4; any other value leaves it "").
fn b3_gui(b3: u8) -> Option<u32> {
    match b3 {
        2 => Some(0xb2),
        3 => Some(0xa7),
        5 => Some(0xa0),
        6 => Some(0xb4),
        _ => None,
    }
}

/// : two ids, a signed BYTE b0, BYTEs b1 and b2, a WORD (a feat), a BYTE b3, three BOOLs f0..f2 (a test), a
/// BYTE when f2 is 1, a BYTE when b2 is 0x10 or 0x11 (a test), then the trailing BOOL and string (tests). The feat's
/// GUI name is fetched only for a feat that is not 0 and that GetFeat answers. The message (string 0x57d and its
/// prefixes) is built and **never shown**.
fn kind_6(k: &Kind6) -> Vec<CcStep> {
    let [b0, b1, b2] = k.bytes;
    let (b0, b1) = (b0 as i8 as i32, i32::from(b1));
    let [f0, f1, _] = k.flags;
    let mut s = B::default();
    let sum = b1.wrapping_add(b0);
    let mag = s.sign(b0);
    if let Some(extra) = k.extra_a {
        let extra = i32::from(extra);
        s.number(0, extra);
        s.set(Reg::Text1, Src::Resolved(0x589));
        s.format_text(Reg::Text1, "%s %s %d = %d", vec![FormatArg::Text(Reg::Text1), FormatArg::Text(Reg::Sign), FormatArg::Int(mag), FormatArg::Int(mag.wrapping_add(extra))]);
    }
    if k.word != 0 {
        let mut found = B::default();
        found.set(Reg::Text2, Src::FeatName(k.word));
        s.when(Cond::FeatFound(k.word), found);
    }
    b2_string(&mut s, Reg::Text3, b2, k.extra_b, &[(1, 0x55b), (2, 0x56e), (8, 0), (4, 0x55d), (5, 0x585), (6, 0x586)]);
    s.names_second_first([k.objects[0].0, k.objects[1].0], 0, 2);
    s.token(1, TokenText::Reg(Reg::Text2));
    s.token(3, TokenText::Reg(Reg::Text3));
    s.number(4, b1);
    s.token(5, TokenText::Reg(Reg::Sign));
    s.number(6, mag);
    s.number(7, sum);
    s.token(8, if k.extra_a.is_some() { TokenText::Reg(Reg::Text1) } else { TokenText::Empty });
    s.set(Reg::Message, Src::Resolved(0x57d));
    if f1 != 0 {
        s.prefix(Some(0x56f));
    }
    if k.byte != 0 && k.byte != 1 {
        s.prefix(b3_gui(k.byte));
    }
    if f0 == 1 {
        s.prefix(Some(0));
    }
    s.0
}

fn kind_9([a, b]: [u32; 2], v: u32, bytes: [u8; 3], b3: u8, last: u32) -> Vec<CcStep> {
    let (b0, b1, b2) = (i32::from(bytes[0]), bytes[1] as i8 as i32, i32::from(bytes[2]));
    let mut s = B::default();
    s.set(Reg::Text2, Src::Gui(v));
    s.set(Reg::Text3, Src::Gui(last));
    if b3 != 5 {
        match b3 {
            0 | 2 | 3 => s.set(Reg::Text1, Src::Gui(0x571)),
            1 | 4 => s.set(Reg::Text1, Src::Gui(0x570)),
            _ => {}
        }
        let sum = b0.wrapping_add(b1);
        let mag = s.sign(b1);
        s.token(0, TokenText::ObjectName(a));
        s.token(1, TokenText::Reg(Reg::Text1));
        s.token(2, TokenText::Reg(Reg::Text2));
        s.number(3, sum);
        s.number(4, b0);
        s.token(5, TokenText::Reg(Reg::Sign));
        s.token(6, TokenText::Reg(Reg::Text3));
        s.number(7, mag);
        s.number(8, b2);
        s.set(Reg::Message, Src::Resolved(0x580));
        s.append(0x80, 0);
    }
    let skill = v == 0x149 || (0x5f9..=0x5fb).contains(&v);
    let mut over = B::default();
    let floaty = |s: &mut B, result: Reg| {
        s.format_text(Reg::Message, "%s *%s*", vec![FormatArg::Text(Reg::Text2), FormatArg::Text(result)]);
        let mut short = B::default();
        short.format_text(Reg::Message, "*%s*", vec![FormatArg::Text(result)]);
        s.when(Cond::LongerThan { reg: Reg::Message, len: 0x14 }, short);
        s.0.push(CcStep::FeedbackInfo { id: b, reg: Reg::Message });
    };
    match b3 {
        0 if skill => floaty(&mut over, Reg::Text1),
        1 if v == 0x5f9 || v == 0x5fb => floaty(&mut over, Reg::Text1),
        3 if skill => {
            over.set(Reg::Text4, Src::Gui(0x5ef));
            floaty(&mut over, Reg::Text4);
        }
        5 if v == 0x149 => {
            over.set(Reg::Text4, Src::Gui(0x55a));
            floaty(&mut over, Reg::Text4);
        }
        _ => {}
    }
    s.when(Cond::ObjectFound(b), over);
    s.0
}

/// : an id and a BYTE, the overflow test. Token 0 the name; BYTE 1 shows string 0x96c6 alone (to the combat
/// buffer) and ends the case; otherwise token 1 is the GUI string 0x571 (BYTE 0) or 0x578 (any other: the test of the
/// last arm, 0x96c7, is on a constant and never reached) and string 0x96c5 is shown.
fn kind_a(object: u32, byte: u8) -> Vec<CcStep> {
    let mut s = B::default();
    s.token(0, TokenText::ObjectName(object));
    if byte == 1 {
        s.set(Reg::Message, Src::Resolved(0x96c6));
        s.show(0x80, 0);
        return s.0;
    }
    s.token(1, TokenText::Gui(if byte == 0 { 0x571 } else { 0x578 }));
    s.set(Reg::Message, Src::Resolved(0x96c5));
    s.show(0x80, 0);
    s.0
}

/// : a string (read and dropped), three DWORDs a, b, c (c read and not used); no overflow test. Nothing unless
/// b is not 0: Format(" %d (%d + %d " or " %d (%d - %d ": b, a and |b - a|), then the message is the talk table's
/// raw text 0xa416, that, the raw text 0xa418 and ")", to the combat buffer.
fn kind_c(v: [u32; 3]) -> Vec<CcStep> {
    let (a, b) = (v[0] as i32, v[1] as i32);
    let mut s = B::default();
    if b == 0 {
        return s.0;
    }
    let diff = b.wrapping_sub(a);
    s.0.push(if diff >= 0 {
        CcStep::Format { dst: Reg::Format, text: " %d (%d + %d ", args: [b, a, diff], count: 3 }
    } else {
        // is the CRT's abs.
        CcStep::Format { dst: Reg::Format, text: " %d (%d - %d ", args: [b, a, diff.wrapping_neg()], count: 3 }
    });
    s.set(Reg::Message, Src::Tlk(0xa416));
    s.add(Reg::Message, Src::Reg(Reg::Format));
    s.add(Reg::Message, Src::Tlk(0xa418));
    s.add(Reg::Message, Src::Literal(")"));
    s.show(0x80, 0);
    s.0
}

fn kind_d(objects: [u32; 2], bytes: [u8; 3], flag: u8, extra: Option<u8>) -> Vec<CcStep> {
    let (b0, b1, b2) = (bytes[0] as i8 as i32, i32::from(bytes[1]), bytes[2]);
    let mut s = B::default();
    match b2 {
        1 => s.set(Reg::Text1, Src::Gui(0x55b)),
        2 => s.set(Reg::Text1, Src::Gui(0x56e)),
        4 => s.set(Reg::Text1, Src::Gui(0x55d)),
        0x11 | 0x10 => {
            s.number(0, i32::from(extra.unwrap_or(0)));
            s.set(Reg::Text1, Src::Resolved(if b2 == 0x11 { 0x58a } else { 0x58b }));
        }
        _ => {}
    }
    let sum = b1.wrapping_add(b0);
    let mag = s.sign(b0);
    s.names_second_first(objects, 0, 2);
    s.token(1, TokenText::Gui(if flag == 1 { 0x582 } else { 0x583 }));
    s.token(3, TokenText::Reg(Reg::Text1));
    s.number(4, b1);
    s.token(5, TokenText::Reg(Reg::Sign));
    s.number(6, mag);
    s.number(7, sum);
    s.token(8, TokenText::Empty);
    s.set(Reg::Message, Src::Resolved(0x57d));
    s.show(0x80, 0);
    s.0
}

/// : an id, a BYTE a and a signed BYTE b, the overflow test. Token 0 the name, 1 and 5 a + b, 2 a, 3 the
/// sign of b and 4 |b|; string 0x584 to the combat buffer.
fn kind_e(object: u32, bytes: [u8; 2]) -> Vec<CcStep> {
    let (a, b) = (i32::from(bytes[0]), bytes[1] as i8 as i32);
    let mut s = B::default();
    let sum = a.wrapping_add(b);
    let mag = s.sign(b);
    s.token(0, TokenText::ObjectName(object));
    s.number(1, sum);
    s.number(2, a);
    s.token(3, TokenText::Reg(Reg::Sign));
    s.number(4, mag);
    s.number(5, sum);
    s.set(Reg::Message, Src::Resolved(0x584));
    s.show(0x80, 0);
    s.0
}

fn kind_f(object: u32, words: &[u16]) -> Vec<CcStep> {
    let mut s = B::default();
    let mut found = B::default();
    found.token(0, TokenText::Reg(Reg::Name));
    let mut missing = B::default();
    missing.set(Reg::Name, Src::Gui(super::cc_text::UNKNOWN_OBJECT_GUI));
    missing.token(0, TokenText::Reg(Reg::Name));
    s.branch(Cond::NameFound { id: object, into: Reg::Name }, found, missing);
    s.set(Reg::Message, Src::Resolved(0));
    s.add(Reg::Message, Src::Literal(" : "));
    s.add(Reg::Message, Src::Reg(Reg::Name));
    s.add(Reg::Message, Src::Literal(" : "));
    for (i, &w) in words.iter().enumerate() {
        if i > 0 {
            s.add(Reg::Message, Src::Literal(", "));
        }
        s.add(Reg::Message, Src::Spell(u32::from(w)));
    }
    s.show(0x80, 0);
    s.0
}

/// A WORD as the case's `movsx` reads it.
fn signed(w: u16) -> i32 {
    w as i16 as i32
}

fn kind_10(objects: [u32; 2], flag: u8, words: &[u16; 10]) -> Vec<CcStep> {
    let w = |i: usize| signed(words[i]);
    let mut s = B::default();
    s.name_into(objects[0], Reg::NameA);
    s.name_into(objects[1], Reg::NameB);
    if flag == 0 {
        return s.0;
    }
    let sum1 = [0, 2, 4, 6, 7, 8, 9].iter().fold(0i32, |a, &i| a.wrapping_add(w(i))) as i16 as i32;
    let sum2 = [1, 3, 5].iter().fold(0i32, |a, &i| a.wrapping_add(w(i))) as i16 as i32;
    s.token(0, TokenText::Reg(Reg::NameA));
    s.token(1, TokenText::Reg(Reg::NameB));
    s.number(2, sum1);
    s.number(3, sum2);
    s.set(Reg::Message, Src::Resolved(0x9487));
    s.append(0x80, 1);
    s.token(0, TokenText::Reg(Reg::NameA));
    s.number(1, sum1);
    s.number(2, w(0));
    s.number(3, w(2));
    s.set(Reg::Message, Src::Resolved(0xa48b));
    for (i, strref) in [(4, 0xa48d), (6, 0xa48e), (7, 0xa48f), (8, 0xa490), (9, 0xa491)] {
        if w(i) != 0 {
            s.number(0, w(i));
            s.add(Reg::Message, Src::Literal(" + "));
            s.add(Reg::Message, Src::Resolved(strref));
        }
    }
    s.append(0x80, 0);
    s.token(0, TokenText::Reg(Reg::NameB));
    s.number(1, sum2);
    s.number(2, w(1));
    s.number(3, w(3));
    s.set(Reg::Message, Src::Resolved(0xa48a));
    if w(4) != 0 {
        s.number(0, w(5));
        s.add(Reg::Message, Src::Literal(" + "));
        s.add(Reg::Message, Src::Resolved(0xa48d));
    }
    s.append(0x80, 0);
    s.0
}

/// : two ids and three BYTEs, the overflow test. Tokens: 0 the second's name, 1 and 2 the first two BYTEs, 3
/// the first's name, 4 the third BYTE; string 0xa423 to the combat buffer.
fn kind_11(objects: [u32; 2], bytes: [u8; 3]) -> Vec<CcStep> {
    let mut s = B::default();
    s.token(0, TokenText::ObjectName(objects[1]));
    s.number(1, i32::from(bytes[0]));
    s.number(2, i32::from(bytes[1]));
    s.token(3, TokenText::ObjectName(objects[0]));
    s.number(4, i32::from(bytes[2]));
    s.set(Reg::Message, Src::Resolved(0xa423));
    s.show(0x80, 0);
    s.0
}

fn kind_13(objects: [u32; 2], words: [u16; 3]) -> Vec<CcStep> {
    let w = |i: usize| signed(words[i]);
    let sum = w(0).wrapping_add(w(1)) as i16 as i32;
    let mut s = B::default();
    s.name_into(objects[0], Reg::NameA);
    s.name_into(objects[1], Reg::NameB);
    s.token(0, TokenText::Reg(Reg::NameA));
    s.token(1, TokenText::Reg(Reg::NameB));
    s.number(2, sum);
    s.number(3, w(2));
    s.set(Reg::Message, Src::Resolved(0xa494));
    s.append(0x80, 1);
    s.token(0, TokenText::Reg(Reg::NameA));
    s.number(1, sum);
    s.number(2, w(0));
    s.number(3, w(1));
    s.set(Reg::Message, Src::Resolved(0xa48b));
    s.append(0x80, 0);
    s.0
}

fn kind_19(object: u32, v: &[u32; 9]) -> Vec<CcStep> {
    let mut s = B::default();
    if v[8] == u32::MAX || v[8] == 1 {
        return s.0;
    }
    s.set(Reg::Text1, Src::Resolved(0xa4ad));
    s.token(0, TokenText::ObjectName(object));
    let message = if v[8] == 2 { 0xa4b0 } else { 0xa4ae };
    if v[1] != 0 {
        s.token(1, TokenText::Resolved(k19_phrase(v[1])));
    }
    s.set(Reg::Message, Src::Reg(Reg::Text1));
    s.add(Reg::Message, Src::Resolved(message));
    s.show(0x80, 0);
    s.0
}

fn kind_1a(object: u32, v: &[u32; 17]) -> Vec<CcStep> {
    let mut s = B::default();
    if v[2] == 0 {
        return s.0;
    }
    // : when value is not 0, token 0 is the value and the line gets the string.
    let helper = |s: &mut B, value: u32, strref: u32| {
        if value != 0 {
            s.number(0, value as i32);
            s.add(Reg::Text1, Src::Resolved(strref));
        }
    };
    helper(&mut s, v[3], 0xa54c);
    for (count, feat) in [(4, 5), (13, 14), (15, 16)] {
        if v[count] != 0 {
            s.token(0, TokenText::FeatText(v[feat] as u16));
            s.number(1, v[count] as i32);
            s.add(Reg::Text1, Src::Resolved(0xa54e));
        }
    }
    for (count, spell) in [(9, 10), (11, 12)] {
        if v[count] != 0 {
            s.token(0, TokenText::SpellText(v[spell]));
            s.number(1, v[count] as i32);
            s.add(Reg::Text1, Src::Resolved(0xa54e));
        }
    }
    helper(&mut s, v[6], 0xa5b3);
    helper(&mut s, v[7], 0xa5b4);
    helper(&mut s, v[8], 0xa67c);
    s.token(0, TokenText::ObjectName(object));
    s.number(1, v[2] as i32);
    s.token(2, TokenText::Reg(Reg::Text1));
    s.number(3, v[1] as i32);
    s.set(Reg::Message, Src::Resolved(0xa5b1));
    s.show(0x80, 0);
    s.0
}

/// : an id and a DWORD; no overflow test. Token 0 the name, token 1 the talk table's raw text of the DWORD
/// string 0xbb01 to the combat buffer.
fn kind_1b(object: u32, value: u32) -> Vec<CcStep> {
    let mut s = B::default();
    s.token(0, TokenText::ObjectName(object));
    s.token(1, TokenText::Tlk(value));
    s.set(Reg::Message, Src::Resolved(0xbb01));
    s.show(0x80, 0);
    s.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cc_text::{MessageLog, Strings, apply};
    use crate::client::feedback::decode;
    use crate::ids::ClientId;

    fn body(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    struct Names;
    impl Strings for Names {
        fn strref(&self, n: u32) -> String {
            format!("[{n:x}:<CUSTOM0>,<CUSTOM1>,<CUSTOM2>]")
        }
        fn gui(&self, n: u32) -> String {
            format!("g{n:x}")
        }
        fn object_name(&self, id: u32) -> Option<String> {
            (id < 0x100).then(|| format!("n{id:x}"))
        }
        fn tlk(&self, n: u32) -> String {
            format!("t{n:x}")
        }
        fn object_known(&self, id: u32) -> bool {
            id < 0x100
        }
    }

    #[test]
    fn a_body_that_runs_short_stops_at_the_first_failing_test_after_the_calls_before_it() {
        // Kind 1 without its DWORD: the test after the reads fails, nothing is called, 0.
        assert_eq!(handle(1, &body(&[7])), Some(Handled { steps: vec![], result: 0 }));
        // Kind 8 returns 1 there.
        assert_eq!(handle(8, &body(&[7])).unwrap().result, 1);
        // Kind 0xc has no test: its last DWORD missing is 0 and the line is shown; the whole body gives the same.
        let mut b = body(&[1]);
        b.push(b'x');
        b.extend(body(&[10, 3]));
        let short = handle(0xc, &b).unwrap();
        assert_eq!(short.result, 1);
        assert_eq!(short.steps, steps(&decode(0xc, &[b.clone(), body(&[0])].concat()).unwrap().message).unwrap());
        // Kind 0xf with two spells and the second WORD cut: the name, the line's head and the first spell's name.
        let mut b = body(&[0x10]);
        b.push(2);
        b.extend(5u16.to_le_bytes());
        b.push(6);
        let h = handle(0xf, &b).unwrap();
        assert_eq!(h.result, 0);
        assert_eq!(h.steps.len(), 9);
        assert_eq!(h.steps[8], CcStep::Add { dst: Reg::Message, src: Src::Spell(5) });
        // Kind 5 cut at its trailing BOOL: every token set (nothing is shown anyway), 0.
        let mut b = body(&[1, 2]);
        b.extend([3, 4, 0, 0]);
        b.extend([0u8; 20]);
        let h = handle(5, &b).unwrap();
        assert_eq!((h.steps.len(), h.result), (steps(&decode(5, &[b.clone(), vec![0; 4]].concat()).unwrap().message).unwrap().len(), 0));
        assert!(!h.steps.is_empty());
        // Kind 3 cut at its debug BOOL: the main line is shown first.
        let mut b = body(&[0x10, 0x20]);
        b.extend([0u8; 60]);
        let h = handle(3, &b).unwrap();
        assert_eq!(h.result, 0);
        assert!(matches!(h.steps.last(), Some(CcStep::Show { .. })));
        // A string length that wraps the position: the engine would read outside the message.
        assert_eq!(handle(0xc, &body(&[u32::MAX])), None);
    }

    #[test]
    fn the_phrase_table_of_kind_19_is_kind_12_s_without_the_flag() {
        assert_eq!(k19_phrase(1), 0xa42f);
        assert_eq!(k19_phrase(2), 0xa433);
        assert_eq!(k19_phrase(10), 0xa437);
        assert_eq!(k19_phrase(11), 0);
        assert_eq!(k19_phrase(14), 0xbc32);
        assert_eq!(k19_phrase(15), 0xbd9d);
        assert_eq!(k19_phrase(16), 0xa42f);
        assert_eq!(k19_phrase(17), 0);
        assert_eq!(k19_phrase(19), 0x1e582);
        for none in [0, 20, 0x100, u32::MAX] {
            assert_eq!(k19_phrase(none), 0);
        }
    }

    #[test]
    fn the_return_values_follow_the_exits() {
        for kind in 1..=0x13 {
            assert_eq!(result(kind), 1);
        }
        for kind in [0, 0x14, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0xff] {
            assert_eq!(result(kind), 0, "kind {kind:#x}");
        }
        assert_eq!(result_short(8), 1);
        assert_eq!(result_short(3), 0);
    }

    #[test]
    fn format_fills_strings_and_numbers_in_order() {
        let args = [FormatValue::Text("a".into()), FormatValue::Text("-".into()), FormatValue::Int(3), FormatValue::Int(-4)];
        assert_eq!(format("%s %s %d = %d", &args), "a - 3 = -4");
        assert_eq!(format("*%s*", &args[..1]), "*a*");
        assert_eq!(format("100%%", &[]), "100%");
        assert_eq!(c_len("abc\0def"), 3);
    }

    #[test]
    fn kind_1_goes_to_the_feedback_buffer() {
        let d = decode(1, &body(&[7, 0x123])).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert!(log.lines.is_empty());
        assert_eq!(log.appended, vec![(0x80, "[579:n7,g123,<CUSTOM2>]".to_string(), 0)]);
        assert_eq!(log.gui.message_buffer_size(), 1);
        assert!(log.gui.combat_buffer().is_empty());
    }

    #[test]
    fn kinds_5_and_6_set_their_tokens_and_show_nothing() {
        // Kind 5: two ids, b0 -3, b1 4, b2 0x11, b3 2, five flags (f4 1), the extra BYTEs 9 and 6, no string.
        let mut b = body(&[1, 2]);
        b.extend([(-3i8) as u8, 4, 0x11, 2]);
        for f in [1u32, 1, 0, 1, 1] {
            b.extend(f.to_le_bytes());
        }
        b.extend([9, 6]);
        b.extend(0u32.to_le_bytes());
        let d = decode(5, &b).unwrap();
        assert_eq!(d.consumed as usize, b.len());
        let s = steps(&d.message).unwrap();
        assert!(!s.iter().any(|x| matches!(x, CcStep::Show { .. } | CcStep::Append { .. })));
        // The sign, then the extra BYTE in token 0 and string 0x589 formatted with 9 - 3.
        assert_eq!(s[0], CcStep::Set { dst: Reg::Sign, src: Src::Literal("-") });
        assert_eq!(s[1], CcStep::Token { slot: 0, text: TokenText::Number(9) });
        assert!(s.contains(&CcStep::FormatText {
            dst: Reg::Text1,
            text: "%s %s %d = %d",
            args: vec![FormatArg::Text(Reg::Text1), FormatArg::Text(Reg::Sign), FormatArg::Int(3), FormatArg::Int(6)]
        }));
        // b2 0x11: the second extra BYTE in token 0 and string 0x58a.
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Number(6) }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Text2, src: Src::Resolved(0x58a) }));
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert!(log.lines.is_empty() && log.appended.is_empty());
        // Kind 6 with a feat the rules answer: its GUI name is token 1 (FeatFound is false in Names: none).
        let mut b = body(&[1, 2]);
        b.extend([5, 1, 2]);
        b.extend(7u16.to_le_bytes());
        b.push(3);
        for f in [0u32, 1, 0] {
            b.extend(f.to_le_bytes());
        }
        b.extend(0u32.to_le_bytes());
        let d = decode(6, &b).unwrap();
        let s = steps(&d.message).unwrap();
        assert!(s.contains(&CcStep::If { cond: Cond::FeatFound(7), then: 1, otherwise: 0 }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Text3, src: Src::Gui(0x56e) }));
    }

    #[test]
    fn kind_9_shows_the_check_and_puts_the_result_over_the_object() {
        // Two ids, the skill 0x149, b0 5, b1 -2, b2 7, a BOOL, b3 1 (0x570), the last GUI string 0x22.
        let mut b = body(&[0x10, 0x20, 0x149]);
        b.extend([5, (-2i8) as u8, 7]);
        b.extend(1u32.to_le_bytes());
        b.push(1);
        b.extend(0x22u32.to_le_bytes());
        let d = decode(9, &b).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        // Token 0 the name, token 1 0x570, token 2 the skill: "[580:n10,g570,g149]".
        assert_eq!(log.appended, vec![(0x80, "[580:n10,g570,g149]".to_string(), 0)]);
        // b3 1 shows the result over the object only for the skills 0x5f9 and 0x5fb.
        assert!(log.floaty.is_empty());
        // b3 0, a short result: "g149 *g571*" is 11 bytes.
        b[19] = 0;
        let d = decode(9, &b).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.floaty, vec![(0x20, "g149 *g571*".to_string())]);
        // b3 5: no line, and the result 0x55a over the object.
        b[19] = 5;
        let d = decode(9, &b).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert!(log.appended.is_empty());
        assert_eq!(log.floaty, vec![(0x20, "g149 *g55a*".to_string())]);
        // An object the client does not have: nothing over it.
        let m = ClientFeedback::K09 { objects: [ClientId(0x10), ClientId(0x200)], value: 0x149, bytes: [0; 3], flag: 0, byte: 5, last: 0 };
        let mut log = MessageLog::new(Names);
        apply(&mut log, &m).unwrap();
        assert!(log.floaty.is_empty());
    }

    #[test]
    fn kind_10_tests_word_4_and_adds_word_5_on_the_last_line() {
        let mut b = body(&[1, 2, 1]);
        for w in [1u16, 2, 3, 4, 5, 6, 0, 0, 0, 0xffff] {
            b.extend(w.to_le_bytes());
        }
        let d = decode(0x10, &b).unwrap();
        let s = steps(&d.message).unwrap();
        let appends = s.iter().filter(|x| matches!(x, CcStep::Append { .. })).count();
        assert_eq!(appends, 3);
        // sum1 = 1 + 3 + 5 + 0 + 0 + 0 - 1 = 8, sum2 = 2 + 4 + 6 = 12.
        assert!(s.contains(&CcStep::Token { slot: 2, text: TokenText::Number(8) }));
        assert!(s.contains(&CcStep::Token { slot: 3, text: TokenText::Number(12) }));
        // The last line: word 5 (6) in token 0 and string 0xa48d, because word 4 is not 0.
        let n = s.len();
        assert_eq!(s[n - 4], CcStep::Token { slot: 0, text: TokenText::Number(6) });
        assert_eq!(s[n - 2], CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa48d) });
        // The BOOL 0: only the two lookups.
        let mut b = body(&[1, 2, 0]);
        b.extend([0u8; 20]);
        let s = steps(&decode(0x10, &b).unwrap().message).unwrap();
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn kind_19_resolves_its_first_string_before_the_name() {
        let d = decode(0x19, &body(&[0x10, 0, 2, 0, 0, 0, 0, 0, 0, 2])).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Set { dst: Reg::Text1, src: Src::Resolved(0xa4ad) });
        assert_eq!(s[1], CcStep::Token { slot: 0, text: TokenText::ObjectName(0x10) });
        assert_eq!(s[2], CcStep::Token { slot: 1, text: TokenText::Resolved(0xa433) });
        assert_eq!(s[4], CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa4b0) });
        for gate in [1, u32::MAX] {
            let d = decode(0x19, &body(&[0x10, 0, 2, 0, 0, 0, 0, 0, 0, gate])).unwrap();
            assert_eq!(steps(&d.message), Some(vec![]));
        }
    }

    #[test]
    fn kind_1a_adds_a_piece_per_count_and_kind_1b_a_raw_text() {
        let mut v = [0u32; 18];
        v[0] = 0x10;
        v[3] = 1; // v2
        v[4] = 2; // v3: 0xa54c
        v[5] = 3; // v4 with the feat v5
        v[6] = 0x1_0044; // v5: the feat's low WORD
        v[10] = 4; // v9 with the spell v10
        v[11] = 0x55;
        let d = decode(0x1a, &body(&v)).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::Number(2) });
        assert_eq!(s[1], CcStep::Add { dst: Reg::Text1, src: Src::Resolved(0xa54c) });
        assert_eq!(s[2], CcStep::Token { slot: 0, text: TokenText::FeatText(0x44) });
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::SpellText(0x55) }));
        assert_eq!(*s.last().unwrap(), CcStep::Show { channel: 0x80, flag: 0 });
        let mut log = MessageLog::new(Names);
        apply(&mut log, &decode(0x1b, &body(&[0x10, 0x99])).unwrap().message).unwrap();
        assert_eq!(log.lines, vec![(0x80, "[bb01:n10,t99,<CUSTOM2>]".to_string())]);
    }

    #[test]
    fn kind_c_and_kind_a_choose_their_strings() {
        // b - a = -7: the minus form with |b - a|.
        let mut b = body(&[1]);
        b.push(b'x');
        b.extend(body(&[10, 3, 99]));
        let s = steps(&decode(0xc, &b).unwrap().message).unwrap();
        assert_eq!(s[0], CcStep::Format { dst: Reg::Format, text: " %d (%d - %d ", args: [3, 10, 7], count: 3 });
        let mut log = MessageLog::new(Names);
        apply(&mut log, &decode(0xc, &b).unwrap().message).unwrap();
        assert_eq!(log.lines, vec![(0x80, "ta416 3 (10 - 7 ta418)".to_string())]);
        // b 0: nothing.
        let mut b = body(&[0]);
        b.extend(body(&[10, 0, 99]));
        assert_eq!(steps(&decode(0xc, &b).unwrap().message), Some(vec![]));
        // Kind 0xa: 1 shows 0x96c6 alone; 0 gives token 1 0x571, 2 and above 0x578.
        let s = |byte: u8| {
            let mut b = body(&[0x10]);
            b.push(byte);
            steps(&decode(0xa, &b).unwrap().message).unwrap()
        };
        assert_eq!(s(1)[1], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0x96c6) });
        assert_eq!(s(0)[1], CcStep::Token { slot: 1, text: TokenText::Gui(0x571) });
        assert_eq!(s(200)[1], CcStep::Token { slot: 1, text: TokenText::Gui(0x578) });
    }

    #[test]
    fn kind_2_is_kind_3_s_line_with_word_14_in_token_1() {
        let mut b = body(&[0x10]);
        for i in 0..15u16 {
            if [1, 4, 14].contains(&i) {
                b.extend(1u32.to_le_bytes());
                b.extend((i * 10).to_le_bytes());
            } else {
                b.extend(0u32.to_le_bytes());
            }
        }
        let d = decode(2, &b).unwrap();
        assert_eq!(d.consumed as usize, b.len());
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        // Token 1 is word 14 (140); the pieces: words 0..2 (10, string 0x58f), word 4 (40, string 0x5a0).
        assert_eq!(log.lines, vec![(0x80, "[57a:n10,140,<CUSTOM2>] ([58f:10,140,<CUSTOM2>] [5a0:40,140,<CUSTOM2>])".to_string())]);
    }
}
