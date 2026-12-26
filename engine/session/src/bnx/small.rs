//! The small kinds' codecs, one section each: BNXL (ping), BNXP / BNXS / BNXQ (a creature's
//! place), BNXK (resource sources), BNXR / BNXF / BNXD (the save stream), BNXM (module hold)
//! BNXC / BNXA (orders), BNXZ (pause), BNXN (a floating note). Pure; the runtime modules keep the game-memory side and call
//! these.
//!
//! Strictness: every decoder here takes exactly the layout its encoder writes. The readers they
//! replace in legacy-hook ignored bytes after the body (BNXP, BNXS, BNXQ, BNXC, BNXA, BNXL); our
//! senders never write any.

use super::codec::{DecodeError, Reader, Writer, body};
use super::BnxKind;

// --- BNXL: ping -----------------------------------------------------------------------------------

/// BNXL, both ways. The guest sends a request (a sequence number and its clock in ms, 12 bytes)
/// the host answers with the same and its update interval in ms (16 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ping {
    Request { seq: u32, clock_ms: u32 },
    Echo { seq: u32, clock_ms: u32, host_ms: u32 },
    Accepts { seq: u32, clock_ms: u32, bits: u32 },
}

/// The third word of an `Accepts` ("ACPT" read little-endian), which tells it from an echo with four bytes more.
pub const ACCEPTS_MAGIC: u32 = u32::from_le_bytes(*b"ACPT");
/// `Accepts` bit: BNXU's second layout (the host's maxima after each entry).
pub const ACCEPTS_REPLICA_MAXIMA: u32 = 1;
/// `Accepts` bit (protocol 6): BNXX's action queue strip of the creature the guest controls (envelope.rs).
pub const ACCEPTS_ACTION_QUEUE: u32 = 2;

/// The host stores a player's `Accepts` bits by replacing the whole set, so every `Accepts` a guest sends carries
/// every bit it wants: this builds that set from the guest's keys (legacy-hook coop_remote.rs `accepts_bits`).
pub fn accepts_set(replica_maxima: bool, action_queue: bool) -> u32 {
    (if replica_maxima { ACCEPTS_REPLICA_MAXIMA } else { 0 }) | (if action_queue { ACCEPTS_ACTION_QUEUE } else { 0 })
}

/// The bits of an `Accepts`, named for the host's log: "[BNXU maxima, BNXX action queue]", an unknown bit as its
/// value ("bit 0x4"), "[]" for none.
pub fn accepts_names(bits: u32) -> String {
    let names: Vec<String> = (0..32)
        .map(|i| 1u32 << i)
        .filter(|b| bits & b != 0)
        .map(|b| match b {
            ACCEPTS_REPLICA_MAXIMA => "BNXU maxima".to_string(),
            ACCEPTS_ACTION_QUEUE => "BNXX action queue".to_string(),
            other => format!("bit {other:#x}"),
        })
        .collect();
    format!("[{}]", names.join(", "))
}

pub fn encode_ping_accepts(seq: u32, clock_ms: u32, bits: u32) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Ping);
    w.u32(seq).u32(clock_ms).u32(ACCEPTS_MAGIC).u32(bits);
    w.finish()
}

pub fn encode_ping_request(seq: u32, clock_ms: u32) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Ping);
    w.u32(seq).u32(clock_ms);
    w.finish()
}

pub fn encode_ping_echo(seq: u32, clock_ms: u32, host_ms: u32) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Ping);
    w.u32(seq).u32(clock_ms).u32(host_ms);
    w.finish()
}

/// A request is the 12-byte frame, an echo the 16-byte one, an `Accepts` the 20-byte one whose third word is
/// `ACCEPTS_MAGIC`.
pub fn decode_ping(frame: &[u8]) -> Result<Ping, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Ping)?);
    let (seq, clock_ms) = (r.u32()?, r.u32()?);
    if r.0.is_empty() {
        return Ok(Ping::Request { seq, clock_ms });
    }
    let host_ms = r.u32()?;
    if r.0.len() == 4 && host_ms == ACCEPTS_MAGIC {
        let bits = r.u32()?;
        return Ok(Ping::Accepts { seq, clock_ms, bits });
    }
    r.finish()?;
    Ok(Ping::Echo { seq, clock_ms, host_ms })
}

// --- BNXP, BNXS, BNXQ: a creature's place ---------------------------------------------------------

/// The body of BNXP (a guest's creature moved: id, position, facing), BNXS (before each move, the
/// client's trigger check: id, from, to) and BNXQ (the host's correction after a refused move: id,
/// position, facing): a creature id and two vectors. The id is a **client** id (bit 31 set) in BNXP
/// and BNXS and a **server** id in BNXQ ([`BnxKind::id_form`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub id: u32,
    pub a: [f32; 3],
    pub b: [f32; 3],
}

/// 4 + 4 + 24.
pub const MOVEMENT_LEN: usize = 32;

