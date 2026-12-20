//! The trigger's client handlers, over an [`ObjectHost`] (`object_host`), branch for branch in the game's order:
//! - its 'A' record, `HandleServerToPlayerTriggerUpdate_Add`:
//! a new CSWCTrigger (the client's pick and hilite object: a trap's model from traps.2da, else EMPTY), its name
//! trap and hostility flags, cursor, float, the polygon's vertices standalone 0.05 and the render list it joins
//! - its 'D' record, `HandleServerToPlayerTriggerUpdate_Delete`: out of the
//! render list, then a trap's explosion (traps.2da's ExplosionSound at its position, animation 0x15c), a disarm
//! (0x15d) or the object's deletion

use super::door_apply::LocText;
use super::object_host::{Kind, ObjStep, ObjectHost, TRAPS, resref};
use super::read::ClientReader;
use crate::loc::LocWire;
use crate::toserver::Decline;

pub const TRIGGER_ADD: u32 = 0x0081_2650;
pub const TRIGGER_DELETE: u32 = 0x0081_2d80;
pub const TRIGGER_UPDATE: u32 = 0x0081_25b0;

/// The double at (the float 0.05 widened) the vertices' z is standalone by.
pub const LIFT: f64 = 0.05f32 as f64;

/// The trigger's 'A' record as the handler reads it (after the object type BYTE), in the writer's order
/// (`update::CreateBody::Trigger`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerAdd {
    pub id: u32,
    pub name: LocWire,
    pub trapped: u32,
    /// Not trapped: is set and the trigger is displayed (render list 2).
    pub shown: u32,
    pub cursor: u8,
    /// Read when trapped (else 0 and unread): the hostility and the traps.2da row.
    pub hostile: u32,
    pub trap: Option<u8>,
    /// (the float's bits).
    pub float: u32,
    pub text: LocWire,
    pub count: u8,
    /// The vertices read, each as x, y and z + 0.05 (the bits stored); `cut` when the last one's read overflowed.
    pub vertices: Vec<[u32; 3]>,
    pub cut: bool,
    /// The bytes read up to the vertices, and with them (the handler reads the vertices only once the trigger has
    /// joined the object array).
    pub head: u32,
    pub whole: u32,
}

impl TriggerAdd {
    /// The 'A' record's values from the typed record (`RecordValue::Create`: the id and the body): what
    /// `read_trigger_add` gives for the same bytes, the vertices' z standalone 0.05 as it lifts them. The handler keeps a
    /// BOOL's first byte (`ReadBOOL`) and, for a trap, reads the hostility and the traps.2da row; a body of another
    /// type gives `None`. (rc-client-objects-update.)
    pub fn from_body(id: crate::ids::ClientId, body: &crate::update::CreateBody) -> Option<TriggerAdd> {
        let crate::update::CreateBody::Trigger { name, trapped, bool_2f4, byte_33c, hostile, byte_314, float_324, text_34c, vertex_count, vertices } = body else {
            return None;
        };
        let trapped = *trapped & 0xff;
        let vertices: Vec<[u32; 3]> =
            vertices.iter().map(|v| [v[0], v[1], ((f64::from(f32::from_bits(v[2])) + LIFT) as f32).to_bits()]).collect();
        Some(TriggerAdd {
            id: id.raw(),
            name: name.clone(),
            trapped,
            shown: *bool_2f4 & 0xff,
            // The writer sends 10 for a trap; the decoder keeps the BYTE as read.
            cursor: *byte_33c,
            hostile: if trapped != 0 { u32::from(*hostile) } else { 0 },
            trap: (trapped != 0).then_some(*byte_314),
            float: *float_324,
            text: text_34c.clone(),
            count: *vertex_count as u8,
            vertices,
            cut: false,
            head: 0,
            whole: 0,
        })
    }
}

