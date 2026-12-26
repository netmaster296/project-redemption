//! `TcpTransport`: the co-op link over TCP, as legacy-hook's net.rs had it in its own threads
//! (`accept_loop`, `connect_loop`, `read_loop`, `write_loop`), moved here behind [`Transport`] so
//! the runtime and a standalone host share it ( section 2, "How the
//! TCP threads map"). Plain std: no game memory, no Windows API.
//!
//! On the wire a frame is a u32 little-endian length and that many bytes. Nothing else is added.
//!
//! What it keeps of net.rs, behaviour for behaviour:
//! - **The host** listens; each accepted connection takes the lowest free player number in
//! `1..=max_guests` (asked at each accept, so `party_max` can move it), or is turned away (the
//! socket is dropped and a note is logged). A number is free again only after `poll` has handed
//! out that player's `Closed`.
//! - **The guest** connects to the host's address, retrying every 2 s (`TcpConfig::retry`) until
//! it succeeds, and queues its *greeting* frames (the preflight's hello, then BNXR) before
//! anything else can be sent: they go out from the connect thread, not from the game's, because
//! the guest's game thread does not poll until its local load is over, and the host's save
//! stream (read on the reader thread through the tap) is what ends that load.
//! - **Reading** is one thread per connection: a length over [`MAX_FRAME`] ends the connection
//! (`Closed` with the text "a N-byte frame"); every frame is offered to the tap on the reader's
//! thread first, and what the tap does not consume is queued for `poll`.
//! - **Writing** is one thread per connection that takes everything queued as one batch, writes it
//! and flushes once. [`Delivery::LatestWins`] (a BNXP for a creature a later BNXP supersedes) is
//! applied when a frame is queued, against what is still queued: for every batch the old writer
//! could have taken that gives the frames `coop_remote::coalesce` left, in the same order (the
//! older frame is dropped, the newer keeps its place). `close(player)` is net.rs's empty frame:
//! what was queued before it is sent, the write side is shut down, the peer gets
//! [`TcpConfig::linger`] (1.5 s) to read it, then the socket is closed.
//! - TCP_NODELAY on every connection.
//!
//! What is new: the `Connected` event, a byte count per outbox for `queued` and `Full`, the
//! counters of [`LinkStats`] (frame bytes, without the 4-byte length), and a read that tells a
//! clean end of the stream (`Remote`) from a broken one (`Error`). net.rs treated both as errors.
//!
//! Locking: one mutex holds the whole table (links, outboxes, counters, the event queue). `poll`
//! copies the events out and releases it before the caller routes any of them; the tap runs on the
//! reader thread outside of it. The caller may keep the transport in a static `Mutex` and call
//! `send` from inside an owner call, as long as it did not hold that mutex across the routing.

use crate::bnx::{self, CoalesceKey, Delivery, FrameClass};
use crate::transport::{CloseReason, Event, LinkStats, MAX_FRAME, OUTBOX_LIMIT, SendError, Tap, Tapped, Transport};
use std::collections::VecDeque;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tsl_net::ids::PlayerId;

/// How long the peer of a closed connection has to read what was sent before the socket goes
/// (net.rs slept this long after shutting down the write side).
pub const LINGER: Duration = Duration::from_millis(1500);
/// How long a guest waits between failed connects.
pub const RETRY: Duration = Duration::from_secs(2);
/// Maximum queued inbound frame bytes awaiting `poll` before backpressure disconnects the peer.
pub const MAX_INBOUND_QUEUE: usize = 32 << 20;
/// Read timeout so reader threads wake periodically to observe `stop` or `link.dead` on Windows.
const READ_POLL_TIMEOUT: Duration = Duration::from_millis(250);
/// Write timeout so a zero-window stalled peer cannot wedge `write_loop` forever.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Chunk size used for incremental payload reads so a 4-byte header never pre-allocates `MAX_FRAME`.
const READ_CHUNK_BYTES: usize = 64 * 1024;

/// Where the transport's notes go (turned away, can't reach the host). No newline, no prefix.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;
/// How many guests the host takes now; asked at every accept.
pub type MaxGuests = Arc<dyn Fn() -> u32 + Send + Sync>;
/// The frames a guest sends first, asked once the connection is up (on the connect thread).
pub type Greeting = Box<dyn FnOnce() -> Vec<Vec<u8>> + Send>;

