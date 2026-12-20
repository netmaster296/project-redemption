//! How many bytes the game's client handler consumes from a server-to-player frame, applying
//! nothing.
//!
//! `HandleServerToPlayerMessage` sets the read state over the frame's body (the bytes
//! after 'P', the major and the minor) and calls one handler by major; the handler reads what it
//! reads. `consumed` replays those reads: for each (major, minor) it parses far enough to say
//! where the read position ends. The DLL's `client_decode` shadow compares that with the
//! position the game's handler left, and the tests with the recorded
//! frames.
//!
//! The rules:
//!
//! - **Nothing is guessed.** Anything not decoded is `NotDecoded` with a reason that names the
//! shape (the stats count them by reason). That includes every shape whose reads depend on
//! something the frame doesn't say: the baseitems 2DA (an item's look), or the client's own
//! objects (a door's 0x10 bit is read only when the client has the door). A [`ClientView`]
//! answers the second kind when the caller can look; without one the shape is `NotDecoded`.
//! - **A frame whose reads run past its end is `Short`**, not predicted: the game's handlers
//! give up at their own overflow tests, and where the position stops depends on which test
//! fires.
//! - **The unit is the whole frame**, as the game's: a GameObjUpdate is a loop of records, and
//! a record the game's handler reads short or long leaves the next one misread, so one
//! `NotDecoded` record makes the frame `NotDecoded` (the reason names the record).
//!
//! Nothing here panics; the only allocations are a string's text, read and dropped, and the
//! typed records' values (a frame's 'A' and 'D' records, which `decode` keeps).

use std::cell::RefCell;

use super::decode::{Record, RecordValue, read_update};
use super::read::ClientReader;
use super::world::Deletion;
use crate::ids::{ClientId, OBJECT_INVALID};
use crate::update::{Appearance, CreateBody, EquipRecord, EquippedItem, ItemDetails, ItemLook};

/// Where the 5/1 loop leaves the records it reads (`None`: only the length matters).
pub(super) type Sink<'a> = Option<&'a mut Vec<Record>>;

/// What the game's handler does with a frame's body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Consumed {
    /// It reads exactly this many bytes of the body (the position it leaves).
    Bytes(u32),
    /// It reads this many bytes, or the whole body: the handler skips the rest
    /// when the client's state says so (4/1, when the client has no module or the area does not
    /// load).
    BytesOrAll(u32),
    /// A read went past the end of the frame.
    Short,
    /// Not decoded: why (a stable text; the stats key).
    NotDecoded(&'static str),
}

impl Consumed {
    /// Whether the position the game left (for a body of `body_len` bytes) is one this allows.
    /// `None` for `Short` and `NotDecoded`, which predict nothing.
    pub fn agrees(&self, position: u32, body_len: u32) -> Option<bool> {
        match *self {
            Consumed::Bytes(n) => Some(n == position),
            Consumed::BytesOrAll(n) => Some(n == position || body_len == position),
            Consumed::Short | Consumed::NotDecoded(_) => None,
        }
    }
}

/// What the client knows, for the shapes whose reads depend on it. Every answer is `None` by
/// default, which makes the shape `NotDecoded`. The DLL answers what it can look up; a test
/// answers with a fixed value.
pub trait ClientView {
    /// `CClientExoApp::GetCreatureByGameObjectID(id)` finds a creature (`id` as sent).
    fn creature_known(&self, _id: u32) -> Option<bool> {
        None
    }
    /// The client has a module with an area.
    fn area_loaded(&self) -> Option<bool> {
        None
    }
    /// (the door by id) finds a door.
    fn door_known(&self, _id: u32) -> Option<bool> {
        None
    }
    /// The trigger by id exists and its is set (the 0x10 bit of its 'U' record reads a
    /// BOOL only then).
    fn trigger_trapped(&self, _id: u32) -> Option<bool> {
        None
    }
    /// What the client's base item array (`CSWBaseItemArray::GetBaseItem`, from baseitems.2da)
    /// says of a base item; None when it has no such row (the handler would read a null).
    fn base_item(&self, _base: u32) -> Option<BaseItemShape> {
        None
    }
}

/// The two fields of a base item the item readers branch on (baseitems.2da's columns, as the
/// game's `CSWBaseItemArray::Load` stores them: "ModelType" as a BYTE and
/// "ItemType" as a BYTE of the 200-byte row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseItemShape {
    /// The BYTE is 1: the look carries two more BYTEs (variations).
    pub variations: bool,
    /// The BYTE is in 0x1f..=0x26: the item's details start with a WORD.
    pub upgrade_word: bool,
}

impl BaseItemShape {
    /// From the two columns' values (each stored as a BYTE: the low 8 bits).
    pub fn from_columns(model_type: i64, item_type: i64) -> BaseItemShape {
        BaseItemShape { variations: model_type as u8 == 1, upgrade_word: (0x1f..=0x26).contains(&(item_type as u8)) }
    }
}

/// The view that knows nothing.
pub struct NoView;
impl ClientView for NoView {}

/// A view that answers every question the same way (tests).
pub struct Everything(pub bool);
impl ClientView for Everything {
    fn creature_known(&self, _id: u32) -> Option<bool> {
        Some(self.0)
    }
    fn area_loaded(&self) -> Option<bool> {
        Some(self.0)
    }
    fn door_known(&self, _id: u32) -> Option<bool> {
        Some(self.0)
    }
    fn trigger_trapped(&self, _id: u32) -> Option<bool> {
        Some(self.0)
    }
}

/// An object id without bit 31 (the client's object array stores it so).
const ID_MASK: u32 = 0x7fff_ffff;

/// The view a GameObjUpdate loop reads through: what the frame's own 'A' records have created
/// (the game's handler creates them before reading the records that follow), else the caller's
/// view of the client.
struct Seen<'a> {
    view: &'a dyn ClientView,
    creatures: RefCell<Vec<u32>>,
    doors: RefCell<Vec<u32>>,
    triggers: RefCell<Vec<(u32, bool)>>,
}

impl<'a> Seen<'a> {
    fn new(view: &'a dyn ClientView) -> Self {
        Seen { view, creatures: RefCell::default(), doors: RefCell::default(), triggers: RefCell::default() }
    }
}

impl ClientView for Seen<'_> {
    fn creature_known(&self, id: u32) -> Option<bool> {
        if self.creatures.borrow().contains(&(id & ID_MASK)) { Some(true) } else { self.view.creature_known(id) }
    }
    fn area_loaded(&self) -> Option<bool> {
        self.view.area_loaded()
    }
    fn door_known(&self, id: u32) -> Option<bool> {
        if self.doors.borrow().contains(&(id & ID_MASK)) { Some(true) } else { self.view.door_known(id) }
    }
    fn base_item(&self, base: u32) -> Option<BaseItemShape> {
        self.view.base_item(base)
    }
    fn trigger_trapped(&self, id: u32) -> Option<bool> {
        match self.triggers.borrow().iter().rev().find(|t| t.0 == id & ID_MASK) {
            Some(&(_, trapped)) => Some(trapped),
            None => self.view.trigger_trapped(id),
        }
    }
}

/// Why a decoder stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    Not(&'static str),
    Short,
}

pub(super) type Res<T = ()> = Result<T, Stop>;

/// How the handler ends when it reads as the layout says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Exact,
    /// Or skips the rest, by the client's state.
    OrAll,
}

/// The consumed length of a whole server-to-player frame (the 'P', major and minor included),
/// with no view of the client.
pub fn consumed(frame: &[u8]) -> Consumed {
    consumed_with(frame, &NoView)
}

/// `consumed`, with a view of the client for the shapes that depend on it.
pub fn consumed_with(frame: &[u8], view: &dyn ClientView) -> Consumed {
    run(frame, view, None)
}

