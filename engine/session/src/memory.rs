//! `MemoryTransport`: the in-memory [`Transport`] for tests.
//!
//! Single-threaded and deterministic, no sockets. A frame is queued by `send` and delivered when the
//! receiving side calls `poll`; events come back in the order they happened (one counter orders
//! connects, frames and closes across all players). It keeps the guarantees the trait states and
//! the TCP transport will: per-player order, the lowest free number only after the old holder's
//! `Closed` was returned by `poll`, `LatestWins` as `coop_remote::coalesce` does it (the older
//! frame is dropped, the newer keeps its own place), `Bulk` frames outside `OUTBOX_LIMIT`, what is
//! queued before a `close` still delivered, a `Tap` run on every frame before it is reported.
//!
//! One decision the trait leaves open: once either end has closed a link, `send` on it answers
//! `NoSuchPlayer` (the TCP transport will have the same: the channel is gone).

use crate::bnx::{self, Delivery, FrameClass};
use crate::transport::{CloseReason, Event, LinkStats, MAX_FRAME, OUTBOX_LIMIT, SendError, Tap, Tapped, Transport};
use std::cell::RefCell;
use std::rc::Rc;
use tsl_net::ids::PlayerId;

/// `MemoryNet::connect` found no free guest number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

struct Queued {
    seq: u64,
    frame: Vec<u8>,
    bulk: bool,
}

/// One end of a link.
#[derive(Default)]
struct End {
    stats: LinkStats,
    /// `Connected` not yet returned by `poll`: its order number.
    connected: Option<u64>,
    /// The close that has happened and that `poll` has not yet returned: order number and reason.
    closed: Option<(u64, CloseReason)>,
    /// This end called `close` or was cut: it can no longer send.
    ended: bool,
    /// `Closed` was returned.
    reported: bool,
}

struct Link {
    id: u64,
    player: PlayerId,
    peer: String,
    host: End,
    guest: End,
    to_guest: Vec<Queued>,
    to_host: Vec<Queued>,
    stalled: bool,
}

impl Link {
    fn over(&self) -> bool {
        self.host.ended || self.guest.ended
    }
}

struct State {
    max_guests: u32,
    limit: usize,
    seq: u64,
    links: Vec<Link>,
}

impl State {
    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }
}

/// The wire between one host and its guests.
#[derive(Clone)]
pub struct MemoryNet {
    state: Rc<RefCell<State>>,
}

impl MemoryNet {
    pub fn new(max_guests: u32) -> MemoryNet {
        MemoryNet::with_limit(max_guests, OUTBOX_LIMIT)
    }

    /// As `new`, with another `OUTBOX_LIMIT` (to test back-pressure without 64 MiB).
    pub fn with_limit(max_guests: u32, limit: usize) -> MemoryNet {
        MemoryNet { state: Rc::new(RefCell::new(State { max_guests, limit, seq: 0, links: Vec::new() })) }
    }

    /// The listening side.
    pub fn host(&self) -> MemoryTransport {
        MemoryTransport { state: self.state.clone(), role: Role::Host, tap: None }
    }

    /// A guest connects: the host gets the lowest guest number no link holds (a link holds its
    /// number until the host's `poll` has returned its `Closed`). `Connected` is reported on both
    /// sides.
    pub fn connect(&self, peer: &str) -> Result<MemoryTransport, Full> {
        let mut s = self.state.borrow_mut();
        let player = (1..=s.max_guests)
            .map(PlayerId)
            .find(|p| !s.links.iter().any(|l| l.player == *p && !l.host.reported))
            .ok_or(Full)?;
        let seq = s.next();
        // A link whose two ends have both reported is finished: drop it, so the table stays small.
        s.links.retain(|l| !(l.host.reported && l.guest.reported));
        s.links.push(Link {
            id: seq,
            player,
            peer: peer.to_string(),
            host: End { connected: Some(seq), ..End::default() },
            guest: End { connected: Some(seq), ..End::default() },
            to_guest: Vec::new(),
            to_host: Vec::new(),
            stalled: false,
        });
        drop(s);
        Ok(MemoryTransport { state: self.state.clone(), role: Role::Guest(seq), tap: None })
    }