/// The knobs that are not the roles' own.
#[derive(Clone)]
pub struct TcpConfig {
    /// `send` answers `Full` for a non-bulk frame when this many bytes of non-bulk frames are
    /// queued. [`OUTBOX_LIMIT`] by default; `usize::MAX` turns the check off (net.rs's channels
    /// were unbounded, and the runtime keeps that until savesync paces on `queued`).
    pub outbox_limit: usize,
    pub linger: Duration,
    pub retry: Duration,
    pub log: Option<Log>,
}

impl Default for TcpConfig {
    fn default() -> Self {
        TcpConfig { outbox_limit: OUTBOX_LIMIT, linger: LINGER, retry: RETRY, log: None }
    }
}

struct Queued {
    frame: Vec<u8>,
    bulk: bool,
}

struct Link {
    id: u64,
    player: PlayerId,
    outbox: VecDeque<Queued>,
    /// Bytes of frames queued or taken by the writer and not yet flushed: what `queued` answers.
    queued: usize,
    /// The part of `queued` that is not bulk: what `Full` is judged on.
    queued_nonbulk: usize,
    /// Number of coalescable frames currently sitting in `outbox` (skips O(N) scan when 0).
    coalesce_queued: usize,
    stats: LinkStats,
    /// Wakes this link's writer.
    wake: Arc<Condvar>,
    /// A handle to shut the socket down from outside the two threads.
    stream: TcpStream,
    /// `close` was called: nothing more is accepted, the writer finishes and lingers.
    closing: bool,
    /// The reader has ended and `Closed` is queued (or already returned): the link is over.
    dead: bool,
}

struct State {
    links: Vec<Link>,
    /// What `poll` returns, in order; the link id lets `poll` free a number with its `Closed`.
    events: VecDeque<(Event, u64)>,
    /// Total frame payload bytes currently sitting in `events`.
    events_bytes: usize,
    next_id: u64,
    /// Connections made so far (a guest that connected once and lost the host still says yes).
    connections: u64,
    /// While set, writers take nothing (tests, back-pressure checks).
    hold: bool,
}

struct Shared {
    state: Mutex<State>,
    tap: Mutex<Option<Tap>>,
    stop: AtomicBool,
    config: TcpConfig,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note(&self, text: &str) {
        if let Some(log) = &self.config.log {
            log(text);
        }
    }
}

/// The co-op link over TCP. Create the host's with [`TcpTransport::host`], a guest's with
/// [`TcpTransport::guest`]; use it on one thread (the game's), as [`Transport`] says.
pub struct TcpTransport {
    shared: Arc<Shared>,
    /// Where to connect to wake the accept thread when the transport is dropped.
    wake_accept: Option<SocketAddr>,
    local: Option<SocketAddr>,
}

impl TcpTransport {
    /// The host: accepts on `listener` from a thread of its own.
    pub fn host(listener: TcpListener, max_guests: MaxGuests, config: TcpConfig) -> io::Result<TcpTransport> {
        let local = listener.local_addr()?;
        let shared = Arc::new(Shared { state: Mutex::new(State::new()), tap: Mutex::new(None), stop: AtomicBool::new(false), config });
        let for_thread = shared.clone();
        thread::Builder::new().name("tcp-accept".into()).spawn(move || accept_loop(for_thread, listener, max_guests))?;
        let wake = match local.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), local.port()),
            IpAddr::V6(ip) if ip.is_unspecified() => SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), local.port()),
            _ => local,
        };
        Ok(TcpTransport { shared, wake_accept: Some(wake), local: Some(local) })
    }

    /// A guest: connects to `address` from a thread of its own (retrying until it can), then
    /// queues what `greeting` returns before anything else. The `tap` is in place before that
    /// thread starts, so no frame the host sends can reach `poll` ahead of it (`set_tap` after
    /// this call would leave that window).
    pub fn guest(address: String, greeting: Greeting, tap: Option<Tap>, config: TcpConfig) -> io::Result<TcpTransport> {
        let shared = Arc::new(Shared { state: Mutex::new(State::new()), tap: Mutex::new(tap), stop: AtomicBool::new(false), config });
        let for_thread = shared.clone();
        thread::Builder::new().name("tcp-connect".into()).spawn(move || connect_loop(for_thread, address, greeting))?;
        Ok(TcpTransport { shared, wake_accept: None, local: None })
    }

    /// The host's listening address.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.local
    }

    /// Connections made so far, ended or not.
    pub fn connections(&self) -> u64 {
        self.shared.lock().connections
    }

    /// Stops (`true`) or lets go (`false`) every writer: while held, frames queue and nothing is
    /// written. For tests and for back-pressure checks.
    pub fn hold_writes(&self, on: bool) {
        let mut st = self.shared.lock();
        st.hold = on;
        if !on {
            st.links.iter().for_each(|l| l.wake.notify_all());
        }
    }
}