/// The one reading of a frame: `consumed_with` drops the records the 5/1 loop reads, the typed
/// decoder (`decode.rs`) keeps them in `sink`, so the two cannot disagree on a length.
pub(super) fn run(frame: &[u8], view: &dyn ClientView, sink: Sink) -> Consumed {
    if frame.len() < 3 {
        return Consumed::NotDecoded("a frame shorter than its header");
    }
    // The dispatcher reads nothing for another first byte ('S' and the like).
    if frame[0] != b'P' {
        return Consumed::Bytes(0);
    }
    let mut r = ClientReader::new(&frame[3..]);
    let end = match handler(frame[1], frame[2], &mut r, view, sink) {
        Ok(end) => end,
        Err(Stop::Not(why)) => return Consumed::NotDecoded(why),
        Err(Stop::Short) => return Consumed::Short,
    };
    if r.overflowed() || r.wild() {
        return Consumed::Short;
    }
    match end {
        End::Exact => Consumed::Bytes(r.position()),
        End::OrAll => Consumed::BytesOrAll(r.position()),
    }
}

/// A short read: the reader's own overflow test, which every handler makes.
pub(super) fn check(r: &ClientReader) -> Res {
    if r.overflowed() || r.wild() { Err(Stop::Short) } else { Ok(()) }
}

/// Bytes between the position and the end (0 when past it).
pub(super) fn left(r: &ClientReader) -> u32 {
    r.size().saturating_sub(r.position())
}

/// A repeat count the frame cannot hold (each entry is at least `each` bytes) is a short frame;
/// it also keeps a corrupt count from driving a long loop.
pub(super) fn fits(r: &ClientReader, count: u32, each: u32) -> Res {
    if count.saturating_mul(each) > left(r) { Err(Stop::Short) } else { Ok(()) }
}

/// Runs `f`, then checks for a short read.
fn reads(r: &mut ClientReader, f: impl FnOnce(&mut ClientReader)) -> Res {
    f(r);
    check(r)
}

pub(super) fn floats(r: &mut ClientReader, n: u32) {
    for _ in 0..n {
        r.float();
    }
}

fn handler(major: u8, minor: u8, r: &mut ClientReader, view: &dyn ClientView, sink: Sink) -> Res<End> {
    let exact = |res: Res| res.map(|()| End::Exact);
    match major {
        // ServerStatus: HandleServerToPlayerServerStatus reads nothing for any minor.
        0x01 => Ok(End::Exact),
        0x02 => exact(login(minor, r)),
        0x03 => module(minor, r),
        0x04 => area(minor, r),
        0x05 => exact(game_object_update(minor, r, view, sink)),
        // Chat.
        0x09 => exact(chat(minor, r)),
        0x0a => exact(player_list(minor, r)),
        // GuiInventory: minor 1 reads a BYTE.
        0x0d => exact(if minor == 1 { reads(r, |r| _ = r.byte()) } else { Ok(()) }),
        // Inventory: the item's id, then what the minor says.
        0x0c => exact(inventory(minor, r)),
        0x0e => exact(party(minor, r)),
        // CharList (return_false), Dialog, QuickChat and PlayModuleCharacterList (return_true)
        // read nothing.
        0x11 | 0x14 | 0x16 | 0x31 => Ok(End::Exact),
        // ClientSideMessage: feedback::read, the typed decoder.
        0x12 => exact(reads(r, |r| _ = super::feedback::read(minor, r))),
        0x17 => exact(sound(minor, r)),
        // The handler internal calls HandleServerToPlayerGuiContainerObjectMessage: an object id
        // and a BYTE for minor 1, nothing for the others.
        // The label "Item_Property" (the handler internal calls HandleServerToPlayerCheatMessage
        // ): an item's cast-spell properties, active and uses left.
        0x18 => exact(item_properties(minor, r)),
        // The label "GuiContainer" (the handler internal calls HandleServerToPlayerGuiInfoPopupMessage
        // ): a container to open, and whether it holds anything.
        0x19 => exact(reads(r, |r| _ = (r.client_object(), r.dword()))),
        0x1a => exact(if minor == 1 { reads(r, |r| _ = (r.client_object(), r.byte())) } else { Ok(()) }),
        0x1c => exact(journal(minor, r)),
        0x22 => exact(projectile(minor, r)),
        0x2c => exact(load_bar(minor, r)),
        // GuiTimingEvent: a DWORD, whatever the minor.
        0x2f => exact(reads(r, gui_timing_event)),
        // CustomToken.
        0x32 => exact(custom_token(minor, r)),
        0x24 => exact(popup_panel(minor, r)),
        0x28 => exact(ambient(minor, r)),
        0x15 => exact(character_sheet(minor, r)),
        0x2b => exact(character_download(minor, r)),
        0x30 => exact(if minor == 1 {
            let set = r.boolean();
            if set != 0 {
                r.dword();
                r.byte();
            }
            check(r)
        } else {
            Ok(())
        }),
        _ => Err(Stop::Not("a major without a decoder")),
    }
}

// --- 3: Module --------------------------------------------------------------

fn module(minor: u8, r: &mut ClientReader) -> Res<End> {
    let exact = |res: Res| res.map(|()| End::Exact);
    match minor {
        // LoadModule: the module's name, its title, the minutes per hour
        // BYTE, the HAK and the start-movie resrefs. The handler skips the rest
        // before any read when the login flag is clear, and the reads
        // happen whether or not the load then succeeds.
        1 => {
            r.exo_string();
            r.loc();
            r.byte();
            r.resref(16);
            r.resref(16);
            check(r)?;
            Ok(End::OrAll)
        }
        _ => exact(module_other(minor, r)),
    }
}

fn module_other(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // : a BYTE of flags; then for 1 a BYTE (and a DWORD when it is 3 or 4), for
        // 2, 4 and 8 a BYTE each, for 0x10 a DWORD.
        3 => {
            let flags = r.byte();
            if flags & 1 != 0 && matches!(r.byte(), 3 | 4) {
                r.dword();
            }
            for bit in [2, 4, 8] {
                if flags & bit != 0 {
                    r.byte();
                }
            }
            if flags & 0x10 != 0 {
                r.dword();
            }
            check(r)
        }
        6 | 8 | 0xb => Ok(()),
        // (the character download): two names, a DWORD size and that many raw bytes.
        0xa => {
            r.loc();
            r.loc();
            let n = r.dword();
            check(r)?;
            r.blob(n);
            check(r)
        }
        0xc => reads(r, |r| _ = r.boolean()),
        0xd => reads(r, |r| _ = r.byte()),
        0xe => reads(r, |r| _ = r.exo_string()),
        // The switch's default: nothing read.
        _ => Ok(()),
    }
}

// --- 9: Chat -----------------------------------------------------------------

/// reads: the speaker (not for minor 5); for 0xb and 0xc the listener, a loc string, a 16-byte voice
/// resref, an object and an INT; for 8, 9, 0xa and 0xf a string reference DWORD; for the others a CExoString; then for
/// 2, 4 and 6 three FLOATs and two loc strings. The handler asks the overflow test only after all of them (the voiced
/// minors may end early, after their INT, on an empty text with an INT of 1: nothing is left to read then).
fn chat(minor: u8, r: &mut ClientReader) -> Res {
    if minor != 5 {
        r.client_object();
    }
    match minor {
        0xb | 0xc => {
            r.client_object();
            r.loc();
            r.resref(16);
            r.client_object();
            r.dword();
        }
        8 | 9 | 0xa | 0xf => _ = r.dword(),
        _ => _ = r.exo_string(),
    }
    if matches!(minor, 2 | 4 | 6) {
        floats(r, 3);
        r.loc();
        r.loc();
    }
    check(r)
}

// --- 4: Area -----------------------------------------------------------------

