use std::path::PathBuf;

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

fn remove(r: &mut Runner, target: u32, id: u64) {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| {
        remove_effect_by_id(v, ObjectId(target), id).expect("the handlers run");
    })
    .expect("a view");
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

#[test]
fn heal_force_points_adds_to_current_and_bonus_up_to_the_maximum_and_says_so() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    let max = {
        let mut observer = Lenient::new(&r.scripts.defs);
        with_view(&mut r, &mut observer, |v| tsl_rules::creature::max_force_points(&*v, ObjectId(target)).expect("the maximum") as i32).expect("a view")
    };
    // : (current + bonus, as a short) + integer 0, no more than GetMaxForcePoints
    // stored as the current points; always answers 1 (never kept); feedback 0xe4 to the creature
    // with itself as object 0 and the amount as integer 0.
    set_creature(&mut r, target, |c| {
        c.data.stats.rules.current_force_points = 5;
        c.data.stats.rules.force_points_bonus = 3;
    });
    let e = effect(&mut r, 96, player, 0, &[(0, 1000)]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert_eq!(r.creature_of(target).unwrap().data.stats.rules.current_force_points as i32, max.min(1008));
    let sent: Vec<_> = record.sends.iter().filter(|s| s.0 == ObjectId(target) && s.1 == 0xe4).collect();
    assert_eq!(sent.len(), 1);
    let data = sent[0].2.as_ref().expect("data");
    assert_eq!((data.objects[0], data.ints[0]), (target, 1000));
    // A small amount, from the bonus-less sum, can be below the maximum.
    set_creature(&mut r, target, |c| {
        c.data.stats.rules.current_force_points = 5;
        c.data.stats.rules.force_points_bonus = 3;
    });
    let e = effect(&mut r, 96, player, 0, &[(0, -2)]);
    apply_with(&mut r, target, e, 0);
    assert_eq!(r.creature_of(target).unwrap().data.stats.rules.current_force_points as i32, max.min(6));
    // The sum is a short: 32767 + 1 wraps before the amount is added.
    set_creature(&mut r, target, |c| {
        c.data.stats.rules.current_force_points = 0x7fff;
        c.data.stats.rules.force_points_bonus = 1;
    });
    let e = effect(&mut r, 96, player, 0, &[(0, 4)]);
    apply_with(&mut r, target, e, 0);
    assert_eq!(r.creature_of(target).unwrap().data.stats.rules.current_force_points as i32, max.min(-0x8000 + 4));
}