impl State {
    fn new() -> State {
        State { links: Vec::new(), events: VecDeque::new(), events_bytes: 0, next_id: 0, connections: 0, hold: false }
    }

    fn link_mut(&mut self, id: u64) -> Option<&mut Link> {
        self.links.iter_mut().find(|l| l.id == id)
    }
}

fn is_bulk(frame: &[u8]) -> bool {
    matches!(bnx::classify(frame), FrameClass::Bnx(k) if k.delivery() == Delivery::Bulk)
}

impl Transport for TcpTransport {
    fn send(&mut self, to: PlayerId, frame: Vec<u8>) -> Result<(), SendError> {
        if frame.is_empty() {
            return Err(SendError::Empty);
        }
        if frame.len() > MAX_FRAME {
            return Err(SendError::TooLarge(frame.len()));
        }
        let limit = self.shared.config.outbox_limit;
        let mut st = self.shared.lock();
        let link = st.links.iter_mut().find(|l| l.player == to && !l.closing && !l.dead).ok_or(SendError::NoSuchPlayer)?;
        let bulk = is_bulk(&frame);
        let key: Option<CoalesceKey<'_>> = bnx::coalesce_key(&frame);
        if !bulk && link.queued_nonbulk >= limit {
            // A frame that replaces queued ones frees their bytes first, so it is not refused for
            // room it makes itself (LatestWins frames are never bulk).
            let freed: usize = match key {
                Some(key) if link.coalesce_queued > 0 => link
                    .outbox
                    .iter()
                    .filter(|q| !q.bulk && bnx::coalesce_key(&q.frame) == Some(key))
                    .map(|q| q.frame.len())
                    .sum(),
                _ => 0,
            };
            if link.queued_nonbulk.saturating_sub(freed) >= limit {
                return Err(SendError::Full);
            }
        }
        // LatestWins: the older frame goes, the newer keeps its own place at the back.
        if let Some(key) = key {
            if link.coalesce_queued > 0 {
                let (mut dropped, mut bytes) = (0u64, 0usize);
                link.outbox.retain(|q| {
                    if !q.bulk && bnx::coalesce_key(&q.frame) == Some(key) {
                        dropped += 1;
                        bytes += q.frame.len();
                        false
                    } else {
                        true
                    }
                });
                link.stats.coalesced += dropped;
                link.coalesce_queued = link.coalesce_queued.saturating_sub(dropped as usize);
                link.queued = link.queued.saturating_sub(bytes);
                link.queued_nonbulk = link.queued_nonbulk.saturating_sub(bytes);
            }
            link.coalesce_queued += 1;
        }
        link.queued += frame.len();
        if !bulk {
            link.queued_nonbulk += frame.len();
        }
        link.outbox.push_back(Queued { frame, bulk });
        link.wake.notify_one();
        Ok(())
    }

    fn close(&mut self, player: PlayerId) {
        let mut st = self.shared.lock();
        if let Some(link) = st.links.iter_mut().find(|l| l.player == player && !l.closing && !l.dead) {
            link.closing = true;
            link.wake.notify_one();
        }
    }

    fn poll(&mut self, into: &mut Vec<Event>) {
        let mut st = self.shared.lock();
        while let Some((event, id)) = st.events.pop_front() {
            match &event {
                Event::Closed { .. } => {
                    // The number is free from here on, in the same locked step.
                    st.links.retain(|l| l.id != id);
                }
                Event::Frame { frame, .. } => {
                    st.events_bytes = st.events_bytes.saturating_sub(frame.len());
                }
                Event::Connected { .. } => {}
            }
            into.push(event);
        }
    }

