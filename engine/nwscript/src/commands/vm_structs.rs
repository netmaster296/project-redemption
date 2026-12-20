//! The VM's game-defined structures as CSWVirtualMachineCommands compares them
//! (srv-cre-script-creatures): `GetEqualGameDefinedStructure`, which the VM's EQUAL and
//! NEQUAL on two effects, events, locations or talents call.
//!
//! - **0, an effect**: the two effect ids (the CGameEffect's first QWORD) only, nothing else.
//! - **2, a location** (`operator==(Vector, Vector)` on the positions, then the
//! orientations): the three floats each.
//! - Any other kind: 0.
//!
//! tsl-sim's script host compares its engine values with these (`engine_equal`).

/// The engine structure kinds.
pub const EFFECT: i32 = 0;
pub const EVENT: i32 = 1;
pub const LOCATION: i32 = 2;
pub const TALENT: i32 = 3;

/// An event's lists as the comparison reads them.
#[derive(Clone, Copy, Debug)]
pub struct EventLists<'a> {
    pub integers: &'a [i32],
    pub floats: &'a [f32],
    pub objects: &'a [u32],
    pub strings: &'a [Vec<u8>],
}

/// A talent's fields as the comparison reads them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TalentFields {
    pub kind: i32,
    pub id: i32,
    pub class: u8,
    pub item: u32,
    pub property: i32,
    pub caster_level: u8,
    pub meta: u8,
}

/// One side of a comparison.
#[derive(Clone, Copy, Debug)]
pub enum Structure<'a> {
    /// The effect's id.
    Effect(u64),
    Event(EventLists<'a>),
    Location { position: [f32; 3], orientation: [f32; 3] },
    Talent(TalentFields),
}

/// A CExoString's text up to its NUL.
fn text(s: &[u8]) -> &[u8] {
    &s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())]
}

/// : the integers, floats, objects and strings, each count before its values.
pub fn events_equal(a: &EventLists<'_>, b: &EventLists<'_>) -> bool {
    a.integers == b.integers
        && a.floats.len() == b.floats.len()
        && a.floats.iter().zip(b.floats).all(|(x, y)| x == y)
        && a.objects == b.objects
        && a.strings.len() == b.strings.len()
        // operator!=: blank and blank are equal; else strcmp (a NUL-free slice is its text).
        && a.strings.iter().zip(b.strings).all(|(x, y)| text(x) == text(y))
}

/// operator==(Vector, Vector): each float equal.
pub fn vectors_equal(a: [f32; 3], b: [f32; 3]) -> bool {
    b[0] == a[0] && b[1] == a[1] && b[2] == a[2]
}

/// GetEqualGameDefinedStructure(kind, a, b): 1 when equal. `a` and `b` are of `kind`
/// a pair of another shape (which the VM never passes) is unequal.
pub fn equal(kind: i32, a: &Structure<'_>, b: &Structure<'_>) -> i32 {
    let same = match (kind, a, b) {
        (EFFECT, Structure::Effect(x), Structure::Effect(y)) => x == y,
        (EVENT, Structure::Event(x), Structure::Event(y)) => events_equal(x, y),
        (LOCATION, Structure::Location { position: p, orientation: o }, Structure::Location { position: q, orientation: r }) => vectors_equal(*p, *q) && vectors_equal(*o, *r),
        (TALENT, Structure::Talent(x), Structure::Talent(y)) => x == y,
        _ => false,
    };
    same as i32
}

// --- the other five: CSWVirtualMachineCommands' dispatch table slots for the VM's engine structures --------

/// The bytes allocator is asked for, by kind: a CGameEffect (0x8c), a
/// CScriptEvent (0x34), a CScriptLocation and a CScriptTalent (0x18 each).
pub fn block_size(kind: i32) -> Option<u32> {
    Some(match kind {
        EFFECT => 0x8c,
        EVENT => 0x34,
        LOCATION | TALENT => 0x18,
        _ => return None,
    })
}

