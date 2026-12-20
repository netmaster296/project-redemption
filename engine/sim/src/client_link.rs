//! The link between the simulation's server and its client: the game's in-process loopback, two
//! `CNetLayer`s peered with each other
//! with no BNCS/BNCR handshake until wave 4.
//!
//! Two checks ride on the link, both off unless asked for:
//!
//! - `TSL_CLIENT_CHECK=1`: every frame the server sends is read as the game's client reads it
//! (tsl-net's `decode_with`, the one reading `consume` makes): the handler must consume exactly
//! the body, the 5/1 records must tile it, and each typed record must build back byte for byte
//! (`update::update_object` for 'U', `update::appearance_record` for 'P' since rc-client-appearance
//! the other kinds are counted by length). The summary line
//! `client: frame check: N frames, R records, M mismatched...` is written every 10 s of game
//! time (`Link::check_line_due`) and at exit (the link's drop, on stderr).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tsl_net::client::{ClientView, DecodeError, Reason, RecordValue, decode_with};
use tsl_net::framelog;
use tsl_net::ids::PlayerId;
use tsl_session::netlayer::{LayerId, Mode, Net};
use tsl_session::owner::Owner;

/// Game time between two check lines (10 s, in the world timer's microseconds).
pub const CHECK_LINE_PERIOD: u64 = 10_000_000;
/// The most per-frame mismatch lines one link writes (the tallies go on counting).
pub const MISMATCH_LINES: u32 = 20;

/// The two layers of the loopback and what went through them.
pub struct Link {
    /// The process's layers: `server` and `client`, each the other's peer (the
    /// layer's start-up, links the second layer initialised with the registered first).
    pub net: Net,
    /// The server's layer (CServerExoAppInternal's): the server sends from it into the client's
    /// ring, and its own ring holds the client's 'p' replies (none until wave 4/5).
    pub server: LayerId,
    /// The client's layer (CClientExoAppInternal's): its ring holds the server's 'P' frames until
    /// `pump_client`.
    pub client: LayerId,
    /// The world timer's microseconds when the frames now being sent were made (set by the client
    /// update each frame; the sidecar's `t_ms` counts from the first value).
    pub time_us: u64,
    /// The first `time_us` the link was given.
    pub start_us: Option<u64>,
    /// What went through: frames sent and their bytes, sends the layer refused, frames each pump
    /// handed on.
    pub stats: LinkStats,
    /// `TSL_CLIENT_CHECK`'s reading of every frame sent (None: off).
    pub check: Option<FrameCheck>,
    /// `TSL_CLIENT_FRAMES`'s sidecar (None: off, or the file could not be made).
    pub frames: Option<Sidecar>,
    /// Lines for the client update's log (`take_notes`): the check's and the sidecar's decisions.
    pub notes: Vec<String>,
    /// Sends that overflowed the client's ring (the frames it had not pumped were overwritten).
    pub overflowed: u64,
}

/// Counts of what the link carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    pub sent: u64,
    pub sent_bytes: u64,
    /// SendMessageToPlayer returned 0 (no peer, or a frame past the end of the buffer).
    pub refused: u64,
    /// Frames sent by (major, minor).
    pub by_message: BTreeMap<(u8, u8), u64>,
    /// Frames `pump_client` handed to the client's owner, and `pump_server` to the server's.
    pub to_client: u64,
    pub to_server: u64,
}

/// The whole-frame sidecar being written.
pub struct Sidecar {
    pub path: PathBuf,
    out: BufWriter<File>,
    pub written: u64,
    pub failed: bool,
}

impl Default for Link {
    fn default() -> Link {
        Link::new()
    }
}

impl Link {
    /// The loopback with both layers started: the server's layer first (it becomes
    /// the registered layer), then the client's, which peers with it.
    /// Which of the two the engine starts first is not read; the peering is the same either way.
    /// `Mode::ExeCompatible`: the game's ring, whose overflow does not stop a write (counted in
    /// `net.overflows`; the client pumps every frame, so a 64 KB backlog should never build up).
    /// The owners are the model's tokens, not addresses: the layers never call through them.
    /// The checks follow the environment: `TSL_CLIENT_CHECK=1` and `TSL_CLIENT_FRAMES=DIR`.
    pub fn new() -> Link {
        let check = std::env::var("TSL_CLIENT_CHECK").is_ok_and(|v| v == "1");
        let frames = std::env::var_os("TSL_CLIENT_FRAMES").filter(|v| !v.is_empty()).map(PathBuf::from);
        Link::with_checks(check, frames.as_deref())
    }

