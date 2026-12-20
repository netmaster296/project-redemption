use std::collections::{HashMap, VecDeque};

use super::*;
use crate::creature_equip::Block;

const THIS: u32 = 0x1000;
const SERVER: u32 = 0x2000;
const INFO: u32 = 0x3000;
const PATHFIND: u32 = 0x3100;
const MODULE: u32 = 0x4000;
const AREA: u32 = 0x4100;
const TARGET: u32 = 0x5000;
const MANAGER: u32 = 0x6000;
const CLIENT: u32 = 0x6100;
const SERVER_APP: u32 = 0x6200;
const PARTY: u32 = 0x7000;

#[derive(Default)]
struct Fake {
    mem: HashMap<u32, u32>,
    globals: HashMap<u32, u32>,
    log: Vec<String>,
    lines: VecDeque<(i32, Option<[u32; 18]>)>,
    server: u32,
    debilitated: u32,
    blocked: u32,
    module: u32,
    friend: u32,
    safe: u32,
    safe_place: Option<[f32; 3]>,
}

impl Fake {
    /// A driven creature at `at` stepping to `to`, everything allowing the step.
    fn new(at: [f32; 3], to: [f32; 3]) -> Fake {
        let mut f = Fake { server: SERVER, module: MODULE, safe: 1, ..Fake::default() };
        f.globals.insert(crate::creature_state::APP_MANAGER, MANAGER);
        f.globals.insert(UP, 0.0f32.to_bits());
        f.globals.insert(UP + 4, 0.0f32.to_bits());
        f.globals.insert(UP + 8, 1.0f32.to_bits());
        f.poke(MANAGER, 4, CLIENT);
        f.poke(MANAGER, 8, SERVER_APP);
        f.poke(THIS, 4, 0x11);
        f.set3(THIS, 0x24, at);
        f.set3(THIS, 0x30, [0.0, 1.0, 0.0]);
        f.poke(THIS, 0x3c0, 1);
        f.set3(TARGET, 0, to);
        f.poke(SERVER, 0x380, INFO);
        f.poke(SERVER, 0x1114, 0xffff);
        f.poke(INFO, 4, 0.5f32.to_bits());
        f.poke(PATHFIND, 0x14, 1.8f32.to_bits());
        f.poke(MODULE, 0x48, AREA);
        f
    }

    fn set3(&mut self, object: u32, offset: u32, v: [f32; 3]) {
        for (k, x) in v.iter().enumerate() {
            self.poke(object, offset + 4 * k as u32, x.to_bits());
        }
    }

    fn get3(&self, object: u32, offset: u32) -> [f32; 3] {
        [0, 4, 8].map(|k| f32::from_bits(self.peek(object, offset + k)))
    }

    fn calls(&self, name: &str) -> usize {
        self.log.iter().filter(|l| l.starts_with(name)).count()
    }
}

impl Block for Fake {
    fn dword(&self, o: usize) -> u32 {
        self.peek(THIS, o as u32)
    }
    fn set_dword(&mut self, o: usize, v: u32) {
        self.poke(THIS, o as u32, v);
    }
}

impl Mem for Fake {
    fn this(&self) -> u32 {
        THIS
    }
    fn peek(&self, object: u32, offset: u32) -> u32 {
        self.mem.get(&object.wrapping_add(offset)).copied().unwrap_or(0)
    }
    fn poke(&mut self, object: u32, offset: u32, value: u32) {
        self.mem.insert(object.wrapping_add(offset), value);
    }
    fn global(&self, address: u32) -> u32 {
        self.globals.get(&address).copied().unwrap_or(0)
    }
    fn exo_text(&self, _: u32) -> String {
        String::new()
    }
}

fn v(b: Bits3) -> [f32; 3] {
    b.map(f32::from_bits)
}

