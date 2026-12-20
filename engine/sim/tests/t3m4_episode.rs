//! The pieces of T3-M4's episode the simulation had wrong or
//! answered with nothing, run over 103PER from the 001EBO test save (needs the install and the save; skipped without
//! them):
//!
//! - 106PER's gas triggers (a_gas_dmg, a_gas_dmg2) call EffectPoison(6) with the trigger as OBJECT_SELF, and the
//! HK-50 ambush's scripts (a_t3ambushend: EffectDroidStun, EffectSleep, EffectVisualEffect) run on the invisible
//! placeable HK50AMBUSH. CGameEffect::SetCreator takes any server object as the creator: its spell is
//! the object's GetEffectSpellId, -1 for a trigger, door, waypoint, store, encounter
//! sound object or item, and the placeable's own field (-1 from its constructor, the spell while its
//! SPELL_IMPACT handler runs the impact script).
//! - 103PER's a_101perjump has ClearAllEffects run on that placeable too, one second after it fades out (and 101PER's
//! prison scene's on a door): the list of an object that is no creature holds nothing in this simulation (its own
//! limit: the engine applies effects to a door or placeable), so there is nothing to take off, and the log says so.
//! - a conversation that ends at its start says why, from what the lookups did: hk50ambpc's speaker "T3M4" when the
//! player is not T3-M4 (GetSpeaker found none), a start node whose conditions did not pass, a one-liner barked.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::events::{Data, Event, kind as event_kind};
use tsl_sim::script::{Answer, ENGINE_EFFECT, Lenient, Quiet, Runner};
use tsl_sim::script_ai::answer;
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// 103PER entered from the 001EBO test save, its load events run and the player joined. None without the install or save.
fn in_103per() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.is_dir() || !save.is_dir() {
        eprintln!("no install or 001EBO test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    r.server.enter_module(&save, "103PER").expect("103PER loads");
    r.scripts.clear();
    r.queue_load_events();
    r.run_due_events(&mut Quiet);
    assert!(tsl_sim::load::player_joins(&mut r));
    r.run_due_events(&mut Quiet);
    Some(r)
}

fn ask(r: &mut Runner, me: u32, routine: &str, args: &[Value]) -> Vec<Value> {
    let mut observer = Lenient::new(&r.scripts.defs);
    match answer(r, &mut observer, me, routine, args) {
        Some(Answer::Push(v)) => v,
        other => panic!("{routine} on {me:#x} (kind {:?}): {other:?}", r.object_kind(me)),
    }
}

/// An object of the area with this type byte (7 trigger, 9 placeable, 10 door, 12 waypoint, 16 sound), or None.
fn of_kind(r: &Runner, kind: u8) -> Option<u32> {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.object_kind(id) == Some(kind))
}

