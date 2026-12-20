use std::collections::HashMap;

use super::*;

#[derive(Clone, Default)]
struct Obj {
    ty: u8,
    at: Vec3,
    dead: bool,
    party: u32,
    hp: i16,
    visible: Option<u8>,
    spot: bool,
    ai_state: u8,
    trigger: Option<(u32, u32)>,
    detected: i32,
    placeable: Option<(u32, u32)>,
    door: Option<(u8, u32)>,
    reputation: i32,
}

#[derive(Default)]
struct World {
    me: u32,
    at: Vec3,
    facing: Vec3,
    faction: u32,
    list: Vec<u32>,
    objects: HashMap<u32, Obj>,
    log: Vec<String>,
}

impl PassiveWorld for World {
    fn id(&mut self) -> u32 {
        self.me
    }
    fn position(&mut self) -> Vec3 {
        self.at
    }
    fn orientation(&mut self) -> Vec3 {
        self.facing
    }
    fn faction(&mut self) -> u32 {
        self.faction
    }
    fn area_count(&mut self) -> i32 {
        self.list.len() as i32
    }
    fn area_id_at(&mut self, index: i32) -> u32 {
        self.list[index as usize]
    }
    fn object_type(&mut self, id: u32) -> Option<u8> {
        self.log.push(format!("object {id}"));
        self.objects.get(&id).map(|o| o.ty)
    }
    fn object_position(&mut self, id: u32) -> Vec3 {
        self.objects[&id].at
    }
    fn creature_dead(&mut self, id: u32) -> bool {
        self.objects[&id].dead
    }
    fn creature_party(&mut self, id: u32) -> u32 {
        self.objects[&id].party
    }
    fn creature_hit_points(&mut self, id: u32) -> i16 {
        self.log.push(format!("hp {id}"));
        self.objects[&id].hp
    }
    fn visible_flags(&mut self, id: u32) -> Option<u8> {
        self.objects[&id].visible
    }
    fn spot(&mut self, id: u32) -> bool {
        self.log.push(format!("spot {id}"));
        self.objects[&id].spot
    }
    fn ai_state_reputation(&mut self, id: u32) -> u8 {
        self.objects[&id].ai_state
    }
    fn trigger(&mut self, id: u32) -> Option<(u32, u32)> {
        self.objects[&id].trigger
    }
    fn trigger_detected(&mut self, id: u32, _observer: u32) -> i32 {
        self.objects[&id].detected
    }
    fn placeable(&mut self, id: u32) -> Option<(u32, u32)> {
        self.objects[&id].placeable
    }
    fn door(&mut self, id: u32) -> Option<(u8, u32)> {
        self.objects[&id].door
    }
    fn reputation(&mut self, id: u32, _toward: u32) -> i32 {
        self.log.push(format!("reputation {id}"));
        self.objects[&id].reputation
    }
}

fn creature(at: Vec3, hostile: bool) -> Obj {
    Obj { ty: kind::CREATURE, at, hp: 10, visible: Some(1), ai_state: if hostile { 2 } else { 0 }, ..Obj::default() }
}

fn world() -> World {
    World { me: 1, at: [10.0, 20.0, 0.0], facing: [0.0, 1.0, 0.0], faction: 2, ..World::default() }
}

#[test]
fn the_candidates_by_type() {
    let mut w = world();
    let cases = [
        // A creature seen (visible bit 0) and hostile (AI state 2).
        (creature([0.0; 3], true), (true, true)),
        // Seen through DoSpotDetection when the entry's bit is clear.
        (Obj { visible: Some(2), spot: true, ..creature([0.0; 3], false) }, (true, false)),
        (Obj { visible: None, spot: false, ..creature([0.0; 3], true) }, (false, false)),
        (Obj { dead: true, ..creature([0.0; 3], false) }, (false, false)),
        // A party member at 0 hit points is dying; anyone else at 0 still counts.
        (Obj { party: 1, hp: 0, ..creature([0.0; 3], false) }, (false, false)),
        (Obj { party: 0, hp: 0, ..creature([0.0; 3], false) }, (true, false)),
        // A trigger: and (detected, reputation 90, or the faction).
        (Obj { ty: kind::TRIGGER, trigger: Some((1, 5)), detected: 1, ..Obj::default() }, (true, false)),
        (Obj { ty: kind::TRIGGER, trigger: Some((1, 5)), reputation: 90, ..Obj::default() }, (true, false)),
        (Obj { ty: kind::TRIGGER, trigger: Some((1, 5)), reputation: 89, ..Obj::default() }, (false, false)),
        (Obj { ty: kind::TRIGGER, trigger: Some((1, 2)), ..Obj::default() }, (true, false)),
        (Obj { ty: kind::TRIGGER, trigger: Some((0, 2)), detected: 1, ..Obj::default() }, (false, false)),
        // A usable placeable; hostile with and a reputation of at most 10.
        (Obj { ty: kind::PLACEABLE, placeable: Some((1, 1)), reputation: 10, ..Obj::default() }, (true, true)),
        (Obj { ty: kind::PLACEABLE, placeable: Some((1, 1)), reputation: 11, ..Obj::default() }, (true, false)),
        (Obj { ty: kind::PLACEABLE, placeable: Some((1, 0)), reputation: 0, ..Obj::default() }, (true, false)),
        (Obj { ty: kind::PLACEABLE, placeable: Some((0, 1)), ..Obj::default() }, (false, false)),
        // A door with both fields clear.
        (Obj { ty: kind::DOOR, door: Some((0, 0)), ..Obj::default() }, (true, false)),
        (Obj { ty: kind::DOOR, door: Some((1, 0)), ..Obj::default() }, (false, false)),
        (Obj { ty: kind::DOOR, door: Some((0, 3)), ..Obj::default() }, (false, false)),
        // Items (6), area of effects (0xb) and the rest: 0.
        (Obj { ty: 6, ..Obj::default() }, (false, false)),
        (Obj { ty: 8, ..Obj::default() }, (false, false)),
    ];
    for (i, (o, want)) in cases.into_iter().enumerate() {
        let ty = o.ty;
        w.objects.insert(100, o);
        assert_eq!(candidate(&mut w, 100, Some(ty)), want, "case {i}");
    }
    assert_eq!(candidate(&mut w, 100, None), (false, false));
    // The placeable's reputation is asked only with.
    w.log.clear();
    w.objects.insert(100, Obj { ty: kind::PLACEABLE, placeable: Some((1, 0)), ..Obj::default() });
    candidate(&mut w, 100, Some(kind::PLACEABLE));
    assert!(w.log.is_empty());
}

