use std::path::PathBuf;

use tsl_rules::effect_last::LastCall;
use tsl_rules::effect_list::{apply_effect, remove_effect_by_id};
use tsl_rules::game_effect::GameEffect;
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
    let kept = r.creature_of(target).unwrap().data.effects.iter().any(|x| x.id == id && x.kind == kind);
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

fn of_kind(r: &Runner, c: u32, kind: u16) -> Vec<GameEffect> {
    r.creature_of(c).unwrap().data.effects.iter().filter(|x| x.kind == kind).map(|x| x.data.clone()).collect()
}

fn set_creature<T>(r: &mut Runner, id: u32, f: impl FnOnce(&mut tsl_sim::area::Creature) -> T) -> T {
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        Some(tsl_sim::area::Thing::Creature(c)) => f(c),
        _ => panic!("no creature {id}"),
    }
}

/// Puts an effect straight in the creature's list (sorted by type, as ApplyEffect inserts).
fn put(r: &mut Runner, id: u32, e: GameEffect) {
    let key = set_creature(r, id, |c| c.data.effects.iter().map(|x| x.key).max().unwrap_or(0) + 1);
    set_creature(r, id, |c| {
        let at = c.data.effects.iter().position(|x| x.kind > e.kind).unwrap_or(c.data.effects.len());
        c.data.effects.insert(at, tsl_world::effects::Effect { key, data: e });
    });
}

#[test]
fn resurrection_gives_back_a_share_of_the_maximum_and_takes_the_temporary_57s() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // Not raiseable: not kept, nothing done.
    set_creature(&mut r, target, |c| {
        c.data.is_raiseable = 0;
        c.data.object.current_hp = 0;
    });
    let e = effect(&mut r, 4, player, 0, &[(0, 50)]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept && record.last_calls.is_empty());
    assert_eq!(r.creature_of(target).unwrap().data.object.current_hp, 0);
    // Raiseable at 0 hit points, two temporary 57s with a permanent one between them (by id: the
    // walk goes on after a removal, so the effect after a removed one is skipped).
    set_creature(&mut r, target, |c| {
        c.data.is_raiseable = 1;
        c.data.listening = 0;
        c.data.effect_fields.ai_state = 0;
        c.data.commandable = 0;
    });
    let t1 = effect(&mut r, 0x39, player, 1, &[]);
    let t2 = effect(&mut r, 0x39, player, 1, &[]);
    let p = effect(&mut r, 0x39, player, 2, &[]);
    let (i1, i2, ip) = (t1.id, t2.id, p.id);
    put(&mut r, target, t1);
    put(&mut r, target, t2);
    put(&mut r, target, p);
    let max = {
        let mut observer = Lenient::new(&r.scripts.defs);
        with_view(&mut r, &mut observer, |v| tsl_rules::creature::max_hit_points_virtual(v, ObjectId(target), true).unwrap()).unwrap()
    };
    let e = effect(&mut r, 4, player, 0, &[(0, 50)]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!(c.object.current_hp as i32, (max as i32 * 50 / 100).max(1));
    assert_eq!((c.listening, c.effect_fields.ai_state, c.commandable), (1, 0xffff, 1));
    // [t1, t2, p]: t1 removed at index 0, the walk goes to index 1 (p): t2 stays.
    let left: Vec<u64> = of_kind(&r, target, 0x39).iter().map(|x| x.id).collect();
    assert_eq!(left, [i2, ip]);
    assert!(!left.contains(&i1));
    assert_eq!(record.last_calls, [(ObjectId(target), LastCall::ResurrectMessage(target))]);
    // Integer 0 below 1 gives 1 hit point.
    set_creature(&mut r, target, |c| c.data.object.current_hp = (-3i32) as u32);
    let e = effect(&mut r, 4, player, 0, &[(0, 0)]);
    apply_with(&mut r, target, e, 0);
    assert_eq!(r.creature_of(target).unwrap().data.object.current_hp, 1);
    // Alive: the hit points stay.
    set_creature(&mut r, target, |c| c.data.object.current_hp = 7);
    let e = effect(&mut r, 4, player, 0, &[(0, 50)]);
    apply_with(&mut r, target, e, 0);
    assert_eq!(r.creature_of(target).unwrap().data.object.current_hp, 7);
}

