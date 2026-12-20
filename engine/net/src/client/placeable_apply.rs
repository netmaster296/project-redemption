//! The placeable's client handlers, over an [`ObjectHost`] (`object_host`), branch for branch in the game's order:
//! - its 'A' record, ([`read_placeable_add`], [`apply_placeable_add`]): a new CSWCPlaceable (the model
//! from placeables.2da, or taken from the creature its server placeable holds) or the existing one faded back in
//! its fields, animation, hit-check list, texture and tint (a "Chemical" model 0.16 lighter, a "Plasteel" one 0.1)
//! - its 'D' record, ([`apply_placeable_delete`]): the fade out.

use super::door_apply::{LocText, LockUpdate, lock_stores, read_lock};
use super::object_host::{CHEMICAL, Kind, ObjStep, ObjectHost, PLACEABLES, PLASTEEL, contains, resref, tint, tint_bits};
use super::read::ClientReader;
use super::world::Deletion;
use crate::ids::ClientId;
use crate::loc::LocWire;
use crate::toserver::Decline;
use crate::update;

pub const PLACEABLE_ADD: u32 = 0x0080_d050;
pub const PLACEABLE_LOCK: u32 = 0x0080_dc70;
pub const PLACEABLE_DELETE: u32 = 0x0080_db70;

/// The placeable's 'A' record as reads it (after the object type BYTE), in the writer's order
/// (`update::CreateBody::Placeable`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceableAdd {
    pub id: u32,
    pub name: LocWire,
    /// Stored.
    pub hostile: u32,
    /// The placeables.2da row.
    pub appearance: u32,
    pub animation: u16,
    pub bools: [u32; 8],
}

impl PlaceableAdd {
    /// The 'A' record's values from the typed record (`RecordValue::Create`: the id and the body): what
    /// `read_placeable_add` gives for the same bytes (the eighth BOOL is the body's `described`). `None` for a body
    /// of another type.
    pub fn from_body(id: ClientId, body: &update::CreateBody) -> Option<PlaceableAdd> {
        let update::CreateBody::Placeable { name, hostile, appearance, word_d8, bools, described } = body else {
            return None;
        };
        // The handler keeps a BOOL's first byte (`ReadBOOL`).
        let b = |i: usize| bools[i] & 0xff;
        Some(PlaceableAdd {
            id: id.raw(),
            name: name.clone(),
            hostile: u32::from(*hostile),
            appearance: *appearance,
            animation: *word_d8,
            bools: [b(0), b(1), b(2), b(3), b(4), b(5), b(6), u32::from(*described)],
        })
    }
}

/// `PlaceableAdd::from_body`; a body of another type gives the record with only the id.
impl From<(ClientId, &update::CreateBody)> for PlaceableAdd {
    fn from((id, body): (ClientId, &update::CreateBody)) -> PlaceableAdd {
        PlaceableAdd::from_body(id, body).unwrap_or(PlaceableAdd { id: id.raw(), ..Default::default() })
    }
}

/// Where the eight BOOLs go.
pub const BOOL_FIELDS: [u32; 8] = [0x110, 0x12c, 0x134, 0x114, 0x118, 0x11c, 0x130, 0x124];

/// Reads the placeable's 'A' record; the bytes read and whether the read overflowed (the handler then returns 0).
pub fn read_placeable_add(bytes: &[u8]) -> (PlaceableAdd, u32, bool) {
    let mut r = ClientReader::new(bytes);
    let id = r.client_object();
    let name = r.loc();
    let hostile = r.boolean();
    let appearance = r.dword();
    let animation = r.word();
    let mut bools = [0u32; 8];
    for b in &mut bools {
        *b = r.boolean();
    }
    let a = PlaceableAdd { id, name, hostile, appearance, animation, bools };
    (a, r.position(), r.overflowed())
}

