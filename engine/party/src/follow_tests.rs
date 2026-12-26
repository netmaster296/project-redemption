use std::collections::BTreeMap;

use crate::client_party::{self as cp, ClientPartyEnv, Handle, PartyImage, layout};
use crate::follow_data::{self as fdata, Statics};
use crate::{Answer, INVALID, Vec3};

#[derive(Clone, Default)]
struct Creature {
    server: bool,
    position: Vec3,
    orientation: Vec3,
    follows: bool,
    is_pc: u32,
    follow_flag: Option<u32>,
    ranges: (f32, f32),
}

#[derive(Default)]
struct Fake {
    image: PartyImage,
    statics: Statics,
    creatures: BTreeMap<u32, Creature>,
    calls: Vec<String>,
    /// TestDirectLine's verdict for every test.
    line: i32,
    ranges: BTreeMap<(i32, &'static str), f32>,
    follow_state: i32,
    leader_sid: u32,
    player: u32,
}

fn sid(cid: u32) -> u32 {
    if cid == INVALID { INVALID } else { cid ^ 0x0040_0000 }
}

impl Fake {
    fn new() -> Fake {
        let mut f = Fake { line: 1, ..Fake::default() };
        f.image.0.fill(0xcd);
        for (row, p, s) in [(0xb, 3.0, 6.0), (0xc, 12.0, 20.0), (0xe, 2.5, 0.0), (0xf, 4.0, 0.0), (0x10, 8.0, 1.0)] {
            f.ranges.insert((row, "PrimaryRange"), p);
            f.ranges.insert((row, "SecondaryRange"), s);
        }
        f
    }
    fn creature(&mut self, cid: u32, position: Vec3) -> &mut Creature {
        self.creatures.entry(cid).or_insert(Creature { server: true, position, orientation: [0.0, 1.0, 0.0], ..Creature::default() })
    }
    fn by_sid(&self, s: u32) -> Option<&Creature> {
        self.creatures.get(&sid(s)).filter(|c| c.server)
    }
    fn f(&self, at: usize) -> f32 {
        f32::from_bits(self.image.read(at))
    }
    fn v(&self, at: usize) -> Vec3 {
        [self.f(at), self.f(at + 4), self.f(at + 8)]
    }
    fn set_v(&mut self, at: usize, v: Vec3) {
        for (i, c) in v.iter().enumerate() {
            self.image.write(at + 4 * i, c.to_bits());
        }
    }
    /// A party of `ids` (slot order) on an empty trail.
    fn party(&mut self, ids: &[u32]) {
        cp::construct(self);
        for (i, &id) in ids.iter().enumerate() {
            self.image.write(layout::slot(i as i32, layout::ID), id);
        }
        self.image.write(layout::COUNT, ids.len() as u32);
    }
    /// A straight trail along +y, 1 m apart, the newest at y = n - 1.
    fn trail(&mut self, n: i32) {
        for i in 0..n {
            let at = layout::FOLLOW + i as usize * 0x28;
            self.set_v(at, [0.0, i as f32, 0.0]);
            self.image.write(at + 0xc, 0f32.to_bits());
        }
        self.image.write(layout::FOLLOW + fdata::at::HEAD, n as u32 % 100);
        self.image.write(layout::FOLLOW + fdata::at::FILLED, n as u32);
    }
}

impl ClientPartyEnv for Fake {
    fn party_read(&self, at: usize) -> u32 {
        self.image.read(at)
    }
    fn party_write(&mut self, at: usize, value: u32) {
        self.image.write(at, value)
    }
    fn party_byte(&self, at: usize) -> u8 {
        self.image.byte(at)
    }
    fn set_party_byte(&mut self, at: usize, value: u8) {
        self.image.set_byte(at, value)
    }
    fn statics(&mut self) -> &mut Statics {
        &mut self.statics
    }
    fn party_address(&self) -> u32 {
        0x1234_0000
    }
    fn client_to_server(&mut self, id: u32) -> Answer<u32> {
        Ok(sid(id))
    }
    fn server_to_client(&mut self, id: u32) -> Answer<u32> {
        Ok(sid(id))
    }
    fn server_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok(self.by_sid(id).map(|_| id))
    }
    fn client_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok(self.creatures.contains_key(&id).then_some(id))
    }
    fn server_creature_of(&mut self, client: Handle) -> Answer<Option<Handle>> {
        Ok(self.creatures.get(&client).filter(|c| c.server).map(|_| sid(client)))
    }
    fn walk_radius(&self, _c: Handle) -> Answer<f32> {
        Ok(0.5)
    }
    fn walk_height(&self, _c: Handle) -> Answer<f32> {
        Ok(1.8)
    }
    fn creature_position(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.by_sid(c).map_or([0.0; 3], |c| c.position))
    }
    fn has_action(&mut self, c: Handle, kind: u32) -> Answer<bool> {
        Ok(kind == cp::FOLLOW_ACTION && self.by_sid(c).is_some_and(|c| c.follows))
    }
    fn action_types(&self, _c: Handle) -> Answer<Vec<u16>> {
        Ok(Vec::new())
    }
    fn is_pc(&self, c: Handle) -> Answer<u32> {
        Ok(self.by_sid(c).map_or(0, |c| c.is_pc))
    }
    fn follow_flag(&self, c: Handle) -> Answer<Option<u32>> {
        Ok(self.by_sid(c).and_then(|c| c.follow_flag))
    }
    fn set_follow_flag(&mut self, c: Handle, value: u32) -> Answer<()> {
        if let Some(x) = self.creatures.get_mut(&sid(c)) {
            x.follow_flag = Some(value);
        }
        Ok(())
    }
    fn last_target(&self, _c: Handle) -> Answer<u32> {
        Ok(0x7f40_0099)
    }
    fn set_perception_ranges(&mut self, c: Handle, primary: f32, secondary: f32) -> Answer<()> {
        if let Some(x) = self.creatures.get_mut(&sid(c)) {
            x.ranges = (primary, secondary);
        }
        Ok(())
    }
    fn add_follow_action(&mut self, c: Handle) -> Answer<()> {
        self.calls.push(format!("AddAction {c:#x}"));
        Ok(())
    }
    fn clear_perception(&mut self, _c: Handle) -> Answer<()> {
        Ok(())
    }
    fn set_visibility_list(&mut self, _c: Handle, _from: Option<Handle>) -> Answer<()> {
        Ok(())
    }
    fn update_visible_list(&mut self, _c: Handle) -> Answer<()> {
        Ok(())
    }
    fn client_id(&self, c: Handle) -> Answer<u32> {
        Ok(c)
    }
    fn client_position(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.creatures.get(&c).map_or([0.0; 3], |c| c.position))
    }
    fn client_orientation(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.creatures.get(&c).map_or([0.0; 3], |c| c.orientation))
    }
    fn client_flags(&self, _c: Handle) -> Answer<u32> {
        Ok(0)
    }
    fn test_direct_line(&mut self, _id: u32, _from: Vec3, _to: Vec3, _radius: f32, _height: f32, _hit: Option<&mut u32>) -> Answer<i32> {
        Ok(self.line)
    }
    fn gui_busy(&mut self) -> Answer<bool> {
        Ok(false)
    }
    fn video_effect(&mut self) -> Answer<u32> {
        Ok(0)
    }
    fn video_flag(&mut self) -> Answer<bool> {
        Ok(false)
    }
    fn ranges_float(&mut self, row: i32, column: &str, value: &mut f32) -> Answer<()> {
        let column = if column == "PrimaryRange" { "PrimaryRange" } else { "SecondaryRange" };
        if let Some(&v) = self.ranges.get(&(row, column)) {
            *value = v;
        }
        Ok(())
    }
    fn run_script(&mut self, script: &str, id: u32) -> Answer<()> {
        self.calls.push(format!("{script} {id:#x}"));
        Ok(())
    }
    fn follow_state(&mut self) -> Answer<i32> {
        Ok(self.follow_state)
    }
    fn set_last_target(&mut self, _id: u32) -> Answer<()> {
        Ok(())
    }
    fn update_room(&mut self, _c: Handle) -> Answer<()> {
        Ok(())
    }
    fn set_player_game_object(&mut self, c: Handle) -> Answer<()> {
        self.calls.push(format!("SetGameObject {c:#x}"));
        Ok(())
    }
    fn table_is_leader(&mut self, id: u32) -> Answer<bool> {
        Ok(id == self.leader_sid)
    }
    fn table_set_leader(&mut self, _id: u32) -> Answer<()> {
        Ok(())
    }
    fn set_combat_mode(&mut self, _flag: u32) -> Answer<()> {
        Ok(())
    }
    fn player_creature_id(&mut self) -> Answer<u32> {
        Ok(self.player)
    }
    fn area_not_ready(&mut self) -> Answer<bool> {
        Ok(false)
    }
    fn send_inventory_status(&mut self) -> Answer<()> {
        self.calls.push("SendInventoryStatus".into());
        Ok(())
    }
    fn transfer_inventory(&mut self, _c: Handle) -> Answer<()> {
        self.calls.push("TransferInventory".into());
        Ok(())
    }
}