#[test]
fn blindness_makes_three_copies_and_sets_the_vision_bits() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.effect_fields.vision = 0);
    // Neither 0x10 nor 8: not kept.
    let e = effect(&mut r, 0x49, player, 1, &[(0, 5)]);
    assert!(!apply_with(&mut r, target, e, 0).0);
    // Blind (0x10): kept; a miss chance 50 (integer 1 = 0), a 69 (not kept by its own handler) and the
    // visual 0x138a, each a copy of the effect (its id, timing and creator: the copy constructor),
    // and the vision byte |= 0x10.
    let e = effect(&mut r, 0x49, player, 1, &[(0, 0x10), (1, 0)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    let miss = of_kind(&r, target, 0x4b);
    assert_eq!(miss.len(), 1);
    assert_eq!((miss[0].id, miss[0].int(0), miss[0].int(1)), (id, Some(0x32), Some(0)));
    assert_eq!((miss[0].creator, miss[0].with_id), (player, 0), "the copy constructor: the creator, = 0");
    assert!(of_kind(&r, target, 0x45).is_empty());
    assert!(of_kind(&r, target, 0x1e).iter().any(|v| v.int(0) == Some(0x138a) && v.id == id), "the visual lasts as the blindness does");
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.vision, 0x10);
    // Darkness's (8) with ultravision on: kept, nothing made, the byte unchanged.
    let target2 = others(&r)[1];
    set_creature(&mut r, target2, |c| c.data.effect_fields.vision = 2);
    let e = effect(&mut r, 0x49, player, 1, &[(0, 8), (1, 0)]);
    assert!(apply_with(&mut r, target2, e, 0).0);
    assert!(of_kind(&r, target2, 0x4b).is_empty());
    assert_eq!(r.creature_of(target2).unwrap().data.effect_fields.vision, 2);
    // Without it: integer 1 of the miss chance is 1, the byte |= 8.
    set_creature(&mut r, target2, |c| c.data.effect_fields.vision = 0);
    let e = effect(&mut r, 0x49, player, 1, &[(0, 8), (1, 0)]);
    assert!(apply_with(&mut r, target2, e, 0).0);
    assert_eq!(of_kind(&r, target2, 0x4b)[0].int(1), Some(1));
    assert_eq!(r.creature_of(target2).unwrap().data.effect_fields.vision, 8);
    // A plot creature: not kept.
    let target3 = others(&r)[2];
    set_creature(&mut r, target3, |c| c.data.object.plot = 1);
    let e = effect(&mut r, 0x49, player, 1, &[(0, 0x10)]);
    assert!(!apply_with(&mut r, target3, e, 0).0);
}

#[test]
fn type_116_removes_damage_resistance_with_integer_4_set_skipping_after_each() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.effects.retain(|x| x.kind != 2));
    // [A (4 = 1), B (4 = 1), C (4 = 0), D (4 = 1)]: A goes, the walk goes to index 1 (C: stays),
    // then D goes; B is skipped.
    let ints = |v: i32| [(0, 0), (1, 0), (2, 0), (3, 0), (4, v)];
    let fx: Vec<GameEffect> = [1, 1, 0, 1].iter().map(|&v| effect(&mut r, 2, player, 2, &ints(v))).collect();
    let ids: Vec<u64> = fx.iter().map(|e| e.id).collect();
    for e in fx {
        put(&mut r, target, e);
    }
    set_creature(&mut r, target, |c| {
        let first = c.data.effects.iter().position(|x| x.kind == 2).unwrap() as u16;
        let k = tsl_rules::EFFECT_STARTS.iter().position(|p| p.0 == 2).unwrap();
        c.data.stats.rules.effect_ptrs[k] = first;
    });
    let e = effect(&mut r, 0x74, player, 0, &[]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    let left: Vec<u64> = of_kind(&r, target, 2).iter().map(|x| x.id).collect();
    assert_eq!(left, [ids[1], ids[2]]);
}

