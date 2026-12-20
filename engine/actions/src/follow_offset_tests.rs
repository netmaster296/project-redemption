use super::*;
use crate::interact::{Creature, Flag, MoveToPoint, Object};

const ME: u32 = 0x10;
const LEADER: u32 = 0x20;

struct World {
    objects: Vec<Object>,
    party: bool,
    dead: bool,
    hp: i16,
    last: Vec3,
    turn: [f32; 4],
    range: f32,
    shortcut: bool,
    calls: Vec<Call>,
}

fn object(id: u32, position: Vec3) -> Object {
    Object { id, kind: 5, area: 0x7f00_0004, position, facing: [1.0, 0.0, 0.0], creature: true, door: false, placeable: false, item: false, commandable: true }
}

impl World {
    fn new() -> World {
        World {
            objects: vec![object(ME, [1.0, 1.0, 0.0]), object(LEADER, [5.0, 5.0, 0.0])],
            party: false,
            dead: false,
            hp: 10,
            last: [10.0, 20.0, 0.0],
            turn: [1.0, 0.0, 0.0, 0.0],
            range: 3.0,
            shortcut: true,
            calls: Vec::new(),
        }
    }
}

impl InteractWorld for World {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        Ok(self.objects.iter().find(|o| o.id == id).copied())
    }
    fn dead(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.dead)
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        Ok((id == ME).then_some(Creature { party: self.party, ..Creature::default() }))
    }
    fn current_hit_points(&mut self, _id: u32) -> Checked<i16> {
        Ok(self.hp)
    }
    fn flag(&mut self, _id: u32, _flag: Flag) -> Checked<u32> {
        Err(Decline)
    }
    fn in_use_range(&mut self, _id: u32, _target: u32, _range: f32) -> Checked<bool> {
        Err(Decline)
    }
    fn use_range(&mut self, _id: u32, _target: u32) -> Checked<(Vec3, f32)> {
        Err(Decline)
    }
    fn rand(&mut self) -> Checked<i32> {
        Err(Decline)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Err(Decline)
    }
    fn has_client_object(&mut self, _id: u32) -> Checked<bool> {
        Err(Decline)
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        self.calls.push(call);
        Ok(())
    }
}

impl FollowOffsetWorld for World {
    fn leader_last_position(&mut self) -> Checked<Vec3> {
        Ok(self.last)
    }
    fn leader_last_turn(&mut self) -> Checked<[f32; 4]> {
        Ok(self.turn)
    }
    fn follow_range(&mut self) -> Checked<f32> {
        Ok(self.range)
    }
    fn shortcut(&mut self) -> bool {
        self.shortcut
    }
}

fn check_node(close: i32, stood: [f32; 2]) -> Vec<Param> {
    vec![Param::Object(LEADER), Param::Int(1), Param::Float(1.5), Param::Float(-0.5), Param::Int(close), Param::Float(stood[0]), Param::Float(stood[1])]
}

fn action(kind: u32, group: u16, params: Vec<Param>) -> Call {
    Call::AddActionToFront { object: ME, kind, group, params }
}

#[test]
fn the_follow_requeues_itself_behind_its_check_from_where_the_creature_stands() {
    let mut w = World::new();
    let params = [Param::Object(LEADER), Param::Int(1), Param::Float(1.5), Param::Float(-0.5)];
    let node = Node { group: 7, params: &params };
    assert_eq!(follow_offset(&mut w, &node), Ok(Outcome::Complete));
    assert_eq!(
        w.calls,
        vec![
            action(FOLLOW_OFFSET, 0xffff, params.to_vec()),
            action(FOLLOW_OFFSET_CHECK, 0xffff, vec![Param::Object(LEADER), Param::Int(1), Param::Float(1.5), Param::Float(-0.5), Param::Int(0), Param::Float(1.0), Param::Float(1.0)]),
        ]
    );
    // A shorter node: the constructor's zeros (OBJECT_INVALID isn't defaulted: word 0 is 0).
    let mut w = World::new();
    let node = Node { group: 7, params: &[] };
    assert_eq!(follow_offset(&mut w, &node), Ok(Outcome::Complete));
    assert_eq!(w.calls[0], action(FOLLOW_OFFSET, 0xffff, vec![Param::Object(0), Param::Int(0), Param::Float(0.0), Param::Float(0.0)]));
}

