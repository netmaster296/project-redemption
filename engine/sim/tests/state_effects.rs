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

/// A living creature outside the party.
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

/// ApplyEffect(effect, 0, 1) as ApplyEffectToObject calls it: whether it was kept, what the view
/// recorded.
fn apply(r: &mut Runner, target: u32, e: GameEffect) -> (bool, CombatRecord) {
    let id = e.id;
    let kind = e.kind;
    let mut observer = Lenient::new(&r.scripts.defs);
    let record = with_view(r, &mut observer, |v| {
        let handle = v.add_loose(e);
        apply_effect(v, ObjectId(target), handle, 0, 1).expect("the handlers run");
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

/// The creature's effects as (type, integer 0, duration type).
fn list(r: &Runner, c: u32) -> Vec<(u16, i32, u16)> {
    r.creature_of(c).unwrap().data.effects.iter().map(|e| (e.kind, e.int(0), e.subtype & 7)).collect()
}

fn held(r: &Runner, c: u32) -> u8 {
    r.creature_of(c).unwrap().data.effect_fields.held
}

fn commandable(r: &Runner, c: u32) -> bool {
    r.server.state(c).is_none_or(|s| s.commandable)
}

#[test]
fn a_stun_holds_the_creature_through_a_state_effect_and_its_removal_lets_it_go() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let e = effect(&mut r, 8, player, 1, &[(0, 4)]);
    let id = e.id;
    let (kept, record) = apply(&mut r, target, e);
    assert!(kept, "{:?}", list(&r, target));
    // 8: an AI state (0xfffffeff) copy, the state byte, a new innate 9 (integer 0 the state,
    // the creator's) which clears the actions (ClearAllActions(1)) and the round's, holds the
    // creature (-3, with the visual 0x7d2: copies of the innate 9) and sets the ambient
    // animation (state 4: 2).
    let effects = list(&r, target);
    assert!(effects.contains(&(0x17, 0xfffffeff_u32 as i32, 1)), "{effects:?}");
    assert!(effects.contains(&(9, 4, 4)), "{effects:?}");
    assert!(effects.contains(&(0x17, -3, 4)), "{effects:?}");
    assert!(effects.contains(&(0x1e, 0x7d2, 4)), "{effects:?}");
    assert_eq!(held(&r, target), 4);
    assert_eq!(record.cleared_actions, vec![(ObjectId(target), 1)]);
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!(c.effect_fields.state_flags, [0, 1]);
    assert_eq!(c.ambient_animation, 2);
    assert!(record.animations.contains(&(ObjectId(target), 10000)));
    // The 9 effect left the creature not commandable (and the simulation's state with it).
    assert!(!commandable(&r, target));
    let nine = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.kind == 9).unwrap().creator;
    assert_eq!(nine, player);
    // A second, weaker state (2, frightened, below 4) adds its AI state but changes nothing else.
    let weaker = effect(&mut r, 8, player, 1, &[(0, 2)]);
    let (kept, _) = apply(&mut r, target, weaker);
    assert!(kept);
    assert_eq!(held(&r, target), 4);
    assert_eq!(list(&r, target).iter().filter(|x| x.0 == 9).count(), 1);
    // Removing the stun: commandable, the state byte 0, then the strongest other (2) takes over
    // with a permanent 9 of its own; the old 9's removal ran the state's end script (slot 6).
    let record = remove(&mut r, target, id);
    assert_eq!(held(&r, target), 2);
    let effects = list(&r, target);
    assert!(effects.contains(&(9, 2, 2)), "{effects:?}");
    assert!(!effects.contains(&(9, 4, 4)), "{effects:?}");
    assert!(record.scripts.contains(&(ObjectId(target), 6)), "{:?}", record.scripts);
}

#[test]
fn a_knockdown_pauses_the_round_and_falls_by_the_creators_side() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let mut e = effect(&mut r, 0x14, player, 1, &[]);
    e.duration = 3.0f32.to_bits();
    let (kept, record) = apply(&mut r, target, e);
    assert!(kept);
    // The round: paused by the creator, a fixed pause timer of 0.
    let round = &r.creature_of(target).unwrap().data.combat_round;
    assert_eq!((round.get(0xaa8, 4), round.get(0xaac, 4), round.get(0xab4, 4)), (1, player, 1));
    // The AI state copy lasts 4.5 s; the set-state 0xe copy is temporary; the state byte 0xe.
    let c = &r.creature_of(target).unwrap().data;
    let ai = c.effects.iter().find(|x| x.kind == 0x17 && x.int(0) == 0xfffffeff_u32 as i32).unwrap();
    assert_eq!(f32::from_bits(ai.duration), 4.5);
    assert!(list(&r, target).contains(&(8, 0xe, 1)));
    assert_eq!(held(&r, target), 0xe);
    // The fall: the creator's side as the game works it out.
    let (pos, facing, from) = (c.object.position.map(f32::from_bits), c.object.orientation.map(f32::from_bits), r.creature_of(player).unwrap().data.object.position.map(f32::from_bits));
    let fall = tsl_rules::effect_state::fall_animation(pos, facing, from);
    assert_eq!(record.animations.iter().find(|a| a.0 == ObjectId(target) && a.1 != 10000).map(|a| a.1), Some(fall));
    assert!(!commandable(&r, target));
    // Knocked down already: a second knockdown isn't kept.
    let again = effect(&mut r, 0x14, player, 1, &[]);
    assert!(!apply(&mut r, target, again).0);
}

