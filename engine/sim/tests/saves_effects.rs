use std::path::PathBuf;

use tsl_combat::{Message, creature_field as field};
use tsl_rules::effect_list::{apply_effect, remove_effect_by_id};
use tsl_rules::game_effect::GameEffect;
use tsl_sim::combat::with_view;
use tsl_sim::perception::Entry;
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

/// Creatures of the area that aren't the party's, in the area's order.
fn others(r: &Runner) -> Vec<u32> {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).filter(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp >= 10)).collect()
}

fn victim(r: &Runner) -> u32 {
    others(r)[0]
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

/// What one ApplyEffect left: kept, the combat record, the events queued, the visuals sent to
/// the clients and the floaty text shown to the creature.
struct Applied {
    kept: bool,
    record: CombatRecord,
    events: Vec<EffectEvent>,
    visuals: Vec<u16>,
    floaties: Vec<(ObjectId, u32)>,
}

fn apply_with(r: &mut Runner, target: u32, e: GameEffect, loading: u32) -> Applied {
    let (id, kind) = (e.id, e.kind);
    let mut observer = Lenient::new(&r.scripts.defs);
    let (record, events, visuals, floaties) = with_view(r, &mut observer, |v| {
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, loading, 1).expect("the handlers run");
        (v.combat.clone(), v.writes.events.clone(), v.writes.client_visuals.iter().map(|x| x.1.visual).collect::<Vec<_>>(), v.writes.floaties.clone())
    })
    .expect("a view");
    let kept = r.creature_of(target).unwrap().data.effects.iter().any(|x| x.id == id && x.kind == kind);
    Applied { kept, record, events, visuals, floaties }
}

fn remove(r: &mut Runner, target: u32, id: u64) -> CombatRecord {
    let mut observer = Lenient::new(&r.scripts.defs);
    with_view(r, &mut observer, |v| {
        remove_effect_by_id(v, ObjectId(target), id).expect("the handlers run");
        v.combat.clone()
    })
    .expect("a view")
}

/// MSVC's rand as RollDice(1, 20) takes it: the next seed and the roll (1..=20).
fn die(seed: u32) -> (u32, i32) {
    let next = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    (next, ((next >> 16) & 0x7fff) as i32 % 20 + 1)
}

/// A seed whose successive rolls are these.
fn seed_rolling(rolls: &[i32]) -> u32 {
    (1u32..).find(|&s| rolls.iter().fold((s, true), |(seed, ok), &want| { let (n, r) = die(seed); (n, ok && r == want) }).1).unwrap()
}

fn after(seed: u32, rolls: usize) -> u32 {
    (0..rolls).fold(seed, |s, _| die(s).0)
}

/// The creature's fortitude and will bonuses (the stats' own, read as bytes of an i8): +100 makes
/// every save these tests ask, -100 fails them all.
const PASSES: u8 = 50;
const FAILS: u8 = 0x9c;

fn set_saves(r: &mut Runner, id: u32, fort: u8, will: u8) {
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        c.data.stats.fort_bonus = fort;
        c.data.stats.will_bonus = will;
    }
}

/// The saving throw messages broadcast to `to`: (save, kind, d20, bonus, base, DC, the saver).
fn saves_sent(record: &CombatRecord, to: u32) -> Vec<[u32; 7]> {
    record.broadcasts.iter().filter(|b| b.0.0 == to && b.1.kind == 1).map(|b| b.1.ints[..7].try_into().unwrap()).collect()
}

fn made(s: &[u32; 7]) -> bool {
    (s[4] as u8 as i8 as i32).wrapping_add(s[3] as i32).wrapping_add(s[2] as i32) >= s[5] as i32
}

fn int(r: &Runner, c: u32, kind: u16, i: usize) -> Option<i32> {
    r.creature_of(c).unwrap().data.effects.iter().find(|x| x.kind == kind).map(|x| x.int(i))
}

