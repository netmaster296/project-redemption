use super::*;
use crate::bnx::BnxKind;
use crate::owner::{Call, Outbound, Outbox, Owner, RecordingOwner};
use std::sync::{Arc, Mutex};

fn p(n: u32) -> PlayerId {
    PlayerId(n)
}

fn poll(t: &mut MemoryTransport) -> Vec<Event> {
    let mut v = Vec::new();
    t.poll(&mut v);
    v
}

fn frames(events: &[Event]) -> Vec<(u32, Vec<u8>)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Frame { player, frame } => Some((player.0, frame.clone())),
            _ => None,
        })
        .collect()
}

fn mv(id: u8, n: u8) -> Vec<u8> {
    let mut f = BnxKind::Move.tag().to_vec();
    f.extend_from_slice(&[id, 0, 0, 0, n]);
    f
}

#[test]
fn join_leave_rejoin_in_order() {
    let net = MemoryNet::new(2);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    let mut b = net.connect("b").unwrap();
    assert_eq!(net.connect("c").unwrap_err(), Full);

    let e = poll(&mut host);
    assert_eq!(
        e,
        vec![Event::Connected { player: p(1), peer: "a".into() }, Event::Connected { player: p(2), peer: "b".into() }]
    );
    assert_eq!(host.players(), vec![p(1), p(2)]);
    assert_eq!(poll(&mut a), vec![Event::Connected { player: PlayerId::HOST, peer: "memory-host".into() }]);
    assert_eq!(a.players(), vec![PlayerId::HOST]);
    poll(&mut b);

    // a leaves. Its number is held until the host's poll returns the Closed.
    a.close(PlayerId::HOST);
    assert_eq!(host.players(), vec![p(1), p(2)].into_iter().filter(|x| x.0 == 2).collect::<Vec<_>>());
    assert_eq!(net.held(), vec![p(1), p(2)]);
    assert_eq!(net.connect("c").unwrap_err(), Full);
    let e = poll(&mut host);
    assert!(matches!(e.as_slice(), [Event::Closed { player, reason: CloseReason::Remote, .. }] if *player == p(1)));
    assert!(matches!(poll(&mut a).as_slice(), [Event::Closed { reason: CloseReason::Local, .. }]));
    assert_eq!(net.held(), vec![p(2)]);

    // The next guest takes the lowest free number, 1, and the host sees connect after close.
    let mut c = net.connect("c").unwrap();
    assert_eq!(poll(&mut host), vec![Event::Connected { player: p(1), peer: "c".into() }]);
    assert_eq!(host.players(), vec![p(2), p(1)]);
    // The old guest's transport cannot reach the new link.
    assert_eq!(a.send(PlayerId::HOST, b"x".to_vec()), Err(SendError::NoSuchPlayer));
    c.send(PlayerId::HOST, b"BNXR".to_vec()).unwrap();
    assert_eq!(frames(&poll(&mut host)), vec![(1, b"BNXR".to_vec())]);
}

#[test]
fn a_number_is_not_reused_before_its_closed_is_polled_even_with_a_free_higher_one() {
    let net = MemoryNet::new(3);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    let _b = net.connect("b").unwrap();
    poll(&mut host);
    a.close(PlayerId::HOST);
    // 1 is held, 2 is held, 3 is free.
    let c = net.connect("c").unwrap();
    let e = poll(&mut host);
    assert_eq!(e.len(), 2);
    assert!(matches!(&e[0], Event::Closed { player, .. } if *player == p(1)));
    assert!(matches!(&e[1], Event::Connected { player, .. } if *player == p(3)));
    drop(c);
}

#[test]
fn per_player_order_and_arrival_order_across_players() {
    let net = MemoryNet::new(2);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    let mut b = net.connect("b").unwrap();
    poll(&mut host);
    a.send(PlayerId::HOST, b"a1".to_vec()).unwrap();
    b.send(PlayerId::HOST, b"b1".to_vec()).unwrap();
    a.send(PlayerId::HOST, b"a2".to_vec()).unwrap();
    assert_eq!(a.queued(PlayerId::HOST), 4);
    assert_eq!(frames(&poll(&mut host)), vec![(1, b"a1".to_vec()), (2, b"b1".to_vec()), (1, b"a2".to_vec())]);
    assert_eq!(a.queued(PlayerId::HOST), 0);
    host.send(p(2), b"h1".to_vec()).unwrap();
    host.send(p(2), b"h2".to_vec()).unwrap();
    host.send(p(1), b"h3".to_vec()).unwrap();
    assert_eq!(frames(&poll(&mut b)), vec![(0, b"h1".to_vec()), (0, b"h2".to_vec())]);
    assert_eq!(frames(&poll(&mut a)).len(), 1);
}

