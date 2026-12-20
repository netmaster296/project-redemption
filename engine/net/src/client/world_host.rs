//! The client as the world message handlers meet it, step by step (`area_apply`, `module_apply`, `player_list`
//! `creature_create`, `appearance_apply`, `chat_apply`, `levelup_apply`).

use super::read::ClientReader;

/// The app manager.
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
/// g_pRules.
pub const RULES: u32 = 0x00a1_b4d0;
/// OBJECT_INVALID as the client keeps it.
pub const INVALID: u32 = 0x7f00_0000;

/// One argument of a call, as the engine passes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    /// A DWORD (a float's bits, an id, a pointer into the client's objects).
    Int(u32),
    /// A `CExoString *` or `char *` to a text the handler holds: the text (up to its NUL).
    Text(Vec<u8>),
    /// A `CResRef *`: its 16 bytes.
    ResRef([u8; 16]),
    /// A pointer to floats the handler holds (a Vector, an orientation): their bits.
    Floats(Vec<u32>),
    /// A pointer to a local the callee writes or the address of which is all it takes.
    Local,
}

impl Arg {
    /// A text argument as the callee sees it: up to the first NUL (a CExoString read from a message may hold one).
    pub fn text(t: &[u8]) -> Arg {
        Arg::Text(t.split(|&b| b == 0).next().unwrap_or(&[]).to_vec())
    }

    /// A float argument (pushed as its four bytes).
    pub fn float(v: f32) -> Arg {
        Arg::Int(v.to_bits())
    }

    /// A double argument, pushed as two DWORDs (low first): the two `Arg`s.
    pub fn double(v: f64) -> [Arg; 2] {
        let b = v.to_bits();
        [Arg::Int(b as u32), Arg::Int((b >> 32) as u32)]
    }
}

/// The client's memory and the functions the world handlers call.
pub trait WorldHost {
    /// The DWORD, WORD and BYTE at `at` in the client's memory.
    fn read(&mut self, at: u32) -> u32;
    fn read_word(&mut self, at: u32) -> u16;
    fn read_byte(&mut self, at: u32) -> u8;
    /// Stores of the handler.
    fn write(&mut self, at: u32, value: u32);
    fn write_word(&mut self, at: u32, value: u16);
    fn write_byte(&mut self, at: u32, value: u8);
    /// The text of the CExoString at `at` (an object's field), up to its NUL.
    fn text(&mut self, at: u32) -> Vec<u8>;
    /// `CExoString::operator=` into the CExoString at `at` (an object's field; the game's allocator).
    fn set_text(&mut self, at: u32, text: &[u8]);
    /// `CExoString::CExoString` on an object's field: its text pointer and length 0 (an empty string).
    fn empty_text(&mut self, at: u32) {
        self.write(at, 0);
        self.write(at.wrapping_add(4), 0);
    }
    /// A game function called with `this` and its arguments: its return value.
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32;
    /// A game function that returns a float in st0 (`cos`, `sin`): the value as the caller stores it.
    fn call_float(&mut self, f: u32, this: u32, args: &[Arg]) -> f32;
    fn call_string(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, Vec<u8>);
    /// A game function that reads the rest of the message itself: by
    /// default the call alone.
    fn call_reading(&mut self, f: u32, this: u32, args: &[Arg], reader: &mut ClientReader) -> u32 {
        let _ = reader;
        self.call(f, this, args)
    }
    /// The CSWCMessage the handler runs on (the `this` of the calls it makes on the message).
    fn message(&mut self) -> u32;
    fn call_out(&mut self, f: u32, this: u32, args: &[Arg], local: &mut u32) -> u32;
    fn call_resref(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, [u8; 16]);
    /// A call whose [`Arg::Floats`] arguments point at locals of the handler's that the callee reads and may rewrite
    /// : its return value; `out` holds those floats' bits
    /// every `Arg::Floats` argument's in argument order, before the call and after it. By default the call alone (the
    /// callee leaves them).
    fn call_floats(&mut self, f: u32, this: u32, args: &[Arg], out: &mut [u32]) -> u32 {
        let _ = out;
        self.call(f, this, args)
    }
    /// The text `CSWCMessage::ReadCExoLocStringClient` makes of what it read: the string itself, or the
    /// talk table's entry for a string reference (`CTlkTable::Fetch` with the gender).
    fn loc_text(&mut self, loc: &crate::loc::LocWire) -> Vec<u8>;
    /// What `ReadCExoLocStringClient` writes through its two other pointers: the talk table entry's sound resref
    /// (lowercased) and its length DWORD; "" and 0 for a CExoString or a reference the table lacks.
    fn loc_sound(&mut self, loc: &crate::loc::LocWire) -> ([u8; 16], u32) {
        let _ = loc;
        ([0; 16], 0)
    }
}

