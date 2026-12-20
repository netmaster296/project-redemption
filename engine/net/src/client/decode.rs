//! The guest's typed decoder: a server-to-player frame as values, the other half of `consume`.
//!
//! `consume.rs` says how many bytes the game's handler reads; this module keeps what it reads.
//! They are **one reading**: `consume::run` walks a frame once, and when it is given a sink it
//! leaves each record of a 5/1 frame there, so a typed record's length is the length the
//! consumed-length shadow measures, by construction (`decode_agrees_with_consume` in
//! tests/client_decode.rs checks every recorded frame all the same).
//!
//! What is typed so far: the 5/1 envelope, and its records 'U' (every object type, as the
//! writers' own struct `update::UpdateObject`), 'A' (`update::CreateBody`, with its object type and
//! id), 'D' (`world::Deletion`), 'W' (the stage and the stage count) and 'P' (`update::Appearance`
//! with the id as sent; rc-client-appearance); the single messages 5/2 (`Message::ObjectControl`)
//! and 3/8 (`Message::UnloadModule`). The other records ('G', 'I') keep their kind, start and length
//! (`RecordValue::Other`) until their package lands; every other major is a length only. Ids inside the structs are `ClientId` in the wire form
//! so `RecordValue::rebuild` builds each typed record back byte for
//! byte (`update::update_object`, `update::create_record`, `stages::delete_record` or
//! `stages::single_record`, `stages::trailer`, `update::appearance_record`; the exceptions are listed
//! under "What does not round trip").
//!
//! # What the client reads is not what the writer decided
//!
//! The writer's struct holds some inputs the client never sees (a lock's reputation and
//! factions, the path's cursor). A decoder cannot invert those, so it returns the canonical
//! form: `Lockable::Wire` (the BOOLs as sent), a `Path` with `count_8c = 2 * count`
//! `start_9c = 0`, `own_creature = true`, and the `Vfx` entries' `key` the entry's index.
//!
//! # What does not round trip
//!
//! `write(decode(frame)) == frame` for every frame the server writes. A frame the game's
//! reader accepts but the writer never produces is decoded as the game reads it and may build
//! back differently: a BOOL whose upper three bytes are not 0 (the game keeps the first byte
//! the structs keep the DWORD where the writer takes a DWORD, and `bool` where it takes a
//! `bool`), a signaling NaN (quieted by the x87 load, as in the game), an action target BYTE
//! other than 1 or 2, an orientation-target BYTE other than 0 or 1, an attack count of 0 (the
//! client reads none; the writer, with `attack_byte` 0xff, would count 256: decoded as an empty
//! list, which builds back as the 0).
//!
//! The 'A' and 'D' records read more or less than their writers' structs say in a few places, all
//! of one kind: a BOOL read by its first byte and kept as a `bool` (a creature's in-party BYTE is
//! `== 1`, as the handler's `SetInParty`), a door's second BYTE only when the first is 0 (else 0 in
//! the struct), a trigger's cursor BYTE kept in `byte_33c` whether or not it is trapped (the writer
//! sends 10 then), an item's name BOOL and its mask of the eight trailing BYTEs (the writer sends 1
//! and 0xff: a record with another value reads the BYTEs its mask says and builds back as 0xff)
//! and an area of effect's object id in the server form (`ClientId::server`, bit 31 cleared). A
//! 'D' record's first BOOL picks the writer: 1 is `stages::delete_record`'s, 0 `single_record`'s
//! with the object in the player's area; any other value, and an object type the dispatcher does
//! not know (it reads no id for it), is not rebuilt (`rebuild` gives `None`).
//!
//! The 'P' record's canonical forms: the flags are the WORD as sent (a full block, which the writer
//! is called with as 0xffffffff, comes back 0xffff and writes the same WORD); an equipment 'D'
//! entry's id is not kept (the writer sends OBJECT_INVALID; the handler only remembers it as the
//! last id it read); its items' details have the name BOOL and the mask of the item 'A' above.
//!
//! # Record-level fallback
//!
//! `decode_update` decodes one 'U' record from where the game's per-record function
//! starts reading, for the runtime hook on it: apply it entirely or leave it to
//! the game.