fn area(minor: u8, r: &mut ClientReader) -> Res<End> {
    match minor {
        // The area: a BYTE (1: and a CExoString), 4 FLOATs and a BOOL, then LoadArea. The
        // handler skips the rest when the client has no module, no area, or
        // LoadArea fails; otherwise it leaves the area's lists unread (the dispatcher logs an
        // underflow).
        1 => {
            if r.byte() == 1 {
                r.exo_string();
            }
            floats(r, 4);
            r.boolean();
            check(r)?;
            Ok(End::OrAll)
        }
        // A fire-and-forget visual effect: a WORD and 3 FLOATs.
        2 => reads(r, |r| {
            r.word();
            floats(r, 3);
        })
        .map(|()| End::Exact),
        // A BYTE, a BOOL and a BYTE.
        4 => reads(r, |r| {
            r.byte();
            r.boolean();
            r.byte();
        })
        .map(|()| End::Exact),
        _ => Ok(End::Exact),
    }
}

// --- 5: GameObjUpdate ------------------------------------------------------------------------

fn game_object_update(minor: u8, r: &mut ClientReader, view: &dyn ClientView, sink: Sink) -> Res {
    match minor {
        1 => records(r, view, sink),
        2 | 6 | 7 => reads(r, |r| _ = r.client_object()),
        3 => visual_effect(r),
        // 8 creates an item (CreateItem).
        // 5/8: an item as the 'A' record's 6 creates it.
        8 => item_record(r, view),
        _ => Ok(()),
    }
}

/// 5/3: an object id, the effect WORD and 3 FLOATs; a beam adds two object ids
/// 2 BYTEs and 3 FLOATs, and a FLOAT more when the first id is OBJECT_INVALID.
fn visual_effect(r: &mut ClientReader) -> Res {
    let first = r.client_object();
    let effect = r.word();
    floats(r, 3);
    check(r)?;
    if is_beam(effect) {
        r.client_object();
        r.client_object();
        r.byte();
        r.byte();
        floats(r, 3);
        if first == OBJECT_INVALID {
            r.float();
        }
    }
    check(r)
}

pub fn gui_timing_event(r: &mut ClientReader) {
    if r.overflowed() {
        return;
    }
    r.dword();
}

pub fn is_beam(effect: u16) -> bool {
    matches!(
        effect,
        0x7f5 | 0x7f6 | 0x1770 | 0x7ea | 0x7eb | 0x7ec | 0x801 | 0x802 | 0x803 | 0x804 | 0x805 | 0xfc5 | 0x7ed | 0x80d | 0x811 | 0x812 | 0x814 | 0x815
    )
}

/// The loop of `HandleServerToPlayerGameObjectUpdate`: while bytes are left, a BYTE
/// kind and the kind's record handler; a kind it doesn't know ends the loop. The handlers'
/// results are ignored. 'A', 'D', 'U' and 'W' are typed (decode.rs); 'G', 'I' and 'P' keep their
/// length.
fn records(r: &mut ClientReader, view: &dyn ClientView, mut sink: Sink) -> Res {
    // The caller looks at the client before the handler runs, so what an earlier 'A' record of
    // this frame creates is answered here.
    let seen = Seen::new(view);
    let view = &seen;
    while r.underflowed() {
        let start = r.position();
        let kind = r.byte();
        check(r)?;
        let mut value = RecordValue::Other;
        match kind {
            b'A' => {
                let (object_type, id, body) = create_record(r, &seen)?;
                value = RecordValue::Create { object_type, id, body };
            }
            b'D' => value = RecordValue::Delete(delete_record(r)?),
            b'G' => inventory_record(r, view)?,
            b'I' => player_record(r, view)?,
            b'P' => {
                if let Some((id, a)) = appearance_record(r, view)? {
                    value = RecordValue::Appearance { id, value: Box::new(a) };
                }
            }
            b'U' => value = RecordValue::Update(Box::new(read_update(r, view)?)),
            // : the stage and the stage count (the handler turns a count of 0 into 1; the
            // values kept are the wire's).
            b'W' => {
                let (stage, stages) = (r.byte(), r.byte());
                check(r)?;
                value = RecordValue::Trailer { stage, stages };
            }
            _ => return Ok(()),
        }
        if let Some(out) = sink.as_deref_mut() {
            out.push(Record { kind, start, consumed: r.position() - start, value });
        }
    }
    Ok(())
}

/// 'A': a BYTE object type, then the type's creation, kept as the writer's body
/// (`update::CreateBody`) with the id as the wire has it. All reads are made before the handler
/// looks at the client, except the trigger's points and the item's. An object type the dispatcher
/// does not know reads nothing more (`CreateBody::Other`, and no id: `ClientId::INVALID`).
///
/// Where the wire holds more than the writer's struct, the struct has the canonical form (the
/// BOOLs the game tests by their first byte are `bool`s where the writer's field is one; see
/// decode.rs, "What does not round trip").
fn create_record(r: &mut ClientReader, seen: &Seen) -> Res<(u8, ClientId, CreateBody)> {
    let object_type = r.byte();
    let (id, body) = match object_type {
        // Placeable: the id, a name, a BOOL, a DWORD, a WORD and 8 BOOLs (the last
        // says whether the placeable has a description).
        9 => {
            let id = ClientId(r.client_object());
            let name = r.loc();
            let hostile = r.boolean_raw() & 0xff != 0;
            let appearance = r.dword();
            let word_d8 = r.word();
            let mut bools = [0u32; 7];
            for b in &mut bools {
                *b = r.boolean_raw();
            }
            let described = r.boolean_raw() & 0xff != 0;
            check(r)?;
            (id, CreateBody::Placeable { name, hostile, appearance, word_d8, bools, described })
        }
        // Creature: the id, the in-party BYTE, a position and a facing (6 FLOATs)
        // and the WORD (`SetInParty(byte == 1)`).
        5 => {
            let id = ClientId(r.client_object());
            let flag_11ac = r.byte() == 1;
            let position = [r.float_bits(), r.float_bits(), r.float_bits()];
            let orientation = [r.float_bits(), r.float_bits(), r.float_bits()];
            let animation = r.word();
            check(r)?;
            seen.creatures.borrow_mut().push(id.raw() & ID_MASK);
            (id, CreateBody::Creature { flag_11ac, position, orientation, animation })
        }
        // Item: the id, the look and the details.
        6 => {
            let (id, look, details) = item_typed(r, seen)?;
            (id, CreateBody::Item { look, details })
        }
        // Trigger.
        7 => trigger_record(r, seen)?,
        // Door: the id, a BOOL, a BYTE (and a second when it is 0), a name, a
        // BOOL, a WORD, 5 BOOLs and a second name; all read before the client is asked anything.
        10 => {
            let id = ClientId(r.client_object());
            let bool_410 = r.boolean_raw();
            let byte_2e0 = r.byte();
            let byte_2e1 = if byte_2e0 == 0 { r.byte() } else { 0 };
            let name = r.loc();
            let hostile = r.boolean_raw() & 0xff != 0;
            let word_d8 = r.word();
            let bool_304 = r.boolean_raw();
            let bool_308 = r.boolean_raw();
            let bool_fc = r.boolean_raw();
            let bool_228 = r.boolean_raw();
            let linked = r.boolean_raw();
            let text_418 = r.loc();
            check(r)?;
            seen.doors.borrow_mut().push(id.raw() & ID_MASK);
            (id, CreateBody::Door { bool_410, byte_2e0, byte_2e1, name, hostile, word_d8, bool_304, bool_308, bool_fc, bool_228, linked, text_418 })
        }
        // Area of effect: an id, an INT and an id.
        11 => {
            let id = ClientId(r.client_object());
            let dword_26c = r.dword();
            let object_28c = ClientId(r.client_object()).server().raw();
            check(r)?;
            (id, CreateBody::AreaOfEffect { dword_26c, object_28c })
        }
        // The if-chain's else: nothing read.
        _ => {
            check(r)?;
            (ClientId::INVALID, CreateBody::Other)
        }
    };
    Ok((object_type, id, body))
}

