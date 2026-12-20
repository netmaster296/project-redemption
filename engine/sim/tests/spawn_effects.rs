use std::path::PathBuf;

use tsl_rules::effect_list::{apply_effect, remove_effect_by_id};
use tsl_rules::effect_spawn::{self as spawn, SpawnCall, SpawnEnd};
use tsl_rules::game_effect::{Exo, GameEffect, INVALID};
use tsl_sim::combat::with_view;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::{ObjectId, combat_view::CombatRecord};

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn arena() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    Some(r)
}

fn others(r: &Runner) -> Vec<u32> {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).filter(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp >= 10)).collect()
}

/// An effect as the Effect* routines make it: CGameEffect(1), the type, magical, the creator.
fn effect(r: &mut Runner, kind: u16, creator: u32, duration_type: u16, ints: &[(usize, i32)]) -> GameEffect {
    let mut e = GameEffect::constructed(1, &mut r.server.effect_counter);
    e.kind = kind;
    e.subtype = 8 | duration_type;
    e.creator = creator;
    for &(i, v) in ints {
        e.set_int(i, v);
    }
    e
}

/// ApplyEffect(effect, loading, 1) through the view: whether the effect was kept and the record.
fn apply_with(r: &mut Runner, target: u32, e: GameEffect, loading: u32) -> (bool, CombatRecord) {
    let (id, kind) = (e.id, e.kind);
    let mut observer = Lenient::new(&r.scripts.defs);
    let record = with_view(r, &mut observer, |v| {
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, loading, 1).expect("the handlers run");
        v.combat.clone()
    })
    .expect("a view");
    let kept = r.creature_of(target).unwrap().data.effects.iter().any(|x| x.data.id == id && x.data.kind == kind);
    (kept, record)
}

fn remove(r: &mut Runner, target: u32, id: u64) -> CombatRecord {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| {
        remove_effect_by_id(v, ObjectId(target), id).expect("the handlers run");
        v.combat.clone()
    })
    .expect("a view")
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    r.creature_of(id).unwrap().data.object.position()
}

fn calls(record: &CombatRecord) -> Vec<SpawnCall> {
    record.spawn_calls.iter().map(|c| c.2.clone()).collect()
}