fn has(r: &Runner, c: u32, kind: u16) -> bool {
    r.creature_of(c).unwrap().data.effects.iter().any(|x| x.kind == kind)
}

const DISEASED: u16 = 5;

fn world_time(r: &Runner) -> (u32, u32) {
    r.server.clock.world_time().unwrap_or((0, 0))
}

#[test]
fn a_poison_that_fails_its_save_ticks_on() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    set_saves(&mut r, target, FAILS, 0);
    // poison.2da row 10 (POISON_DAMAGE_KYBER_DART): DC 100, 18 s, every 6 s, 25 hit points.
    let e = effect(&mut r, 35, player, 2, &[(0, 10)]);
    let id = e.id;
    let seed = seed_rolling(&[7]);
    r.server.rand_seed = seed;
    let now = world_time(&r);
    let a = apply_with(&mut r, target, e, 0);
    // One d20, a fortitude save (1) of kind 0xc against DC 100, versus the creator: the message
    // goes to the creator (the creature isn't a player's).
    assert_eq!(r.server.rand_seed, after(seed, 1));
    let sent = saves_sent(&a.record, player);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0][0], sent[0][1], sent[0][2], sent[0][5], sent[0][6]), (1, 0xc, 7, 100, target));
    assert!(!made(&sent[0]));
    // Failed: the name goes out as floaty text, the voice chat 0x1c, and the effect is kept.
    assert!(a.kept);
    assert_eq!(a.record.poison_floaties, vec![(ObjectId(target), 49135)]);
    assert_eq!(a.record.voice_chats, vec![(ObjectId(target), 0x1c)]);
    // The effect: the world time in integers 1-4, DURATION 18, PERIOD 6, loading 0; float 0 is
    // 2.0 (one tick made); temporary for 18 s (the f32 of 18 * 1000.0).
    let eff = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.id == id).unwrap().clone();
    let ints: Vec<i32> = (0..8).map(|i| eff.int(i)).collect();
    assert_eq!(ints, vec![10, now.0 as i32, now.1 as i32, now.0 as i32, now.1 as i32, 18, 6, 0]);
    assert_eq!(f32::from_bits(eff.floats[0]), 2.0);
    assert_eq!(eff.subtype & 7, 1);
    assert_eq!(f32::from_bits(eff.duration), 18000.0);
    // The first ApplyPoisonDamage (ticks 1.0): a damage effect of 25 queued as an event from the
    // poison's creator (the hit point slot 14).
    let damage: Vec<_> = a.events.iter().filter(|e| e.kind == 5 && e.effect.kind == 38).collect();
    assert_eq!(damage.len(), 1);
    assert_eq!((damage[0].creator, damage[0].target), (player, ObjectId(target)));
    assert_eq!(damage[0].effect.int_or_zero(14), 25);
    // No removal was queued.
    assert!(!a.events.iter().any(|e| e.kind == 0xe));
    // The visual 0x3eb (instant: sent to the clients, not kept) and the creature's memory of it.
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!((c.effect_fields.poisoned, c.effect_fields.poison_effect), (1, id));
    assert!(a.visuals.contains(&0x3eb) || has(&r, target, 30), "visuals {:?}", a.visuals);
}