/// The trigger's creation: the id, a name, 2 BOOLs and a BYTE (the cursor); with the first BOOL a
/// BOOL and a BYTE; a FLOAT, a second name and the point count BYTE. The handler returns there on
/// a short frame. The points (3 FLOATs each) are read only once `AddExternalObject` accepted the
/// id; it refuses an id that has any of 0x7f000000's bits and is not above 0x7f000000
/// which no server id is, but a frame with one is not predicted.
fn trigger_record(r: &mut ClientReader, seen: &Seen) -> Res<(ClientId, CreateBody)> {
    let id = ClientId(r.client_object());
    let name = r.loc();
    let trapped = r.boolean_raw();
    let model = trapped & 0xff != 0;
    let bool_2f4 = r.boolean_raw();
    let byte_33c = r.byte();
    let (mut hostile, mut byte_314) = (false, 0);
    if model {
        hostile = r.boolean_raw() & 0xff != 0;
        byte_314 = r.byte();
    }
    let float_324 = r.float_bits();
    let text_34c = r.loc();
    let points = r.byte();
    check(r)?;
    let masked = id.raw() & ID_MASK;
    if id.raw() & 0x7f00_0000 != 0 && masked <= 0x7f00_0000 {
        return Err(Stop::Not("5/1 'A' trigger with an id the object array refuses"));
    }
    fits(r, u32::from(points), 12)?;
    let vertices: Vec<[u32; 3]> = (0..points).map(|_| [r.float_bits(), r.float_bits(), r.float_bits()]).collect();
    check(r)?;
    // The new trigger's is set exactly when the first BOOL was (its 'U' record's 0x10
    // bit then reads a BOOL).
    seen.triggers.borrow_mut().push((masked, model));
    let body = CreateBody::Trigger { name, trapped, bool_2f4, byte_33c, hostile, byte_314, float_324, text_34c, vertex_count: u32::from(points), vertices };
    Ok((id, body))
}

/// 'D': a BYTE object type, then its handler's reads, all made before the
/// handler looks anything up. An object type the dispatcher does not know reads nothing more
/// (no id: `ClientId::INVALID`).
fn delete_record(r: &mut ClientReader) -> Res<Deletion> {
    let object_type = r.byte();
    let mut d = Deletion { object_type, id: ClientId::INVALID, fields: [0; 4] };
    match object_type {
        // Creature: id, BOOL, BOOL, DWORD, BOOL.
        5 => {
            d.id = ClientId(r.client_object());
            d.fields = [r.boolean_raw(), r.boolean_raw(), r.dword(), r.boolean_raw()];
        }
        // Item: id, BOOL.
        6 => {
            d.id = ClientId(r.client_object());
            d.fields[0] = r.boolean_raw();
        }
        // Trigger (HandleServerToPlayerTriggerUpdate_Delete): id, BYTE.
        7 => {
            d.id = ClientId(r.client_object());
            d.fields[0] = u32::from(r.byte());
        }
        10 | 11 => d.id = ClientId(r.client_object()),
        // Placeable: id, BOOL, BOOL, DWORD.
        9 => {
            d.id = ClientId(r.client_object());
            d.fields = [r.boolean_raw(), r.boolean_raw(), r.dword(), 0];
        }
        _ => {}
    }
    check(r)?;
    Ok(d)
}

/// 'P': a BYTE 5, then the appearance. The
/// handler reads the id and the flags WORD, and the rest only when the client knows the creature
/// and has an area; the equipment part needs the item layouts. The values, in the writer's struct
/// (`update::Appearance`, its `id` in the server form; the id as sent is the first of the pair):
/// None for a first BYTE other than 5 and for an
/// equipment entry of a kind other than 'A' or 'D' (the handler reads its id, slot and BOOL and
/// nothing more, which the writer's `EquipRecord` cannot say). The canonical forms (decode.rs, "What
/// does not round trip"): `flags` is the WORD as sent (the writer's 0xffffffff of a full block
/// comes back 0xffff, which writes the same WORD); a 'D' entry's id is not kept (the writer sends
/// OBJECT_INVALID; the handler only remembers it as the last id read); an item's details keep the
/// canonical name BOOL and mask (`item_details`).
fn appearance_record(r: &mut ClientReader, view: &dyn ClientView) -> Res<Option<(ClientId, Appearance)>> {
    if r.byte() != 5 {
        // The handler returns without reading further.
        check(r)?;
        return Ok(None);
    }
    let id = ClientId(r.client_object());
    let flags = r.word();
    check(r)?;
    match (view.creature_known(id.raw()), view.area_loaded()) {
        (Some(true), Some(true)) => {}
        (Some(false), _) | (_, Some(false)) => {
            return Err(Stop::Not("5/1 'P' for a creature or area the client lacks (the body is not read)"));
        }
        _ => return Err(Stop::Not("5/1 'P' (the body is read only for a creature the client knows)")),
    }
    let flags = u32::from(flags);
    let mut a = Appearance { id: id.server().raw(), flags, ..Appearance::default() };
    // The handler's order: the names (0x400); the WORD 1; the BYTEs 2, 4 and 0x80; the BOOL
    // 0x4000; the BYTEs 0x8000, 0x800, 0x1000, 8, 0x10, 0x20 and 0x40; the WORD 0x2000; then the
    // equipment (0x200).
    if flags & 0x400 != 0 {
        a.names = Some((r.loc(), r.loc()));
        check(r)?;
    }
    if flags & 1 != 0 {
        a.w1184 = r.word();
        check(r)?;
    }
    for (bit, field) in [(2, &mut a.b1186), (4, &mut a.b1187), (0x80, &mut a.b118c)] {
        if flags & bit != 0 {
            *field = r.byte();
        }
    }
    if flags & 0x4000 != 0 {
        a.bool_1190 = r.boolean_raw();
    }
    for (bit, field) in [
        (0x8000, &mut a.b1194),
        (0x800, &mut a.b118d),
        (0x1000, &mut a.b118e),
        (8, &mut a.b1188),
        (0x10, &mut a.b1189),
        (0x20, &mut a.b118a),
        (0x40, &mut a.b118b),
    ] {
        if flags & bit != 0 {
            *field = r.byte();
        }
    }
    if flags & 0x2000 != 0 {
        a.w10ec = r.word();
    }
    check(r)?;
    let mut typed = true;
    if flags & 0x200 != 0 {
        let (n, records) = equipment(r, view)?;
        typed = records.is_some();
        a.equipment = records.map(|records| (n, records));
    }
    Ok(typed.then_some((id, a)))
}

/// The appearance's equipment block (0x200): a BYTE count and per record a CHAR kind, an object
/// id, a DWORD slot and, for slots 0x10 and 0x20, a BOOL; an 'A' (0x41) record then carries an
/// item's look and details. (Any other kind reads nothing more: the records are None then.)
fn equipment(r: &mut ClientReader, view: &dyn ClientView) -> Res<(u8, Option<Vec<EquipRecord>>)> {
    let n = r.byte();
    check(r)?;
    let mut records = Some(Vec::with_capacity(usize::from(n)));
    for _ in 0..n {
        let kind = r.byte();
        let id = ClientId(r.client_object());
        let slot = r.dword();
        let last_instant = if slot == 0x10 || slot == 0x20 { r.boolean_raw() } else { 0 };
        check(r)?;
        let record = match kind {
            b'A' => {
                let (look, shape) = item_look(r, view)?;
                let details = item_details(r, shape)?;
                Some(EquipRecord::Equip { slot, last_instant, item: EquippedItem { id: id.server().raw(), look, details } })
            }
            b'D' => Some(EquipRecord::Unequip { slot, last_instant }),
            _ => None,
        };
        match (record, records.as_mut()) {
            (Some(record), Some(list)) => list.push(record),
            _ => records = None,
        }
    }
    Ok((n, records))
}