use super::consume::{Consumed, NoView, Res, Stop, check, fits, run};
use super::read::ClientReader;
use super::world::{Applied, ClientWorld, Deletion};
use crate::ids::ClientId;
use crate::stages::{self, Luo};
use crate::toserver::Decline;
use crate::update::{
    ActionTarget, Appearance, Attack, CreateBody, CreatureAnimation, CreatureFields, Lockable, Party, Path, Sheet, UpdateObject, Vfx, anim_sends_action,
    anim_sends_attacks, anim_sends_target,
};

pub use super::consume::ClientView;

/// One record of a 5/1 frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The record's kind byte: 'A', 'D', 'G', 'I', 'P', 'U' or 'W'.
    pub kind: u8,
    /// Where it starts in the frame's body (the bytes after 'P', the major and the minor): the
    /// kind byte.
    pub start: u32,
    /// Its length, the kind byte included. `start + consumed` is where the next record starts.
    pub consumed: u32,
    pub value: RecordValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordValue {
    /// A 'U' record, in the writer's struct.
    Update(Box<UpdateObject>),
    /// An 'A' record: the object type BYTE, the id and the type's body in the
    /// writer's struct. A type the dispatcher does not know has `CreateBody::Other` and no id
    /// (`ClientId::INVALID`).
    Create { object_type: u8, id: ClientId, body: CreateBody },
    /// A 'D' record.
    Delete(Deletion),
    /// The 'W' record: the stage and the stage count as sent (the handler takes a
    /// count of 0 as 1).
    Trailer { stage: u8, stages: u8 },
    /// A 'P' record: the
    /// creature's id as sent and the record in the writer's struct (`update::Appearance`, its `id` the
    /// server form). A 'P' whose first BYTE is not 5, or whose equipment holds an entry of a kind other
    /// than 'A' or 'D', is `Other` (consume.rs `appearance_record`).
    Appearance { id: ClientId, value: Box<Appearance> },
    /// A record whose package has not landed ('G', 'I'): its length is known, its fields are not
    /// decoded.
    Other,
}

impl RecordValue {
    /// The record's bytes built again by the writers (kind byte included), for the typed records
    /// whose writer takes what the decoder keeps; `None` for `Other` and for the shapes the
    /// module's header says do not build back (a 'D' whose first BOOL is neither 0 nor 1, an
    /// object type without a body).
    pub fn rebuild(&self) -> Option<Vec<u8>> {
        match self {
            RecordValue::Update(u) => Some(crate::update::update_object(u)),
            RecordValue::Create { object_type, id, body } => {
                (!matches!(body, CreateBody::Other)).then(|| crate::update::create_record(*object_type, id.server().raw(), body))
            }
            RecordValue::Delete(d) => rebuild_delete(d),
            RecordValue::Trailer { stage, stages: count } => stages::trailer(true, 0, u32::from(*stage), u32::from(*count)).map(|(bytes, _)| bytes),
            RecordValue::Appearance { value, .. } => Some(crate::update::appearance_record(value)),
            RecordValue::Other => None,
        }
    }
}

/// A 'D' record's writer, from its values: the stage's (`delete_record`) or, for a first BOOL of
/// 0, the single record's with the object in the player's area.
fn rebuild_delete(d: &Deletion) -> Option<Vec<u8>> {
    let f = d.fields;
    let id = d.id.server().raw();
    let luo = match d.object_type {
        5 => Luo { object_type: 5, id, dword_154: f[1], dword_15c: f[2], dword_158: f[3] },
        9 => Luo { object_type: 9, id, dword_154: f[1], dword_15c: f[2], dword_158: 0 },
        6 | 10 | 11 => Luo { object_type: d.object_type, id, ..Default::default() },
        7 => Luo { object_type: 7, id, dword_15c: f[0], ..Default::default() },
        _ => return None,
    };
    match (d.object_type, f[0]) {
        (7 | 10 | 11, _) | (_, 1) => Some(stages::delete_record(&luo)),
        (_, 0) => Some(stages::single_record(&luo, true)),
        _ => None,
    }
}

/// A single message of a frame that is not a 5/1, which the client acts on: what the frame decoder
/// hands `PlayerApply::object_control` and `SessionApply::unload_module`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// 5/2: the object the player controls now (`decode_object_control`).
    ObjectControl(ClientId),
    /// 3/8: the module is unloaded.
    UnloadModule,
}

