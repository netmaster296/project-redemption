use std::collections::BTreeMap;

use crate::client_party::{self as cp, ClientPartyEnv, Handle, PartyImage, layout};
use crate::follow_data::{self as fdata, Statics};
use crate::selection::{self as sel, Entry, Leader, SelectionEnv};
use crate::{Answer, Left, Vec3};

/// The leader's client creature (slot 0 of the party) and server creature.
const LEADER_CLIENT: u32 = 0x10;
const LEADER: Handle = 0x8010;
/// A spawned member's id is 0x100 + its NPC; its server creature handle the id + 0x8000, its client creature the id
/// when the member is in `clients`.
fn creature_of(id: u32) -> Handle {
    id + 0x8000
}

#[derive(Default)]
struct Fake {
    image: PartyImage,
    statics: Statics,
    calls: Vec<String>,
    /// TestDirectLine's answer.
    line: i32,
    /// Members that have a client creature.
    clients: Vec<u32>,
    /// ComputeSafeLocation's move.
    shift: Vec3,
    positions: BTreeMap<u32, Vec3>,
    shortcut: bool,
    /// The spawn fails to make a server creature.
    no_creature: bool,
}

impl Fake {
    fn new() -> Fake {
        let mut f = Fake { line: 1, shift: [0.25, 0.0, 0.0], shortcut: true, ..Fake::default() };
        f.image.0.fill(0xcd);
        cp::construct(&mut f);
        f.image.write(layout::slot(0, layout::ID), LEADER_CLIENT);
        f.image.write(layout::COUNT, 1);
        f.positions.insert(LEADER_CLIENT, [3.0, 4.0, 0.5]);
        f
    }
    fn set_v(&mut self, at: usize, v: Vec3) {
        for (i, c) in v.iter().enumerate() {
            self.image.write(at + 4 * i, c.to_bits());
        }
    }
    /// The trail point `index` at `p` with yaw `yaw`.
    fn point(&mut self, index: usize, p: Vec3, yaw: f32) {
        let at = layout::FOLLOW + index * 0x28;
        self.set_v(at, p);
        self.image.write(at + 0xc, yaw.to_bits());
    }
    /// Slot `slot`'s follow point, its trail index and its formation offset.
    fn follow(&mut self, slot: i32, point: Vec3, index: u32, offset: Vec3) {
        self.set_v(layout::slot(slot, layout::FOLLOW_POINT), point);
        self.image.write(layout::slot(slot, layout::FOLLOW_PATH), index);
        self.set_v(layout::slot(slot, layout::OFFSET), offset);
    }
    fn log(&mut self, s: String) {
        self.calls.push(s);
    }
}

fn v(p: Vec3) -> String {
    format!("({}, {}, {})", p[0], p[1], p[2])
}

impl ClientPartyEnv for Fake {
    fn party_read(&self, at: usize) -> u32 {
        self.image.read(at)
    }
    fn party_write(&mut self, at: usize, value: u32) {
        self.image.write(at, value)
    }
    fn statics(&mut self) -> &mut Statics {
        &mut self.statics
    }
    fn rotation_shortcut(&self) -> bool {
        self.shortcut
    }
    fn client_to_server(&mut self, id: u32) -> Answer<u32> {
        Ok(id)
    }
    fn server_to_client(&mut self, id: u32) -> Answer<u32> {
        Ok(id)
    }
    fn server_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok((!self.no_creature).then(|| creature_of(id)))
    }
    fn client_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok(self.positions.contains_key(&id).then_some(id))
    }
    fn walk_radius(&self, c: Handle) -> Answer<f32> {
        Ok(if c == LEADER { 9.0 } else { 0.4 })
    }
    fn walk_height(&self, _c: Handle) -> Answer<f32> {
        Ok(1.8)
    }
    fn creature_position(&self, _c: Handle) -> Answer<Vec3> {
        Err(Left)
    }
    fn has_action(&mut self, _c: Handle, _kind: u32) -> Answer<bool> {
        Err(Left)
    }
    fn client_position(&self, c: Handle) -> Answer<Vec3> {
        self.positions.get(&c).copied().ok_or(Left)
    }
    fn test_direct_line(&mut self, _id: u32, _from: Vec3, _to: Vec3, _radius: f32, _height: f32, _hit: Option<&mut u32>) -> Answer<i32> {
        Err(Left)
    }
    fn ranges_float(&mut self, _row: i32, _column: &str, _value: &mut f32) -> Answer<()> {
        Ok(())
    }
    fn follow_state(&mut self) -> Answer<i32> {
        Ok(0)
    }
}

