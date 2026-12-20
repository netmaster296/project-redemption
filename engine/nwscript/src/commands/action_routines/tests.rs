use super::*;
use crate::commands::presentation::Args;

#[derive(Default)]
struct World {
    me: u32,
    valid: bool,
    objects: Vec<(u32, Obj)>,
    commandable: i32,
    area: Option<u32>,
    positions: Vec<(u32, [f32; 3])>,
    facings: Vec<(u32, [f32; 3])>,
    location: Option<([f32; 3], [f32; 3])>,
    away: [f32; 3],
    asked_away: Vec<([f32; 3], [f32; 3], u32)>,
    slot: Option<([f32; 3], f32)>,
    item_a0: Option<u32>,
    pushed: Vec<Event>,
    push_fails: bool,
    client: bool,
    timer: i32,
    dead: bool,
    party: bool,
    hp: i16,
    anim: u8,
    weapons: Vec<u32>,
    queues: bool,
    player: Option<u32>,
    calls: Vec<ActionCall>,
}

impl ActionEnv for World {
    fn caller(&self) -> u32 {
        self.me
    }
    fn self_valid(&self) -> bool {
        self.valid
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
    }
    fn commandable_word(&mut self, _: u32) -> i32 {
        self.commandable
    }
    fn area_of(&mut self, _: u32) -> Option<u32> {
        self.area
    }
    fn position(&mut self, id: u32) -> [f32; 3] {
        self.positions.iter().find(|p| p.0 == id).map_or([0.0; 3], |p| p.1)
    }
    fn orientation(&mut self, id: u32) -> [f32; 3] {
        self.facings.iter().find(|p| p.0 == id).map_or([0.0; 3], |p| p.1)
    }
    fn location(&mut self, _: u32) -> Option<([f32; 3], [f32; 3])> {
        self.location
    }
    fn point_away(&mut self, _: u32, from: [f32; 3], of: [f32; 3], distance: f32) -> [f32; 3] {
        self.asked_away.push((from, of, distance.to_bits()));
        self.away
    }
    fn client_party_slot(&mut self, _: u32) -> Option<([f32; 3], f32)> {
        self.slot
    }
    fn item_word_a0(&mut self, _: u32) -> Option<u32> {
        self.item_a0
    }
    fn push_event(&mut self, event: Event) -> Option<Value> {
        self.pushed.push(event);
        (!self.push_fails).then_some(Value::Engine(1, 7))
    }
    fn has_client_creature(&mut self, _: u32) -> bool {
        self.client
    }
    fn client_flourish_timer(&mut self, _: u32) -> i32 {
        self.timer
    }
    fn dead(&mut self, _: u32) -> bool {
        self.dead
    }
    fn party_member(&mut self, _: u32) -> bool {
        self.party
    }
    fn current_hit_points(&mut self, _: u32) -> i16 {
        self.hp
    }
    fn client_animation_state(&mut self, _: u32) -> u8 {
        self.anim
    }
    fn client_weapon(&mut self, _: u32, slot: u32) -> bool {
        self.weapons.contains(&slot)
    }
    fn client_queues_animation(&mut self) -> bool {
        self.queues
    }
    fn player_creature(&mut self) -> Option<u32> {
        self.player
    }
    fn call(&mut self, call: ActionCall) {
        self.calls.push(call);
    }
}

const ME: u32 = 0x10;
const T: u32 = 0x20;
const CREATURE: Obj = Obj { kind: 5, sws: true, creature: true, trigger: false };
const PLACEABLE: Obj = Obj { kind: 9, sws: true, creature: false, trigger: false };

fn call(w: &mut World, routine: u16, args: &[Value]) -> Result<Done, Declined> {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap()
}

fn mover() -> World {
    World { me: ME, valid: true, objects: vec![(ME, CREATURE)], commandable: 1, area: Some(0x1234), positions: vec![(ME, [1.0, 2.0, 0.0])], location: Some(([4.0, 6.0, 0.0], [1.0, 0.0, 0.0])), away: [9.0, 9.0, 0.5], ..World::default() }
}