impl StepHost for Fake {
    fn server_creature(&mut self) -> u32 {
        self.log.push("GetServerCreature".into());
        self.server
    }
    fn is_debilitated(&mut self, _: u32, flag: u32) -> u32 {
        self.log.push(format!("IsDebilitated {flag}"));
        self.debilitated
    }
    fn drive_animation_blocked(&mut self) -> u32 {
        self.log.push("IsDriveAnimationBlocked".into());
        self.blocked
    }
    fn object_area(&mut self, _: u32) -> u32 {
        self.log.push("GetArea".into());
        0x9000
    }
    fn own_set_position(&mut self, position: Bits3) {
        self.log.push(format!("SetPosition {:?}", v(position)));
        self.set3(THIS, 0x24, v(position));
    }
    fn client_module(&mut self, app: u32) -> u32 {
        assert_eq!(app, CLIENT);
        self.log.push("GetModule".into());
        self.module
    }
    fn party(&mut self, _: u32) -> u32 {
        self.log.push("GetSWParty".into());
        PARTY
    }
    fn pathfind_information(&mut self, app: u32, id: u32) -> u32 {
        assert_eq!((app, id), (SERVER_APP, 0x11));
        self.log.push("GetCreaturePathfindInformation".into());
        PATHFIND
    }
    fn creature_by_id(&mut self, _: u32, id: u32) -> u32 {
        self.log.push(format!("GetCreatureByGameObjectID {id:#x}"));
        self.friend
    }
    fn update_subareas_on_move_to(&mut self, _: u32, _: u32, from: Bits3, to: Bits3) {
        self.log.push(format!("UpdateSubareasOnMoveTo {:?} {:?}", v(from), v(to)));
    }
    fn update_player_position(&mut self, _: u32, id: u32, position: Bits3, _: Bits3) {
        self.log.push(format!("UpDatePlayerPosition {id:#x} {:?}", v(position)));
    }
    fn test_direct_line(&mut self, area: u32, id: u32, start: Bits3, end: Bits3, radius: f32, height: f32, flag: u32, hit: &mut [u32; 18]) -> i32 {
        assert_eq!((area, id, radius, height, flag), (AREA, 0x11, 0.5, 1.8, 1));
        self.log.push(format!("TestDirectLine {:?} {:?}", v(start), v(end)));
        let (code, written) = self.lines.pop_front().unwrap_or((1, None));
        if let Some(w) = written {
            *hit = w;
        }
        code
    }
    fn bump_friends(&mut self, creature: u32, friend: u32, _: Bits3, _: Bits3) {
        assert_eq!(creature, SERVER);
        self.log.push(format!("BumpFriends {friend:#x}"));
    }
    fn test_safe_location_point(&mut self, _: u32, _: Bits3, pathfind: u32) -> u32 {
        assert_eq!(pathfind, PATHFIND);
        self.log.push("TestSafeLocationPoint".into());
        self.safe
    }
    fn compute_safe_location(&mut self, _: u32, _: Bits3, range: f32, _: u32, flag: u32, out: u32) {
        assert_eq!((range, flag, out), (-1.01, 1, THIS + 0x24));
        self.log.push("ComputeSafeLocation".into());
        if let Some(p) = self.safe_place {
            self.set3(out, 0, p);
        }
    }
    fn compute_z_value(&mut self, area: u32, _: Bits3, z: f32, d: u32) -> u32 {
        assert_eq!((area, d), (AREA, 0));
        self.log.push("ComputeZValue".into());
        (z + 0.25).to_bits()
    }
    fn yaw(&mut self, _: Bits3) -> f32 {
        self.log.push("Yaw".into());
        12.5
    }
    fn process_point(&mut self, follow: u32, point: Bits3, yaw: f32, radius: f32) {
        assert_eq!((follow, yaw, radius), (PARTY + 0x2dc, 12.5, 0.5));
        self.log.push(format!("ProcessPoint {:?}", v(point)));
    }
    fn server_module(&mut self, _: u32) -> u32 {
        self.log.push("CServerExoApp::GetModule".into());
        0
    }
    fn module_area(&mut self, _: u32) -> u32 {
        self.log.push("CSWSModule::GetArea".into());
        0xa000
    }
    fn closest_path_point(&mut self, _: u32, _: Bits3) -> (u32, u32) {
        self.log.push("ClosestPathPoint".into());
        (0, 0)
    }
    fn compute_height(&mut self, _: u32, _: u32, _: Bits3, _: u32) -> f32 {
        self.log.push("ComputeHeight".into());
        0.0
    }
    fn room_index(&mut self, _: u32, _: Bits3, _: u32) -> u32 {
        self.log.push("internal".into());
        0
    }
    fn room(&mut self, _: u32, _: u32) -> u32 {
        self.log.push("internal".into());
        0
    }
    fn face_at(&mut self, _: u32, _: Bits3, _: u32, _: Bits3) -> u32 {
        unreachable!()
    }
    fn face_vertices(&mut self, _: u32, _: u32, _: u32) -> (u32, u32, u32) {
        unreachable!()
    }
    fn vertex(&mut self, _: u32, _: u32) {
        unreachable!()
    }
    fn clear_line_of_sight(&mut self, _: u32, from: Bits3, to: Bits3, a: u32, b: u32, c: u32, d: u32, e: u32) {
        assert_eq!((a, b, c, d, e), (0, INVALID, INVALID, 0, 0));
        self.log.push(format!("ClearLineOfSight {:?} {:?}", v(from), v(to)));
    }
    fn line_hit_init(&mut self, _: u32) {
        unreachable!()
    }
    fn line_face(&mut self, _: u32, _: Bits3, _: Bits3) -> u32 {
        unreachable!()
    }
    fn remove_drawable_square(&mut self, id: u32) {
        self.log.push(format!("AurRemoveDrawableSquare {id}"));
    }
    fn add_drawable_square(&mut self, _: [Bits3; 4], colour: u32, file: u32, line: u32) -> u32 {
        assert_eq!((file, line), (SQUARE_FILE, SQUARE_LINE));
        self.log.push(format!("AurAddDrawableSquare {colour:#x}"));
        40
    }
    fn sprintf(&mut self, format: u32, args: &[u32]) {
        assert_eq!((format, args.len()), (TRACE_FORMAT, 12));
        self.log.push("sprintf".into());
    }
    fn set_global(&mut self, address: u32, value: u32) {
        self.globals.insert(address, value);
    }
}