#[test]
fn getting_up_unpauses_the_round() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let e = effect(&mut r, 0x14, player, 1, &[]);
    let id = e.id;
    apply(&mut r, target, e);
    let record = remove(&mut r, target, id);
    let round = &r.creature_of(target).unwrap().data.combat_round;
    assert_eq!((round.get(0xaa8, 4), round.get(0xaac, 4), round.get(0xab4, 4)), (0, 0x7f00_0000, 0));
    assert!(record.animations.contains(&(ObjectId(target), 0x2711)));
    assert!(commandable(&r, target));
}

#[test]
fn immunity_to_knockdown_tells_both_and_keeps_nothing() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    // An immunity effect (22) to 0x1c, for any race and alignment.
    let race = r.server.rules.rule_tables.as_ref().unwrap().races.len() as i32;
    let immunity = effect(&mut r, 22, player, 2, &[(0, 0x1c), (1, race), (2, 0), (3, 0)]);
    assert!(apply(&mut r, target, immunity).0);
    let e = effect(&mut r, 0x14, player, 1, &[]);
    let (kept, record) = apply(&mut r, target, e);
    assert!(!kept);
    // 0x81 to the creator, then the target; the data names the target.
    let sends: Vec<(u32, u16)> = record.sends.iter().map(|s| (s.0.0, s.1)).collect();
    assert_eq!(sends, vec![(player, 0x81), (target, 0x81)]);
    assert!(record.sends.iter().all(|s| s.2.as_ref().is_some_and(|m| m.objects.first() == Some(&target))));
    assert_eq!(held(&r, target), 0);
}

#[test]
fn entangle_clears_the_actions_and_applies_three_copies() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let before = list(&r, target);
    let e = effect(&mut r, 0x12, player, 1, &[]);
    let (kept, record) = apply(&mut r, target, e);
    assert!(kept);
    assert_eq!(record.cleared_actions, vec![(ObjectId(target), 1)]);
    let mut added = list(&r, target);
    for x in &before {
        if let Some(i) = added.iter().position(|y| y == x) {
            added.remove(i);
        }
    }
    added.sort();
    // An attack decrease of 2, a DEX decrease of 4 (integer 0 = 1, 1 = 4), an AI state of -3, and
    // the entangle itself.
    assert_eq!(added, vec![(0xb, 2, 1), (0x12, 0, 1), (0x17, -3, 1), (0x25, 1, 1)]);
}

#[test]
fn haste_and_slow_cancel_through_the_internal_effects() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let haste = effect(&mut r, 1, player, 1, &[]);
    let haste_id = haste.id;
    assert!(apply(&mut r, target, haste).0);
    // 41 (innate, magical) applies a movement increase (150) and an AC increase (4); hasted.
    let effects = list(&r, target);
    assert!(effects.contains(&(0x29, 0, 4)), "{effects:?}");
    assert!(effects.contains(&(0x1c, 150, 4)), "{effects:?}");
    assert!(effects.iter().any(|x| x.0 == 0x30), "{effects:?}");
    let f = &r.creature_of(target).unwrap().data.effect_fields;
    assert_eq!((f.hasted, f.slowed), (1, 0));
    let internal = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.kind == 0x29).unwrap().clone();
    assert_eq!(internal.subtype & 0x18, 8);
    // A slow: the net goes from 1 to 0, so the internal haste is removed (by id, with what it
    // applied) and no slow is added.
    let slow = effect(&mut r, 3, player, 1, &[]);
    assert!(apply(&mut r, target, slow).0);
    let effects = list(&r, target);
    assert!(!effects.iter().any(|x| x.0 == 0x29 || x.0 == 0x2a || x.0 == 0x1c), "{effects:?}");
    // The haste removed: the net (1 - 1, the haste still counted) becomes -1: the internal slow.
    remove(&mut r, target, haste_id);
    let effects = list(&r, target);
    assert!(effects.contains(&(0x2a, 0, 4)), "{effects:?}");
    assert!(effects.contains(&(0x1d, 50, 4)), "{effects:?}");
    assert!(effects.contains(&(0x3b, 0, 4)), "{effects:?}");
    let f = &r.creature_of(target).unwrap().data.effect_fields;
    assert_eq!((f.hasted, f.slowed), (0, 1));
}