/// Reads the trigger's 'A' record; whether the head (before the vertices) overflowed.
pub fn read_trigger_add(bytes: &[u8]) -> (TriggerAdd, bool) {
    let mut r = ClientReader::new(bytes);
    let id = r.client_object();
    let name = r.loc();
    let trapped = r.boolean();
    let shown = r.boolean();
    let cursor = r.byte();
    let (hostile, trap) = if trapped != 0 { (r.boolean(), Some(r.byte())) } else { (0, None) };
    let float = r.float_bits();
    let text = r.loc();
    let count = r.byte();
    let head = r.position();
    let mut t = TriggerAdd { id, name, trapped, shown, cursor, hostile, trap, float, text, count, vertices: Vec::new(), cut: false, head, whole: head };
    if r.overflowed() {
        return (t, true);
    }
    for _ in 0..count {
        let x = r.float_bits();
        let y = r.float_bits();
        let z = (f64::from(f32::from_bits(r.float_bits())) + LIFT) as f32;
        if r.overflowed() {
            t.cut = true;
            break;
        }
        t.vertices.push([x, y, z.to_bits()]);
    }
    t.whole = r.position();
    (t, false)
}

/// The handler for one record already read: its answer (false where it returns 0) and the bytes it read. Refused
/// without a module, or without an area for a trap (the handler reads through null).
pub fn apply_trigger_add(t: &TriggerAdd, overflowed: bool, host: &mut (impl ObjectHost + LocText)) -> Result<(bool, u32), Decline> {
    if overflowed {
        return Ok((false, t.head));
    }
    let name = host.loc_text(&t.name);
    let text = host.loc_text(&t.text);
    let Some(module) = host.module() else {
        return Err(Decline::Refused("trigger 'A' record without a module"));
    };
    if t.trapped != 0 && module.area == 0 {
        return Err(Decline::Refused("trapped trigger 'A' record without an area"));
    }
    host.step(ObjStep::New(Kind::Trigger));
    let model = match t.trap {
        Some(row) if t.trapped != 0 => host.string_entry(TRAPS, u32::from(row), "Model").unwrap_or_else(|| b"v_mnfrag".to_vec()),
        _ => b"EMPTY".to_vec(),
    };
    host.step(ObjStep::LoadModel { resref: resref(&model), kind: 9 });
    host.step(ObjStep::SetId(t.id));
    host.step(ObjStep::SetArea(module.area));
    if host.add_external_object(t.id) != 0 {
        return Ok((false, t.head));
    }
    host.step(ObjStep::AddToAiMaster);
    host.step(ObjStep::Text { at: 0x100, text: name });
    if t.trapped != 0 {
        host.step(ObjStep::Set { at: 0x108, value: 1 });
        host.step(ObjStep::SetByte { at: 0x148, value: t.trap.unwrap_or(0) });
    } else if t.shown != 0 {
        host.step(ObjStep::Set { at: 0x10c, value: 1 });
    }
    host.step(ObjStep::Set { at: 0x114, value: t.hostile });
    host.step(ObjStep::TriggerCursor(u32::from(t.cursor)));
    host.step(ObjStep::Set { at: 0x118, value: t.float });
    if (host.load(0x130) as i32) < i32::from(t.count) {
        host.step(ObjStep::Vertices { count: u32::from(t.count) });
    }
    for (i, &xyz) in t.vertices.iter().enumerate() {
        host.step(ObjStep::Vertex { index: i as u32, xyz });
    }
    if t.cut {
        return Ok((false, t.whole));
    }
    if t.trapped != 0 {
        host.step(ObjStep::JoinArea(module.area_188));
    } else if t.shown != 0 {
        host.step(ObjStep::AddToRenderList(2));
        host.step(ObjStep::DisplayTrigger(1));
    } else {
        host.step(ObjStep::AddToRenderList(1));
    }
    let special = host.special_display();
    host.step(ObjStep::SpecialDisplay(special));
    host.step(ObjStep::Text { at: 0x140, text });
    Ok((true, t.whole))
}

/// The trigger's 'D' record (its id and a BYTE: 1 the trap explodes, 2 it is disarmed, else the trigger goes): the
/// handler's answer and the bytes read.
pub fn apply_trigger_delete(bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    let mut r = ClientReader::new(bytes);
    let id = r.client_object();
    let how = r.byte();
    let used = r.position();
    if r.overflowed() || !host.find_trigger(id) {
        return (false, used);
    }
    host.step(ObjStep::RemoveFromRenderList);
    match how {
        1 => {
            let row = host.load(0x148) as u8;
            if row != 0xff
                && let Some(sound) = host.string_entry(TRAPS, u32::from(row), "ExplosionSound")
            {
                let position = [host.load(0x24), host.load(0x28), host.load(0x2c)];
                host.step(ObjStep::OneShotSound { resref: resref(&sound), position });
            }
            host.step(ObjStep::FireAndForget(0x15c));
            (true, used)
        }
        2 => {
            host.step(ObjStep::FireAndForget(0x15d));
            (true, used)
        }
        _ => {
            let (answer, found) = host.delete_object(id);
            if answer != 0 || !found {
                return (false, used);
            }
            if host.deleted_trigger() {
                host.step(ObjStep::Destroy);
            }
            (true, used)
        }
    }
}