const A: u32 = 0x7f00_0010;
const B: u32 = 0x7f00_0013;
const C: u32 = 0x7f00_0016;

#[test]
fn the_constructor_writes_expected_values_and_leaves_the_rest() {
    let mut f = Fake::new();
    cp::construct(&mut f);
    assert_eq!(f.image.read(layout::COUNT), 0);
    assert_eq!(f.image.read(layout::LEADING), 1);
    assert_eq!(f.image.read(layout::ADDED), 0);
    assert_eq!(f.f(0x20), 0.5);
    for slot in 0..3 {
        assert_eq!(f.image.read(layout::slot(slot, layout::ID)), INVALID);
        assert_eq!(f.image.read(layout::slot(slot, layout::STATE)), 0xffff_ffff);
        assert_eq!(f.image.read(layout::slot(slot, layout::COMBAT_MESSAGE)), 0x1b2c7);
        assert_eq!(f.image.read(layout::slot(slot, layout::TARGET)), INVALID);
        assert_eq!(f.v(layout::slot(slot, layout::FACING)), [0.0, 1.0, 0.0]);
        // Never written: the 0xcd the block held.
        assert_eq!(f.image.read(layout::slot(slot, 0x6c)), 0xcdcd_cdcd);
    }
    // +8 of each slot: the slot constructor's 1.0, then 0.0, 1.5 and 3.0 at the end.
    assert_eq!([f.f(0x2c), f.f(0xb4), f.f(0x13c)], [0.0, 1.5, 3.0]);
    // Formation 0 in the followers' offsets; the scalar 1.0 written after SetFormation's 1.5.
    assert_eq!(f.v(layout::slot(1, layout::OFFSET)), [1.5, -0.7, 0.0]);
    assert_eq!(f.v(layout::slot(2, layout::OFFSET)), [-1.5, 0.8, 0.0]);
    assert_eq!(f.image.read(layout::FORMATION), 0);
    assert_eq!(f.f(layout::SCALAR), 1.0);
    assert_eq!(f.v(layout::FORMATIONS + 0x48), [-2.0, 1.5, 0.0]);
    assert_eq!(f.v(layout::FORMATIONS + 0x54), [2.0, 4.5, 0.0]);
    assert_eq!(f.image.byte(layout::INVERTED), 0);
    assert_eq!(f.image.byte(layout::INVERTED + 1), 0xcd);
    assert_eq!(f.f(layout::TURN), 1.0);
    // The trail: every point at the origin, the cursors 0, the back pointer the party.
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::HEAD), 0);
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::FILLED), 0);
    assert_eq!(f.image.read(layout::FOLLOW + 99 * 0x28 + 0x1c), 0);
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::PARTY), 0x1234_0000);
}