/// for one record already read: `Ok(false)` where the handler returns 0. Refused without a module or an
/// area (the handler reads through null).
pub fn apply_placeable_add(a: &PlaceableAdd, overflowed: bool, host: &mut (impl ObjectHost + LocText)) -> Result<bool, Decline> {
    if overflowed {
        return Ok(false);
    }
    let Some(module) = host.module() else {
        return Err(Decline::Refused("placeable 'A' record without a module"));
    };
    let area = module.area;
    let name = host.loc_text(&a.name);
    if !host.find_placeable(a.id) {
        let mut model = Vec::new();
        let mut store = |found: Option<Vec<u8>>| {
            let hit = found.is_some();
            if let Some(m) = found {
                model = m;
            }
            hit
        };
        if !host.low_gore() {
            if !store(host.string_entry(PLACEABLES, a.appearance, "LowGore")) {
                store(host.string_entry(PLACEABLES, a.appearance, "ModelName"));
            }
        } else {
            store(host.string_entry(PLACEABLES, a.appearance, "ModelName"));
        }
        if !host.server_app() {
            return Ok(false);
        }
        if area == 0 {
            // The rest reads the area's (or returns 0 before it, which the decline also leaves to the game).
            return Err(Decline::Refused("placeable 'A' record without an area"));
        }
        host.step(ObjStep::New(Kind::Placeable));
        let server_id = host.client_to_server(a.id);
        let server = host.server_placeable(server_id);
        let mut took = false;
        if let Some(s) = server
            && s.has_creature != 0
        {
            let creature = host.server_to_client(s.creature);
            if host.find_creature(creature) && host.creature_model() {
                host.step(ObjStep::TakeModel);
                let looping = host.creature_looping_animation();
                host.step(ObjStep::LoopingAnimation(looping));
                host.step(ObjStep::RemoveCreatureFromAi);
                let id = host.creature_id();
                let (answer, found) = host.delete_object(id);
                if answer == 0 && found {
                    host.step(ObjStep::Destroy);
                }
                took = true;
            }
        }
        if !took {
            host.step(ObjStep::LoadModel { resref: resref(&model), kind: 10 });
        }
        host.step(ObjStep::PlaceableAppearance(a.appearance));
        host.step(ObjStep::SetId(a.id));
        host.step(ObjStep::SetArea(area));
        if host.add_external_object(a.id) != 0 {
            return Ok(false);
        }
        host.step(ObjStep::AddToAiMaster);
        host.step(ObjStep::LoadLight);
        if let Some(s) = server
            && s.f498 != 0
            && s.f49c == 0
        {
            let id = host.load(0x4);
            if host.area_has(id) {
                host.step(ObjStep::DesiredFade([0, 0, 0, 0]));
                host.step(ObjStep::Fade(0));
            }
        }
    } else {
        if area == 0 {
            return Err(Decline::Refused("placeable 'A' record without an area"));
        }
        host.step(ObjStep::Set { at: 0xe4, value: 0 });
        host.step(ObjStep::DesiredFade([1, 0, 0, 0]));
        host.step(ObjStep::VisibilityOnSetArea(area));
    }
    host.step(ObjStep::Text { at: 0xfc, text: name });
    host.step(ObjStep::JoinArea(module.area_188));
    for (at, v) in BOOL_FIELDS.into_iter().zip(a.bools) {
        host.step(ObjStep::Set { at, value: v });
    }
    host.step(ObjStep::Set { at: 0x128, value: a.hostile });
    host.step(ObjStep::Animate(a.animation));
    let id = host.load(0x4);
    if host.load(0x12c) != 0 {
        host.step(ObjStep::HitcheckRemove(id));
    } else {
        host.step(ObjStep::HitcheckIgnore(id));
    }
    host.step(ObjStep::DefaultTexture);
    if let Some((flag, colour)) = host.server_tint()
        && flag != 0
    {
        let [mut r, mut g, mut b] = tint(colour);
        if host.gob() {
            for (needle, add) in [(&b"Chemical"[..], CHEMICAL), (&b"Plasteel"[..], PLASTEEL)] {
                if contains(&host.model_text(), needle) {
                    r = (f64::from(r) + add) as f32;
                    g = (f64::from(g) + add) as f32;
                    b = (f64::from(b) + add) as f32;
                }
            }
            host.step(ObjStep::Tint(tint_bits([r, g, b])));
        }
    }
    Ok(true)
}