/// What a `call_string` callee leaves when it writes nothing: "" for an out string (`Arg::Local`), else the in/out
/// string's own text.
pub fn string_before(args: &[Arg]) -> Vec<u8> {
    if args.contains(&Arg::Local) {
        return Vec::new();
    }
    args.iter().find_map(|a| if let Arg::Text(t) = a { Some(t.clone()) } else { None }).unwrap_or_default()
}

/// `CSWCMessage::ReadCExoLocStringClient`: the read and the text.
pub fn read_loc(r: &mut ClientReader, h: &mut impl WorldHost) -> Vec<u8> {
    let loc = r.loc();
    h.loc_text(&loc)
}

/// `CResRef::operator=(const CResRef &)`: the sixteen bytes lowercased (the CRT's `tolower` in the C
/// locale: A to Z only).
pub fn resref_lower(r: [u8; 16]) -> [u8; 16] {
    r.map(|b| b.to_ascii_lowercase())
}

/// Sixteen bytes stored as four DWORDs (a CResRef copied into an object).
pub fn write_resref(h: &mut impl WorldHost, at: u32, r: [u8; 16]) {
    for i in 0..4 {
        h.write(at.wrapping_add(4 * i as u32), u32::from_le_bytes([r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]]));
    }
}

/// `[ + 4]`: the client app (CClientExoApp).
pub fn client_app(h: &mut impl WorldHost) -> u32 {
    let manager = h.read(APP_MANAGER);
    h.read(manager.wrapping_add(4))
}

/// `[[ + 4] + 4]`: the client app's internal (CClientExoAppInternal).
pub fn client_internal(h: &mut impl WorldHost) -> u32 {
    let app = client_app(h);
    h.read(app.wrapping_add(4))
}

pub const VIRTUAL: u32 = 0xf000_0000;