    /// While on, nothing reaches that guest and the host's outbox for it fills.
    pub fn stall(&self, player: PlayerId, on: bool) {
        if let Some(l) = self.state.borrow_mut().links.iter_mut().find(|l| l.player == player && !l.host.reported) {
            l.stalled = on;
        }
    }

    /// A dropped connection: both ends get `Closed` with `reason`; frames already queued toward a
    /// stalled guest are lost, any other queued frame is still delivered first.
    pub fn cut(&self, player: PlayerId, reason: CloseReason) {
        let mut s = self.state.borrow_mut();
        let seq = s.next();
        if let Some(l) = s.links.iter_mut().find(|l| l.player == player && !l.over() && !l.host.reported) {
            for end in [&mut l.host, &mut l.guest] {
                end.ended = true;
                end.closed = Some((seq, reason.clone()));
            }
        }
    }

    /// The guest numbers that are held (connected, or closed with `Closed` not yet returned to the host).
    pub fn held(&self) -> Vec<PlayerId> {
        self.state.borrow().links.iter().filter(|l| !l.host.reported).map(|l| l.player).collect()
    }
}

#[derive(Clone, Copy)]
enum Role {
    Host,
    /// The guest of the link with that id.
    Guest(u64),
}

pub struct MemoryTransport {
    state: Rc<RefCell<State>>,
    role: Role,
    tap: Option<Tap>,
}

impl MemoryTransport {
    /// The link a call on this side with `player` means, if it is one.
    fn find<'a>(&self, s: &'a mut State, player: PlayerId) -> Option<&'a mut Link> {
        match self.role {
            Role::Host => s.links.iter_mut().find(|l| l.player == player && !l.host.reported),
            Role::Guest(id) => {
                if player != PlayerId::HOST {
                    return None;
                }
                s.links.iter_mut().find(|l| l.id == id && !l.guest.reported)
            }
        }
    }
}

fn is_bulk(frame: &[u8]) -> bool {
    matches!(bnx::classify(frame), FrameClass::Bnx(k) if k.delivery() == Delivery::Bulk)
}

impl Transport for MemoryTransport {
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError> {
        if frame.is_empty() {
            return Err(SendError::Empty);
        }
        if frame.len() > MAX_FRAME {
            return Err(SendError::TooLarge(frame.len()));
        }
        let role = self.role;
        let mut s = self.state.borrow_mut();
        let limit = s.limit;
        let seq = s.next();
        let link = self.find(&mut s, to).ok_or(SendError::NoSuchPlayer)?;
        if link.over() {
            return Err(SendError::NoSuchPlayer);
        }
        let bulk = is_bulk(&frame);
        let (outbox, stats) = match role {
            Role::Host => (&mut link.to_guest, &mut link.host.stats),
            Role::Guest(_) => (&mut link.to_host, &mut link.guest.stats),
        };
        if !bulk && outbox.iter().filter(|q| !q.bulk).map(|q| q.frame.len()).sum::<usize>() >= limit {
            return Err(SendError::Full);
        }
        // LatestWins: the older frame goes, the newer keeps its own place at the back.
        let owned_key = |f: &[u8]| match bnx::coalesce_key(f)? {
            bnx::CoalesceKey::Bnx(k, b) => Some((0u8, k.letter(), b.to_vec())),
            bnx::CoalesceKey::Coop(k) => Some((1u8, k, Vec::new())),
        };
        if let Some(key) = owned_key(&frame) {
            let before = outbox.len();
            outbox.retain(|q| q.bulk || owned_key(&q.frame).as_ref() != Some(&key));
            stats.coalesced += (before - outbox.len()) as u64;
        }
        outbox.push(Queued { seq, frame, bulk });
        Ok(())
    }

    fn close(&mut self, player: PlayerId) {
        let role = self.role;
        let mut s = self.state.borrow_mut();
        let seq = s.next();
        let Some(link) = self.find(&mut s, player) else { return };
        if link.over() {
            return;
        }
        let (mine, theirs) = match role {
            Role::Host => (&mut link.host, &mut link.guest),
            Role::Guest(_) => (&mut link.guest, &mut link.host),
        };
        mine.ended = true;
        mine.closed = Some((seq, CloseReason::Local));
        theirs.ended = true;
        theirs.closed = Some((seq, CloseReason::Remote));
    }

