use std::path::PathBuf;

use tsl_rules::effect_list::{apply_effect, remove_effect_by_id};
use tsl_rules::game_effect::GameEffect;
use tsl_sim::combat::with_view;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::{ObjectId, combat_view::CombatRecord, rules_view::EffectEvent};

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

fn victim(r: &Runner) -> u32 {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp >= 10)).expect("a creature")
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

/// What ApplyEffect(effect, loading, 1) did: whether the effect was kept, the record, and the
/// events the handlers queued (CServerAIMaster::AddEventDeltaTime).
fn apply_with(r: &mut Runner, target: u32, e: GameEffect, loading: u32) -> (bool, CombatRecord, Vec<EffectEvent>) {
    let (id, kind) = (e.id, e.kind);
    let mut observer = Lenient::new(&r.scripts.defs);
    let (record, events) = with_view(r, &mut observer, |v| {
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, loading, 1).expect("the handlers run");
        (v.combat.clone(), v.writes.events.clone())
    })
    .expect("a view");
    let kept = r.creature_of(target).unwrap().data.effects.iter().any(|x| x.id == id && x.kind == kind);
    (kept, record, events)
}

fn apply(r: &mut Runner, target: u32, e: GameEffect) -> (bool, CombatRecord) {
    let (kept, record, _) = apply_with(r, target, e, 0);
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

fn round_more_extra(r: &Runner, c: u32) -> u32 {
    r.creature_of(c).unwrap().data.combat_round.get(0xaf4, 4)
}

/// MSVC's rand as RollDice(1, 20) takes it: the next seed and the roll (1..=20).
fn die(seed: u32) -> (u32, i32) {
    let next = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    (next, ((next >> 16) & 0x7fff) as i32 % 20 + 1)
}

/// A seed whose successive rolls satisfy the tests (one per roll).
fn seed_where(tests: &[&dyn Fn(i32) -> bool]) -> u32 {
    (1u32..).find(|&s| tests.iter().fold((s, true), |(seed, ok), t| { let (n, r) = die(seed); (n, ok && t(r)) }).1).unwrap()
}

fn after(seed: u32, rolls: usize) -> u32 {
    (0..rolls).fold(seed, |s, _| die(s).0)
}

/// The class levels' sum of a PC (CSWSCreatureStats::GetLevel(0) for a player's character).
fn pc_level(r: &Runner, c: u32) -> i32 {
    let st = &r.creature_of(c).unwrap().data.stats.rules;
    st.classes.iter().take(st.class_count as usize).map(|c| c.level as i32).sum()
}

const NOBODY: u32 = 0x7f00_0000;

#[test]
fn modify_attacks_moves_the_rounds_second_extra_attack_count() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let base = round_more_extra(&r, target);
    let a = effect(&mut r, 44, player, 2, &[(0, 2)]);
    let a_id = a.id;
    assert!(apply(&mut r, target, a).0);
    assert_eq!(round_more_extra(&r, target), base.wrapping_add(2));
    let b = effect(&mut r, 44, player, 2, &[(0, -5)]);
    assert!(apply(&mut r, target, b).0);
    assert_eq!(round_more_extra(&r, target), base.wrapping_add(2).wrapping_sub(5));
    // : minus integer 0 on the way out.
    remove(&mut r, target, a_id);
    assert_eq!(round_more_extra(&r, target), base.wrapping_sub(5));
}