/// The label of the struct Save/LoadGameDefinedStructure keep a structure in.
pub const STRUCT_LABEL: &str = "GameDefinedStrct";

/// What the five functions ask of the structures' own code, each the game's call: `H` a structure
/// `S` a CResStruct of the GFF being written or read.
pub trait Structures {
    type H: Copy;
    type S: Copy;
    /// operator new(size) then the kind's constructor (CGameEffect(int with_id), CScriptEvent,
    /// CScriptLocation, CScriptTalent); None when the allocation gives null (no constructor).
    fn construct(&mut self, kind: i32, size: u32, with_id: u32) -> Option<Self::H>;
    /// CGameEffect::CopyEffect(from, 0), CScriptEvent::CopyScriptEvent(from),
    /// CScriptLocation::CopyScriptLocation(from), CScriptTalent::CopyScriptTalent(from) on `to`.
    fn copy(&mut self, kind: i32, to: Self::H, from: Self::H);
    /// ~CGameEffect or ~CScriptEvent (a location's and a talent's are empty: void_return), then
    /// allocator.
    fn destroy(&mut self, kind: i32, it: Self::H);
    /// CResGFF::AddStructToStruct(&out, parent, label, id).
    fn add_struct(&mut self, parent: Self::S, label: &str, id: u32) -> Self::S;
    /// GetStructFromStruct(&out, parent, label): None when it writes nothing.
    fn struct_from_struct(&mut self, parent: Self::S, label: &str) -> Option<Self::S>;
    /// SaveGameEffect (no answer: 1 is the caller's), SaveEvent, SaveLocation, SaveTalent into `s`.
    fn save(&mut self, kind: i32, it: Self::H, s: Self::S) -> i32;
    /// LoadGameEffect (no answer), LoadEvent, LoadLocation, LoadTalent from `s` into `it`.
    fn load(&mut self, kind: i32, it: Self::H, s: Self::S) -> i32;
}

/// Why one of the five has no answer of the game's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructDeclined {
    /// The allocation gave null and the engine calls the copy or the loader on it.
    NullBlock,
    /// LoadGameDefinedStructure's struct is not there: the loaders read the game's uninitialised
    /// CResStruct.
    NoStruct,
}

pub fn create<W: Structures + ?Sized>(w: &mut W, kind: i32) -> Option<W::H> {
    let size = block_size(kind)?;
    w.construct(kind, size, 0)
}

pub fn copy<W: Structures + ?Sized>(w: &mut W, kind: i32, from: W::H) -> Result<Option<W::H>, StructDeclined> {
    let Some(size) = block_size(kind) else { return Ok(None) };
    let to = w.construct(kind, size, 0).ok_or(StructDeclined::NullBlock)?;
    w.copy(kind, to, from);
    Ok(Some(to))
}

pub fn destroy<W: Structures + ?Sized>(w: &mut W, kind: i32, it: Option<W::H>) {
    if let (Some(it), Some(_)) = (it, block_size(kind)) {
        w.destroy(kind, it);
    }
}

pub fn save<W: Structures + ?Sized>(w: &mut W, kind: i32, it: W::H, parent: W::S) -> i32 {
    let s = w.add_struct(parent, STRUCT_LABEL, kind as u32);
    match kind {
        EFFECT => {
            w.save(kind, it, s);
            1
        }
        EVENT | LOCATION | TALENT => w.save(kind, it, s),
        _ => 0,
    }
}

pub fn load<W: Structures + ?Sized>(w: &mut W, kind: i32, parent: W::S) -> Result<(i32, Option<W::H>), StructDeclined> {
    let s = w.struct_from_struct(parent, STRUCT_LABEL);
    let Some(size) = block_size(kind) else { return Ok((0, None)) };
    // Declined before anything is made.
    let s = s.ok_or(StructDeclined::NoStruct)?;
    let it = w.construct(kind, size, (kind == EFFECT) as u32).ok_or(StructDeclined::NullBlock)?;
    let answer = w.load(kind, it, s);
    Ok((if kind == EFFECT { 1 } else { answer }, Some(it)))
}