#[test]
fn move_away_within_the_distance() {
    let mut w = mover();
    // |d| = 5: within 5.0 (25 <= 25) and the defaults (argc 1: run 0, 40.0).
    let done = call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3), Value::Int(1), Value::Float(5.0)]).unwrap();
    assert_eq!(done.code, 0);
    assert_eq!(w.asked_away, [([1.0, 2.0, 0.0], [4.0, 6.0, 0.0], 5.0f32.to_bits())]);
    assert_eq!(w.calls, [
        ActionCall::MoveToPoint { creature: ME, point: [9.0, 9.0, 0.5], area: 0x1234, run: 1 },
        ActionCall::AddAction { object: ME, kind: 0x2c, group: 0xfffe, params: vec![Param::Float(4.0), Param::Float(6.0), Param::Float(0.0), Param::Int(1), Param::Float(5.0), Param::Int(10)] },
    ]);
    // 4.99: 24.9001 is below 25 but not below 4.99 * 4.99: nothing.
    let mut w = mover();
    call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3), Value::Int(0), Value::Float(4.99)]).unwrap();
    assert!(w.calls.is_empty());
    // The default distance.
    let mut w = mover();
    call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3)]).unwrap();
    assert_eq!(w.asked_away[0].2, 40.0f32.to_bits());
    // NaN: never within.
    let mut w = mover();
    call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3), Value::Int(0), Value::Float(f32::NAN)]).unwrap();
    assert!(w.calls.is_empty());
}

#[test]
fn move_away_gates() {
    // Not valid, not a creature, not exactly 1, no area: nothing.
    for change in [|w: &mut World| w.valid = false, |w: &mut World| w.objects[0].1 = PLACEABLE, |w: &mut World| w.commandable = 2, |w: &mut World| w.area = None] {
        let mut w = mover();
        change(&mut w);
        assert_eq!(call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3)]).unwrap().code, 0);
        assert!(w.calls.is_empty());
    }
    // Failed pops: -2001 (a location that isn't one, a run that isn't an int).
    let mut w = mover();
    assert_eq!(call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(0, 3)]).unwrap().code, -2001);
    assert_eq!(call(&mut w, routine::ACTION_MOVE_AWAY_FROM_LOCATION, &[Value::Engine(2, 3), Value::Float(0.0)]).unwrap().code, -2001);
}

#[test]
fn the_dot_product_is_stored_as_a_float() {
    let d = [0.1f32, 0.2, 0.3];
    assert_eq!(dot(d).to_bits(), ((0.1f32 as f64 * 0.1f32 as f64 + 0.2f32 as f64 * 0.2f32 as f64 + 0.3f32 as f64 * 0.3f32 as f64) as f32).to_bits());
    assert!(within([3.0, 4.0, 0.0], 5.0) && !within([3.0, 4.0, 0.0], 4.999_999_5));
}

#[test]
fn force_follow() {
    let mut w = World { me: ME, objects: vec![(ME, CREATURE), (T, CREATURE)], positions: vec![(ME, [7.0, 8.0, 9.0]), (T, [1.0, 2.0, 3.0])], facings: vec![(T, [0.0, 1.0, 0.0])], ..World::default() };
    call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(T), Value::Float(2.0)]).unwrap();
    assert_eq!(w.calls, [
        ActionCall::AddAction { object: ME, kind: 0x37, group: 0xffff, params: vec![Param::Object(T), Param::Int(1), Param::Float(1.0), Param::Float(4.0), Param::Int(0), Param::Float(7.0), Param::Float(8.0)] },
        ActionCall::AddAction { object: ME, kind: 0x3a, group: 0xffff, params: vec![Param::Object(T), Param::Int(1), Param::Float(1.0), Param::Float(4.0)] },
    ]);
    // In the client's party: the slot's point, y less the party's float.
    let mut w = World { slot: Some(([5.0, 6.0, 0.0], 1.5)), ..w };
    w.calls.clear();
    call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(T), Value::Float(2.0)]).unwrap();
    assert_eq!(&w.calls[1], &ActionCall::AddAction { object: ME, kind: 0x3a, group: 0xffff, params: vec![Param::Object(T), Param::Int(1), Param::Float(5.0), Param::Float(4.5)] });
    // OBJECT_INVALID: nothing; a target that isn't there, or a caller that is no creature: the
    // exe reads through null (declined).
    assert_eq!(call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(INVALID), Value::Float(2.0)]), Ok(Done { code: 0, push: None }));
    assert_eq!(call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(0x99), Value::Float(2.0)]), Err(Declined::Unchecked));
    w.objects[0].1 = PLACEABLE;
    assert_eq!(call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(T), Value::Float(2.0)]), Err(Declined::Unchecked));
    // Both pops required.
    assert_eq!(call(&mut w, routine::ACTION_FORCE_FOLLOW_OBJECT, &[Value::Object(T)]).unwrap().code, -2001);
}