/// A wall's CWalkHitInfo: kind 1, the stop point, the slide normal, the detail.
fn wall(stop: [f32; 3], normal: [f32; 3], detail: u32) -> [u32; 18] {
    let mut w = tsl_walkmesh::WalkHitInfo::new().to_words();
    w[hit::KIND] = 1;
    for k in 0..3 {
        w[hit::STOP + k] = stop[k].to_bits();
        w[hit::NORMAL + k] = normal[k].to_bits();
        w[hit::FACE_NORMAL + k] = normal[k].to_bits();
    }
    w[hit::DETAIL] = detail;
    w
}

#[test]
fn the_gates_answer_1_and_move_nothing() {
    let at = [1.0, 2.0, 0.0];
    for (what, set) in [
        ("debilitated", (|f: &mut Fake| f.debilitated = 1) as fn(&mut Fake)),
        ("restricted", |f| f.poke(SERVER, 0x1114, 0xfffd)),
        ("blocked", |f| f.blocked = 1),
        ("not driven", |f| f.poke(THIS, 0x3c0, 2)),
        ("no module", |f| f.module = 0),
        ("no area", |f| f.poke(MODULE, 0x48, 0)),
    ] {
        let mut f = Fake::new(at, [1.2, 2.0, 0.0]);
        set(&mut f);
        assert_eq!(set_precalculated_position(&mut f, TARGET), 1, "{what}");
        assert_eq!(f.calls("TestDirectLine"), 0, "{what}");
        assert_eq!(f.get3(THIS, 0x24), at, "{what}");
        assert_eq!(f.peek(THIS, 0x1e4), 0, "{what}");
    }
    // Without a server creature IsDebilitated and the flags are not asked.
    let mut f = Fake::new(at, [1.2, 2.0, 0.0]);
    f.server = 0;
    f.blocked = 1;
    set_precalculated_position(&mut f, TARGET);
    assert_eq!(f.log, ["GetServerCreature", "IsDriveAnimationBlocked"]);
}

