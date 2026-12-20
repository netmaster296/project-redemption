use std::collections::HashMap;

use super::*;

#[derive(Default)]
struct Formations {
    anchors: HashMap<u32, Anchor>,
    cells: HashMap<(i32, String), i32>,
    asked: Vec<String>,
    calls: Vec<FormationCall>,
}

impl FormationWorld for Formations {
    fn anchor(&mut self, id: u32) -> Option<Anchor> {
        self.asked.push(format!("anchor {id:#x}"));
        self.anchors.get(&id).copied()
    }
    fn formation_int(&mut self, row: i32, column: &str) -> Option<i32> {
        self.asked.push(format!("{row} {column}"));
        self.cells.get(&(row, column.to_string())).copied()
    }
    fn call(&mut self, call: FormationCall) {
        self.calls.push(call);
    }
}

fn bits(v: Vec3) -> [u32; 3] {
    v.map(f32::to_bits)
}

#[test]
fn set_formation_reads_angle_then_distance_and_moves_then_faces() {
    let mut w = Formations::default();
    w.anchors.insert(7, Anchor { area: 0x99, position: [-3.5, 7.25, 1.0], orientation: [0.6, -0.8, 0.0] });
    w.cells.insert((2, "ANGLE_1".into()), -135);
    w.cells.insert((2, "DISTANCE_1".into()), 3);
    set_formation(&mut w, 7, 2, 1);
    assert_eq!(w.asked, ["anchor 0x7", "2 ANGLE_1", "2 DISTANCE_1"]);
    let [FormationCall::MoveToPoint { point, area }, FormationCall::FacePoint(face)] = w.calls[..] else { panic!("{:?}", w.calls) };
    assert_eq!(area, 0x99);
    assert_eq!(bits(point), [0xc044_d8df, 0x4123_8480, 0x3f80_0000]);
    assert_eq!(bits(face), [0xc01e_7278, 0x4116_b7b3, 0x3f80_0000]);
}

#[test]
fn set_formation_turns_by_the_anchors_yaw() {
    // Facing +y (Yaw 0): ANGLE 90 puts DISTANCE 2 at +y; ANGLE 0 at +x.
    let a = Anchor { area: 1, position: [10.0, 20.0, 0.0], orientation: [0.0, 1.0, 0.0] };
    assert_eq!(formation_spot(&a, 90, 2), [10.0, 22.0, 0.0]);
    let a = Anchor { area: 1, position: [1.0, 2.0, 3.0], orientation: [0.0, 1.0, 0.0] };
    assert_eq!(formation_spot(&a, 0, 4), [5.0, 2.0, 3.0]);
}

#[test]
fn set_formation_needs_the_anchor_and_both_cells() {
    let mut w = Formations::default();
    set_formation(&mut w, 7, 0, 0);
    assert_eq!(w.asked, ["anchor 0x7"]);
    w.anchors.insert(7, Anchor { area: 1, position: [0.0; 3], orientation: [0.0, 1.0, 0.0] });
    w.asked.clear();
    set_formation(&mut w, 7, 0, 3);
    assert_eq!(w.asked, ["anchor 0x7", "0 ANGLE_3"]);
    w.cells.insert((0, "ANGLE_3".into()), 10);
    w.asked.clear();
    set_formation(&mut w, 7, 0, 3);
    assert_eq!(w.asked, ["anchor 0x7", "0 ANGLE_3", "0 DISTANCE_3"]);
    assert!(w.calls.is_empty());
}

// --- the invitations ---

#[derive(Default)]
struct Invites {
    now: (u32, u32),
    creatures: HashMap<u32, Invitations>,
    factions: Vec<u32>,
    log: Vec<String>,
}