#[test]
fn type_117_deals_a_share_of_the_hit_points() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.object.current_hp = 30);
    let before = r.creature_of(target).unwrap().data.object.current_hp as i32;
    // Integer 0 = 2: a third (10) as damage of type 4 (slot 2) from the effect's creator.
    let e = effect(&mut r, 0x75, player, 0, &[(0, 2)]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    let after = r.creature_of(target).unwrap().data.object.current_hp as i32;
    assert!(after < before, "{before} -> {after}");
    // Integer 0 = 7: nothing.
    let e = effect(&mut r, 0x75, player, 0, &[(0, 7)]);
    let now = r.creature_of(target).unwrap().data.object.current_hp;
    assert!(!apply_with(&mut r, target, e, 0).0);
    assert_eq!(r.creature_of(target).unwrap().data.object.current_hp, now);
}

#[test]
fn type_115_moves_a_creature_into_an_npc_faction_and_its_removal_back() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    let was = r.creature_of(target).unwrap().data.stats.faction;
    let other = if was == 1 { 2 } else { 1 };
    // Loading: kept, nothing done.
    let e = effect(&mut r, 0x73, player, 2, &[(0, other)]);
    let (kept, record) = apply_with(&mut r, target, e, 1);
    assert!(kept && record.last_calls.is_empty());
    // Integer 1 takes the faction it had; = 1; AddMember and ClearAllActions recorded (the
    // simulation then moves it).
    let e = effect(&mut r, 0x73, player, 2, &[(0, other)]);
    let mut e = e;
    e.spell = 0xc8;
    let id = e.id;
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    let listed = of_kind(&r, target, 0x73).into_iter().find(|x| x.id == id).unwrap();
    assert_eq!(listed.int(1), Some(was as i32));
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.faction_override, 1);
    assert_eq!(record.last_calls[..2], [(ObjectId(target), LastCall::AddFactionMember { faction: other, id: target }), (ObjectId(target), LastCall::ClearObjectActions)]);
    assert_eq!(r.creature_of(target).unwrap().data.stats.faction, other as u32);
    // The removal: the spell 0xc8 clears 000_Human_Conf_Active, = 0, back to integer 1's.
    let record = remove(&mut r, target, id);
    assert_eq!(record.last_calls[0], (ObjectId(target), LastCall::GlobalNumberZero("000_Human_Conf_Active")));
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.faction_override, 0);
    assert_eq!(r.creature_of(target).unwrap().data.stats.faction, was);
    // Not an NPC faction (0, the player's): not kept.
    let e = effect(&mut r, 0x73, player, 2, &[(0, 0)]);
    assert!(!apply_with(&mut r, target, e, 0).0);
    // A player character: not kept.
    let e = effect(&mut r, 0x73, player, 2, &[(0, other)]);
    assert!(!apply_with(&mut r, player, e, 0).0);
}

/// The server's effect counter as the view leaves it (the next CGameEffect(1)'s id).
fn counter(r: &Runner) -> u64 {
    r.server.effect_counter
}