#[test]
fn what_is_queued_before_close_is_delivered_first() {
    let net = MemoryNet::new(1);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    poll(&mut a);
    host.send(p(1), b"BNXH\x02refused".to_vec()).unwrap();
    host.close(p(1));
    assert_eq!(host.send(p(1), b"late".to_vec()), Err(SendError::NoSuchPlayer));
    assert!(host.players().is_empty());
    let e = poll(&mut a);
    assert_eq!(e.len(), 2);
    assert_eq!(e[0], Event::Frame { player: PlayerId::HOST, frame: b"BNXH\x02refused".to_vec() });
    assert!(matches!(&e[1], Event::Closed { reason: CloseReason::Remote, stats, .. } if stats.frames_in == 1));
    let e = poll(&mut host);
    assert!(matches!(e.as_slice(), [Event::Closed { reason: CloseReason::Local, stats, .. }] if stats.frames_out == 1 && stats.bytes_out == 12));
    assert_eq!(host.stats(p(1)), None);
    // The number is free again.
    assert!(net.connect("again").is_ok());
}

#[test]
fn send_refuses_what_it_must() {
    let net = MemoryNet::new(1);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    assert_eq!(a.send(PlayerId::HOST, Vec::new()), Err(SendError::Empty));
    assert_eq!(a.send(PlayerId::HOST, vec![b'x'; MAX_FRAME + 1]), Err(SendError::TooLarge(MAX_FRAME + 1)));
    assert_eq!(a.send(p(1), b"x".to_vec()), Err(SendError::NoSuchPlayer));
    assert_eq!(host.send(p(2), b"x".to_vec()), Err(SendError::NoSuchPlayer));
    assert_eq!(host.send(PlayerId::HOST, b"x".to_vec()), Err(SendError::NoSuchPlayer));
    assert!(a.send(PlayerId::HOST, vec![b'x'; MAX_FRAME]).is_ok());
}

#[test]
fn latest_wins_keeps_the_newer_frames_own_place() {
    let net = MemoryNet::new(1);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    let subareas = b"BNXS\x01\0\0\0".to_vec();
    for f in [mv(1, 0), subareas.clone(), mv(1, 1), mv(2, 0), mv(1, 2)] {
        a.send(PlayerId::HOST, f).unwrap();
    }
    assert_eq!(a.stats(PlayerId::HOST).unwrap().coalesced, 2);
    let got: Vec<Vec<u8>> = frames(&poll(&mut host)).into_iter().map(|f| f.1).collect();
    assert_eq!(got, vec![subareas, mv(2, 0), mv(1, 2)]);
}

#[test]
fn back_pressure_and_bulk() {
    let net = MemoryNet::with_limit(1, 100);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    poll(&mut a);
    let chunk = {
        let mut f = BnxKind::SaveChunk.tag().to_vec();
        f.extend_from_slice(&[0; 1000]);
        f
    };
    // Bulk is never Full and never counts against the limit, but shows in queued.
    for _ in 0..3 {
        host.send(p(1), chunk.clone()).unwrap();
    }
    assert_eq!(host.queued(p(1)), 3 * 1004);
    host.send(p(1), vec![b'x'; 99]).unwrap();
    host.send(p(1), vec![b'x'; 10]).unwrap(); // 99 < 100: still room
    assert_eq!(host.send(p(1), b"y".to_vec()), Err(SendError::Full));
    // Order is kept across the kinds.
    let got = frames(&poll(&mut a));
    assert_eq!(got.len(), 5);
    assert!(got[0].1.starts_with(b"BNXF") && got[2].1.starts_with(b"BNXF") && got[3].1.len() == 99);
    assert_eq!(host.queued(p(1)), 0);
    host.send(p(1), b"y".to_vec()).unwrap();
}

