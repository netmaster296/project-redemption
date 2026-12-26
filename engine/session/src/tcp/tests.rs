use super::*;
use crate::bnx::BnxKind;
use std::sync::Mutex;
use std::time::Instant;

const WAIT: Duration = Duration::from_secs(10);

fn p(n: u32) -> PlayerId {
    PlayerId(n)
}

/// Short linger and retry, so the tests do not sit out net.rs's seconds.
fn quick() -> TcpConfig {
    TcpConfig { linger: Duration::from_millis(60), retry: Duration::from_millis(25), ..TcpConfig::default() }
}

fn host_on_loopback(max: u32, config: TcpConfig) -> (TcpTransport, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let max_guests: MaxGuests = Arc::new(move || max);
    let t = TcpTransport::host(listener, max_guests, config).unwrap();
    let addr = t.local_addr().unwrap();
    (t, addr)
}

fn dial(addr: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    s
}

/// Polls until `done` is satisfied by what has been collected, or fails after `WAIT`.
fn poll_until(t: &mut TcpTransport, mut done: impl FnMut(&[Event]) -> bool) -> Vec<Event> {
    let start = Instant::now();
    let mut all = Vec::new();
    loop {
        t.poll(&mut all);
        if done(&all) {
            return all;
        }
        assert!(start.elapsed() < WAIT, "timed out; events so far: {all:?}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn wait_for(mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < WAIT, "timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

fn frames_of(events: &[Event]) -> Vec<Vec<u8>> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Frame { frame, .. } => Some(frame.clone()),
            _ => None,
        })
        .collect()
}

fn put(stream: &mut TcpStream, frame: &[u8]) {
    stream.write_all(&(frame.len() as u32).to_le_bytes()).unwrap();
    stream.write_all(frame).unwrap();
}

/// One frame as the wire has it; None at the end of the stream.
fn take(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).ok()?;
    let mut frame = vec![0u8; u32::from_le_bytes(len) as usize];
    stream.read_exact(&mut frame).ok()?;
    Some(frame)
}

fn mv(creature: u8, n: u8) -> Vec<u8> {
    let mut f = BnxKind::Move.tag().to_vec();
    f.extend_from_slice(&[creature, 0, 0, 0, n]);
    f
}

fn connected(t: &mut TcpTransport) -> PlayerId {
    let events = poll_until(t, |e| e.iter().any(|e| matches!(e, Event::Connected { .. })));
    match events.iter().find(|e| matches!(e, Event::Connected { .. })) {
        Some(Event::Connected { player, .. }) => *player,
        _ => unreachable!(),
    }
}

#[test]
fn frames_are_a_little_endian_length_and_the_bytes() {
    let (mut host, addr) = host_on_loopback(2, quick());
    let mut guest = dial(addr);
    let events = poll_until(&mut host, |e| !e.is_empty());
    assert!(matches!(&events[0], Event::Connected { player, peer } if *player == p(1) && peer.starts_with("127.0.0.1:")));
    assert_eq!(host.players(), vec![p(1)]);

    put(&mut guest, b"p\x01\x00");
    put(&mut guest, b"BNXL1234");
    let events = poll_until(&mut host, |e| frames_of(e).len() == 2);
    assert_eq!(frames_of(&events), vec![b"p\x01\x00".to_vec(), b"BNXL1234".to_vec()]);
    assert!(events.iter().all(|e| matches!(e, Event::Frame { player, .. } if *player == p(1))));

    host.send(p(1), b"P\x05\x01".to_vec()).unwrap();
    host.send(p(1), b"BNXK".to_vec()).unwrap();
    // Not a byte more than the prefix and the frame, one after the other.
    let mut raw = [0u8; 4 + 3 + 4 + 4];
    guest.read_exact(&mut raw).unwrap();
    assert_eq!(&raw[..], b"\x03\0\0\0P\x05\x01\x04\0\0\0BNXK");
    // The writer counts after the flush, which the guest may beat.
    wait_for(|| host.stats(p(1)).unwrap().frames_out == 2);
    let s = host.stats(p(1)).unwrap();
    assert_eq!((s.frames_in, s.bytes_in, s.frames_out, s.bytes_out), (2, 3 + 8, 2, 3 + 4));
    assert!(s.batches_out >= 1 && s.batches_out <= 2);
    wait_for(|| host.queued(p(1)) == 0);
}

