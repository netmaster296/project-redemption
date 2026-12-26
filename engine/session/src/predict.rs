//! What `SendMessageToPlayer`, `ProcessReceivedFrames` and the two handshake handlers will do
//! worked out from the layer's fields before the game's code runs (the runtime `net_layer = shadow`
//! compares the game's result with these).
//!
//! Pure functions over numbers and byte slices. [`Net`](crate::netlayer::Net) uses the same
//! functions for its own send and drain loops, so the model and the predictions cannot drift.

use tsl_net::ids::PlayerId;

use crate::admin::{PlayerNames, Roster, ServerOwner};

use crate::netlayer::{BUFFER_SIZE, Mode, Net, NetLayer, PlayerInfo, RING_SPAN};
use crate::owner::{Outbound, Owner};

/// Where a send puts its frame in the peer's ring and where the write offset ends up
/// . `write` and `read` are the peer's offsets before the send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendPlan {
    /// The offset of the `u32` length header (the write offset, or 0 when it is past 0xffff).
    pub start: u32,
    /// The peer's write offset afterwards: the header, the bytes and 1 to 4 pad bytes (a length
    /// that is a multiple of 4 still gets 4). The pad bytes are not written.
    pub end: u32,
    /// The frame would end beyond `read + 0x10000`. the engine only formats a message and goes on.
    pub overflow: bool,
    /// The header and the bytes would pass the end of the 128 KB buffer: the engine overwrites the
    /// layer's own fields and the heap after it.
    pub fault: bool,
}

/// The plan for a send of `len` bytes.
pub fn plan_send(write: u32, read: u32, len: u32) -> SendPlan {
    let start = if write >= RING_SPAN { 0 } else { write };
    let pad = 4 - len % 4;
    let end = start.wrapping_add(len).wrapping_add(4).wrapping_add(pad);
    SendPlan {
        start,
        end,
        overflow: end > read.wrapping_add(RING_SPAN),
        fault: start as u64 + 4 + len as u64 + pad as u64 > BUFFER_SIZE as u64,
    }
}

/// Why a ring could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingFault {
    /// The length header would pass the end of the buffer.
    Header,
    /// The frame and its pad would pass the end of the buffer.
    Frame,
}

/// One frame in the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingFrame {
    /// The offset of its length header.
    pub at: u32,
    /// The length in the header.
    pub len: u32,
    /// The read offset after it: header, bytes and pad.
    pub next: u32,
}

impl RingFrame {
    /// The offset of the frame's first byte.
    pub fn body(&self) -> usize {
        self.at as usize + 4
    }
}

/// The frame whose header is at `read` (already wrapped).
pub fn frame_at(ring: &[u8], read: u32) -> Result<RingFrame, RingFault> {
    let at = read as usize;
    let header = ring.get(at..at + 4).filter(|_| at + 4 <= BUFFER_SIZE).ok_or(RingFault::Header)?;
    let len = u32::from_le_bytes(header.try_into().unwrap());
    let end = at as u64 + 4 + len as u64 + (4 - len % 4) as u64;
    if end > BUFFER_SIZE as u64 || end > ring.len() as u64 {
        return Err(RingFault::Frame);
    }
    Ok(RingFrame { at: read, len, next: end as u32 })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The owner's HandleMessage, flag 0.
    Owner,
    /// HandleBNCSMessage (server mode, "BNCS", at least 7 bytes).
    Bncs,
    /// HandleBNCRMessage (connecting, "BNCR").
    Bncr,
    /// A "BN" frame nothing takes.
    Swallowed,
}

/// The route of a frame from its first four bytes (the pad bytes when it is short), its length
/// and the layer's server-mode and connecting flags.
pub fn route(first4: [u8; 4], len: u32, server_mode: bool, connecting: bool) -> Route {
    if first4[0] != b'B' || first4[1] != b'N' {
        return Route::Owner;
    }
    if server_mode && first4[2] == b'C' && first4[3] == b'S' && len >= 7 {
        Route::Bncs
    } else if connecting && first4[2] == b'C' && first4[3] == b'R' {
        Route::Bncr
    } else {
        Route::Swallowed
    }
}

/// A frame `ProcessReceivedFrames` will dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub frame: RingFrame,
    /// The player the owner is called with (always the host's 0: the ring has no player).
    pub player: PlayerId,
    pub route: Route,
    /// A frame starting "BN".
    pub bn: bool,
}

/// What a drain will do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub dispatches: Vec<Dispatch>,
    /// The read offset when the drain ends: the last frame's `next`, or the start.
    pub final_read: u32,
    /// The ring could not be read at some point.
    pub fault: Option<RingFault>,
    /// Stopped at `max_frames` before the offsets met.
    pub truncated: bool,
}