fn tagged(r: &Runner, tag: &str) -> u32 {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

/// EffectPoison(6) as a trigger's, a door's, a placeable's, a waypoint's script makes it: an effect whose creator is the
/// object and whose spell id is -1. Before, every kind but a creature answered "not modelled" and the gas never poisoned
/// anyone.
#[test]
fn an_effect_made_by_a_trigger_door_placeable_or_waypoint_has_it_as_its_creator() {
    let Some(mut r) = in_103per() else { return };
    let mut checked = Vec::new();
    for kind in [7u8, 9, 10, 12, 16] {
        let Some(me) = of_kind(&r, kind) else { continue };
        let poison = ask(&mut r, me, "EffectPoison", &[Value::Int(6)]);
        let [effect @ Value::Engine(ENGINE_EFFECT, _)] = poison.as_slice() else { panic!("an effect, got {poison:?}") };
        let creator = ask(&mut r, me, "GetEffectCreator", std::slice::from_ref(effect));
        assert_eq!(creator, vec![Value::Object(me)], "kind {kind}: the creator is the object");
        let spell = ask(&mut r, me, "GetEffectSpellId", std::slice::from_ref(effect));
        assert_eq!(spell, vec![Value::Int(-1)], "kind {kind}: the spell is GetEffectSpellId's -1");
        checked.push(kind);
    }
    // 103PER has triggers, doors and placeables; the waypoint and sound kinds are checked when it has them.
    assert!(checked.contains(&7) && checked.contains(&9) && checked.contains(&10), "kinds checked: {checked:?}");
    // The stun, sleep and visual constructors the ambush's a_t3ambushend runs on the placeable HK50AMBUSH.
    let ambush = tagged(&r, "HK50AMBUSH");
    assert_eq!(r.object_kind(ambush), Some(9));
    for routine in ["EffectDroidStun", "EffectSleep", "EffectCutSceneParalyze"] {
        let made = ask(&mut r, ambush, routine, &[]);
        assert!(matches!(made.as_slice(), [Value::Engine(ENGINE_EFFECT, _)]), "{routine}: {made:?}");
    }
    let visual = ask(&mut r, ambush, "EffectVisualEffect", &[Value::Int(2049), Value::Int(0)]);
    assert!(matches!(visual.as_slice(), [Value::Engine(ENGINE_EFFECT, _)]), "EffectVisualEffect: {visual:?}");
}

/// A placeable's effects carry the spell of its own field, CSWSPlaceable::GetEffectSpellId: -1 from the
/// constructor and after an impact, the spell while its SPELL_IMPACT handler runs the impact script (events
/// handlers/placeable.rs: SetEffectSpellId(spell), the script, SetEffectSpellId(-1); tsl-sim keeps the field in
/// `State::handler_fields` ). An effect a placeable's impact script makes
/// is the spell's, not -1.
#[test]
fn an_effect_made_by_a_placeable_has_the_spell_its_impact_handler_set() {
    let Some(mut r) = in_103per() else { return };
    let ambush = tagged(&r, "HK50AMBUSH");
    assert_eq!(r.object_kind(ambush), Some(9));
    let field = (tsl_events::handlers::placeable::field::EFFECT_SPELL.offset, 4);
    let spell_of = |r: &mut Runner| -> Value {
        let poison = ask(r, ambush, "EffectPoison", &[Value::Int(6)]);
        let [effect @ Value::Engine(ENGINE_EFFECT, _)] = poison.as_slice() else { panic!("an effect, got {poison:?}") };
        assert_eq!(ask(r, ambush, "GetEffectCreator", std::slice::from_ref(effect)), vec![Value::Object(ambush)]);
        ask(r, ambush, "GetEffectSpellId", std::slice::from_ref(effect)).remove(0)
    };
    // Before any impact: the constructor's -1.
    assert_eq!(spell_of(&mut r), Value::Int(-1));
    // While the impact script runs (what the handler's SetEffectSpellId(spell) leaves): the spell.
    r.server.state_mut(ambush).handler_fields.insert(field, 45);
    assert_eq!(spell_of(&mut r), Value::Int(45));
    // The handler itself: a SPELL_IMPACT whose caster is the placeable writes the spell around its script and puts -1 back.
    r.server.state_mut(ambush).handler_fields.remove(&field);
    let impact = tsl_combat::cast::Impact { spell: 45, caster: ambush, target: 0x7f00_0000, object: 0, position: [0.0; 3], script: Vec::new(), area: 0, cost: 0 };
    let (day, time) = r.now();
    let mut observer = Lenient::new(&r.scripts.defs);
    r.deliver(Event { day, time, caller: ambush, object: ambush, kind: event_kind::SPELL_IMPACT, data: Data::Impact(Box::new(impact)) }, &mut observer);
    assert_eq!(r.server.state(ambush).and_then(|s| s.handler_fields.get(&field).copied()), Some(u32::MAX), "the handler wrote -1 after the script");
    assert_eq!(spell_of(&mut r), Value::Int(-1));
}

/// ClearAllEffects on the placeable HK50AMBUSH (103PER's a_101perjump runs it there one second after the
/// fade) or a door (101PER's prison scene's): the object has no effects in this simulation (ApplyEffectToObject answers
/// "not modelled" for it: the simulation's limit, not the game's), so nothing is taken off and the script goes on; the
/// answer was "not modelled", which the viewer answered with a stop of the scene's script. The log says why it does nothing.
#[test]
fn clear_all_effects_on_a_placeable_or_a_door_takes_nothing_off() {
    let Some(mut r) = in_103per() else { return };
    r.server.presentation.log.clear();
    for kind in [9u8, 10] {
        let me = of_kind(&r, kind).expect("103PER has placeables and doors");
        match tsl_sim::script_misc::answer(&mut r, &mut Quiet, me, "ClearAllEffects", &[]) {
            Some(Answer::Push(v)) => assert!(v.is_empty(), "a void routine: {v:?}"),
            other => panic!("ClearAllEffects on {me:#x} (kind {kind}): {other:?}"),
        }
        let said = r.server.presentation.log.join("\n");
        assert!(said.contains(&format!("ClearAllEffects on {me:#x}")) && said.contains("effects on creatures only"), "kind {kind}, the log: {said}");
    }
    // The player's own creature still goes through the effect list.
    let pc = dialogue::player_creature(&r);
    assert!(matches!(tsl_sim::script_misc::answer(&mut r, &mut Quiet, pc, "ClearAllEffects", &[]), Some(Answer::Push(v)) if v.is_empty()));
}

/// hk50ambpc's first entry is spoken by T3M4. The conversation (the HK-50 ambush at the end of the fuel console's
/// "Open emergency hatch") is started by the placeable HK50AMBUSH with the player. With T3-M4 in the area (the 001EBO
/// save's player is he) it starts and says nothing of failing.
#[test]
fn the_ambush_conversation_starts_with_t3m4_in_the_area() {
    let Some(mut r) = in_103per() else { return };
    let ambush = tagged(&r, "HK50AMBUSH");
    let pc = dialogue::player_creature(&r);
    let _ = tagged(&r, "T3M4");
    r.server.presentation.log.clear();
    assert!(dialogue::start(&mut r, &mut Quiet, ambush, pc, "hk50ambpc", 0), "with T3M4 in the area the ambush conversation starts");
    assert!(!r.server.presentation.log.iter().any(|l| l.contains("was not sent") || l.contains("answered -1")), "nothing to say: {:?}", r.server.presentation.log);
    assert_eq!(dialogue::running(&r), Some(ambush));
}

/// The same conversation with no object tagged T3M4: GetStartingEntry skips the start node whose speaker
/// GetSpeaker does not find, answers -1, and SendDialogEntry sends nothing, so the conversation
/// ends at once - what a session whose player stopped being T3-M4 at the module change met in 103PER. The viewer's log
/// said "the failed start of hk50ambpc" and no more: it now names the start node, its entry and the tag GetSpeaker looked
/// for, and does not name a failed condition.
#[test]
fn a_conversation_whose_speaker_is_not_there_logs_why_it_ends() {
    let Some(mut r) = in_103per() else { return };
    let ambush = tagged(&r, "HK50AMBUSH");
    let pc = dialogue::player_creature(&r);
    let t3 = tagged(&r, "T3M4");
    r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(t3)).unwrap().object_mut().tag = b"nobody".to_vec();
    r.server.presentation.log.clear();
    assert!(!dialogue::start(&mut r, &mut Quiet, ambush, pc, "hk50ambpc", 0), "the conversation does not start without its speaker");
    let said = r.server.presentation.log.join("\n");
    assert!(said.contains("hk50ambpc") && said.contains("GetStartingEntry answered -1") && said.contains("start node 0 (entry 0): GetSpeaker found no object tagged \"T3M4\""), "the log: {said}");
    assert!(!said.contains("conditions did not pass") && !said.contains("one-liner"), "no other cause is named: {said}");
    assert_eq!(dialogue::running(&r), None);
}

