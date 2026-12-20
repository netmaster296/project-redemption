use super::*;
use crate::follow_modes::entry::*;
use crate::follow_modes::{DONE, WALKING};
use crate::walk::INVALID;

fn f(x: f32) -> u32 {
    x.to_bits()
}

fn v(p: Vec3) -> [u32; 3] {
    p.map(f32::to_bits)
}

fn clear() -> LineAnswer {
    LineAnswer { code: 1, object: None }
}

fn creature(object: u32) -> LineAnswer {
    LineAnswer { code: -3, object: Some(object) }
}

fn lines(s: &mut ModeScript, answers: &[LineAnswer]) {
    s.lines.extend(answers.iter().copied());
}

fn kind_of(world: &ModeWorld) -> u32 {
    world.script.entry[KIND / 4]
}

fn has(world: &ModeWorld, call: &ModeCall) -> bool {
    world.calls.contains(call)
}

// --- kind 0 ----------------------------------------------------------------------------------------

/// Kind 0 with the follow point at (4, 2), its path point 7 facing 0 degrees (no turn), the offset
/// (1, -1, 0): the spot (5, 1).
fn start_over_script() -> ModeScript {
    let mut s = ModeScript::new(0);
    s.set_entry_v(POINT, [4.0, 2.0, 0.0]);
    s.entry[POINT_PATH / 4] = 7;
    s.set_entry_v(OFFSET, [1.0, -1.0, 0.0]);
    s.set_path(7, [4.0, 2.0, 0.0], 0.0);
    s.heights.push_back(0.5);
    s.commandable = 0x55;
    s.group = Some(0x1234);
    s.leader_server = Some([9.0, 8.0, 7.0]);
    s.request[0x254 / 4] = 0x99;
    s.request[0x258 / 4] = 0x1111;
    s
}

