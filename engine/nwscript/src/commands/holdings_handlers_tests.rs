use super::*;
use crate::commands::presentation::Args;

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
    me: u32,
    gold: Vec<(u32, i32)>,
    chemicals: Vec<(u32, i32)>,
    costs: Vec<(u32, u32)>,
    creatures: Vec<(u32, i32, u32)>,
    objects: Vec<(u32, Obj)>,
    holders: Vec<u32>,
    containers: Vec<u32>,
    repositories: Vec<u32>,
    items: Vec<(u32, u32)>,
    gold_asked: u32,
    calls: Vec<HoldingsCall>,
}

impl HoldingsEnv for World {
    fn caller(&self) -> u32 {
        self.me
    }
    fn get_gold(&mut self, id: u32) -> Option<i32> {
        Some(self.gold.iter().find(|g| g.0 == id).map_or(0, |g| g.1))
    }
    fn get_chemicals(&mut self, id: u32) -> Option<i32> {
        self.chemicals.iter().find(|g| g.0 == id).map(|g| g.1)
    }
    fn item_cost(&mut self, id: u32) -> Option<Option<u32>> {
        Some(self.costs.iter().find(|c| c.0 == id).map(|c| c.1))
    }
    fn creature(&mut self, id: u32) -> bool {
        self.creatures.iter().any(|c| c.0 == id)
    }
    fn creature_gold(&mut self, c: u32) -> i32 {
        self.gold_asked += 1;
        self.creatures.iter().find(|x| x.0 == c).map_or(0, |x| x.1)
    }
    fn creature_dword(&mut self, c: u32, offset: usize) -> u32 {
        assert_eq!(offset, CREATURE_PARTY_MEMBER);
        self.creatures.iter().find(|x| x.0 == c).map_or(0, |x| x.2)
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
    }
    fn placeable_holds_items(&mut self, id: u32) -> bool {
        self.holders.contains(&id)
    }
    fn container_base(&mut self, id: u32) -> bool {
        self.containers.contains(&id)
    }
    fn item_repository(&mut self, id: u32) -> bool {
        self.repositories.contains(&id)
    }
    fn item_possessor(&mut self, id: u32) -> Option<u32> {
        self.items.iter().find(|i| i.0 == id).map(|i| i.1)
    }
    fn call(&mut self, call: HoldingsCall) {
        self.calls.push(call);
    }
}

fn obj(kind: u8, creature: bool) -> Obj {
    Obj { kind, sws: true, creature, trigger: false }
}

fn i(v: i32) -> Value {
    Value::Int(v)
}

fn o(v: u32) -> Value {
    Value::Object(v)
}

fn go(w: &mut World, routine: u16, args: &[Value]) -> Done {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap().unwrap()
}

#[test]
fn the_readers_push_what_the_rules_answer() {
    let mut w = World { gold: vec![(0x10, 750)], chemicals: vec![(0x10, 12)], costs: vec![(0x20, 250)], ..World::default() };
    assert_eq!(go(&mut w, routine::GET_GOLD, &[o(0x10)]).push, Some(i(750)));
    assert_eq!(go(&mut w, routine::GET_ITEM_COMPONENT, &[o(0x10)]).push, Some(i(750)));
    assert_eq!(go(&mut w, routine::GET_CHEMICALS, &[o(0x10)]).push, Some(i(12)));
    assert_eq!(go(&mut w, routine::GET_GOLD_PIECE_VALUE, &[o(0x20)]).push, Some(i(250)));
    assert_eq!(go(&mut w, routine::GET_ITEM_COMPONENT_PIECE_VALUE, &[o(0x21)]).push, Some(i(0)));
    assert_eq!(go(&mut w, routine::GET_CHEMICAL_PIECE_VALUE, &[o(0x20)]).push, Some(i(12)));
    assert_eq!(run(routine::GET_CHEMICALS, 1, &mut Args::new(&[o(0x11)]), &mut w), Some(Err(Declined::Unknown)));
    // The undeclared object's pop: anything else on the stack fails it.
    for r in [routine::GET_ITEM_COMPONENT, routine::GET_CHEMICALS, routine::GET_ITEM_COMPONENT_PIECE_VALUE, routine::GET_CHEMICAL_PIECE_VALUE] {
        assert_eq!(go(&mut w, r, &[i(3)]), Done { code: POP_FAILED, push: None });
        assert_eq!(go(&mut w, r, &[]), Done { code: POP_FAILED, push: None });
    }
}

fn take_world(me: Obj) -> World {
    World {
        me: 0x50,
        creatures: vec![(0x10, 300, 1), (0x11, 300, 0), (0x50, 0, 0)],
        objects: vec![(0x50, me)],
        holders: vec![0x50],
        containers: vec![0x50],
        repositories: vec![0x50],
        ..World::default()
    }
}