#[test]
fn a_poison_that_is_saved_against_ends_itself() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    set_saves(&mut r, target, PASSES, 0);
    // Row 3 (POISON_DAMAGE_MILD): DC 15.
    let e = effect(&mut r, 35, player, 2, &[(0, 3)]);
    let id = e.id;
    let seed = seed_rolling(&[12]);
    r.server.rand_seed = seed;
    let a = apply_with(&mut r, target, e, 0);
    let sent = saves_sent(&a.record, player);
    assert_eq!(sent.len(), 1);
    assert!(made(&sent[0]));
    // The made save: the removal is queued (kind 0xe, the effect itself), the effect still
    // enters the list (the handler answers 0), nothing else happens.
    assert_eq!(r.server.rand_seed, after(seed, 1));
    assert_eq!(a.events.iter().map(|e| (e.creator, e.target, e.kind, e.effect.id)).collect::<Vec<_>>(), vec![(player, ObjectId(target), 0xe, id)]);
    assert!(a.kept);
    assert!(a.record.voice_chats.is_empty() && a.record.poison_floaties.is_empty());
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!((c.effect_fields.poisoned, c.effect_fields.poison_effect), (0, u64::MAX));
    // Spell 7 or 0x26 shows the Force-resisted beam first (effect 105: the beam 0xfc5).
    for spell in [7, 0x26, 8] {
        let mut e = effect(&mut r, 35, player, 2, &[(0, 3)]);
        e.spell = spell;
        r.server.rand_seed = seed;
        let a = apply_with(&mut r, target, e, 0);
        assert_eq!(a.visuals.contains(&0xfc5), spell != 8, "spell {spell}");
        assert!(a.events.iter().any(|e| e.kind == 0xe));
    }
}

#[test]
fn a_poison_is_refused_by_immunity_the_dead_the_poisoned_and_loading_skips_the_save() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let others = others(&r);
    let race = r.server.rules.rule_tables.as_ref().unwrap().races.len() as i32;
    r.server.rand_seed = 99;
    // Loading: no save (the seed is left), the visual and the creature's memory, nothing queued.
    let e = effect(&mut r, 35, player, 2, &[(0, 10)]);
    let id = e.id;
    let a = apply_with(&mut r, target, e, 1);
    assert_eq!(r.server.rand_seed, 99);
    assert!(a.kept && a.events.is_empty() && a.record.broadcasts.is_empty());
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.poison_effect, id);
    // Poisoned already: the removal of the new one, before any save.
    let e = effect(&mut r, 35, player, 2, &[(0, 10)]);
    let second = e.id;
    let a = apply_with(&mut r, target, e, 0);
    assert_eq!(a.events.iter().map(|e| (e.kind, e.effect.id)).collect::<Vec<_>>(), vec![(0xe, second)]);
    assert_eq!(r.server.rand_seed, 99);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.poison_effect, id);
    // A dead creature (0 hit points): the removal.
    let dead = others[1];
    if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(dead)) {
        c.data.object.current_hp = 0;
    }
    let e = effect(&mut r, 35, player, 2, &[(0, 10)]);
    let third = e.id;
    let a = apply_with(&mut r, dead, e, 0);
    assert_eq!(a.events.iter().map(|e| (e.kind, e.effect.id)).collect::<Vec<_>>(), vec![(0xe, third)]);
    assert_eq!(r.creature_of(dead).unwrap().data.effect_fields.poisoned, 0);
    // Immunity to poison (22, which 2, any race and alignment): 0x3e {object 0 = the creature,
    // integers 0, 0, 0x2000} to the creator and to the creature, then the removal.
    let other = others[2];
    let immunity = effect(&mut r, 22, player, 2, &[(0, 2), (1, race), (2, 0), (3, 0)]);
    apply_with(&mut r, other, immunity, 0);
    let e = effect(&mut r, 35, player, 2, &[(0, 10)]);
    let fourth = e.id;
    let a = apply_with(&mut r, other, e, 0);
    let sends: Vec<(u32, u16)> = a.record.sends.iter().map(|s| (s.0.0, s.1)).collect();
    assert_eq!(sends, vec![(player, 0x3e), (other, 0x3e)]);
    let message = Message::new(0).object(0, other).int(0, 0).int(1, 0).int(2, 0x2000);
    assert!(a.record.sends.iter().all(|s| s.2.as_ref().is_some_and(|m| m.objects == message.objects && m.ints == message.ints)));
    assert_eq!(a.events.iter().map(|e| (e.kind, e.effect.id)).collect::<Vec<_>>(), vec![(0xe, fourth)]);
    assert_eq!(r.server.rand_seed, 99);
}