    /// `new` with the checks given rather than read from the environment (tests, the example).
    pub fn with_checks(check: bool, frames_dir: Option<&Path>) -> Link {
        let mut net = Net::new(Mode::ExeCompatible);
        let server = net.add_layer();
        let client = net.add_layer();
        net.initialize(server, 0);
        net.initialize(client, 0);
        let mut notes = Vec::new();
        let frames = frames_dir.and_then(|dir| match Sidecar::create(dir) {
            Ok(s) => {
                notes.push(format!("client: frames: every frame the link carries goes to {}", s.path.display()));
                Some(s)
            }
            Err(e) => {
                notes.push(format!("client: frames: no sidecar in {}: {e}", dir.display()));
                None
            }
        });
        if check {
            notes.push("client: frame check: on (TSL_CLIENT_CHECK): every frame read as the game's client reads it, typed records built back".into());
        }
        Link {
            net,
            server,
            client,
            time_us: 0,
            start_us: None,
            stats: LinkStats::default(),
            check: check.then(FrameCheck::default),
            frames,
            notes,
            overflowed: 0,
        }
    }

    /// The world timer's reading for the frames sent from now on.
    pub fn set_time(&mut self, now_us: u64) {
        self.start_us.get_or_insert(now_us);
        self.time_us = now_us;
    }

    /// `CSWSMessage::SendServerToPlayerMessage` once the frame is written, then
    /// `CNetLayer::SendMessageToPlayer` on the server's layer: `frame` is the
    /// whole message, 'P', the major, the minor and the body (tsl-net's `Writer::finish`), for
    /// player 0. Returns what
    /// SendMessageToPlayer returns. A frame shorter than its header is not sent (the game's
    /// writers never make one: with no body SendServerToPlayerMessage allocates the 3 bytes).
    pub fn send(&mut self, frame: &[u8]) -> bool {
        if frame.len() < 3 {
            self.notes.push(format!("client: a frame of {} bytes, shorter than its header, not sent", frame.len()));
            self.stats.refused += 1;
            return false;
        }
        let overflows = self.net.overflows;
        let sent = self.net.send_message_to_player(self.server, PlayerId::HOST, frame);
        if self.net.overflows != overflows {
            // the game's ring does not stop the write: the frames the client has not pumped yet
            // are overwritten. Say so: the check read this frame as sent.
            self.overflowed += 1;
            if self.overflowed <= u64::from(MISMATCH_LINES) {
                self.notes.push(format!(
                    "client: the client's ring overflowed sending {}/{} ({} bytes): frames it has not pumped are overwritten, {} overflows so far ({})",
                    frame[1],
                    frame[2],
                    frame.len(),
                    self.net.overflows,
                    self.net.last_overflow.as_deref().unwrap_or("")
                ));
            }
            if let Some(c) = self.check.as_mut() {
                c.mismatched += 1;
            }
        }
        if !sent {
            self.stats.refused += 1;
            self.notes.push(format!(
                "client: SendMessageToPlayer refused {}/{} ({} bytes): {} faults, {} overflows so far",
                frame[1],
                frame[2],
                frame.len(),
                self.net.faults,
                self.net.overflows
            ));
            return false;
        }
        self.stats.sent += 1;
        self.stats.sent_bytes += frame.len() as u64;
        *self.stats.by_message.entry((frame[1], frame[2])).or_default() += 1;
        let t_ms = self.t_ms();
        if let Some(s) = self.frames.as_mut() {
            s.write(t_ms, self.server as u32, frame, &mut self.notes);
        }
        if let Some(c) = self.check.as_mut() {
            c.frame(frame, &mut self.notes);
        }
        true
    }

    /// `CNetLayer::ProcessReceivedFrames(1)` on the client's layer, as the client's
    /// MainLoop does at : every frame in its ring handed to `owner.handle_message` in the
    /// order it was sent.
    pub fn pump_client(&mut self, owner: &mut dyn Owner) {
        let mut counting = Counting { inner: owner, handed: 0, keep: None };
        self.net.process_received_frames(self.client, &mut counting, 1);
        self.stats.to_client += counting.handed;
    }