#[test]
fn kind_0_moves_to_a_safe_formation_spot_and_waits_as_kind_6() {
    let mut s = start_over_script();
    s.safe.push_back(1);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    let spot = [5.0f32, 1.0, 0.5];
    assert_eq!(
        world.calls,
        vec![
            ModeCall::Recalculate,
            ModeCall::Height { point: v([5.0, 1.0, 0.0]) },
            ModeCall::Group { kind: 0x3d },
            ModeCall::Safe { point: v(spot) },
            ModeCall::Action {
                kind: 0x40,
                group: 0x1234,
                params: vec![(2, f(5.0)), (2, f(1.0)), (2, f(0.5)), (3, 0x7f00_0002), (3, INVALID), (1, 1), (2, f(0.5))],
                commandable: 1,
            },
            ModeCall::Move {
                words: vec![0xfffe, f(5.0), f(1.0), f(0.5), 0x7f00_0002, INVALID, 1, f(0.0), f(30.0), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
            },
            ModeCall::LeaderServer,
        ]
    );
    let s = &world.script;
    assert_eq!(s.entry[KIND / 4], 6);
    // The entry heads for the follow point, on its path point; the leader's place kept;.
    assert_eq!(s.entry_v(HEADING), [4.0, 2.0, 0.0]);
    assert_eq!(s.entry[HEADING_PATH / 4], 7);
    assert_eq!(s.entry_v(LEADER_AT), [9.0, 8.0, 7.0]);
    assert_eq!(s.entry[AT_STALE / 4], 1);
    // The request forgets the creature it walked round; the walker moves (-1) and takes commands
    // as before.
    assert_eq!(s.request[0x254 / 4], INVALID);
    assert_eq!(&s.request[0x258 / 4..0x264 / 4], &[0, 0, 0]);
    assert_eq!(s.state, u32::MAX);
    assert_eq!(s.commandable, 0x55);
}

#[test]
fn kind_0_falls_back_to_a_safe_place_by_the_follow_point_as_kind_7() {
    let mut s = start_over_script();
    s.safe.push_back(0);
    s.safe_locations.push_back([3.5, 2.5, 0.25]);
    // No follow action in the queue: group 0xffff. No leader creature: stays.
    s.group = None;
    s.leader_server = None;
    s.entry[LEADER_AT / 4] = 0x77;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert_eq!(world.calls[4], ModeCall::SafeLocation { point: v([4.0, 2.0, 0.0]), range: f(3.0), flag: 0 });
    match &world.calls[5] {
        ModeCall::Action { kind: 0x40, group: 0xffff, params, .. } => assert_eq!(&params[..3], &[(2, f(3.5)), (2, f(2.5)), (2, f(0.25))]),
        other => panic!("{other:?}"),
    }
    match &world.calls[6] {
        ModeCall::Move { words } => assert_eq!(&words[1..4], &[f(3.5), f(2.5), f(0.25)]),
        other => panic!("{other:?}"),
    }
    assert_eq!(kind_of(&world), 7);
    assert_eq!(world.script.entry[LEADER_AT / 4], 0x77);
}

#[test]
fn kind_0_turns_the_offset_by_the_path_points_angle() {
    // 90 degrees: (1, -1, 0) turned about +z, as the inline rotation computes it.
    let mut s = start_over_script();
    s.set_path(7, [4.0, 2.0, 0.0], 90.0);
    s.safe.push_back(1);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    let q = crate::walk::z_rotation(90.0);
    let turn = crate::move_to_point::rotate(q, [1.0, -1.0, 0.0]);
    let spot = [(turn[0] as f64 + 4.0) as f32, (turn[1] as f64 + 2.0) as f32, 0.0];
    assert_eq!(world.calls[1], ModeCall::Height { point: v(spot) });
    // Near (1, 1): the offset turned a quarter left.
    assert!((turn[0] - 1.0).abs() < 1e-6 && (turn[1] - 1.0).abs() < 1e-6, "{turn:?}");
    // The shortcut never applies to a turn (w is cos 45 degrees), nor to none with the switch off.
    let mut s = start_over_script();
    s.shortcut = false;
    s.safe.push_back(1);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    assert_eq!(world.calls[1], ModeCall::Height { point: v([5.0, 1.0, 0.0]) });
}

#[test]
fn kind_0_reads_the_follow_point_after_recaulatefollowpoint() {
    let mut s = start_over_script();
    // RecaulateFollowPoint moves the follow point to (6, 2) on path point 8.
    s.recalculated = vec![(POINT, f(6.0)), (POINT_PATH, 8)];
    s.set_path(8, [6.0, 2.0, 0.0], 0.0);
    s.safe.push_back(1);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    assert_eq!(world.calls[1], ModeCall::Height { point: v([7.0, 1.0, 0.0]) });
    assert_eq!(world.script.entry[HEADING_PATH / 4], 8);
}

// --- kind 1 ----------------------------------------------------------------------------------------

/// The trail along +x: path points 4 at (4, 0) and 5 at (5, 0), no turn, the offset (0, 1, 0)
/// takes the follower to (4.25, 0) on path point 5.
fn along_script() -> ModeScript {
    let mut s = ModeScript::new(1);
    s.set_path(4, [4.0, 0.0, 0.0], 0.0);
    s.set_path(5, [5.0, 0.0, 0.0], 0.0);
    s.set_entry_v(OFFSET, [0.0, 1.0, 0.0]);
    s.set_entry_v(HEADING, [3.0, 0.0, 0.0]);
    s.entry[HEADING_PATH / 4] = 3;
    s.set_entry_v(POINT, [9.0, 0.0, 0.0]);
    s.entry[POINT_PATH / 4] = 9;
    s.set_entry_v(AT, [3.0, 1.0, 0.0]);
    s.advances.push_back((0.5, [4.25, 0.0, 0.0], 5));
    s.heights.push_back(0.125);
    s.distance = 1.5;
    s
}

#[test]
fn kind_1_moves_to_the_spot_between_two_formation_spots() {
    let mut s = along_script();
    lines(&mut s, &[LineAnswer { code: -1, object: None }, clear(), clear()]);
    let mut world = ModeWorld::new(s);
    // Done, and the distance untouched (the branch that writes it is unreachable).
    assert_eq!(world.run(), Ok((DONE, 1.5)));
    assert_eq!(world.calls[0], ModeCall::Advance { distance: f(1.5), index: 1, heading: v([3.0, 0.0, 0.0]), heading_path: 3, point: v([9.0, 0.0, 0.0]), point_path: 9 });
    // The first line, from the point it heads for, is tested and its answer dropped.
    assert_eq!(world.calls[1], ModeCall::Line { from: v([3.0, 0.0, 0.0]), to: v([4.25, 0.0, 0.0]), radius: f(0.5), height: f(1.8), fifth: 0, report: true });
    // A quarter of the way from (4, 1) to (5, 1); its height.
    assert_eq!(world.calls[2], ModeCall::Height { point: v([4.25, 1.0, 0.0]) });
    assert_eq!(world.calls[3], ModeCall::Line { from: v([3.0, 1.0, 0.0]), to: v([4.25, 1.0, 0.125]), radius: f(0.5), height: f(1.8), fifth: 0, report: true });
    assert_eq!(world.calls[4], ModeCall::Line { from: v([4.25, 1.0, 0.125]), to: v([4.25, 0.0, 0.0]), radius: f(0.5), height: f(1.8), fifth: 0, report: true });
    let s = &world.script;
    assert_eq!(s.entry_v(AT), [4.25, 1.0, 0.125]);
    assert_eq!(s.entry_v(HEADING), [4.25, 0.0, 0.0]);
    assert_eq!(s.entry[HEADING_PATH / 4], 5);
    assert_eq!(s.entry[STEPS / 4], 0);
    // : the spots' squared distance over the points' (1 / 1).
    assert_eq!(s.entry[F58 / 4], f(1.0));
    assert_eq!(kind_of(&world), 1);
}

#[test]
fn kind_1_blocked_goes_to_kind_2_unless_a_party_member_stands_there() {
    // The line to the spot blocked: kind 2, step on.
    let mut s = along_script();
    lines(&mut s, &[clear(), LineAnswer { code: 0, object: None }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((WALKING, 1.5)));
    assert_eq!(kind_of(&world), 2);
    assert_eq!(world.script.entry_v(AT), [3.0, 1.0, 0.0]);
    // The line on to the place: a stranger in the way, kind 2; a party member, it passes.
    for (member, kind, answer) in [(false, 2, WALKING), (true, 1, DONE)] {
        let mut s = along_script();
        lines(&mut s, &[clear(), clear(), creature(0x44)]);
        s.members.push_back(member);
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run(), Ok((answer, 1.5)));
        assert!(has(&world, &ModeCall::Member { client: script_client_id(0x44) }));
        assert_eq!(kind_of(&world), kind);
    }
    // Something else in the way: no party test.
    let mut s = along_script();
    lines(&mut s, &[clear(), clear(), LineAnswer { code: -2, object: Some(0x44) }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((WALKING, 1.5)));
    assert!(!world.calls.iter().any(|c| matches!(c, ModeCall::Member { .. })));
}

#[test]
fn kind_1_takes_the_path_point_before_0_as_99_and_needs_no_area_for_its_height() {
    let mut s = along_script();
    s.advances.clear();
    s.advances.push_back((0.0, [0.5, 0.0, 0.0], 0));
    s.set_path(0, [1.0, 0.0, 0.0], 0.0);
    s.set_path(99, [0.0, 0.0, 0.0], 0.0);
    s.area = false;
    lines(&mut s, &[clear(), clear(), clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.5)));
    // Halfway from (0, 1) to (1, 1), no height asked (no area).
    assert!(!world.calls.iter().any(|c| matches!(c, ModeCall::Height { .. })));
    assert_eq!(world.script.entry_v(AT), [0.5, 1.0, 0.0]);
}

// --- kind 2 ----------------------------------------------------------------------------------------

fn toward_script(at: Vec3, distance: f32) -> ModeScript {
    let mut s = ModeScript::new(2);
    s.set_entry_v(HEADING, [3.0, 4.0, 0.0]);
    s.set_entry_v(AT, at);
    s.distance = distance;
    s.entry[TRAIL_MS / 4] = 77;
    s
}

#[test]
fn kind_2_reaches_the_point_it_heads_for_and_becomes_kind_3() {
    // 5 m away, the reach 0.7 * 10 = 7: the point itself, the distance less 5 / 0.7.
    let mut s = toward_script([0.0; 3], 10.0);
    lines(&mut s, &[clear()]);
    let mut world = ModeWorld::new(s);
    let left = (10.0f64 - 5.0f64 / 0.699_999_988_079_071) as f32;
    assert_eq!(world.run(), Ok((WALKING, left)));
    assert_eq!(world.calls, vec![ModeCall::Line { from: v([0.0; 3]), to: v([3.0, 4.0, 0.0]), radius: f((0.5f64 - 0.100_000_001_490_116_12) as f32), height: f(1.8), fifth: 0, report: true }]);
    let s = &world.script;
    assert_eq!(s.entry_v(AT), [3.0, 4.0, 0.0]);
    assert_eq!(s.entry[KIND / 4], 3);
    assert_eq!(s.entry[TRAIL_MS / 4], 0);
}

#[test]
fn kind_2_out_of_reach_steps_along_the_way_and_is_done() {
    // The reach 0.7 of 1 (stored), along (0.6, 0.8).
    let mut s = toward_script([0.0; 3], 1.0);
    lines(&mut s, &[clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    let reach = (1.0f64 * 0.699_999_988_079_071) as f32;
    let along = crate::geometry::normalize([3.0, 4.0, 0.0]);
    let step = along.map(|c| (reach as f64 * c as f64) as f32);
    assert_eq!(world.script.entry_v(AT), step);
    // The kind stays.
    assert_eq!(kind_of(&world), 2);
}

#[test]
fn kind_2_blocked_by_a_stranger_is_kind_10_and_by_anything_else_tells_the_walker() {
    let mut s = toward_script([0.0; 3], 10.0);
    lines(&mut s, &[creature(0x55)]);
    s.members.push_back(false);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run().map(|a| a.0), Ok(DONE));
    assert_eq!(kind_of(&world), 10);
    assert!(!world.calls.iter().any(|c| matches!(c, ModeCall::Blocked { .. })));
    // A party member in the way: the blocker (the member) is told, the kind stays.
    let mut s = toward_script([0.0; 3], 10.0);
    lines(&mut s, &[creature(0x55)]);
    s.members.push_back(true);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run().map(|a| a.0), Ok(DONE));
    assert_eq!(world.calls.last(), Some(&ModeCall::Blocked { object: 0x55, walker: 0x10 }));
    assert_eq!(kind_of(&world), 2);
    // A wall: the report's object (OBJECT_INVALID from the constructor) tells the walker.
    let mut s = toward_script([0.0; 3], 10.0);
    lines(&mut s, &[LineAnswer { code: -1, object: None }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run().map(|a| a.0), Ok(DONE));
    assert_eq!(world.calls.last(), Some(&ModeCall::Blocked { object: INVALID, walker: 0x10 }));
    // The distance is spent (or reduced) before the line is tested.
    assert_eq!(world.script.entry[TRAIL_MS / 4], 77);
}

// --- kind 3 ----------------------------------------------------------------------------------------

/// Kind 3: the trail along +x (path point i at (i, 0)), no turn, the offset (0, 1, 0)
/// takes the follower to (3.5, 0), short of path point 4, with 0.25 left.
fn trail_script() -> ModeScript {
    let mut s = ModeScript::new(3);
    for i in 0..100 {
        s.set_path(i, [i as f32, 0.0, 0.0], 0.0);
    }
    s.set_entry_v(OFFSET, [0.0, 1.0, 0.0]);
    s.set_entry_v(HEADING, [3.0, 0.0, 0.0]);
    s.entry[HEADING_PATH / 4] = 3;
    s.set_entry_v(POINT, [20.0, 0.0, 0.0]);
    s.entry[POINT_PATH / 4] = 20;
    s.set_entry_v(AT, [3.0, 0.5, 0.0]);
    s.entry[TRAIL_MS / 4] = 2990;
    s.elapsed = 40;
    s.advances.push_back((0.25, [3.5, 0.0, 0.0], 4));
    s.distance = 1.0;
    s
}

fn line_ends(world: &ModeWorld) -> Vec<([u32; 3], [u32; 3], bool)> {
    world.calls.iter().filter_map(|c| if let ModeCall::Line { from, to, report, .. } = c { Some((*from, *to, *report)) } else { None }).collect()
}

#[test]
fn kind_3_takes_the_place_and_after_3_seconds_of_clear_trail_becomes_kind_4() {
    let mut s = trail_script();
    // The place, the spot, then the look ahead from (3.5, 1): (4, 1) .. (9, 1), past 5 m.
    lines(&mut s, &[clear(); 8]);
    let mut world = ModeWorld::new(s);
    // 2990 + 40 >= 3000: kind 4, the distance 0.
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    let s = &world.script;
    assert_eq!(s.entry[TRAIL_MS / 4], 3030);
    assert_eq!(s.entry[KIND / 4], 4);
    assert_eq!(s.entry_v(HEADING), [3.5, 0.0, 0.0]);
    assert_eq!(s.entry[HEADING_PATH / 4], 4);
    assert_eq!(s.entry_v(AT), [3.5, 0.0, 0.0]);
    assert_eq!(s.entry[STEPS / 4], 0);
    let ends = line_ends(&world);
    // The place (radius less a tenth), the spot (full radius), then 3.5 -> 4, 4 -> 5 .. 8 -> 9
    // without a report; at (9, 1) the walk is past 5 m.
    assert_eq!(ends[0], (v([3.0, 0.0, 0.0]), v([3.5, 0.0, 0.0]), true));
    assert_eq!(ends[1], (v([3.5, 0.0, 0.0]), v([3.5, 1.0, 0.0]), true));
    assert_eq!(ends[2], (v([3.5, 1.0, 0.0]), v([4.0, 1.0, 0.0]), false));
    assert_eq!(ends.len(), 8);
    assert_eq!(ends[7], (v([8.0, 1.0, 0.0]), v([9.0, 1.0, 0.0]), false));
    match &world.calls[1] {
        ModeCall::Line { radius, .. } => assert_eq!(*radius, f((0.5f64 - 0.100_000_001_490_116_12) as f32)),
        other => panic!("{other:?}"),
    }
    // Before 3 s the kind stays and the distance is what left.
    let mut s = trail_script();
    s.entry[TRAIL_MS / 4] = 100;
    lines(&mut s, &[clear(); 8]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(kind_of(&world), 3);
}

#[test]
fn kind_3_look_ahead_stops_at_the_follow_points_spot_5_metres_out() {
    let mut s = trail_script();
    // The follow point on path point 6: its spot (6, 1); from (5, 1), 1.5 m walked, the look ends
    // 3.5 m on towards it: (8.5, 1).
    s.entry[POINT_PATH / 4] = 6;
    s.set_entry_v(POINT, [6.0, 0.0, 0.0]);
    lines(&mut s, &[clear(); 5]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    let ends = line_ends(&world);
    assert_eq!(ends.len(), 5);
    assert_eq!((ends[4].0, ends[4].1), (v([5.0, 1.0, 0.0]), v([8.5, 1.0, 0.0])));
    assert_eq!(kind_of(&world), 4);
}

#[test]
fn kind_3_look_ahead_fails_on_a_blocked_line_or_a_repeated_spot() {
    // A blocked line in the look: no kind 4 even after 3 s.
    let mut s = trail_script();
    lines(&mut s, &[clear(), clear(), clear(), LineAnswer { code: -1, object: None }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(kind_of(&world), 3);
    assert_eq!(line_ends(&world).len(), 4);
    // The same spot twice (path points 4 and 5 both at (4, 0)): the look fails.
    let mut s = trail_script();
    s.set_path(5, [4.0, 0.0, 0.0], 0.0);
    lines(&mut s, &[clear(); 3]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(kind_of(&world), 3);
    assert_eq!(line_ends(&world).len(), 3);
    // The place on its path point exactly: the look's first spot is where it starts, it fails.
    let mut s = trail_script();
    s.advances = [(0.25, [4.0, 0.0, 0.0], 4)].into();
    lines(&mut s, &[clear(); 2]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(kind_of(&world), 3);
    // The formation spot itself blocked: no look at all.
    let mut s = trail_script();
    lines(&mut s, &[clear(), LineAnswer { code: 0, object: None }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(line_ends(&world).len(), 2);
}

#[test]
fn kind_3_behind_a_stranger_falls_back_to_the_path_point_it_heads_for() {
    // A stranger in the way: back to path point 3 at (3, 0), tested again, clear.
    let mut s = trail_script();
    lines(&mut s, &[creature(0x66), clear(), LineAnswer { code: 0, object: None }]);
    s.members.push_back(false);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.25)));
    assert_eq!(line_ends(&world)[1].1, v([3.0, 0.0, 0.0]));
    assert_eq!(world.script.entry[HEADING_PATH / 4], 3);
    // Standing on that path point, and the next not past where the walk reached: the next.
    let mut s = trail_script();
    s.position = [3.0, 0.0, 0.0];
    lines(&mut s, &[creature(0x66), clear(), LineAnswer { code: 0, object: None }]);
    s.members.push_back(false);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    assert_eq!(world.script.entry[HEADING_PATH / 4], 4);
    assert_eq!(world.script.entry_v(HEADING), [4.0, 0.0, 0.0]);
    // ... unless the next is past where the walk reached (path point 1 here): it stays on 2.
    let mut s = trail_script();
    s.position = [2.0, 0.0, 0.0];
    s.entry[HEADING_PATH / 4] = 2;
    s.advances = [(0.25, [1.5, 0.0, 0.0], 1)].into();
    lines(&mut s, &[creature(0x66), clear(), LineAnswer { code: 0, object: None }]);
    s.members.push_back(false);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    assert_eq!(world.script.entry[HEADING_PATH / 4], 2);
    assert_eq!(world.script.entry_v(HEADING), [2.0, 0.0, 0.0]);
    let mut s = trail_script();
    s.position = [2.0, 0.0, 0.0];
    s.entry[HEADING_PATH / 4] = 2;
    s.advances = [(0.25, [1.5, 0.0, 0.0], 2)].into();
    lines(&mut s, &[creature(0x66), clear(), LineAnswer { code: 0, object: None }]);
    s.members.push_back(false);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    // The walk reached path point 2 itself: no fall back at all, it stays on 2 at (1.5, 0).
    assert_eq!(world.script.entry[HEADING_PATH / 4], 2);
    assert_eq!(world.script.entry_v(HEADING), [1.5, 0.0, 0.0]);
    // Still blocked by a stranger: kind 10; by a party member: the kind stays; nothing told.
    for (member, kind) in [(false, 10), (true, 3)] {
        let mut s = trail_script();
        lines(&mut s, &[creature(0x66), creature(0x67)]);
        s.members.extend([false, member]);
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run(), Ok((DONE, 1.0)));
        assert_eq!(kind_of(&world), kind);
        assert!(!world.calls.iter().any(|c| matches!(c, ModeCall::Blocked { .. })));
    }
    // The walk reached the path point it heads for: no fall back, the same line again.
    let mut s = trail_script();
    s.entry[HEADING_PATH / 4] = 4;
    lines(&mut s, &[creature(0x66), creature(0x67)]);
    s.members.extend([false, false]);
    let mut world = ModeWorld::new(s);
    world.run().unwrap();
    let ends: Vec<_> = line_ends(&world).into_iter().map(|e| e.1).collect();
    assert_eq!(ends, vec![v([3.5, 0.0, 0.0]), v([3.5, 0.0, 0.0])]);
}

#[test]
fn kind_3_blocked_by_a_wall_spends_the_distance_and_tells_the_walker() {
    let mut s = trail_script();
    lines(&mut s, &[LineAnswer { code: -2, object: Some(0x88) }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    assert_eq!(world.calls.last(), Some(&ModeCall::Blocked { object: 0x88, walker: 0x10 }));
    assert_eq!(kind_of(&world), 3);
    // The milliseconds counted anyway.
    assert_eq!(world.script.entry[TRAIL_MS / 4], 3030);
}

// --- kind 4 ----------------------------------------------------------------------------------------

fn formation_script(distance: f32) -> ModeScript {
    let mut s = ModeScript::new(4);
    s.set_path(2, [3.0, 3.0, 0.0], 0.0);
    s.entry[HEADING_PATH / 4] = 2;
    s.set_entry_v(HEADING, [3.0, 3.0, 0.0]);
    s.set_entry_v(OFFSET, [0.0, 1.0, 0.0]);
    s.set_entry_v(AT, [0.0, 0.0, 0.0]);
    s.distance = distance;
    s
}

#[test]
fn kind_4_reaches_the_formation_spot_and_becomes_kind_1() {
    // The spot (3, 4), 5 m away; the reach 7.
    let mut s = formation_script(10.0);
    lines(&mut s, &[clear()]);
    let mut world = ModeWorld::new(s);
    let left = (10.0f64 - 5.0f64 / 0.699_999_988_079_071) as f32;
    assert_eq!(world.run(), Ok((WALKING, left)));
    assert_eq!(world.script.entry_v(AT), [3.0, 4.0, 0.0]);
    assert_eq!(kind_of(&world), 1);
    // Out of reach: along the way, done, the kind kept.
    let mut s = formation_script(1.0);
    lines(&mut s, &[clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    assert_eq!(kind_of(&world), 4);
}

#[test]
fn kind_4_blocked_tries_the_point_it_heads_for() {
    // Clear to the point: kind 2, step on.
    let mut s = formation_script(10.0);
    lines(&mut s, &[LineAnswer { code: -1, object: None }, clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run().map(|a| a.0), Ok(WALKING));
    assert_eq!(kind_of(&world), 2);
    assert_eq!(world.calls[1], ModeCall::Line { from: v([0.0; 3]), to: v([3.0, 3.0, 0.0]), radius: f((0.5f64 - 0.100_000_001_490_116_12) as f32), height: f(1.8), fifth: 0, report: true });
    // Blocked there by a stranger: kind 10; by a party member: kept; by a wall: kind 10.
    for (answer, member, kind) in [(creature(1), Some(false), 10), (creature(1), Some(true), 4), (LineAnswer { code: 0, object: None }, None, 10)] {
        let mut s = formation_script(10.0);
        lines(&mut s, &[LineAnswer { code: -1, object: None }, answer]);
        s.members.extend(member);
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run().map(|a| a.0), Ok(DONE));
        assert_eq!(kind_of(&world), kind);
    }
}

// --- kind 5 ----------------------------------------------------------------------------------------

fn back_script() -> ModeScript {
    let mut s = ModeScript::new(5);
    s.follow[0xfa8 / 4] = 5;
    s.entry[BACK / 4] = f(2.5);
    s.backs.push_back(Some(([1.0, 2.0, 0.0], 12)));
    s.set_path(12, [1.0, 2.0, 0.0], 0.0);
    s.set_entry_v(OFFSET, [1.0, 0.0, 0.0]);
    s.leader_client = Some([10.0, 0.0, 0.0]);
    s
}

#[test]
fn kind_5_takes_the_point_back_from_the_start_and_heads_for_its_formation_spot() {
    let mut s = back_script();
    lines(&mut s, &[clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert_eq!(world.calls[0], ModeCall::Back { distance: f(2.5) });
    assert_eq!(world.calls[1], ModeCall::LeaderClient);
    assert_eq!(world.calls[2], ModeCall::Line { from: v([0.0; 3]), to: v([2.0, 2.0, 0.0]), radius: f((0.5f64 - 0.100_000_001_490_116_12) as f32), height: f(1.8), fifth: 0, report: true });
    let s = &world.script;
    assert_eq!(s.entry_v(HEADING), [1.0, 2.0, 0.0]);
    assert_eq!(s.entry_v(POINT), [1.0, 2.0, 0.0]);
    assert_eq!((s.entry[HEADING_PATH / 4], s.entry[POINT_PATH / 4]), (12, 12));
    assert_eq!(s.entry[KIND / 4], 4);
}

#[test]
fn kind_5_falls_back_to_the_point_then_to_kind_0() {
    let mut s = back_script();
    lines(&mut s, &[LineAnswer { code: 0, object: None }, clear()]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert_eq!(kind_of(&world), 2);
    let mut s = back_script();
    lines(&mut s, &[LineAnswer { code: 0, object: None }, LineAnswer { code: -3, object: Some(9) }]);
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((WALKING, 1.0)));
    assert_eq!(kind_of(&world), 0);
    // No party test in kind 5.
    assert!(!world.calls.iter().any(|c| matches!(c, ModeCall::Member { .. })));
}

#[test]
fn kind_5_waits_on_a_short_trail_a_missing_point_or_a_near_leader() {
    // Fewer than 5 points.
    let mut s = back_script();
    s.follow[0xfa8 / 4] = 4;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert!(world.calls.is_empty());
    // GetPointBackFromStart answers 0: the entry stays.
    let mut s = back_script();
    s.backs = [None].into();
    let before = s.entry;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert_eq!(world.script.entry, before);
    // set and the leader within 7 m: done, kept; at 7 m it goes on and clears it.
    for (leader, kept) in [([6.9f32, 0.0, 0.0], 1), ([7.0, 0.0, 0.0], 0)] {
        let mut s = back_script();
        s.entry[WAIT_NEAR / 4] = 1;
        s.leader_client = Some(leader);
        lines(&mut s, &[clear()]);
        let mut world = ModeWorld::new(s);
        world.run().unwrap();
        assert_eq!(world.script.entry[WAIT_NEAR / 4], kept);
    }
    // No leader: the game reads GetCharacter(0) unchecked; Rust declines.
    let mut s = back_script();
    s.leader_client = None;
    assert_eq!(ModeWorld::new(s).run(), Err(Bad));
}

// --- kinds 6 to 9 ----------------------------------------------------------------------------------

#[test]
fn the_twins_set_their_kind_once_the_heading_reaches_the_follow_points_path_point() {
    for (kind, then) in [(6, 1), (7, 3), (8, 4), (9, 2)] {
        // From 10 the follow point's 12 comes before the head (50): the kind, step on.
        let mut s = ModeScript::new(kind);
        s.entry[HEADING_PATH / 4] = 10;
        s.entry[POINT_PATH / 4] = 12;
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run(), Ok((WALKING, 1.0)), "kind {kind}");
        assert_eq!(kind_of(&world), then, "kind {kind}");
        assert!(world.calls.is_empty());
        // The head first: done, the kind stays.
        let mut s = ModeScript::new(kind);
        s.entry[HEADING_PATH / 4] = 45;
        s.entry[POINT_PATH / 4] = 60;
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run(), Ok((DONE, 1.0)));
        assert_eq!(kind_of(&world), kind);
    }
}

#[test]
fn the_twins_on_the_same_path_point_compare_the_two_points_distances() {
    // Path point 10 at (10, 0): the follow point (9, 0) is nearer than the heading (7, 0).
    let make = |point: Vec3| {
        let mut s = ModeScript::new(6);
        s.entry[HEADING_PATH / 4] = 10;
        s.entry[POINT_PATH / 4] = 10;
        s.set_path(10, [10.0, 0.0, 0.0], 0.0);
        s.set_entry_v(HEADING, [7.0, 0.0, 0.0]);
        s.set_entry_v(POINT, point);
        ModeWorld::new(s)
    };
    let mut world = make([9.0, 0.0, 0.0]);
    assert_eq!(world.run(), Ok((WALKING, 1.0)));
    assert_eq!(kind_of(&world), 1);
    // As far (or farther): done.
    for point in [[13.0f32, 0.0, 0.0], [5.0, 0.0, 0.0]] {
        let mut world = make(point);
        assert_eq!(world.run(), Ok((DONE, 1.0)));
        assert_eq!(kind_of(&world), 6);
    }
}

// --- kind 10 ---------------------------------------------------------------------------------------

#[test]
fn kind_10_skips_to_the_first_safe_path_point_short_of_the_head() {
    let mut s = ModeScript::new(10);
    for i in 0..100 {
        s.set_path(i, [i as f32, 1.0, 0.0], 0.0);
    }
    s.entry[HEADING_PATH / 4] = 20;
    s.entry[POINT_PATH / 4] = 30;
    // 21 and 22 unsafe, 23 safe.
    s.safe.extend([0, 0, 1]);
    s.distance = 3.0;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 0.0)));
    assert_eq!(world.calls, vec![ModeCall::Safe { point: v([21.0, 1.0, 0.0]) }, ModeCall::Safe { point: v([22.0, 1.0, 0.0]) }, ModeCall::Safe { point: v([23.0, 1.0, 0.0]) }]);
    let s = &world.script;
    assert_eq!(s.entry[HEADING_PATH / 4], 23);
    assert_eq!(s.entry_v(HEADING), [23.0, 1.0, 0.0]);
    assert_eq!(s.entry_v(AT), [23.0, 1.0, 0.0]);
    assert_eq!(s.entry[KIND / 4], 2);
    // Nothing safe before the head (48 .. 50, the head's own tested too): nothing moves.
    let mut s = ModeScript::new(10);
    s.entry[HEADING_PATH / 4] = 47;
    s.distance = 3.0;
    let before = s.entry;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 3.0)));
    assert_eq!(world.calls.len(), 3);
    assert_eq!(world.script.entry, before);
    // Safe at the head itself: still nothing (the head is the trail's end).
    let mut s = ModeScript::new(10);
    s.entry[HEADING_PATH / 4] = 49;
    s.safe.push_back(1);
    let before = s.entry;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((DONE, 1.0)));
    assert_eq!(world.script.entry, before);
}

// --- the game reading past what it has -------------------------------------------------------------

#[test]
fn a_path_index_off_the_trail_declines() {
    for kind in [0u32, 1, 3, 4, 10] {
        let mut s = ModeScript::new(kind);
        s.entry[POINT_PATH / 4] = 100;
        s.entry[HEADING_PATH / 4] = (-1i32) as u32;
        s.advances.push_back((0.0, [0.0; 3], -7));
        s.safe.push_back(1);
        s.lines.extend([clear(), clear(), clear(), clear()]);
        let mut world = ModeWorld::new(s);
        assert_eq!(world.run(), Err(Bad), "kind {kind}");
        assert!(world.calls.iter().any(|c| matches!(c, ModeCall::BadPath { .. })), "kind {kind}");
    }
    // The twins read no path point unless the two indices meet: below 0 they count up.
    let mut s = ModeScript::new(6);
    s.entry[HEADING_PATH / 4] = (-3i32) as u32;
    s.entry[POINT_PATH / 4] = 2;
    let mut world = ModeWorld::new(s);
    assert_eq!(world.run(), Ok((WALKING, 1.0)));
    // A kind past 10: calls nothing for it.
    assert_eq!(ModeWorld::new(ModeScript::new(11)).run(), Err(Bad));
}