#[test]
fn temporary_hit_points_removal_takes_the_bonus_and_kills_when_that_ends_it() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // 30 hit points and 20 bonus: the removal of 20 leaves 0 bonus, no death (no effect made).
    set_creature(&mut r, target, |c| {
        c.data.object.current_hp = 30;
        c.data.object.bonus_hp = 0;
    });
    let e = effect(&mut r, 0xf, player, 1, &[(0, 20)]);
    let id = e.id;
    assert!(apply_with(&mut r, target, e, 0).0);
    assert_eq!(r.creature_of(target).unwrap().data.object.bonus_hp, 20);
    let before = counter(&r);
    remove(&mut r, target, id);
    assert_eq!(r.creature_of(target).unwrap().data.object.bonus_hp, 0);
    assert_eq!(counter(&r), before, "no effect made");
    // -3 hit points held up by 20 bonus: the removal ends it (GetDead turns 1): the death and the
    // blood visual are made (two ids), and the creature dies. (An innate effect: a temporary one would
    // be taken off again by the death's walk, which the game then frees twice; that run is left to
    // the game.)
    set_creature(&mut r, target, |c| c.data.object.current_hp = (-3i32) as u32);
    let e = effect(&mut r, 0xf, player, 4, &[(0, 20)]);
    let id = e.id;
    assert!(apply_with(&mut r, target, e, 0).0);
    let before = counter(&r);
    remove(&mut r, target, id);
    assert_eq!(counter(&r), before + 2, "the death and the visual");
    assert!((r.creature_of(target).unwrap().data.object.current_hp as i32) < 1);
}

#[test]
fn type_57s_removal_moves_a_player_characters_hit_points_by_one() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // 57 on the player character: instant, float 0 = 0.5 -> a temporary 57 of 12 s (round 11).
    set_creature(&mut r, player, |c| c.data.object.current_hp = 20);
    let mut e = effect(&mut r, 0x39, player, 0, &[]);
    e.floats[0] = 0.5f32.to_bits();
    apply_with(&mut r, player, e, 0);
    let made = of_kind(&r, player, 0x39);
    let made = made.iter().find(|x| x.subtype & 7 == 1).expect("the temporary 57");
    let before = counter(&r);
    remove(&mut r, player, made.id);
    // Float 0 above 0: one more hit point, no visual, no death.
    assert_eq!(r.creature_of(player).unwrap().data.object.current_hp, 21);
    assert_eq!(counter(&r), before);
}

#[test]
fn type_84s_removal_bleeds_one_hit_point_and_makes_the_next_or_the_death() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| {
        c.data.object.current_hp = 10;
        c.data.object.bonus_hp = 0;
    });
    // An 84 straight in the list (its own apply keeps only an instant one and makes a copy).
    let e = effect(&mut r, 0x54, player, 1, &[]);
    let id = e.id;
    put(&mut r, target, e);
    let before = counter(&r);
    remove(&mut r, target, id);
    // One fewer, the visual and the next 84 (temporary: its own apply refuses it).
    assert_eq!(r.creature_of(target).unwrap().data.object.current_hp, 9);
    assert_eq!(counter(&r), before + 2);
    assert!(of_kind(&r, target, 0x54).is_empty());
    // At 1: 0 is death: the visual and the death effect (an innate 84, as above).
    set_creature(&mut r, target, |c| c.data.object.current_hp = 1);
    let e = effect(&mut r, 0x54, player, 4, &[]);
    let id = e.id;
    put(&mut r, target, e);
    let before = counter(&r);
    remove(&mut r, target, id);
    assert_eq!(counter(&r), before + 2);
    assert!((r.creature_of(target).unwrap().data.object.current_hp as i32) < 1);
}

