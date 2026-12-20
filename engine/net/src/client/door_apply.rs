//! The door's client handlers, over an [`ObjectHost`] (`object_host`), branch for branch in the game's order:
//! - its 'A' record, ([`read_door_add`], [`apply_door_add`]): the model from doortypes.2da or
//! genericdoors.2da, a new CSWCDoor or the existing one, its fields, open state, hit-check flag and tint
//! - its 'D' record, ([`apply_door_delete`]).
//!
//! One store is of a local the handler never wrote: the 'A' record of a door with a door type (its first BYTE not 0)
//! stores the uninitialized second BYTE ([`ObjStep::Uninitialized`]).

use super::object_host::{DOORTYPES, GENERICDOORS, Kind, ObjStep, ObjectHost, resref, tint, tint_bits};
use super::read::ClientReader;
use super::world::Deletion;
use crate::ids::ClientId;
use crate::loc::LocWire;
use crate::toserver::Decline;
use crate::update;

pub const DOOR_ADD: u32 = 0x0080_c6b0;
pub const DOOR_LOCK: u32 = 0x0080_cf40;
pub const DOOR_DELETE: u32 = 0x0080_ce60;

/// The door's 'A' record as reads it (after the object type BYTE), in the writer's order
/// (`update::CreateBody::Door`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoorAdd {
    pub id: u32,
    /// Stored; not 0: the door joins the hit-check ignore list.
    pub ignore_hitcheck: u32,
    /// The doortypes.2da row (0: the door is generic, `generic` names its genericdoors.2da row).
    pub door_type: u8,
    /// Read only when `door_type` is 0.
    pub generic: Option<u8>,
    pub name: LocWire,
    /// Read and dropped.
    pub hostile: u32,
    pub animation: u16,
    pub bools: [u32; 5],
    pub text: LocWire,
}

impl DoorAdd {
    /// The 'A' record's values from the typed record (`RecordValue::Create`: the id and the body): what
    /// `read_door_add` gives for the same bytes. `None` for a body of another type.
    pub fn from_body(id: ClientId, body: &update::CreateBody) -> Option<DoorAdd> {
        let update::CreateBody::Door { bool_410, byte_2e0, byte_2e1, name, hostile, word_d8, bool_304, bool_308, bool_fc, bool_228, linked, text_418 } = body else {
            return None;
        };
        Some(DoorAdd {
            id: id.raw(),
            // The handler keeps a BOOL's first byte (`ReadBOOL`).
            ignore_hitcheck: *bool_410 & 0xff,
            door_type: *byte_2e0,
            generic: (*byte_2e0 == 0).then_some(*byte_2e1),
            name: name.clone(),
            hostile: u32::from(*hostile),
            animation: *word_d8,
            bools: [*bool_304 & 0xff, *bool_308 & 0xff, *bool_fc & 0xff, *bool_228 & 0xff, *linked & 0xff],
            text: text_418.clone(),
        })
    }
}

/// `DoorAdd::from_body`; a body of another type gives the record with only the id.
impl From<(ClientId, &update::CreateBody)> for DoorAdd {
    fn from((id, body): (ClientId, &update::CreateBody)) -> DoorAdd {
        DoorAdd::from_body(id, body).unwrap_or(DoorAdd { id: id.raw(), ..Default::default() })
    }
}

/// Reads the door's 'A' record; the bytes read, and whether the read ran past the end (the handler then returns 0).
pub fn read_door_add(bytes: &[u8]) -> (DoorAdd, u32, bool) {
    let mut r = ClientReader::new(bytes);
    let id = r.client_object();
    let ignore_hitcheck = r.boolean();
    let door_type = r.byte();
    let generic = (door_type == 0).then(|| r.byte());
    let name = r.loc();
    let hostile = r.boolean();
    let animation = r.word();
    let bools = [r.boolean(), r.boolean(), r.boolean(), r.boolean(), r.boolean()];
    let text = r.loc();
    let a = DoorAdd { id, ignore_hitcheck, door_type, generic, name, hostile, animation, bools, text };
    (a, r.position(), r.overflowed())
}

/// The text a CExoLocString read gives, as the host resolves it.
pub trait LocText {
    fn loc_text(&mut self, loc: &LocWire) -> Vec<u8>;
}