    /// `CNetLayer::ProcessReceivedFrames(1)` on the server's layer, as
    /// CServerExoApp::MainLoop does at : the client's replies to the
    /// server's owner. Nothing arrives until wave 5 (the 'p' 14/2) and wave 4 (the 'p' 4/3).
    /// The client's replies reach the sidecar here, as they are handed on (the client's layer
    /// wrote them into this ring).
    pub fn pump_server(&mut self, owner: &mut dyn Owner) {
        let keep = self.frames.is_some().then(Vec::new);
        let mut counting = Counting { inner: owner, handed: 0, keep };
        self.net.process_received_frames(self.server, &mut counting, 1);
        self.stats.to_server += counting.handed;
        let t_ms = self.t_ms();
        if let (Some(s), Some(kept)) = (self.frames.as_mut(), counting.keep) {
            for frame in kept {
                s.write(t_ms, self.client as u32, &frame, &mut self.notes);
            }
        }
    }

    /// The check's summary line once `CHECK_LINE_PERIOD` of game time has passed since the last
    /// one (the first at the first call); None when the check is off or it is not due.
    pub fn check_line_due(&mut self) -> Option<String> {
        let now = self.time_us;
        let c = self.check.as_mut()?;
        if c.last_line.is_some_and(|t| now.saturating_sub(t) < CHECK_LINE_PERIOD) {
            return None;
        }
        c.last_line = Some(now);
        Some(c.line())
    }

    /// The check's summary line now (None when it is off).
    pub fn check_line(&self) -> Option<String> {
        self.check.as_ref().map(FrameCheck::line)
    }

    /// The lines written since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn t_ms(&self) -> u32 {
        (self.time_us.saturating_sub(self.start_us.unwrap_or(self.time_us)) / 1000) as u32
    }
}

impl Drop for Link {
    /// At exit (the link's end), the check's summary on stderr, as its 10 s lines say it.
    fn drop(&mut self) {
        if let Some(line) = self.check_line() {
            eprintln!("{line} (at exit)");
        }
    }
}

/// An owner that counts what a pump hands it (and keeps a copy when asked) and passes everything
/// on.
struct Counting<'a> {
    inner: &'a mut dyn Owner,
    handed: u64,
    keep: Option<Vec<Vec<u8>>>,
}

impl Owner for Counting<'_> {
    fn player_list_change(&mut self, out: &mut dyn tsl_session::owner::Outbound, player: PlayerId, joined: bool, flags: u32) -> u32 {
        self.inner.player_list_change(out, player, joined, flags)
    }
    fn handle_message(&mut self, out: &mut dyn tsl_session::owner::Outbound, player: PlayerId, frame: &[u8], flags: u32) -> u32 {
        self.handed += 1;
        if let Some(k) = self.keep.as_mut() {
            k.push(frame.to_vec());
        }
        self.inner.handle_message(out, player, frame, flags)
    }
}

impl Sidecar {
    /// `dir/frames-sim-<seconds since 1970>-<process id>.bin`, its header written.
    pub fn create(dir: &Path) -> std::io::Result<Sidecar> {
        std::fs::create_dir_all(dir)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = dir.join(format!("frames-sim-{stamp}-{}.bin", std::process::id()));
        let mut out = BufWriter::new(File::create(&path)?);
        framelog::write_header(&mut out)?;
        Ok(Sidecar { path, out, written: 0, failed: false })
    }

    /// One frame as the runtime netlog writes a sent one: origin 0 (the game's own, sent through
    /// SendMessageToPlayer), the sending layer's number where netlog writes the layer's address
    /// player 0, flags 0 (SendServerToPlayerMessage's fourth argument).
    fn write(&mut self, t_ms: u32, layer: u32, frame: &[u8], notes: &mut Vec<String>) {
        if self.failed {
            return;
        }
        let f = framelog::Frame::new(t_ms, 0, layer, PlayerId::HOST.0, 0, frame.to_vec());
        match framelog::write_frame(&mut self.out, &f) {
            Ok(()) => self.written += 1,
            Err(e) => {
                self.failed = true;
                notes.push(format!("client: frames: writing {} stopped after {} frames: {e}", self.path.display(), self.written));
            }
        }
    }

