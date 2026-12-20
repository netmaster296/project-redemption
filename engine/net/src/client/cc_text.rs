//! The CC message handler : its dispatch and the
//! cases that only build a line of text, as the steps the engine takes on the way (`CcStep`).
//!
//! Three things the earlier cases did not need: a case can branch on what the client has (a spell in the rules'
//! spell array, a name the object lookup finds): [`CcStep::If`] holds the two arms inline and [`run`] walks them
//! with the world's answer to a [`Cond`]; `CExoString::Format`
//! is [`CcStep::Format`]; and a text that does not go through a token is fetched raw from the talk table

use super::feedback::{ClientFeedback, Feedback, ItemRef};
use super::world::{Applied, FeedbackApply};
use crate::loc::LocWire;
use crate::toserver::Decline;

/// The handler's jump table: kinds 1 to 0x1b (index kind - 1) at this address.
pub const JUMP_TABLE: u32 = 0x0082_861c;
/// Where the switch ends for a kind above 0x1b (the handler returns).
pub const DEFAULT: u32 = 0x0082_858f;

/// One case of the dispatch: the kind, where it starts and how many bytes it takes up to the next case (the cases
/// are laid out in the order of the table's targets, not of the kinds; the last, kind 0x1b, ends at ).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    pub kind: u8,
    pub address: u32,
    pub size: u32,
    /// Whether this crate turns the case into steps ([`steps`]).
    pub implemented: bool,
}

const fn case(kind: u8, address: u32, size: u32, implemented: bool) -> Case {
    Case { kind, address, size, implemented }
}

/// The 27 cases in kind order.
pub const CASES: [Case; 27] = [
    case(0x01, 0x0081_649b, 491, true),
    case(0x02, 0x0081_6686, 4005, true),
    case(0x03, 0x0081_762b, 4943, true),
    case(0x04, 0x0081_c061, 888, true),
    case(0x05, 0x0081_897a, 5304, true),
    case(0x06, 0x0081_9e32, 4848, true),
    case(0x07, 0x0081_b883, 2014, true),
    case(0x08, 0x0081_c3d9, 2869, true),
    case(0x09, 0x0081_cf0e, 2465, true),
    case(0x0a, 0x0081_b122, 1008, true),
    case(0x0b, 0x0081_e622, 11913, true),
    case(0x0c, 0x0082_2c43, 735, true),
    case(0x0d, 0x0081_d8af, 2528, true),
    case(0x0e, 0x0081_e28f, 915, true),
    case(0x0f, 0x0082_14ab, 1146, true),
    case(0x10, 0x0082_1925, 3773, true),
    case(0x11, 0x0081_b512, 881, true),
    case(0x12, 0x0082_2f22, 4829, true),
    case(0x13, 0x0082_27e2, 1121, true),
    case(0x14, 0x0082_41ff, 5853, true),
    case(0x15, 0x0082_58dc, 764, true),
    case(0x16, 0x0082_5bd8, 1929, true),
    case(0x17, 0x0082_6361, 4815, true),
    case(0x18, 0x0082_7630, 5, true),
    case(0x19, 0x0082_7635, 1104, true),
    case(0x1a, 0x0082_7a85, 2444, true),
    case(0x1b, 0x0082_8411, 521, true),
];

/// The case a kind jumps to; None for kind 0 and above 0x1b (the switch's default, which reads nothing).
pub fn case_of(kind: u8) -> Option<&'static Case> {
    CASES.get((kind as usize).checked_sub(1)?)
}

/// A local string of the handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reg {
    Message,
    Line,
    Extra,
    Scratch,
    Item,
    Label,
    Format,
    Name,
    Piece,
    Log,
    Sign,
    NameA,
    NameB,
    /// More local strings of the cases `cc_text_more` lifts; each case's comment there names its ebp offset.
    Text1,
    Text2,
    Text3,
    Text4,
}

/// How many [`Reg`]s there are.
pub const REGS: usize = 17;

/// What a custom token is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenText {
    /// `CExoString::CExoString(int)` of the DWORD read as a signed int.
    Number(i32),
    /// `CClientExoApp::GetGUIString` of the GUI string number.
    Gui(u32),
    /// of a string reference (the tokens set so far substituted).
    Resolved(u32),
    /// A local string.
    Reg(Reg),
    /// An empty `CExoString`.
    Empty,
    ObjectName(u32),
    Feat(u16),
    Spell(u32),
    SpellText(u32),
    /// `CTlkTable::GetSimpleString` of a string reference: its raw text (kind 0x1b).
    Tlk(u32),
    FeatText(u16),
}

/// What a local string takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Src {
    /// of a string reference.
    Resolved(u32),
    /// `CExoString::CExoString(int)`.
    Number(i32),
    /// `CExoString::CExoString(const char *)` of a constant of the engine.
    Literal(&'static str),
    /// Another local string.
    Reg(Reg),
    /// `CClientExoApp::GetGUIString` of the GUI string number.
    Gui(u32),
    Tlk(u32),
    /// A spell's name: `GetGUIString` of the spell the case's `SpellFound` test already fetched.
    SpellName(u32),
    /// A spell's message: ( of the spell the case already
    /// fetched).
    SpellMessage(u32),
    /// `ReadCExoLocStringClient`'s result: the text of a string reference (`CTlkTable::Fetch`, empty when it finds
    /// none) or the string itself.
    Loc(LocWire),
    /// A string read from the message (`ReadCExoString`).
    Bytes(Vec<u8>),
    /// A spell's name looked up here: `GetGUIString(->)` (kind 0xf; the lookup is made, as
    /// for [`TokenText::Spell`]).
    Spell(u32),
    /// A feat's name: `GetGUIString(feat->+8)` of the feat the case's [`Cond::FeatFound`] test fetched.
    FeatName(u16),
}

/// An argument of [`CcStep::FormatText`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatArg {
    /// A `%s`: the C string of a local.
    Text(Reg),
    /// A `%d`.
    Int(i32),
}

/// What an [`CcStep::If`] asks the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    SpellFound(u32),
    SpellHasMessage(u32),
    /// The object name lookup (`GetProperty0x4->`) finds a name for the id; the name goes
    /// into the register, which is left alone when it finds none.
    NameFound { id: u32, into: Reg },
    /// `CSWRules::GetFeat(feat)` answers a feat (kind 6 tests it for null).
    FeatFound(u16),
    ObjectFound(u32),
    /// The register's C string is longer than `len` bytes (its `strlen`, 0 for a null
    /// buffer; kind 9).
    LongerThan { reg: Reg, len: u32 },
}