pub fn open_state(animation: u16) -> Option<u32> {
    match animation {
        0x2726 => Some(0),
        0x2742 => Some(1),
        0x2743 => Some(2),
        0x2758 => Some(3),
        _ => None,
    }
}

/// for one record already read (`overflowed` from [`read_door_add`]): `Ok(false)` where the handler
/// returns 0. Refused without a module or an area (the handler reads through null).
pub fn apply_door_add(a: &DoorAdd, overflowed: bool, host: &mut (impl ObjectHost + LocText)) -> Result<bool, Decline> {
    let Some(module) = host.module() else {
        return Err(Decline::Refused("door 'A' record without a module"));
    };
    if overflowed {
        return Ok(false);
    }
    if module.area == 0 {
        return Err(Decline::Refused("door 'A' record without an area"));
    }
    let name = host.loc_text(&a.name);
    let text = host.loc_text(&a.text);
    let mut model = Vec::new();
    let mut visible = 1i32;
    if a.door_type != 0 {
        if let Some(m) = host.string_entry(DOORTYPES, u32::from(a.door_type), "Model") {
            model = m;
        }
        if let Some(v) = host.int_entry(DOORTYPES, u32::from(a.door_type), "VisibleModel") {
            visible = v;
        }
    }
    if model.is_empty()
        && let Some(m) = host.string_entry(GENERICDOORS, u32::from(a.generic.unwrap_or(0)), "ModelName")
    {
        model = m;
    }
    if !host.find_door(a.id) {
        host.step(ObjStep::New(Kind::Door));
        host.step(ObjStep::LoadModel { resref: resref(&model), kind: 5 });
        host.step(ObjStep::SetId(a.id));
        host.step(ObjStep::SetArea(module.area));
        if host.add_external_object(a.id) != 0 {
            return Ok(false);
        }
        host.step(ObjStep::AddToAiMaster);
    } else {
        host.step(ObjStep::VisibilityOnSetArea(module.area));
    }
    host.step(ObjStep::JoinArea(module.area_188));
    host.step(ObjStep::Text { at: 0xfc, text: name });
    if let Some(s) = open_state(a.animation) {
        host.step(ObjStep::DoorOpenState(s));
    }
    host.step(ObjStep::DoorAnimation(a.animation));
    for (at, v) in [0x10c, 0x110, 0x104, 0x108].into_iter().zip(a.bools) {
        host.step(ObjStep::Set { at, value: v });
    }
    host.step(ObjStep::AreaTransition(a.bools[4]));
    host.step(ObjStep::SetByte { at: 0x128, value: a.door_type });
    match a.generic {
        Some(g) => host.step(ObjStep::SetByte { at: 0x129, value: g }),
        None => host.step(ObjStep::Uninitialized { at: 0x129 }),
    }
    if visible == 0 {
        host.step(ObjStep::Set { at: 0x104, value: 1 });
        host.step(ObjStep::DoorOpenState(3));
    }
    host.step(ObjStep::Set { at: 0x13c, value: a.ignore_hitcheck });
    if a.ignore_hitcheck != 0 {
        let id = host.load(0x4);
        host.step(ObjStep::HitcheckIgnore(id));
    }
    host.step(ObjStep::Text { at: 0x140, text });
    if let Some((flag, colour)) = host.server_tint()
        && flag != 0
    {
        let t = tint(colour);
        if host.gob() {
            host.step(ObjStep::Tint(tint_bits(t)));
        }
    }
    Ok(true)
}

/// The lock part of the door's 'U' record as reads it: four BOOLs (when the mask has 0x10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockUpdate {
    pub a: u32,
    pub open: u32,
    pub c: u32,
    pub d: u32,
}

/// Reads the four BOOLs; the bytes read and whether the read overflowed.
pub fn read_lock(bytes: &[u8]) -> (LockUpdate, u32, bool) {
    let mut r = ClientReader::new(bytes);
    let l = LockUpdate { a: r.boolean(), open: r.boolean(), c: r.boolean(), d: r.boolean() };
    (l, r.position(), r.overflowed())
}

