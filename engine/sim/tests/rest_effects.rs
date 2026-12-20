use std::path::PathBuf;

use tsl_rules::effect_list::{apply_effect, remove_effect_by_id};
use tsl_rules::effect_rest::RestCall;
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

/// Puts an effect straight in the creature's list (sorted by type, as ApplyEffect inserts), for an
/// effect whose own apply would refuse it or change what a removal reads.
fn put(r: &mut Runner, id: u32, e: GameEffect) {
    let key = set_creature(r, id, |c| c.data.effects.iter().map(|x| x.key).max().unwrap_or(0) + 1);
    set_creature(r, id, |c| {
        let at = c.data.effects.iter().position(|x| x.kind > e.kind).unwrap_or(c.data.effects.len());
        c.data.effects.insert(at, tsl_world::effects::Effect { key, data: e });
    });
}

fn combat_info(r: &Runner, id: u32) -> [u8; 5] {
    r.creature_of(id).unwrap().data.stats.rules.combat_info
}

#[test]
fn regenerate_keeps_the_world_time_in_integers_2_and_3() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    let now = {
        let mut observer = Lenient::new(&r.scripts.defs);
        with_view(&mut r, &mut observer, |v| v.server.world_time).expect("a view")
    };
    // : kept (0); GetWorldTime's day in integer 2, its time in integer 3.
    let e = effect(&mut r, 7, player, 2, &[(0, 4), (1, 6), (2, 0), (3, 0)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    let listed = of_kind(&r, target, 7);
    let listed = listed.iter().find(|x| x.id == id).expect("listed");
    assert_eq!((listed.int(2).unwrap() as u32, listed.int(3).unwrap() as u32), now);
    assert_eq!((listed.int(0), listed.int(1)), (Some(4), Some(6)));
}

#[test]
fn force_resistance_up_and_down_set_the_stats_bytes_and_the_removals_walk_the_list() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| {
        c.data.stats.rules.combat_info[3] = 0;
        c.data.stats.rules.combat_info[4] = 0;
        c.data.effect_fields.combat_dirty = 0;
    });
    let up = effect(&mut r, 33, player, 2, &[(0, 0x90)]);
    let up_id = up.id;
    let (kept, _) = apply_with(&mut r, target, up, 0);
    assert!(kept);
    assert_eq!(combat_info(&r, target)[3], 0x80);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.combat_dirty, 1);
    // A 20 from a plain start: = 20.
    set_creature(&mut r, target, |c| c.data.stats.rules.combat_info[3] = 0);
    let up2 = effect(&mut r, 33, player, 2, &[(0, 20)]);
    let up2_id = up2.id;
    assert!(apply_with(&mut r, target, up2, 0).0);
    assert_eq!(combat_info(&r, target)[3], 20);
    // Below 0: not kept, nothing written.
    let below = effect(&mut r, 33, player, 2, &[(0, -1)]);
    assert!(!apply_with(&mut r, target, below, 0).0);
    assert_eq!(combat_info(&r, target)[3], 20);
    // Not above the difference: kept, the byte unchanged.
    let small = effect(&mut r, 33, player, 2, &[(0, 10)]);
    let small_id = small.id;
    assert!(apply_with(&mut r, target, small, 0).0);
    assert_eq!(combat_info(&r, target)[3], 20);
    let down = effect(&mut r, 34, player, 2, &[(0, 7)]);
    let down_id = down.id;
    assert!(apply_with(&mut r, target, down, 0).0);
    assert_eq!(combat_info(&r, target)[4], 7);
    // A plot creature: not kept, nothing written.
    set_creature(&mut r, target, |c| c.data.object.plot = 1);
    let refused = effect(&mut r, 34, player, 2, &[(0, 9)]);
    assert!(!apply_with(&mut r, target, refused, 0).0);
    set_creature(&mut r, target, |c| c.data.object.plot = 0);
    assert_eq!(combat_info(&r, target)[4], 7);
    // : removing the 20 leaves the strongest other increase (0x90 read as 0x90: its
    // integer 0 is what the walk reads) less the last decrease (7): 0x89.
    remove(&mut r, target, up2_id);
    assert_eq!(combat_info(&r, target)[3], 0x89);
    // Then without the 0x90 either: 10 - 7.
    remove(&mut r, target, up_id);
    assert_eq!(combat_info(&r, target)[3], 3);
    remove(&mut r, target, down_id);
    assert_eq!(combat_info(&r, target)[4], 10);
    remove(&mut r, target, small_id);
    assert_eq!(combat_info(&r, target)[3], 0);
}

#[test]
fn negative_levels_removal_gives_the_slots_drained_levels_back() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    set_creature(&mut r, target, |c| c.data.stats.rules.classes[0].drained = 3);
    // Put straight in the list (its apply, is standalone since round 12 and drains a slot of
    // its own choosing; tsl-sim tests/last_effects.rs runs it).
    let e = effect(&mut r, 82, player, 2, &[(0, 2), (1, 0)]);
    let id = e.id;
    put(&mut r, target, e);
    // : slot integer 1 (0) gets its drained levels (3) less integer 0 (2).
    remove(&mut r, target, id);
    assert_eq!(r.creature_of(target).unwrap().data.stats.rules.classes[0].drained, 1);
    // A slot past the creature's classes: nothing.
    let count = r.creature_of(target).unwrap().data.stats.rules.class_count as i32;
    let before: Vec<u8> = r.creature_of(target).unwrap().data.stats.rules.classes.iter().map(|c| c.drained).collect();
    let e = effect(&mut r, 82, player, 2, &[(0, 2), (1, count)]);
    let id = e.id;
    put(&mut r, target, e);
    remove(&mut r, target, id);
    let after: Vec<u8> = r.creature_of(target).unwrap().data.stats.rules.classes.iter().map(|c| c.drained).collect();
    assert_eq!(before, after);
}

