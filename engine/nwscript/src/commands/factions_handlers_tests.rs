use super::*;
use crate::commands::presentation::Args;
use crate::vm::Value;

#[test]
fn handlers_are_the_registrys_and_end_with_ret_8() {
    for h in HANDLERS {
        for &r in h.routines {
            assert_eq!(handler_of(r).map(|x| x.address), Some(h.address));
        }
    }
}

#[derive(Default)]
struct World {
    valid: i32,
    me: u32,
    objects: Vec<(u32, Obj)>,
    area: Option<u32>,
    manager: bool,
    factions: Vec<i32>,
    in_area: Vec<u32>,
    creatures: Vec<(u32, i32, i32)>,
    calls: Vec<FactionCall>,
}

impl FactionRoutines for World {
    fn caller(&self) -> (i32, u32) {
        (self.valid, self.me)
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
    }
    fn area_of(&mut self, _: u32) -> Option<u32> {
        self.area
    }
    fn has_manager(&mut self) -> bool {
        self.manager
    }
    fn faction_exists(&mut self, n: i32) -> bool {
        self.factions.contains(&n)
    }
    fn area_objects(&mut self, _: u32) -> Vec<u32> {
        self.in_area.clone()
    }
    fn creature_faction(&mut self, id: u32) -> Option<i32> {
        self.creatures.iter().find(|c| c.0 == id).map(|c| c.1)
    }
    fn player_character(&mut self, c: u32) -> i32 {
        self.creatures.iter().find(|x| x.0 == c).map_or(0, |x| x.2)
    }
    fn call(&mut self, call: FactionCall) {
        self.calls.push(call);
    }
}

fn creature() -> Obj {
    Obj { kind: 5, sws: true, creature: true, trigger: false }
}

fn world() -> World {
    World {
        valid: 1,
        me: 0x10,
        objects: vec![(0x10, creature())],
        area: Some(0x2),
        manager: true,
        factions: vec![1, 2, 5],
        // 0x30 is a placeable; 0x21 and 0x23 of faction 5.
        in_area: vec![0x10, 0x21, 0x22, 0x23, 0x30],
        creatures: vec![(0x10, 2, 1), (0x21, 5, 0), (0x22, 1, 0), (0x23, 5, 0)],
        ..World::default()
    }
}

fn go(w: &mut World, routine: u16, args: &[Value]) -> Result<Done, Declined> {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap()
}

#[test]
fn a_factions_creatures_in_the_area_join_another_and_surrender_or_look_again() {
    let mut w = world();
    assert_eq!(go(&mut w, routine::SURRENDER_BY_FACTION, &[Value::Int(5), Value::Int(1)]), Ok(Done { code: 0, push: None }));
    let surrendered = |c| [FactionCall::AddMember { faction: 1, creature: c }, FactionCall::StopCombat { creature: c }, FactionCall::ClearActions { creature: c }, FactionCall::ReleaseAttackers { creature: c }];
    assert_eq!(w.calls, [surrendered(0x21), surrendered(0x23)].concat());
    let mut w = world();
    go(&mut w, routine::CHANGE_FACTION_BY_FACTION, &[Value::Int(5), Value::Int(2)]).unwrap();
    let changed = |c| [FactionCall::AddMember { faction: 2, creature: c }, FactionCall::ClearVisible { creature: c }, FactionCall::UpdateVisible { creature: c }];
    assert_eq!(w.calls, [changed(0x21), changed(0x23)].concat());
}

#[test]
fn nothing_moves_without_a_caller_area_or_manager_and_a_missing_faction_is_declined() {
    for w in [World { valid: 0, ..world() }, World { objects: vec![], ..world() }, World { area: None, ..world() }, World { manager: false, ..world() }] {
        let mut w = w;
        go(&mut w, routine::SURRENDER_BY_FACTION, &[Value::Int(5), Value::Int(1)]).unwrap();
        assert!(w.calls.is_empty());
    }
    // A self flag other than 1 still runs this handler (it tests for not 0).
    let mut w = World { valid: 2, ..world() };
    go(&mut w, routine::CHANGE_FACTION_BY_FACTION, &[Value::Int(5), Value::Int(2)]).unwrap();
    assert_eq!(w.calls.len(), 6);
    let mut w = world();
    assert_eq!(go(&mut w, routine::SURRENDER_BY_FACTION, &[Value::Int(5), Value::Int(9)]), Err(Declined::NoFaction));
    assert!(w.calls.is_empty());
    // Nobody of the faction: the missing faction is never used.
    let mut w = world();
    assert_eq!(go(&mut w, routine::SURRENDER_BY_FACTION, &[Value::Int(7), Value::Int(9)]), Ok(Done { code: 0, push: None }));
    assert_eq!(go(&mut w, routine::SURRENDER_BY_FACTION, &[Value::Int(7)]), Ok(Done { code: POP_FAILED, push: None }));
}

#[test]
fn the_caller_surrenders_unless_it_is_a_player_character() {
    let npc = || World { me: 0x21, objects: vec![(0x21, creature())], ..world() };
    for (routine, call) in [
        (routine::ACTION_SURRENDER_TO_ENEMIES, FactionCall::SurrenderAction { creature: 0x21 }),
        (routine::SURRENDER_TO_ENEMIES, FactionCall::Surrender { creature: 0x21, retain_buffs: false }),
        (routine::SURRENDER_RETAIN_BUFFS, FactionCall::Surrender { creature: 0x21, retain_buffs: true }),
    ] {
        let mut w = npc();
        go(&mut w, routine, &[]).unwrap();
        assert_eq!(w.calls, [call]);
        // The player character (0x10), a flag other than 1, no creature: nothing.
        for mut w in [world(), World { valid: 2, ..npc() }, World { objects: vec![(0x21, Obj { creature: false, ..creature() })], ..npc() }] {
            go(&mut w, routine, &[]).unwrap();
            assert!(w.calls.is_empty());
        }
    }
}