/// `kind` is `Move`, `Subareas` or `Correct`.
pub fn encode_movement(kind: BnxKind, m: &Movement) -> Vec<u8> {
    let mut w = Writer::new(kind);
    w.u32(m.id);
    m.a.iter().chain(&m.b).for_each(|&v| {
        w.f32(v);
    });
    w.finish()
}

pub fn decode_movement(kind: BnxKind, frame: &[u8]) -> Result<Movement, DecodeError> {
    if !matches!(kind, BnxKind::Move | BnxKind::Subareas | BnxKind::Correct) {
        return Err(DecodeError::Invalid("not a movement kind"));
    }
    let mut r = Reader(body(frame, kind)?);
    let m = Movement { id: r.u32()?, a: r.vec3()?, b: r.vec3()? };
    r.finish()?;
    Ok(m)
}

// --- BNXK: resource sources -----------------------------------------------------------------------

/// One resource source the host has registered: a type byte, a class byte and the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub kind: u8,
    pub class: u8,
    pub name: Vec<u8>,
}

/// The longest name on the wire (its length is one byte).
pub const MAX_SOURCE_NAME: usize = 255;

/// BNXK's body is entries to the end of the frame, each `kind, class, name length, name`. A name
/// over 255 bytes is cut.
pub fn encode_sources(sources: &[Source]) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Sources);
    for s in sources {
        let name = &s.name[..s.name.len().min(MAX_SOURCE_NAME)];
        w.u8(s.kind).u8(s.class).u8(name.len() as u8).bytes(name);
    }
    w.finish()
}

/// What a BNXK holds. The one lenient decoder: the guest registers the sources that came whole
/// before a cut (`add_sources` always did), so a frame cut inside an entry gives the entries before
/// it and `truncated`; one cut inside the 3-byte header of the next does too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sources {
    pub sources: Vec<Source>,
    pub truncated: bool,
}

/// Maximum number of resource source entries accepted from a single BNXK frame.
pub const MAX_SOURCES: usize = 4096;

pub fn decode_sources(frame: &[u8]) -> Result<Sources, DecodeError> {
    let mut rest = body(frame, BnxKind::Sources)?;
    let mut sources = Vec::new();
    while !rest.is_empty() {
        if sources.len() >= MAX_SOURCES {
            return Err(DecodeError::Invalid("too many sources"));
        }
        let [kind, class, len, tail @ ..] = rest else {
            return Ok(Sources { sources, truncated: true });
        };
        let Some(name) = tail.get(..*len as usize) else {
            return Ok(Sources { sources, truncated: true });
        };
        sources.push(Source { kind: *kind, class: *class, name: name.to_vec() });
        rest = &tail[*len as usize..];
    }
    Ok(Sources { sources, truncated: false })
}

// --- BNXR, BNXF, BNXD: the save stream ------------------------------------------------------------

/// BNXR: the guest asks the host for its game. The tag and nothing more.
pub fn encode_request_game() -> Vec<u8> {
    BnxKind::RequestGame.tag().to_vec()
}

pub fn decode_request_game(frame: &[u8]) -> Result<(), DecodeError> {
    Reader(body(frame, BnxKind::RequestGame)?).finish()
}

/// The longest file name in a BNXF (its length is one byte).
pub const MAX_SAVE_NAME: usize = 255;
/// The most one file of a save may announce as its total size. Measured: the biggest of the 26 saves
/// on the development PC is 38.1 MB (SAVEGAME.sav; a whole slot is at most 38.4 MB). The guest
/// allocates the announced size before the first byte arrives, so a number from the wire is capped
/// here.
pub const MAX_SAVE_FILE: u32 = 256 << 20;

/// BNXF: a piece of one file of the host's save, host to guest, `Delivery::Bulk`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveChunk {
    pub name: Vec<u8>,
    pub offset: u32,
    /// The file's whole size.
    pub total: u32,
    pub bytes: Vec<u8>,
}

/// A name over 255 bytes is cut.
pub fn encode_save_chunk(name: &[u8], offset: u32, total: u32, bytes: &[u8]) -> Vec<u8> {
    let name = &name[..name.len().min(MAX_SAVE_NAME)];
    let mut w = Writer::new(BnxKind::SaveChunk);
    w.u8(name.len() as u8).bytes(name).u32(offset).u32(total).bytes(bytes);
    w.finish()
}

/// Refuses a `total` over [`MAX_SAVE_FILE`] and a piece that would end past its file.
pub fn decode_save_chunk(frame: &[u8]) -> Result<SaveChunk, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::SaveChunk)?);
    let len = r.u8()? as usize;
    let name = r.take(len)?.to_vec();
    let (offset, total) = (r.u32()?, r.u32()?);
    let bytes = r.rest().to_vec();
    if total > MAX_SAVE_FILE {
        return Err(DecodeError::Invalid("a file bigger than the cap"));
    }
    if offset as u64 + bytes.len() as u64 > total as u64 {
        return Err(DecodeError::Invalid("a piece past the end of its file"));
    }
    Ok(SaveChunk { name, offset, total, bytes })
}

/// BNXD: the host's save is complete; `files` is how many files it held.
pub fn encode_save_done(files: u32) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::SaveDone);
    w.u32(files);
    w.finish()
}