impl InviteWorld for Invites {
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        let (a, b) = (a.0 as u64 * 86_400_000 + a.1 as u64, b.0 as u64 * 86_400_000 + b.1 as u64);
        (a >= b).then(|| (((a - b) / 86_400_000) as u32, ((a - b) % 86_400_000) as u32))
    }
    fn creature(&mut self, id: u32) -> Option<&mut Invitations> {
        self.creatures.get_mut(&id)
    }
    fn has_faction(&mut self, creature: u32) -> bool {
        self.factions.contains(&creature)
    }
    fn add_to_faction_of(&mut self, of: u32, id: u32) {
        self.log.push(format!("join {of:#x} {id:#x}"));
    }
    fn feedback(&mut self, to: u32, message: u16, object: u32) {
        self.log.push(format!("feedback {to:#x} {message:#x} {object:#x}"));
    }
}

const A: u32 = 0x10;
const B: u32 = 0x11;

fn two() -> Invites {
    let mut w = Invites { now: (1, 1000), ..Invites::default() };
    w.creatures.insert(A, Invitations::default());
    w.creatures.insert(B, Invitations::default());
    w
}

#[test]
fn offers_are_appended_with_the_time_and_counted() {
    let mut w = two();
    assert_eq!(offered_count(&w.creatures[&A]), 0);
    add_offered(&mut w, A, B);
    w.now = (1, 2000);
    add_offered(&mut w, A, 0x12);
    add_ignored(&mut w, A, 0x13);
    let a = &w.creatures[&A];
    assert_eq!(a.offered.as_deref(), Some(&[Invitation { id: B, day: 1, ms: 1000 }, Invitation { id: 0x12, day: 1, ms: 2000 }][..]));
    assert_eq!(a.ignored.as_deref(), Some(&[Invitation { id: 0x13, day: 1, ms: 2000 }][..]));
    assert_eq!(offered_count(a), 2);
}

#[test]
fn a_recent_offer_answers_and_a_stale_one_is_deleted() {
    let mut w = two();
    add_offered(&mut w, A, B);
    w.now = (1, 31_000);
    // Exactly 30000 ms: `cmp 0x7530; ja` keeps it.
    assert_eq!(offered_recently(&mut w, A, B), Ok(1));
    w.now = (1, 31_001);
    assert_eq!(offered_recently(&mut w, A, B), Ok(0));
    assert_eq!(w.creatures[&A].offered.as_deref(), Some(&[][..]));
    // The ignored list keeps 60 s.
    add_ignored(&mut w, A, B);
    w.now = (1, 91_001);
    assert_eq!(ignored_recently(&mut w, A, B), Ok(1));
    w.now = (1, 91_002);
    assert_eq!(ignored_recently(&mut w, A, B), Ok(0));
    // Only the day difference matters for nothing: the low dword (ms) is compared.
    let mut w = two();
    add_offered(&mut w, A, B);
    w.now = (2, 1000);
    assert_eq!(offered_recently(&mut w, A, B), Ok(1), "a whole day later: 0 ms (the day is not compared)");
}

#[test]
fn removing_offers_takes_every_entry_for_the_id() {
    let mut w = two();
    for id in [B, 0x12, B] {
        add_offered(&mut w, A, id);
    }
    remove_offered(&mut w, A, B);
    assert_eq!(w.creatures[&A].offered.as_ref().map(|l| l.iter().map(|e| e.id).collect::<Vec<_>>()), Some(vec![0x12]));
}