impl SelectionEnv for Fake {
    fn recalculate_follow_point(&mut self) -> Answer<()> {
        self.log("RecaulateFollowPoint".into());
        Ok(())
    }
    fn spawn_npc(&mut self, npc: i32) -> Answer<u32> {
        self.log(format!("spawn_npc {npc}"));
        Ok(0x100 + npc as u32)
    }
    fn safe_location(&mut self, spot: Vec3, radius: f32, id: u32) -> Answer<Vec3> {
        self.log(format!("ComputeSafeLocation {} {radius} {id:#x}", v(spot)));
        Ok([spot[0] + self.shift[0], spot[1] + self.shift[1], spot[2] + self.shift[2]])
    }
    fn client_of(&mut self, member: Handle) -> Answer<Option<Handle>> {
        let id = member - 0x8000;
        Ok(self.clients.contains(&id).then_some(id))
    }
    fn area_direct_line(&mut self, walker: Handle, from: Vec3, to: Vec3, radius: f32, height: f32) -> Answer<i32> {
        self.log(format!("TestDirectLine {walker:#x} {} {} {radius} {height}", v(from), v(to)));
        Ok(self.line)
    }
    fn set_position(&mut self, member: Handle, at: Vec3) -> Answer<()> {
        self.log(format!("SetPosition {member:#x} {}", v(at)));
        Ok(())
    }
    fn set_orientation(&mut self, member: Handle, orientation: Vec3) -> Answer<()> {
        self.log(format!("SetOrientation {member:#x} {}", v(orientation)));
        Ok(())
    }
    fn add_party_member(&mut self, npc: i32, id: u32) -> Answer<()> {
        self.log(format!("add_party_member {npc} {id:#x}"));
        Ok(())
    }
    fn clear_all_actions(&mut self, member: Handle) -> Answer<()> {
        self.log(format!("ClearAllActions {member:#x}"));
        Ok(())
    }
    fn reset_way_points(&mut self, member: Handle) -> Answer<()> {
        self.log(format!("ResetWayPointData {member:#x}"));
        Ok(())
    }
    fn server_set_in_party(&mut self, member: Handle) -> Answer<()> {
        self.log(format!("SetInParty(1, 1) {member:#x}"));
        Ok(())
    }
    fn ai_update(&mut self, member: Handle) -> Answer<()> {
        self.log(format!("AIUpdate {member:#x}"));
        Ok(())
    }
    fn sees(&mut self, leader: Handle, id: u32) -> Answer<bool> {
        self.log(format!("GetVisibleListElement {leader:#x} {id:#x}"));
        Ok(id & 1 == 1)
    }
    fn add_to_visible_list(&mut self, leader: Handle, id: u32) -> Answer<()> {
        self.log(format!("AddToVisibleList {leader:#x} {id:#x}"));
        Ok(())
    }
    fn server_id(&self, member: Handle) -> Answer<u32> {
        Ok(member - 0x8000)
    }
    fn client_set_in_party(&mut self, client: Handle) -> Answer<()> {
        self.log(format!("CSWCCreature::SetInParty(1) {client:#x}"));
        Ok(())
    }
}

fn leader() -> Leader {
    Leader { creature: LEADER, position: [10.0, 20.0, 1.0], orientation: [0.0, 1.0, 0.0] }
}

/// : each component of the count's slot's follow point compared with 0.0; all three equal (-0.0
/// counts) takes, which reads slot k's offset, not the
/// count's.
#[test]
fn a_zero_follow_point_takes_the_formation_spot() {
    let mut f = Fake::new();
    f.follow(1, [0.0, -0.0, 0.0], 7, [9.0, 9.0, 9.0]);
    let l = leader();
    for k in [1, 2] {
        let t = sel::target(&f, l.position, l.orientation, k).unwrap();
        assert_eq!(t, sel::Target { slot: 1, spot: cp::selection_spot(&f, l.position, l.orientation, k), followed: false });
    }
    // Facing +y: offset k as it is, added to the position.
    let o = [0, 1, 2].map(|i| f32::from_bits(f.image.read(layout::slot(2, layout::OFFSET) + 4 * i)));
    assert_eq!(sel::target(&f, l.position, l.orientation, 2).unwrap().spot, [10.0 + o[0], 20.0 + o[1], 1.0 + o[2]]);
    // A NaN is not 0: the follow branch.
    f.follow(1, [0.0, 0.0, f32::NAN], 7, [1.0, 0.0, 0.0]);
    f.point(7, [0.0; 3], 0.0);
    assert!(sel::target(&f, l.position, l.orientation, 1).unwrap().followed);
}