#[test]
fn a_disguise_swaps_the_appearance_and_a_second_one_replaces_the_first() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let original = r.creature_of(target).unwrap().data.stats.appearance_type;
    let (look_a, look_b) = (original.wrapping_add(1) as i32, original.wrapping_add(2) as i32);
    let a = effect(&mut r, 62, player, 2, &[(0, look_a), (1, 0)]);
    let a_id = a.id;
    let (kept, record, _) = apply_with(&mut r, target, a, 0);
    // : kept, SetDisguise(integer 0, effect, loading 0, 0): the old appearance kept
    // the new one in the stats, set, the creature moved to a safe spot.
    assert!(kept);
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!((c.stats.appearance_type as i32, c.disguise_appearance, c.is_disguised), (look_a, original, 1));
    // writes the WORD too: the 'P' record the client's update carries reads it.
    assert_eq!(c.appearance.appearance_type as i32, look_a);
    assert_eq!(record.disguises, vec![(ObjectId(target), look_a, 0)]);
    // A second disguise: the first gets integer 1 = 1 and is removed by id - its removal, with
    // integer 1 set, is RemoveDisguise alone - and then SetDisguise runs again.
    let b = effect(&mut r, 62, player, 2, &[(0, look_b), (1, 0)]);
    let b_id = b.id;
    let (kept, record, _) = apply_with(&mut r, target, b, 0);
    assert!(kept);
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!((c.stats.appearance_type as i32, c.disguise_appearance, c.is_disguised), (look_b, original, 1));
    assert!(!c.effects.iter().any(|x| x.id == a_id), "the older disguise is gone");
    assert!(c.effects.iter().any(|x| x.id == b_id));
    assert_eq!(record.disguise_removals, vec![ObjectId(target)]);
    assert_eq!(record.disguises, vec![(ObjectId(target), look_b, 0)]);
    // : taking the disguise off puts the appearance back.
    remove(&mut r, target, b_id);
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!((c.stats.appearance_type, c.is_disguised), (original, 0));
    assert_eq!(c.appearance.appearance_type, original, "puts back too");
}

#[test]
fn a_disguise_is_refused_on_the_dead_unless_the_game_is_loading() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let original = r.creature_of(target).unwrap().data.stats.appearance_type;
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(target)) {
        c.data.object.current_hp = 0;
    }
    let a = effect(&mut r, 62, player, 2, &[(0, 99), (1, 0)]);
    // 1 (not kept) and nothing done: GetDead is asked only when not loading.
    let (kept, record, _) = apply_with(&mut r, target, a, 0);
    assert!(!kept);
    assert!(record.disguises.is_empty());
    assert_eq!(r.creature_of(target).unwrap().data.stats.appearance_type, original);
    // Loading skips the check.
    let b = effect(&mut r, 62, player, 2, &[(0, 99), (1, 0)]);
    let (kept, record, _) = apply_with(&mut r, target, b, 1);
    assert!(kept);
    assert_eq!(record.disguises, vec![(ObjectId(target), 99, 1)]);
}

#[test]
fn dispel_all_rolls_once_per_effect_id_against_the_makers_level() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let level = pc_level(&r, player);
    // Effects the dispel can take: magical, temporary or permanent. Spell 100 (a pair sharing
    // an id: one roll), spell 200, and two it can't take (not magical; equipped).
    let mut a = effect(&mut r, 61, player, 2, &[]);
    a.spell = 100;
    let mut a2 = effect(&mut r, 61, player, 2, &[]);
    a2.spell = 100;
    a2.id = a.id;
    let mut b = effect(&mut r, 61, player, 1, &[]);
    b.spell = 200;
    let mut plain = effect(&mut r, 61, player, 2, &[]);
    plain.subtype = 2;
    plain.spell = 300;
    let mut worn = effect(&mut r, 61, player, 3, &[]);
    worn.spell = 400;
    let (a_id, b_id) = (a.id, b.id);
    for e in [a, a2, b, plain, worn] {
        assert!(apply(&mut r, target, e).0);
    }
    // The maker is the dispeller (a PC of the same level): a win needs roll + L > L + 11, a
    // roll of 12 or more. First effect rolls 12+, the second 11-: one spell dispelled.
    let seed = seed_where(&[&|x| x >= 12, &|x| x <= 11]);
    r.server.rand_seed = seed;
    let dispel = effect(&mut r, 51, player, 1, &[]);
    let (kept, record, events) = apply_with(&mut r, target, dispel, 0);
    assert!(!kept);
    // Two rolls only: the pair's second effect, the plain one and the equipped one were skipped.
    assert_eq!(r.server.rand_seed, after(seed, 2));
    let events: Vec<_> = events.iter().map(|e| (e.creator, e.target, e.kind, e.effect.id)).collect();
    assert_eq!(events, vec![(player, ObjectId(target), 0xe, a_id)]);
    // The target's client and the dispeller's (someone else's) are told: object 0 the target,
    // integer 0 the number of spells, then the spells.
    assert_eq!(record.dispel_messages, vec![(target, target, vec![1, 100]), (player, target, vec![1, 100])]);
    // Both won: both spells, in list order, and the pair counted once.
    let seed = seed_where(&[&|x| x >= 12, &|x| x >= 12]);
    r.server.rand_seed = seed;
    let dispel = effect(&mut r, 51, player, 1, &[]);
    let (_, record, events) = apply_with(&mut r, target, dispel, 0);
    assert_eq!(events.iter().map(|e| e.effect.id).collect::<Vec<_>>(), vec![a_id, b_id]);
    assert_eq!(record.dispel_messages[0], (target, target, vec![2, 100, 200]));
    // Nobody cast it: nothing rolled, nothing done.
    r.server.rand_seed = 12345;
    let dispel = effect(&mut r, 51, NOBODY, 1, &[]);
    let (kept, record, events) = apply_with(&mut r, target, dispel, 0);
    assert!(!kept && events.is_empty() && record.dispel_messages.is_empty());
    assert_eq!(r.server.rand_seed, 12345);
    let _ = level;
}