#[test]
fn a_clear_step_goes_there_in_order() {
    let mut f = Fake::new([1.0, 2.0, 0.5], [1.25, 2.0, 0.5]);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    assert_eq!(
        f.log,
        [
            "GetServerCreature",
            "IsDebilitated 0",
            "IsDriveAnimationBlocked",
            "GetModule",
            "GetCreaturePathfindInformation",
            "TestDirectLine [1.0, 2.0, 0.5] [1.25, 2.0, 0.5]",
            "ComputeZValue",
            "UpdateSubareasOnMoveTo [1.0, 2.0, 0.5] [1.25, 2.0, 0.75]",
            "SetPosition [1.25, 2.0, 0.75]",
            "UpDatePlayerPosition 0x11 [1.25, 2.0, 0.75]",
            "GetSWParty",
            "Yaw",
            "ProcessPoint [1.25, 2.0, 0.75]",
        ]
    );
    assert_eq!(f.get3(THIS, 0x1e4), [1.25, 2.0, 0.75]);
    assert_eq!(f.peek(PATHFIND, 0x30), INVALID);
}

#[test]
fn a_wall_slides_the_target_along_it() {
    // Walking +x into a wall whose normal is -x: the target keeps only its part along the wall (y).
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
    f.lines.push_back((-1, Some(wall([0.5, 0.25, 0.0], [-1.0, 0.0, 0.0], 1))));
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    // The target (1, 0.5) is farther than the stop (0.5, 0.25): it less n * dot(target - stop, n) = (0.5, 0.5).
    assert_eq!(f.log.iter().filter(|l| l.starts_with("TestDirectLine")).nth(1).unwrap(), "TestDirectLine [0.0, 0.0, 0.0] [0.5, 0.5, 0.0]");
    assert_eq!(f.get3(THIS, 0x1e4), [0.5, 0.5, 0.25]);
}

#[test]
fn a_target_nearer_than_the_stop_slides_the_other_way() {
    // the game's other branch: dot(stop - target, n) (not target - stop).
    let mut f = Fake::new([0.0, 0.0, 0.0], [0.25, 0.125, 0.0]);
    f.lines.push_back((-1, Some(wall([0.5, 0.25, 0.0], [-1.0, 0.0, 0.0], 1))));
    set_precalculated_position(&mut f, TARGET);
    // dot((0.5, 0.25) - (0.25, 0.125), (-1, 0)) = -0.25: the target less n * -0.25 = (0, 0.125); the other
    // branch's dot(target - stop, n) would have given (0.5, 0.125).
    let second = f.log.iter().filter(|l| l.starts_with("TestDirectLine")).nth(1).unwrap().clone();
    assert_eq!(second, "TestDirectLine [0.0, 0.0, 0.0] [0.0, 0.125, 0.0]");
}

#[test]
fn a_corner_slides_six_hundredths_across() {
    // Detail 2 (a corner): pos ± 0.06 × (up × way), by the side the hit's normal faces.
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    f.lines.push_back((-1, Some(wall([0.5, 0.0, 0.0], [-1.0, 0.0, 0.0], 2))));
    set_precalculated_position(&mut f, TARGET);
    // way (1, 0, 0): up × way = (0, 1, 0); side (-n.y, n.x) = (0, -1) · way = 0: at most zero, so pos + across.
    let second = f.log.iter().filter(|l| l.starts_with("TestDirectLine")).nth(1).unwrap().clone();
    assert_eq!(second, format!("TestDirectLine [0.0, 0.0, 0.0] {:?}", [0.0, SIDE_SLIDE, 0.0]));
}

#[test]
fn six_tries_at_most_then_refused() {
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
    for _ in 0..10 {
        f.lines.push_back((-2, Some(wall([0.4, 0.2, 0.0], [-1.0, 0.0, 0.0], 1))));
    }
    assert_eq!(set_precalculated_position(&mut f, TARGET), 0);
    assert_eq!(f.calls("TestDirectLine"), TRIES as usize);
    assert_eq!(f.calls("ComputeZValue"), 0);
    assert_eq!(f.peek(THIS, 0x1e4), 0);
    // A hit of kind 0 leaves the target: the same line six times.
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
    for _ in 0..10 {
        f.lines.push_back((-1, None));
    }
    assert_eq!(set_precalculated_position(&mut f, TARGET), 0);
    assert_eq!(f.log.iter().filter(|l| *l == "TestDirectLine [0.0, 0.0, 0.0] [1.0, 0.5, 0.0]").count(), 6);
    // Off the walkmesh (0) ends at once.
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
    f.lines.push_back((0, None));
    assert_eq!(set_precalculated_position(&mut f, TARGET), 0);
    assert_eq!(f.calls("TestDirectLine"), 1);
}