/// Why a frame was not decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A shape the decoder leaves alone, and why (the stats key, as `Consumed::NotDecoded`).
    NotDecoded(&'static str),
    /// A read ran past the end of the frame.
    Short,
}

/// A frame that was not decoded, with the records read before the decoder stopped (the runtime
/// can still use those).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub reason: Reason,
    pub partial: Vec<Record>,
}

/// A decoded frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub major: u8,
    pub minor: u8,
    /// The body's length: the frame less its three header bytes.
    pub body_len: u32,
    /// What the game's handler reads (`consume`'s answer for the same frame).
    pub consumed: Consumed,
    /// The records of a 5/1 frame, in wire order; empty for every other message.
    pub records: Vec<Record>,
    /// The 5/2 or 3/8 message the game's handler acts on (`None` for every other frame, and for a
    /// 5/2 whose body is not exactly the id: is called only for that).
    pub message: Option<Message>,
}

/// Decodes a frame with no view of the client: whatever depends on the client's own objects
/// (a trigger's 0x10 bit, a door's) is `NotDecoded`.
pub fn decode(frame: &[u8]) -> Result<Decoded, DecodeError> {
    decode_with(frame, &NoView)
}

/// `decode`, with a view of the client for the shapes that depend on it.
pub fn decode_with(frame: &[u8], view: &dyn ClientView) -> Result<Decoded, DecodeError> {
    let mut records = Vec::new();
    let consumed = run(frame, view, Some(&mut records));
    let reason = match consumed {
        Consumed::Short => Reason::Short,
        Consumed::NotDecoded(why) => Reason::NotDecoded(why),
        consumed => {
            let message = single_message(frame);
            return Ok(Decoded { major: frame[1], minor: frame[2], body_len: frame.len() as u32 - 3, consumed, records, message });
        }
    };
    Err(DecodeError { reason, partial: records })
}

/// The single messages a frame carries that the client acts on (`Message`).
fn single_message(frame: &[u8]) -> Option<Message> {
    match (frame.first()?, frame.get(1)?, frame.get(2)?) {
        (b'P', 5, 2) => decode_object_control(frame).map(Message::ObjectControl),
        // case 7 reads nothing and unloads, whatever else the body holds.
        (b'P', 3, 8) => Some(Message::UnloadModule),
        _ => None,
    }
}

/// 5/2: the id of the object the player
/// now controls, or `None` for anything else. the engine calls
/// (`SetPlayerCreature`, the camera, the 'p' 14/2 reply) only when the read did not
/// overflow and nothing is left unread, so a body that is not exactly the one id is `None`.
pub fn decode_object_control(frame: &[u8]) -> Option<ClientId> {
    if frame.len() != 3 + 4 || frame[0] != b'P' || frame[1] != 5 || frame[2] != 2 {
        return None;
    }
    let mut r = ClientReader::new(&frame[3..]);
    let id = ClientId(r.client_object());
    (!r.overflowed() && !r.underflowed()).then_some(id)
}

impl Decoded {
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// The 'U' records, in wire order.
    pub fn updates(&self) -> impl Iterator<Item = &UpdateObject> {
        self.records.iter().filter_map(|r| match &r.value {
            RecordValue::Update(u) => Some(&**u),
            _ => None,
        })
    }

    /// Where record `i` starts in the body: the position at which the game's own loop takes
    /// over after Rust applied the records before it.
    pub fn rest_from(&self, i: usize) -> Option<u32> {
        self.records.get(i).map(|r| r.start)
    }

    /// Applies the records in order through `world` until one is left to the game; returns how
    /// many were applied and why the next one was not (`Ok` when all were).
    pub fn apply_prefix(&self, world: &mut impl ClientWorld) -> (usize, Applied) {
        for (i, record) in self.records.iter().enumerate() {
            let applied = apply_record(record, world);
            if applied.is_err() {
                return (i, applied);
            }
        }
        (self.records.len(), Ok(()))
    }

