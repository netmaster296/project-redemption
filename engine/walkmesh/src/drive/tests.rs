//! The drive's branches over a scripted world on test_mesh's two rooms: the calls and their
//! order, what is written where. The floats are pinned against the engine by walkmesh-reference
//! `--drive` (the whole handler over prepared creatures in the install's areas).

use super::*;
use crate::safe::Creature;
use crate::statics::StaticBox;
use crate::{Area, WalkHitInfo, test_mesh};

struct Crowd(Vec<(u32, Creature)>);

impl AreaObjects for Crowd {
    fn count(&self) -> usize {
        self.0.len()
    }

    fn id(&self, index: usize) -> u32 {
        self.0[index].0
    }

    fn x(&self, id: u32) -> Option<f32> {
        self.0.iter().find(|c| c.0 == id).map(|c| c.1.position[0])
    }

    fn creature(&self, id: u32) -> Option<Creature> {
        self.0.iter().find(|c| c.0 == id).map(|c| c.1)
    }

    fn no_doors_or_placeables(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: u32) -> Checked<bool> {
        Ok(true)
    }

    fn no_doors_or_placeables_near(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> Checked<bool> {
        Ok(true)
    }
}

impl Statics for Crowd {
    fn box_count(&self) -> usize {
        0
    }

    fn static_box(&self, _: usize) -> StaticBox {
        StaticBox { min: [0.0; 3], max: [0.0; 3], id: INVALID }
    }

    fn door(&self, _: u32) -> Option<Option<u8>> {
        None
    }

    fn walkmesh_clear(&self, _: u32, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: Option<&mut WalkHitInfo>) -> Checked<bool> {
        Ok(true)
    }
}

const ME: u32 = 0x42;

struct Mock {
    area: Area,
    crowd: Crowd,
    info: Vec<u32>,
    position: Vec3,
    facing: Vec3,
    animation: u32,
    elapsed: u32,
    factor: f32,
    ff0: u32,
    point: Option<[f32; 2]>,
    door: Option<(u32, bool, u8)>,
    calls: Vec<String>,
}

impl Mock {
    fn new(position: Vec3) -> Mock {
        let mut info = vec![0u32; 0x278 / 4];
        info[field::RADIUS / 4] = 0.25f32.to_bits();
        info[field::PERSONAL_SPACE / 4] = 0.3f32.to_bits();
        info[field::HEIGHT / 4] = 2.0f32.to_bits();
        info[field::CREATURE / 4] = ME;
        info[field::IGNORE / 4] = INVALID;
        info[field::IGNORE / 4 + 1] = INVALID;
        info[field::OBJECT / 4] = INVALID;
        Mock {
            area: test_mesh::two_rooms(),
            crowd: Crowd(Vec::new()),
            info,
            position,
            facing: [1.0, 0.0, 0.0],
            animation: animation::READY,
            elapsed: 0,
            factor: 1.0,
            ff0: 0,
            point: None,
            door: None,
            calls: Vec::new(),
        }
    }

    fn f(&self, offset: usize) -> f32 {
        f32::from_bits(self.info[offset / 4])
    }

    fn called(&self, what: &str) -> bool {
        self.calls.iter().any(|c| c.starts_with(what))
    }
}

impl DriveWorld for Mock {
    type Rooms = Area;
    type Objects = Crowd;

    fn rooms(&self) -> &Area {
        &self.area
    }

    fn objects(&self) -> &Crowd {
        &self.crowd
    }

    fn surface_walk(&self, material: u32) -> Option<i32> {
        Some(self.area.materials.walk(material))
    }

    fn dead(&mut self) -> u32 {
        0
    }

    fn party_member(&mut self) -> bool {
        false
    }

    fn current_hit_points(&mut self) -> i16 {
        10
    }

    fn in_area(&mut self) -> bool {
        true
    }

    fn id(&mut self) -> u32 {
        ME
    }

    fn area_id(&mut self) -> u32 {
        0x7e00_0001
    }

    fn position(&mut self) -> Vec3 {
        self.position
    }

    fn facing(&mut self) -> Vec3 {
        self.facing
    }

    fn animation(&mut self) -> u32 {
        self.animation
    }