#[test]
fn inverting_mirrors_x_and_flips_the_flag_and_setting_a_formation_swaps_when_flagged() {
    let mut f = Fake::new();
    cp::construct(&mut f);
    cp::invert_formation(&mut f);
    assert_eq!(f.v(layout::slot(1, layout::OFFSET)), [-1.5, -0.7, 0.0]);
    assert_eq!(f.v(layout::slot(2, layout::OFFSET)), [1.5, 0.8, 0.0]);
    assert_eq!(f.image.byte(layout::INVERTED), 1);
    cp::invert_formation(&mut f);
    assert_eq!(f.v(layout::slot(1, layout::OFFSET)), [1.5, -0.7, 0.0]);
    assert_eq!(f.image.byte(layout::INVERTED), 0);
    // With the flag set, formation 2's offsets come in swapped.
    f.image.set_byte(layout::INVERTED, 1);
    cp::set_formation(&mut f, 2);
    assert_eq!(f.v(layout::slot(1, layout::OFFSET)), [2.0, 4.5, 0.0]);
    assert_eq!(f.v(layout::slot(2, layout::OFFSET)), [-2.0, 1.5, 0.0]);
    assert_eq!(f.f(layout::SCALAR), 1.5);
    // The same formation again, or 3 and above, changes nothing; -9999 steps past 2 to the
    // first negative formation whose byte is set, else to 0.
    f.set_v(layout::slot(1, layout::OFFSET), [9.0, 9.0, 9.0]);
    cp::set_formation(&mut f, 2);
    cp::set_formation(&mut f, 3);
    assert_eq!(f.v(layout::slot(1, layout::OFFSET)), [9.0, 9.0, 9.0]);
    f.image.set_byte(layout::INVERTED, 0);
    f.image.set_byte(layout::FORMATION_FLAGS + 2, 1);
    cp::set_formation(&mut f, -9999);
    assert_eq!(f.image.read(layout::FORMATION) as i32, -2);
    cp::set_formation(&mut f, -9999);
    assert_eq!(f.image.read(layout::FORMATION) as i32, 0);
}