    /// Every record applied in order, a declined one recorded and the loop going on: the game's
    /// loop ignores its handlers' results, so a record the client does not take never
    /// stops the frame. One entry per record: its kind byte and the verdict. A frame that is not
    /// a 5/1 has at most one entry: for a 5/2 or a 3/8 whose message is typed, the minor (2 or 8)
    /// and what `object_control` or `unload_module` answered; any other frame has none.
    /// (`apply_prefix` stays what the runtime uses: it stops where the game's own handler must take
    /// over.)
    pub fn apply_all(&self, world: &mut impl ClientWorld) -> Vec<(u8, Applied)> {
        let mut out: Vec<(u8, Applied)> = self.records.iter().map(|r| (r.kind, apply_record(r, world))).collect();
        match self.message {
            Some(Message::ObjectControl(id)) => out.push((self.minor, world.object_control(id))),
            Some(Message::UnloadModule) => out.push((self.minor, world.unload_module())),
            None => {}
        }
        out
    }

    /// `apply_prefix`'s verdict: `Ok` when every record was applied.
    pub fn apply(&self, world: &mut impl ClientWorld) -> Applied {
        self.apply_prefix(world).1
    }
}

/// One record through the client's typed methods.
fn apply_record(record: &Record, world: &mut impl ClientWorld) -> Applied {
    match &record.value {
        RecordValue::Update(u) => world.update_object(u),
        RecordValue::Create { object_type, id, body } => world.create_object(*id, *object_type, body),
        RecordValue::Delete(d) => world.delete_object(d),
        RecordValue::Trailer { stage, stages } => world.end_of_update(*stage, *stages),
        RecordValue::Appearance { id, value } => world.appearance(*id, value),
        RecordValue::Other => Err(Decline::Left("record not typed")),
    }
}

/// One 'U' record, decoded from `bytes` = the message from where starts reading (the
/// 'U' kind byte is already behind it): the object type BYTE, the id, the mask and the rest.
/// Returns the record and how many bytes of `bytes` it used.
pub fn decode_update(bytes: &[u8], view: &dyn ClientView) -> Result<(UpdateObject, u32), Reason> {
    let mut r = ClientReader::new(bytes);
    match read_update(&mut r, view) {
        Ok(u) => Ok((u, r.position())),
        Err(Stop::Not(why)) => Err(Reason::NotDecoded(why)),
        Err(Stop::Short) => Err(Reason::Short),
    }
}

fn bytes3(r: &mut ClientReader) -> [u32; 3] {
    [r.float_bits(), r.float_bits(), r.float_bits()]
}

/// 'U': a BYTE object type, the id and the DWORD mask, then the type's handler
/// (a creature's CreatureUpdate_Update, every other type and the type's own
/// 0x10 block). The reads are the game's; the values go in the writer's struct.
pub(super) fn read_update(r: &mut ClientReader, view: &dyn ClientView) -> Res<UpdateObject> {
    let object_type = r.byte();
    let id = ClientId(r.client_object());
    let mask = r.dword();
    check(r)?;
    let mut u = UpdateObject { object_type, id, mask, ..Default::default() };
    if object_type == crate::update::CREATURE {
        creature_update(r, &mut u)?;
    } else {
        other_update(r, &mut u, view)?;
    }
    check(r)?;
    Ok(u)
}

/// and the type's 0x10 block, for every type but the creature.
fn other_update(r: &mut ClientReader, u: &mut UpdateObject, view: &dyn ClientView) -> Res {
    let mask = u.mask;
    if mask & 1 != 0 {
        u.position = bytes3(r);
    }
    if mask & 2 != 0 {
        u.orientation = bytes3(r);
    }
    if mask & 0x20 != 0 {
        u.portrait = r.word();
        if u.portrait > 0xfffd {
            u.portrait_resref = r.resref(16);
        }
    }
    if mask & 4 != 0 {
        u.anim_speed = r.float_bits();
        u.animation = r.word();
    }
    check(r)?;
    if mask & 8 != 0 {
        u.effects = effects(r)?;
    }
    if mask & 0x10 == 0 {
        return Ok(());
    }
    let bools = |r: &mut ClientReader, n: usize| -> Res<Lockable> {
        let values: Vec<u32> = (0..n).map(|_| r.boolean_raw()).collect();
        check(r)?;
        Ok(Lockable::from_wire(&values))
    };
    u.lockable = match u.object_type {
        // Placeable: 4 BOOLs.
        9 => bools(r, 4)?,
        7 => match view.trigger_trapped(u.id.raw()) {
            Some(true) => bools(r, 1)?,
            Some(false) => Lockable::from_wire(&[]),
            None => return Err(Stop::Not("5/1 'U' trigger 0x10 (depends on the client's trigger)")),
        },
        // Door: 4 BOOLs, when the client has the door.
        10 => match view.door_known(u.id.raw()) {
            Some(true) => bools(r, 4)?,
            Some(false) => Lockable::from_wire(&[]),
            None => return Err(Stop::Not("5/1 'U' door 0x10 (depends on the client's door)")),
        },
        // Items and type 0xb read nothing more.
        _ => Lockable::None,
    };
    Ok(())
}

