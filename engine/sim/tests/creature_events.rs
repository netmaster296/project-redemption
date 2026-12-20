//! CSWSCreature::EventHandler in the simulation (creature_events.rs: tsl-events' lift over the
//! simulation's creatures), one event kind at a time on the arena save: what each leaves where
//! the simulation's routines read it.

use std::path::PathBuf;

use tsl_combat::CreatureField;
use tsl_events::handlers::creature::field;
use tsl_nwscript::commands::INVALID;
use tsl_sim::events::{Data, Event, ScriptEvent, kind};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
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

/// A creature outside the party.
fn npc(r: &Runner) -> u32 {
    r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.current_hit_points_read > 0) && !r.party_member(id)).expect("a creature outside the party")
}

fn creature_mut(r: &mut Runner, id: u32) -> &mut tsl_world::Creature {
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        Some(tsl_sim::area::Thing::Creature(c)) => &mut c.data,
        _ => panic!("{id:#x} is not a creature"),
    }
}

fn deliver(r: &mut Runner, caller: u32, object: u32, kind: u32, data: Data) {
    let (day, time) = r.now();
    let mut observer = Lenient::new(&r.scripts.defs);
    r.deliver(Event { day, time, caller, object, kind, data }, &mut observer);
}

fn signal(r: &mut Runner, caller: u32, object: u32, e: ScriptEvent) {
    deliver(r, caller, object, kind::SIGNAL_EVENT, Data::Script(e));
}

fn stored(r: &Runner, id: u32, f: tsl_events::handlers::Field) -> u32 {
    tsl_sim::combat::field(r, id, CreatureField(f.offset, f.width))
}

#[test]
fn a_dialogue_event_keeps_the_speaker_the_number_the_resref_and_the_argument() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = npc(&r);
    creature_mut(&mut r, target).scripts[7] = Vec::new();
    r.server.dialogue.object_mut(target).listen_unknown = true;
    let e = ScriptEvent { integers: vec![2, 15, 4, 0], strings: vec![b"c_some".to_vec(), b"GEN_HI".to_vec()], ..ScriptEvent::new(7) };
    signal(&mut r, player, target, e);
    let o = r.server.dialogue.object(target);
    assert_eq!((o.last_speaker, o.listen_number, o.dialog_arg, o.listen_unknown), (player, 15, 4, false));
    assert_eq!((o.conversation_resref.as_slice(), r.server.dialogue.last_conversation.as_slice()), (&b"c_some"[..], &b"c_some"[..]));
    // An empty OnDialogue is k_hen_dialogue01 from then on (CExoString::operator= on the slot).
    assert_eq!(r.creature_of(target).unwrap().data.scripts[7], b"k_hen_dialogue01");
}

#[test]
fn a_perception_event_sets_the_records_get_last_perception_reads() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = npc(&r);
    for (integer, (heard, seen, inaudible, vanished)) in [(0, (1, 0, 0, 0)), (1, (0, 0, 1, 0)), (2, (0, 1, 0, 0)), (3, (0, 0, 0, 1))] {
        signal(&mut r, player, target, ScriptEvent { objects: vec![player], integers: vec![integer], ..ScriptEvent::new(1) });
        let p = r.server.state(target).unwrap().perception.records;
        assert_eq!((p.perceived, p.heard, p.seen, p.inaudible, p.vanished), (player, heard, seen, inaudible, vanished), "{integer}");
    }
    // Another integer leaves the flags.
    signal(&mut r, target, target, ScriptEvent { objects: vec![target], integers: vec![9], ..ScriptEvent::new(1) });
    let p = r.server.state(target).unwrap().perception.records;
    assert_eq!((p.perceived, p.vanished), (target, 1));
}

#[test]
fn a_spell_impact_from_the_caster_sets_the_spell_fields_and_clears_them_after() {
    let Some(mut r) = arena() else { return };
    let caster = npc(&r);
    let impact = tsl_combat::cast::Impact { spell: 0x2a, caster, target: INVALID, object: 0x41, position: [1.5, 2.5, 3.5], script: Vec::new(), area: 0, cost: 17 };
    deliver(&mut r, caster, caster, kind::SPELL_IMPACT, Data::Impact(Box::new(impact.clone())));
    assert_eq!((stored(&r, caster, field::SPELL_ID), stored(&r, caster, field::SPELL_TARGET), stored(&r, caster, field::IMPACT_OBJECT), stored(&r, caster, field::SPELL_COST)), (0x2a, INVALID, 0x41, 17));
    assert_eq!(field::SPELL_LOCATION.map(|f| stored(&r, caster, f)), [1.5f32, 2.5, 3.5].map(f32::to_bits));
    assert_eq!((stored(&r, caster, field::CASTING), stored(&r, caster, field::ON_HIT_LEVEL)), (u32::MAX, u32::MAX));
    assert_eq!(r.creature_of(caster).unwrap().data.effect_fields.effect_spell_id, -1);
    // From another caster (the record's +4 isn't the caller): nothing written.
    let mut second = impact;
    second.spell = 0x2b;
    let player = r.server.party.creatures[0];
    deliver(&mut r, player, caster, kind::SPELL_IMPACT, Data::Impact(Box::new(second)));
    assert_eq!(stored(&r, caster, field::SPELL_ID), 0x2a);
}