/// : the follow-path index's trail point's yaw through DegToRad and Quaternion((0, 0, 1), angle)
/// the slot's offset turned by it and added to the follow point; the shortcut takes a w of exactly 1 (yaw 0) as no
/// turn; the count names the slot.
#[test]
fn a_follow_point_turns_the_slots_offset_by_the_trails_yaw() {
    let mut f = Fake::new();
    f.follow(1, [5.0, 6.0, 0.5], 12, [1.5, -0.7, 0.0]);
    f.point(12, [99.0, 99.0, 99.0], 90.0);
    let l = leader();
    let t = sel::target(&f, l.position, l.orientation, 1).unwrap();
    assert!(t.followed && t.slot == 1);
    // A quarter turn counter-clockwise: (1.5, -0.7) becomes (0.7, 1.5).
    assert!((t.spot[0] - 5.7).abs() < 1e-5 && (t.spot[1] - 7.5).abs() < 1e-5 && t.spot[2] == 0.5, "{:?}", t.spot);
    // The same sums the engine makes: turn(z_turn(90), offset) then operator*.
    let q = fdata::z_turn(90.0);
    assert_eq!(t.spot, fdata::add([5.0, 6.0, 0.5], fdata::turn(q, [1.5, -0.7, 0.0], true)));
    // Yaw 0: (1, 0, 0, 0), the shortcut: the offset added as it is, bit for bit.
    f.point(12, [99.0; 3], 0.0);
    assert_eq!(sel::target(&f, l.position, l.orientation, 1).unwrap().spot, [6.5, 5.3, 0.5]);
    // Count 2: slot 2's follow data.
    f.image.write(layout::slot(1, layout::ID), 0x11);
    f.image.write(layout::COUNT, 2);
    f.follow(2, [-4.0, 1.0, 0.0], 3, [2.0, 0.0, 0.0]);
    f.point(3, [0.0; 3], 180.0);
    let t = sel::target(&f, l.position, l.orientation, 1).unwrap();
    assert_eq!(t.slot, 2);
    assert!((t.spot[0] - -6.0).abs() < 1e-5 && (t.spot[1] - 1.0).abs() < 1e-5, "{:?}", t.spot);
}

/// : TestDirectLine from the safe spot to the client leader (GetCharacter(0)'s ) with the
/// member's radius and height; 1 and -3 keep the spot, any other answer goes to the trail point at the slot's index
/// and ComputeSafeLocation runs again.
#[test]
fn a_spot_the_leader_cannot_see_goes_to_the_trail_point() {
    for (answer, keep) in [(1, true), (-3, true), (0, false), (-1, false), (-2, false)] {
        let mut f = Fake::new();
        f.follow(1, [5.0, 6.0, 0.5], 12, [0.0; 3]);
        f.point(12, [7.0, 8.0, 0.0], 0.0);
        f.line = answer;
        let p = sel::place_member(&mut f, &leader(), 4, 1).unwrap();
        assert_eq!((p.line, p.fallback), (answer, !keep));
        let safe: Vec<&String> = f.calls.iter().filter(|c| c.starts_with("ComputeSafeLocation")).collect();
        assert_eq!(safe.len(), if keep { 1 } else { 2 });
        let line = f.calls.iter().find(|c| c.starts_with("TestDirectLine")).unwrap();
        assert_eq!(line, "TestDirectLine 0x8104 (5.25, 6, 0.5) (3, 4, 0.5) 0.4 1.8");
        if keep {
            assert_eq!(p.at, [5.25, 6.0, 0.5]);
        } else {
            assert_eq!(safe[1], &format!("ComputeSafeLocation (7, 8, 0) 5 {:#x}", 0x104));
            assert_eq!(p.at, [7.25, 8.0, 0.0]);
        }
    }
}