fn floats(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

#[test]
fn force_jump_queues_its_landing_and_shows_the_visual() {
    let Some(mut r) = arena() else { return };
    let o = others(&r);
    let (jumper, target) = (o[0], o[1]);
    let mut e = effect(&mut r, spawn::TYPE_FORCE_JUMP, jumper, 1, &[]);
    e.objects[0] = target;
    let id = e.id;
    let (kept, record) = apply_with(&mut r, jumper, e, 0);
    // Kept (0); turned to the target (SetLockOrientationToObject(target, 0)).
    assert!(kept);
    assert_eq!(record.orientation_locks, [(ObjectId(jumper), target)]);
    // A temporary 103 copy (the copy constructor keeps the id) with object 0 the target, queued from
    // the jumper to itself 300 ms on as event 5.
    assert_eq!(record.spawn_events.len(), 1);
    let (delay, caller, to, kind, copy) = &record.spawn_events[0];
    assert_eq!((*delay, *caller, *to, *kind), (spawn::JUMP_DELAY, jumper, jumper, spawn::EVENT_APPLY_EFFECT));
    assert_eq!((copy.kind, copy.subtype & 7, copy.objects[0], copy.id), (spawn::TYPE_FORCE_JUMP_LAND, 1, target, id));
    assert!(r.server.events.events.iter().any(|ev| ev.kind == spawn::EVENT_APPLY_EFFECT && ev.caller == jumper && ev.object == jumper));
    // No target creature: kept, nothing done.
    let mut e = effect(&mut r, spawn::TYPE_FORCE_JUMP, jumper, 1, &[]);
    e.objects[0] = INVALID;
    let (kept, record) = apply_with(&mut r, jumper, e, 0);
    assert!(kept && record.spawn_events.is_empty() && record.orientation_locks.is_empty());
}

#[test]
fn the_jump_lands_at_the_desired_range_or_on_the_target() {
    let Some(mut r) = arena() else { return };
    let o = others(&r);
    let (jumper, target) = (o[0], o[1]);
    let (own, theirs) = (position(&r, jumper), position(&r, target));
    let mut e = effect(&mut r, spawn::TYPE_FORCE_JUMP_LAND, jumper, 1, &[]);
    e.objects[0] = target;
    let (kept, record) = apply_with(&mut r, jumper, e, 0);
    assert!(kept);
    assert_eq!(record.orientation_locks, [(ObjectId(jumper), target)]);
    // DesiredAttackRange(target, 1) for a creature: the choreographed 1.4.
    let (landing, way) = spawn::jump_points(own, theirs, tsl_combat::range::CHOREOGRAPHED_RANGE);
    let made = calls(&record);
    let jump = made.last().unwrap().clone();
    match made.len() {
        // Safe: the jumper's path to the landing short of the target.
        1 => assert_eq!(jump, SpawnCall::Jump { c: jumper, points: [own[0], own[1], landing[0], landing[1]].map(f32::to_bits), state: spawn::JUMPER_STATE }),
        // Not safe: the target walked along the way at the range the round's master flag gives, and
        // the jumper onto its place.
        _ => {
            let SpawnCall::MoveToFront { c, to, .. } = &made[0] else { panic!("{made:?}") };
            assert_eq!(*c, target);
            let r2 = f32::from_bits(to[0]);
            assert!(r2.is_finite());
            assert_eq!(jump, SpawnCall::Jump { c: jumper, points: [own[0], own[1], theirs[0], theirs[1]].map(f32::to_bits), state: spawn::JUMPER_STATE });
            let _ = way;
        }
    }
    // The quick walk ran from the path the jump laid: the jumper's movement state is the jump's,
    // or the walk has moved it on.
    assert!(r.server.state(jumper).is_some());
}

#[test]
fn type_79_keeps_the_place_and_moves_back_on_removal() {
    let Some(mut r) = arena() else { return };
    let o = others(&r);
    let (c, elsewhere) = (o[0], o[1]);
    let area = r.server.area_id();
    let from = position(&r, c);
    let point = position(&r, elsewhere);
    let mut e = effect(&mut r, spawn::TYPE_MOVE, c, 1, &[]);
    e.objects[0] = area;
    for (i, v) in point.iter().enumerate() {
        e.floats[i] = v.to_bits();
    }
    let id = e.id;
    let (kept, record) = apply_with(&mut r, c, e, 0);
    assert!(kept);
    assert_eq!(calls(&record), [SpawnCall::LetGo(c), SpawnCall::LastPlace { c, area, at: floats(from) }]);
    let field = |r: &Runner, at: u16| tsl_sim::combat::field(r, c, tsl_combat::CreatureField(at, 4));
    assert_eq!([0x350, 0x354, 0x358, 0x35c, 0x360].map(|at| field(&r, at)), [area, from[0].to_bits(), from[1].to_bits(), from[2].to_bits(), 0]);
    assert!(record.rest_calls.contains(&tsl_rules::effect_rest::RestCall::Action35(ObjectId(c), 1)));
    // An area that isn't there: not kept.
    let mut e = effect(&mut r, spawn::TYPE_MOVE, c, 1, &[]);
    e.objects[0] = 0x7fff_0000;
    let (kept, record) = apply_with(&mut r, c, e, 0);
    assert!(!kept && record.spawn_calls.is_empty());
    // The removal: the creature put at a safe spot near the effect's point (its height from
    // ComputeHeight), in the area.
    let record = remove(&mut r, c, id);
    let made = calls(&record);
    let [SpawnCall::AddToArea { c: who, area: into, at }] = made.as_slice() else { panic!("{made:?}") };
    assert_eq!((*who, *into), (c, area));
    assert_eq!(position(&r, c).map(f32::to_bits), *at);
    let near = |a: f32, b: f32| (a - b).abs() <= spawn::SAFE_RANGE + 1.0;
    assert!(near(f32::from_bits(at[0]), point[0]) && near(f32::from_bits(at[1]), point[1]), "{at:?} {point:?}");
}

#[test]
fn type_87_drops_the_right_hand_item_at_a_scattered_point() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // A creature with a droppable item in its right hand (slot 0x10).
    let holder = others(&r).into_iter().find(|&id| {
        r.creature_of(id).unwrap().data.equipment.iter().any(|(slot, item)| *slot == spawn::DISARM_SLOT && item.flags & tsl_world::item::flags::DROPABLE != 0)
    });
    let Some(c) = holder else { return eprintln!("no creature with a droppable right-hand item; skipped") };
    let item = r.creature_of(c).unwrap().data.equipment.iter().find(|(slot, _)| *slot == spawn::DISARM_SLOT).unwrap().1.object.id.0;
    // at 0: nothing.
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(c)) {
        Some(tsl_sim::area::Thing::Creature(cr)) => cr.data.disarmable = 0,
        _ => unreachable!(),
    }
    let e = effect(&mut r, spawn::TYPE_DISARM, player, 0, &[(0, 0)]);
    let (_, record) = apply_with(&mut r, c, e, 0);
    assert!(record.spawn_calls.is_empty());
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(c)) {
        Some(tsl_sim::area::Thing::Creature(cr)) => cr.data.disarmable = 1,
        _ => unreachable!(),
    }
    // Integer 0 not 1: dropped. The scatter's four rand calls from a known seed.
    r.server.rand_seed = 0x1234_5678;
    let at = position(&r, c);
    let (seed, x) = spawn::scatter(0x1234_5678, at[0]);
    let (seed, y) = spawn::scatter(seed, at[1]);
    let e = effect(&mut r, spawn::TYPE_DISARM, player, 0, &[(0, 0)]);
    let (kept, record) = apply_with(&mut r, c, e, 0);
    assert!(!kept, "87 answers 1");
    assert_eq!(r.server.rand_seed, seed);
    let made = calls(&record);
    let area = r.server.area_id();
    assert_eq!(made[..2], [SpawnCall::RemoveItem { from: c, item }, SpawnCall::ItemPossessor { item, owner: INVALID }]);
    let SpawnCall::ItemToArea { item: dropped, area: into, at: point } = made[2].clone() else { panic!("{made:?}") };
    assert_eq!((dropped, into, made.len()), (item, area, 3));
    // Found at the scattered point itself, or a safe spot near it; its z is the ground's + 0.2.
    let p = point.map(f32::from_bits);
    let ground = tsl_walkmesh::compute_height(&r.server.area.as_ref().unwrap().walkmesh, p, false, None).unwrap().0;
    assert_eq!(p[2].to_bits(), ((ground as f64 + spawn::DROP_LIFT) as f32).to_bits());
    assert!((p[0] - x).abs() <= spawn::SAFE_RANGE && (p[1] - y).abs() <= spawn::SAFE_RANGE);
}