/// over the record's bytes from the lock BOOLs on: always reads them (with the mask's 0x10)
/// stores only on a placeable it found. The handler's answer and the bytes read.
pub fn apply_placeable_lock(id: u32, mask: u32, bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    let found = host.find_placeable(id);
    if mask & 0x10 == 0 {
        return (true, 0);
    }
    let (l, used, overflowed): (LockUpdate, u32, bool) = read_lock(bytes);
    if overflowed {
        return (false, used);
    }
    if found {
        lock_stores(&l, [0x128, 0x118, 0x110, 0x120, 0x140], host);
    }
    (true, used)
}

/// The placeable's 'D' record as reads it: the id, BOOL instant, BOOL hidden, DWORD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceableDelete {
    pub id: u32,
    /// Not 0: the fade takes 0 ms, else 45,000.
    pub instant: u32,
    pub hidden: u32,
    /// The fade's last argument when `hidden` is 0.
    pub dword: u32,
}

/// The placeable's 'D' values from the typed record (`RecordValue::Delete`; meaningful for object type 9): what
/// `apply_placeable_delete` reads from the same bytes (the BOOLs by their first byte).
impl From<&Deletion> for PlaceableDelete {
    fn from(d: &Deletion) -> PlaceableDelete {
        PlaceableDelete { id: d.id.raw(), instant: d.fields[0] & 0xff, hidden: d.fields[1] & 0xff, dword: d.fields[2] }
    }
}

impl From<Deletion> for PlaceableDelete {
    fn from(d: Deletion) -> PlaceableDelete {
        PlaceableDelete::from(&d)
    }
}

/// Reads the placeable's 'D' record; the bytes read, and whether the read ran past the end (the handler then returns 0).
pub fn read_placeable_delete(bytes: &[u8]) -> (PlaceableDelete, u32, bool) {
    let mut r = ClientReader::new(bytes);
    let d = PlaceableDelete { id: r.client_object(), instant: r.boolean(), hidden: r.boolean(), dword: r.dword() };
    (d, r.position(), r.overflowed())
}

/// : the handler's answer and the bytes read.
pub fn apply_placeable_delete(bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    let (d, used, overflowed) = read_placeable_delete(bytes);
    if overflowed {
        return (false, used);
    }
    (apply_placeable_delete_record(&d, host), used)
}

/// for one record already read (the read did not overflow): the handler's answer.
pub fn apply_placeable_delete_record(d: &PlaceableDelete, host: &mut impl ObjectHost) -> bool {
    if !host.find_object(d.id) {
        return false;
    }
    let time = if d.instant != 0 { 0 } else { 45_000 };
    if host.as_placeable() && host.as_placeable() {
        if d.hidden != 0 {
            host.step(ObjStep::Fade(0));
            host.step(ObjStep::DesiredFade([0, 1, time, 0]));
        } else {
            host.step(ObjStep::DesiredFade([0, 1, time, d.dword]));
        }
        host.step(ObjStep::Set { at: 0xe4, value: 1 });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{self, CreateBody};

    #[test]
    fn the_writers_placeable_record_reads_back() {
        let body = CreateBody::Placeable { name: LocWire::Text(b"Footlocker".to_vec()), hostile: true, appearance: 42, word_d8: 0x2710, bools: [1, 0, 1, 0, 1, 1, 0], described: true };
        let bytes = update::create_record(9, 0x8000_0009, &body);
        let (a, used, over) = read_placeable_add(&bytes[2..]);
        assert!(!over);
        assert_eq!(used as usize, bytes.len() - 2);
        assert_eq!((a.id, a.hostile, a.appearance, a.animation, a.bools), (0x8000_0009, 1, 42, 0x2710, [1, 0, 1, 0, 1, 1, 0, 1]));
    }
}