#[test]
fn a_creature_in_the_way_is_bumped_then_the_place_made_safe() {
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    f.friend = 0x8800;
    f.safe = 0;
    f.safe_place = Some([0.0, -0.5, 0.0]);
    let mut creature = tsl_walkmesh::WalkHitInfo::new().to_words();
    creature[hit::OBJECT] = 0x33;
    f.lines.extend([(-3, Some(creature)), (-3, None), (1, None)]);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    let names: Vec<&str> = f.log.iter().map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(
        &names[5..13],
        ["TestDirectLine", "GetCreatureByGameObjectID", "BumpFriends", "TestDirectLine", "GetArea", "TestSafeLocationPoint", "GetArea", "ComputeSafeLocation"]
    );
    assert!(f.log.contains(&"GetCreatureByGameObjectID 0x33".to_string()));
    // The third line starts from the safe place ComputeSafeLocation wrote into.
    assert_eq!(f.log[13], "TestDirectLine [0.0, -0.5, 0.0] [1.0, 0.0, 0.0]");
    // No friend found: no bump, the hit (kind 0) leaves the target, the next try.
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    f.lines.extend([(-3, None), (1, None)]);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    assert_eq!((f.calls("BumpFriends"), f.calls("TestDirectLine")), (0, 2));
}

#[test]
fn a_side_that_turned_back_ends_the_tries_unless_it_is_a_corner() {
    // First try: a wall facing -x. Second: one facing +x (turned the other way, seen from back): with detail 1 the
    // tries end (refused); with detail 2 the 0.03 slide past the corner by the face's normal.
    let first = wall([0.4, 0.0, 0.0], [-1.0, 0.0, 0.0], 1);
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.2, 0.0]);
    let mut second = wall([0.4, 0.1, 0.0], [0.0, 1.0, 0.0], 1);
    // up × n: for n = (-1, 0, 0) (0, -1, 0); for (0, 1, 0) (-1, 0, 0); back = -(way): dot signs differ.
    second[hit::NORMAL] = 1.0f32.to_bits();
    second[hit::NORMAL + 1] = 0.0f32.to_bits();
    f.lines.extend([(-1, Some(first)), (-1, Some(second))]);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 0);
    assert_eq!(f.calls("TestDirectLine"), 2);
    let mut f = Fake::new([0.0, 0.0, 0.0], [1.0, 0.2, 0.0]);
    second[hit::DETAIL] = 2;
    f.lines.extend([(-1, Some(first)), (-1, Some(second))]);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    assert_eq!(f.calls("TestDirectLine"), 3);
}

#[test]
fn the_developer_switches() {
    let mut f = Fake::new([0.0, 0.0, 0.0], [0.5, 0.0, 0.0]);
    f.globals.insert(DEV_PATH_POINT, 1);
    f.globals.insert(DEV_LINE_OF_SIGHT, 1);
    f.globals.insert(DEV_SQUARES, 1);
    f.globals.insert(SQUARES + 8, 77);
    f.set3(SERVER, 0x94, [1.0, 2.0, 3.0]);
    f.set3(SERVER, 0xa0, [0.0, 1.0, 0.0]);
    f.mem.insert(0xa000 + 0x260, 0xb000);
    assert_eq!(set_precalculated_position(&mut f, TARGET), 1);
    // The server area's gets the pathfinding information; the eye 1.5 m up, the look 2 m along the facing.
    assert_eq!(f.peek(0xa000, 0x1b0), INFO);
    assert!(f.log.contains(&"ClearLineOfSight [1.0, 2.0, 4.5] [1.0, 4.0, 4.5]".to_string()));
    // The old square let go, the new one drawn with the first try's colour, its id kept at the try's index.
    assert!(f.log.contains(&"AurRemoveDrawableSquare 77".to_string()));
    assert_eq!(f.globals[&(SQUARES + 8)], u32::MAX);
    assert!(f.log.contains(&format!("AurAddDrawableSquare {:#x}", ((0x1e * 0xffu32) << 16) | 0x0100_0000)));
    assert_eq!(f.globals[&(SQUARES + 4)], 40);
}