#[test]
fn a_disease_that_fails_its_first_save_incubates() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    set_saves(&mut r, target, FAILS, 0);
    // disease.2da row 6 (Mummy_Rot): First_Save 20, Incu_Hours 1. An instant effect turns
    // permanent.
    let e = effect(&mut r, 5, player, 0, &[(0, 6)]);
    let id = e.id;
    let seed = seed_rolling(&[3]);
    r.server.rand_seed = seed;
    let now = world_time(&r);
    let a = apply_with(&mut r, target, e, 0);
    assert_eq!(r.server.rand_seed, after(seed, 1));
    // Fortitude (1) of kind 5 against the row's First_Save, versus the creator.
    let sent = saves_sent(&a.record, player);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0][0], sent[0][1], sent[0][5], sent[0][6]), (1, 5, 20, target));
    assert!(!made(&sent[0]));
    assert!(a.kept);
    let eff = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.id == id).unwrap().clone();
    assert_eq!(eff.subtype & 7, 2);
    // The next tick (integers 3-4): now plus an hour of the module's minutes (the timer's day is
    // 24 hours: a day's milliseconds over 24 hours is an hour's) in milliseconds.
    let hour = r.server.clock.day_ms / 24;
    let mut next = (now.0, now.1 + hour);
    if next.1 >= r.server.clock.day_ms {
        next = (next.0 + 1, next.1 - r.server.clock.day_ms);
    }
    assert_eq!((eff.int(3), eff.int(4)), (next.0 as i32, next.1 as i32));
    // The floaty text to the creature (data 0), and the copy as a visual (0x33) applied.
    assert_eq!(a.floaties, vec![(ObjectId(target), 0)]);
    assert!(int(&r, target, 30, 0) == Some(0x33) || a.visuals.contains(&0x33), "visuals {:?}", a.visuals);
    // Diseased already: the second is not kept (1) and rolls nothing.
    let e = effect(&mut r, 5, player, 2, &[(0, 4)]);
    r.server.rand_seed = 77;
    let a = apply_with(&mut r, target, e, 0);
    assert!(!a.kept);
    assert_eq!(r.server.rand_seed, 77);
}

#[test]
fn a_disease_that_is_saved_against_is_not_kept() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    set_saves(&mut r, target, PASSES, 0);
    let e = effect(&mut r, 5, player, 2, &[(0, 4)]);
    let seed = seed_rolling(&[15]);
    r.server.rand_seed = seed;
    let a = apply_with(&mut r, target, e, 0);
    let sent = saves_sent(&a.record, player);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0][1], sent[0][5]), (5, 12));
    assert!(made(&sent[0]));
    assert_eq!(r.server.rand_seed, after(seed, 1));
    // Made: 1, nothing else - no floaty text, no copy, no integers.
    assert!(!a.kept && a.floaties.is_empty() && a.events.is_empty());
    assert!(!has(&r, target, 30) && !has(&r, target, DISEASED));
}

#[test]
fn a_disease_is_refused_by_immunity_and_loading_skips_everything() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let others = others(&r);
    let target = others[0];
    let race = r.server.rules.rule_tables.as_ref().unwrap().races.len() as i32;
    r.server.rand_seed = 55;
    // Loading: the copy as a visual only (and kept: 0); no save, no floaty text, no integers.
    let e = effect(&mut r, 5, player, 2, &[(0, 4)]);
    let id = e.id;
    let a = apply_with(&mut r, target, e, 1);
    assert!(a.kept && a.floaties.is_empty() && a.record.broadcasts.is_empty());
    assert_eq!(r.server.rand_seed, 55);
    let eff = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.id == id).unwrap().clone();
    assert_eq!((eff.int(3), eff.int(4)), (0, 0));
    // Immunity (3): 0x7d {object 0 = the creature} to the creator and the creature; 1.
    let other = others[1];
    let immunity = effect(&mut r, 22, player, 2, &[(0, 3), (1, race), (2, 0), (3, 0)]);
    apply_with(&mut r, other, immunity, 0);
    let e = effect(&mut r, 5, player, 2, &[(0, 4)]);
    let a = apply_with(&mut r, other, e, 0);
    assert!(!a.kept);
    let sends: Vec<(u32, u16)> = a.record.sends.iter().map(|s| (s.0.0, s.1)).collect();
    assert_eq!(sends, vec![(player, 0x7d), (other, 0x7d)]);
    assert!(a.record.sends.iter().all(|s| s.2.as_ref().is_some_and(|m| m.objects == vec![other] && m.ints.is_empty())));
    assert_eq!(r.server.rand_seed, 55);
}