/// 103PER's oddcase conversation: its one start node has the condition c_local_notset(30) and speaker "" (the owner),
/// and its entry has one empty reply, so the first start is a one-liner (barked: its script a_local_set sets local 30 and
/// the conversation never opens); the second start finds the condition failing. Neither is a missing speaker, and the log
/// says which it is.
#[test]
fn a_one_liner_and_a_start_whose_conditions_fail_say_so_and_blame_no_speaker() {
    let Some(mut r) = in_103per() else { return };
    let pc = dialogue::player_creature(&r);
    // An object to own the conversation: the placeable HK50AMBUSH (the entry's Speaker is "", so its tag is no speaker to find).
    let owner = tagged(&r, "HK50AMBUSH");
    r.server.presentation.log.clear();
    assert!(!dialogue::start(&mut r, &mut Quiet, owner, pc, "oddcase", 0), "a one-liner opens no conversation");
    let said = r.server.presentation.log.join("\n");
    assert!(said.contains("oddcase") && said.contains("the start was a one-liner (entry 0 barked"), "the one-liner's log: {said}");
    assert!(!said.contains("GetSpeaker found no object"), "no speaker is blamed: {said}");
    // The failed start's conversation is let go by the frames that follow (an owner still holding one answers 1).
    for _ in 0..90 {
        r.frame(33_333, &mut Quiet);
    }
    r.server.presentation.log.clear();
    let again = dialogue::start(&mut r, &mut Quiet, owner, pc, "oddcase", 0);
    assert!(!again, "the second start does not open either: {:?}", r.server.presentation.log);
    let said = r.server.presentation.log.join("\n");
    assert!(said.contains("oddcase") && said.contains("GetStartingEntry answered -1") && said.contains("start node 0 (entry 0): its conditions did not pass"), "the log: {said}");
    assert!(!said.contains("GetSpeaker found no object") && !said.contains("one-liner"), "no speaker and no one-liner is named: {said}");
}