#[test]
fn a_follow_state_change_maps_1_2_3_4_to_6_9_7_8() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    for (slot, state) in [(0, 1), (1, 2), (2, 4)] {
        f.image.write(layout::slot(slot, layout::STATE), state);
    }
    cp::follow_state_changed(&mut f).unwrap();
    let states: Vec<u32> = (0..3).map(|s| f.image.read(layout::slot(s, layout::STATE))).collect();
    assert_eq!(states, [6, 9, 8]);
    f.image.write(layout::slot(0, layout::STATE), 3);
    f.image.write(layout::slot(1, layout::STATE), 5);
    cp::follow_state_changed(&mut f).unwrap();
    assert_eq!([f.image.read(layout::slot(0, layout::STATE)), f.image.read(layout::slot(1, layout::STATE))], [7, 5]);
}

#[test]
fn the_point_back_along_the_trail() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    // Fewer than three points: (0, 0, 0), index 0, false.
    f.trail(2);
    let (mut point, mut index) = ([7.0; 3], 7);
    assert!(!fdata::point_back_from_start(&mut f, 1.0, &mut point, &mut index, 0).unwrap());
    assert_eq!((point, index), ([0.0; 3], 0));
    // A straight trail: 2.5 m back from the newest point (y = 9) is y = 6.5, on the segment
    // from point 7 to point 6 (the index of the last point passed).
    f.trail(10);
    assert!(fdata::point_back_from_start(&mut f, 2.5, &mut point, &mut index, 0).unwrap());
    assert_eq!((point, index), ([0.0, 6.5, 0.0], 7));
    // A slot's own heading index stops the walk there, at that point.
    f.image.write(layout::slot(1, layout::HEAD_PATH), 8);
    assert!(fdata::point_back_from_start(&mut f, 5.0, &mut point, &mut index, 1).unwrap());
    assert_eq!((point, index), ([0.0, 8.0, 0.0], 8));
    // No distance: true, the point not written.
    point = [3.0; 3];
    assert!(fdata::point_back_from_start(&mut f, 0.0, &mut point, &mut index, 0).unwrap());
    assert_eq!((point, index), ([3.0; 3], 9));
    // Further back than the filled points: (0, 0, 0) and false.
    assert!(!fdata::point_back_from_start(&mut f, 50.0, &mut point, &mut index, 0).unwrap());
    assert_eq!(point, [0.0; 3]);
}

#[test]
fn the_followers_follow_points_sit_range_less_and_plus_the_scalar_back() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    f.trail(20);
    f.image.write(layout::slot(1, layout::HEAD_PATH), 0xffff_ffff);
    f.image.write(layout::slot(2, layout::HEAD_PATH), 0xffff_ffff);
    // Follow state 0: row 14's 2.5; the scalar 1.0: 1.5 m and 3.5 m back from y = 19.
    cp::recalculate_follow_point(&mut f).unwrap();
    assert_eq!(f.v(layout::slot(1, layout::FOLLOW_POINT)), [0.0, 17.5, 0.0]);
    assert_eq!(f.v(layout::slot(2, layout::FOLLOW_POINT)), [0.0, 15.5, 0.0]);
    assert_eq!(f.image.read(layout::slot(1, layout::FOLLOW_PATH)), 18);
    // Follow state 2: no row, 5.0.
    f.follow_state = 2;
    assert_eq!(cp::get_follow_range(&mut f).unwrap(), 5.0);
}