#[test]
fn activate_item_event() {
    let mut w = World { me: ME, item_a0: Some(0x3f80_0000), location: Some(([1.0, 2.0, 3.0], [0.0; 3])), ..World::default() };
    let done = call(&mut w, routine::EVENT_ACTIVATE_ITEM, &[Value::Object(0x30), Value::Engine(2, 1), Value::Object(T)]).unwrap();
    assert_eq!(done, Done { code: 0, push: Some(Value::Engine(1, 7)) });
    assert_eq!(w.pushed, [Event { kind: 0x12, objects: vec![0x30, ME, 0x3f80_0000, T], floats: vec![1.0, 2.0, 3.0] }]);
    // No item: OBJECT_INVALID; a failed push: -2000; a failed pop: -2001.
    let mut w = World { me: ME, push_fails: true, ..World::default() };
    assert_eq!(call(&mut w, routine::EVENT_ACTIVATE_ITEM, &[Value::Object(0x30), Value::Engine(2, 1), Value::Object(T)]).unwrap().code, -2000);
    assert_eq!(w.pushed[0].objects[2], INVALID);
    assert_eq!(call(&mut w, routine::EVENT_ACTIVATE_ITEM, &[Value::Object(0x30), Value::Engine(2, 1)]).unwrap().code, -2001);
}

#[test]
fn flourish() {
    let base = || World { objects: vec![(T, CREATURE)], client: true, hp: 10, weapons: vec![0x20], ..World::default() };
    let mut w = base();
    call(&mut w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
    assert_eq!(w.calls, [
        ActionCall::WeaponOverlays { creature: T },
        ActionCall::PowerItem { creature: T, slot: 0x20 },
        ActionCall::SetCombatState { creature: T, state: 1, kind: 2, hold: 0 },
        ActionCall::FlourishAnimation { creature: T, queued: false },
        ActionCall::FlourishTimer { creature: T },
    ]);
    // The timer still running: only the overlays.
    let mut w = World { timer: 1, ..base() };
    call(&mut w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
    assert_eq!(w.calls, [ActionCall::WeaponOverlays { creature: T }]);
    // Animation state 1 or 8: the overlays and nothing else.
    for anim in [1, 8] {
        let mut w = World { anim, ..base() };
        call(&mut w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
        assert_eq!(w.calls.len(), 1);
    }
    // A party member at 0 hit points, or the dead: no combat state, the animation and timer still.
    for w in [&mut World { party: true, hp: 0, ..base() }, &mut World { dead: true, ..base() }] {
        call(w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
        assert_eq!(w.calls.len(), 3);
        assert!(matches!(w.calls[1], ActionCall::FlourishAnimation { .. }));
    }
    // Not a creature, no client creature: nothing.
    let mut w = World { client: false, ..base() };
    call(&mut w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
    assert!(w.calls.is_empty());
    let mut w = World { objects: vec![(T, PLACEABLE)], ..base() };
    call(&mut w, routine::CREATURE_FLOURISH_WEAPON, &[Value::Object(T)]).unwrap();
    assert!(w.calls.is_empty());
}

#[test]
fn apply_at_location() {
    let mut w = World { player: Some(ME), area: Some(0x1234), location: Some(([1.0, 2.0, 3.0], [0.0, 1.0, 0.0])), ..World::default() };
    let args = |kind: i32| [Value::Int(kind), Value::Engine(0, 4), Value::Engine(2, 5), Value::Float(6.0)];
    call(&mut w, routine::APPLY_EFFECT_AT_LOCATION, &args(1)).unwrap();
    assert_eq!(w.calls, [
        ActionCall::EffectDuration { effect: 4, bits: 1, duration: Some(6.0) },
        ActionCall::AreaApplyEffect { area: 0x1234, effect: 4, position: [1.0, 2.0, 3.0], orientation: [0.0, 1.0, 0.0] },
    ]);
    for (kind, bits) in [(0, 0), (2, 2), (7, 2), (-1, 2)] {
        let mut w = World { player: Some(ME), area: Some(1), ..World::default() };
        call(&mut w, routine::APPLY_EFFECT_AT_LOCATION, &args(kind)).unwrap();
        assert_eq!(w.calls[0], ActionCall::EffectDuration { effect: 4, bits, duration: None });
    }
    // No player creature or no area: destroyed.
    let mut w = World { player: None, area: Some(1), ..World::default() };
    call(&mut w, routine::APPLY_EFFECT_AT_LOCATION, &args(0)).unwrap();
    assert_eq!(w.calls[1], ActionCall::DestroyEffect { effect: 4 });
    // A signalling NaN duration comes out quiet.
    let mut w = World { player: Some(ME), area: Some(1), ..World::default() };
    call(&mut w, routine::APPLY_EFFECT_AT_LOCATION, &[Value::Int(1), Value::Engine(0, 4), Value::Engine(2, 5), Value::Float(f32::from_bits(0x7f80_0001))]).unwrap();
    let ActionCall::EffectDuration { duration: Some(d), .. } = w.calls[0] else { panic!() };
    assert_eq!(d.to_bits(), 0x7fc0_0001);
    assert_eq!(call(&mut w, routine::APPLY_EFFECT_AT_LOCATION, &args(0)[..3]).unwrap().code, -2001);
}