    fn queued(&self, player: PlayerId) -> usize {
        self.shared.lock().links.iter().find(|l| l.player == player).map_or(0, |l| l.queued)
    }

    fn players(&self) -> Vec<PlayerId> {
        self.shared.lock().links.iter().filter(|l| !l.closing && !l.dead).map(|l| l.player).collect()
    }

    fn stats(&self, player: PlayerId) -> Option<LinkStats> {
        self.shared.lock().links.iter().find(|l| l.player == player).map(|l| l.stats)
    }
}

impl Tapped for TcpTransport {
    fn set_tap(&mut self, tap: Tap) {
        *self.shared.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(tap);
    }
}

impl Drop for TcpTransport {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        for link in self.shared.lock().links.iter() {
            let _ = link.stream.shutdown(Shutdown::Both);
            link.wake.notify_all();
        }
        if let Some(addr) = self.wake_accept {
            let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
        }
    }
}

impl std::fmt::Debug for TcpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.local {
            Some(addr) => write!(f, "TcpTransport(host {addr})"),
            None => f.write_str("TcpTransport(guest)"),
        }
    }
}

// --- the threads -------------------------------------------------------------------------------

/// Registers a connected stream as a link of `player`, queues `greeting` in its outbox, reports
/// `Connected` and starts its two threads. `Err` when a thread could not be started (the link is
/// over then, with `Closed`).
fn open_link(shared: &Arc<Shared>, stream: TcpStream, player: PlayerId, peer: String, greeting: Vec<Vec<u8>>) -> Result<(), ()> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(READ_POLL_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let (Ok(reader), Ok(writer), Ok(handle)) = (stream.try_clone(), stream.try_clone(), stream.try_clone()) else { return Err(()) };
    drop(stream);
    let mut outbox = VecDeque::new();
    let (mut queued, mut nonbulk, mut coalesce_queued) = (0, 0, 0);
    for frame in greeting.into_iter().filter(|f| !f.is_empty() && f.len() <= MAX_FRAME) {
        let bulk = is_bulk(&frame);
        if !bulk && bnx::coalesce_key(&frame).is_some() {
            coalesce_queued += 1;
        }
        queued += frame.len();
        if !bulk {
            nonbulk += frame.len();
        }
        outbox.push_back(Queued { frame, bulk });
    }
    let id = {
        let mut st = shared.lock();
        if shared.stop.load(Ordering::Acquire) {
            let _ = handle.shutdown(Shutdown::Both);
            return Err(());
        }
        st.next_id += 1;
        st.connections += 1;
        let id = st.next_id;
        st.links.push(Link {
            id,
            player,
            outbox,
            queued,
            queued_nonbulk: nonbulk,
            coalesce_queued,
            stats: LinkStats::default(),
            wake: Arc::new(Condvar::new()),
            stream: handle,
            closing: false,
            dead: false,
        });
        st.events.push_back((Event::Connected { player, peer }, id));
        id
    };
    let (for_reader, for_writer) = (shared.clone(), shared.clone());
    let spawned = thread::Builder::new()
        .name(format!("tcp-read-{}", player.0))
        .spawn(move || read_loop(for_reader, id, player, reader))
        .and_then(|_| thread::Builder::new().name(format!("tcp-write-{}", player.0)).spawn(move || write_loop(for_writer, id, writer)));
    if spawned.is_err() {
        // Without its threads the link can only end: the handle's shutdown makes a reader that did
        // start finish, and one that did not is closed here.
        shared.note(&format!("could not start the threads of player {}", player.0));
        end_link(shared, id, CloseReason::Error("could not start the connection's threads".into()));
    }
    Ok(())
}

/// Ends a link from outside its reader (a write failed, the linger is over, a thread did not
/// start): the link is dead from here, `Closed` is queued after anything the reader queued, and
/// the reader, which may sit in a read nothing will complete, finds out at its next timeout.
fn end_link(shared: &Shared, id: u64, reason: CloseReason) {
    let mut st = shared.lock();
    let Some(link) = st.link_mut(id) else { return };
    if link.dead {
        return;
    }
    link.dead = true;
    let _ = link.stream.shutdown(Shutdown::Both);
    link.wake.notify_all();
    let (player, stats) = (link.player, link.stats);
    st.events.push_back((Event::Closed { player, reason, stats }, id));
}