/// over the record's bytes from its lock part on: for a trap with the mask's 0x10
/// a BOOL stored (before the overflow test) and the hilite set to its opposite. The answer and the bytes read.
pub fn apply_trigger_update(id: u32, mask: u32, bytes: &[u8], host: &mut impl ObjectHost) -> (bool, u32) {
    if !host.find_trigger(id) {
        return (false, 0);
    }
    if mask & 0x10 == 0 || host.load(0x108) == 0 {
        return (true, 0);
    }
    let mut r = ClientReader::new(bytes);
    let hostile = r.boolean();
    host.step(ObjStep::Set { at: 0x114, value: hostile });
    if r.overflowed() {
        return (false, r.position());
    }
    host.step(ObjStep::TriggerHilite(u32::from(hostile == 0)));
    (true, r.position())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{self, CreateBody};

    #[test]
    fn the_writers_trigger_record_reads_back() {
        let v = |x: f32, y: f32, z: f32| [x.to_bits(), y.to_bits(), z.to_bits()];
        let body = CreateBody::Trigger {
            name: LocWire::Text(b"Mine".to_vec()),
            trapped: 1,
            bool_2f4: 0,
            byte_33c: 0,
            hostile: true,
            byte_314: 4,
            float_324: 2.5f32.to_bits(),
            text_34c: LocWire::Text(Vec::new()),
            vertex_count: 2,
            vertices: vec![v(1.0, 2.0, 3.0), v(-1.0, 0.5, 0.0)],
        };
        let bytes = update::create_record(7, 0x8000_0007, &body);
        let (t, over) = read_trigger_add(&bytes[2..]);
        assert!(!over && !t.cut);
        assert_eq!(t.whole as usize, bytes.len() - 2);
        // The writer sends the cursor BYTE 10 for a trap.
        assert_eq!((t.trapped, t.cursor, t.hostile, t.trap, t.count), (1, 10, 1, Some(4), 2));
        assert_eq!(t.vertices[0], [1.0f32.to_bits(), 2.0f32.to_bits(), ((3.0f64 + LIFT) as f32).to_bits()]);
    }

    /// The typed record gives the values the handler's own reader reads from the same bytes
    /// trapped or not (rc-client-objects-update's `TriggerAdd::from_body`).
    #[test]
    fn the_typed_body_gives_what_the_handlers_reader_reads() {
        let v = |x: f32, y: f32, z: f32| [x.to_bits(), y.to_bits(), z.to_bits()];
        for trapped in [0u32, 1] {
            // The decoder keeps the cursor BYTE as read: 10 when trapped.
            let body = CreateBody::Trigger {
                name: LocWire::Text(b"Mine".to_vec()),
                trapped,
                bool_2f4: 1,
                byte_33c: if trapped != 0 { 10 } else { 3 },
                hostile: trapped != 0,
                byte_314: if trapped != 0 { 4 } else { 0 },
                float_324: 2.5f32.to_bits(),
                text_34c: LocWire::Text(b"dest".to_vec()),
                vertex_count: 3,
                vertices: vec![v(1.0, 2.0, 3.0), v(-1.0, 0.5, 0.0), v(7.0, 7.0, -2.25)],
            };
            let bytes = update::create_record(7, 0x8000_0007, &body);
            let (read, over) = read_trigger_add(&bytes[2..]);
            assert!(!over && !read.cut);
            let typed = TriggerAdd::from_body(crate::ids::ClientId(0x8000_0007), &body).expect("a trigger body");
            // `head` and `whole` are the reader's byte counts, which the typed record does not know.
            assert_eq!(TriggerAdd { head: read.head, whole: read.whole, ..typed }, read, "trapped {trapped}");
        }
        assert!(TriggerAdd::from_body(crate::ids::ClientId(1), &CreateBody::Other).is_none());
    }
}