/// HandleServerToPlayerUpdateVisualEffects: a WORD count, then per entry a BYTE kind
/// a WORD effect and, for a beam, an object id and a BYTE.
fn effects(r: &mut ClientReader) -> Res<Vec<(u8, Vfx)>> {
    let count = r.word();
    check(r)?;
    fits(r, u32::from(count), 3)?;
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let kind = r.byte();
        let id = r.word();
        check(r)?;
        let beam = super::consume::is_beam(id);
        let mut vfx = Vfx { key: u32::from(i), id, object: ClientId::INVALID, byte8: 0, beam };
        if beam {
            vfx.object = ClientId(r.client_object());
            vfx.byte8 = r.byte();
            check(r)?;
        }
        out.push((kind, vfx));
    }
    Ok(out)
}

/// A creature's 'U'. The handler's order: 1, 2, 0x20, 4 (the
/// speed, the animation and its sets), 8, then for 4 the path BYTE and the path, then 0x40
/// 0x100, 0x40000, 0x200, 0x400, 0x80000, 0x10000, 0x4000, 0x8000, 0x20000, 0x800, 0x1000.
/// Bit 0x2000 reads nothing.
fn creature_update(r: &mut ClientReader, u: &mut UpdateObject) -> Res {
    let mask = u.mask;
    if mask & 1 != 0 {
        u.position = bytes3(r);
    }
    if mask & 2 != 0 {
        u.orientation = bytes3(r);
        u.orientation_target = Some(if r.byte() != 0 { ClientId(r.client_object()) } else { ClientId::INVALID });
    }
    if mask & 0x20 != 0 {
        u.portrait = r.word();
        check(r)?;
        if u.portrait > 0xfffd {
            u.portrait_resref = r.resref(16);
            check(r)?;
        }
    }
    if mask & 4 != 0 {
        u.anim_speed = r.float_bits();
        check(r)?;
        u.animation = r.word();
        u.creature_animation = Some(creature_animation(r, u.animation)?);
    }
    if mask & 8 != 0 {
        u.effects = effects(r)?;
    }
    if mask & 4 != 0 {
        u.path = path(r)?;
    }
    creature_fields(r, mask, &mut u.creature)
}

/// The creature part of the 0x4 bit's first block, after the animation WORD.
fn creature_animation(r: &mut ClientReader, animation: u16) -> Res<CreatureAnimation> {
    let mut c = CreatureAnimation::default();
    // The attack animations: a count and that many attacks (a count of 0 reads none, though the
    // server's loop counts 256 for its wrap).
    if anim_sends_attacks(animation) {
        let n = r.byte();
        c.attack_byte = n.wrapping_sub(1);
        for _ in 0..n {
            c.attacks.push(Attack {
                target: ClientId(r.client_object()),
                w12: r.word(),
                w14: r.word(),
                w08: r.word(),
                b5c: r.byte(),
                w64: r.word(),
                damage: r.word(),
                b40: r.boolean_raw(),
                b48: r.boolean_raw(),
                b3a: r.byte(),
            });
        }
        check(r)?;
    }
    if anim_sends_action(animation) {
        c.action = r.dword();
        c.action_object = ClientId(r.client_object());
        check(r)?;
    }
    if anim_sends_target(animation) {
        c.target = match r.byte() {
            1 => Some(ActionTarget::Object(ClientId(r.client_object()))),
            2 => Some(ActionTarget::Point(bytes3(r))),
            _ => None,
        };
        c.dword_1ec = r.dword();
        check(r)?;
    }
    Ok(c)
}