pub mod callee {
    /// CClientExoApp::GetModule: the CSWCModule, or 0.
    pub const GET_MODULE: u32 = 0x0073_f430;
    /// (the client app): makes the module when there is none, and gives it.
    pub const MAKE_MODULE: u32 = 0x0073_f270;
    /// `void_return`, an empty the module load still calls (on the module, then on the in-game
    /// GUI).
    pub const VOID_RETURN: u32 = 0x0062_3320;
    /// CSWCModule::LoadModule: reads the rest of the message itself.
    pub const LOAD_MODULE: u32 = 0x007f_3040;
    /// (the client app), after a module load.
    pub const AFTER_LOAD: u32 = 0x0073_f870;
    /// CClientExoApp::GetInGameGui (the client app).
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    /// (on the message): the client's reply to a module load (a client writer).
    pub const MODULE_LOADED: u32 = 0x0087_a410;
    /// (the client app): module minor 8.
    pub const MODULE_8: u32 = 0x0073_f250;
    pub const TIME_OF_DAY: u32 = 0x0082_ca90;
    pub const CHARACTER_DOWNLOAD: u32 = 0x0082_cc00;
    pub const PAUSE: u32 = 0x0082_ca00;
    pub const UNPAUSE: u32 = 0x0082_ca30;
    /// GetGameObjectArray (the client app) and CGameObjectArray::Delete(id, &object) (on the array).
    pub const OBJECT_ARRAY: u32 = 0x0073_f4b0;
    pub const ARRAY_DELETE: u32 = 0x0053_ded0;
    /// The CRT's `rand`.
    pub const RAND: u32 = 0x0091_eb8b;
    pub const RETURN_ZERO_0XC: u32 = 0x005a_65c0;
    /// C2DA::GetCExoStringEntry(row, &column, &out) (by column name): here loadscreens.2da.
    pub const STRING_ENTRY: u32 = 0x0071_b1d0;
    /// CSWCModule::Update(seconds) (the module).
    pub const MODULE_UPDATE: u32 = 0x007f_3640;
    /// SetClearColor(text).
    pub const SET_CLEAR_COLOR: u32 = 0x0040_7890;
    /// CExoTimers::GetHighResolutionTimer, GetWorldTimer (the client app)
    /// CWorldTimer::GetSnapshotTimeDifference (the timer): the area load takes their difference and drops it.
    pub const HIGH_RESOLUTION_TIMER: u32 = 0x0073_6220;
    pub const WORLD_TIMER: u32 = 0x0073_f3b0;
    pub const SNAPSHOT_DIFFERENCE: u32 = 0x0051_a940;
    /// The global whose +4 the high resolution timer is called on.
    pub const TIMERS: u32 = 0x00a1_b488;
    /// (the client app) before the area's unload.
    pub const BEFORE_UNLOAD: u32 = 0x0073_f8f0;
    /// UpdateScreen(seconds, 0, 0).
    pub const UPDATE_SCREEN: u32 = 0x0040_9ed0;
    /// CSWCArea::UnloadArea and CSWCArea::LoadArea (the area).
    pub const UNLOAD_AREA: u32 = 0x007a_5fa0;
    pub const LOAD_AREA: u32 = 0x007a_2fb0;
    /// CClientExoApp::GetPlayerCreature (the client app).
    pub const PLAYER_CREATURE: u32 = 0x0073_f450;
    /// The CRT's `cos` and `sin` (a double on the stack, the answer in return value; internal calls the second
    /// CSWSCreature::GetRunRate).
    pub const COS: u32 = 0x0091_ea50;
    pub const SIN: u32 = 0x0091_e770;
    /// (the creature) after its position and facing are set.
    pub const CREATURE_PLACED: u32 = 0x0076_cff0;
    /// CSWCArea::ApplyFireAndForgetVisualEffect(effect, x, y, z) (the area; the vector by value).
    pub const FIRE_AND_FORGET: u32 = 0x007a_7ac0;
    pub const AREA_FLAG_ON: u32 = 0x007a_9800;
    pub const AREA_FLAG_OFF: u32 = 0x007a_9830;
    /// CClientExoApp::GetLoadStep(n) (the client app): a load step's BYTE.
    pub const GET_LOAD_STEP: u32 = 0x0074_0c60;
    /// (the client app): the load bar.
    pub const LOAD_BAR: u32 = 0x0074_05d0;
    /// (on the message): the client's answer to the last load stage (a client writer).
    pub const STAGES_DONE: u32 = 0x0087_98a0;
}

/// An in-memory [`WorldHost`] for unit tests: a sparse memory, the calls in order and their answers by function.
#[derive(Debug, Default)]
pub struct Recording {
    pub memory: std::collections::BTreeMap<u32, u8>,
    pub texts: std::collections::BTreeMap<u32, Vec<u8>>,
    pub calls: Vec<(u32, u32, Vec<Arg>)>,
    /// Answers by function, taken in order; the last one repeats; none answers 0.
    pub answers: std::collections::BTreeMap<u32, Vec<u32>>,
    pub floats: std::collections::BTreeMap<u32, f32>,
    /// The text a `call_string` of the function leaves in its out string.
    pub strings: std::collections::BTreeMap<u32, Vec<u8>>,
    /// The DWORDs a `call_out` of the function leaves in its local, in order.
    pub outs: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The CResRef a `call_resref` of the function leaves.
    pub resrefs: std::collections::BTreeMap<u32, [u8; 16]>,
    /// The floats a `call_floats` of the function leaves in its out locals, in order of the calls (none: it leaves
    /// them).
    pub floats_out: std::collections::BTreeMap<u32, Vec<Vec<u32>>>,
    pub stores: Vec<(u32, u32, u8)>,
    pub message: u32,
}

impl Recording {
    pub fn new() -> Recording {
        Recording { message: 0x5e55_0000, ..Recording::default() }
    }