#[test]
fn the_summon_makes_its_creature_and_queues_event_0x18() {
    let Some(mut r) = arena() else { return };
    let c = others(&r)[0];
    let area = r.server.area_id();
    let at = position(&r, c);
    // Object 0 OBJECT_INVALID: the summoner's area and position; a delay of 2.5 s (2 whole seconds);
    // the visual 0x3e8.
    let mut e = effect(&mut r, spawn::TYPE_SUMMON, c, 1, &[(0, 0x3e8)]);
    e.objects[0] = INVALID;
    e.floats[3] = 2.5f32.to_bits();
    e.strings[0] = Exo::of(b"p_handmaiden");
    let id = e.id;
    let before = r.server.events.events.len();
    let (kept, record) = apply_with(&mut r, c, e, 0);
    assert!(kept);
    let made = calls(&record);
    let [SpawnCall::Spawn(s)] = made.as_slice() else { panic!("{made:?}") };
    assert_eq!((s.template.as_slice(), s.party, s.area, s.at, s.range, s.height_flag), (&b"p_handmaiden"[..], false, Some(area), floats(at), spawn::SAFE_RANGE.to_bits(), 0));
    let SpawnEnd::Summon { visual, delay_ms, summoner, .. } = s.end.clone() else { panic!() };
    assert_eq!((visual, delay_ms, summoner), (Some(0x3e8), 2000, c));
    // The effect: object 0 the area, floats 0-2 the position, object 1 the made creature.
    let kept_effect = r.creature_of(c).unwrap().data.effects.iter().find(|x| x.data.id == id).unwrap().data.clone();
    assert_eq!((kept_effect.objects[0], [kept_effect.floats[0], kept_effect.floats[1], kept_effect.floats[2]]), (area, floats(at)));
    let summoned = kept_effect.objects[1];
    assert_ne!(summoned, 0);
    // Event 0x18 from the summoner to itself with the point and the made creature.
    let ev = r.server.events.events.iter().skip(0).find(|ev| ev.kind == spawn::SUMMON_EVENT).expect("event 0x18");
    assert_eq!((ev.caller, ev.object), (c, c));
    match &ev.data {
        tsl_sim::events::Data::Script(s) => assert_eq!(s.objects, [summoned]),
        d => panic!("{d:?}"),
    }
    assert!(r.server.events.events.len() > before);
    // Loading (1): nothing.
    let e = effect(&mut r, spawn::TYPE_SUMMON, c, 1, &[(0, -1)]);
    let (kept, record) = apply_with(&mut r, c, e, 1);
    assert!(kept && record.spawn_calls.is_empty());
}