/// the item's look: the base item DWORD, a BYTE, and for a base item whose
/// ModelType is 1 two BYTEs. The handler dereferences the base item row, so a base item the
/// client has no row for is not predicted. Returns the writer's `ItemLook` (always with the BYTE:
/// the handler reads it whatever the base item) and the row's shape for the details.
fn item_look(r: &mut ClientReader, view: &dyn ClientView) -> Res<(ItemLook, BaseItemShape)> {
    let base_item = r.dword();
    check(r)?;
    let first = r.byte();
    let Some(shape) = view.base_item(base_item) else {
        return Err(Stop::Not("an item look (the base item's row in baseitems.2da is not known)"));
    };
    let variation = if shape.variations { Some((r.byte(), r.byte())) } else { None };
    check(r)?;
    Ok((ItemLook { base_item, look: Some((first, variation)) }, shape))
}

/// `HandleServerToPlayerActiveItemProperties` for an item the client has (every
/// caller has just created it): a WORD for an ItemType of 0x1f to 0x26, a name, a BOOL, 2 DWORDs
/// and 2 BOOLs, a BYTE count of properties (3 WORDs and a BYTE each), 2 BYTEs and a BYTE for
/// each bit of the second. The BOOL after the name is read and dropped (the writer sends 1), and
/// the second BYTE is the mask of the eight BYTEs that follow (the writer sends 0xff): a byte the
/// mask leaves out is 0 in `bytes_279`.
fn item_details(r: &mut ClientReader, shape: BaseItemShape) -> Res<ItemDetails> {
    let mut d = ItemDetails::default();
    if shape.upgrade_word {
        d.word_284 = Some(r.word());
        check(r)?;
    }
    d.name = r.loc();
    r.boolean();
    d.cost = r.dword();
    d.dword_2cc = r.dword();
    d.usable = r.boolean_raw();
    d.flag_2c8 = r.boolean_raw();
    let n = r.byte();
    check(r)?;
    fits(r, u32::from(n), 7)?;
    for _ in 0..n {
        d.properties.push((r.word(), r.word(), r.word(), r.byte()));
        check(r)?;
    }
    d.byte_278 = r.byte();
    let mask = r.byte();
    check(r)?;
    for bit in 0..8 {
        if mask & (1 << bit) != 0 {
            d.bytes_279[bit] = r.byte();
            check(r)?;
        }
    }
    Ok(d)
}

/// An item as (the 'A' 6, the inventory adds, 5/8) reads it: the id, the look, the
/// details.
fn item_typed(r: &mut ClientReader, view: &dyn ClientView) -> Res<(ClientId, ItemLook, ItemDetails)> {
    let id = ClientId(r.client_object());
    check(r)?;
    let (look, shape) = item_look(r, view)?;
    Ok((id, look, item_details(r, shape)?))
}

/// `item_typed`, for the callers that keep only the length.
fn item_record(r: &mut ClientReader, view: &dyn ClientView) -> Res {
    item_typed(r, view).map(|_| ())
}

/// 'G', the inventory and sheet records: a BYTE kind, then the kind's handler.
fn inventory_record(r: &mut ClientReader, view: &dyn ClientView) -> Res {
    let kind = r.byte();
    check(r)?;
    match kind {
        // 'A', 'B' and 'R': a CHAR; an 'A' adds an item, a 'U' (an id and 2
        // DWORDs) updates its stack, a 'D' (an id) deletes.
        b'A' | b'B' | b'R' => {
            let what = r.byte();
            check(r)?;
            match what {
                b'A' => item_record(r, view),
                b'U' => reads(r, |r| {
                    r.client_object();
                    r.dword();
                    r.dword();
                }),
                b'D' => reads(r, |r| _ = r.client_object()),
                _ => Ok(()),
            }
        }
        // 'C'.
        b'C' => {
            let what = r.byte();
            check(r)?;
            match what {
                b'P' => reads(r, |r| _ = r.byte()),
                b'A' => {
                    r.byte();
                    r.byte();
                    check(r)?;
                    item_record(r, view)
                }
                b'U' => reads(r, |r| {
                    r.client_object();
                    r.dword();
                    r.dword();
                }),
                b'D' => reads(r, |r| _ = r.client_object()),
                b'M' => reads(r, |r| {
                    r.byte();
                    r.byte();
                    r.client_object();
                }),
                _ => Ok(()),
            }
        }
        // 'I': a CHAR; 'A' a slot DWORD and an item, 'D' a slot DWORD.
        b'I' => {
            let what = r.byte();
            check(r)?;
            match what {
                b'A' => {
                    r.dword();
                    check(r)?;
                    item_record(r, view)
                }
                b'D' => reads(r, |r| _ = r.dword()),
                _ => Ok(()),
            }
        }
        // 'Q': a BYTE count and per entry 2 BYTEs, an id, a BYTE and a WORD.
        b'Q' => {
            let n = r.byte();
            check(r)?;
            fits(r, u32::from(n), 9)?;
            for _ in 0..n {
                r.byte();
                r.byte();
                r.client_object();
                r.byte();
                r.word();
                check(r)?;
            }
            Ok(())
        }
        b'S' => sheet_record(r, view),
        // The switch's default: nothing more is read.
        _ => Ok(()),
    }
}

/// 'G' 'S': a creature's sheet. The handler stops after the id when the client
/// does not have the object.
fn sheet_record(r: &mut ClientReader, view: &dyn ClientView) -> Res {
    let id = r.client_object();
    check(r)?;
    match view.creature_known(id) {
        Some(true) => {}
        Some(false) => return Err(Stop::Not("5/1 'G' 'S' for an object the client lacks (the body is not read)")),
        None => return Err(Stop::Not("5/1 'G' 'S' (read only for an object the client has)")),
    }
    let mask = r.dword();
    check(r)?;
    if mask & 1 != 0 {
        for _ in 0..19 {
            r.byte();
        }
        check(r)?;
    }
    for bit in [2, 4, 8] {
        if mask & bit != 0 {
            r.byte();
            check(r)?;
        }
    }
    if mask & 0x10 != 0 {
        r.dword();
        check(r)?;
    }
    if mask & 0x20 != 0 {
        r.byte();
        r.boolean();
        check(r)?;
    }
    if mask & 0x40 != 0 {
        for _ in 0..10 {
            r.byte();
        }
        check(r)?;
        let more = r.boolean();
        check(r)?;
        if more == 1 {
            for _ in 0..4 {
                r.byte();
            }
            check(r)?;
        }
        // Two lists of (CHAR, [BYTE,] BYTE, BOOL [BYTE], BOOL [BYTE]).
        for extra in [false, true] {
            let n = r.byte();
            check(r)?;
            for _ in 0..n {
                r.byte();
                if extra {
                    r.byte();
                }
                r.byte();
                if r.boolean() == 1 {
                    r.byte();
                }
                if r.boolean() == 1 {
                    r.byte();
                }
                check(r)?;
            }
        }
    }
    if mask & 0x400 != 0 {
        r.word();
    }
    if mask & 0x80 != 0 {
        let skills = r.dword();
        check(r)?;
        for bit in 0..SKILLS {
            if skills & (1 << bit) != 0 {
                r.byte();
                r.boolean();
                check(r)?;
            }
        }
    }
    if mask & 0x200 != 0 {
        for _ in 0..2 {
            let n = r.word();
            check(r)?;
            fits(r, u32::from(n), 2)?;
            for _ in 0..n {
                r.word();
            }
            check(r)?;
        }
    }
    Ok(())
}

/// CSWRules' skill count.
const SKILLS: u32 = 8;