/// The lock stores of both handlers: `fields` are the offsets of `a`, `c`, `d`, the open flag and the field its
/// `void_return` tests.
pub fn lock_stores(l: &LockUpdate, fields: [u32; 5], host: &mut impl ObjectHost) {
    let [a, c, d, open, tested] = fields;
    host.step(ObjStep::Set { at: a, value: l.a });
    host.step(ObjStep::Set { at: c, value: l.c });
    host.step(ObjStep::Set { at: d, value: l.d });
    if l.open != 0 {
        if host.load(tested) == 0 {
            host.step(ObjStep::VoidReturn(1));
        }
        host.step(ObjStep::Set { at: open, value: 1 });
    } else {
        if host.load(tested) != 0 {
            host.step(ObjStep::VoidReturn(0));
        }
        host.step(ObjStep::Set { at: open, value: 0 });
    }
}

/// over the record's bytes from the lock BOOLs on: the handler's answer and the bytes read.
/// Without the door it reads nothing and answers 0.
pub fn apply_door_lock(id: u32, mask: u32, bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    if !host.find_door(id) {
        return (false, 0);
    }
    if mask & 0x10 == 0 {
        return (true, 0);
    }
    let (l, used, overflowed) = read_lock(bytes);
    if overflowed {
        return (false, used);
    }
    lock_stores(&l, [0x118, 0x10c, 0x104, 0x114, 0x124], host);
    (true, used)
}

/// The door's 'D' record as reads it: the id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoorDelete {
    pub id: u32,
}

/// The door's 'D' values from the typed record (`RecordValue::Delete`; meaningful for object type 10).
impl From<&Deletion> for DoorDelete {
    fn from(d: &Deletion) -> DoorDelete {
        DoorDelete { id: d.id.raw() }
    }
}

impl From<Deletion> for DoorDelete {
    fn from(d: Deletion) -> DoorDelete {
        DoorDelete::from(&d)
    }
}

/// Reads the door's 'D' record; the bytes read, and whether the read ran past the end (the handler then returns 0).
pub fn read_door_delete(bytes: &[u8]) -> (DoorDelete, u32, bool) {
    let mut r = ClientReader::new(bytes);
    let d = DoorDelete { id: r.client_object() };
    (d, r.position(), r.overflowed())
}

/// : the door's 'D' record (its id): the handler's answer and the bytes read.
pub fn apply_door_delete(bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    let (d, used, overflowed) = read_door_delete(bytes);
    if overflowed {
        return (false, used);
    }
    (apply_door_delete_record(&d, host), used)
}

/// for one record already read (the read did not overflow): the handler's answer.
pub fn apply_door_delete_record(d: &DoorDelete, host: &mut impl ObjectHost) -> bool {
    let (answer, found) = host.delete_object(d.id);
    if answer != 0 || !found {
        return false;
    }
    if host.deleted_cast() && host.deleted_cast() {
        host.step(ObjStep::Destroy);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{self, CreateBody};

    #[test]
    fn the_writers_door_record_reads_back() {
        let body = CreateBody::Door {
            bool_410: 1,
            byte_2e0: 0,
            byte_2e1: 7,
            name: LocWire::StrRef { gender: 0, strref: 1234 },
            hostile: true,
            word_d8: 0x2742,
            bool_304: 1,
            bool_308: 0,
            bool_fc: 1,
            bool_228: 0,
            linked: 1,
            text_418: LocWire::Text(b"x".to_vec()),
        };
        let bytes = update::create_record(10, 0x8000_0005, &body);
        let (a, used, over) = read_door_add(&bytes[2..]);
        assert!(!over);
        assert_eq!(used as usize, bytes.len() - 2);
        assert_eq!((a.id, a.ignore_hitcheck, a.door_type, a.generic, a.animation, a.bools), (0x8000_0005, 1, 0, Some(7), 0x2742, [1, 0, 1, 0, 1]));
        // A door type: no second BYTE.
        let mut body = body;
        if let CreateBody::Door { byte_2e0, .. } = &mut body {
            *byte_2e0 = 3;
        }
        let bytes = update::create_record(10, 1, &body);
        let (a, used, _) = read_door_add(&bytes[2..]);
        assert_eq!((a.door_type, a.generic, used as usize), (3, None, bytes.len() - 2));
    }

    #[test]
    fn open_states_by_animation() {
        assert_eq!([0x2726, 0x2742, 0x2743, 0x2758, 0x2759].map(open_state), [Some(0), Some(1), Some(2), Some(3), None]);
    }
}