/// Sets the caster in the visible lists of the first two other creatures, one that makes its will
/// saves and one that fails them, and in a third's with a state already on it; a fourth has no
/// entry for the caster.
struct Crowd {
    caster: u32,
    makes: u32,
    fails: u32,
    unseen: u32,
}

fn crowd(r: &mut Runner) -> Crowd {
    let caster = r.server.party.creatures[0];
    let o = others(r);
    let (makes, fails, unseen) = (o[0], o[1], o[2]);
    set_saves(r, makes, 0, PASSES);
    set_saves(r, fails, 0, FAILS);
    for id in [makes, fails] {
        r.server.state_mut(id).perception.visible.push(Entry { id: caster, flags: 0x01 });
    }
    // Every other creature does not see the caster: the unseen fighter, and Mira, whose saved
    // party flag is clear (so `others` lists her) and who hears the caster at the 20 m the load's
    // CSWParty::AddCharacter gives a follower.
    let all: Vec<u32> = r.server.area.as_ref().unwrap().list.iter().map(|x| x.0).filter(|&x| x != makes && x != fails && r.creature_of(x).is_some()).collect();
    for id in all {
        r.server.state_mut(id).perception.visible.retain(|e| e.id != caster);
    }
    debug_assert!(r.server.state(unseen).is_none_or(|s| s.perception.entry(caster).is_none()));
    Crowd { caster, makes, fails, unseen }
}

fn flags(r: &Runner, owner: u32, id: u32) -> Option<u8> {
    r.server.state(owner).unwrap().perception.visible.iter().find(|e| e.id == id).map(|e| e.flags)
}

#[test]
fn sanctuary_saves_per_creature_that_sees_the_caster() {
    let Some(mut r) = arena() else { return };
    let c = crowd(&mut r);
    // The fighter that fails was fighting the caster: it loses sight of it and leaves combat.
    if let Some(tsl_sim::area::Thing::Creature(x)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(c.fails)) {
        x.data.combat_round.creature_fields.push((field::IN_COMBAT.0, 1));
        x.data.combat_round.creature_fields.push((field::LAST_ATTACK_TARGET.0, c.caster));
    }
    // Sanctuary with a save DC of 15 in integer 4 (a byte).
    let e = effect(&mut r, 63, c.caster, 2, &[(4, 15)]);
    let id = e.id;
    let seed = seed_rolling(&[10, 10]);
    r.server.rand_seed = seed;
    let a = apply_with(&mut r, c.caster, e, 0);
    // Two saves, in the area's order, each a will save (3) of kind 0 versus the caster.
    let area: Vec<u32> = r.server.area.as_ref().unwrap().list.iter().map(|x| x.0).collect();
    let order: Vec<u32> = area.into_iter().filter(|&x| x == c.makes || x == c.fails).collect();
    let sent = saves_sent(&a.record, c.caster);
    assert_eq!(sent.iter().map(|s| s[6]).collect::<Vec<_>>(), order);
    assert!(sent.iter().all(|s| s[0] == 3 && s[1] == 0 && s[5] == 15));
    assert_eq!(r.server.rand_seed, after(seed, 2));
    // A failed save sets the entry's bits 2-3 to 1, a made one to 2; the others are not touched.
    for s in &sent {
        let (owner, want) = if made(s) { (c.makes, 0x01 & 0xf3 | 8) } else { (c.fails, 0x01 & 0xf3 | 4) };
        assert_eq!(s[6], owner);
        assert_eq!(flags(&r, owner, c.caster), Some(want));
    }
    assert_eq!(flags(&r, c.unseen, c.caster), None);
    assert_eq!(a.record.sanctuary_breaks, vec![(ObjectId(c.caster), ObjectId(c.fails))]);
    // : the creature that failed leaves combat and forgets its target.
    assert_eq!(tsl_sim::combat::field(&r, c.fails, field::IN_COMBAT), 0);
    assert_eq!(tsl_sim::combat::field(&r, c.fails, field::LAST_ATTACK_TARGET), 0x7f00_0000);
    // The caster is on the module's list, once, and the effect is kept.
    assert!(a.kept);
    assert_eq!(r.server.sanctuary, vec![c.caster]);
    let again = effect(&mut r, 63, c.caster, 2, &[(4, 15)]);
    apply_with(&mut r, c.caster, again, 0);
    assert_eq!(r.server.sanctuary, vec![c.caster], "AddUnique");
    let _ = id;
}