    fn elapsed(&mut self) -> u32 {
        self.elapsed
    }

    fn flag_ff0(&mut self) -> u32 {
        self.ff0
    }

    fn factor(&mut self) -> f32 {
        self.factor
    }

    fn set_factor(&mut self, factor: f32) {
        self.factor = factor;
    }

    fn set_driving(&mut self, value: u32) {
        self.calls.push(format!("driving {value}"));
    }

    fn walk_speed(&mut self) -> f32 {
        1750.0
    }

    fn run_speed(&mut self) -> f32 {
        5400.0
    }

    fn info(&self, offset: usize) -> u32 {
        self.info[offset / 4]
    }

    fn set_info(&mut self, offset: usize, value: u32) {
        self.info[offset / 4] = value;
    }

    fn drive_point(&mut self) -> Checked<Option<[f32; 2]>> {
        Ok(self.point)
    }

    fn set_drive_point(&mut self, point: [f32; 2]) {
        self.point = Some(point);
    }

    fn area_walker(&mut self) -> Option<Walker> {
        Some(own_walker(self))
    }

    fn area_walker_is_own(&mut self) {
        self.calls.push("own walker".into());
    }

    fn set_position(&mut self, position: Vec3) {
        self.calls.push(format!("position {position:?}"));
        self.position = position;
    }

    fn set_orientation(&mut self, facing: Vec3) {
        self.calls.push(format!("facing {facing:?}"));
        self.facing = facing;
    }

    fn set_animation(&mut self, animation: u32) {
        self.calls.push(format!("animation {animation:#x}"));
        self.animation = animation;
    }

    fn creature_exists(&mut self, id: u32) -> bool {
        self.crowd.0.iter().any(|c| c.0 == id)
    }

    fn bump_friends(&mut self, friend: u32, _from: Vec3, _to: Vec3) {
        self.calls.push(format!("bump {friend:#x}"));
    }

    fn terminate_client_path(&mut self, path: u32) {
        self.calls.push(format!("terminate {path}"));
    }

    fn queue_drive(&mut self, group: u16, params: [u32; 7]) {
        self.calls.push(format!("queue {group:#x} {params:x?}"));
    }

    fn close_gui_panels(&mut self) {
        self.calls.push("close gui".into());
    }

    fn update_subareas(&mut self, _from: Vec3, _to: Vec3) {
        self.calls.push("subareas".into());
    }

    fn door_crossed(&mut self, _from: Vec3, _to: Vec3) -> Checked<u32> {
        Ok(self.door.map_or(INVALID, |d| d.0))
    }

    fn door(&mut self, id: u32) -> Option<(bool, u8)> {
        self.door.filter(|d| d.0 == id).map(|d| (d.1, d.2))
    }