#[test]
fn gold_taken_goes_to_the_caller_by_its_type() {
    let mut w = take_world(obj(5, true));
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(100), o(0x10), i(0)]);
    assert_eq!(
        w.calls,
        [HoldingsCall::TakeGold { creature: 0x10, amount: 100 }, HoldingsCall::AddGold { creature: 0x50, amount: 100 }, HoldingsCall::GoldNotice { amount: -100 }]
    );
    // Cut to what it has (GetGold asked twice), destroyed, and no notice for a non-member.
    let mut w = take_world(obj(5, true));
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(1000), o(0x11), i(1)]);
    assert_eq!(w.calls, [HoldingsCall::TakeGold { creature: 0x11, amount: 300 }]);
    assert_eq!(w.gold_asked, 2);
    let mut w = take_world(obj(9, false));
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(50), o(0x11), i(0)]);
    assert_eq!(w.calls, [HoldingsCall::TakeGold { creature: 0x11, amount: 50 }, HoldingsCall::CreditsToPlaceable { placeable: 0x50, amount: 50 }]);
    let mut w = take_world(obj(6, false));
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(50), o(0x11), i(0)]);
    assert_eq!(w.calls, [HoldingsCall::TakeGold { creature: 0x11, amount: 50 }, HoldingsCall::CreditsToContainer { container: 0x50, amount: 50 }]);
    // A container item without a repository, or a door: only the take.
    let mut w = World { repositories: vec![], ..take_world(obj(6, false)) };
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(50), o(0x11), i(0)]);
    assert_eq!(w.calls, [HoldingsCall::TakeGold { creature: 0x11, amount: 50 }]);
    let mut w = take_world(obj(10, false));
    go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(50), o(0x10), i(0)]);
    assert_eq!(w.calls, [HoldingsCall::TakeGold { creature: 0x10, amount: 50 }, HoldingsCall::GoldNotice { amount: -50 }]);
}

#[test]
fn nothing_is_taken_without_an_amount_a_creature_or_its_gold() {
    for (amount, from) in [(0, 0x10), (-5, 0x10), (10, 0x99), (10, 0x50)] {
        let mut w = take_world(obj(5, true));
        go(&mut w, routine::TAKE_GOLD_FROM_CREATURE, &[i(amount), o(from), i(0)]);
        assert!(w.calls.is_empty(), "{amount} {from:#x}");
    }
    // No caller object: the game calls through null.
    let mut w = World { objects: vec![], ..take_world(obj(5, true)) };
    assert_eq!(run(routine::TAKE_GOLD_FROM_CREATURE, 3, &mut Args::new(&[i(10), o(0x10), i(0)]), &mut w), Some(Err(Declined::Unchecked)));
}

#[test]
fn gold_given_and_items_given() {
    let mut w = World { creatures: vec![(0x10, 0, 1)], objects: vec![(0x10, obj(5, true)), (0x30, obj(9, false)), (0x40, obj(6, false)), (0x41, obj(6, false)), (0x60, obj(10, false))], containers: vec![0x40], items: vec![(0x70, 0x11)], ..World::default() };
    go(&mut w, routine::GIVE_GOLD_TO_CREATURE, &[o(0x10), i(25)]);
    go(&mut w, routine::GIVE_GOLD_TO_CREATURE, &[o(0x10), i(0)]);
    go(&mut w, routine::GIVE_GOLD_TO_CREATURE, &[o(0x30), i(25)]);
    assert_eq!(w.calls, [HoldingsCall::AddGold { creature: 0x10, amount: 25 }, HoldingsCall::GoldNotice { amount: 25 }]);
    w.calls.clear();
    for to in [0x10, 0x30, 0x40, 0x41, 0x60, 0x99] {
        go(&mut w, routine::GIVE_ITEM, &[o(0x70), o(to)]);
    }
    go(&mut w, routine::GIVE_ITEM, &[o(0x71), o(0x10)]);
    assert_eq!(
        w.calls,
        [
            HoldingsCall::CreatureAcquire { creature: 0x10, item: 0x70, possessor: 0x11 },
            HoldingsCall::PlaceableAcquire { placeable: 0x30, item: 0x70, possessor: 0x11 },
            HoldingsCall::ItemAcquire { container: 0x40, item: 0x70, possessor: 0x11 },
        ]
    );
    let mut w = World::default();
    go(&mut w, routine::CHANGE_ITEM_COST, &[Value::String("g_w_blstrpstl001".into()), Value::Float(1.5)]);
    assert_eq!(w.calls, [HoldingsCall::ItemCost { template: "g_w_blstrpstl001".into(), cost: 1.5 }]);
    assert_eq!(go(&mut w, routine::CHANGE_ITEM_COST, &[Value::String("x".into())]).code, POP_FAILED);
}