/// The path BYTE and the point count; with points a BOOL (and a FLOAT when it is set) and 3
/// FLOATs a point. The client reads the points in every branch but one (a stationary animation
/// with a path BYTE unlike the creature's), and the server sends no points for a stationary
/// animation.
fn path(r: &mut ClientReader) -> Res<Path> {
    let mut p = Path { byte_28: r.byte(), own_creature: true, ..Default::default() };
    let count = r.word();
    check(r)?;
    p.count_8c = i32::from(count) * 2;
    if count != 0 {
        p.bool_1138 = r.boolean_raw();
        if p.bool_1138 & 0xff != 0 {
            p.float_1130 = r.float_bits();
        }
        check(r)?;
        fits(r, u32::from(count), 12)?;
        for _ in 0..count {
            let (x, y, z) = (r.float_bits(), r.float_bits(), r.float_bits());
            p.points.push((x, y));
            p.point_z.push(z);
        }
        check(r)?;
    }
    Ok(p)
}

/// The creature-only fields after the path, in the handler's order.
fn creature_fields(r: &mut ClientReader, mask: u32, c: &mut CreatureFields) -> Res {
    if mask & 0x40 != 0 {
        c.w1114 = r.word();
        c.b1116 = r.byte();
        c.w1120 = r.word();
        c.ai_reputation = r.byte();
        c.b511 = r.byte();
        c.bool_11e4 = r.boolean_raw();
        c.bool_520 = r.boolean_raw();
        check(r)?;
        if c.b1116 == 2 {
            c.id_1118 = ClientId(r.client_object());
            check(r)?;
        }
    }
    if mask & 0x100 != 0 {
        c.floats_100 = [r.float_bits(), r.float_bits()];
    }
    if mask & 0x40000 != 0 {
        c.area = ClientId(r.client_object());
    }
    if mask & 0x200 != 0 {
        c.tile = [r.dword(), r.dword()];
    }
    if mask & 0x400 != 0 {
        c.hit_points = [r.word(), r.word(), r.word(), r.word()];
    }
    if mask & 0x80000 != 0 {
        c.force_points = [r.word(), r.word(), r.word(), r.word()];
    }
    check(r)?;
    if mask & 0x10000 != 0 {
        c.names = Some((r.loc(), r.loc()));
        check(r)?;
    }
    if mask & 0x4000 != 0 {
        let mut p = Party { bool_10e8: r.boolean_raw(), ..Default::default() };
        p.flag_40 = r.boolean_raw() & 0xff != 0;
        p.singleton = r.boolean_raw();
        p.leader = r.boolean_raw() & 0xff != 0;
        p.bool_1038 = r.boolean_raw();
        // The fifth BOOL says a commander follows: its id and two names.
        if p.bool_1038 & 0xff != 0 {
            p.commander = Some((ClientId(r.client_object()), r.loc(), r.loc()));
        }
        p.bool_10f8 = r.boolean_raw();
        p.bool_10f4 = r.boolean_raw();
        c.party = p;
        check(r)?;
    }
    if mask & 0x8000 != 0 {
        c.visibility = Some([r.boolean_raw(), r.boolean_raw(), r.boolean_raw()]);
    }
    if mask & 0x20000 != 0 {
        c.detect = r.byte();
    }
    if mask & 0x800 != 0 {
        c.damage_level = r.byte();
    }
    check(r)?;
    if mask & 0x1000 != 0 {
        let mut s = Sheet { w0e0: r.word(), s0e4: r.exo_string(), ..Default::default() };
        s.b0ec = r.byte();
        s.b064 = r.byte();
        s.w18a = r.word();
        s.w18c = r.word();
        s.d1110 = r.dword();
        s.tag = r.exo_string();
        s.bool_f8 = r.boolean_raw();
        let classes = r.byte();
        check(r)?;
        for _ in 0..classes {
            s.classes.push((r.byte(), r.byte()));
        }
        c.sheet = s;
        check(r)?;
    }
    Ok(())
}