    fn post_clicked(&mut self, creature: u32, door: u32) {
        self.calls.push(format!("clicked {creature:#x} {door:#x}"));
    }
}

fn node(x: f32, y: f32, angle: u32, keys: u32, steps: u32) -> DriveNode {
    DriveNode { group: 0xffff, params: [x.to_bits(), y.to_bits(), angle, 7, keys, steps, 1] }
}

#[test]
fn the_keys_pick_the_animation_and_running() {
    use animation::*;
    assert_eq!(keys_animation(0), (RUN, false));
    assert_eq!(keys_animation(key::FORWARD), (WALK, false));
    assert_eq!(keys_animation(key::BACKWARD), (WALK_BACKWARDS, false));
    assert_eq!(keys_animation(key::RUN), (RUN, true));
    assert_eq!(keys_animation(key::STRAFE_LEFT), (STRAFE_LEFT, false));
    assert_eq!(keys_animation(key::STRAFE_RIGHT), (STRAFE_RIGHT, false));
    assert_eq!(keys_animation(key::FORWARD | key::STRAFE_LEFT), (WALK_LEFT, false));
    assert_eq!(keys_animation(key::FORWARD | key::STRAFE_RIGHT), (WALK_RIGHT, false));
    assert_eq!(keys_animation(key::RUN | key::STRAFE_LEFT), (RUN_LEFT, true));
    assert_eq!(keys_animation(key::RUN | key::STRAFE_LEFT | key::STRAFE_RIGHT), (RUN_LEFT, true));
    // Backward strafing walks backwards; left wins over right.
    assert_eq!(keys_animation(key::BACKWARD | key::STRAFE_RIGHT), (WALK_BACKWARDS, false));
    assert_eq!(keys_animation(key::STRAFE_LEFT | key::STRAFE_RIGHT), (STRAFE_LEFT, false));
}

#[test]
fn a_fresh_forward_drive_faces_the_heading_and_plans_the_step_ahead() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    // Heading 90 degrees: +y. The client's point is where the creature stands.
    let mut n = node(1.5, 1.5, 900, key::FORWARD, 2);
    let answer = ai_action_drive(&mut m, &mut n).unwrap();
    // No time elapsed: the walk waits.
    assert_eq!(answer, IN_PROGRESS);
    assert_eq!(n.params[param::FRESH], 0);
    assert_eq!(n.params[param::STEPS], 2);
    let [c, s] = heading(900);
    assert_eq!(m.facing, normalize([c, s, 0.0]));
    // 1.75 m/s for 400 ms: 0.7 m along +y, on the walkmesh.
    let p = m.point.unwrap();
    assert_eq!(p[0], 1.5);
    assert!((p[1] - 2.2).abs() < 1e-5, "{p:?}");
    assert_eq!(m.info[field::SMOOTH_COUNT / 4], 2);
    assert_eq!(m.info[STATE / 4], 1);
    assert_eq!(m.info[CREATURE / 4], ME);
    assert_eq!(m.info[TARGET / 4], INVALID);
    assert_eq!(m.info[AREA / 4], 0x7e00_0001);
    assert_eq!(m.info[CLIENT_PATH / 4], 7);
    assert_eq!([m.f(GOAL), m.f(GOAL + 4)], p);
    assert_eq!([m.f(START), m.f(START + 4), m.f(START + 8)], [1.5, 1.5, 0.0]);
    assert_eq!(m.factor, 1.0);
    assert!(!m.called("own walker"), "the creature stands at the client's point");
    assert_eq!(m.calls.last().unwrap(), "animation 0x2712");
}

#[test]
fn the_step_walks_the_elapsed_time_and_at_the_point_queues_the_next() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    let mut n = node(1.5, 1.5, 900, key::FORWARD, 2);
    ai_action_drive(&mut m, &mut n).unwrap();
    // 100 ms at 1.75 m/s: 0.175 m on.
    m.elapsed = 100;
    m.calls.clear();
    assert_eq!(ai_action_drive(&mut m, &mut n).unwrap(), IN_PROGRESS);
    assert!((m.position[1] - 1.675).abs() < 1e-5, "{:?}", m.position);
    assert_eq!(m.calls, ["driving 1", "animation 0x2712", "close gui", "subareas", &format!("position {:?}", m.position)]);
    // A long update reaches the point: another drive from there, one step fewer.
    m.elapsed = 1000;
    m.calls.clear();
    assert_eq!(ai_action_drive(&mut m, &mut n).unwrap(), COMPLETE);
    assert_eq!([m.position[0], m.position[1]], m.point.unwrap());
    let queued = m.calls.last().unwrap();
    let x = m.position[0].to_bits();
    let y = m.position[1].to_bits();
    let angle = u32::from(requeued_angle(m.facing));
    assert_eq!(queued, &format!("queue 0xffff {:x?}", [x, y, angle, 7, 1, 1, 1]));
    // The last step stands the creature.
    let mut last = n;
    last.params[param::STEPS] = 1;
    m.calls.clear();
    assert_eq!(ai_action_drive(&mut m, &mut last).unwrap(), COMPLETE);
    assert_eq!(m.calls[m.calls.len() - 2..], ["driving 0".to_string(), "animation 0x2710".to_string()]);
}

#[test]
fn a_creature_in_the_way_fails_the_step_and_moves_nothing() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    let mut n = node(1.5, 1.5, 900, key::FORWARD, 2);
    ai_action_drive(&mut m, &mut n).unwrap();
    m.crowd.0.push((0x77, Creature { position: [1.5, 1.8, 0.0], personal_space: 0.3, passed_over: false }));
    m.elapsed = 100;
    let before = m.position;
    assert_eq!(step_along(&mut m, false).unwrap(), FAILED);
    assert_eq!(m.position, before);
}