/// 'I': the player update. The blocks in the handler's order: 0x1000 (calls
/// only), 1, 2, 8, 0x80, 0x10, 0x20, 0x40, 4, 0x100, 0x2000, 0x800, 0x8000, 0x10000, 0x200
/// 0x20000, 0x4000.
fn player_record(r: &mut ClientReader, view: &dyn ClientView) -> Res {
    let id = r.client_object();
    let mask = r.dword();
    check(r)?;
    if mask & 1 != 0 {
        // The armor class WORD, 3 DWORDs, an INT, the can-level-up BOOL (the handler tests it
        // against 1) and a DWORD; then, when set, the skill points WORD, a rank BYTE per skill
        // and 2 BYTEs.
        r.word();
        for _ in 0..3 {
            r.dword();
        }
        r.dword();
        let can_level_up = r.boolean();
        r.dword();
        check(r)?;
        if can_level_up == 1 {
            r.word();
            check(r)?;
            for _ in 0..SKILLS {
                r.byte();
            }
            r.byte();
            r.byte();
            check(r)?;
        }
    }
    if mask & 2 != 0 {
        r.word();
    }
    if mask & 8 != 0 {
        r.word();
    }
    check(r)?;
    if mask & 0x80 != 0 {
        // The writer's tests read one BYTE here (always 0 in the recordings); the handler
        // reads a count and that many BYTE and WORD pairs.
        let n = r.byte();
        check(r)?;
        for _ in 0..n {
            r.byte();
            r.word();
            check(r)?;
        }
    }
    if mask & 0x10 != 0 {
        // Two rounds of two counted DWORD lists.
        for _ in 0..4 {
            let n = r.word();
            fits(r, u32::from(n), 4)?;
            for _ in 0..n {
                r.dword();
            }
        }
        check(r)?;
    }
    if mask & 0x20 != 0 {
        // Two rounds of a counted list of BYTE pairs and a counted list of (DWORD, BYTE, BYTE,
        // BOOL, BOOL, BYTE).
        for _ in 0..2 {
            let n = r.word();
            fits(r, u32::from(n), 2)?;
            for _ in 0..n {
                r.byte();
                r.byte();
            }
            let n = r.word();
            check(r)?;
            fits(r, u32::from(n), 15)?;
            for _ in 0..n {
                r.dword();
                r.byte();
                r.byte();
                r.boolean();
                r.boolean();
                r.byte();
            }
            check(r)?;
        }
    }
    if mask & 0x40 != 0 {
        let n = r.byte();
        check(r)?;
        for _ in 0..n {
            r.byte();
            let w = r.word();
            check(r)?;
            // The handler's inner loop runs once, and reads a BYTE when the WORD's bit 0 is set.
            if w & 1 != 0 {
                r.byte();
                check(r)?;
            }
        }
    }
    if mask & 4 != 0 {
        // Feats: a counted list of (kind BYTE, WORD), then a counted list of (WORD, BYTE).
        let n = r.word();
        check(r)?;
        fits(r, u32::from(n), 3)?;
        for _ in 0..n {
            r.byte();
            r.word();
        }
        let n = r.word();
        check(r)?;
        fits(r, u32::from(n), 3)?;
        for _ in 0..n {
            r.word();
            r.byte();
        }
        check(r)?;
    }
    if mask & 0x100 != 0 {
        let n = r.byte();
        check(r)?;
        for _ in 0..n {
            match r.byte() {
                b'D' => {
                    r.word();
                    r.word();
                }
                b'S' | b'U' => {
                    r.word();
                    r.word();
                    r.client_object();
                }
                b'A' => {
                    let kind = r.word();
                    r.word();
                    if kind != 0 && kind != 2 {
                        r.client_object();
                    }
                    if matches!(kind, 0 | 4 | 0x13 | 2 | 0xc) {
                        floats(r, 3);
                    }
                    if kind == 4 || kind == 0x13 {
                        r.dword();
                    }
                }
                _ => {}
            }
            check(r)?;
        }
    }
    if mask & 0x2000 != 0 {
        // The handler returns here when the client doesn't know the creature.
        match view.creature_known(id) {
            Some(true) => {}
            Some(false) => return Err(Stop::Not("5/1 'I' 0x2000 for a creature the client lacks (the handler stops)")),
            None => return Err(Stop::Not("5/1 'I' 0x2000 (read only for a creature the client knows)")),
        }
        // A counted list of ids, then a counted list of (id, BOOL, BOOL, BOOL).
        let n = r.dword();
        check(r)?;
        fits(r, n, 4)?;
        for _ in 0..n {
            r.client_object();
        }
        let n = r.dword();
        check(r)?;
        fits(r, n, 16)?;
        for _ in 0..n {
            r.client_object();
            r.boolean();
            r.boolean();
            r.boolean();
        }
        check(r)?;
    }
    if mask & 0x800 != 0 && r.boolean() == 1 {
        // Twelve and three ability BYTEs.
        for _ in 0..15 {
            r.byte();
        }
        check(r)?;
    }
    if mask & 0x8000 != 0 {
        for _ in 0..SKILLS * 2 {
            r.byte();
        }
    }
    if mask & 0x10000 != 0 && r.word() > 0xfffd {
        r.resref(16);
    }
    if mask & 0x200 != 0 {
        for _ in 0..4 {
            r.word();
        }
    }
    if mask & 0x20000 != 0 {
        for _ in 0..4 {
            r.word();
        }
    }
    check(r)?;
    if mask & 0x4000 != 0 {
        // A WORD count; per entry a BYTE kind: 'S' a WORD, 'U' a WORD, a BOOL, a BYTE and a WORD.
        let n = r.word();
        check(r)?;
        fits(r, u32::from(n), 1)?;
        for _ in 0..n {
            match r.byte() {
                b'S' => _ = r.word(),
                b'U' => {
                    r.word();
                    r.boolean();
                    r.byte();
                    r.word();
                }
                _ => {}
            }
            check(r)?;
        }
    }
    Ok(())
}

// --- 0xa: PlayerList --------------------------------

fn player_list(minor: u8, r: &mut ClientReader) -> Res {
    let entries = match minor {
        1 => r.byte(),
        2 => 1,
        // The delete: the player id.
        3 => return reads(r, |r| _ = r.dword()),
        _ => return Ok(()),
    };
    check(r)?;
    for _ in 0..entries {
        // The player id, the creature id and the name; then, when the BOOL is exactly 1, the
        // creature id, both names, the portrait WORD and (above 0xfffd) its resref.
        r.dword();
        r.client_object();
        r.exo_string();
        if r.boolean() == 1 {
            r.client_object();
            r.loc();
            r.loc();
            if r.word() > 0xfffd {
                r.resref(16);
            }
        }
        check(r)?;
    }
    Ok(())
}

// --- 0xe: Party --------------------------------------------

fn party(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 1, 3 and 4: an INT count and that many object ids (the loop makes no overflow test).
        1 | 3 | 4 => {
            let n = r.dword() as i32;
            check(r)?;
            if n > 0 {
                fits(r, n as u32, 4)?;
                for _ in 0..n {
                    r.client_object();
                }
            }
            check(r)
        }
        9 => reads(r, |r| _ = r.client_object()),
        _ => Ok(()),
    }
}

// --- 0x17: Sound --------

fn sound(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        2 | 3 => reads(r, |r| _ = r.client_object()),
        5 => reads(r, |r| {
            r.client_object();
            floats(r, 3);
        }),
        _ => Ok(()),
    }
}

// --- 0xc: Inventory ----------------------

/// - 1 and 2: a DWORD, and for 1 a BOOL after it (the server's
/// Inventory_EquipCancel sends minor 2 with the DWORD).
/// - 3, 4, 5, 6, 8, 0xe, 0xf: nothing more (the server's inventory cancels: the client clears
/// the item's pending-request field and, for some, plays the drop sound).
/// - 7: two BOOLs (CSWSCreature::RunUnequip's, which tells the client the item is
/// out of its slot; the first BOOL set skips the drop sound, the second goes to
/// `EquipToInventorySlot`).
/// - 9 to 0xd and above 0xf: nothing more (the handler's default, which returns 0).
///
/// One state read is left out: a client with no game-object array returns
/// right after the id, which a guest in a game never is.
fn inventory(minor: u8, r: &mut ClientReader) -> Res {
    reads(r, |r| {
        r.client_object();
        match minor {
            1 => {
                r.dword();
                r.boolean();
            }
            2 => _ = r.dword(),
            7 => {
                r.boolean();
                r.boolean();
            }
            _ => {}
        }
    })
}

