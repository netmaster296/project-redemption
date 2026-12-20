//! Listening on the arena save (sim/src/listen.rs): the saved listen patterns, SpeakString's
//! broadcast queuing the dialogue event to a listener that hears the speaker, the fields the
//! event sets before the OnDialogue runs, and the listeners whose outcome isn't known (needs the
//! install and the arena save; skipped without them).

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::events::{Data, kind, script_event};
use tsl_sim::listen::{Heard, test};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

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

/// The arena's first wave: creatures the save holds, whose OnSpawn ran before it was saved.
const SPEAKER: u32 = 0x2;
const LISTENER: u32 = 0x6;

#[test]
fn a_shout_reaches_a_listener_that_hears_the_speaker() {
    let Some(mut r) = arena() else { return };
    // The GIT's ExpressionList and Listening, as LoadCreature reads them.
    let st = r.server.state(LISTENER).unwrap();
    assert!(st.listening);
    assert_eq!(test(&st.listen_patterns, b"GEN_COMBAT_ACTIVE"), Heard::Number(15));
    assert_eq!(test(&st.listen_patterns, b"GEN_I_WAS_ATTACKED"), Heard::Number(1));
    assert_eq!(test(&st.listen_patterns, b"not a pattern"), Heard::NoMatch);

    // The listener's visible list brought up to date (its AIUpdate's), so it hears the speaker.
    tsl_sim::perception::refresh(&mut r, LISTENER);
    assert!(r.server.state(LISTENER).unwrap().perception.entry(SPEAKER).is_some_and(|e| e.heard()));
    r.server.events.clear();

    // SpeakString("GEN_COMBAT_ACTIVE", TALKVOLUME_SILENT_TALK) by the speaker.
    let mut observer = Lenient::new(&r.scripts.defs);
    let args = [Value::String("GEN_COMBAT_ACTIVE".into()), Value::Int(3)];
    assert!(matches!(tsl_sim::script_ai::answer(&mut r, &mut observer, SPEAKER, "SpeakString", &args), Some(Answer::Push(v)) if v.is_empty()));
    let at = r
        .server
        .events
        .events
        .iter()
        .position(|e| e.object == LISTENER && e.caller == SPEAKER && e.kind == kind::SIGNAL_EVENT && matches!(&e.data, Data::Script(s) if s.kind == script_event::DIALOGUE))
        .expect("the listener's dialogue event");
    let event = r.server.events.events.remove(at).unwrap();
    match &event.data {
        Data::Script(s) => {
            assert_eq!(s.integers, [2, 15]);
            assert_eq!(s.strings, [b"".to_vec(), b"GEN_COMBAT_ACTIVE".to_vec()]);
        }
        _ => unreachable!(),
    }
    // Nothing for the speaker itself.
    assert!(!r.server.events.events.iter().any(|e| e.object == SPEAKER && matches!(&e.data, Data::Script(s) if s.kind == script_event::DIALOGUE)));
    // Listeners whose lists the simulation never updated: not known.
    let unknown: Vec<u32> = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).filter(|&id| r.server.dialogue.object(id).listen_unknown).collect();
    assert!(!unknown.contains(&LISTENER));
    assert!(!unknown.is_empty());

    // Delivered: the EventHandler's fields, then the OnDialogue (k_def_dialogue01) runs.
    r.deliver(event, &mut observer);
    let o = r.server.dialogue.object(LISTENER);
    assert_eq!((o.last_speaker, o.listen_number, o.listen_unknown), (SPEAKER, 15, false));
    assert!(r.server.dialogue.last_conversation.is_empty());

    // A recorded OnDialogue the simulation started without an event: its fields aren't known.
    tsl_sim::listen::top_level_run(&mut r, b"k_def_dialogue01", LISTENER);
    assert!(r.server.dialogue.object(LISTENER).listen_unknown);
    // Another script run from the top changes nothing.
    tsl_sim::listen::top_level_run(&mut r, b"k_def_heartbt01", SPEAKER);
    assert!(!r.server.dialogue.object(SPEAKER).listen_unknown);
}

/// A pattern with the expression syntax (tsl-nwscript's expression.rs): SetListenPattern parses
/// it into the listener's list, the shout matches it (TestString's `**` takes the rest of the
/// text), the event carries the matched strings from the second on in the text's own case, and
/// the delivered event keeps them where GetMatchedSubstring and GetMatchedSubstringsCount read
/// them.
#[test]
fn an_expression_pattern_hears_and_keeps_its_matched_strings() {
    let Some(mut r) = arena() else { return };
    let mut observer = Lenient::new(&r.scripts.defs);
    let call = |r: &mut Runner, name: &str, args: &[Value], me: u32| match r.engine_call(name, args, me) {
        Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    };
    call(&mut r, "SetListenPattern", &[Value::Object(LISTENER), Value::String("gen_hello **".into()), Value::Int(30)], LISTENER);
    assert_eq!(test(&r.server.state(LISTENER).unwrap().listen_patterns, b"GEN_HELLO there"), Heard::Number(30));
    tsl_sim::perception::refresh(&mut r, LISTENER);
    r.server.events.clear();
    let args = [Value::String("GEN_HELLO there".into()), Value::Int(3)];
    assert!(matches!(tsl_sim::script_ai::answer(&mut r, &mut observer, SPEAKER, "SpeakString", &args), Some(Answer::Push(v)) if v.is_empty()));
    let at = r
        .server
        .events
        .events
        .iter()
        .position(|e| e.object == LISTENER && e.caller == SPEAKER && matches!(&e.data, Data::Script(s) if s.kind == script_event::DIALOGUE))
        .expect("the listener's dialogue event");
    let event = r.server.events.events.remove(at).unwrap();
    match &event.data {
        Data::Script(s) => {
            assert_eq!(s.integers, [3, 30]);
            assert_eq!(s.strings, [b"".to_vec(), b"GEN_HELLO ".to_vec(), b"there".to_vec()]);
        }
        _ => unreachable!(),
    }
    r.deliver(event, &mut observer);
    assert_eq!(call(&mut r, "GetListenPatternNumber", &[], LISTENER), [Value::Int(30)]);
    assert_eq!(call(&mut r, "GetMatchedSubstringsCount", &[], LISTENER), [Value::Int(2)]);
    assert_eq!(call(&mut r, "GetMatchedSubstring", &[Value::Int(0)], LISTENER), [Value::String("GEN_HELLO ".into())]);
    assert_eq!(call(&mut r, "GetMatchedSubstring", &[Value::Int(1)], LISTENER), [Value::String("there".into())]);
    assert_eq!(call(&mut r, "GetMatchedSubstring", &[Value::Int(2)], LISTENER), [Value::String(String::new())]);
    assert_eq!(call(&mut r, "GetMatchedSubstring", &[Value::Int(-1)], LISTENER), [Value::String(String::new())]);
}