#[test]
fn an_open_linked_door_crossed_is_clicked() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    m.point = Some([1.5, 2.5]);
    m.elapsed = 100;
    m.door = Some((0x99, true, 1));
    assert_eq!(step_along(&mut m, false).unwrap(), FAILED);
    assert!(m.called("clicked 0x42 0x99"));
    // A closed one is walked through (its walkmesh is the TestDirectLine's business).
    m.calls.clear();
    m.door = Some((0x99, true, 0));
    assert_eq!(step_along(&mut m, false).unwrap(), IN_PROGRESS);
    assert!(!m.called("clicked"));
}

#[test]
fn no_step_ends_the_clients_path_and_stands_the_creature() {
    // Towards the non-walkable square at (2, 2) from 0.3 m below it: the straight step fails,
    // the halving finds part of it, and the steps left go down by one.
    let mut m = Mock::new([2.5, 1.7, 0.0]);
    let mut n = node(2.5, 1.7, 900, key::FORWARD, 2);
    let answer = ai_action_drive(&mut m, &mut n).unwrap();
    assert_eq!(answer, IN_PROGRESS);
    let p = m.point.unwrap();
    assert!(p[1] > 1.7 && p[1] < 2.0, "{p:?}");
    assert_eq!(n.params[param::STEPS], 1);
    assert_eq!(m.factor, 1.0);
    // Off the walkmesh entirely: nothing passes.
    let mut m = Mock::new([-5.0, -5.0, 0.0]);
    let mut n = node(-5.0, -5.0, 900, key::FORWARD, 2);
    assert_eq!(ai_action_drive(&mut m, &mut n).unwrap(), FAILED);
    assert_eq!(m.calls[m.calls.len() - 3..], ["terminate 7".to_string(), "driving 0".into(), "animation 0x2710".into()]);
    assert_eq!(m.info[CLIENT_PATH / 4], 7);
}

#[test]
fn a_creature_far_from_the_clients_point_is_put_there() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    let mut n = node(1.5, 0.5, 0, 0, 2);
    ai_action_drive(&mut m, &mut n).unwrap();
    assert!(m.called("own walker"));
    assert_eq!([m.position[0], m.position[1]], [1.5, 0.5]);
}

#[test]
fn the_ff0_creature_walks_when_both_keys_say_run_and_queues_no_backward_key() {
    let mut m = Mock::new([1.5, 1.5, 0.0]);
    m.ff0 = 1;
    let mut n = node(1.5, 1.5, 900, key::RUN, 2);
    ai_action_drive(&mut m, &mut n).unwrap();
    assert_eq!(m.calls.last().unwrap(), "animation 0x2712");
    assert!(add_drive_action(&mut m, DriveAction { group: 3, point: [1.0, 2.0, 3.0], angle: 5, client_path: 9, keys: 0x13, steps: 1 }));
    assert_eq!(m.calls.last().unwrap(), &format!("queue 0x3 {:x?}", [1.0f32.to_bits(), 2.0f32.to_bits(), 5, 9, 0x11, 1, 1]));
}

#[test]
fn the_requeued_heading_is_truncated_tenths_of_a_degree() {
    // 57.2957763671875 is a little under 180 / pi: a quarter turn is 89.999995 degrees, so a
    // drive heading north queues its next step at 89 degrees.
    assert_eq!(requeued_angle([1.0, 0.0, 0.0]), 0);
    assert_eq!(requeued_angle([0.0, 1.0, 0.0]), 890);
    // atan2(+0, -1) = pi: 179.99999 degrees; atan2(-0, -1) = -pi: 180.00001 after the 360.
    assert_eq!(requeued_angle([-1.0, 0.0, 0.0]), 1790);
    assert_eq!(requeued_angle([-1.0, -0.0, 0.0]), 1800);
    assert_eq!(requeued_angle([0.0, -1.0, 0.0]), 2700);
}
