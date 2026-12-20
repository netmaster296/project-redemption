use crate::geometry::{add, length, normalize, r, scale, sub, w};
use crate::mesh::Checked;
use crate::move_to_point::MoveAction;
use crate::Vec3;

/// The action kinds the walk queues.
pub const RANDOM_WALK: u32 = 0x2d;
pub const WAIT: u32 = 0x1e;
pub const WAIT_AGAIN: f32 = 3.0;
pub const WAIT_IDLE: f32 = 15.0;
/// rand % 15 less 7: -7..7 m from home.
pub const SPREAD: i32 = 15;
pub const CENTRE: f64 = 7.0;
pub const FLOOR: f64 = 0.3f32 as f64;
pub const SHRINK: f64 = 0.75;
pub const SHORTEST: f64 = 1.0;
/// The counter's start (`mov, 0x14`).
pub const TRIES: i32 = 20;
/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// A parameter AddActionToFront gets: its type (1 int, 2 float, 3 object) and its word.
pub type Param = (u32, u32);

/// What the walk does, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum RandomWalkCall {
    /// The queue's head taken off (RemoveHead), destroyed and freed.
    DeleteHead,
    /// CSWSObject::AddActionToFront(kind, group, params).
    AddActionToFront { kind: u32, group: u16, params: Vec<Param> },
    /// The area's set to the creature's request.
    SetAreaWalker,
    /// CSWSCreature::AddMoveToPointActionToFront.
    AddMoveToFront(MoveAction),
}

/// What the walk reads of the game.
pub trait RandomWalkWorld {
    /// CServerExoApp::GetAreaByGameObjectID: the area's handle, 0 for none.
    fn area_by_id(&mut self, id: u32) -> Checked<u32>;
    fn queue_empty(&mut self) -> Checked<bool>;
    /// (the AI level).
    fn ai_level(&mut self) -> Checked<i32>;
    fn position(&mut self) -> Checked<Vec3>;
    /// A word of the request.
    fn request_word(&mut self, offset: usize) -> Checked<u32>;
    /// rand.
    fn rand(&mut self) -> Checked<i32>;
    /// CSWSArea::ComputeHeight(point, 1, 0, 0) on the area, stored.
    fn compute_height(&mut self, area: u32, point: Vec3) -> Checked<f32>;
    /// CSWSArea::TestDirectLine(from, to, &radius, height, 0, 0) on the area: its answer.
    fn test_direct_line(&mut self, area: u32, from: Vec3, to: Vec3, radius: f32, height: f32) -> Checked<i32>;
    /// Makes `call`.
    fn call(&mut self, call: RandomWalkCall) -> Checked<()>;
}

pub fn turn(way: Vec3) -> Vec3 {
    let cross = |v: Vec3| [r(w(v[2]) * 0.0 - w(v[1]) * 1.0), r(w(v[0]) * 1.0 - w(v[2]) * 0.0), r(w(v[1]) * 0.0 - w(v[0]) * 0.0)];
    let c = cross(way);
    let e = cross(c);
    [-e[0], -e[1], -e[2]]
}