#[test]
fn negative_level_copies_three_decreases_drains_the_best_slot_and_feeds_the_creator() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // Above 100: not kept, nothing done.
    let e = effect(&mut r, 0x52, player, 2, &[(0, 101), (1, 0), (2, 0), (3, 0)]);
    assert!(!apply_with(&mut r, target, e, 0).0);
    let slots: Vec<(u8, u8)> = r.creature_of(target).unwrap().data.stats.rules.classes.iter().map(|c| (c.level, c.drained)).collect();
    let (best, &(_, drained)) = slots.iter().enumerate().fold((0, &slots[0]), |m, (i, s)| if s.0 > m.1.0 { (i, s) } else { m });
    let bonus = r.creature_of(player).unwrap().data.object.bonus_hp;
    let e = effect(&mut r, 0x52, player, 2, &[(0, 1), (1, 0), (2, 0), (3, 0)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    // The copies (the effect's id, timing and creator).
    for kind in [0xb, 0x1b, 0x38] {
        assert!(of_kind(&r, target, kind).iter().any(|x| x.id == id), "type {kind:#x}");
    }
    let skill = of_kind(&r, target, 0x38).into_iter().find(|x| x.id == id).unwrap();
    assert_eq!((skill.int(0), skill.int(1)), (Some(0xff), Some(1)));
    // The first of the most levelled slots drained once more; its number in integer 1.
    assert_eq!(r.creature_of(target).unwrap().data.stats.rules.classes[best].drained, drained + 1);
    assert_eq!(of_kind(&r, target, 0x52).into_iter().find(|x| x.id == id).unwrap().int(1), Some(best as i32));
    // The creator: 5 temporary hit points a level.
    assert_eq!(r.creature_of(player).unwrap().data.object.bonus_hp, bonus + 5);
}

/// RemoveEffectById through the view: the handlers' answer (Err: one was left).
fn try_remove(r: &mut Runner, target: u32, id: u64) -> Result<u32, tsl_rules::Left> {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| remove_effect_by_id(v, ObjectId(target), id)).expect("a view")
}

#[test]
fn ultravision_takes_what_darkness_made_and_its_removal_never_ends_with_a_blindness_on() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.effect_fields.vision = 0);
    // Darkness (74, round 11): an invisibility (0x2f) and a darkness blindness (0x49, integer 0 = 8)
    // with its id; the blindness's own apply (73) copies a miss chance and a visual with that id too.
    let d = effect(&mut r, 0x4a, player, 1, &[(0, 0), (1, 0)]);
    let dark = d.id;
    assert!(apply_with(&mut r, target, d, 0).0);
    assert!(of_kind(&r, target, 0x2f).iter().any(|x| x.id == dark));
    assert_eq!(of_kind(&r, target, 0x49).iter().map(|x| x.id).collect::<Vec<_>>(), [dark]);
    // Ultravision: the 69 copy (not kept), vision |= 2, then every other effect of darkness's id
    // below type 0x4c goes (the invisibility, the visual, the miss chance, the darkness): only the
    // blindness keeps the id.
    let u = effect(&mut r, 0x47, player, 1, &[(0, 0)]);
    let ultra = u.id;
    assert!(apply_with(&mut r, target, u, 0).0);
    let left: Vec<u16> = r.creature_of(target).unwrap().data.effects.iter().filter(|x| x.data.id == dark).map(|x| x.data.kind).collect();
    assert_eq!(left, [0x49], "only the blindness keeps darkness's id");
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.vision & 2, 2);
    // Its removal re-copies the blindness, whose apply keeps a visual copy before the blindness run:
    // the walk's next index is the copy it just made, for ever (the game's walk never ends). Rust
    // stops after WALK_STEPS: left.
    assert!(try_remove(&mut r, target, ultra).is_err());
}

#[test]
fn true_seeing_takes_the_blindness_at_the_outer_index() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.effect_fields.vision = 0);
    let d = effect(&mut r, 0x4a, player, 1, &[(0, 0), (1, 0)]);
    let dark = d.id;
    apply_with(&mut r, target, d, 0);
    // True seeing: vision |= 4; the inner walk meets another effect of darkness's id and removes the
    // one at the outer index: the blindness itself; the rest of darkness's stays.
    let t = effect(&mut r, 0x48, player, 1, &[(0, 0)]);
    let seeing = t.id;
    assert!(apply_with(&mut r, target, t, 0).0);
    assert!(of_kind(&r, target, 0x49).is_empty(), "the blindness went");
    assert!(of_kind(&r, target, 0x2f).iter().any(|x| x.id == dark), "darkness's invisibility stays");
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.vision & 4, 4);
    // Without a blindness its removal walks nothing: the byte without 4.
    assert_eq!(try_remove(&mut r, target, seeing), Ok(1));
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.vision & 4, 0);
}