#[test]
fn a_type_54_effect_is_copied_as_a_visual_with_its_integer_and_69_does_nothing() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // : kept (0); a copy (same id) made type 0x1e with integer 0 as the effect's.
    let e = effect(&mut r, 54, player, 2, &[(0, 0x77)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    let visuals = of_kind(&r, target, 0x1e);
    assert_eq!(visuals.iter().map(|x| (x.id, x.int(0))).collect::<Vec<_>>(), vec![(id, Some(0x77))]);
    // : reads integer 0, copies and deletes the copy; answers 1: nothing is kept.
    let before = r.creature_of(target).unwrap().data.effects.len();
    let e = effect(&mut r, 69, player, 2, &[(0, 3)]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert_eq!(r.creature_of(target).unwrap().data.effects.len(), before);
}

#[test]
fn type_53_sets_its_flag_and_applies_an_ac_decrease_and_a_spell_failure() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    let any = r.creature_of(target).unwrap().data.effect_fields.flag_53;
    assert_eq!(any, 0);
    // : = 1, then the copies: 0x31 (integers 0 = 0, 1 = integer 0 of the
    // effect, 2 = "any race", 5 = 0x4007) and 0x19 (integer 0 = 0x1e); kept (0).
    let e = effect(&mut r, 53, player, 2, &[(0, 6), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
    let id = e.id;
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.flag_53, 1);
    let ac = of_kind(&r, target, 0x31);
    assert_eq!(ac.len(), 1);
    assert_eq!((ac[0].id, ac[0].int(0), ac[0].int(1), ac[0].int(5)), (id, Some(0), Some(6), Some(0x4007)));
    let failure = of_kind(&r, target, 0x19);
    assert_eq!(failure.iter().map(|x| (x.id, x.int(0))).collect::<Vec<_>>(), vec![(id, Some(0x1e))]);
    // Taking 53 off clears the flag (effect_handlers.rs's removal).
    remove(&mut r, target, id);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.flag_53, 0);
    // A plot creature refuses it (1) with nothing done, not even the flag.
    set_creature(&mut r, target, |c| c.data.object.plot = 1);
    let e = effect(&mut r, 53, player, 2, &[(0, 6), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.flag_53, 0);
}

#[test]
fn type_84_applies_a_temporary_six_second_copy_of_itself_only_when_instant() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // : a duration type other than instant (the subtype's low bits): refused (1).
    let e = effect(&mut r, 84, player, 2, &[]);
    let (kept, record) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    assert!(record.events.is_empty());
    // An instant one: a new type 0x54 effect from the same creator, temporary, 6.0 s, applied
    // (and refused in its turn by this same handler, being temporary); the instant one is kept.
    let e = effect(&mut r, 84, player, 0, &[]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(kept);
    assert!(of_kind(&r, target, 0x54).iter().all(|x| x.subtype & 7 == 0), "the temporary copy is refused by its own handler");
}

#[test]
fn type_86_heals_its_creator_by_the_lesser_of_its_two_integers() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // : the creator (the player) gets a type 0x27 heal, instant, of min(int 0, int 1)
    // answers 1: the effect itself is not kept on the target.
    set_creature(&mut r, player, |c| c.data.object.current_hp = 1.max(c.data.object.current_hp - 5));
    let before = r.creature_of(player).unwrap().data.object.current_hp;
    let e = effect(&mut r, 86, player, 2, &[(0, 4), (1, 9)]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
    let after = r.creature_of(player).unwrap().data.object.current_hp;
    assert_eq!(after, before + 4, "min(4, 9) hit points");
    set_creature(&mut r, player, |c| c.data.object.current_hp -= 10);
    let before = r.creature_of(player).unwrap().data.object.current_hp;
    let e = effect(&mut r, 86, player, 2, &[(0, 9), (1, 2)]);
    apply_with(&mut r, target, e, 0);
    assert_eq!(r.creature_of(player).unwrap().data.object.current_hp, before + 2, "min(9, 2) hit points");
    // No creator: nothing, still 1.
    let e = effect(&mut r, 86, 0x7f00_0000, 2, &[(0, 4), (1, 9)]);
    let (kept, _) = apply_with(&mut r, target, e, 0);
    assert!(!kept);
}

#[test]
fn invisibility_puts_the_creature_on_the_modules_list_until_the_last_cover_goes() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = others(&r)[0];
    // : AddUnique(the creature's id) on the module's list; kept (0).
    let a = effect(&mut r, 47, player, 2, &[]);
    let a_id = a.id;
    let (kept, _) = apply_with(&mut r, target, a, 0);
    assert!(kept);
    assert_eq!(r.server.sanctuary, vec![target]);
    let b = effect(&mut r, 47, player, 2, &[]);
    let b_id = b.id;
    apply_with(&mut r, target, b, 0);
    assert_eq!(r.server.sanctuary, vec![target], "AddUnique");
    // : another 0x2f (or 0x3f) effect, by id, keeps the entry; the last one drops it.
    remove(&mut r, target, a_id);
    assert_eq!(r.server.sanctuary, vec![target]);
    remove(&mut r, target, b_id);
    assert!(r.server.sanctuary.is_empty());
    // A sanctuary (63) counts as cover for an invisibility's removal.
    let a = effect(&mut r, 47, player, 2, &[]);
    let a_id = a.id;
    apply_with(&mut r, target, a, 0);
    let s = effect(&mut r, 63, player, 2, &[(4, 15)]);
    apply_with(&mut r, target, s, 0);
    remove(&mut r, target, a_id);
    assert_eq!(r.server.sanctuary, vec![target]);
}