#[test]
fn a_guest_gets_the_lowest_free_number_and_a_full_game_is_turned_away() {
    let notes = Arc::new(Mutex::new(Vec::<String>::new()));
    let log: Log = {
        let notes = notes.clone();
        Arc::new(move |s: &str| notes.lock().unwrap().push(s.to_string()))
    };
    let (mut host, addr) = host_on_loopback(2, TcpConfig { log: Some(log), ..quick() });
    let a = dial(addr);
    let b = dial(addr);
    let mut numbers = Vec::new();
    poll_until(&mut host, |e| {
        numbers = e.iter().filter_map(|e| if let Event::Connected { player, .. } = e { Some(player.0) } else { None }).collect();
        numbers.len() == 2
    });
    assert_eq!(numbers, vec![1, 2]);

    // A third is dropped on the spot: its stream ends without a byte.
    let mut c = dial(addr);
    assert_eq!(take(&mut c), None);
    wait_for(|| notes.lock().unwrap().iter().any(|n| n.starts_with("turned away 127.0.0.1:") && n.ends_with(": the game is full")));

    // The first leaves. Its number stays held until `poll` has returned its Closed.
    drop(a);
    wait_for(|| host.players() == vec![p(2)]);
    let mut d = dial(addr);
    assert_eq!(take(&mut d), None, "player 1's number is still held");
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(matches!(events.last(), Some(Event::Closed { player, reason: CloseReason::Remote, .. }) if *player == p(1)));
    let _e = dial(addr);
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Connected { .. })));
    assert!(matches!(events.last(), Some(Event::Connected { player, .. }) if *player == p(1)), "the lowest free number again: {events:?}");
    drop(b);
}

#[test]
fn max_guests_is_asked_at_every_accept() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let limit = Arc::new(std::sync::atomic::AtomicU32::new(1));
    let for_closure = limit.clone();
    let mut host = TcpTransport::host(listener, Arc::new(move || for_closure.load(Ordering::SeqCst)), quick()).unwrap();
    let addr = host.local_addr().unwrap();
    let _a = dial(addr);
    assert_eq!(connected(&mut host), p(1));
    let mut b = dial(addr);
    assert_eq!(take(&mut b), None);
    limit.store(3, Ordering::SeqCst);
    let _c = dial(addr);
    assert_eq!(connected(&mut host), p(2));
}