    /// Sets the DWORD at `at`.
    pub fn poke(&mut self, at: u32, value: u32) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.memory.insert(at.wrapping_add(i as u32), b);
        }
    }

    /// The answers `f` gives, in order.
    pub fn answer(&mut self, f: u32, values: &[u32]) {
        self.answers.insert(f, values.to_vec());
    }

    /// The functions called, in order.
    pub fn called(&self) -> Vec<u32> {
        self.calls.iter().map(|c| c.0).collect()
    }

    fn take(&mut self, f: u32) -> u32 {
        match self.answers.get_mut(&f) {
            Some(v) if v.len() > 1 => v.remove(0),
            Some(v) => v.first().copied().unwrap_or(0),
            None => 0,
        }
    }
}

impl WorldHost for Recording {
    fn read(&mut self, at: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|i| self.read_byte(at.wrapping_add(i))))
    }
    fn read_word(&mut self, at: u32) -> u16 {
        u16::from_le_bytes([self.read_byte(at), self.read_byte(at.wrapping_add(1))])
    }
    fn read_byte(&mut self, at: u32) -> u8 {
        self.memory.get(&at).copied().unwrap_or(0)
    }
    fn write(&mut self, at: u32, value: u32) {
        self.stores.push((at, value, 4));
        self.poke(at, value);
    }
    fn write_word(&mut self, at: u32, value: u16) {
        self.stores.push((at, u32::from(value), 2));
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.memory.insert(at.wrapping_add(i as u32), b);
        }
    }
    fn write_byte(&mut self, at: u32, value: u8) {
        self.stores.push((at, u32::from(value), 1));
        self.memory.insert(at, value);
    }
    fn text(&mut self, at: u32) -> Vec<u8> {
        self.texts.get(&at).cloned().unwrap_or_default()
    }
    fn set_text(&mut self, at: u32, text: &[u8]) {
        self.texts.insert(at, text.to_vec());
    }
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        self.calls.push((f, this, args.to_vec()));
        self.take(f)
    }
    fn call_float(&mut self, f: u32, this: u32, args: &[Arg]) -> f32 {
        self.calls.push((f, this, args.to_vec()));
        self.floats.get(&f).copied().unwrap_or(0.0)
    }
    fn call_string(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, Vec<u8>) {
        self.calls.push((f, this, args.to_vec()));
        let found = self.take(f);
        (found, self.strings.get(&f).cloned().unwrap_or_else(|| string_before(args)))
    }
    fn message(&mut self) -> u32 {
        self.message
    }
    fn call_out(&mut self, f: u32, this: u32, args: &[Arg], local: &mut u32) -> u32 {
        self.calls.push((f, this, args.to_vec()));
        if let Some(v) = self.outs.get_mut(&f).and_then(|v| (!v.is_empty()).then(|| v.remove(0))) {
            *local = v;
        }
        self.take(f)
    }
    fn call_resref(&mut self, f: u32, this: u32, args: &[Arg]) -> (u32, [u8; 16]) {
        self.calls.push((f, this, args.to_vec()));
        let given = args.iter().find_map(|a| if let Arg::ResRef(r) = a { Some(*r) } else { None }).unwrap_or([0; 16]);
        (self.take(f), self.resrefs.get(&f).copied().unwrap_or(given))
    }
    fn call_floats(&mut self, f: u32, this: u32, args: &[Arg], out: &mut [u32]) -> u32 {
        self.calls.push((f, this, args.to_vec()));
        if let Some(v) = self.floats_out.get_mut(&f).and_then(|v| (!v.is_empty()).then(|| v.remove(0))) {
            for (o, x) in out.iter_mut().zip(v) {
                *o = x;
            }
        }
        self.take(f)
    }
    fn loc_text(&mut self, loc: &crate::loc::LocWire) -> Vec<u8> {
        match loc {
            crate::loc::LocWire::Text(t) => t.split(|&b| b == 0).next().unwrap_or(&[]).to_vec(),
            crate::loc::LocWire::StrRef { gender, strref } => format!("T{strref:x}.{gender}").into_bytes(),
        }
    }
}