// --- 0x18: Item_Property ---

/// The item's id, a BYTE of which of its active properties (the cast-spell ones, type 10) are
/// active (bit i is property i), and a BYTE mask; for minor 1, one BYTE for each bit of the mask
/// (the property's uses left, stores them at the item's + 2 * i).
/// The three first reads are made for every minor.
fn item_properties(minor: u8, r: &mut ClientReader) -> Res {
    reads(r, |r| {
        r.client_object();
        r.byte();
        let mask = r.byte();
        if minor == 1 {
            for bit in 0..8 {
                if mask & (1 << bit) != 0 {
                    r.byte();
                }
            }
        }
    })
}

// --- 0x1c: Journal ----

fn journal(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // : an INT, 2 CExoStrings and 2 DWORDs.
        1 => reads(r, |r| {
            r.dword();
            r.exo_string();
            r.exo_string();
            r.dword();
            r.dword();
        }),
        // : 4 DWORDs.
        2 => reads(r, |r| {
            for _ in 0..4 {
                r.dword();
            }
        }),
        3 | 4 => reads(r, |r| _ = r.dword()),
        // : a BYTE.
        5 => reads(r, |r| _ = r.byte()),
        // the entry: two names, 2 DWORDs, a CExoString, an INT, a DWORD, a WORD, a
        // BOOL and 3 INTs.
        6 => reads(r, |r| {
            r.loc();
            r.loc();
            r.dword();
            r.dword();
            r.exo_string();
            r.dword();
            r.dword();
            r.word();
            r.boolean();
            for _ in 0..3 {
                r.dword();
            }
        }),
        // : a CExoString.
        7 => reads(r, |r| _ = r.exo_string()),
        // : a CExoString and an INT.
        8 => reads(r, |r| {
            r.exo_string();
            r.dword();
        }),
        9 => journal_list(r),
        // : a name and 2 BOOLs.
        0xc => reads(r, |r| {
            r.loc();
            r.boolean();
            r.boolean();
        }),
        // The switch's other values (0xa, 0xb, above 0xc): nothing read.
        _ => Ok(()),
    }
}

/// 1c/9, the whole journal: a BOOL; when set a BOOL "everything", an INT count and
/// per entry a WORD of flags, a CExoString (the tag) and, unless the flags' 0x4000 (a removal)
/// is set, the entry's fields, each read when "everything" is set or the flags' 0x8000 or the
/// field's own bit is: names 1 and 2, DWORDs 4 and 8, an INT 0x10, a DWORD 0x20, a WORD 0x40, a
/// BOOL 0x80, INTs 0x200, 0x400 and 0x800. (0x100 only sets a state bit.)
fn journal_list(r: &mut ClientReader) -> Res {
    if r.boolean() == 0 {
        return check(r);
    }
    let everything = r.boolean() != 0;
    let count = r.dword() as i32;
    check(r)?;
    if count > 0 {
        // Each entry is a WORD and an empty CExoString at least.
        fits(r, count as u32, 6)?;
    }
    for _ in 0..count.max(0) {
        let flags = r.word();
        r.exo_string();
        check(r)?;
        if flags & 0x4000 != 0 {
            continue;
        }
        let has = |bit: u16| everything || flags & 0x8000 != 0 || flags & bit != 0;
        for bit in [1, 2] {
            if has(bit) {
                r.loc();
            }
        }
        for bit in [4, 8, 0x10, 0x20] {
            if has(bit) {
                r.dword();
            }
        }
        if has(0x40) {
            r.word();
        }
        if has(0x80) {
            r.boolean();
        }
        for bit in [0x200, 0x400, 0x800] {
            if has(bit) {
                r.dword();
            }
        }
        check(r)?;
    }
    check(r)
}

// --- 2: Login ----------------------------------------------------------------

fn login(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 5 sets the login flag, 6 and 0x10 read nothing.
        0x10 | 5 | 6 => Ok(()),
        // A BYTE count and per entry an INT and a BYTE, then an INT. The handler keeps the
        // entries in arrays of 4 (a larger count writes past them), so a larger count is not
        // predicted.
        0xa => {
            let n = r.byte();
            check(r)?;
            if n > 4 {
                return Err(Stop::Not("2/0xa with more than 4 entries (the handler's arrays hold 4)"));
            }
            for _ in 0..n {
                r.dword();
                r.byte();
            }
            r.dword();
            check(r)
        }
        0x12 => reads(r, |r| _ = r.dword()),
        _ => Ok(()),
    }
}

// --- 0x24: PopUpGUIPanel ----------------------------------------------------------

fn popup_panel(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 2 BOOLs, an INT and a CExoString.
        1 => reads(r, |r| {
            r.boolean();
            r.boolean();
            r.dword();
            r.exo_string();
        }),
        3 => reads(r, |r| _ = r.exo_string()),
        // 2 opens the in-game GUI's panel and reads nothing.
        _ => Ok(()),
    }
}

// --- 0x15: GUICharacterSheet -------------------------------------------------------

fn character_sheet(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 2: the creature whose sheet the in-game GUI opens.
        2 => reads(r, |r| _ = r.client_object()),
        _ => Ok(()),
    }
}

// --- 0x2b: Character_Download -------------------------------------------------------

pub const CHARACTER_DOWNLOAD_REPLY: u32 = 0x0073_f200;

fn character_download(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 2: two CExoLocStrings (ReadCExoLocStringClient), a DWORD count and that many bytes
        // handed to the app's +4.
        2 => reads(r, |r| {
            r.loc();
            r.loc();
            let n = r.dword();
            r.blob(n);
        }),
        // 3: a CExoString and a BOOL.
        3 => reads(r, |r| {
            r.exo_string();
            r.boolean();
        }),
        // The handler answers 0 for the others and reads nothing.
        _ => Ok(()),
    }
}

/// - checks `MessageReadOverflow(1)` up front (`0` if already overflowed)
/// - minor `2`: reads two `ReadCExoLocStringClient` strings (discarded after assignment to
/// locals), reads `count = ReadDWORD(0x20)` and `ptr = ReadVOIDPtr(count)`
/// calls `client_app->(count, payload, 0)` (passing `Arg::Text(bytes)` when `ptr` is
/// in-bounds or `Arg::Int(0)` when null), then returns `0` if overflowed or underflowed, else `1`
/// - minor `3`: reads `s = ReadCExoString(0x20)` and `flag = ReadBOOL`, takes `len = strlen(s)`
/// (`0` for empty/null), calls `client_app->(len, Arg::text(&s), flag)`, returns `1`
/// - any other minor: reads nothing and returns `0`.
pub fn apply_character_download(
    minor: u8,
    body: &[u8],
    h: &mut impl super::world_host::WorldHost,
) -> (u32, u32) {
    use super::world_host::{Arg, client_app, read_loc};
    let mut r = ClientReader::new(body);
    if r.overflowed() {
        return (0, r.position());
    }
    let answer = match minor {
        2 => {
            let _first = read_loc(&mut r, h);
            let _second = read_loc(&mut r, h);
            let count = r.dword();
            let blob = r.blob(count);
            let payload = match blob {
                Some(at) => Arg::Text(body[at as usize..(at + count) as usize].to_vec()),
                None => Arg::Int(0),
            };
            let app = client_app(h);
            h.call(CHARACTER_DOWNLOAD_REPLY, app, &[Arg::Int(count), payload, Arg::Int(0)]);
            u32::from(!r.overflowed() && !r.underflowed())
        }
        3 => {
            let text = r.exo_string();
            let flag = r.boolean();
            let cstr = text.split(|&b| b == 0).next().unwrap_or(&[]);
            let len = cstr.len() as u32;
            let app = client_app(h);
            h.call(CHARACTER_DOWNLOAD_REPLY, app, &[Arg::Int(len), Arg::Text(cstr.to_vec()), Arg::Int(flag)]);
            1
        }
        _ => 0,
    };
    (answer, r.position())
}