#[test]
fn a_frame_over_the_cap_ends_the_connection() {
    let (mut host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    connected(&mut host);
    // Exactly the cap would be read (and wait for its bytes); one more is refused at once.
    guest.write_all(&((MAX_FRAME as u32) + 1).to_le_bytes()).unwrap();
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    match events.last() {
        Some(Event::Closed { player, reason: CloseReason::Error(text), .. }) => {
            assert_eq!(*player, p(1));
            assert_eq!(text, "a 16777217-byte frame");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(take(&mut guest), None, "the socket was closed on it");
}

#[test]
fn a_clean_end_is_remote_and_a_broken_frame_is_an_error() {
    let (mut host, addr) = host_on_loopback(2, quick());
    let mut a = dial(addr);
    connected(&mut host);
    put(&mut a, b"p\x01\x00");
    drop(a);
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert_eq!(frames_of(&events), vec![b"p\x01\x00".to_vec()], "the frame comes before the Closed");
    match events.last() {
        Some(Event::Closed { reason: CloseReason::Remote, stats, .. }) => assert_eq!((stats.frames_in, stats.bytes_in), (1, 3)),
        other => panic!("{other:?}"),
    }

    let mut b = dial(addr);
    connected(&mut host);
    b.write_all(&[9, 0, 0, 0, b'p', b'x']).unwrap(); // announces nine bytes, sends two
    drop(b);
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(matches!(events.last(), Some(Event::Closed { reason: CloseReason::Error(_), .. })), "{events:?}");
    assert!(frames_of(&events).is_empty());
}

#[test]
fn order_is_kept_per_player() {
    let (mut host, addr) = host_on_loopback(2, quick());
    let mut a = dial(addr);
    let mut b = dial(addr);
    poll_until(&mut host, |e| e.len() == 2);
    for i in 0..200u32 {
        put(&mut a, &[b'p', 1, (i % 251) as u8, (i / 251) as u8]);
        put(&mut b, &[b'p', 2, (i % 251) as u8, (i / 251) as u8]);
    }
    let events = poll_until(&mut host, |e| frames_of(e).len() == 400);
    for who in [1u8, 2] {
        let mine: Vec<(u8, u8)> = frames_of(&events).iter().filter(|f| f[1] == who).map(|f| (f[2], f[3])).collect();
        let expected: Vec<(u8, u8)> = (0..200u32).map(|i| ((i % 251) as u8, (i / 251) as u8)).collect();
        assert_eq!(mine, expected, "player {who}");
    }
    for i in 0..200u32 {
        host.send(p(1), vec![b'P', (i % 251) as u8]).unwrap();
    }
    for i in 0..200u32 {
        assert_eq!(take(&mut a), Some(vec![b'P', (i % 251) as u8]));
    }
}

/// The writer takes everything queued as one batch, so with the writers held a whole sequence is
/// one batch: the frames that go out must be exactly what `coalesce` leaves of it.
#[test]
fn latest_wins_drops_the_older_frame_and_keeps_the_newer_in_place() {
    let (mut host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    connected(&mut host);
    host.hold_writes(true);
    let batch = vec![
        mv(1, 1),
        BnxKind::Subareas.tag().to_vec(),
        mv(2, 1),
        mv(1, 2),
        b"p\x01\x00".to_vec(),
        mv(1, 3),
        BnxKind::SaveChunk.tag().to_vec(),
        mv(2, 2),
        b"BNXP\x01".to_vec(),
        b"BNXP\x01".to_vec(),
    ];
    for f in &batch {
        host.send(p(1), f.clone()).unwrap();
    }
    let mut expected = batch.clone();
    bnx::coalesce(&mut expected);
    // Moves: creature 1 keeps only its third, creature 2 its second; the two short BNXPs have no key.
    assert_eq!(expected.len(), batch.len() - 3);
    assert_eq!(host.stats(p(1)).unwrap().coalesced, 3);
    assert_eq!(host.queued(p(1)), expected.iter().map(Vec::len).sum::<usize>());
    host.hold_writes(false);
    for want in &expected {
        assert_eq!(take(&mut guest).as_ref(), Some(want));
    }
    wait_for(|| host.queued(p(1)) == 0);
    let s = host.stats(p(1)).unwrap();
    assert_eq!((s.frames_out, s.batches_out, s.coalesced), (expected.len() as u64, 1, 3));
}

#[test]
fn many_random_batches_come_out_as_coalesce_leaves_them() {
    struct Rng(u32);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }
    }
    let (mut host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    connected(&mut host);
    let mut rng = Rng(0x2545_f491);
    for round in 0..40 {
        let batch: Vec<Vec<u8>> = (0..(rng.next() % 30 + 1))
            .map(|i| match rng.next() % 6 {
                0 | 1 | 2 => mv((rng.next() % 4) as u8, i as u8),
                3 => BnxKind::Subareas.tag().to_vec(),
                4 => b"BNXP\x07".to_vec(),
                _ => vec![b'p', round as u8, i as u8],
            })
            .collect();
        host.hold_writes(true);
        for f in &batch {
            host.send(p(1), f.clone()).unwrap();
        }
        let mut expected = batch;
        bnx::coalesce(&mut expected);
        host.hold_writes(false);
        for want in &expected {
            assert_eq!(take(&mut guest).as_ref(), Some(want), "round {round}");
        }
        wait_for(|| host.queued(p(1)) == 0);
    }
}

#[test]
fn close_sends_what_was_queued_then_ends_and_refuses_the_rest() {
    let (mut host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    connected(&mut host);
    host.hold_writes(true);
    host.send(p(1), b"BNXH\x02verdict".to_vec()).unwrap();
    host.close(p(1));
    assert_eq!(host.send(p(1), b"BNXL-after-the-close".to_vec()), Err(SendError::NoSuchPlayer));
    assert_eq!(host.players(), Vec::<PlayerId>::new());
    host.hold_writes(false);
    assert_eq!(take(&mut guest), Some(b"BNXH\x02verdict".to_vec()));
    assert_eq!(take(&mut guest), None, "the stream ends after the verdict");
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(matches!(events.last(), Some(Event::Closed { player, reason: CloseReason::Local, stats }) if *player == p(1) && stats.frames_out == 1));
    assert_eq!(host.stats(p(1)), None);
}

#[test]
fn close_waits_the_linger_before_the_socket_goes() {
    let (mut host, addr) = host_on_loopback(1, TcpConfig { linger: Duration::from_millis(400), ..quick() });
    let mut guest = dial(addr);
    connected(&mut host);
    host.send(p(1), b"BNXH\x02no".to_vec()).unwrap();
    host.close(p(1));
    let start = Instant::now();
    assert_eq!(take(&mut guest), Some(b"BNXH\x02no".to_vec()));
    // The write side is shut down at once: the guest sees the end while the host's socket lingers.
    assert_eq!(take(&mut guest), None);
    // The host's Closed (the reader's) waits for the peer's end or the shutdown after the linger;
    // here the guest keeps its socket open, so it is the linger that ends it.
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(start.elapsed() >= Duration::from_millis(350), "closed after {:?}", start.elapsed());
    assert!(matches!(events.last(), Some(Event::Closed { reason: CloseReason::Local, .. })));
    assert_eq!(TcpConfig::default().linger, Duration::from_millis(1500));
    assert_eq!(TcpConfig::default().retry, Duration::from_secs(2));
}

#[test]
fn send_errors() {
    let (mut host, addr) = host_on_loopback(1, quick());
    assert_eq!(host.send(p(1), b"x".to_vec()), Err(SendError::NoSuchPlayer), "nobody there yet");
    let _guest = dial(addr);
    connected(&mut host);
    assert_eq!(host.send(p(1), Vec::new()), Err(SendError::Empty));
    assert_eq!(host.send(p(1), vec![0; MAX_FRAME + 1]), Err(SendError::TooLarge(MAX_FRAME + 1)));
    assert_eq!(host.send(PlayerId::HOST, b"x".to_vec()), Err(SendError::NoSuchPlayer), "the host's own client is no peer");
    assert_eq!(host.send(p(2), b"x".to_vec()), Err(SendError::NoSuchPlayer));
    assert_eq!(host.send(PlayerId::ALL_CLIENTS, b"x".to_vec()), Err(SendError::NoSuchPlayer));
    assert!(host.send(p(1), vec![b'p'; MAX_FRAME]).is_ok(), "exactly the cap is a frame");
}

#[test]
fn full_counts_the_frames_that_may_be_refused_and_bulk_is_exempt() {
    let (mut host, addr) = host_on_loopback(1, TcpConfig { outbox_limit: 100, ..quick() });
    let mut guest = dial(addr);
    connected(&mut host);
    host.hold_writes(true);
    host.send(p(1), vec![b'P'; 60]).unwrap();
    host.send(p(1), vec![b'P'; 60]).unwrap();
    assert_eq!(host.send(p(1), vec![b'P'; 10]), Err(SendError::Full));
    assert_eq!(host.queued(p(1)), 120, "the refused frame was not queued");
    // The save stream is never refused, however much is queued, and counts in `queued`.
    let mut chunk = BnxKind::SaveChunk.tag().to_vec();
    chunk.resize(5000, 0);
    host.send(p(1), chunk.clone()).unwrap();
    host.send(p(1), chunk.clone()).unwrap();
    assert_eq!(host.queued(p(1)), 120 + 10_000);
    assert_eq!(host.send(p(1), vec![b'P'; 10]), Err(SendError::Full), "bulk bytes do not make room");
    host.hold_writes(false);
    for want in [vec![b'P'; 60], vec![b'P'; 60], chunk.clone(), chunk] {
        assert_eq!(take(&mut guest), Some(want));
    }
    wait_for(|| host.queued(p(1)) == 0);
    host.send(p(1), vec![b'P'; 10]).unwrap();
}

#[test]
fn a_frame_that_replaces_a_queued_one_is_not_refused_for_room_it_makes() {
    // Each move is 9 bytes: a limit of 18 is reached by two creatures' moves.
    let (mut host, addr) = host_on_loopback(1, TcpConfig { outbox_limit: 18, ..quick() });
    let mut guest = dial(addr);
    connected(&mut host);
    host.hold_writes(true);
    host.send(p(1), mv(7, 0)).unwrap();
    host.send(p(1), mv(8, 0)).unwrap();
    assert_eq!(host.queued(p(1)), 18);
    // At the limit: a third creature is refused, but creature 7's newer move replaces its older.
    assert_eq!(host.send(p(1), mv(9, 0)), Err(SendError::Full));
    host.send(p(1), mv(7, 1)).unwrap();
    assert_eq!(host.queued(p(1)), 18);
    assert_eq!(host.stats(p(1)).unwrap().coalesced, 1);
    assert_eq!(host.send(p(1), mv(9, 0)), Err(SendError::Full), "still full");
    // A refusal leaves what was queued alone (the older move stays, nothing was dropped for it).
    assert_eq!(host.send(p(1), vec![b'P'; 30]), Err(SendError::Full));
    assert_eq!(host.stats(p(1)).unwrap().coalesced, 1);
    host.hold_writes(false);
    assert_eq!(take(&mut guest), Some(mv(8, 0)));
    assert_eq!(take(&mut guest), Some(mv(7, 1)));
}

#[test]
fn a_tap_given_to_the_guest_sees_the_hosts_first_frame() {
    // The host writes the moment it accepts; the guest's reader may be reading before `guest`
    // returns. A tap set after that (`set_tap`) could miss the frame; one passed in cannot.
    for round in 0..20 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            put(&mut s, b"BNXH\x01verdict");
            s.set_read_timeout(Some(WAIT)).unwrap();
            let _ = take(&mut s); // keeps the socket open until the guest has read
        });
        let seen = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let for_tap = seen.clone();
        let tap: Tap = Box::new(move |_, frame| {
            for_tap.lock().unwrap().push(frame.to_vec());
            frame.starts_with(b"BNXH")
        });
        let mut guest = TcpTransport::guest(addr.to_string(), Box::new(|| vec![BnxKind::RequestGame.tag().to_vec()]), Some(tap), quick()).unwrap();
        wait_for(|| !seen.lock().unwrap().is_empty());
        assert_eq!(seen.lock().unwrap()[0], b"BNXH\x01verdict".to_vec(), "round {round}");
        let events = poll_until(&mut guest, |e| !e.is_empty());
        assert!(frames_of(&events).is_empty(), "the tap consumed it, round {round}: {events:?}");
        drop(guest);
        writer.join().unwrap();
    }
}

#[test]
fn the_tap_runs_on_the_reader_thread_and_consumes() {
    let (mut host, addr) = host_on_loopback(1, quick());
    let seen = Arc::new(Mutex::new(Vec::<(u32, Vec<u8>, thread::ThreadId)>::new()));
    let for_tap = seen.clone();
    host.set_tap(Box::new(move |player, frame| {
        for_tap.lock().unwrap().push((player.0, frame.to_vec(), thread::current().id()));
        frame.starts_with(b"BNXH")
    }));
    let mut guest = dial(addr);
    connected(&mut host);
    put(&mut guest, b"BNXH\x01");
    put(&mut guest, b"p\x01\x00");
    put(&mut guest, b"BNXH\x01again");
    put(&mut guest, b"p\x02\x00");
    let events = poll_until(&mut host, |e| frames_of(e).len() == 2);
    assert_eq!(frames_of(&events), vec![b"p\x01\x00".to_vec(), b"p\x02\x00".to_vec()]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().map(|s| s.1.clone()).collect::<Vec<_>>().len(), 4, "the tap saw every frame, in order");
    assert_eq!(seen[0].1, b"BNXH\x01".to_vec());
    assert_eq!(seen[3].1, b"p\x02\x00".to_vec());
    assert!(seen.iter().all(|s| s.0 == 1 && s.2 != thread::current().id()));
    // Consumed frames still count as what the link carried.
    assert_eq!(host.stats(p(1)).unwrap().frames_in, 4);
}

#[test]
fn a_guest_retries_then_greets_before_anything_else() {
    // The case frees a port and takes it back after the guest has failed to reach it; if another
    // process takes the port in between, it is run again on a new one, and it must complete once.
    for _ in 0..20 {
        if guest_retries_then_greets() {
            return;
        }
    }
    panic!("twenty freed ports were taken before the retry could be completed");
}

/// False when the freed port was taken meanwhile (nothing was checked after the retry notes).
fn guest_retries_then_greets() -> bool {
    // A port nobody listens on yet.
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    drop(probe);
    let notes = Arc::new(Mutex::new(Vec::<String>::new()));
    let log: Log = {
        let notes = notes.clone();
        Arc::new(move |s: &str| notes.lock().unwrap().push(s.to_string()))
    };
    let greeting: Greeting = Box::new(|| vec![b"BNXH\x01hello".to_vec(), Vec::new(), BnxKind::RequestGame.tag().to_vec()]);
    let mut guest = TcpTransport::guest(addr.to_string(), greeting, None, TcpConfig { log: Some(log), ..quick() }).unwrap();
    wait_for(|| notes.lock().unwrap().len() >= 2);
    assert!(notes.lock().unwrap()[0].starts_with(&format!("can't reach the host at {addr} (")));
    assert!(notes.lock().unwrap()[0].ends_with("); retrying"));
    assert_eq!(guest.connections(), 0);
    assert_eq!(guest.players(), Vec::<PlayerId>::new());
    assert_eq!(guest.send(PlayerId::HOST, b"x".to_vec()), Err(SendError::NoSuchPlayer), "not connected yet");

    let Ok(listener) = TcpListener::bind(addr) else {
        return false;
    };
    let (mut host, _) = listener.accept().unwrap();
    host.set_read_timeout(Some(WAIT)).unwrap();
    wait_for(|| guest.connections() == 1);
    guest.send(PlayerId::HOST, b"p\x01\x00".to_vec()).unwrap();
    assert_eq!(take(&mut host), Some(b"BNXH\x01hello".to_vec()));
    assert_eq!(take(&mut host), Some(b"BNXR".to_vec()));
    assert_eq!(take(&mut host), Some(b"p\x01\x00".to_vec()));
    let events = poll_until(&mut guest, |e| !e.is_empty());
    assert_eq!(events, vec![Event::Connected { player: PlayerId::HOST, peer: addr.to_string() }]);
    assert_eq!(guest.players(), vec![PlayerId::HOST]);

    put(&mut host, b"P\x01");
    let events = poll_until(&mut guest, |e| !e.is_empty());
    assert_eq!(events, vec![Event::Frame { player: PlayerId::HOST, frame: b"P\x01".to_vec() }]);
    drop(host);
    let events = poll_until(&mut guest, |e| !e.is_empty());
    assert!(matches!(&events[0], Event::Closed { player, reason: CloseReason::Remote, .. } if *player == PlayerId::HOST));
    // A guest that lost its host does not reconnect (net.rs did not either), but remembers it did.
    assert_eq!(guest.connections(), 1);
    assert_eq!(guest.players(), Vec::<PlayerId>::new());
    true
}

#[test]
fn two_transports_talk() {
    let (mut host, addr) = host_on_loopback(2, quick());
    let mut guest = TcpTransport::guest(addr.to_string(), Box::new(|| vec![BnxKind::RequestGame.tag().to_vec()]), None, quick()).unwrap();
    let events = poll_until(&mut host, |e| e.len() >= 2);
    assert!(matches!(&events[0], Event::Connected { player, .. } if *player == p(1)));
    assert_eq!(events[1], Event::Frame { player: p(1), frame: b"BNXR".to_vec() });
    // The host answers; the guest's moves are superseded while the writer is held.
    host.send(p(1), b"BNCRAC".to_vec()).unwrap();
    guest.hold_writes(true);
    for n in 0..5 {
        guest.send(PlayerId::HOST, mv(7, n)).unwrap();
    }
    guest.hold_writes(false);
    let events = poll_until(&mut host, |e| frames_of(e).iter().any(|f| f.starts_with(b"BNXP")));
    assert_eq!(frames_of(&events).last(), Some(&mv(7, 4)));
    let events = poll_until(&mut guest, |e| frames_of(e).len() == 1);
    assert!(matches!(&events[0], Event::Connected { .. }));
    assert_eq!(frames_of(&events), vec![b"BNCRAC".to_vec()]);
    // Either side can end it.
    guest.close(PlayerId::HOST);
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(matches!(events.last(), Some(Event::Closed { reason: CloseReason::Remote, .. })));
}

#[test]
fn dropping_the_transport_ends_its_connections() {
    let (host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    wait_for(|| host.players() == vec![p(1)]);
    drop(host);
    assert_eq!(take(&mut guest), None);
}

#[test]
fn coop_prcm_and_prcr_frames_coalesce_and_zero_length_frame_closes_link() {
    let (mut host, addr) = host_on_loopback(1, quick());
    let mut guest = dial(addr);
    connected(&mut host);
    host.hold_writes(true);
    let r1 = b"PRCR\x01\0\0\0".to_vec();
    let r2 = b"PRCR\x02\0\0\0".to_vec();
    let m1 = b"PRCM\x01\0\0\0".to_vec();
    let m2 = b"PRCM\x02\0\0\0".to_vec();
    let other = b"PRCNhello".to_vec();
    host.send(p(1), r1).unwrap();
    host.send(p(1), other.clone()).unwrap();
    host.send(p(1), m1).unwrap();
    host.send(p(1), r2.clone()).unwrap();
    host.send(p(1), m2.clone()).unwrap();
    assert_eq!(host.stats(p(1)).unwrap().coalesced, 2);
    host.hold_writes(false);
    assert_eq!(take(&mut guest), Some(other));
    assert_eq!(take(&mut guest), Some(r2));
    assert_eq!(take(&mut guest), Some(m2));
    // Sending a 0-byte frame header closes the link with a protocol error.
    guest.write_all(&0u32.to_le_bytes()).unwrap();
    let events = poll_until(&mut host, |e| e.iter().any(|e| matches!(e, Event::Closed { .. })));
    assert!(matches!(events.last(), Some(Event::Closed { reason: CloseReason::Error(msg), .. }) if msg == "a 0-byte frame"), "{events:?}");
}