fn accept_loop(shared: Arc<Shared>, listener: TcpListener, max_guests: MaxGuests) {
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let stream = match stream {
            Ok(s) => s,
            Err(_) => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
        };
        let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
        let max = max_guests();
        let player = {
            let st = shared.lock();
            (1..=max).find(|p| !st.links.iter().any(|l| l.player.0 == *p))
        };
        let Some(player) = player else {
            shared.note(&format!("turned away {peer}: the game is full"));
            continue;
        };
        let _ = open_link(&shared, stream, PlayerId(player), peer, Vec::new());
    }
}

fn connect_loop(shared: Arc<Shared>, address: String, greeting: Greeting) {
    let stream = loop {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        match TcpStream::connect(&address) {
            Ok(stream) => {
                if shared.stop.load(Ordering::Acquire) {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                break stream;
            }
            Err(e) => {
                shared.note(&format!("can't reach the host at {address} ({e}); retrying"));
                let mut left = shared.config.retry;
                while !left.is_zero() {
                    if shared.stop.load(Ordering::Acquire) {
                        return;
                    }
                    let slice = left.min(Duration::from_millis(50));
                    thread::sleep(slice);
                    left = left.saturating_sub(slice);
                }
            }
        }
    };
    if shared.stop.load(Ordering::Acquire) {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }
    // First of all what the caller wants said, then whatever the game queues.
    let frames = greeting();
    let _ = open_link(&shared, stream, PlayerId::HOST, address, frames);
}

/// How a read ended.
enum End {
    /// The stream ended between frames.
    Eof,
    /// Link was ended locally or transport was stopped.
    Stopped,
    Error(String),
}

enum Fill {
    Full,
    /// The stream ended after this many bytes.
    Eof(usize),
    /// Link was ended locally or transport was stopped.
    Stopped,
    Error(String),
}

fn link_stopped(shared: &Shared, id: u64) -> bool {
    shared.stop.load(Ordering::Acquire) || shared.lock().link_mut(id).is_none_or(|l| l.dead)
}

/// Reads exactly `buf.len` bytes, waking every `READ_POLL_TIMEOUT` to exit promptly if the link
/// was closed or the transport dropped (preventing Windows reader-thread leaks).
fn fill(shared: &Shared, id: u64, reader: &mut impl Read, buf: &mut [u8]) -> Fill {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) => return Fill::Eof(got),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                if link_stopped(shared, id) {
                    return Fill::Stopped;
                }
            }
            Err(e) => return Fill::Error(e.to_string()),
        }
    }
    Fill::Full
}

fn read_frame(shared: &Shared, id: u64, reader: &mut impl Read) -> Result<Vec<u8>, End> {
    const INSIDE: &str = "the connection ended inside a frame";
    let mut len = [0u8; 4];
    match fill(shared, id, reader, &mut len) {
        Fill::Full => {}
        Fill::Eof(0) => return Err(End::Eof),
        Fill::Eof(_) => return Err(End::Error(INSIDE.into())),
        Fill::Stopped => return Err(End::Stopped),
        Fill::Error(e) => return Err(End::Error(e)),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len == 0 {
        return Err(End::Error("a 0-byte frame".into()));
    }
    if len > MAX_FRAME {
        return Err(End::Error(format!("a {len}-byte frame")));
    }
    // Read payload incrementally so a 4-byte length prefix cannot force an upfront 16 MiB alloc.
    let mut frame = Vec::with_capacity(len.min(READ_CHUNK_BYTES));
    let mut chunk = vec![0u8; len.min(READ_CHUNK_BYTES)];
    while frame.len() < len {
        let want = (len - frame.len()).min(chunk.len());
        match fill(shared, id, reader, &mut chunk[..want]) {
            Fill::Full => frame.extend_from_slice(&chunk[..want]),
            Fill::Eof(_) => return Err(End::Error(INSIDE.into())),
            Fill::Stopped => return Err(End::Stopped),
            Fill::Error(e) => return Err(End::Error(e)),
        }
    }
    Ok(frame)
}

fn read_loop(shared: Arc<Shared>, id: u64, player: PlayerId, stream: TcpStream) {
    let mut reader = BufReader::new(stream);
    let end = loop {
        let frame = match read_frame(&shared, id, &mut reader) {
            Ok(frame) => frame,
            Err(end) => break end,
        };
        if link_stopped(&shared, id) {
            return;
        }
        // On the reader's thread, before the game's thread could see it (the guest's save stream).
        let consumed = match shared.tap.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            Some(tap) => tap(player, &frame),
            None => false,
        };
        let mut st = shared.lock();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let Some(link) = st.link_mut(id) else { return };
        if link.dead {
            return;
        }
        link.stats.frames_in += 1;
        link.stats.bytes_in += frame.len() as u64;
        if !consumed {
            if st.events_bytes.saturating_add(frame.len()) > MAX_INBOUND_QUEUE {
                break End::Error("inbound queue full".into());
            }
            st.events_bytes += frame.len();
            st.events.push_back((Event::Frame { player, frame }, id));
        }
    };
    if matches!(end, End::Stopped) {
        return;
    }
    let mut st = shared.lock();
    let Some(link) = st.link_mut(id) else { return };
    if link.dead {
        return;
    }
    let reason = if link.closing {
        CloseReason::Local
    } else {
        match end {
            End::Eof => CloseReason::Remote,
            End::Stopped => return,
            End::Error(e) => CloseReason::Error(e),
        }
    };
    link.dead = true;
    let _ = link.stream.shutdown(Shutdown::Both);
    link.wake.notify_all();
    let stats = link.stats;
    st.events.push_back((Event::Closed { player, reason, stats }, id));
}