/// The effects `after` has that `before` hadn't (as `list` gives them), sorted.
fn added(before: &[(u16, i32, u16)], after: Vec<(u16, i32, u16)>) -> Vec<(u16, i32, u16)> {
    let mut added = after;
    for x in before {
        if let Some(i) = added.iter().position(|y| y == x) {
            added.remove(i);
        }
    }
    added.sort();
    added
}

#[test]
fn deafness_applies_an_ai_state_and_a_spell_failure_and_immunity_refuses_it() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let before = list(&r, target);
    let e = effect(&mut r, 0x15, player, 1, &[]);
    let (kept, _) = apply(&mut r, target, e);
    assert!(kept);
    // : an AI state of -0x11 and an arcane spell failure (25) of 20, both copies of
    // the deafness (temporary as it is), and the deafness itself.
    assert_eq!(added(&before, list(&r, target)), vec![(0x15, 0, 1), (0x17, -0x11, 1), (0x19, 0x14, 1)]);
    // Immune (8): 0x8c to the creator, then the target; nothing kept.
    let race = r.server.rules.rule_tables.as_ref().unwrap().races.len() as i32;
    let other = victim_other(&r, target);
    let immunity = effect(&mut r, 22, player, 2, &[(0, 8), (1, race), (2, 0), (3, 0)]);
    assert!(apply(&mut r, other, immunity).0);
    let before = list(&r, other);
    let e = effect(&mut r, 0x15, player, 1, &[]);
    let (kept, record) = apply(&mut r, other, e);
    assert!(!kept);
    assert_eq!(record.sends.iter().map(|s| (s.0.0, s.1)).collect::<Vec<_>>(), vec![(player, 0x8c), (other, 0x8c)]);
    assert_eq!(list(&r, other), before);
}

/// Another living creature outside the party.
fn victim_other(r: &Runner, not: u32) -> u32 {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| id != not && r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp >= 10)).expect("a second creature")
}

#[test]
fn silence_holds_an_ai_state_and_its_flag_until_removed() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let before = list(&r, target);
    let e = effect(&mut r, 0x2e, player, 1, &[]);
    let id = e.id;
    let (kept, _) = apply(&mut r, target, e);
    assert!(kept);
    assert_eq!(added(&before, list(&r, target)), vec![(0x17, -9, 1), (0x2e, 0, 1)]);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.silenced, 1);
    remove(&mut r, target, id);
    assert_eq!(r.creature_of(target).unwrap().data.effect_fields.silenced, 0);
}

#[test]
fn a_curse_lowers_five_abilities_now_and_con_through_an_event_from_its_creator() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let before = list(&r, target);
    // The amounts by ability (integers 0-5: STR, DEX, CON, INT, WIS, CHA).
    let e = effect(&mut r, 0x2d, player, 1, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6)]);
    let (kept, _) = apply(&mut r, target, e);
    assert!(kept);
    // : ability decreases (37: integer 0 the ability, 1 the amount) for STR, DEX, INT
    // WIS and CHA now; CON's is an apply-effect event (AddEventDeltaTime(0, 0, the creator, the
    // target, 5, copy)).
    let decreases: Vec<(i32, i32)> = r.creature_of(target).unwrap().data.effects.iter().filter(|x| x.kind == 0x25).map(|x| (x.int(0), x.int(1))).collect();
    let mut want = vec![(0, 1), (1, 2), (3, 4), (4, 5), (5, 6)];
    want.retain(|w| !before.iter().any(|b| b.0 == 0x25 && b.1 == w.0));
    for w in &want {
        assert!(decreases.contains(w), "{decreases:?}");
    }
    assert!(!decreases.contains(&(2, 3)), "CON's decrease waits for its event: {decreases:?}");
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.run_due_events(&mut lenient);
    let decreases: Vec<(i32, i32)> = r.creature_of(target).unwrap().data.effects.iter().filter(|x| x.kind == 0x25).map(|x| (x.int(0), x.int(1))).collect();
    assert!(decreases.contains(&(2, 3)), "the event applied CON's decrease: {decreases:?}");
}