// --- the VM's glue: the command dispatch, the scripts-run list, the RunScript wrapper ---------------

/// The routine numbers ExecuteCommand takes (the table at CSWVirtualMachineCommands has 0x36d
/// slots).
pub const ROUTINES: i32 = 0x36d;
/// ExecuteCommand's answer for a routine past the table or without a handler (0xfffff82e).
pub const NO_HANDLER: i32 = -2002;

pub fn execute_command(routine: i32, argc: i32, handler: impl FnOnce(i32, i32) -> Option<i32>) -> Option<i32> {
    if routine >= ROUTINES {
        return Some(NO_HANDLER);
    }
    if routine < 0 {
        return None;
    }
    Some(handler(routine, argc).unwrap_or(NO_HANDLER))
}

/// CServerAIMaster's list of the scripts run.
pub const AI_MASTER_SCRIPTS_RUN: usize = 0x60;
/// The separator AppendToScriptsRun puts after each name.
pub const SCRIPTS_RUN_SEPARATOR: &[u8] = b",";

/// A CExoString's text up to its NUL (none for a null buffer).
fn exo_text(s: &tsl_rules::game_effect::Exo) -> &[u8] {
    s.text.as_deref().map_or(&[][..], text)
}

pub fn append_to_scripts_run(list: &tsl_rules::game_effect::Exo, name: &tsl_rules::game_effect::Exo) -> tsl_rules::game_effect::Exo {
    let joined = [exo_text(list), exo_text(name), SCRIPTS_RUN_SEPARATOR].concat();
    let from = tsl_rules::game_effect::Exo { size: joined.len() as u32 + 1, text: Some(joined) };
    tsl_rules::game_effect::exo_assigned(list, &from)
}

pub fn run_script_callback_appends(name: &tsl_rules::game_effect::Exo) -> bool {
    !exo_text(name).is_empty()
}

pub const HOLD_SCRIPT: &[u8] = b"a_createhk47";