fn write_loop(shared: Arc<Shared>, id: u64, stream: TcpStream) {
    let mut writer = BufWriter::new(stream);
    loop {
        // Wait for something to send, then take all of it as one batch.
        let (batch, bytes, nonbulk, close) = {
            let mut st = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                let hold = st.hold;
                let Some(link) = st.link_mut(id) else { return };
                if link.dead {
                    return;
                }
                if !hold && (!link.outbox.is_empty() || link.closing) {
                    let batch: Vec<Queued> = link.outbox.drain(..).collect();
                    link.coalesce_queued = 0;
                    let bytes = batch.iter().map(|q| q.frame.len()).sum::<usize>();
                    let nonbulk = batch.iter().filter(|q| !q.bulk).map(|q| q.frame.len()).sum::<usize>();
                    break (batch, bytes, nonbulk, link.closing);
                }
                let wake = link.wake.clone();
                st = wake.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        let sent = batch
            .iter()
            .try_for_each(|q| {
                writer.write_all(&(q.frame.len() as u32).to_le_bytes())?;
                writer.write_all(&q.frame)
            })
            .and_then(|()| writer.flush());
        {
            let mut st = shared.lock();
            let Some(link) = st.link_mut(id) else { return };
            match sent {
                Ok(()) => {
                    if !batch.is_empty() {
                        link.stats.frames_out += batch.len() as u64;
                        link.stats.bytes_out += bytes as u64;
                        link.stats.batches_out += 1;
                    }
                    link.queued = link.queued.saturating_sub(bytes);
                    link.queued_nonbulk = link.queued_nonbulk.saturating_sub(nonbulk);
                }
                Err(e) => {
                    drop(st);
                    end_link(&shared, id, CloseReason::Error(e.to_string()));
                    return;
                }
            }
        }
        if close {
            // The other side gets to read what was sent (a refusal's text) before the connection
            // goes: closing a socket with unread data resets it.
            let _ = writer.get_ref().shutdown(Shutdown::Write);
            let deadline = Instant::now() + shared.config.linger;
            let mut st = shared.lock();
            while !shared.stop.load(Ordering::Acquire) && st.link_mut(id).is_some_and(|l| !l.dead) {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else { break };
                let wake = st.link_mut(id).unwrap().wake.clone();
                let (next, _) = wake.wait_timeout(st, rem).unwrap_or_else(|e| e.into_inner());
                st = next;
            }
            drop(st);
            let _ = writer.get_ref().shutdown(Shutdown::Both);
            // A peer that never closes its end would leave the reader waiting: the link ends here.
            end_link(&shared, id, CloseReason::Local);
            return;
        }
    }
}

#[cfg(test)]
mod tests;