#[test]
fn the_party_creature_joins_the_area_at_once() {
    let Some(mut r) = arena() else { return };
    let c = others(&r)[0];
    let area = r.server.area_id();
    let at = position(&r, c);
    let mut e = effect(&mut r, spawn::TYPE_PARTY_CREATURE, c, 1, &[]);
    e.objects[0] = area;
    for (i, v) in at.iter().enumerate() {
        e.floats[i] = v.to_bits();
    }
    e.strings[0] = Exo::of(b"p_handmaiden");
    // The arena's party is full (the client's party is the party's creatures here): not kept, none made.
    assert!(r.server.party.creatures.len() >= spawn::PARTY_LIMIT as usize, "the arena's party of three");
    let (kept, record) = apply_with(&mut r, c, e.clone(), 0);
    assert!(!kept && record.spawn_calls.is_empty(), "a full party makes none");
    // With room in the party: made, placed and joined.
    r.server.party.creatures.truncate(1);
    let mut e = effect(&mut r, spawn::TYPE_PARTY_CREATURE, c, 1, &[]);
    e.objects[0] = area;
    for (i, v) in at.iter().enumerate() {
        e.floats[i] = v.to_bits();
    }
    e.strings[0] = Exo::of(b"p_handmaiden");
    let id = e.id;
    let (kept, record) = apply_with(&mut r, c, e, 0);
    assert!(kept);
    let made = calls(&record);
    let [SpawnCall::Spawn(s)] = made.as_slice() else { panic!("{made:?}") };
    assert_eq!((s.party, s.range, s.height_flag, s.end.clone()), (true, spawn::PARTY_SAFE_RANGE.to_bits(), 1, SpawnEnd::Party));
    let joined = r.creature_of(c).unwrap().data.effects.iter().find(|x| x.data.id == id).unwrap().data.objects[1];
    // In the area, set.
    let placed = r.creature_of(joined).expect("the party creature in the area");
    assert_eq!(placed.data.party_member, 1);
    assert_eq!(tsl_sim::combat::field(&r, joined, tsl_combat::CreatureField(0x38c, 4)), 1);
}