pub fn decode_save_done(frame: &[u8]) -> Result<u32, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::SaveDone)?);
    let files = r.u32()?;
    r.finish()?;
    Ok(files)
}

// --- BNXM: module hold ----------------------------------------------------------------------------

/// The longest module name sent (resource names are 16 bytes; the old sender cut at 64).
pub const MAX_MODULE_NAME: usize = 64;

/// BNXM: the host is changing its game (to `module`); the guest holds for the save that follows.
/// The body is the name to the end of the frame.
pub fn encode_module_hold(module: &[u8]) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::ModuleHold);
    w.bytes(&module[..module.len().min(MAX_MODULE_NAME)]);
    w.finish()
}

/// The module's name as the guest reads it (lossy UTF-8; any length, as before).
pub fn decode_module_hold(frame: &[u8]) -> Result<String, DecodeError> {
    Ok(String::from_utf8_lossy(body(frame, BnxKind::ModuleHold)?).into_owned())
}

// --- BNXC, BNXA: orders ---------------------------------------------------------------------------

/// BNXC: the guest cleared its creature's actions. `id` is a **client** id (the host masks the top
/// bit), `op` what to do (the runtime `Op`: 1 to 5) and `arg` its argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clear {
    pub id: u32,
    pub op: u32,
    pub arg: u32,
}

pub fn encode_clear(c: Clear) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::ClearActions);
    w.u32(c.id).u32(c.op).u32(c.arg);
    w.finish()
}

pub fn decode_clear(frame: &[u8]) -> Result<Clear, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::ClearActions)?);
    let c = Clear { id: r.u32()?, op: r.u32()?, arg: r.u32()? };
    r.finish()?;
    Ok(c)
}

/// BNXA: the guest controls another party member now. `id` is a **server** id (the guest masks
/// the top bit).
pub fn encode_assign_control(id: u32) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::AssignControl);
    w.u32(id);
    w.finish()
}

pub fn decode_assign_control(frame: &[u8]) -> Result<u32, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::AssignControl)?);
    let id = r.u32()?;
    r.finish()?;
    Ok(id)
}

// --- BNXZ: pause ----------------------------------------------------------------------------------

/// The pause kinds: 1 (module and scripts) and 2 (a player's pause).
pub const PAUSE_KINDS: [u8; 2] = [1, 2];
/// A BNXZ's reason byte for "none".
pub const NO_REASON: u8 = 0xff;
/// The reasons the game knows are below this.
pub const MAX_REASON: u8 = 0x20;

/// BNXZ: a pause kind, its state and the game's reason for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub kind: u8,
    pub on: bool,
    pub reason: u8,
}

pub fn encode_pause(kind: u8, on: bool, reason: u8) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Pause);
    w.u8(kind).u8(on as u8).u8(reason);
    w.finish()
}

/// Kind 1 or 2, state 0 or 1; a reason the game does not know reads as [`NO_REASON`].
pub fn decode_pause(frame: &[u8]) -> Result<Pause, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Pause)?);
    let (kind, state, reason) = (r.u8()?, r.u8()?, r.u8()?);
    r.finish()?;
    if !PAUSE_KINDS.contains(&kind) {
        return Err(DecodeError::Kind(kind));
    }
    if state > 1 {
        return Err(DecodeError::Invalid("a pause state other than 0 or 1"));
    }
    Ok(Pause { kind, on: state == 1, reason: if reason < MAX_REASON { reason } else { NO_REASON } })
}

// --- BNXN: a floating note ----------------------------------------------------------------------

/// The floating notes the game's server calls into its own client for (CClientExoApp's
/// : the number over a creature that took or dealt damage, a heal, a miss). The game
/// has seven kinds (0 to 6); the co-op sends 0 (damage), 1 (a heal) and 2 (a miss).
pub const NOTE_DAMAGE: u8 = 0;
pub const NOTE_HEAL: u8 = 1;
pub const NOTE_MISS: u8 = 2;
/// The game's kinds are 0 to 6; any other is no note.
pub const NOTE_KINDS: u8 = 7;

/// BNXN, host to guest: a note the guest's client shows over `id` (a **client** id, bit 31 set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u32,
    pub kind: u8,
    /// The damage or the amount healed; 0 for a miss.
    pub amount: i32,
}

/// The whole frame: the tag 4, the id 4, the kind 1, the amount 4.
pub const NOTE_LEN: usize = 13;

pub fn encode_note(n: &Note) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Note);
    w.u32(n.id).u8(n.kind).u32(n.amount as u32);
    w.finish()
}

/// Exactly the layout the encoder writes; a kind the game has no note for is an error.
pub fn decode_note(frame: &[u8]) -> Result<Note, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Note)?);
    let (id, kind, amount) = (r.u32()?, r.u8()?, r.u32()? as i32);
    r.finish()?;
    if kind >= NOTE_KINDS {
        return Err(DecodeError::Kind(kind));
    }
    Ok(Note { id, kind, amount })
}

#[cfg(test)]
mod tests;