/// One call of the game's case, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CcStep {
    /// `CTlkTable::SetCustomToken(slot, text)`.
    Token { slot: u32, text: TokenText },
    /// `dst = src` (`CExoString::operator=`).
    Set { dst: Reg, src: Src },
    /// `dst = dst + src` (`CExoString::operator+` then `operator=`).
    Add { dst: Reg, src: Src },
    /// `dst = src + dst`.
    Prepend { dst: Reg, src: Src },
    /// `GetInGameGui->`.
    Show { channel: u32, flag: u32 },
    /// of another local string (kind 3's debug line).
    ShowReg { reg: Reg, channel: u32, flag: u32 },
    /// `CExoString::Format(&dst, text, args...)` (`vsnprintf` into the game's buffer, then
    /// `operator=`): `text` has `count` `%d`s, filled from `args`.
    Format { dst: Reg, text: &'static str, args: [i32; 3], count: u8 },
    /// The object name lookup of an id whose result the case drops (kind 8 asks after its message is built).
    NameProbe(u32),
    /// A branch on the client's state: when `cond` holds the next `then` steps run (and the `otherwise` steps after
    /// them are skipped), else those are skipped and the `otherwise` steps run. Nested arms are counted whole.
    If { cond: Cond, then: usize, otherwise: usize },
    Feedback { sub: u16, data: Option<Vec<DataSlot>> },
    Append { channel: u32, flag: u32 },
    /// `CExoString::Format(&dst, text, args...)` with `%s` and `%d` (kinds 5, 6 and 9). The arguments are read before
    /// the call, so a `%s` of `dst` itself is its text before the call.
    FormatText { dst: Reg, text: &'static str, args: Vec<FormatArg> },
    FeedbackInfo { id: u32, reg: Reg },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataSlot {
    Int { index: u32, value: i32 },
    Object { index: u32, id: u32 },
    Text { index: u32, text: DataText },
    /// The float's bits (`ReadFLOAT` returns it in st0; the setter stores it with `fstp`).
    Float { index: u32, bits: u32 },
}

/// A string of the data object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataText {
    /// `ReadCExoString`.
    Bytes(Vec<u8>),
    /// Sub-kinds 4, 0x2f, 0x32 and 0x33: the item's name: a loc string, or a class's name text (the rules'
    Item(ItemRef),
}

/// Runs a list of steps with the client's answers to its branches: every step that is not an `If` goes to `each`
/// in the game's order; an `If` is decided by `cond`, which is called once for it.
pub fn run(steps: &[CcStep], cond: &mut dyn FnMut(&Cond) -> bool, each: &mut dyn FnMut(&CcStep)) {
    let mut i = 0;
    while i < steps.len() {
        match &steps[i] {
            CcStep::If { cond: c, then, otherwise } => {
                let (then_at, else_at) = (i + 1, i + 1 + then);
                if cond(c) {
                    run(&steps[then_at..else_at], cond, each);
                } else {
                    run(&steps[else_at..else_at + otherwise], cond, each);
                }
                i = else_at + otherwise;
            }
            step => {
                each(step);
                i += 1;
            }
        }
    }
}

/// Builds the steps of a case in the game's order.
#[derive(Default)]
struct Steps(Vec<CcStep>);

impl Steps {
    fn token(&mut self, slot: u32, text: TokenText) {
        self.0.push(CcStep::Token { slot, text });
    }

    /// Token `slot` is the DWORD read as a signed int.
    fn number(&mut self, slot: u32, v: u32) {
        self.token(slot, TokenText::Number(v as i32));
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

    /// The message gets a resolved string reference.
    fn text(&mut self, strref: u32) {
        self.add(Reg::Message, Src::Resolved(strref));
    }

    /// The message gets a constant of the engine.
    fn literal(&mut self, text: &'static str) {
        self.add(Reg::Message, Src::Literal(text));
    }

    fn show(&mut self, channel: u32, flag: u32) {
        self.0.push(CcStep::Show { channel, flag });
    }
}

/// The steps of a decoded message's case (this module's kinds 3, 4, 7, 8, 0xb, 0x12 and 0x14 to 0x17, and
/// `cc_text_more`'s others); None for a message whose case is not standalone. An empty list is a case that does nothing
/// for these values (its gate is closed, or the kind reads nothing).
pub fn steps(m: &ClientFeedback) -> Option<Vec<CcStep>> {
    use TokenText::{Feat, Gui, ObjectName, Resolved, Spell, SpellText};
    let mut s = Steps::default();
    match m {
        // (888 bytes): the second id's name, the first's, and a number; string 0x57f.
        ClientFeedback::K04 { objects, value } => {
            s.token(0, ObjectName(objects[1].0));
            s.token(1, ObjectName(objects[0].0));
            s.number(2, *value);
            s.set(Reg::Message, Src::Resolved(0x57f));
            s.show(0x80, 0);
        }
        // (2,014 bytes): six bytes b0..b5 and an id. b3 and b4 are signed; each that is not 0 adds a phrase
        // to the line (token 5); b0 chooses token 1's GUI string (1, 2, 3 or an empty string); the sum
        // b2 + b3 + b4 against b5 chooses token 2; string 0x57e.
        ClientFeedback::K07 { bytes: b, object } => {
            let (b3, b4) = (b[3] as i8 as i32, b[4] as i8 as i32);
            if b4 != 0 {
                s.number(0, b4 as u32);
                s.add(Reg::Line, Src::Resolved(0xa593));
            }
            if b3 != 0 {
                s.number(0, b3 as u32);
                s.add(Reg::Line, Src::Resolved(0xa594));
            }
            s.token(0, ObjectName(object.0));
            s.token(
                1,
                match b[0] {
                    1 => Gui(0x55f),
                    2 => Gui(0x55e),
                    3 => Gui(0x560),
                    _ => TokenText::Empty,
                },
            );
            let sum = b[2] as i32 + b3 + b4;
            s.token(2, Gui(if sum >= b[5] as i32 { 0x570 } else { 0x571 }));
            s.number(3, sum as u32);
            s.number(4, b[2] as u32);
            s.token(5, TokenText::Reg(Reg::Line));
            s.number(6, b[5] as u32);
            s.set(Reg::Message, Src::Resolved(0x57e));
            s.show(0x80, 0);
        }
        // (4,829 bytes): the attack line. Two ids a and b, a DWORD `kind` (1..3 the three melee/ranged
        // forms, 8 and 9 add a phrase), a feat WORD, seven DWORDs and three BOOLs; the handler stops when the
        // message ran past its end, which `decode` reports as a short frame instead.
        ClientFeedback::K12 { objects, value: kind, word: feat, values: v, flags: f } => {
            let first_forms = (1..=3).contains(kind);
            s.token(0, ObjectName(objects[0].0));
            s.token(1, Gui(if first_forms { 0xa43b } else { 0xa43c }));
            s.token(2, ObjectName(objects[1].0));
            s.text(0xa43a);
            s.literal(". ");
            if *feat != 0 {
                s.token(0, Feat(*feat));
                s.text(0xa43e);
                s.literal(". ");
            }
            s.token(0, Gui(if first_forms { 0xa495 } else { 0xa496 }));
            s.number(1, v[0]);
            s.number(2, v[1]);
            s.number(3, if (v[2] as i32) < 0 { 0 } else { v[2] });
            s.text(0xa487);
            for (value, strref) in [(v[3], 0x5e7), (v[4], 0x5b3), (v[5], 0xa53f)] {
                if value != 0 {
                    s.text(strref);
                    s.literal(" ");
                }
            }
            if f[1] != 0 {
                s.text(0xa596);
                s.literal(" ");
            } else if f[2] != 0 {
                s.text(0xa597);
                s.literal(" ");
            }
            if *kind == 8 {
                s.text(0xa5ab);
                s.literal(" ");
            } else if *kind == 9 {
                s.text(0xa5b5);
                s.literal(" ");
            }
            if v[6] != 0 {
                s.token(0, ObjectName(objects[1].0));
                s.token(1, Gui(k12_phrase(v[6], f[0] != 0)));
                s.text(0xa42e);
            }
            s.show(0x80, 1);
        }
        // (5,853 bytes): the damage line of a hit. Thirty-one DWORDs r1..r31 (r3 and r11 are read and not
        // used); each number that is not 0 adds its phrase, with the count (and a feat's or spell's name) in the
        // tokens.
        ClientFeedback::K14 { values } => {
            let r = |n: usize| values[n - 1];
            s.token(0, Resolved(if r(8) != 0 { 0xa54b } else { 0xa54a }));
            s.number(1, r(1));
            s.text(0xa4a2);
            s.number(0, r(2));
            s.text(0xa54c);
            if r(20) != 0 {
                s.literal(" ");
                s.text(0xa596);
            } else if r(21) != 0 {
                s.literal(" ");
                s.text(0xa597);
            } else {
                s.number(0, r(18));
                s.text(0xa598);
                if r(19) != 0 {
                    s.number(0, r(19).wrapping_add(r(10)));
                    s.text(0xa55d);
                }
                if r(9) != 0 {
                    s.number(0, r(9));
                    s.text(0xa55e);
                }
                if r(6) != 0 && r(7) != 0 {
                    s.token(0, Feat(r(6) as u16));
                    s.number(1, r(7));
                    s.text(0xa54e);
                }
                if r(12) != 0 {
                    s.token(0, Feat(r(13) as u16));
                    s.number(1, r(12));
                    s.text(0xa54e);
                }
                if r(14) != 0 {
                    s.number(0, r(14));
                    s.text(0xa55a);
                }
                if r(15) != 0 {
                    s.number(0, r(15));
                    s.text(0xa54d);
                }
                if r(22) != 0 {
                    s.number(0, r(22));
                    s.text(0xbc49);
                }
                if r(24) != 0 {
                    s.token(0, Feat(r(23) as u16));
                    s.number(1, r(24));
                    s.text(0xa54e);
                }
                if r(26) != 0 {
                    s.token(0, Spell(r(25)));
                    s.number(1, r(26));
                    s.text(0xa54e);
                }
                if r(28) != 0 {
                    s.token(0, Spell(r(27)));
                    s.number(1, r(28));
                    s.text(0xa54e);
                }
                if r(29) != 0 {
                    s.number(0, r(29));
                    s.text(0x1eee6);
                }
                if r(31) != 0 {
                    s.token(0, Spell(r(30)));
                    s.number(1, r(31));
                    s.text(0xa54e);
                }
                let (count, strref) = if r(5) != 0 { (r(5), 0xa587) } else { (r(4), 0xa4aa) };
                if count != 0 {
                    s.number(0, count);
                    s.text(strref);
                }
                if r(16) != 0 {
                    s.number(0, r(16));
                    s.text(0xa55b);
                }
                if r(17) != 0 {
                    s.number(0, r(17));
                    s.text(0xa55c);
                }
            }
            s.show(0x80, 0);
        }
        // : seven DWORDs v0..v6 (v5 is read and not used); nothing unless v2!= 0. Tokens 0 and 1 are v0
        // and v1, token 2 the GUI string 0x570 (v6!= 0) or 0x571, tokens 3 and 4 are v3 and v4; the message is
        // string 0xa4a4, shown on channel 0x80.
        ClientFeedback::K15 { values: v } => {
            if v[2] == 0 {
                return Some(Vec::new());
            }
            s.number(0, v[0]);
            s.number(1, v[1]);
            s.token(2, Gui(if v[6] != 0 { 0x570 } else { 0x571 }));
            s.number(3, v[3]);
            s.number(4, v[4]);
            s.set(Reg::Message, Src::Resolved(0xa4a4));
            s.show(0x80, 0);
        }
        // : nine DWORDs v0..v8 (v3 is read and not used); nothing unless v0!= 0. Each nonzero value goes
        // to token 0 and adds a string: v0 0xa4a5 (first), then v1 0xa562, v2 0xa563, v4 0xa564, v5 0xa565
        // v6 0xa566, v7 0xa567, v8 0xa5bb.
        ClientFeedback::K16 { values: v } => {
            if v[0] == 0 {
                return Some(Vec::new());
            }
            for (i, strref) in [(0, 0xa4a5), (1, 0xa562), (2, 0xa563), (4, 0xa564), (5, 0xa565), (6, 0xa566), (7, 0xa567), (8, 0xa5bb)] {
                if v[i] != 0 {
                    s.number(0, v[i]);
                    if i == 0 {
                        s.set(Reg::Message, Src::Resolved(strref));
                    } else {
                        s.text(strref);
                    }
                }
            }
            s.show(0x80, 0);
        }
        // (4,815 bytes): the damage total. Fourteen DWORDs in a loop (the first three, when above 0, add
        // into the third; the rest are the damage of each type), then seventeen: v[14] the total, and the bonus
        // and penalty counts. Nothing is shown unless the total is above 0 (the types' tokens are set before that).
        ClientFeedback::K17 { values: v } => {
            let mut types = [0u32; 14];
            for i in 0..14 {
                if i <= 2 {
                    if (v[i] as i32) > 0 {
                        types[2] = types[2].wrapping_add(v[i]);
                    }
                } else {
                    types[i] = v[i];
                }
            }
            let total = v[14];
            const TYPE_STRINGS: [u32; 14] = [0x58f, 0x58f, 0x58f, 0x58e, 0x5a0, 0x5a1, 0x5a2, 0x5a3, 0x5a4, 0x5a5, 0x5a6, 0x5a7, 0x5a8, 0xa3ae];
            // The damage types: the first piece is the line; the next ones of types 0, 1, 2 and 12 go in front.
            let mut first = true;
            for (i, &damage) in types.iter().enumerate() {
                if (damage as i32) <= 0 {
                    continue;
                }
                s.number(0, damage);
                s.set(Reg::Scratch, Src::Resolved(TYPE_STRINGS[i]));
                if first {
                    first = false;
                    s.add(Reg::Line, Src::Reg(Reg::Scratch));
                } else if matches!(i, 0 | 1 | 2 | 12) {
                    s.add(Reg::Scratch, Src::Literal(" + "));
                    s.prepend(Reg::Line, Src::Reg(Reg::Scratch));
                } else {
                    s.add(Reg::Line, Src::Literal(" + "));
                    s.add(Reg::Line, Src::Reg(Reg::Scratch));
                }
            }
            // The damage types are built before the total is looked at; nothing is shown unless it is above 0.
            if (total as i32) <= 0 {
                return Some(s.0);
            }
            // (gate, the count, what joins it to the line, the string)
            let above_0 = |n: u32| (n as i32) > 0;
            let tail = [
                (v[16] != 0, v[16], " ", 0xa4aa),
                (v[21] != 0, v[21], " ", 0xa57b),
                (above_0(v[18]), v[18], " + ", 0xa4ab),
                (v[30] != 0, v[30], " + ", 0x1bc74),
                (above_0(v[20]), v[20], " + ", 0xa4ac),
                (v[23] != 0, v[23], " - ", 0xa5c1),
                (v[24] != 0, v[24], " - ", 0xa5c2),
            ];
            for (gate, count, join, strref) in tail {
                if gate {
                    s.number(0, count);
                    s.add(Reg::Line, Src::Literal(join));
                    s.add(Reg::Line, Src::Resolved(strref));
                }
            }
            if v[28] != 0 {
                s.token(0, SpellText(v[29]));
                s.number(1, v[28]);
                s.add(Reg::Line, Src::Literal(" - "));
                s.add(Reg::Line, Src::Resolved(0xbfe5));
            }
            if above_0(v[22]) {
                s.number(0, v[22]);
                s.set(Reg::Extra, Src::Resolved(0xa592));
            }
            s.add(Reg::Extra, Src::Number(total as i32));
            s.token(0, TokenText::Reg(Reg::Extra));
            s.token(1, TokenText::Reg(Reg::Line));
            s.set(Reg::Message, Src::Resolved(0xa4a6));
            s.show(0x80, 0);
        }
        ClientFeedback::K03 { objects, words, log } => return Some(kind_3(objects[0].0, objects[1].0, words, log.as_deref())),
        ClientFeedback::K08 { objects, value, item, values } => return Some(kind_8(objects[0].0, objects[1].0, *value, item.as_ref(), values)),
        ClientFeedback::K0b(f) => return Some(vec![CcStep::Feedback { sub: f.sub, data: feedback_data(f) }]),
        // The other seventeen kinds and the switch's default.
        _ => return super::cc_text_more::steps(m),
    }
    Some(s.0)
}

/// An `If` with its two arms inline.
fn branch(out: &mut Vec<CcStep>, cond: Cond, then: Vec<CcStep>, otherwise: Vec<CcStep>) {
    out.push(CcStep::If { cond, then: then.len(), otherwise: otherwise.len() });
    out.extend(then);
    out.extend(otherwise);
}

/// (4,943 bytes), the resist/immunity line: two ids, fifteen optional WORDs (-1 when absent) and the
/// debug flag with its line. Token 0 is the first id's name, token 1 the second's (empty when the lookup finds
/// none; the lookup of the second id comes first), token 2 word 14 (-1 when absent); the message is string 0x57b and " ("
/// then the sum of words 0 to 2 (string 0x58f, when any of them is present) and one string per word 3 to 13 that is
/// present, a space between pieces, and ")". The debug line is shown too, with flag 0.
fn kind_3(first: u32, second: u32, words: &[Option<u16>; 15], log: Option<&[u8]>) -> Vec<CcStep> {
    use TokenText::{Empty, ObjectName};
    let arr: [i32; 15] = std::array::from_fn(|i| words[i].map_or(-1, i32::from));
    let mut out = Vec::new();
    let mut found = Steps::default();
    found.token(0, ObjectName(first));
    found.token(1, TokenText::Reg(Reg::Name));
    let mut missing = Steps::default();
    missing.set(Reg::Name, Src::Gui(0x289));
    missing.token(0, ObjectName(first));
    missing.token(1, Empty);
    branch(&mut out, Cond::NameFound { id: second, into: Reg::Name }, found.0, missing.0);
    let mut s = Steps(out);
    s.number(2, arr[14] as u32);
    s.set(Reg::Message, Src::Resolved(0x57b));
    s.literal(" (");
    let mut first_piece = true;
    // (word, string): words 3 to 13.
    const PIECES: [(usize, u32); 11] = [(3, 0x58e), (4, 0x5a0), (5, 0x5a1), (6, 0x5a2), (7, 0x5a3), (8, 0x5a4), (9, 0x5a5), (10, 0x5a6), (11, 0x5a7), (12, 0x5a8), (13, 0xa3ae)];
    if arr[0] > -1 || arr[1] > -1 || arr[2] > -1 {
        let sum = arr[..3].iter().filter(|&&w| w > -1).fold(0i32, |a, &w| a.wrapping_add(w));
        s.number(0, sum as u32);
        s.set(Reg::Piece, Src::Resolved(0x58f));
        s.add(Reg::Message, Src::Reg(Reg::Piece));
        first_piece = false;
    }
    for (i, strref) in PIECES {
        if arr[i] > -1 {
            s.number(0, arr[i] as u32);
            s.set(Reg::Piece, Src::Resolved(strref));
            if !first_piece {
                s.literal(" ");
            }
            s.add(Reg::Message, Src::Reg(Reg::Piece));
            first_piece = false;
        }
    }
    s.literal(")");
    s.show(0x80, 0);
    if let Some(text) = log {
        s.set(Reg::Log, Src::Bytes(text.to_vec()));
        s.0.push(CcStep::ShowReg { reg: Reg::Log, channel: 0x80, flag: 0 });
    }
    s.0
}

/// (2,869 bytes), the spell line: two ids, a spell number, a flag (and then an item name as a loc string)
/// five DWORDs v0..v4 (v2 and v4 are read and not used). With no such spell in the rules' array nothing is built
/// (the empty message is still shown). The spell's own message or else string 0x7e24 with the label
/// (the item name, or the spell's name) in token 1; then v1 (with v0 and |v1 - v0|) and v3 as numbers.
fn kind_8(first: u32, second: u32, spell: u32, item: Option<&LocWire>, v: &[u32; 5]) -> Vec<CcStep> {
    let (start, end, extra) = (v[0] as i32, v[1] as i32, v[3] as i32);
    let mut out = Vec::new();
    let mut s = Steps::default();
    if let Some(loc) = item {
        s.set(Reg::Item, Src::Loc(loc.clone()));
    }
    // The spell's message.
    let mut has = Steps::default();
    has.token(0, TokenText::ObjectName(first));
    has.set(Reg::Message, Src::SpellMessage(spell));
    let mut no = Steps::default();
    no.set(Reg::Label, if item.is_some() { Src::Reg(Reg::Item) } else { Src::SpellName(spell) });
    no.token(0, TokenText::ObjectName(first));
    no.token(1, TokenText::Reg(Reg::Label));
    no.set(Reg::Message, Src::Resolved(0x7e24));
    let mut inner = Vec::new();
    branch(&mut inner, Cond::SpellHasMessage(spell), has.0, no.0);
    let mut n = Steps(inner);
    if end != 0 {
        let diff = end.wrapping_sub(start);
        if diff >= 0 {
            n.0.push(CcStep::Format { dst: Reg::Format, text: " %d (%d + %d ", args: [end, start, diff], count: 3 });
        } else {
            n.0.push(CcStep::Format { dst: Reg::Format, text: " %d (%d - %d ", args: [end, start, diff.wrapping_neg()], count: 3 });
        }
        n.literal(" ");
        n.add(Reg::Message, Src::Tlk(0xa416));
        n.add(Reg::Message, Src::Reg(Reg::Format));
        n.add(Reg::Message, Src::Tlk(if extra != 0 { 0x2011c } else { 0xa418 }));
        n.literal(")");
    }
    if extra != 0 {
        n.0.push(CcStep::Format { dst: Reg::Format, text: " %d ", args: [extra, 0, 0], count: 1 });
        n.literal(" ");
        n.add(Reg::Message, Src::Tlk(0xbd43));
        n.add(Reg::Message, Src::Reg(Reg::Format));
    }
    branch(&mut out, Cond::SpellFound(spell), n.0, Vec::new());
    let mut all = s.0;
    all.extend(out);
    all.push(CcStep::NameProbe(second));
    all.push(CcStep::Show { channel: 0x80, flag: 1 });
    all
}

/// The data kind 0xb builds for a sub-kind:
/// the setters in the game's order, indices as the client's own `SetInteger(index, value)`. None for the sub-kinds
/// of the default case (no data: `AddFeedbackMessage(sub, 0, "")`).
pub fn feedback_data(f: &Feedback) -> Option<Vec<DataSlot>> {
    use DataSlot::{Float, Int, Object, Text};
    let int = |i: usize| f.ints[i].unwrap_or(0);
    let object = |o: Option<crate::ids::ClientId>| Object { index: 0, id: o.map_or(0, |o| o.0) };
    let bytes = |i: usize| DataText::Bytes(f.strings[i].clone().unwrap_or_default());
    let text = |index: u32, text: DataText| Text { index, text };
    let ints = |a: usize, b: usize| [Int { index: 0, value: int(a) }, Int { index: 1, value: int(b) }];
    Some(match f.sub {
        1 | 0x8f | 0x94 | 0x95 | 0xe9 | 0xea | 0xb6 | 0xb7 | 0xde => vec![Int { index: 0, value: int(0) }],
        0x47 | 0x6c => ints(0, 1).to_vec(),
        0x5 | 0x5d | 0x97 | 0xe4 => vec![object(f.object), Int { index: 0, value: int(0) }],
        0x3e | 0x42 | 0x43 | 0x46 => {
            let [a, b] = ints(1, 2);
            vec![object(f.object), a, b]
        }
        0x3f | 0x40 | 0x44 | 0x45 => vec![object(f.object), Int { index: 0, value: int(1) }],
        0x8e => {
            let [a, b] = ints(1, 2);
            vec![object(f.object), a, b, Float { index: 0, bits: f.float.map_or(0, f32::to_bits) }]
        }
        0x5e => vec![object(f.object), text(0, bytes(0))],
        0xcc => vec![text(0, bytes(0))],
        0xa0 => vec![object(f.object2), text(0, bytes(0)), text(1, bytes(1)), Int { index: 0, value: int(0) }],
        0xa1 | 0xa2 | 0xa4 | 0xa5 => {
            let [a, b] = ints(0, 1);
            vec![object(f.object2), text(1, bytes(1)), a, b]
        }
        0xa3 => {
            let [a, b] = ints(0, 1);
            vec![object(f.object2), text(1, bytes(1)), text(2, bytes(2)), a, b, Int { index: 2, value: int(2) }, Int { index: 3, value: int(3) }]
        }
        0x32 | 0x33 => vec![text(0, DataText::Item(f.item.clone()?))],
        0x4 | 0x2f => vec![object(f.object), text(0, DataText::Item(f.item.clone()?))],
        0xd | 0x1f | 0x20 | 0x22..=0x2c | 0x2e | 0x30 | 0x7d..=0x8d | 0x90..=0x92 | 0xca | 0xe3 => vec![object(f.object)],
        _ => return None,
    })
}

/// Kind 0x12's closing phrase: the GUI string number for the DWORD `selector` (1..0x13 by the table at
/// most forms add 0x29 when the flag is set), 0 for any other value.
fn k12_phrase(selector: u32, flag: bool) -> u32 {
    let flag_add = if flag { 0x29 } else { 0 };
    match selector.wrapping_sub(1) {
        0 | 15 => 0xa42f + flag_add,
        1 => 0xa433 + flag_add,
        2 => 0xa434 + flag_add,
        3 => 0xa430 + flag_add,
        4 => 0xa435 + flag_add,
        5 => 0xa436 + flag_add,
        6 => 0xa431 + flag_add,
        7 => 0xa438 + flag_add,
        8 => 0xa432 + flag_add,
        9 => 0xa437 + flag_add,
        13 => 0xbc32 - flag as u32,
        14 => 0xbd9d + flag as u32,
        17 => 0x1bc7e + flag as u32,
        18 => 0x1e582 + flag as u32,
        _ => 0,
    }
}

/// What the client does with a decoded CC message through a world: the standalone kinds' steps go to
/// [`FeedbackApply::cc_steps`]; any other kind is left to the game's handler.
pub fn apply<W: FeedbackApply + ?Sized>(world: &mut W, m: &ClientFeedback) -> Applied {
    match steps(m) {
        None => Err(Decline::Left("a CC kind whose case is not standalone")),
        Some(s) if s.is_empty() => Ok(()),
        Some(s) => world.cc_steps(&s),
    }
}

/// The text behind a string reference and a GUI string number (the TLK tables), for [`MessageLog`].
pub trait Strings {
    fn strref(&self, strref: u32) -> String;
    fn gui(&self, number: u32) -> String;
    /// The name of the object the client knows under this id, if any.
    fn object_name(&self, _id: u32) -> Option<String> {
        None
    }
    /// The GUI string number of a feat's name (`CSWFeat` +8).
    fn feat_name(&self, _feat: u16) -> u32 {
        0
    }
    /// The GUI string number of a spell's name.
    fn spell_name(&self, _spell: u32) -> u32 {
        0
    }
    /// The TLK text of a spell's name (`CSWSpell::GetSpellNameText`).
    fn spell_text(&self, _spell: u32) -> String {
        String::new()
    }
    /// Whether the rules' spell array has this spell.
    fn spell_known(&self, _spell: u32) -> bool {
        false
    }
    fn spell_message(&self, _spell: u32) -> u32 {
        0
    }
    /// The raw talk table text of a string reference (`CTlkTable::GetSimpleString`, tokens not substituted);
    /// defaults to [`Strings::strref`].
    fn tlk(&self, strref: u32) -> String {
        self.strref(strref)
    }
    /// A loc string as `ReadCExoLocStringClient` returns it.
    fn loc_text(&self, loc: &LocWire) -> String {
        match loc {
            LocWire::Text(t) => String::from_utf8_lossy(t).into_owned(),
            LocWire::StrRef { .. } => String::new(),
        }
    }
    /// Whether `CSWRules::GetFeat` answers this feat (kind 6's test).
    fn feat_known(&self, _feat: u16) -> bool {
        false
    }
    /// A feat's name text (`GetFeat(feat)->`: the talk table's text of its `+8`); defaults to the
    /// talk table text of [`Strings::feat_name`].
    fn feat_text(&self, feat: u16) -> String {
        self.tlk(self.feat_name(feat))
    }
    /// Whether the client has an object for the id.
    fn object_known(&self, _id: u32) -> bool {
        false
    }
}

/// The GUI string a token shows for an object the client has no name for.
pub const UNKNOWN_OBJECT_GUI: u32 = 0x289;

/// A world that keeps the tokens and the messages the steps produce, as the message window would show them:
/// `<CUSTOMn>` in a resolved string is the token n.
#[derive(Clone, Debug, Default)]
pub struct MessageLog<S> {
    pub strings: S,
    tokens: Vec<(u32, String)>,
    /// The handler's local strings, indexed by [`Reg`].
    regs: [String; REGS],
    /// (channel, text) of the lines the handler shows itself, in order. A line AddFeedbackMessage shows for kind 0xb
    /// is that function's
    /// text, not one of these: `feedback` records the call.
    pub lines: Vec<(u32, String)>,
    /// The flag each line was shown with (parallel to `lines`).
    pub flags: Vec<u32>,
    /// The `AddFeedbackMessage` calls (kind 0xb) in order: the sub-kind and the data.
    pub feedback: Vec<(u16, Option<Vec<DataSlot>>)>,
    /// The `AppendToMsgBuffer` calls ([`CcStep::Append`]) in order: (channel, text, flag).
    pub appended: Vec<(u32, String, u32)>,
    /// The `SetFeedbackInfo` calls ([`CcStep::FeedbackInfo`]) in order: the object's id and the text.
    pub floaty: Vec<(u32, String)>,
    /// The in-game GUI's buffers the shown lines went to: `Show` and `ShowReg` the combat buffer
    /// `Append` the feedback buffer.
    pub gui: super::message_log::MessageLog,
}

impl<S: Strings> MessageLog<S> {
    pub fn new(strings: S) -> Self {
        MessageLog {
            strings,
            tokens: Vec::new(),
            regs: Default::default(),
            lines: Vec::new(),
            flags: Vec::new(),
            feedback: Vec::new(),
            appended: Vec::new(),
            floaty: Vec::new(),
            gui: Default::default(),
        }
    }

    fn resolve(&self, strref: u32) -> String {
        let mut text = self.strings.strref(strref);
        for (slot, value) in &self.tokens {
            text = text.replace(&format!("<CUSTOM{slot}>"), value);
        }
        text
    }

    fn source(&self, src: &Src) -> String {
        match src {
            Src::Resolved(strref) => self.resolve(*strref),
            Src::Number(n) => n.to_string(),
            Src::Literal(text) => text.to_string(),
            Src::Reg(r) => self.regs[*r as usize].clone(),
            Src::Gui(n) => self.strings.gui(*n),
            Src::Tlk(n) => self.strings.tlk(*n),
            Src::SpellName(spell) => self.strings.gui(self.strings.spell_name(*spell)),
            Src::SpellMessage(spell) => self.resolve(self.strings.spell_message(*spell)),
            Src::Loc(loc) => self.strings.loc_text(loc),
            Src::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
            Src::Spell(spell) => self.strings.gui(self.strings.spell_name(*spell)),
            Src::FeatName(feat) => self.strings.gui(self.strings.feat_name(*feat)),
        }
    }

    fn token_text(&self, text: TokenText) -> String {
        match text {
            TokenText::Number(n) => n.to_string(),
            TokenText::Gui(n) => self.strings.gui(n),
            TokenText::Resolved(strref) => self.resolve(strref),
            TokenText::Reg(r) => self.regs[r as usize].clone(),
            TokenText::Empty => String::new(),
            TokenText::ObjectName(id) => match self.strings.object_name(id) {
                Some(name) => name,
                None => self.strings.gui(UNKNOWN_OBJECT_GUI),
            },
            TokenText::Feat(feat) => self.strings.gui(self.strings.feat_name(feat)),
            TokenText::Spell(spell) => self.strings.gui(self.strings.spell_name(spell)),
            TokenText::SpellText(spell) => self.strings.spell_text(spell),
            TokenText::Tlk(strref) => self.strings.tlk(strref),
            TokenText::FeatText(feat) => self.strings.feat_text(feat),
        }
    }

    fn cond(&mut self, cond: &Cond) -> bool {
        match *cond {
            Cond::SpellFound(spell) => self.strings.spell_known(spell),
            Cond::SpellHasMessage(spell) => self.strings.spell_message(spell) != 0,
            Cond::NameFound { id, into } => match self.strings.object_name(id) {
                Some(name) => {
                    self.regs[into as usize] = name;
                    true
                }
                None => false,
            },
            Cond::FeatFound(feat) => self.strings.feat_known(feat),
            Cond::ObjectFound(id) => self.strings.object_known(id),
            Cond::LongerThan { reg, len } => super::cc_text_more::c_len(&self.regs[reg as usize]) > len as usize,
        }
    }

    fn step(&mut self, step: &CcStep) {
        match step {
            CcStep::Token { slot, text } => {
                let text = self.token_text(*text);
                match self.tokens.iter_mut().find(|(s, _)| s == slot) {
                    Some(t) => t.1 = text,
                    None => self.tokens.push((*slot, text)),
                }
            }
            CcStep::Set { dst, src } => self.regs[*dst as usize] = self.source(src),
            CcStep::Add { dst, src } => {
                let text = self.source(src);
                self.regs[*dst as usize].push_str(&text);
            }
            CcStep::Prepend { dst, src } => {
                let text = self.source(src);
                self.regs[*dst as usize].insert_str(0, &text);
            }
            CcStep::Show { channel, flag } => {
                self.gui.append_to_combat_buffer(&self.regs[Reg::Message as usize], *channel, *flag as u8);
                self.lines.push((*channel, std::mem::take(&mut self.regs[Reg::Message as usize])));
                self.flags.push(*flag);
            }
            CcStep::ShowReg { reg, channel, flag } => {
                self.gui.append_to_combat_buffer(&self.regs[*reg as usize], *channel, *flag as u8);
                self.lines.push((*channel, std::mem::take(&mut self.regs[*reg as usize])));
                self.flags.push(*flag);
            }
            CcStep::Append { channel, flag } => {
                // The message stays the handler's (a later step of kind 9 formats over it).
                let text = self.regs[Reg::Message as usize].clone();
                self.gui.append_to_msg_buffer(&text, *channel, *flag as u8);
                self.appended.push((*channel, text, *flag));
            }
            CcStep::FormatText { dst, text, args } => {
                let args: Vec<_> = args
                    .iter()
                    .map(|a| match a {
                        FormatArg::Text(r) => super::cc_text_more::FormatValue::Text(super::cc_text_more::c_str(&self.regs[*r as usize]).to_string()),
                        FormatArg::Int(n) => super::cc_text_more::FormatValue::Int(*n),
                    })
                    .collect();
                self.regs[*dst as usize] = super::cc_text_more::format(text, &args);
            }
            CcStep::FeedbackInfo { id, reg } => {
                let text = super::cc_text_more::c_str(&self.regs[*reg as usize]).to_string();
                self.floaty.push((*id, text));
            }
            CcStep::Format { dst, text, args, count } => {
                let mut out = String::new();
                let mut next = 0;
                let mut rest = *text;
                while let Some(at) = rest.find("%d") {
                    out.push_str(&rest[..at]);
                    if next < *count as usize {
                        out.push_str(&args[next].to_string());
                    }
                    next += 1;
                    rest = &rest[at + 2..];
                }
                out.push_str(rest);
                self.regs[*dst as usize] = out;
            }
            CcStep::NameProbe(_) => {}
            CcStep::Feedback { sub, data } => self.feedback.push((*sub, data.clone())),
            CcStep::If { .. } => unreachable!("run() decides the branches"),
        }
    }
}

impl<S: Strings> FeedbackApply for MessageLog<S> {
    fn cc_steps(&mut self, steps: &[CcStep]) -> Applied {
        // A handler call starts with its local strings empty.
        self.regs = Default::default();
        // `run` takes a closure for the branches and one for the steps; both need the log.
        let log = std::cell::RefCell::new(&mut *self);
        run(steps, &mut |c| log.borrow_mut().cond(c), &mut |s| log.borrow_mut().step(s));
        Ok(())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::feedback::decode;

    struct Names;
    impl Strings for Names {
        fn strref(&self, n: u32) -> String {
            format!("[{n:x}:<CUSTOM0>/<CUSTOM2>]")
        }
        fn gui(&self, n: u32) -> String {
            format!("g{n:x}")
        }
        fn object_name(&self, id: u32) -> Option<String> {
            (id != 0x7f00_0000).then(|| format!("n{id:x}"))
        }
        fn feat_name(&self, feat: u16) -> u32 {
            0x1000 + feat as u32
        }
        fn spell_name(&self, spell: u32) -> u32 {
            0x2000 + spell
        }
        fn spell_text(&self, spell: u32) -> String {
            format!("s{spell:x}")
        }
    }

    fn body(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn the_table_is_expected_and_the_sizes_tile_the_handler() {
        for (i, c) in CASES.iter().enumerate() {
            assert_eq!(c.kind as usize, i + 1);
            assert_eq!(case_of(c.kind), Some(c));
        }
        assert_eq!(case_of(0), None);
        assert_eq!(case_of(0x1c), None);
        let mut sorted = CASES;
        sorted.sort_by_key(|c| c.address);
        for w in sorted.windows(2) {
            assert_eq!(w[0].address + w[0].size, w[1].address, "kind {:#x}", w[0].kind);
        }
        let last = sorted[26];
        assert_eq!(last.address + last.size, 0x0082_861a);
        assert_eq!(CASES.iter().map(|c| c.size).sum::<u32>(), 0x0082_861a - 0x0081_649b);
        assert_eq!(JUMP_TABLE + 27 * 4, 0x0082_8688);
    }

    #[test]
    fn every_case_is_implemented() {
        assert!(CASES.iter().all(|c| c.implemented));
        let implemented: u32 = CASES.iter().filter(|c| c.implemented).map(|c| c.size).sum();
        assert_eq!(implemented, 0x0082_861a - 0x0081_649b);
        // Kind 5 builds its line and shows nothing (cc_text_more); the default reads nothing and does nothing.
        assert!(steps(&decode(0x5, &body(&[0; 40])).unwrap().message).is_some());
        assert_eq!(steps(&decode(0x1c, &[]).unwrap().message), Some(vec![]));
    }

    #[test]
    fn kind_15_gates_on_its_third_value_and_sets_five_tokens() {
        let d = decode(0x15, &body(&[7, 0xffff_fffe, 0, 4, 5, 6, 1])).unwrap();
        assert_eq!(d.consumed, 28);
        assert_eq!(steps(&d.message), Some(vec![]));
        let d = decode(0x15, &body(&[7, 0xffff_fffe, 3, 4, 5, 6, 1])).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::Number(7) });
        assert_eq!(s[1], CcStep::Token { slot: 1, text: TokenText::Number(-2) });
        assert_eq!(s[2], CcStep::Token { slot: 2, text: TokenText::Gui(0x570) });
        assert_eq!(s[4], CcStep::Token { slot: 4, text: TokenText::Number(5) });
        assert_eq!(s[5], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0xa4a4) });
        assert_eq!(s[6], CcStep::Show { channel: 0x80, flag: 0 });
        let d = decode(0x15, &body(&[7, 1, 3, 4, 5, 6, 0])).unwrap();
        assert_eq!(steps(&d.message).unwrap()[2], CcStep::Token { slot: 2, text: TokenText::Gui(0x571) });
    }

    #[test]
    fn kind_16_adds_a_string_per_nonzero_value() {
        let d = decode(0x16, &body(&[0, 1, 1, 1, 1, 1, 1, 1, 1])).unwrap();
        assert_eq!(steps(&d.message), Some(vec![]));
        let d = decode(0x16, &body(&[9, 0, 8, 99, 0, 0, 0, 0, 5])).unwrap();
        let s = steps(&d.message).unwrap();
        let msg = Reg::Message;
        assert_eq!(
            s,
            vec![
                CcStep::Token { slot: 0, text: TokenText::Number(9) },
                CcStep::Set { dst: msg, src: Src::Resolved(0xa4a5) },
                CcStep::Token { slot: 0, text: TokenText::Number(8) },
                CcStep::Add { dst: msg, src: Src::Resolved(0xa563) },
                CcStep::Token { slot: 0, text: TokenText::Number(5) },
                CcStep::Add { dst: msg, src: Src::Resolved(0xa5bb) },
                CcStep::Show { channel: 0x80, flag: 0 },
            ]
        );
    }

    /// The wire of kind 0x12: two ids, the DWORD, the feat WORD, seven DWORDs, three BOOLs (four bytes each).
    fn k12_body(ids: [u32; 2], kind: u32, feat: u16, v: [u32; 7], flags: [u8; 3]) -> Vec<u8> {
        let mut b = body(&[ids[0], ids[1], kind]);
        b.extend(feat.to_le_bytes());
        b.extend(body(&v));
        for f in flags {
            b.extend(u32::from(f).to_le_bytes());
        }
        b
    }

    #[test]
    fn kind_12_names_both_objects_and_adds_the_phrases_its_values_open() {
        // A plain melee line: kind 1, no feat, nothing in the optional slots.
        let d = decode(0x12, &k12_body([0x10, 0x20], 1, 0, [3, 4, 0xffff_fff0, 0, 0, 0, 0], [0; 3])).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::ObjectName(0x10) });
        assert_eq!(s[1], CcStep::Token { slot: 1, text: TokenText::Gui(0xa43b) });
        assert_eq!(s[2], CcStep::Token { slot: 2, text: TokenText::ObjectName(0x20) });
        assert_eq!(s[3], CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa43a) });
        assert_eq!(s[4], CcStep::Add { dst: Reg::Message, src: Src::Literal(". ") });
        // The negative DWORD is token 3 as 0.
        assert!(s.contains(&CcStep::Token { slot: 3, text: TokenText::Number(0) }));
        assert_eq!(*s.last().unwrap(), CcStep::Show { channel: 0x80, flag: 1 });
        // A feat, the second BOOL (0xa596 and not 0xa597), kind 8 and a closing phrase 0xd with the flag set.
        let d = decode(0x12, &k12_body([1, 2], 8, 0x31, [0, 0, 1, 0, 0, 0, 0xd], [1, 1, 1])).unwrap();
        let s = steps(&d.message).unwrap();
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Feat(0x31) }));
        assert!(s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa43e) }));
        assert!(s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa596) }));
        assert!(!s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa597) }));
        assert!(s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa5ab) }));
    }

    #[test]
    fn kind_12_phrase_table_is_game_s() {
        // The table at : index = selector - 1.
        let bases = [0xa42f, 0xa433, 0xa434, 0xa430, 0xa435, 0xa436, 0xa431, 0xa438, 0xa432, 0xa437];
        for (i, base) in bases.into_iter().enumerate() {
            assert_eq!(k12_phrase(i as u32 + 1, false), base);
            assert_eq!(k12_phrase(i as u32 + 1, true), base + 0x29);
        }
        assert_eq!(k12_phrase(0x10, false), 0xa42f);
        assert_eq!(k12_phrase(0x10, true), 0xa42f + 0x29);
        assert_eq!(k12_phrase(14, false), 0xbc32);
        assert_eq!(k12_phrase(14, true), 0xbc31);
        assert_eq!(k12_phrase(15, true), 0xbd9e);
        assert_eq!(k12_phrase(18, false), 0x1bc7e);
        assert_eq!(k12_phrase(19, true), 0x1e583);
        for none in [0, 11, 12, 13, 17, 20, 0x100, u32::MAX] {
            assert_eq!(k12_phrase(none, true), 0, "{none:#x}");
        }
    }

    #[test]
    fn kind_14_stops_at_the_early_phrases_and_counts_feats_and_spells() {
        let mut v = [0u32; 31];
        v[0] = 5; // r1
        v[1] = 9; // r2
        let d = decode(0x14, &body(&v)).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::Resolved(0xa54a) });
        assert_eq!(s[1], CcStep::Token { slot: 1, text: TokenText::Number(5) });
        // r18 (a number token with 0xa598) is always set; with nothing else the line ends there.
        assert_eq!(s[s.len() - 3], CcStep::Token { slot: 0, text: TokenText::Number(0) });
        assert_eq!(s[s.len() - 2], CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa598) });
        assert_eq!(s[s.len() - 1], CcStep::Show { channel: 0x80, flag: 0 });
        // r20 ends the line after one phrase; r8 chooses the first string.
        v[7] = 1;
        v[19] = 1;
        v[17] = 77;
        let s = steps(&decode(0x14, &body(&v)).unwrap().message).unwrap();
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::Resolved(0xa54b) });
        assert_eq!(&s[s.len() - 3..], &[
            CcStep::Add { dst: Reg::Message, src: Src::Literal(" ") },
            CcStep::Add { dst: Reg::Message, src: Src::Resolved(0xa596) },
            CcStep::Show { channel: 0x80, flag: 0 },
        ]);
        // A feat needs both its id (r6) and count (r7); a spell only its count.
        let mut v = [0u32; 31];
        v[5] = 0x1_0007;
        let s = steps(&decode(0x14, &body(&v)).unwrap().message).unwrap();
        assert!(!s.iter().any(|x| matches!(x, CcStep::Token { text: TokenText::Feat(_), .. })));
        v[6] = 3;
        let s = steps(&decode(0x14, &body(&v)).unwrap().message).unwrap();
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Feat(7) }));
        v[25] = 2;
        v[24] = 0x44;
        let s = steps(&decode(0x14, &body(&v)).unwrap().message).unwrap();
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Spell(0x44) }));
    }

    #[test]
    fn kind_17_builds_the_damage_line_and_ends_on_the_total() {
        let mut v = [0u32; 31];
        // No total: nothing is shown.
        v[3] = 5;
        let s = steps(&decode(0x17, &body(&v)).unwrap().message).unwrap();
        assert!(!s.iter().any(|x| matches!(x, CcStep::Show { .. })));
        // Types 3 and 6, then 1 (which goes in front); total 20.
        v[14] = 20;
        v[6] = 7;
        v[1] = 4;
        let s = steps(&decode(0x17, &body(&v)).unwrap().message).unwrap();
        let line = Reg::Line;
        assert_eq!(s[0], CcStep::Token { slot: 0, text: TokenText::Number(4) });
        // Types 0..2 add into the third: type 2 is 4 (the first piece), type 3 follows, 6 follows.
        assert_eq!(s[1], CcStep::Set { dst: Reg::Scratch, src: Src::Resolved(0x58f) });
        assert_eq!(s[2], CcStep::Add { dst: line, src: Src::Reg(Reg::Scratch) });
        assert_eq!(s[5], CcStep::Add { dst: line, src: Src::Literal(" + ") });
        let n = s.len();
        assert_eq!(s[n - 5], CcStep::Add { dst: Reg::Extra, src: Src::Number(20) });
        assert_eq!(s[n - 4], CcStep::Token { slot: 0, text: TokenText::Reg(Reg::Extra) });
        assert_eq!(s[n - 2], CcStep::Set { dst: Reg::Message, src: Src::Resolved(0xa4a6) });
        // A type that is 0, 1, 2 or 12 after the first goes in front, joined by " + ".
        v[12] = 3;
        let s = steps(&decode(0x17, &body(&v)).unwrap().message).unwrap();
        assert!(s.contains(&CcStep::Prepend { dst: line, src: Src::Reg(Reg::Scratch) }));
    }

    #[test]
    fn a_message_log_shows_the_resolved_line_and_kind_5_shows_nothing() {
        let mut log = MessageLog::new(Names);
        let d = decode(0x16, &body(&[9, 8, 0, 0, 0, 0, 0, 0, 0])).unwrap();
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.lines, vec![(0x80, "[a4a5:9/<CUSTOM2>][a562:8/<CUSTOM2>]".to_string())]);
        // The line went to the combat buffer.
        assert_eq!(log.gui.combat_buffer().len(), 1);
        let d = decode(0x5, &body(&[0; 40])).unwrap();
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.lines.len(), 1);
        assert!(log.appended.is_empty());
    }

    #[test]
    fn a_message_log_names_objects_and_builds_the_line_registers() {
        let mut log = MessageLog::new(Names);
        let d = decode(0x12, &k12_body([0x10, 0x7f00_0000], 2, 0x20, [1, 2, 3, 0, 0, 0, 0], [0; 3])).unwrap();
        apply(&mut log, &d.message).unwrap();
        // The first object has a name, the second is the GUI string 0x289; the feat's name replaces token 0, and the
        // last phrase sees the counts (token 2 is 2).
        assert_eq!(log.lines.len(), 1);
        assert_eq!(log.lines[0].1, "[a43a:n10/g289]. [a43e:g1020/g289]. [a487:ga495/2]");
        let mut v = [0u32; 31];
        v[14] = 9;
        v[4] = 2;
        v[5] = 3;
        v[7] = 1;
        let mut log = MessageLog::new(Names);
        apply(&mut log, &decode(0x17, &body(&v)).unwrap().message).unwrap();
        // Types 4 and 5: "2 .. + 3 ..", then the total goes into token 0 (the Extra string) and the line token 1.
        assert_eq!(log.lines, vec![(0x80, "[a4a6:9/<CUSTOM2>]".to_string())]);
    }

    /// The wire of kind 3: two ids, fifteen (flag, WORD?) pairs, the debug flag and its line.
    fn k3_body(ids: [u32; 2], words: [Option<u16>; 15], log: Option<&[u8]>) -> Vec<u8> {
        let mut b = body(&ids);
        for w in words {
            b.extend(u32::from(w.is_some()).to_le_bytes());
            if let Some(w) = w {
                b.extend(w.to_le_bytes());
            }
        }
        match log {
            Some(t) => {
                b.extend(1u32.to_le_bytes());
                b.extend((t.len() as u32).to_le_bytes());
                b.extend(t);
            }
            None => b.extend(0u32.to_le_bytes()),
        }
        b
    }

    #[test]
    fn kind_3_names_the_second_object_first_and_joins_the_pieces() {
        let mut words = [None; 15];
        words[0] = Some(2);
        words[2] = Some(5);
        words[4] = Some(9);
        words[13] = Some(7);
        let d = decode(0x3, &k3_body([0x10, 0x20], words, Some(b"dbg"))).unwrap();
        let s = steps(&d.message).unwrap();
        // The lookup of the second id is the branch, its arms set tokens 0 and 1.
        assert_eq!(s[0], CcStep::If { cond: Cond::NameFound { id: 0x20, into: Reg::Name }, then: 2, otherwise: 3 });
        assert_eq!(s[1], CcStep::Token { slot: 0, text: TokenText::ObjectName(0x10) });
        assert_eq!(s[2], CcStep::Token { slot: 1, text: TokenText::Reg(Reg::Name) });
        assert_eq!(s[3], CcStep::Set { dst: Reg::Name, src: Src::Gui(0x289) });
        assert_eq!(s[5], CcStep::Token { slot: 1, text: TokenText::Empty });
        assert_eq!(s[6], CcStep::Token { slot: 2, text: TokenText::Number(-1) });
        // Words 0 and 2 add into one piece (7), word 4 follows, then word 13 (string 0xa3ae).
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Number(7) }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Piece, src: Src::Resolved(0x58f) }));
        assert!(s.contains(&CcStep::Token { slot: 0, text: TokenText::Number(9) }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Piece, src: Src::Resolved(0x5a0) }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Piece, src: Src::Resolved(0xa3ae) }));
        assert_eq!(s[s.len() - 3], CcStep::Show { channel: 0x80, flag: 0 });
        assert_eq!(s[s.len() - 2], CcStep::Set { dst: Reg::Log, src: Src::Bytes(b"dbg".to_vec()) });
        assert_eq!(s[s.len() - 1], CcStep::ShowReg { reg: Reg::Log, channel: 0x80, flag: 0 });
        // Through a log: "<57b> (" + piece + " " + piece + " " + piece + ")".
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.lines.len(), 2);
        assert_eq!(log.lines[1], (0x80, "dbg".to_string()));
        assert!(log.lines[0].1.starts_with("[57b:"));
        assert!(log.lines[0].1.ends_with(")"));
        // The names: the second id has none (the Names world finds none for 0x7f000000).
        let d = decode(0x3, &k3_body([0x10, 0x7f00_0000], [None; 15], None)).unwrap();
        let s = steps(&d.message).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.lines, vec![(0x80, "[57b:n10/-1] ()".to_string())]);
        assert!(matches!(s[0], CcStep::If { .. }));
    }

    #[test]
    fn kind_3_pieces_have_no_leading_space_and_a_zero_word_counts() {
        let mut words = [None; 15];
        words[3] = Some(0);
        words[12] = Some(1);
        let d = decode(0x3, &k3_body([1, 2], words, None)).unwrap();
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        // " (" then piece 3 (word 0 is present: zero is not -1), " ", piece 12, ")".
        assert_eq!(log.lines[0].1, "[57b:n1/-1] ([58e:0/-1] [5a8:1/-1])");
    }

    /// The wire of kind 8: two ids, the spell number, the flag (and the loc string), five DWORDs.
    fn k8_body(ids: [u32; 2], spell: u32, loc: Option<&[u8]>, v: [u32; 5]) -> Vec<u8> {
        let mut b = body(&[ids[0], ids[1], spell]);
        match loc {
            Some(t) => {
                b.extend(1u32.to_le_bytes());
                b.extend(0u32.to_le_bytes());
                b.extend((t.len() as u32).to_le_bytes());
                b.extend(t);
            }
            None => b.extend(0u32.to_le_bytes()),
        }
        b.extend(body(&v));
        b
    }

    #[test]
    fn kind_8_builds_nothing_for_an_unknown_spell_and_the_numbers_for_a_known_one() {
        let d = decode(0x8, &k8_body([0x10, 0x20], 7, None, [3, 10, 0, 0, 0])).unwrap();
        let s = steps(&d.message).unwrap();
        assert!(matches!(s[0], CcStep::If { cond: Cond::SpellFound(7), otherwise: 0, .. }));
        let n = s.len();
        assert_eq!(s[n - 2], CcStep::NameProbe(0x20));
        assert_eq!(s[n - 1], CcStep::Show { channel: 0x80, flag: 1 });
        // 10 against 3: " 10 (3 + 7 ", then the text 0xa418 and ")".
        assert!(s.contains(&CcStep::Format { dst: Reg::Format, text: " %d (%d + %d ", args: [10, 3, 7], count: 3 }));
        assert!(s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Tlk(0xa418) }));
        assert!(!s.iter().any(|x| matches!(x, CcStep::Add { src: Src::Tlk(0xbd43), .. })));
        // A negative difference, and the extra number (string 0x2011c in place of 0xa418).
        let d = decode(0x8, &k8_body([1, 2], 7, Some(b"Saber"), [10, 3, 0, 4, 0])).unwrap();
        let s = steps(&d.message).unwrap();
        assert_eq!(s[0], CcStep::Set { dst: Reg::Item, src: Src::Loc(LocWire::Text(b"Saber".to_vec())) });
        assert!(s.contains(&CcStep::Format { dst: Reg::Format, text: " %d (%d - %d ", args: [3, 10, 7], count: 3 }));
        assert!(s.contains(&CcStep::Add { dst: Reg::Message, src: Src::Tlk(0x2011c) }));
        assert!(s.contains(&CcStep::Format { dst: Reg::Format, text: " %d ", args: [4, 0, 0], count: 1 }));
        assert!(s.contains(&CcStep::Set { dst: Reg::Label, src: Src::Reg(Reg::Item) }));
        // Through a log with a spell that has no message of its own: the label is the item name.
        struct Spells;
        impl Strings for Spells {
            fn strref(&self, n: u32) -> String {
                format!("[{n:x}:<CUSTOM0>|<CUSTOM1>]")
            }
            fn gui(&self, n: u32) -> String {
                format!("g{n:x}")
            }
            fn object_name(&self, id: u32) -> Option<String> {
                Some(format!("n{id:x}"))
            }
            fn spell_known(&self, spell: u32) -> bool {
                spell == 7
            }
            fn tlk(&self, n: u32) -> String {
                format!("t{n:x}")
            }
        }
        let mut log = MessageLog::new(Spells);
        apply(&mut log, &d.message).unwrap();
        assert_eq!(log.lines, vec![(0x80, "[7e24:n1|Saber] ta416 3 (10 - 7 t2011c) tbd43 4 ".to_string())]);
    }

    #[test]
    fn kind_b_builds_data_for_the_74_sub_kinds_the_byte_table_gives_a_case() {
        // The sub-kinds whose byte at + sub - 1 is not the default case's 30.
        let with_data: Vec<u16> = vec![
            0x1, 0x4, 0x5, 0xd, 0x1f, 0x20, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2e, 0x2f, 0x30, 0x32, 0x33, 0x3e, 0x3f,
            0x40, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x5d, 0x5e, 0x6c, 0x7d, 0x7e, 0x7f, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
            0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f, 0x90, 0x91, 0x92, 0x94, 0x95, 0x97, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xb6, 0xb7, 0xca, 0xcc, 0xde,
            0xe3, 0xe4, 0xe9, 0xea,
        ];
        assert_eq!(with_data.len(), 74);
        for sub in 0..=0x120u16 {
            let f = Feedback { sub, item: Some(ItemRef::Class(3)), ..Default::default() };
            assert_eq!(feedback_data(&f).is_some(), with_data.contains(&sub), "sub {sub:#x}");
        }
    }

    #[test]
    fn kind_b_data_follows_the_setters_of_each_case() {
        use DataSlot::{Int, Object, Text};
        let obj = Some(crate::ids::ClientId(0x7f00_0001));
        // 0x3e: the object, then the two integers at indices 0 and 1 (the wire's second and third).
        let f = Feedback { sub: 0x3e, object: obj, ints: [None, Some(5), Some(-6), None], ..Default::default() };
        assert_eq!(feedback_data(&f).unwrap(), vec![Object { index: 0, id: 0x7f00_0001 }, Int { index: 0, value: 5 }, Int { index: 1, value: -6 }]);
        // 0xa3 sets the strings before any integer.
        let f = Feedback {
            sub: 0xa3,
            object2: obj,
            ints: [Some(1), Some(2), Some(3), Some(4)],
            strings: [None, Some(b"a".to_vec()), Some(b"b".to_vec())],
            ..Default::default()
        };
        let d = feedback_data(&f).unwrap();
        assert_eq!(d.len(), 7);
        assert_eq!(d[1], Text { index: 1, text: DataText::Bytes(b"a".to_vec()) });
        assert_eq!(d[2], Text { index: 2, text: DataText::Bytes(b"b".to_vec()) });
        assert_eq!(d[6], Int { index: 3, value: 4 });
        // The apply path records the call.
        let mut log = MessageLog::new(Names);
        let m = ClientFeedback::K0b(Feedback { sub: 0x97, object: obj, ints: [Some(9), None, None, None], ..Default::default() });
        apply(&mut log, &m).unwrap();
        assert_eq!(log.feedback, vec![(0x97, Some(vec![Object { index: 0, id: 0x7f00_0001 }, Int { index: 0, value: 9 }]))]);
        apply(&mut log, &ClientFeedback::K0b(Feedback { sub: 0x2, ..Default::default() })).unwrap();
        assert_eq!(log.feedback[1], (2, None));
    }

    #[test]
    fn kind_b_immunity_is_one_feedback_call_and_no_line() {
        use DataSlot::{Int, Object};
        let frame = [0x50u8, 0x12, 0x0b, 0x3e, 0x00, 0x07, 0x03, 0x00, 0x80, 0x02, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00];
        let d = crate::client::feedback::decode_frame(&frame).unwrap().unwrap();
        assert_eq!(d.consumed as usize, frame.len() - 3);
        let ClientFeedback::K0b(f) = &d.message else { panic!("kind 0xb") };
        assert_eq!((f.sub, f.object.map(|o| o.0), f.ints), (0x3e, Some(0x8000_0307), [None, Some(2), Some(0x200), None]));
        let data = vec![Object { index: 0, id: 0x8000_0307 }, Int { index: 0, value: 2 }, Int { index: 1, value: 0x200 }];
        assert_eq!(steps(&d.message).unwrap(), vec![CcStep::Feedback { sub: 0x3e, data: Some(data.clone()) }]);
        let mut log = MessageLog::new(Names);
        apply(&mut log, &d.message).unwrap();
        assert!(log.lines.is_empty() && log.flags.is_empty());
        assert_eq!(log.feedback, vec![(0x3e, Some(data))]);
    }
}