#[test]
fn stall_holds_frames_and_cut_ends_both_sides() {
    let net = MemoryNet::new(2);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    let mut b = net.connect("b").unwrap();
    poll(&mut host);
    poll(&mut a);
    poll(&mut b);
    net.stall(p(1), true);
    host.send(p(1), b"one".to_vec()).unwrap();
    host.send(p(2), b"two".to_vec()).unwrap();
    assert!(frames(&poll(&mut a)).is_empty());
    assert_eq!(host.queued(p(1)), 3);
    assert_eq!(frames(&poll(&mut b)), vec![(0, b"two".to_vec())]);
    // The stalled guest still sends.
    a.send(PlayerId::HOST, b"up".to_vec()).unwrap();
    assert_eq!(frames(&poll(&mut host)).len(), 1);
    net.stall(p(1), false);
    assert_eq!(frames(&poll(&mut a)), vec![(0, b"one".to_vec())]);

    net.cut(p(2), CloseReason::Error("reset".into()));
    let e = poll(&mut host);
    assert!(matches!(e.as_slice(), [Event::Closed { player, reason: CloseReason::Error(m), .. }] if *player == p(2) && m == "reset"));
    assert!(matches!(poll(&mut b).as_slice(), [Event::Closed { reason: CloseReason::Error(_), .. }]));
    assert_eq!(host.players(), vec![p(1)]);
}

#[test]
fn the_tap_sees_every_frame_and_can_consume() {
    let net = MemoryNet::new(1);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    poll(&mut a);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    a.set_tap(Box::new(move |player, frame| {
        log.lock().unwrap().push((player, frame.to_vec()));
        frame.starts_with(b"BNXD")
    }));
    host.send(p(1), b"BNXF1".to_vec()).unwrap();
    host.send(p(1), b"BNXD".to_vec()).unwrap();
    host.send(p(1), b"P\x01".to_vec()).unwrap();
    let got = frames(&poll(&mut a));
    assert_eq!(got, vec![(0, b"BNXF1".to_vec()), (0, b"P\x01".to_vec())]);
    assert_eq!(seen.lock().unwrap().len(), 3);
    // Counted as read, consumed or not.
    assert_eq!(a.stats(PlayerId::HOST).unwrap().frames_in, 3);
}

#[test]
fn stats_count_what_was_delivered() {
    let net = MemoryNet::new(1);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    poll(&mut host);
    host.send(p(1), b"abc".to_vec()).unwrap();
    host.send(p(1), b"de".to_vec()).unwrap();
    assert_eq!(host.stats(p(1)).unwrap().frames_out, 0);
    poll(&mut a);
    let h = host.stats(p(1)).unwrap();
    let g = a.stats(PlayerId::HOST).unwrap();
    assert_eq!((h.frames_out, h.bytes_out, h.batches_out), (2, 5, 1));
    assert_eq!((g.frames_in, g.bytes_in), (2, 5));
}

#[test]
fn an_owner_answers_through_the_outbox() {
    let net = MemoryNet::new(2);
    let mut host = net.host();
    let mut a = net.connect("a").unwrap();
    let mut b = net.connect("b").unwrap();
    poll(&mut host);
    a.send(PlayerId::HOST, b"p\x01\x00".to_vec()).unwrap();
    let joined = [p(1), p(2)];
    let mut owner = RecordingOwner { reply: Some(b"P\x04".to_vec()), ..RecordingOwner::default() };
    for e in poll(&mut host) {
        if let Event::Frame { player, frame } = e {
            // The owner and the transport are separate borrows, as the router's call is.
            owner.handle_message(&mut Outbox::new(&mut host, &joined), player, &frame, 0);
        }
    }
    assert_eq!(owner.calls, vec![Call::HandleMessage { player: p(1), frame: b"p\x01\x00".to_vec(), flags: 0 }]);
    assert_eq!(frames(&poll(&mut a)), vec![(0, b"P\x04".to_vec())]);
    assert!(poll(&mut b).iter().all(|e| !matches!(e, Event::Frame { .. })));
    // ALL_CLIENTS expands to the joined guests only.
    let mut out = Outbox::new(&mut host, &joined[..1]);
    out.send(PlayerId::ALL_CLIENTS, b"P\x05".to_vec()).unwrap();
    assert_eq!(out.send(PlayerId::SERVER, b"P\x05".to_vec()), Err(SendError::NoSuchPlayer));
    out.close(p(1));
    assert_eq!(frames(&poll(&mut a)), vec![(0, b"P\x05".to_vec())]);
    assert!(frames(&poll(&mut b)).is_empty());
}