/// The loop's body in the game's order: the spawn, the safe spot, the line, SetPosition, SetOrientation (the
/// leader's), ClearAllActions, ResetWayPointData, SetInParty(1, 1), AIUpdate, the leader's visible
/// list (asked for the member's id, added to when it isn't there), and CSWCCreature::SetInParty(1) only for a
/// member with a client creature.
#[test]
fn the_member_is_placed_in_order() {
    let mut f = Fake::new();
    f.follow(1, [0.0; 3], 0, [1.0, 0.0, 0.0]);
    f.clients.push(0x102);
    let p = sel::place_member(&mut f, &leader(), 2, 1).unwrap();
    assert!(p.client && !p.target.followed);
    let names: Vec<&str> = f.calls.iter().map(|c| c.split(' ').next().unwrap()).collect();
    assert_eq!(names, ["spawn_npc", "ComputeSafeLocation", "TestDirectLine", "SetPosition", "SetOrientation", "add_party_member", "ClearAllActions", "ResetWayPointData", "SetInParty(1,", "AIUpdate", "GetVisibleListElement", "AddToVisibleList", "CSWCCreature::SetInParty(1)"]);
    assert!(f.calls.contains(&format!("SetOrientation {:#x} (0, 1, 0)", creature_of(0x102))));
    assert!(f.calls.contains(&format!("GetVisibleListElement {LEADER:#x} 0x102")));
    // An odd id is already seen (the fake's answer): no AddToVisibleList; no client creature: no client SetInParty.
    let mut f = Fake::new();
    f.follow(1, [0.0; 3], 0, [1.0, 0.0, 0.0]);
    let p = sel::place_member(&mut f, &leader(), 3, 1).unwrap();
    assert!(!p.client);
    assert!(!f.calls.iter().any(|c| c.starts_with("AddToVisibleList") || c.starts_with("CSWCCreature")), "{:?}", f.calls);
}

/// RecaulateFollowPoint first, then the entries in order: one not in the party and picked is placed with
/// k counting from 1, and gets flag 2; a member, or one not picked, is passed by.
#[test]
fn the_loop_counts_the_new_members_and_marks_them() {
    let mut f = Fake::new();
    f.follow(1, [0.0; 3], 0, [1.0, 0.0, 0.0]);
    let mut entries = [
        Entry { party_index: -1, selected: true, flags: 1 },
        Entry { party_index: 0, selected: true, flags: 1 },
        Entry { party_index: -1, selected: false, flags: 1 },
        Entry { party_index: -1, selected: true, flags: 4 },
    ];
    let placed = sel::place_new_members(&mut f, &mut entries, &leader()).unwrap();
    assert_eq!(f.calls[0], "RecaulateFollowPoint");
    assert_eq!(placed.iter().map(|p| p.npc).collect::<Vec<_>>(), [0, 3]);
    assert_eq!(entries.map(|e| e.flags), [3, 1, 1, 6]);
    // k 1 and 2: with each (the follow point is 0), so the spots differ by the two formation offsets.
    let l = leader();
    assert_eq!(placed[0].target.spot, cp::selection_spot(&f, l.position, l.orientation, 1));
    assert_eq!(placed[1].target.spot, cp::selection_spot(&f, l.position, l.orientation, 2));
}

/// the engine reads through the member's server creature and the client leader without testing them: Left.
#[test]
fn no_creature_or_no_leader_is_left() {
    let mut f = Fake::new();
    f.follow(1, [0.0; 3], 0, [1.0, 0.0, 0.0]);
    f.no_creature = true;
    assert_eq!(sel::place_member(&mut f, &leader(), 1, 1), Err(Left));
    let mut f = Fake::new();
    f.follow(0, [0.0; 3], 0, [1.0, 0.0, 0.0]);
    f.image.write(layout::COUNT, 0);
    assert_eq!(sel::place_member(&mut f, &leader(), 1, 1), Err(Left));
    // A count past the party's end: Left before anything is called.
    let mut f = Fake::new();
    f.image.write(layout::COUNT, 40);
    assert_eq!(sel::place_member(&mut f, &leader(), 1, 1), Err(Left));
    assert!(f.calls.is_empty());
    // 4-player Co-op fourth member (COUNT == 3 == layout::SLOTS) computes a valid trailing spot cleanly.
    let mut f = Fake::new();
    f.image.write(layout::COUNT, 3);
    let t = sel::target(&f, leader().position, leader().orientation, 3).unwrap();
    assert_eq!(t.slot, 3);
    assert!(!t.followed);
    assert_ne!(t.spot, [0.0; 3]);
}