#[test]
fn dispel_all_adds_the_dispellers_level_and_sets_the_makers_against_it() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let level = pc_level(&r, player);
    // An effect nobody made (no creature: level 0): a win is roll + L > 11. Without a spell id
    // (-1) no message is made, but the removal is still queued.
    let mut a = effect(&mut r, 61, NOBODY, 2, &[]);
    a.spell = -1;
    let a_id = a.id;
    assert!(apply(&mut r, target, a).0);
    for roll_needed in [1, 20] {
        let seed = seed_where(&[&|x| x == roll_needed]);
        r.server.rand_seed = seed;
        let dispel = effect(&mut r, 51, player, 1, &[]);
        let (_, record, events) = apply_with(&mut r, target, dispel, 0);
        let wins = roll_needed + level > 11;
        assert_eq!(events.len(), wins as usize, "roll {roll_needed} at level {level}");
        if wins {
            assert_eq!(events[0].effect.id, a_id);
        }
        assert!(record.dispel_messages.is_empty());
        assert_eq!(r.server.rand_seed, after(seed, 1));
    }
}

#[test]
fn dispel_best_takes_the_first_effect_it_beats_and_tells_only_the_target() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let level = pc_level(&r, player);
    // Two effects nobody made: the first untried one is rolled for, a win is roll + L > 11 (the
    // game's "best level" local stays 0). A loss goes on to the next.
    let mut a = effect(&mut r, 61, NOBODY, 2, &[]);
    a.spell = 100;
    let mut b = effect(&mut r, 61, NOBODY, 2, &[]);
    b.spell = 200;
    let (a_id, b_id) = (a.id, b.id);
    assert!(apply(&mut r, target, a).0);
    assert!(apply(&mut r, target, b).0);
    let wins = |roll: i32| roll + level > 11;
    // Win on the first roll: its removal, and {object 0 = target; integer 0 = 1, integer 1 = the
    // spell} to the target's client only.
    let seed = (1u32..).find(|&s| wins(die(s).1)).unwrap();
    r.server.rand_seed = seed;
    let dispel = effect(&mut r, 52, player, 1, &[]);
    let (kept, record, events) = apply_with(&mut r, target, dispel, 0);
    assert!(!kept);
    assert_eq!(events.iter().map(|e| (e.creator, e.kind, e.effect.id)).collect::<Vec<_>>(), vec![(player, 0xe, a_id)]);
    assert_eq!(record.dispel_messages, vec![(target, target, vec![1, 100])]);
    assert_eq!(r.server.rand_seed, after(seed, 1));
    // Lose then win (only where a loss is possible at this level): the second effect goes.
    if let Some(seed) = (1u32..200_000).find(|&s| !wins(die(s).1) && wins(die(die(s).0).1)) {
        r.server.rand_seed = seed;
        let dispel = effect(&mut r, 52, player, 1, &[]);
        let (_, record, events) = apply_with(&mut r, target, dispel, 0);
        assert_eq!(events.iter().map(|e| e.effect.id).collect::<Vec<_>>(), vec![b_id]);
        assert_eq!(record.dispel_messages, vec![(target, target, vec![1, 200])]);
        assert_eq!(r.server.rand_seed, after(seed, 2));
        // Lose both: no event, the seed advanced twice, the loop ends.
        if let Some(seed) = (1u32..200_000).find(|&s| !wins(die(s).1) && !wins(die(die(s).0).1)) {
            r.server.rand_seed = seed;
            let dispel = effect(&mut r, 52, player, 1, &[]);
            let (_, record, events) = apply_with(&mut r, target, dispel, 0);
            assert!(events.is_empty() && record.dispel_messages.is_empty());
            assert_eq!(r.server.rand_seed, after(seed, 2));
        }
    }
}