#[test]
fn a_harmful_spell_cast_at_records_the_caster_as_the_hostile_actor() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = npc(&r);
    signal(&mut r, player, target, ScriptEvent { objects: vec![player], integers: vec![0x15, 1], ..ScriptEvent::new(2) });
    let o = tsl_events::handlers::object::LAST_SPELL_CASTER;
    assert_eq!((stored(&r, target, o), stored(&r, target, tsl_events::handlers::object::LAST_SPELL), stored(&r, target, tsl_events::handlers::object::LAST_SPELL_HARMFUL)), (player, 0x15, 1));
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
    // A caster the simulation doesn't have keeps its id (cast.rs's rule: the answer stays the
    // game's).
    signal(&mut r, player, target, ScriptEvent { objects: vec![0x7fff_0001], integers: vec![0x16, 0], ..ScriptEvent::new(2) });
    assert_eq!(stored(&r, target, o), 0x7fff_0001);
}

#[test]
fn user_defined_disturbed_and_blocked_events() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let target = npc(&r);
    signal(&mut r, player, target, ScriptEvent { integers: vec![1001], ..ScriptEvent::new(0xb) });
    assert_eq!(r.server.state(target).unwrap().user_event, 1001);
    signal(&mut r, player, target, ScriptEvent { objects: vec![0x99], integers: vec![2], ..ScriptEvent::new(0x1b) });
    assert_eq!((stored(&r, target, field::LAST_DISTURBER), stored(&r, target, field::DISTURBED_TYPE), stored(&r, target, field::DISTURBED_ITEM)), (player, 2, 0x99));
    assert_eq!(tsl_sim::combat::field(&r, target, tsl_sim::combat::LAST_HOSTILE), player);
    signal(&mut r, 0x1234, target, ScriptEvent::new(0x1f));
    assert_eq!(r.server.state(target).unwrap().motion.blocking_door, 0x1234);
}

/// CSWSCreature::EventHandler case 0x1f runs OnBlocked only when
/// CServerExoApp::GetClientObjectByObjectId answers 0 for the creature, and that
/// answers the CSWSPlayer whose game object it is: the creature the player controls never runs
/// its OnBlocked (a closed door stops the player's walk; Peragus's PeragusDoor1 is opened by the
/// player's click, not by k_def_blocked01 / a_removedoorblk), a party member that is not
/// controlled does, and the right to it moves with the control.
#[test]
fn the_controlled_creatures_own_blocked_event_runs_nothing() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.controlled_creature();
    let other = npc(&r);
    let door = |r: &Runner, id: u32| r.server.state(id).map_or(INVALID, |s| s.motion.blocking_door);
    signal(&mut r, 0x1234, player, ScriptEvent::new(0x1f));
    assert_eq!(door(&r, player), INVALID, "the player's own OnBlocked does not run");
    signal(&mut r, 0x1234, other, ScriptEvent::new(0x1f));
    assert_eq!(door(&r, other), 0x1234, "a creature no client controls runs its OnBlocked");
    // Control moves to the other creature (SetLeader's SetGameObject): now it is the player's.
    r.server.party.controlled = Some(other);
    signal(&mut r, 0x4321, other, ScriptEvent::new(0x1f));
    assert_eq!(door(&r, other), 0x1234, "the controlled creature's OnBlocked does not run");
    signal(&mut r, 0x4321, player, ScriptEvent::new(0x1f));
    assert_eq!(door(&r, player), 0x4321, "the creature that was the player runs it");
    // OBJECT_INVALID is nobody's client object.
    assert!(!tsl_sim::creature_ops::has_client(&r, INVALID));
}

#[test]
fn any_event_spawns_a_creature_first() {
    let Some(mut r) = arena() else { return };
    let target = npc(&r);
    r.server.state_mut(target).spawned = false;
    // A script event the handler does nothing else with (a heartbeat).
    signal(&mut r, target, target, ScriptEvent::new(0));
    assert!(r.server.state(target).unwrap().spawned);
}

#[test]
fn a_destroy_takes_only_a_destroyable_creature_outside_the_party() {
    let Some(mut r) = arena() else { return };
    let target = npc(&r);
    creature_mut(&mut r, target).is_destroyable = 0;
    deliver(&mut r, target, target, kind::DESTROY_OBJECT, Data::None);
    assert!(r.creature_of(target).is_some(), "not destroyable");
    let player = r.server.party.creatures[0];
    creature_mut(&mut r, player).is_destroyable = 1;
    deliver(&mut r, player, player, kind::DESTROY_OBJECT, Data::None);
    assert!(r.creature_of(player).is_some(), "a party member");
    creature_mut(&mut r, target).is_destroyable = 1;
    deliver(&mut r, target, target, kind::DESTROY_OBJECT, Data::None);
    assert!(r.creature_of(target).is_none());
    assert!(r.server.state(target).unwrap().destroy_event && r.server.state(target).unwrap().destroyed);
}