#[test]
fn replying_needs_the_inviter_a_fresh_offer_and_the_same_from() {
    // B invited A: B's offered list has A, A's is B.
    let mut w = two();
    add_offered(&mut w, B, A);
    w.creatures.get_mut(&A).unwrap().from = B;
    w.creatures.get_mut(&A).unwrap().pending = 5;
    w.factions = vec![B];
    w.now = (1, 5000);
    assert_eq!(reply_to_invitation(&mut w, A, 0, B), Ok(true));
    assert_eq!(w.log, ["join 0x11 0x10"]);
    let a = &w.creatures[&A];
    assert_eq!((a.from, a.pending, a.pending_time), (INVALID, 0, (1, 5000)));
    assert_eq!(w.creatures[&B].offered.as_deref(), Some(&[][..]));
    // Answer 0 with no faction: not done, nothing cleared.
    let mut w = two();
    add_offered(&mut w, B, A);
    w.creatures.get_mut(&A).unwrap().from = B;
    assert_eq!(reply_to_invitation(&mut w, A, 0, B), Ok(false));
    assert_eq!(w.creatures[&A].from, B);
    // Answer 2: A ignores B.
    assert_eq!(reply_to_invitation(&mut w, A, 2, B), Ok(true));
    assert_eq!(w.creatures[&A].ignored.as_ref().map(|l| l[0].id), Some(B));
    // No inviter, a stale offer, another, an unknown answer: false.
    let mut w = two();
    assert_eq!(reply_to_invitation(&mut w, A, 1, 0x99), Ok(false));
    add_offered(&mut w, B, A);
    assert_eq!(reply_to_invitation(&mut w, A, 1, B), Ok(false), "is OBJECT_INVALID");
    w.creatures.get_mut(&A).unwrap().from = B;
    assert_eq!(reply_to_invitation(&mut w, A, 3, B), Ok(false));
    w.now = (1, 40_000);
    assert_eq!(reply_to_invitation(&mut w, A, 1, B), Ok(false));
}

#[test]
fn cleaning_expires_offers_ignores_and_the_pending_flag() {
    let mut w = two();
    w.creatures.insert(0x12, Invitations::default());
    // A offered B at 1000 and 0x12 at 20000; ignored 0x13 at 1000.
    add_offered(&mut w, A, B);
    w.now = (1, 20_000);
    add_offered(&mut w, A, 0x12);
    w.now = (1, 1000);
    add_ignored(&mut w, A, 0x13);
    w.creatures.get_mut(&A).unwrap().pending = 7;
    w.creatures.get_mut(&A).unwrap().pending_time = (1, 1000);
    w.creatures.get_mut(&B).unwrap().pending = 9;
    w.now = (1, 31_001);
    clean_invitation_lists(&mut w, A).unwrap();
    // B's offer (30001 ms) expired: B's cleared, B told (0x2b about A); 0x12's kept; the
    // ignore (30001 ms) kept; A's own cleared.
    assert_eq!(w.log, ["feedback 0x11 0x2b 0x10"]);
    assert_eq!(w.creatures[&B].pending, 0);
    assert_eq!(w.creatures[&A].offered.as_ref().map(|l| l.iter().map(|e| e.id).collect::<Vec<_>>()), Some(vec![0x12]));
    assert_eq!(w.creatures[&A].ignored.as_ref().map(Vec::len), Some(1));
    assert_eq!((w.creatures[&A].pending, w.creatures[&A].pending_time), (0, (1, 31_001)));
    // 60001 ms: the ignore goes.
    w.now = (1, 61_001);
    clean_invitation_lists(&mut w, A).unwrap();
    assert_eq!(w.creatures[&A].ignored.as_ref().map(Vec::len), Some(0));
    // An expired offer to a creature gone: the game sends to null (Left), after the deletion.
    let mut w = two();
    add_offered(&mut w, A, 0x77);
    w.now = (2, 0);
    assert!(clean_invitation_lists(&mut w, A).is_err());
    // Nothing set 30 s ago: just the pending clock (the heartbeat's usual effect).
    let mut w = two();
    w.now = (1, 30_000);
    clean_invitation_lists(&mut w, A).unwrap();
    assert_eq!(w.creatures[&A].pending_time, (0, 0), "(1, 30000) - (0, 0) is 30000 ms in the low dword: kept");
    w.now = (1, 30_001);
    clean_invitation_lists(&mut w, A).unwrap();
    assert_eq!(w.creatures[&A].pending_time, (1, 30_001));
}

#[test]
fn get_faction_reads_the_stats_faction_id() {
    assert_eq!(faction_of(5, |id| (id == 5).then_some("five")), Some("five"));
}