/// The drain of `ProcessReceivedFrames(enable != 0)` over `ring` (the whole 128 KB buffer) from
/// `read` to `write`, if nothing writes to the ring meanwhile.
pub fn scan(ring: &[u8], read: u32, write: u32, server_mode: bool, connecting: bool, max_frames: usize) -> Scan {
    let mut out = Scan { final_read: read, ..Scan::default() };
    let mut at = read;
    while at != write {
        if out.dispatches.len() >= max_frames {
            out.truncated = true;
            return out;
        }
        if at >= RING_SPAN {
            at = 0;
        }
        let frame = match frame_at(ring, at) {
            Ok(f) => f,
            Err(fault) => {
                out.fault = Some(fault);
                return out;
            }
        };
        let body = frame.body();
        let first4 = [ring[body], ring[body + 1], ring[body + 2], ring[body + 3]];
        out.dispatches.push(Dispatch {
            frame,
            player: PlayerId::HOST,
            route: route(first4, frame.len, server_mode, connecting),
            bn: first4[0] == b'B' && first4[1] == b'N',
        });
        at = frame.next;
        out.final_read = at;
    }
    out
}

/// What HandleBNCSMessage does to a layer in `state`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BncsOutcome {
    /// The PlayerInfo block afterwards.
    pub info: PlayerInfo,
    /// The BNCR it sends (None for a frame it drops).
    pub reply: Option<Vec<u8>>,
    /// The owner's PlayerListChange(0, 1, 0) runs.
    pub player_list_change: bool,
}

struct Calls(bool);

impl Owner for Calls {
    fn player_list_change(&mut self, _: &mut dyn Outbound, _: PlayerId, _: bool, _: u32) -> u32 {
        self.0 = true;
        0
    }
    fn handle_message(&mut self, _: &mut dyn Outbound, _: PlayerId, _: &[u8], _: u32) -> u32 {
        0
    }
}

/// The effect of HandleBNCSMessage(player, frame) on a layer in `state` (its ring and peer are
/// ignored: a scratch peer takes the reply).
pub fn predict_bncs(state: &NetLayer, player: PlayerId, frame: &[u8]) -> BncsOutcome {
    let mut net = Net::new(Mode::ExeCompatible);
    net.trace = true;
    let mut layer = NetLayer::default();
    layer.player_info = state.player_info.clone();
    layer.server_mode = state.server_mode;
    layer.password_player = state.password_player.clone();
    layer.password_game_master = state.password_game_master.clone();
    layer.password_admin = state.password_admin.clone();
    layer.peer = Some(1);
    net.layers.push(layer);
    net.layers.push(NetLayer::default());
    let mut owner = Calls(false);
    net.handle_bncs_message(0, &mut owner, player, frame);
    BncsOutcome {
        info: net.layers[0].player_info.clone(),
        reply: net.sent.first().map(|s| s.frame.clone()),
        player_list_change: owner.0,
    }
}

/// What HandleBNCSMessage sends and changes when the server's owner is the real one (admin.rs):
/// the BNCR alone ([`predict_bncs`]) plus the admin status message the owner's PlayerListChange
/// sends before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BncsWithOwner {
    pub info: PlayerInfo,
    /// Every frame the layer sent, in order: the admin player list (when the BNCS is accepted),
    /// then the BNCR. Empty for a frame the handler drops.
    pub sent: Vec<Vec<u8>>,
    /// The lists after the owner's PlayerListChange.
    pub roster: Roster,
}

struct Names<'a>(&'a dyn PlayerNames);

impl PlayerNames for Names<'_> {
    fn name_of(&self, player: u32, shared: &PlayerInfo) -> Vec<u8> {
        self.0.name_of(player, shared)
    }
}

/// [`predict_bncs`] with the server owner's lists (`roster`, as they are before the call) and the
/// names `GetPlayerInfo` would answer.
pub fn predict_bncs_with_owner(state: &NetLayer, player: PlayerId, frame: &[u8], roster: &Roster, names: &dyn PlayerNames) -> BncsWithOwner {
    let mut net = Net::new(Mode::ExeCompatible);
    net.trace = true;
    let mut layer = NetLayer::default();
    layer.player_info = state.player_info.clone();
    layer.server_mode = state.server_mode;
    layer.password_player = state.password_player.clone();
    layer.password_game_master = state.password_game_master.clone();
    layer.password_admin = state.password_admin.clone();
    layer.peer = Some(1);
    net.layers.push(layer);
    net.layers.push(NetLayer::default());
    let mut owner = ServerOwner { roster: roster.clone(), names: Names(names) };
    net.handle_bncs_message(0, &mut owner, player, frame);
    BncsWithOwner {
        info: net.layers[0].player_info.clone(),
        sent: net.sent.iter().map(|s| s.frame.clone()).collect(),
        roster: owner.roster,
    }
}