#[test]
fn the_first_check_notes_whether_the_creature_is_close_and_moves_it_to_its_spot() {
    // The spot: the leader's last place (10, 20, 0) plus the offset (1.5, -0.5), no turn; close
    // within 0.1 m (0.0625 is, 0.125 isn't).
    let spot = [11.5f32, 19.5, 0.0];
    for (stood, close) in [([11.5f32, 19.5], 1), ([11.5, 19.4375], 1), ([11.5, 19.375], 0), ([0.0, 0.0], 0)] {
        let mut w = World::new();
        let params = check_node(0, stood);
        let node = Node { group: 9, params: &params };
        assert_eq!(follow_offset_check(&mut w, &node), Ok(Outcome::Complete), "{stood:?}");
        let mut mv = MoveToPoint::run_to(9, spot, 0x7f00_0004, LEADER, 0.0);
        mv.offset = [1.5, -0.5];
        assert_eq!(
            w.calls,
            vec![
                action(FOLLOW_OFFSET_CHECK, 0xffff, vec![Param::Object(LEADER), Param::Int(1), Param::Float(1.5), Param::Float(-0.5), Param::Int(close), Param::Float(11.5), Param::Float(19.5)]),
                action(WAIT, 9, vec![Param::Float(0.25)]),
                Call::AddMoveToFront { object: ME, mv },
            ],
            "{stood:?}"
        );
    }
}

#[test]
fn a_close_check_waits_until_the_spot_is_the_follow_range_away() {
    // Range 3: the spot 3 m or more from where the creature stood moves it (close back to 0).
    for (stood, moves) in [([11.5f32, 16.5], true), ([11.5, 16.6], false), ([20.0, 20.0], true)] {
        let mut w = World::new();
        w.party = true;
        let params = check_node(1, stood);
        let node = Node { group: 9, params: &params };
        let outcome = follow_offset_check(&mut w, &node);
        if moves {
            assert_eq!(outcome, Ok(Outcome::Complete), "{stood:?}");
            assert_eq!(w.calls[0], action(FOLLOW_OFFSET_CHECK, 0xffff, vec![Param::Object(LEADER), Param::Int(1), Param::Float(1.5), Param::Float(-0.5), Param::Int(0), Param::Float(11.5), Param::Float(19.5)]));
            // A party member waits 0.025 s.
            assert_eq!(w.calls[1], action(WAIT, 9, vec![Param::Float(0.025)]));
        } else {
            assert_eq!(outcome, Ok(Outcome::InProgress), "{stood:?}");
            assert!(w.calls.is_empty());
        }
    }
}

#[test]
fn the_spot_is_turned_by_the_leaders_last_turn() {
    // A quarter turn about z: (1.5, -0.5) becomes (0.5, 1.5), as the inline rotation computes it.
    let h = std::f32::consts::FRAC_PI_4;
    let turn = [h.cos(), 0.0, 0.0, h.sin()];
    let mut w = World::new();
    w.turn = turn;
    let params = check_node(0, [0.0, 0.0]);
    follow_offset_check(&mut w, &Node { group: 9, params: &params }).unwrap();
    let turned = rotate(turn, [1.5, -0.5, 0.0]);
    let spot = add([10.0, 20.0, 0.0], turned);
    match &w.calls[2] {
        Call::AddMoveToFront { mv, .. } => assert_eq!(mv.point.map(f32::to_bits), spot.map(f32::to_bits)),
        other => panic!("{other:?}"),
    }
    assert!((turned[0] - 0.5).abs() < 1e-6 && (turned[1] - 1.5).abs() < 1e-6, "{turned:?}");
    // w = 1 with the shortcut: no turn (the offset itself, its z 0); with it off the rotation runs.
    for shortcut in [true, false] {
        let mut w = World::new();
        w.shortcut = shortcut;
        w.turn = [1.0, 0.0, 0.0, 0.0];
        follow_offset_check(&mut w, &Node { group: 9, params: &params }).unwrap();
        match &w.calls[2] {
            Call::AddMoveToFront { mv, .. } => assert_eq!(mv.point, [11.5, 19.5, 0.0]),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn the_check_fails_for_the_dead_the_fallen_and_a_missing_leader() {
    let params = check_node(0, [0.0, 0.0]);
    let node = Node { group: 9, params: &params };
    let mut w = World::new();
    w.dead = true;
    assert_eq!(follow_offset_check(&mut w, &node), Ok(Outcome::Failed));
    // A party member at 0 hit points; a stranger at 0 still checks.
    let mut w = World::new();
    w.party = true;
    w.hp = 0;
    assert_eq!(follow_offset_check(&mut w, &node), Ok(Outcome::Failed));
    let mut w = World::new();
    w.hp = 0;
    assert_eq!(follow_offset_check(&mut w, &node), Ok(Outcome::Complete));
    let mut w = World::new();
    w.objects.retain(|o| o.id != LEADER);
    assert_eq!(follow_offset_check(&mut w, &node), Ok(Outcome::Failed));
    assert!(w.calls.is_empty());
}