// --- 0x28: Ambient ---
// Each minor sets one thing on the module's ambient sound object.

fn ambient(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // 1, 4 and 6: a BOOL; 2 and 5: an INT.
        1 | 4 | 6 => reads(r, |r| _ = r.boolean()),
        2 | 5 => reads(r, |r| _ = r.dword()),
        // 3: a BOOL, an INT and a BOOL.
        3 => reads(r, |r| {
            r.boolean();
            r.dword();
            r.boolean();
        }),
        7 | 8 => reads(r, |r| {
            r.boolean();
            r.dword();
        }),
        _ => Ok(()),
    }
}

// --- 0x22: SafeProjectile -----------------------------------------------------

fn projectile(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // : 2 object ids, 6 FLOATs, a DWORD, a BYTE kind, a DWORD and an INT; then
        // a DWORD (kind 6), a DWORD and a BYTE (kind 7), or 3 BYTEs.
        1 => {
            r.client_object();
            r.client_object();
            floats(r, 6);
            r.dword();
            let kind = r.byte();
            r.dword();
            r.dword();
            check(r)?;
            match kind {
                6 => _ = r.dword(),
                7 => {
                    r.dword();
                    r.byte();
                }
                _ => {
                    r.byte();
                    r.byte();
                    r.byte();
                }
            }
            check(r)
        }
        // HandleServerToPlayerSafeProjectileProjectile: 2 object ids, 2 vectors, an INT, a BYTE,
        // an INT, 2 BYTEs and an INT.
        2 => reads(r, |r| {
            r.client_object();
            r.client_object();
            floats(r, 6);
            r.dword();
            r.byte();
            r.dword();
            r.byte();
            r.byte();
            r.dword();
        }),
        _ => Ok(()),
    }
}

// --- 0x2c: LoadBar ------------------------------------

fn load_bar(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        1 => reads(r, |r| _ = r.dword()),
        2 | 3 => reads(r, |r| {
            r.dword();
            r.dword();
        }),
        _ => Ok(()),
    }
}

// --- 0x32: CustomToken --------------------------------------------------------------

fn custom_token(minor: u8, r: &mut ClientReader) -> Res {
    match minor {
        // A token number (INT) and its text.
        1 => reads(r, |r| {
            r.dword();
            r.exo_string();
        }),
        // A DWORD count, then that many (INT, CExoString).
        2 => {
            let n = r.dword();
            check(r)?;
            fits(r, n, 8)?;
            for _ in 0..n {
                r.dword();
                r.exo_string();
                check(r)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod character_download_tests {
    use super::*;
    use crate::client::world_host::{APP_MANAGER, Arg, WorldHost};

    #[derive(Default)]
    struct MockHost {
        calls: Vec<(u32, u32, Vec<Arg>)>,
    }

    impl WorldHost for MockHost {
        fn read(&mut self, at: u32) -> u32 {
            match at {
                APP_MANAGER => 0x1000,
                0x1004 => 0x2000,
                _ => 0,
            }
        }
        fn read_word(&mut self, _at: u32) -> u16 { 0 }
        fn read_byte(&mut self, _at: u32) -> u8 { 0 }
        fn write(&mut self, _at: u32, _value: u32) {}
        fn write_word(&mut self, _at: u32, _value: u16) {}
        fn write_byte(&mut self, _at: u32, _value: u8) {}
        fn text(&mut self, _at: u32) -> Vec<u8> { Vec::new() }
        fn set_text(&mut self, _at: u32, _text: &[u8]) {}
        fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
            self.calls.push((f, this, args.to_vec()));
            0
        }
        fn call_float(&mut self, _f: u32, _this: u32, _args: &[Arg]) -> f32 { 0.0 }
        fn call_string(&mut self, _f: u32, _this: u32, _args: &[Arg]) -> (u32, Vec<u8>) { (0, Vec::new()) }
        fn message(&mut self) -> u32 { 0x3000 }
        fn call_out(&mut self, _f: u32, _this: u32, _args: &[Arg], _local: &mut u32) -> u32 { 0 }
        fn call_resref(&mut self, _f: u32, _this: u32, _args: &[Arg]) -> (u32, [u8; 16]) { (0, [0; 16]) }
        fn loc_text(&mut self, loc: &crate::loc::LocWire) -> Vec<u8> {
            match loc {
                crate::loc::LocWire::Text(t) => t.clone(),
                crate::loc::LocWire::StrRef { .. } => Vec::new(),
            }
        }
    }

    fn write_loc_text(out: &mut Vec<u8>, s: &[u8]) {
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s);
    }

    #[test]
    fn minor_2_exact_delivers_payload_and_returns_1() {
        let mut body = Vec::new();
        write_loc_text(&mut body, b"Exile");
        write_loc_text(&mut body, b"Surik");
        let payload = b"BICDATA";
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(payload);

        let mut h = MockHost::default();
        let (ret, consumed) = apply_character_download(2, &body, &mut h);
        assert_eq!(ret, 1);
        assert_eq!(consumed, body.len() as u32);
        assert_eq!(
            h.calls,
            vec![(CHARACTER_DOWNLOAD_REPLY, 0x2000, vec![Arg::Int(7), Arg::Text(payload.to_vec()), Arg::Int(0)])]
        );
    }

    #[test]
    fn minor_2_overflow_passes_null_ptr_and_returns_0_and_underflow_returns_0() {
        let mut body = Vec::new();
        write_loc_text(&mut body, b"A");
        write_loc_text(&mut body, b"B");
        body.extend_from_slice(&100u32.to_le_bytes());
        body.extend_from_slice(b"short");
        let mut h = MockHost::default();
        let (ret, _) = apply_character_download(2, &body, &mut h);
        assert_eq!(ret, 0);
        assert_eq!(
            h.calls,
            vec![(CHARACTER_DOWNLOAD_REPLY, 0x2000, vec![Arg::Int(100), Arg::Int(0), Arg::Int(0)])]
        );

        let mut body = Vec::new();
        write_loc_text(&mut body, b"A");
        write_loc_text(&mut body, b"B");
        body.extend_from_slice(&2u32.to_le_bytes());
        body.extend_from_slice(b"OK!");
        let mut h = MockHost::default();
        let (ret, consumed) = apply_character_download(2, &body, &mut h);
        assert_eq!(ret, 0);
        assert_eq!(consumed + 1, body.len() as u32);
    }

    #[test]
    fn minor_3_delivers_cstr_length_and_bool_flag_and_other_minors_return_0() {
        let mut body = Vec::new();
        let s = b"hero\0ignored";
        body.extend_from_slice(&(s.len() as u32).to_le_bytes());
        body.extend_from_slice(s);
        body.extend_from_slice(&1u32.to_le_bytes());

        let mut h = MockHost::default();
        let (ret, consumed) = apply_character_download(3, &body, &mut h);
        assert_eq!(ret, 1);
        assert_eq!(consumed, body.len() as u32);
        assert_eq!(
            h.calls,
            vec![(CHARACTER_DOWNLOAD_REPLY, 0x2000, vec![Arg::Int(4), Arg::Text(b"hero".to_vec()), Arg::Int(1)])]
        );

        let mut h = MockHost::default();
        let (ret, consumed) = apply_character_download(1, &body, &mut h);
        assert_eq!((ret, consumed), (0, 0));
        assert!(h.calls.is_empty());
    }
}