#[test]
fn the_walk_goes_out_both_ways_lower_first() {
    let mut w = world();
    w.list = vec![5, 4, 3, 1, 6, 7];
    for id in [3, 4, 5, 6, 7] {
        w.objects.insert(id, creature([10.0 + id as f32, 21.0, 0.0], false));
    }
    let (mut front, mut around) = (Vec::new(), vec![99]);
    passive_lists(&mut w, 30.0, 10.0, &mut front, &mut around);
    let order: Vec<&str> = w.log.iter().map(String::as_str).filter(|l| l.starts_with("object")).collect();
    assert_eq!(order, ["object 3", "object 6", "object 4", "object 7", "object 5"]);
    assert!(!around.contains(&99), "the around list is emptied first");
}

#[test]
fn the_lists_sort_by_angle_and_by_distance() {
    // Facing +y from (10, 20): Yaw is atan2(-x, y) in degrees, counterclockwise.
    let mut w = world();
    w.list = vec![2, 3, 4, 5, 1, 6, 7, 8];
    let at = w.at;
    let place = |dx: f32, dy: f32| [at[0] + dx, at[1] + dy, 0.0];
    // Ahead (0 degrees), 6 m; ahead-left (about 9.5 degrees), 3 m; behind (180), 2 m; right (270),
    // 5 m; ahead 12 m (past 10: out); a hostile ahead 12 m (in, within 30).
    w.objects.insert(2, creature(place(0.0, 6.0), false));
    w.objects.insert(3, creature(place(-0.5, 3.0), false));
    w.objects.insert(4, creature(place(0.0, -2.0), false));
    w.objects.insert(5, creature(place(5.0, 0.0), false));
    w.objects.insert(6, creature(place(0.0, 12.0), false));
    w.objects.insert(7, creature(place(0.1, 12.0), true));
    // Exactly 10 m: the limit not above it, out.
    w.objects.insert(8, creature(place(0.0, 10.0), false));
    let (mut front, mut around) = (vec![77], Vec::new());
    passive_lists(&mut w, 30.0, 10.0, &mut front, &mut around);
    // The walk meets 5, 6, 4, 7, 3, 8, 2. Angles: 7 at -0.48 (359.52 is past 359, brought down
    // once), 2 at 0, 3 at 9.46, 4 at 180, 5 at 270.
    assert_eq!(around, [7, 2, 3, 4, 5]);
    // The front list keeps its old entry: 7 is added at the end (the distances were empty), 3
    // inserted at 0, 2 at 1 (before 7's 144). The cone from 4 m behind: 3 at (-0.5, 7)
    // normalized . (0, 1) = 0.9975 > 0.866; 5 at (5, 4) is 0.62, out.
    assert_eq!(front, [3, 2, 77, 7]);
}

#[test]
fn angles_wrap_into_0_to_359() {
    assert_eq!(wrap_angle(-90.0), 270.0);
    // Up by 360 three times to 359.5, then down once: the second loop never looks back.
    assert_eq!(wrap_angle(-720.5), -0.5);
    assert_eq!(wrap_angle(359.0), 359.0);
    assert_eq!(wrap_angle(359.5), -0.5);
    assert_eq!(wrap_angle(720.0), 0.0);
    assert!(wrap_angle(f32::NAN).is_nan());
}

#[test]
fn a_creature_not_in_its_list_gets_nothing() {
    let mut w = world();
    w.list = vec![3];
    w.objects.insert(3, creature([10.0, 21.0, 0.0], false));
    let (mut front, mut around) = (vec![5], vec![6]);
    passive_lists(&mut w, 30.0, 10.0, &mut front, &mut around);
    assert_eq!((front, around), (vec![5], vec![]));
}