    fn poll(&mut self, into: &mut Vec<Event>) {
        let role = self.role;
        // Collect events and drained inbound frames while holding the borrow, then release
        // the RefCell borrow BEFORE invoking `self.tap` so re-entrant taps cannot panic.
        let mut found: Vec<(u64, Event)> = Vec::new();
        let mut to_tap: Vec<(u64, PlayerId, Vec<u8>)> = Vec::new();
        {
            let mut s = self.state.borrow_mut();
            for link in s.links.iter_mut() {
                let (me, other, inbound, outbound_stalled, player) = match role {
                    Role::Host => (&mut link.host, &mut link.guest, &mut link.to_host, false, link.player),
                    Role::Guest(id) if id == link.id => (&mut link.guest, &mut link.host, &mut link.to_guest, link.stalled, PlayerId::HOST),
                    Role::Guest(_) => continue,
                };
                if me.reported {
                    continue;
                }
                if let Some(seq) = me.connected.take() {
                    let peer = match role {
                        Role::Host => link.peer.clone(),
                        Role::Guest(_) => "memory-host".to_string(),
                    };
                    found.push((seq, Event::Connected { player, peer }));
                }
                if outbound_stalled {
                    // Nothing reaches a stalled guest. If the link ended, what was queued is lost.
                    if me.closed.is_some() {
                        inbound.clear();
                    }
                } else if !inbound.is_empty() {
                    other.stats.batches_out += 1;
                    for q in inbound.drain(..) {
                        me.stats.frames_in += 1;
                        me.stats.bytes_in += q.frame.len() as u64;
                        other.stats.frames_out += 1;
                        other.stats.bytes_out += q.frame.len() as u64;
                        to_tap.push((q.seq, player, q.frame));
                    }
                }
                if let Some((seq, reason)) = me.closed.take() {
                    me.reported = true;
                    found.push((seq, Event::Closed { player, reason, stats: me.stats }));
                }
            }
            s.links.retain(|l| !(l.host.reported && l.guest.reported));
        }
        for (seq, player, frame) in to_tap {
            if let Some(tap) = self.tap.as_mut()
                && tap(player, &frame)
            {
                continue;
            }
            found.push((seq, Event::Frame { player, frame }));
        }
        found.sort_by_key(|(seq, _)| *seq);
        into.extend(found.into_iter().map(|(_, e)| e));
    }

    fn queued(&self, player: PlayerId) -> usize {
        let mut s = self.state.borrow_mut();
        let role = self.role;
        match self.find(&mut s, player) {
            Some(link) => match role {
                Role::Host => link.to_guest.iter().map(|q| q.frame.len()).sum(),
                Role::Guest(_) => link.to_host.iter().map(|q| q.frame.len()).sum(),
            },
            None => 0,
        }
    }

    fn players(&self) -> Vec<PlayerId> {
        let s = self.state.borrow();
        match self.role {
            Role::Host => s.links.iter().filter(|l| !l.host.ended && !l.host.reported).map(|l| l.player).collect(),
            Role::Guest(id) => {
                if s.links.iter().any(|l| l.id == id && !l.guest.ended && !l.guest.reported) {
                    vec![PlayerId::HOST]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn stats(&self, player: PlayerId) -> Option<LinkStats> {
        let mut s = self.state.borrow_mut();
        let role = self.role;
        self.find(&mut s, player).map(|l| match role {
            Role::Host => l.host.stats,
            Role::Guest(_) => l.guest.stats,
        })
    }
}

impl Tapped for MemoryTransport {
    fn set_tap(&mut self, tap: Tap) {
        self.tap = Some(tap);
    }
}


impl std::fmt::Debug for MemoryTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.role {
            Role::Host => f.write_str("MemoryTransport(host)"),
            Role::Guest(id) => write!(f, "MemoryTransport(guest, link {id})"),
        }
    }
}

impl Drop for MemoryTransport {
    fn drop(&mut self) {
        if let Role::Guest(id) = self.role
            && let Ok(mut s) = self.state.try_borrow_mut()
        {
            if let Some(link) = s.links.iter_mut().find(|l| l.id == id) {
                link.guest.reported = true;
            }
            s.links.retain(|l| !(l.host.reported && l.guest.reported));
        }
    }
}

#[cfg(test)]
mod tests;