#[test]
fn darkness_copies_itself_as_invisibility_and_blindness_and_blindness_goes_bit_by_bit() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // : kept; an invisibility copy (integer 0 = 2, integer 1 = "any race") and a
    // blindness copy (integer 0 = 8), both with the darkness's id.
    let e = effect(&mut r, 74, player, 2, &[(0, 0), (1, 0)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    let invisible = of_kind(&r, target, 0x2f);
    assert_eq!(invisible.iter().map(|x| (x.id, x.int(0))).collect::<Vec<_>>(), [(id, Some(2))]);
    assert_ne!(invisible[0].int(1), Some(0));
    assert_eq!(of_kind(&r, target, 0x49).iter().map(|x| (x.id, x.int(0))).collect::<Vec<_>>(), [(id, Some(8))]);
    remove(&mut r, target, id);
    assert!(of_kind(&r, target, 0x49).is_empty());
    // : two blindness effects (2 and 8, put straight in the list: since round 12 their
    // apply refuses a 2), the vision byte 6; removing the 2 leaves!2 & 6 | 8 = 0xc.
    let a = effect(&mut r, 73, player, 2, &[(0, 2)]);
    let a_id = a.id;
    put(&mut r, target, a);
    let b = effect(&mut r, 73, player, 2, &[(0, 8)]);
    put(&mut r, target, b);
    set_creature(&mut r, target, |c| {
        let first = c.data.effects.iter().position(|x| x.kind == 0x49).unwrap() as u16;
        let k = tsl_rules::EFFECT_STARTS.iter().position(|p| p.0 == 0x49).unwrap();
        c.data.stats.rules.effect_ptrs[k] = first;
    });
    set_creature(&mut r, target, |c| c.data.effect_fields.vision = 6);
    remove(&mut r, target, a_id);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.vision, 0x0c);
}

#[test]
fn types_80_and_81_clear_the_actions_and_queue_theirs_and_the_summons_removal_ends_it() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let all = others(&r);
    let (target, summoned) = (all[0], all[1]);
    let e = effect(&mut r, 81, player, 0, &[]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert!(record.cleared_actions.contains(&(ObjectId(target), 1)));
    assert_eq!(record.rest_calls, [RestCall::Action34(ObjectId(target))]);
    let e = effect(&mut r, 80, player, 0, &[]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert_eq!(record.rest_calls, [RestCall::Action35(ObjectId(target), 0)]);
    // (6 and 89): the creature in object 1 goes through; the apply
    // is the game's (kept by the view).
    let mut e = effect(&mut r, 6, player, 2, &[]);
    e.objects[1] = summoned;
    let id = e.id;
    assert!(apply_with(&mut r, target, e, 0).0);
    let record = remove(&mut r, target, id);
    assert_eq!(record.rest_calls, [RestCall::Unsummon(ObjectId(summoned))]);
    // No creature there: nothing. (89's apply, is round 13's now, effect_spawn.rs: with
    // the arena's full party it isn't kept, so the effect is put in the list as ApplyEffect leaves it.)
    let e = effect(&mut r, 89, player, 2, &[]);
    let id = e.id;
    put(&mut r, target, e);
    assert!(remove(&mut r, target, id).rest_calls.is_empty());
}

#[test]
fn type_57_makes_a_timed_effect_for_a_player_character_and_time_stop_ends_its_hold() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // on a creature that isn't a player character: not kept.
    let e = effect(&mut r, 57, player, 0, &[]);
    assert!(!apply_with(&mut r, target, e, 0).0);
    // On the player character, instant, float 0 = 0.5: kept, and a new temporary type 0x39 (57
    // itself: its own handler keeps it, not being instant) from the same creator with float 0 =
    // 0.5 lasting |6 / 0.5| = 12 s.
    let is_pc = r.creature_of(player).unwrap().data.stats.is_pc;
    assert_ne!(is_pc, 0, "the arena's player is a player character");
    let mut e = effect(&mut r, 57, player, 0, &[]);
    e.floats[0] = 0.5f32.to_bits();
    let (kept, _) = apply_with(&mut r, player, e, 0);
    assert!(kept);
    let made: Vec<GameEffect> = of_kind(&r, player, 0x39).into_iter().filter(|x| x.subtype & 7 == 1).collect();
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!((made[0].subtype & 7, made[0].duration, made[0].floats[0], made[0].creator), (1, 12.0f32.to_bits(), 0.5f32.to_bits(), player));
    // Float 0 below 0.1, or not instant: kept, nothing made.
    let mut e = effect(&mut r, 57, player, 0, &[]);
    e.floats[0] = 0.05f32.to_bits();
    assert!(apply_with(&mut r, player, e, 0).0);
    let mut e = effect(&mut r, 57, player, 2, &[]);
    e.floats[0] = 1.0f32.to_bits();
    assert!(apply_with(&mut r, player, e, 0).0);
    assert_eq!(of_kind(&r, player, 0x39).into_iter().filter(|x| x.subtype & 7 == 1).count(), 1);
    // Time stop asks the server's active pause state, which the view doesn't
    // hold: answered as the game's unlifted handler (kept), nothing recorded. Its removal
    // : TogglePauseState(1), then.
    let e = effect(&mut r, 64, player, 2, &[]);
    let id = e.id;
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    assert!(record.rest_calls.is_empty());
    let record = remove(&mut r, target, id);
    assert_eq!(record.rest_calls, [RestCall::TogglePause(1), RestCall::ReleaseTimeStop(target)]);
}