    /// Writes what is buffered (the drop does too).
    pub fn flush(&mut self) -> std::io::Result<()> {
        use std::io::Write;
        self.out.flush()
    }
}

/// What the client knows, as far as the frames sent so far say: the creatures and doors an 'A'
/// record made (the 'U' records of a door read a BOOL in the 0x10 block only for a door the
/// client has, consume.rs `door_known`). A 3/8 empties them (the client's UnloadModule
/// deletes its objects). The base items are the rules' (the game's client and server share one
/// CSWRules): the visit fills them (`client_update::appearance::base_item_shapes`) for the 'P'
/// records' equip records; empty, a 'P' with an item is not decodable. The area: a 5/1 comes to a
/// client with its area.
/// A trigger's is what its 'A' said (`triggers`, rc-sim-other-bodies: the trigger
/// 'A' handler sets it exactly when the record's first BOOL, the trap, is set).
#[derive(Clone, Debug, Default)]
pub struct KnownObjects {
    pub creatures: HashSet<u32>,
    pub doors: HashSet<u32>,
    /// The triggers an 'A' made, with their (rc-sim-other-bodies).
    pub triggers: HashMap<u32, bool>,
    /// baseitems.2da's ModelType and ItemType by row (rc-sim-appearance).
    pub base_items: HashMap<u32, tsl_net::client::consume::BaseItemShape>,
}

impl KnownObjects {
    /// The client's UnloadModule (3/8): its objects gone, the rules kept.
    pub fn forget_objects(&mut self) {
        self.creatures.clear();
        self.doors.clear();
        self.triggers.clear();
    }

    /// A trigger's 'A' record (decoded): the client has the trigger, its set when the
    /// record's trap BOOL was (its first byte, as the handler tests it). Nothing for another value.
    pub fn trigger_created(&mut self, value: &RecordValue) {
        if let RecordValue::Create { object_type: 7, id, body: tsl_net::update::CreateBody::Trigger { trapped, .. } } = value {
            self.triggers.insert(id.raw() & 0x7fff_ffff, trapped & 0xff != 0);
        }
    }
}

impl ClientView for KnownObjects {
    fn creature_known(&self, id: u32) -> Option<bool> {
        Some(self.creatures.contains(&(id & 0x7fff_ffff)))
    }
    fn door_known(&self, id: u32) -> Option<bool> {
        Some(self.doors.contains(&(id & 0x7fff_ffff)))
    }
    /// A trigger the client does not have: its 'U' reads no BOOL.
    fn trigger_trapped(&self, id: u32) -> Option<bool> {
        Some(self.triggers.get(&(id & 0x7fff_ffff)).copied().unwrap_or(false))
    }
    fn area_loaded(&self) -> Option<bool> {
        Some(true)
    }
    fn base_item(&self, base: u32) -> Option<tsl_net::client::consume::BaseItemShape> {
        self.base_items.get(&base).copied()
    }
}

/// `TSL_CLIENT_CHECK`'s tallies.
#[derive(Clone, Debug, Default)]
pub struct FrameCheck {
    pub frames: u64,
    pub records: u64,
    /// Frames the client would read differently from what was sent: a length other than the
    /// body's, records that do not tile it, a typed record that does not build back, a read
    /// past the end.
    pub mismatched: u64,
    /// Frames whose shape the decoder cannot read without more of the client than the check
    /// knows (`Consumed::NotDecoded`).
    pub not_decodable: u64,
    /// Typed records built back byte for byte, by kind.
    pub rebuilt: BTreeMap<u8, u64>,
    /// Records counted by length only (no typed value yet), by kind.
    pub length_only: BTreeMap<u8, u64>,
    pub view: KnownObjects,
    /// The world time of the last summary line.
    pub last_line: Option<u64>,
    lines: u32,
}

impl FrameCheck {
    /// The summary.
    pub fn line(&self) -> String {
        let kinds = |m: &BTreeMap<u8, u64>| -> String {
            if m.is_empty() {
                return "none".into();
            }
            m.iter().map(|(k, n)| format!("'{}' {n}", *k as char)).collect::<Vec<_>>().join(", ")
        };
        format!(
            "client: frame check: {} frames, {} records, {} mismatched; {} not decodable; built back: {}; length only: {}",
            self.frames,
            self.records,
            self.mismatched,
            self.not_decodable,
            kinds(&self.rebuilt),
            kinds(&self.length_only)
        )
    }