#[test]
fn followers_facing_against_the_trail_head_for_their_follow_points_and_the_formation_mirrors() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    for id in [A, B, C] {
        f.creature(id, [0.0; 3]);
    }
    f.trail(20);
    // The trail heads +y (yaw 0); the followers' heading paths make follower 2 the nearer.
    f.image.write(layout::slot(1, layout::HEAD_PATH), 5);
    f.image.write(layout::slot(2, layout::HEAD_PATH), 10);
    f.set_v(layout::slot(2, layout::FACING), [0.0, 1.0, 0.0]);
    assert!(!cp::test_and_reset_path(&mut f).unwrap());
    f.set_v(layout::slot(2, layout::FACING), [0.0, -1.0, 0.0]);
    f.image.write(layout::slot(1, layout::STATE), 2);
    f.image.write(layout::slot(2, layout::STATE), 6);
    assert!(cp::test_and_reset_path(&mut f).unwrap());
    // Follower 1 (mode 2) now heads for its follow point in mode 4; follower 2 (mode 6) is left.
    assert_eq!(f.image.read(layout::slot(1, layout::STATE)), 4);
    assert_eq!(f.v(layout::slot(1, layout::HEAD_POINT)), f.v(layout::slot(1, layout::FOLLOW_POINT)));
    assert_eq!(f.image.read(layout::slot(2, layout::STATE)), 6);
    assert_eq!(f.image.byte(layout::INVERTED), 1);
}

#[test]
fn the_leader_rotates_to_the_front_and_the_scripts_run() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    for id in [A, B, C] {
        f.creature(id, [0.0; 3]);
    }
    cp::set_leader(&mut f, 2).unwrap();
    let slots: Vec<u32> = (0..3).map(|s| f.image.read(layout::slot(s, layout::ID))).collect();
    assert_eq!(slots, [C, A, B]);
    assert_eq!(f.calls, [format!("SetGameObject {:#x}", sid(C)), format!("k_hen_leadchng {:#x}", sid(C))]);
    for slot in 0..3 {
        assert_eq!(f.image.read(layout::slot(slot, layout::DIRECTION)), 1);
    }
    // Row 12's ranges on the new leader, row 11's on the old.
    assert_eq!(f.creatures[&C].ranges, (12.0, 20.0));
    assert_eq!(f.creatures[&A].ranges, (3.0, 6.0));
    // -3: the first slot whose creature is a PC.
    f.creatures.get_mut(&B).unwrap().is_pc = 1;
    f.calls.clear();
    cp::set_leader(&mut f, -3).unwrap();
    assert_eq!(f.image.read(layout::slot(0, layout::ID)), B);
    // A party of one, or index 0: nothing.
    f.calls.clear();
    cp::set_leader(&mut f, 0).unwrap();
    assert!(f.calls.is_empty());
}

#[test]
fn a_character_takes_the_first_free_slot() {
    let mut f = Fake::new();
    f.party(&[]);
    f.creature(A, [0.0; 3]).is_pc = 1;
    f.creature(B, [0.0; 3]);
    f.player = A;
    f.leader_sid = sid(A);
    assert_eq!(cp::add_character(&mut f, A).unwrap(), 0);
    assert_eq!(cp::add_character(&mut f, B).unwrap(), 1);
    assert_eq!(cp::add_character(&mut f, A).unwrap(), 0);
    assert_eq!(cp::add_character(&mut f, INVALID).unwrap(), -1);
    assert_eq!(cp::add_character(&mut f, 0x7f00_0099).unwrap(), -1);
    assert_eq!(f.image.read(layout::COUNT), 2);
    assert_eq!(f.image.read(layout::ADDED), 1);
    assert!(f.calls.contains(&"SendInventoryStatus".to_string()));
    assert!(f.calls.contains(&"TransferInventory".to_string()));
    // Only the follower gets the follow action; ranges by slot.
    assert_eq!(f.calls.iter().filter(|c| c.starts_with("AddAction")).count(), 1);
    assert_eq!(f.creatures[&A].ranges, (12.0, 20.0));
    assert_eq!(f.creatures[&B].ranges, (3.0, 6.0));
}