/// A force push applied in the view with the simulation's walkmesh facts: the result, the record.
fn push(r: &mut Runner, target: u32, e: GameEffect) -> (Result<(), tsl_rules::Left>, CombatRecord) {
    let mut observer = Lenient::new(&r.scripts.defs);
    tsl_sim::combat::with_push_view(r, &mut observer, target, |v| {
        let handle = v.add_loose(e);
        let result = apply_effect(v, ObjectId(target), handle, 0, 1);
        (result, v.combat.clone())
    })
    .expect("a view")
}

#[test]
fn force_push_turns_the_creature_and_walks_it_away_then_its_removal_lets_go() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    let pos = r.creature_of(target).unwrap().data.object.position.map(f32::from_bits);
    // Integer 0 = 1: pushed away from the effect's floats 0-2 (1 m to the -x side), float 3 the
    // distance (2 m); integer 1 = 1: no walkmesh test. The target and facing are push_target's
    // (its float steps are pinned in tsl-rules).
    let origin = [pos[0] - 1.0, pos[1], pos[2]];
    let mut e = effect(&mut r, 0x3c, player, 1, &[(0, 1), (1, 1)]);
    e.floats = [origin[0], origin[1], origin[2], 2.0].map(f32::to_bits);
    e.duration = 2.0f32.to_bits();
    let id = e.id;
    let (result, record) = push(&mut r, target, e);
    assert!(result.is_ok());
    let (to, facing) = tsl_rules::effect_state::push_target(pos, origin, 2.0);
    let want = [pos[0], pos[1], to[0], to[1]];
    assert!((to[0] - pos[0] - 2.0).abs() < 1e-5 && to[1] == pos[1], "{to:?} from {pos:?}");
    // Turned back toward where the push came from, the path (movement state 4), the quick walk
    // with restart 1, and a temporary set state 9 (a copy of the push).
    let c = &r.creature_of(target).unwrap().data;
    assert_eq!(c.object.orientation, facing.map(f32::to_bits));
    assert_eq!(facing[1..].iter().map(|f| f.to_bits()).collect::<Vec<_>>(), [(-0.0f32).to_bits(); 2]);
    assert_eq!(record.push_paths, vec![(ObjectId(target), want)]);
    assert_eq!(record.quick_walks, vec![(ObjectId(target), 1)]);
    assert!(list(&r, target).contains(&(8, 9, 1)), "{:?}", list(&r, target));
    assert!(list(&r, target).contains(&(0x3c, 1, 1)));
    let state = r.server.state(target).unwrap();
    assert_eq!(state.motion.path.as_ref().map(|p| p.waypoints()), Some(vec![[want[0], want[1]], [want[2], want[3]]]));
    // The removal: the orientation unlocked, an AI state with asleep's mask for 2.55 s (a new
    // effect of nobody's, still "made with an id").
    let record = remove(&mut r, target, id);
    assert!(record.orientation_locks.contains(&(ObjectId(target), 0x7f00_0000)));
    let ai = r.creature_of(target).unwrap().data.effects.iter().find(|x| x.kind == 0x17 && x.int(0) == 0xfffffea1_u32 as i32).cloned().expect("the AI state");
    assert_eq!((ai.duration, ai.subtype & 7, ai.creator, ai.with_id), (0x4023_3333, 1, 0x7f00_0000, 1));
}

#[test]
fn force_push_from_its_creator_asks_the_walkmesh() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = victim(&r);
    // Integer 0 = 0: away from the creator; float 3 = 0: 5 m. The arena's victim stands where
    // the line from it 5 m away from the player isn't clear: the rooms' TestDirectLine says
    // blocked, whose hit point the simulation's facts don't give - left, nothing applied.
    let before = list(&r, target);
    let e = effect(&mut r, 0x3c, player, 1, &[]);
    let (result, record) = push(&mut r, target, e);
    if result.is_err() {
        assert_eq!(list(&r, target), before);
        assert!(record.push_paths.is_empty());
    }
    // A short push (0.5 m, from the floats) the other way: clear on the arena floor, the path
    // to the target push_target gives.
    let pos = r.creature_of(target).unwrap().data.object.position.map(f32::from_bits);
    let mut done = false;
    for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let origin = [pos[0] + dx, pos[1] + dy, pos[2]];
        let mut e = effect(&mut r, 0x3c, player, 1, &[(0, 1), (1, 0)]);
        e.floats = [origin[0], origin[1], origin[2], 0.5].map(f32::to_bits);
        let (result, record) = push(&mut r, target, e);
        if result.is_ok() {
            let (to, _) = tsl_rules::effect_state::push_target(pos, origin, 0.5);
            assert_eq!(record.push_paths, vec![(ObjectId(target), [pos[0], pos[1], to[0], to[1]])]);
            done = true;
            break;
        }
    }
    assert!(done, "some short push from {pos:?} is clear");
}