/// The effect of HandleBNCRMessage(player, frame): its result and the three BNCR words
/// (reply seen, accepted, result) afterwards.
pub fn predict_bncr(state: &NetLayer, player: PlayerId, frame: &[u8]) -> (bool, [u32; 3]) {
    let mut layer = NetLayer::default();
    layer.bncr_state = state.bncr_state;
    layer.bncr_accepted = state.bncr_accepted;
    layer.bncr_result = state.bncr_result;
    let ok = layer.handle_bncr_message(player, frame);
    (ok, [layer.bncr_state, layer.bncr_accepted, layer.bncr_result])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netlayer::{KIND_ADMIN, KIND_PLAYER, LayerId};

    #[derive(Default)]
    struct Rec(Vec<(Vec<u8>, u32)>);

    impl Owner for Rec {
        fn player_list_change(&mut self, _: &mut dyn Outbound, _: PlayerId, _: bool, _: u32) -> u32 {
            0
        }
        fn handle_message(&mut self, _: &mut dyn Outbound, _: PlayerId, f: &[u8], flag: u32) -> u32 {
            self.0.push((f.to_vec(), flag));
            0
        }
    }

    fn pair() -> (Net, LayerId, LayerId) {
        let mut net = Net::new(Mode::ExeCompatible);
        let (a, b) = (net.add_layer(), net.add_layer());
        net.initialize(a, 1);
        net.initialize(b, 2);
        (net, a, b)
    }

    #[test]
    fn plans_match_the_pads_and_the_wrap() {
        assert_eq!(plan_send(0, 0, 5), SendPlan { start: 0, end: 4 + 5 + 3, overflow: false, fault: false });
        assert_eq!(plan_send(0, 0, 8).end, 16);
        assert_eq!(plan_send(0, 0, 0).end, 8);
        assert_eq!(plan_send(0x10000, 0x9000, 2).start, 0);
        assert!(plan_send(0xfff0, 0, 0x100).overflow);
        assert!(!plan_send(0xfff0, 0x100, 0x100).overflow);
        assert!(plan_send(0xffff, 0, 0x1_0000).fault);
    }

    #[test]
    fn plans_agree_with_the_model_over_many_sends() {
        let (mut net, a, b) = pair();
        let mut owner = Rec::default();
        let mut x = 12345u32;
        for i in 0..3000u32 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let len = (x >> 8) % 3000;
            let (w, r) = (net.layers[b].write, net.layers[b].read);
            let plan = plan_send(w, r, len);
            let frame = vec![(i % 251) as u8; len as usize];
            let before = net.overflows;
            assert!(net.send_message_to_player(a, PlayerId::HOST, &frame));
            assert_eq!(net.layers[b].write, plan.end, "send {i}");
            assert_eq!(net.overflows - before, plan.overflow as u64, "send {i}");
            let ring = net.layers[b].ring();
            let s = plan.start as usize;
            assert_eq!(u32::from_le_bytes(ring[s..s + 4].try_into().unwrap()), len);
            assert_eq!(&ring[s + 4..s + 4 + len as usize], &frame[..]);
            if x % 5 == 0 {
                net.process_received_frames(b, &mut owner, 1);
            }
        }
    }

    #[test]
    fn a_scan_lists_what_the_drain_dispatches() {
        let (mut net, a, b) = pair();
        net.layers[b].server_mode = 1;
        let frames: [&[u8]; 6] = [b"Pabc", b"BNCSU\0\0\x10\x00", b"BNCR", b"BNXX", b"p", b"BN"];
        for f in frames {
            net.send_message_to_player(a, PlayerId::HOST, f);
        }
        let l = &net.layers[b];
        let s = scan(l.ring(), l.read, l.write, true, true, 100);
        let routes: Vec<_> = s.dispatches.iter().map(|d| (d.frame.len, d.route, d.bn)).collect();
        assert_eq!(
            routes,
            vec![
                (4, Route::Owner, false),
                (9, Route::Bncs, true),
                (4, Route::Bncr, true),
                (4, Route::Swallowed, true),
                (1, Route::Owner, false),
                (2, Route::Swallowed, true),
            ]
        );
        assert_eq!(s.final_read, l.write);
        let mut owner = Rec::default();
        net.process_received_frames(b, &mut owner, 1);
        assert_eq!(net.layers[b].read, s.final_read);
        let owned: Vec<_> = s.dispatches.iter().filter(|d| d.route == Route::Owner).map(|d| d.frame.len as usize).collect();
        assert_eq!(owned, owner.0.iter().map(|(f, _)| f.len()).collect::<Vec<_>>());
    }

    #[test]
    fn a_scan_follows_the_wrap_and_stops_at_a_bad_ring() {
        let (mut net, a, b) = pair();
        let mut owner = Rec::default();
        for i in 0..30u32 {
            net.send_message_to_player(a, PlayerId::HOST, &vec![b'P'; 5000 + i as usize]);
            if i % 4 == 3 {
                let l = &net.layers[b];
                let s = scan(l.ring(), l.read, l.write, false, false, 100);
                net.process_received_frames(b, &mut owner, 1);
                assert_eq!(net.layers[b].read, s.final_read, "round {i}");
                assert!(s.fault.is_none());
            }
        }
        let mut ring = vec![0u8; BUFFER_SIZE];
        ring[0..4].copy_from_slice(&0x2_0000u32.to_le_bytes());
        assert_eq!(scan(&ring, 0, 8, false, false, 10).fault, Some(RingFault::Frame));
        assert!(scan(&vec![0u8; BUFFER_SIZE], 0, 4, false, false, 0).truncated);
    }

    #[test]
    fn the_handshake_predictions_match_the_model() {
        let mut state = NetLayer::default();
        state.server_mode = 1;
        let mut frame = vec![b'B', b'N', b'C', b'S', b'U', 0, 0, KIND_PLAYER as u8, 3];
        frame.extend_from_slice(b"Zed");
        let p = predict_bncs(&state, PlayerId(1), &frame);
        assert_eq!(p.reply.as_deref(), Some(&[b'B', b'N', b'C', b'R', b'A', b'C', 0x10, b'U', 0, 0][..]));
        assert!(p.player_list_change);
        assert_eq!((p.info.connected, p.info.name.as_slice(), p.info.player, p.info.admin), (1, &b"Zed"[..], 1, 1));
        // A refused kind still takes the record and answers 'P'.
        state.password_admin = b"secret".to_vec();
        frame[7] = KIND_ADMIN as u8;
        let q = predict_bncs(&state, PlayerId(1), &frame);
        assert_eq!(q.reply.as_ref().map(|r| r[5]), Some(b'P'));
        assert!(!q.player_list_change && q.info.connected == 1 && q.info.admin == 0);
        // A frame of the wrong length is dropped.
        assert_eq!(predict_bncs(&state, PlayerId(1), &frame[..10]).reply, None);
        let ok = predict_bncr(&NetLayer::default(), PlayerId::HOST, b"BNCRACPU\0\0");
        assert_eq!(ok, (true, [1, 1, 1]));
        assert!(!predict_bncr(&NetLayer::default(), PlayerId::HOST, b"BNCR").0);
    }

    #[test]
    fn bncs_with_owner_sends_the_admin_list_then_the_bncr() {
        use crate::admin::SharedInfo;
        let mut state = NetLayer::default();
        state.server_mode = 1;
        let frame: Vec<u8> = b"BNCSU\0\0\x10\x0aBad StrRef".to_vec();
        let out = predict_bncs_with_owner(&state, PlayerId::HOST, &frame, &Roster::default(), &SharedInfo);
        assert_eq!(out.sent.len(), 2);
        assert_eq!(out.sent[0].len(), 105);
        assert_eq!(out.sent[0], b"SServerStatus.PlayerList ServerAdmins: 1\nBad StrRef [ServerAdmin]\nPlayers: 1\nBad StrRef [Player]\nTotal: 2".to_vec());
        assert_eq!(out.sent[1], b"BNCRAC\x10U\0\0");
        assert_eq!(out.roster.admins, [0]);
        assert_eq!(out.roster.players, [0]);
        // A dropped frame sends nothing.
        assert!(predict_bncs_with_owner(&state, PlayerId::HOST, &frame[..8], &Roster::default(), &SharedInfo).sent.is_empty());
    }

    #[test]
    fn clean_mode_blocks_wraparound_overwrites_and_pad_boundary_faults() {
        let mut net = Net::new(Mode::Clean);
        let (a, b) = (net.add_layer(), net.add_layer());
        net.initialize(a, 1);
        net.initialize(b, 2);
        // Simulate unread data at read = 0x8000, write = 0x10004 (about to wrap to 0).
        net.layers[b].read = 0x8000;
        net.layers[b].write = 0x10004;
        // Sending 0xa000 bytes wraps to start=0, end=0xa008 > read(0x8000): must be rejected in Clean mode!
        assert!(!net.send_message_to_player(a, PlayerId::HOST, &vec![b'P'; 0xa000]));
        assert_eq!(net.overflows, 1);
        // Pad boundary: start + 4 + len <= BUFFER_SIZE, but + pad > BUFFER_SIZE must fault in plan_send.
        assert!(plan_send(0, 0, (BUFFER_SIZE - 4) as u32).fault);
    }
}