#[test]
fn a_blocked_line_puts_the_corner_on_the_trail() {
    let mut f = Fake::new();
    f.party(&[A]);
    f.creature(A, [0.0; 3]);
    f.trail(10);
    f.statics.once = 1;
    f.statics.last_point = [0.5f32, 9.0, 0.0].map(f32::to_bits);
    f.line = 0;
    fdata::process_point(&mut f, [0.5, 9.5, 0.0], 90.0).unwrap();
    // The corner (the last point taken) at the head, then the new point after it.
    assert_eq!(f.v(layout::FOLLOW + 10 * 0x28), [0.5, 9.0, 0.0]);
    assert_eq!(f.v(layout::FOLLOW + 11 * 0x28), [0.5, 9.5, 0.0]);
    assert_eq!(f.f(layout::FOLLOW + 11 * 0x28 + 0xc), 90.0);
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::HEAD), 12);
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::FILLED), 11);
    // A clear line and a step under 0.5 m adds nothing.
    f.line = 1;
    fdata::process_point(&mut f, [0.5, 9.7, 0.0], 90.0).unwrap();
    assert_eq!(f.image.read(layout::FOLLOW + fdata::at::HEAD), 12);
    assert_eq!(f.statics.last_point, [0.5f32, 9.7, 0.0].map(f32::to_bits));
}

#[test]
fn followers_within_5m_run_enter_and_leaving_runs_exit_and_far_ones_retreat() {
    let mut f = Fake::new();
    f.party(&[A, B, C]);
    f.creature(A, [0.0; 3]);
    f.creature(B, [0.0, -3.0, 0.0]).follow_flag = Some(0);
    f.creature(C, [0.0, -9.5, 0.0]).follow_flag = Some(1);
    f.image.write(layout::TIMER, 0.5f32.to_bits());
    cp::update(&mut f, 0.25).unwrap();
    // Row 16: PrimaryRange 8 (squared 64), SecondaryRange 1.0 (the timer, now 0.75: no retreat).
    assert_eq!(f.calls, [format!("k_hen_enter5m {:#x}", sid(B)), format!("k_hen_exit5m {:#x}", sid(C))]);
    assert_eq!(f.creatures[&B].follow_flag, Some(1));
    assert_eq!(f.creatures[&C].follow_flag, Some(0));
    assert_eq!(f.f(layout::TIMER), 0.75);
    // Past the timer: C (90.25 squared, over 64) retreats and the timer starts again.
    f.calls.clear();
    cp::update(&mut f, 0.5).unwrap();
    assert_eq!(f.calls, [format!("k_hen_retreat {:#x}", sid(C))]);
    assert_eq!(f.image.read(layout::TIMER), 0);
}

#[test]
fn two_member_party_furthest_and_nearer_follower_never_pick_empty_slot_two() {
    let mut f = Fake::new();
    f.party(&[A, B]);
    f.image.write(layout::slot(1, layout::HEAD_PATH), 15);
    assert_eq!(fdata::furthest_follower(&f), 1);
    assert_eq!(fdata::nearer_follower(&f), 1);
}

