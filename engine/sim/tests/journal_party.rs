//! The journal, party, text and misc routines tsl-nwscript's journal_routines, party_routines,
//! holdings, factions and text_routines hold, run by tsl-sim's script_journal_party.rs over the 201TEL
//! test save (needs the install and the save; skipped without them). The expected answers come from
//! the save and the install read here on their own (the tag table's objects, dialog.tlk), not from the
//! module under test.

use std::path::PathBuf;

use tsl_module::module_runtime::journal::Message;
use tsl_nwscript::commands::text_routines::{Floating, TextCall};
use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::script::{Answer, Runner};
use tsl_sim::script_journal_party::{Told, take_told};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn game() -> PathBuf {
    env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" })
}

fn runner() -> Option<Runner> {
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game().join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    let server = Server::load_save(&game(), &save).unwrap();
    let defs = tsl_sim::script::definitions(&game()).unwrap();
    Some(Runner::new(server, defs))
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Answer {
    let me = r.server.party.creatures[0];
    r.engine_call(name, args, me)
}

fn s(t: &str) -> Value {
    Value::String(t.into())
}

#[test]
fn the_world_journal_takes_an_entry_and_tells_the_player_twice() {
    let Some(mut r) = runner() else { return };
    take_told(&mut r);
    assert_eq!(call(&mut r, "AddJournalWorldEntry", &[Value::Int(3), s("An entry"), s("World Entry")]), Answer::Push(vec![]));
    let entries = r.server.journal_party.world_journal.entries();
    assert_eq!(entries.len(), 1);
    let e = entries[0].clone().unwrap();
    assert_eq!((e.name.as_slice(), e.text.as_slice(), e.d1c, e.strref), (&b"An entry"[..], &b"World Entry"[..], 3, false));
    assert_eq!(Some((e.d10, e.d14)), r.server.clock.world_time());
    // CSWSModule::AddWorldJournalEntry's own message, then the handler's.
    let told = take_told(&mut r);
    assert_eq!(told.len(), 2);
    assert!(told.iter().all(|t| matches!(t, Told::WorldJournal(Message::Added { index: 3, .. }))));
    // Deleting by index removes the matching world journal entry cleanly.
    assert_eq!(call(&mut r, "DeleteJournalWorldEntry", &[Value::Int(3)]), Answer::Push(vec![]));
    assert_eq!(r.server.journal_party.world_journal.count, 0);
    // Deleting again when already gone is a clean no-op without underflow.
    assert_eq!(call(&mut r, "DeleteJournalWorldEntry", &[Value::Int(3)]), Answer::Push(vec![]));
    assert_eq!(r.server.journal_party.world_journal.count, 0);
    // Re-add one entry, then DeleteJournalWorldAllEntries empties it; its two "cleared" messages count.
    assert_eq!(call(&mut r, "AddJournalWorldEntry", &[Value::Int(3), s("An entry"), s("World Entry")]), Answer::Push(vec![]));
    let cleared = r.server.party.journal_world_cleared;
    assert_eq!(call(&mut r, "DeleteJournalWorldAllEntries", &[]), Answer::Push(vec![]));
    assert_eq!((r.server.journal_party.world_journal.count, r.server.party.journal_world_cleared), (0, cleared + 2));
    assert_eq!(call(&mut r, "AddJournalWorldEntryStrref", &[Value::Int(1000), Value::Int(2000)]), Answer::Push(vec![]));
    let e = r.server.journal_party.world_journal.entries()[0].clone().unwrap();
    assert_eq!((e.d1c, e.d18, e.strref), (1000, Some(2000), true));
}

#[test]
fn text_routines_read_the_install() {
    let Some(mut r) = runner() else { return };
    let tlk = std::fs::read(game().join("dialog.tlk")).unwrap();
    let talk = tsl_world::talk::TalkTable::new(tlk, None);
    for strref in [0, 1, 42_000, 135_000, -1] {
        let want: String = tsl_world::loc::Talk::fetch(&talk, strref as u32, 0).iter().map(|&b| b as char).collect();
        assert_eq!(call(&mut r, "GetStringByStrRef", &[Value::Int(strref)]), Answer::Push(vec![s(&want)]), "{strref}");
    }
    assert_eq!(call(&mut r, "TestStringAgainstPattern", &[s("**"), s("anything")]), Answer::Push(vec![Value::Int(1)]));
    assert_eq!(call(&mut r, "TestStringAgainstPattern", &[s("kreia"), s("Atton")]), Answer::Push(vec![Value::Int(0)]));
    // RandomName: CSWNameGen::LoadNameTable("names") finds no names.ltr in TSL's install, and
    // GetRandomName reads the table's letter count through the missing resource: the game's.
    let seed = r.server.rand_seed;
    assert!(matches!(call(&mut r, "RandomName", &[]), Answer::NotModelled(_)));
    assert_eq!(r.server.rand_seed, seed);
    // The four routines that pop an object nwscript.nss doesn't pass.
    for name in ["GetItemComponent", "GetChemicals", "GetItemComponentPieceValue", "GetChemicalPieceValue"] {
        assert!(matches!(call(&mut r, name, &[]), Answer::NotModelled(_)), "{name}");
    }
}

#[test]
fn a_transition_trigger_targets_its_linked_waypoint_or_object() {
    let Some(mut r) = runner() else { return };
    let area = r.server.area.as_ref().unwrap();
    // Each trigger with a LinkedTo: the object of that tag (a waypoint for LinkedToFlags 2); each door:
    // the door links it to (LinkedToFlags 1 or 2, another door of the LinkedTo tag).
    let wants: Vec<(u32, u32)> = area
        .list
        .iter()
        .filter_map(|id| {
            let find = |tag: &[u8], waypoint: bool| {
                area.list
                    .iter()
                    .find(|o| **o != *id && area.get(**o).is_some_and(|t| t.object().tag == tag && (!waypoint || matches!(t, Thing::Waypoint(_)))))
                    .map_or(tsl_nwscript::commands::INVALID, |o| o.0)
            };
            match area.get(*id)? {
                Thing::Trigger(t) if !t.linked_to.is_empty() => Some((id.0, find(&t.linked_to.to_ascii_lowercase(), t.linked_to_flags == 2))),
                Thing::Door(d) => Some((
                    id.0,
                    if matches!(d.linked_to_flags, 1 | 2) && !d.linked_to.is_empty() {
                        area.list
                            .iter()
                            .find(|o| **o != *id && matches!(area.get(**o), Some(Thing::Door(x)) if x.object.tag == d.linked_to.to_ascii_lowercase()))
                            .map_or(tsl_nwscript::commands::INVALID, |o| o.0)
                    } else {
                        tsl_nwscript::commands::INVALID
                    },
                )),
                _ => None,
            }
        })
        .collect();
    assert!(!wants.is_empty(), "201TEL has doors");
    for (id, want) in wants {
        assert_eq!(call(&mut r, "GetTransitionTarget", &[Value::Object(id)]), Answer::Push(vec![Value::Object(want)]), "{id:#x}");
    }
    // Something that is no transition, and no object.
    let me = r.server.party.creatures[0];
    assert_eq!(call(&mut r, "GetTransitionTarget", &[Value::Object(me)]), Answer::Push(vec![Value::Object(tsl_nwscript::commands::INVALID)]));
    assert_eq!(call(&mut r, "GetTransitionTarget", &[Value::Object(0x7eee_eeee)]), Answer::Push(vec![Value::Object(tsl_nwscript::commands::INVALID)]));
}

#[test]
fn the_client_and_the_settings_are_told_not_written() {
    let Some(mut r) = runner() else { return };
    take_told(&mut r);
    let pc = r.server.party.controlled_creature();
    // Broadcast set (nwscript.nss' default): nothing goes out; cleared: the floating text.
    assert_eq!(call(&mut r, "FloatingTextStringOnCreature", &[s("words"), Value::Object(pc), Value::Int(1)]), Answer::Push(vec![]));
    assert!(take_told(&mut r).is_empty());
    call(&mut r, "FloatingTextStrRefOnCreature", &[Value::Int(1234), Value::Object(pc), Value::Int(0)]);
    call(&mut r, "SendMessageToPC", &[Value::Object(pc), s("a message")]);
    call(&mut r, "WriteTimestampedLogEntry", &[s("an entry")]);
    assert_eq!(
        take_told(&mut r),
        [
            Told::Text(TextCall::FloatingText { player: 0, object: pc, text: Floating::StrRef(1234) }),
            Told::Text(TextCall::Feedback { creature: pc, text: "a message".into() }),
            Told::Text(TextCall::Unwritten { text: "an entry".into() }),
        ]
    );
    assert_eq!(call(&mut r, "UnlockAllSongs", &[]), Answer::Push(vec![]));
    assert_eq!(r.server.journal_party.settings, [(".\\swkotor2.ini".to_string(), "Game Options".to_string(), "UnlockedPlanetSongs".to_string(), "2047".to_string())]);
}

#[test]
fn set_time_moves_the_server_clock() {
    let Some(mut r) = runner() else { return };
    assert_eq!(call(&mut r, "SetTime", &[Value::Int(13), Value::Int(5), Value::Int(0), Value::Int(0)]), Answer::Push(vec![]));
    // carries the minutes past the hour's length into the hours.
    let mph = r.server.clock.minutes_per_hour as u32;
    let now = r.server.clock.now().unwrap();
    assert_eq!((now.hour, now.minute), (13 + 5 / mph, 5 % mph));
    // The module's time of day message is kept for a viewer.
    assert!(take_told(&mut r).iter().any(|t| matches!(t, Told::Text(TextCall::TimeOfDay { .. }))));
}

#[test]
fn rebuild_party_table_finds_the_available_npcs_by_tag() {
    let Some(mut r) = runner() else { return };
    let table = r.server.party.table.clone().unwrap();
    let area = r.server.area.as_ref().unwrap();
    let tags = tsl_nwscript::commands::party_routines::NPC_TAGS;
    let mut want = r.server.party.npc_objects.clone();
    for (npc, (tag, _)) in tags.iter().enumerate() {
        let found = area.list.iter().find(|o| area.get(**o).is_some_and(|t| t.object().tag == tag.as_bytes()));
        // A member's creature stays the party's own (it is the one found by its tag).
        if let Some(id) = found
            && table.npcs.get(npc).is_some_and(|n| n.available)
            && r.server.party.creature_of_npc(npc as i32).is_none()
        {
            want.insert(npc as i32, id.0);
        }
    }
    assert_eq!(call(&mut r, "RebuildPartyTable", &[]), Answer::Push(vec![]));
    assert_eq!(r.server.party.npc_objects, want);
}