    /// One frame sent: read it as the client would.
    pub fn frame(&mut self, frame: &[u8], notes: &mut Vec<String>) {
        self.frames += 1;
        let body_len = frame.len() as u32 - 3;
        let (major, minor) = (frame[1], frame[2]);
        let mut bad: Vec<String> = Vec::new();
        match decode_with(frame, &self.view) {
            Err(DecodeError { reason: Reason::NotDecoded(why), partial }) => {
                self.not_decodable += 1;
                self.records += partial.len() as u64;
                if self.lines < MISMATCH_LINES {
                    self.lines += 1;
                    notes.push(format!("client: frame check: {major}/{minor} ({body_len} bytes) not decodable: {why} (after {} records)", partial.len()));
                }
            }
            Err(DecodeError { reason: Reason::Short, partial }) => {
                self.records += partial.len() as u64;
                bad.push(format!("the client's reads run past the end (after {} records)", partial.len()));
            }
            Ok(d) => {
                if d.consumed.agrees(body_len, body_len) != Some(true) {
                    bad.push(format!("the client's handler reads {:?} of a {body_len}-byte body", d.consumed));
                }
                let mut at = 0u32;
                for r in &d.records {
                    self.records += 1;
                    if r.start != at {
                        bad.push(format!("record '{}' at {} where {at} was expected", r.kind as char, r.start));
                    }
                    at = r.start + r.consumed;
                    let bytes = &frame[3 + r.start as usize..3 + at as usize];
                    match &r.value {
                        RecordValue::Update(u) => {
                            let built = tsl_net::update::update_object(u);
                            if built == bytes {
                                *self.rebuilt.entry(r.kind).or_default() += 1;
                            } else {
                                bad.push(format!("'U' type {} mask {:#x} builds back as {} not {}", u.object_type, u.mask, hex(&built), hex(bytes)));
                            }
                        }
                        // The typed 'P' (rc-client-appearance) builds back with writer.
                        RecordValue::Appearance { value, .. } => {
                            let built = tsl_net::update::appearance_record(value);
                            if built == bytes {
                                *self.rebuilt.entry(r.kind).or_default() += 1;
                            } else {
                                bad.push(format!("'P' flags {:#x} builds back as {} not {}", value.flags, hex(&built), hex(bytes)));
                            }
                        }
                        _ => *self.length_only.entry(r.kind).or_default() += 1,
                    }
                    // What the client now has: an 'A' record's type BYTE and id.
                    if r.kind == b'A' && bytes.len() >= 6 {
                        let id = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]) & 0x7fff_ffff;
                        match bytes[1] {
                            5 => _ = self.view.creatures.insert(id),
                            10 => _ = self.view.doors.insert(id),
                            7 => self.view.trigger_created(&r.value),
                            _ => {}
                        }
                    }
                }
                if d.major == 5 && d.minor == 1 && !d.records.is_empty() && at != body_len {
                    bad.push(format!("the records end at {at} of {body_len}"));
                }
            }
        }
        // The client's 3/8 deletes every object it has.
        if (major, minor) == (3, 8) {
            self.view.forget_objects();
        }
        if !bad.is_empty() {
            self.mismatched += 1;
            if self.lines < MISMATCH_LINES {
                self.lines += 1;
                notes.push(format!("client: frame check: MISMATCH {major}/{minor} ({body_len} bytes): {}; frame {}", bad.join("; "), hex(&frame[..frame.len().min(64)])));
            }
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_session::owner::{Call, RecordingOwner};

    /// A frame sent from the server's layer is in the client's ring, not handed on until the
    /// client's pump, and then in the order sent; the server's pump hands nothing on.
    #[test]
    fn frames_wait_for_the_clients_pump() {
        let mut l = Link::with_checks(true, None);
        assert!(l.send(&tsl_net::write::header_only(3, 8)));
        assert!(l.send(&tsl_net::small::object_control(0x7f00_0000)));
        let mut server = RecordingOwner::default();
        l.pump_server(&mut server);
        assert!(server.calls.is_empty());
        let mut client = RecordingOwner::default();
        l.pump_client(&mut client);
        let frames: Vec<Vec<u8>> = client.calls.iter().map(|c| match c {
            Call::HandleMessage { frame, flags: 0, .. } => frame.clone(),
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(frames, [vec![b'P', 3, 8], vec![b'P', 5, 2, 0, 0, 0, 0x7f]]);
        assert_eq!((l.stats.sent, l.stats.to_client, l.stats.refused), (2, 2, 0));
        let c = l.check.as_ref().unwrap();
        assert_eq!((c.frames, c.mismatched, c.not_decodable), (2, 0, 0), "{}", l.notes.join("\n"));
    }

    /// A 5/1 frame of two creatures' position 'U' records reads
    /// whole, both built back byte for byte; a record cut short is a mismatch. (rc-sim-visit's
    /// stub sends no 5/1 yet: this is the check's own proof of the 'U' path.)
    #[test]
    fn the_check_builds_u_records_back() {
        let mut l = Link::with_checks(true, None);
        let a = tsl_net::update::UpdateObject { object_type: 5, id: tsl_net::ids::ClientId(0x44), mask: 0x1, position: [1, 2, 3], ..Default::default() };
        let b = tsl_net::update::UpdateObject { object_type: 5, id: tsl_net::ids::ClientId(0x45), mask: 0x1, position: [4, 5, 6], ..Default::default() };
        let mut f = vec![b'P', 5, 1];
        f.extend(tsl_net::update::update_object(&a));
        f.extend(tsl_net::update::update_object(&b));
        assert!(l.send(&f));
        let c = l.check.as_ref().unwrap();
        assert_eq!((c.frames, c.records, c.mismatched, c.not_decodable), (1, 2, 0, 0), "{:?}", l.notes);
        assert_eq!(c.rebuilt.get(&b'U'), Some(&2));
        // The same frame with its last byte gone: the client's read runs past the end.
        f.pop();
        l.send(&f);
        assert_eq!(l.check.as_ref().unwrap().mismatched, 1, "{:?}", l.notes);
    }

    /// Many frames sent between two pumps (60 of 1000 bytes, under the ring's 64 KB) are all
    /// kept and handed on in the order sent.
    #[test]
    fn many_frames_in_one_game_frame_arrive_in_order() {
        let mut l = Link::with_checks(false, None);
        for i in 0..60u8 {
            let mut f = vec![b'P', 5, 1];
            f.extend_from_slice(&[i; 997]);
            assert!(l.send(&f));
        }
        let mut client = RecordingOwner::default();
        l.pump_client(&mut client);
        let firsts: Vec<u8> = client.calls.iter().map(|c| match c {
            Call::HandleMessage { frame, .. } => frame[3],
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(firsts, (0..60).collect::<Vec<u8>>());
        assert_eq!((l.net.overflows, l.overflowed, l.stats.to_client), (0, 0, 60));
    }

    /// the game's ring overwrites the frames the client has not pumped when too many are sent
    /// between two pumps (200 frames of 1000 bytes: 64 KB); the link says so and the check
    /// counts it, instead of the sends all reading as fine.
    #[test]
    fn a_ring_overflow_is_reported() {
        let mut l = Link::with_checks(true, None);
        let mut f = vec![b'P', 5, 2];
        f.extend_from_slice(&[0; 1000]);
        for _ in 0..80 {
            l.send(&f);
        }
        assert!(l.overflowed > 0 && l.net.overflows == l.overflowed);
        assert!(l.notes.iter().any(|n| n.contains("ring overflowed")), "{:?}", l.notes);
        assert!(l.check.as_ref().unwrap().mismatched >= l.overflowed);
    }

    /// A short frame is refused before the layer sees it.
    #[test]
    fn a_frame_without_its_header_is_not_sent() {
        let mut l = Link::with_checks(false, None);
        assert!(!l.send(b"P\x05"));
        assert_eq!((l.stats.sent, l.stats.refused), (0, 1));
    }

    /// A frame whose body the client would not read whole is a mismatch: a 5/2 with a byte
    /// more than its OBJID.
    #[test]
    fn the_check_finds_a_body_the_client_reads_short() {
        let mut l = Link::with_checks(true, None);
        let mut f = tsl_net::small::object_control(0x10);
        f.push(0);
        l.send(&f);
        assert_eq!(l.check.as_ref().unwrap().mismatched, 1);
        assert!(l.notes.iter().any(|n| n.contains("MISMATCH 5/2")), "{:?}", l.notes);
    }
}