#[test]
fn set_leader_rotates_combat_message_and_skips_dead_followers() {
    struct LivingFake {
        inner: Fake,
        hp: BTreeMap<u32, i16>,
    }
    impl ClientPartyEnv for LivingFake {
        fn party_read(&self, at: usize) -> u32 { self.inner.party_read(at) }
        fn party_write(&mut self, at: usize, value: u32) { self.inner.party_write(at, value) }
        fn party_byte(&self, at: usize) -> u8 { self.inner.party_byte(at) }
        fn set_party_byte(&mut self, at: usize, value: u8) { self.inner.set_party_byte(at, value) }
        fn statics(&mut self) -> &mut Statics { self.inner.statics() }
        fn client_to_server(&mut self, id: u32) -> Answer<u32> { self.inner.client_to_server(id) }
        fn server_to_client(&mut self, id: u32) -> Answer<u32> { self.inner.server_to_client(id) }
        fn server_creature(&mut self, id: u32) -> Answer<Option<Handle>> { self.inner.server_creature(id) }
        fn client_creature(&mut self, id: u32) -> Answer<Option<Handle>> { self.inner.client_creature(id) }
        fn server_creature_of(&mut self, client: Handle) -> Answer<Option<Handle>> { self.inner.server_creature_of(client) }
        fn walk_radius(&self, c: Handle) -> Answer<f32> { self.inner.walk_radius(c) }
        fn walk_height(&self, c: Handle) -> Answer<f32> { self.inner.walk_height(c) }
        fn creature_position(&self, c: Handle) -> Answer<Vec3> { self.inner.creature_position(c) }
        fn has_action(&mut self, c: Handle, kind: u32) -> Answer<bool> { self.inner.has_action(c, kind) }
        fn is_pc(&self, c: Handle) -> Answer<u32> { self.inner.is_pc(c) }
        fn last_target(&self, c: Handle) -> Answer<u32> { self.inner.last_target(c) }
        fn set_perception_ranges(&mut self, c: Handle, p: f32, s: f32) -> Answer<()> { self.inner.set_perception_ranges(c, p, s) }
        fn current_hit_points(&mut self, c: Handle) -> Answer<i16> { Ok(self.hp.get(&c).copied().unwrap_or(10)) }
        fn clear_perception(&mut self, c: Handle) -> Answer<()> { self.inner.clear_perception(c) }
        fn set_visibility_list(&mut self, c: Handle, from: Option<Handle>) -> Answer<()> { self.inner.set_visibility_list(c, from) }
        fn update_visible_list(&mut self, c: Handle) -> Answer<()> { self.inner.update_visible_list(c) }
        fn client_position(&self, c: Handle) -> Answer<Vec3> { self.inner.client_position(c) }
        fn client_flags(&self, c: Handle) -> Answer<u32> { self.inner.client_flags(c) }
        fn test_direct_line(&mut self, id: u32, from: Vec3, to: Vec3, r: f32, h: f32, hit: Option<&mut u32>) -> Answer<i32> { self.inner.test_direct_line(id, from, to, r, h, hit) }
        fn ranges_float(&mut self, row: i32, col: &str, v: &mut f32) -> Answer<()> { self.inner.ranges_float(row, col, v) }
        fn run_script(&mut self, s: &str, id: u32) -> Answer<()> { self.inner.run_script(s, id) }
        fn follow_state(&mut self) -> Answer<i32> { self.inner.follow_state() }
        fn set_last_target(&mut self, id: u32) -> Answer<()> { self.inner.set_last_target(id) }
        fn update_room(&mut self, c: Handle) -> Answer<()> { self.inner.update_room(c) }
        fn set_player_game_object(&mut self, c: Handle) -> Answer<()> { self.inner.set_player_game_object(c) }
        fn table_set_leader(&mut self, id: u32) -> Answer<()> { self.inner.table_set_leader(id) }
        fn set_combat_mode(&mut self, flag: u32) -> Answer<()> { self.inner.set_combat_mode(flag) }
    }
    let mut lf = LivingFake { inner: Fake::new(), hp: BTreeMap::new() };
    lf.inner.party(&[A, B, C]);
    for id in [A, B, C] {
        lf.inner.creature(id, [0.0; 3]);
    }
    lf.inner.image.write(layout::slot(0, layout::COMBAT_MESSAGE), 111);
    lf.inner.image.write(layout::slot(1, layout::COMBAT_MESSAGE), 222);
    lf.inner.image.write(layout::slot(2, layout::COMBAT_MESSAGE), 333);
    // B (slot 1) is KO'd (hp == 0): explicit set_leader(1) must refuse; Tab (-2) must skip to C!
    lf.hp.insert(sid(B), 0);
    cp::set_leader(&mut lf, 1).unwrap();
    assert_eq!(lf.inner.image.read(layout::slot(0, layout::ID)), A, "cannot switch to KO'd slot 1");
    cp::set_leader(&mut lf, -2).unwrap();
    assert_eq!(lf.inner.image.read(layout::slot(0, layout::ID)), C, "Tab skips KO'd B to alive C");
    assert_eq!(lf.inner.image.read(layout::slot(0, layout::COMBAT_MESSAGE)), 333, "COMBAT_MESSAGE rotated with C");
    assert_eq!(lf.inner.image.read(layout::slot(1, layout::COMBAT_MESSAGE)), 111, "COMBAT_MESSAGE rotated with A");
    assert_eq!(lf.inner.image.read(layout::slot(2, layout::COMBAT_MESSAGE)), 222, "COMBAT_MESSAGE rotated with B");
}
