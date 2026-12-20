//! The one-liners and barks on the 201TEL test save (needs the install and the save; skipped
//! without them): BarkString as a_no_mines called it in a recorded session, ActionBarkString
//! through the action queue, SpeakOneLinerConversation on the module's own DLGs.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::barks::Said;
use tsl_sim::script::{Answer, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    Some(Runner::new(server, defs))
}

fn call(r: &mut Runner, name: &str, args: &[Value], me: u32) {
    match r.engine_call(name, args, me) {
        Answer::Push(v) => assert!(v.is_empty(), "{name}: {v:?}"),
        other => panic!("{name}: {other:?}"),
    }
}

const INVALID: u32 = 0x7f00_0000;

/// BarkString(OBJECT_INVALID, strref) puts the talk table string in the GUI bubble at (-1, -1);
/// over an object it emits a bark over that object.
#[test]
fn bark_string_as_a_no_mines_called_it() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    call(&mut r, "BarkString", &[Value::Object(INVALID), Value::Int(125708)], me);
    let first = r.server.barks.take();
    assert_eq!(first.len(), 1);
    let expected_text = match &first[0] {
        Said::Bubble { text, sound } => {
            assert!(!text.is_empty());
            assert!(sound.is_empty());
            text.clone()
        }
        other => panic!("expected Bubble, got {other:?}"),
    };
    assert_eq!(r.server.barks.position, Some((-1, -1)));
    call(&mut r, "BarkString", &[Value::Object(me), Value::Int(125708), Value::Int(10), Value::Int(20)], me);
    assert_eq!(r.server.barks.take(), [Said::Bark { over: me, text: expected_text, sound: String::new() }]);
    assert_eq!(r.server.barks.position, Some((10, 20)));
}

/// SpeakOneLinerConversation on every DLG of the module (none of 201TEL's 40 has a line for
/// : each starting entry has a Speaker, replies or a failing condition): nothing said
/// no script run that stops the caller.
#[test]
fn speak_one_liner_on_the_modules_dialogues() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let names = tsl_sim::dialogue_walk::module_dialogues(&game, "201tel");
    let (mut spoke, mut silent) = (0, 0);
    for name in &names {
        call(&mut r, "SpeakOneLinerConversation", &[Value::String(name.clone()), Value::Object(INVALID)], me);
        let said = r.server.barks.take();
        match &said[..] {
            [] => silent += 1,
            [Said::OneLiner { speaker, target, .. }] => {
                assert_eq!((*speaker, *target), (me, INVALID), "{name}");
                eprintln!("{name}: {}", tsl_sim::barks::describe(&said[0]));
                spoke += 1;
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    eprintln!("{} dialogues: {spoke} spoke a line, {silent} didn't", names.len());
    assert!(spoke + silent == names.len() && !names.is_empty());
}

/// Telos' crowd one-liners (200comf, 200ithr: entry 2, as tsl-dialogue's install test pins it
/// against tsl-formats' parse) spoken by the player's creature: the chat message from the caller
/// to OBJECT_INVALID with the line's text and sound (VO_ResRef; the Ithorian's from AlienVO.2da).
#[test]
fn speak_one_liner_says_the_crowds_lines() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    let mut said = |name: &str| {
        call(&mut r, "SpeakOneLinerConversation", &[Value::String(name.into()), Value::Object(INVALID)], me);
        r.server.barks.take()
    };
    let said_comf = said("200comf");
    assert_eq!(said_comf.len(), 1);
    match &said_comf[0] {
        Said::OneLiner { speaker, text, sound, target, language } => {
            assert_eq!((*speaker, sound.as_str(), *target, *language), (me, "202200comf001", INVALID, 0));
            assert!(!text.is_empty());
        }
        other => panic!("expected OneLiner, got {other:?}"),
    }
    let said_ithr = said("200ithr");
    assert_eq!(said_ithr.len(), 1);
    match &said_ithr[0] {
        Said::OneLiner { speaker, text, sound, target, language } => {
            assert_eq!((*speaker, sound.as_str(), *target, *language), (me, "avo_ithocmntm", INVALID, 0));
            assert!(!text.is_empty());
        }
        other => panic!("expected OneLiner, got {other:?}"),
    }
    // No such DLG, or "" for a caller without one of its own: nothing.
    assert_eq!(said("no_such_dlg"), []);
    assert_eq!(said(""), []);
}

/// 200comf as a conversation: GetStartingEntry finds entry 2 a one-liner (no replies) and barks
/// it: over the owner (entry 0 has no Speaker), the text and VO_ResRef; the
/// conversation ends (StartConversation answers 0: nothing went out).
#[test]
fn a_conversations_one_liner_is_barked() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    let owner = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| id != me && r.server.area.as_ref().unwrap().creature(tsl_world::ObjectId(id)).is_some()).expect("a creature");
    let started = tsl_sim::dialogue::start(&mut r, &mut tsl_sim::script::Quiet, owner, me, "200comf", 0);
    let said = r.server.barks.take();
    assert!(!started, "a one-liner starts no conversation");
    assert_eq!(said.len(), 1);
    match &said[0] {
        Said::Bark { over, text, sound } => {
            assert_eq!((*over, sound.as_str()), (owner, "202200comf001"));
            assert!(!text.is_empty());
        }
        other => panic!("expected Bark, got {other:?}"),
    }
}

/// ActionBarkString(strref) on the player's creature, through its action queue (AIActionBarkString).
#[test]
fn action_bark_string_through_the_queue() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    call(&mut r, "ActionBarkString", &[Value::Int(125708)], me);
    r.run_actions(me, &mut tsl_sim::script::Quiet);
    let said = r.server.barks.take();
    assert_eq!(said.len(), 1);
    match &said[0] {
        Said::Bark { over, text, sound } => {
            assert_eq!(*over, me);
            assert!(!text.is_empty());
            assert!(sound.is_empty());
        }
        other => panic!("expected Bark, got {other:?}"),
    }
}