/// on the node (group and words 0-3): 2 or 3.
pub fn random_walk<W: RandomWalkWorld + ?Sized>(world: &mut W, group: u16, words: [u32; 4]) -> Checked<u32> {
    let home = [f32::from_bits(words[0]), f32::from_bits(words[1]), f32::from_bits(words[2])];
    let area_id = words[3];
    let area = world.area_by_id(area_id)?;
    if area == 0 {
        return Ok(3);
    }
    while !world.queue_empty()? {
        world.call(RandomWalkCall::DeleteHead)?;
    }
    let again = vec![(2, words[0]), (2, words[1]), (2, words[2]), (3, area_id)];
    if world.ai_level()? <= 0 {
        world.call(RandomWalkCall::AddActionToFront { kind: RANDOM_WALK, group, params: again })?;
        world.call(RandomWalkCall::AddActionToFront { kind: WAIT, group, params: vec![(2, WAIT_IDLE.to_bits())] })?;
        return Ok(2);
    }
    world.call(RandomWalkCall::AddActionToFront { kind: RANDOM_WALK, group, params: again })?;
    world.call(RandomWalkCall::AddActionToFront { kind: WAIT, group, params: vec![(2, WAIT_AGAIN.to_bits())] })?;
    let mut point = [home[0], home[1], 0.0];
    let n = world.rand()?.wrapping_rem(SPREAD);
    point[0] = r((n as f64 - CENTRE) + w(point[0]));
    let n = world.rand()?.wrapping_rem(SPREAD);
    point[1] = r((n as f64 - CENTRE) + w(point[1]));
    point[2] = world.compute_height(area, point)?;
    let me = world.position()?;
    let mut way = sub(point, me);
    let full = length(way);
    let mut reach = full;
    let floor = r(w(full) * FLOOR);
    way = normalize(way);
    let mut tries = TRIES;
    world.call(RandomWalkCall::SetAreaWalker)?;
    loop {
        // Both copied through the FPU (fld, fstp).
        let radius = crate::walk::quiet(f32::from_bits(world.request_word(crate::pathfind::field::RADIUS)?));
        let height = crate::walk::quiet(f32::from_bits(world.request_word(crate::pathfind::field::HEIGHT)?));
        let me = world.position()?;
        if world.test_direct_line(area, me, point, radius, height)? == 1 {
            let action = MoveAction {
                group,
                goal: point,
                area: area_id,
                target: INVALID,
                run: 0,
                range: 0.0,
                timeout: 0.0,
                client_path: 0,
                client_id: 0,
                formation: 0,
                bits_7: 0,
                shorten: 1,
                bit_9: 0,
                offset: [0.0; 3],
                deadline: (0, 0),
                bit_10: 0,
            };
            world.call(RandomWalkCall::AddMoveToFront(action))?;
            return Ok(2);
        }
        reach = r(w(reach) * SHRINK);
        // `fld reach; fld floor; fcompp; test ah, 0x41; jne`: the turn when floor > reach.
        if floor > reach {
            world.rand()?;
            way = turn(way);
            reach = full;
        }
        point = add(me, scale(way, reach));
        if (reach as f64) < SHORTEST {
            return Ok(2);
        }
        let old = tries;
        tries = tries.wrapping_sub(1);
        if old < 0 {
            return Ok(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world whose lines are blocked a given number of times.
    struct Scripted {
        rands: Vec<i32>,
        blocked: usize,
        lines: usize,
        level: i32,
        queue: usize,
        calls: Vec<RandomWalkCall>,
    }

    impl RandomWalkWorld for Scripted {
        fn area_by_id(&mut self, id: u32) -> Checked<u32> {
            Ok(if id == 9 { 0x500 } else { 0 })
        }
        fn queue_empty(&mut self) -> Checked<bool> {
            Ok(self.queue == 0)
        }
        fn ai_level(&mut self) -> Checked<i32> {
            Ok(self.level)
        }
        fn position(&mut self) -> Checked<Vec3> {
            Ok([0.0, 0.0, 0.0])
        }
        fn request_word(&mut self, offset: usize) -> Checked<u32> {
            Ok(if offset == 4 { 0.5f32.to_bits() } else { 2.0f32.to_bits() })
        }
        fn rand(&mut self) -> Checked<i32> {
            Ok(if self.rands.is_empty() { 0 } else { self.rands.remove(0) })
        }
        fn compute_height(&mut self, _: u32, _: Vec3) -> Checked<f32> {
            Ok(0.25)
        }
        fn test_direct_line(&mut self, _: u32, _: Vec3, _: Vec3, _: f32, _: f32) -> Checked<i32> {
            self.lines += 1;
            Ok(if self.lines > self.blocked { 1 } else { 0 })
        }
        fn call(&mut self, call: RandomWalkCall) -> Checked<()> {
            if call == RandomWalkCall::DeleteHead {
                self.queue -= 1;
            }
            self.calls.push(call);
            Ok(())
        }
    }

    fn world(blocked: usize) -> Scripted {
        Scripted { rands: vec![14, 0], blocked, lines: 0, level: 1, queue: 2, calls: Vec::new() }
    }

    fn words(x: f32, y: f32) -> [u32; 4] {
        [x.to_bits(), y.to_bits(), 0, 9]
    }

    #[test]
    fn the_point_is_home_plus_rand_mod_15_less_7() {
        let mut w = world(0);
        assert_eq!(random_walk(&mut w, 3, words(100.0, 200.0)), Ok(2));
        // Two nodes deleted, the walk and the 3 s wait queued, the walker set, the move.
        assert_eq!(&w.calls[..2], &[RandomWalkCall::DeleteHead, RandomWalkCall::DeleteHead]);
        assert_eq!(w.calls[3], RandomWalkCall::AddActionToFront { kind: WAIT, group: 3, params: vec![(2, 3.0f32.to_bits())] });
        assert_eq!(w.calls[4], RandomWalkCall::SetAreaWalker);
        let RandomWalkCall::AddMoveToFront(m) = &w.calls[5] else { panic!("{:?}", w.calls) };
        assert_eq!((m.goal, m.area, m.target, m.shorten), ([107.0, 193.0, 0.25], 9, INVALID, 1));
    }

    #[test]
    fn idle_creatures_wait_fifteen_seconds() {
        let mut w = world(0);
        w.level = 0;
        assert_eq!(random_walk(&mut w, 3, words(1.0, 1.0)), Ok(2));
        assert_eq!(w.calls.last(), Some(&RandomWalkCall::AddActionToFront { kind: WAIT, group: 3, params: vec![(2, 15.0f32.to_bits())] }));
        assert_eq!(w.lines, 0);
        let mut w = world(0);
        assert_eq!(random_walk(&mut w, 3, [0, 0, 0, 8]), Ok(3));
    }

    #[test]
    fn the_line_is_tried_twenty_two_times_at_most() {
        // Far away (home 1000 m off), so the length stays above 1 m through every try.
        let mut w = world(usize::MAX);
        assert_eq!(random_walk(&mut w, 3, words(1000.0, 0.0)), Ok(2));
        assert_eq!(w.lines, 22);
        assert!(!w.calls.iter().any(|c| matches!(c, RandomWalkCall::AddMoveToFront(_))));
    }

    #[test]
    fn the_turns_give_a_level_way_back() {
        let way = normalize([0.6, -0.8, 0.0]);
        let t = turn(way);
        assert_eq!([t[0], t[1]], [way[0], way[1]]);
        // A way with height loses it: (x, y, z) -> (x, y, -(y·0 − x·0)·...): z becomes a zero.
        assert_eq!(turn([0.0, 0.0, 1.0]), [0.0, 0.0, -0.0]);
    }
}