#[test]
fn sanctuary_taken_off_clears_the_bits_and_the_lists() {
    let Some(mut r) = arena() else { return };
    let c = crowd(&mut r);
    let e = effect(&mut r, 63, c.caster, 2, &[(4, 15)]);
    let id = e.id;
    r.server.rand_seed = seed_rolling(&[10, 10]);
    apply_with(&mut r, c.caster, e, 0);
    assert_eq!(flags(&r, c.makes, c.caster).map(|f| f >> 2 & 3), Some(2));
    assert_eq!(flags(&r, c.fails, c.caster).map(|f| f >> 2 & 3), Some(1));
    // A second sanctuary keeps the module's entry and the visible lists as they are; only the
    // creature whose save was made has its bits cleared (the removal clears state 2 at once).
    let second = effect(&mut r, 63, c.caster, 2, &[(4, 15)]);
    let second_id = second.id;
    apply_with(&mut r, c.caster, second, 0);
    remove(&mut r, c.caster, id);
    assert_eq!(flags(&r, c.makes, c.caster).map(|f| f >> 2 & 3), Some(0));
    assert_eq!(flags(&r, c.fails, c.caster).map(|f| f >> 2 & 3), Some(1), "another sanctuary is left");
    assert_eq!(r.server.sanctuary, vec![c.caster]);
    // The last one off: the module's list drops the caster and the creatures that failed lose it
    // from their visible lists.
    remove(&mut r, c.caster, second_id);
    assert!(r.server.sanctuary.is_empty());
    assert_eq!(flags(&r, c.fails, c.caster), None);
    assert_eq!(flags(&r, c.makes, c.caster), Some(0x01));
    // An invisibility effect (47) left alone keeps the module's entry but not the lists.
    let third = effect(&mut r, 63, c.caster, 2, &[(4, 15)]);
    let third_id = third.id;
    apply_with(&mut r, c.caster, third, 0);
    let invisible = effect(&mut r, 47, c.caster, 2, &[]);
    apply_with(&mut r, c.caster, invisible, 0);
    assert_eq!(r.server.sanctuary, vec![c.caster]);
    remove(&mut r, c.caster, third_id);
    assert_eq!(r.server.sanctuary, vec![c.caster], "the invisibility keeps the module's entry");
}

#[test]
fn sanctuary_does_nothing_for_a_creature_without_an_area_entry_to_save() {
    let Some(mut r) = arena() else { return };
    let caster = r.server.party.creatures[0];
    // Nobody has the caster in their visible list: no saves at all, only the module's list.
    for id in others(&r) {
        r.server.state_mut(id).perception.visible.retain(|e| e.id != caster);
    }
    r.server.rand_seed = 4242;
    let e = effect(&mut r, 63, caster, 2, &[(4, 15)]);
    let a = apply_with(&mut r, caster, e, 0);
    assert_eq!(r.server.rand_seed, 4242);
    assert!(a.kept && a.record.broadcasts.is_empty());
    assert_eq!(r.server.sanctuary, vec![caster]);
}