pub fn run_script_holds_input(name: &[u8]) -> bool {
    let name = text(name);
    name.windows(HOLD_SCRIPT.len()).any(|w| w == HOLD_SCRIPT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dispatch_and_the_glue() {
        // ExecuteCommand: the slot's handler with (routine, argc); -2002 past the table or empty.
        assert_eq!(execute_command(5, 2, |r, a| Some(r * 10 + a)), Some(52));
        assert_eq!(execute_command(0x36c, 0, |_, _| Some(0)), Some(0));
        assert_eq!(execute_command(0x36d, 0, |_, _| panic!("past the table")), Some(-2002));
        assert_eq!(execute_command(7, 0, |_, _| None), Some(NO_HANDLER));
        assert_eq!(NO_HANDLER as u32, 0xffff_f82e);
        assert_eq!(execute_command(-1, 0, |_, _| panic!("before the table")), None);
        // AppendToScriptsRun: list + name + ",".
        use tsl_rules::game_effect::Exo;
        let none = Exo::default();
        let a = append_to_scripts_run(&none, &Exo::of(b"k_def_spawn01"));
        assert_eq!(a, Exo { text: Some(b"k_def_spawn01,".to_vec()), size: 15 });
        let b = append_to_scripts_run(&a, &Exo::of(b"x"));
        // The 15-byte buffer is too small for "k_def_spawn01,x,": a new one of strlen + 1.
        assert_eq!(b, Exo { text: Some(b"k_def_spawn01,x,".to_vec()), size: 17 });
        // A big enough buffer is kept with its size.
        let big = Exo { text: Some(b"a,".to_vec()), size: 64 };
        assert_eq!(append_to_scripts_run(&big, &Exo::of(b"b")), Exo { text: Some(b"a,b,".to_vec()), size: 64 });
        assert_eq!(append_to_scripts_run(&none, &none).text, Some(b",".to_vec()));
        // RunScriptCallback: only a name that isn't blank.
        assert!(run_script_callback_appends(&Exo::of(b"k_ai_master")));
        assert!(!run_script_callback_appends(&none) && !run_script_callback_appends(&Exo { text: Some(b"\0x".to_vec()), size: 3 }));
        // The RunScript wrapper's hold-off: strstr, case-sensitive, up to the NUL.
        assert!(run_script_holds_input(b"a_createhk47") && run_script_holds_input(b"xa_createhk47b"));
        assert!(!run_script_holds_input(b"A_CREATEHK47") && !run_script_holds_input(b"a_create\0hk47") && !run_script_holds_input(b""));
    }

    fn event<'a>(integers: &'a [i32], floats: &'a [f32], objects: &'a [u32], strings: &'a [Vec<u8>]) -> Structure<'a> {
        Structure::Event(EventLists { integers, floats, objects, strings })
    }

    #[test]
    fn effects_are_equal_by_their_id_alone() {
        assert_eq!(equal(EFFECT, &Structure::Effect(0x1_0000_0005), &Structure::Effect(0x1_0000_0005)), 1);
        // The high dword counts too (two dwords compared).
        assert_eq!(equal(EFFECT, &Structure::Effect(0x1_0000_0005), &Structure::Effect(5)), 0);
    }

    #[test]
    fn events_compare_their_lists_not_their_type() {
        let s = vec![b"a".to_vec(), Vec::new()];
        let t = vec![b"a\0junk".to_vec(), b"\0".to_vec()];
        assert_eq!(equal(EVENT, &event(&[1, 2], &[0.5], &[7], &s), &event(&[1, 2], &[0.5], &[7], &t)), 1);
        assert_eq!(equal(EVENT, &event(&[1, 2], &[], &[], &[]), &event(&[1], &[], &[], &[])), 0);
        assert_eq!(equal(EVENT, &event(&[], &[f32::NAN], &[], &[]), &event(&[], &[f32::NAN], &[], &[])), 0);
        assert_eq!(equal(EVENT, &event(&[], &[0.0], &[], &[]), &event(&[], &[-0.0], &[], &[])), 1);
        assert_eq!(equal(EVENT, &event(&[], &[], &[1], &[]), &event(&[], &[], &[2], &[])), 0);
        assert_eq!(equal(EVENT, &event(&[], &[], &[], &[b"A".to_vec()]), &event(&[], &[], &[], &[b"a".to_vec()])), 0);
    }

    /// The calls the five make, recorded (a structure is its call number).
    #[derive(Default)]
    struct Log {
        calls: Vec<String>,
        fail_new: bool,
        no_struct: bool,
    }

    impl Structures for Log {
        type H = u32;
        type S = u32;
        fn construct(&mut self, kind: i32, size: u32, with_id: u32) -> Option<u32> {
            self.calls.push(format!("new {size:#x} kind {kind} id {with_id}"));
            (!self.fail_new).then_some(self.calls.len() as u32)
        }
        fn copy(&mut self, kind: i32, to: u32, from: u32) {
            self.calls.push(format!("copy {kind} {to} <- {from}"));
        }
        fn destroy(&mut self, kind: i32, it: u32) {
            self.calls.push(format!("destroy {kind} {it}"));
        }
        fn add_struct(&mut self, parent: u32, label: &str, id: u32) -> u32 {
            self.calls.push(format!("add {parent} {label} {id}"));
            100
        }
        fn struct_from_struct(&mut self, parent: u32, label: &str) -> Option<u32> {
            self.calls.push(format!("get {parent} {label}"));
            (!self.no_struct).then_some(200)
        }
        fn save(&mut self, kind: i32, it: u32, s: u32) -> i32 {
            self.calls.push(format!("save {kind} {it} {s}"));
            7
        }
        fn load(&mut self, kind: i32, it: u32, s: u32) -> i32 {
            self.calls.push(format!("load {kind} {it} {s}"));
            9
        }
    }

    #[test]
    fn the_five_by_kind() {
        let mut w = Log::default();
        assert_eq!(create(&mut w, EFFECT), Some(1));
        assert_eq!(create(&mut w, EVENT), Some(2));
        assert_eq!((create(&mut w, LOCATION), create(&mut w, TALENT), create(&mut w, 4), create(&mut w, -1)), (Some(3), Some(4), None, None));
        assert_eq!(w.calls, ["new 0x8c kind 0 id 0", "new 0x34 kind 1 id 0", "new 0x18 kind 2 id 0", "new 0x18 kind 3 id 0"]);
        let mut w = Log::default();
        assert_eq!(copy(&mut w, TALENT, 77), Ok(Some(1)));
        assert_eq!(copy(&mut w, 9, 77), Ok(None));
        assert_eq!(w.calls, ["new 0x18 kind 3 id 0", "copy 3 1 <- 77"]);
        let mut w = Log::default();
        destroy(&mut w, EVENT, Some(5));
        destroy(&mut w, EVENT, None);
        destroy(&mut w, 4, Some(5));
        assert_eq!(w.calls, ["destroy 1 5"]);
        // Save: the struct (id = kind) even for an unknown kind; an effect answers 1.
        let mut w = Log::default();
        assert_eq!((save(&mut w, EFFECT, 3, 50), save(&mut w, LOCATION, 3, 50), save(&mut w, 6, 3, 50)), (1, 7, 0));
        assert_eq!(w.calls, ["add 50 GameDefinedStrct 0", "save 0 3 100", "add 50 GameDefinedStrct 2", "save 2 3 100", "add 50 GameDefinedStrct 6"]);
        // Load: CGameEffect(1) for an effect; the lookup for every kind.
        let mut w = Log::default();
        assert_eq!(load(&mut w, EFFECT, 50), Ok((1, Some(2))));
        assert_eq!(load(&mut w, EVENT, 50), Ok((9, Some(5))));
        assert_eq!(load(&mut w, 4, 50), Ok((0, None)));
        assert_eq!(w.calls, ["get 50 GameDefinedStrct", "new 0x8c kind 0 id 1", "load 0 2 200", "get 50 GameDefinedStrct", "new 0x34 kind 1 id 0", "load 1 5 200", "get 50 GameDefinedStrct"]);
        let mut w = Log { no_struct: true, ..Log::default() };
        assert_eq!(load(&mut w, TALENT, 50), Err(StructDeclined::NoStruct));
        assert_eq!(load(&mut w, 4, 50), Ok((0, None)));
        let mut w = Log { fail_new: true, ..Log::default() };
        assert_eq!(copy(&mut w, EFFECT, 1), Err(StructDeclined::NullBlock));
        assert_eq!(create(&mut w, EFFECT), None);
    }

    #[test]
    fn locations_and_talents() {
        let l = |x: f32| Structure::Location { position: [x, 2.0, 3.0], orientation: [1.0, 0.0, 0.0] };
        assert_eq!(equal(LOCATION, &l(1.0), &l(1.0)), 1);
        assert_eq!(equal(LOCATION, &l(1.0), &l(1.5)), 0);
        assert_eq!(equal(LOCATION, &l(f32::NAN), &l(f32::NAN)), 0);
        let t = TalentFields { kind: 0, id: 9, class: 0, item: 0x7f00_0000, property: -1, caster_level: 0, meta: 0xff };
        assert_eq!(equal(TALENT, &Structure::Talent(t), &Structure::Talent(t)), 1);
        assert_eq!(equal(TALENT, &Structure::Talent(t), &Structure::Talent(TalentFields { meta: 0, ..t })), 0);
        // An unknown kind is never equal.
        assert_eq!(equal(4, &Structure::Effect(1), &Structure::Effect(1)), 0);
    }
}
