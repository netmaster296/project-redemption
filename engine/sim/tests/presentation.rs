use std::path::PathBuf;

use tsl_nwscript::commands::presentation::{AmbientOp, MusicOp, Request};
use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

const NONE: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 001EBO test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn s(t: &str) -> Value {
    Value::String(t.into())
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Answer {
    r.engine_call(name, args, NONE)
}

fn push(r: &mut Runner, name: &str, args: &[Value]) -> Vec<Value> {
    match call(r, name, args) {
        Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn area_sound_and_music_ask_the_areas_sound_object() {
    let Some(mut r) = runner() else { return };
    let area = r.server.area_id();
    push(&mut r, "AmbientSoundChangeDay", &[Value::Object(area), Value::Int(12)]);
    push(&mut r, "AmbientSoundStop", &[Value::Object(area)]);
    push(&mut r, "MusicBackgroundChangeNight", &[Value::Object(area), Value::Int(3), Value::Int(4)]);
    push(&mut r, "MusicBattleChange", &[Value::Object(area), Value::Int(7)]);
    // An object that is no area: nothing.
    push(&mut r, "MusicBattlePlay", &[Value::Object(NONE)]);
    assert_eq!(
        tsl_sim::presentation::take_requests(&mut r),
        [
            Request::Ambient { area, op: AmbientOp::ChangeDay(12) },
            Request::Ambient { area, op: AmbientOp::Playing(false) },
            Request::Music { area, op: MusicOp::BackgroundNight(3, 4) },
            Request::Music { area, op: MusicOp::BattleChange(7) },
        ]
    );
    // A wrong type on the stack: the handler's -2001.
    assert!(matches!(call(&mut r, "AmbientSoundPlay", &[Value::Int(1)]), Answer::Fail(-2001)));
}

#[test]
fn the_dialog_state_and_the_custom_tokens_are_the_servers() {
    let Some(mut r) = runner() else { return };
    r.server.dialogue.gui_state = 1;
    push(&mut r, "ResetDialogState", &[]);
    assert_eq!(r.server.dialogue.gui_state, 0);
    push(&mut r, "SetCustomToken", &[Value::Int(1001), s("the Exile")]);
    push(&mut r, "SetCustomToken", &[Value::Int(5), s("not set")]);
    let requests = tsl_sim::presentation::take_requests(&mut r);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1], Request::CustomToken { number: 1001, text: "the Exile".into() });
    // A failed pop of SetCustomToken ends with -2000.
    assert!(matches!(call(&mut r, "SetCustomToken", &[s("x"), Value::Int(1)]), Answer::Fail(-2000)));
}

#[test]
fn rendering_changes_only_on_a_change() {
    let Some(mut r) = runner() else { return };
    let pc = r.server.party.creatures[0];
    push(&mut r, "EnableRendering", &[Value::Object(pc), Value::Int(1)]);
    assert!(tsl_sim::presentation::take_requests(&mut r).is_empty());
    push(&mut r, "EnableRendering", &[Value::Object(pc), Value::Int(0)]);
    push(&mut r, "EnableRendering", &[Value::Object(pc), Value::Int(0)]);
    assert!(r.server.presentation.hidden.contains(&pc));
    push(&mut r, "EnableRendering", &[Value::Object(pc), Value::Int(1)]);
    assert!(!r.server.presentation.hidden.contains(&pc));
    assert_eq!(
        tsl_sim::presentation::take_requests(&mut r),
        [Request::Rendering { object: pc, hidden: true }, Request::Rendering { object: pc, hidden: false }]
    );
}

#[test]
fn screens_are_requests_and_the_level_up_screen_answers() {
    let Some(mut r) = runner() else { return };
    push(&mut r, "ShowGalaxyMap", &[Value::Int(2)]);
    push(&mut r, "ShowTutorialWindow", &[Value::Int(14)]);
    push(&mut r, "PauseGame", &[Value::Int(1)]);
    push(&mut r, "EnableVideoEffect", &[Value::Int(4)]);
    push(&mut r, "DisableVideoEffect", &[]);
    push(&mut r, "ShowSwoopUpgradeScreen", &[]);
    assert_eq!(push(&mut r, "ShowLevelUpGUI", &[]), [Value::Int(1)]);
    assert_eq!(push(&mut r, "IsMoviePlaying", &[]), [Value::Int(0)]);
    assert_eq!(push(&mut r, "GetIsLiveContentAvailable", &[Value::Int(3)]), [Value::Int(0)]);
    assert_eq!(r.server.presentation.paused, 1);
    assert_eq!(r.server.client_galaxy_maps, [2]);
    let kinds: Vec<_> = tsl_sim::presentation::take_requests(&mut r);
    assert_eq!(
        kinds,
        [
            Request::GalaxyMap { planet: 2 },
            Request::TutorialWindow { number: 14 },
            Request::Paused { paused: 1 },
            Request::VideoEffect { effect: 4 },
            Request::VideoEffectOff,
            Request::SwoopUpgradeScreen,
            Request::LevelUpGui,
        ]
    );
}

#[test]
fn a_talk_table_entry_without_sound_lasts_nothing() {
    let Some(mut r) = runner() else { return };
    let v = push(&mut r, "GetStrRefSoundDuration", &[Value::Int(-1)]);
    assert_eq!(v, [Value::Float(0.0)]);
    let v = push(&mut r, "GetStrRefSoundDuration", &[Value::Int(3)]);
    assert!(matches!(v.as_slice(), [Value::Float(x)] if *x >= 0.0));
}

#[test]
fn start_new_module_keeps_the_flag_for_the_main_loop() {
    let Some(mut r) = runner() else { return };
    let mut args = vec![s("101per"), s("wp_start")];
    args.extend(["", "", "", "", "", ""].map(s));
    // The routine returns nothing; MainLoop carries the change out (sim/tests/module_change.rs).
    assert!(matches!(call(&mut r, "StartNewModule", &args), Answer::Push(v) if v.is_empty()));
    let p = &r.server.presentation;
    assert_eq!((p.move_to_module, p.module.as_str(), p.waypoint.as_str()), (1, "101per", "wp_start"));
    // With no conversation or fade showing, no fade to black is asked.
    let requests = tsl_sim::presentation::take_requests(&mut r);
    assert!(matches!(requests.as_slice(), [Request::StartNewModule { .. }]));
    // With one showing, it is.
    r.server.dialogue.gui_state = 1;
    let _ = call(&mut r, "StartNewModule", &args);
    assert!(tsl_sim::presentation::take_requests(&mut r).contains(&Request::StartGlobalFade));
}

#[test]
fn the_credits_emit_credit_sequence_on_single_int_arg() {
    let Some(mut r) = runner() else { return };
    // One integer, as NWScript's prototype supplies: emits CreditSequence with empty text.
    assert!(matches!(call(&mut r, "StartCreditSequence", &[Value::Int(1)]), Answer::Push(v) if v.is_empty()));
    assert_eq!(
        tsl_sim::presentation::take_requests(&mut r),
        vec![Request::CreditSequence { color: [-1.0, -1.0, -1.0], text: String::new() }]
    );
    assert!(r.server.presentation.credits_in_progress);
}

#[test]
fn the_requests_kept_for_a_viewer_are_capped() {
    let Some(mut r) = runner() else { return };
    for _ in 0..tsl_sim::presentation::KEEP + 5 {
        push(&mut r, "PauseGame", &[Value::Int(0)]);
    }
    assert_eq!(tsl_sim::presentation::take_requests(&mut r).len(), tsl_sim::presentation::KEEP);
}

#[test]
fn a_tutorial_window_keeps_the_dialog_state_of_its_call() {
    let Some(mut r) = runner() else { return };
    r.server.dialogue.gui_state = 0;
    push(&mut r, "ShowTutorialWindow", &[Value::Int(50)]);
    r.server.dialogue.gui_state = 1;
    push(&mut r, "ShowTutorialWindow", &[Value::Int(43)]);
    r.server.dialogue.gui_state = 0;
    use tsl_sim::presentation::TutorialAsked;
    assert_eq!(tsl_sim::presentation::take_tutorials(&mut r), [TutorialAsked { number: 50, dialog_state: 0 }, TutorialAsked { number: 43, dialog_state: 1 }]);
    assert!(tsl_sim::presentation::take_tutorials(&mut r).is_empty());
    // The request is the viewer's to show: no "no screen or effect" line for it.
    assert_eq!(tsl_sim::presentation::unshown(&Request::TutorialWindow { number: 50 }), None);
}

#[test]
fn a_datapad_marks_its_item_read() {
    let Some(mut r) = runner() else { return };
    let Some(item) = r.server.party.items.first().map(|i| i.object.id.0) else { return };
    assert_eq!(push(&mut r, "GetLocalBoolean", &[Value::Object(item), Value::Int(94)]), [Value::Int(0)]);
    push(&mut r, "DisplayDatapad", &[Value::Object(item)]);
    assert_ne!(push(&mut r, "GetLocalBoolean", &[Value::Object(item), Value::Int(94)]), [Value::Int(0)]);
    assert_eq!(tsl_sim::presentation::take_requests(&mut r), [Request::Datapad { placeable: item }]);
    push(&mut r, "DisplayDatapad", &[Value::Object(0x7ff0_0000)]);
    assert!(tsl_sim::presentation::take_requests(&mut r).is_empty());
    assert_eq!(tsl_sim::presentation::unshown(&Request::Datapad { placeable: item }), None);
    assert_eq!(tsl_sim::presentation::unshown(&Request::MessageBox { strref: 1, icon: String::new() }), None);
}

/// PlaySound: AddAction(0x17, 0xffff, the sound's name) on the caller; the play-sound action
/// sends the name to the player in reach, which the viewer takes (`take_sounds`); no request is left
/// to log as not shown.
#[test]
fn play_sound_queues_the_action_and_its_message_reaches_the_viewer() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.creatures[0];
    // An empty queue, so the action runs first.
    r.queue_mut(me).nodes.clear();
    let before = r.queue_mut(me).nodes.len();
    assert!(matches!(r.engine_call("PlaySound", &[s("MetalStrain")], me), Answer::Push(_)));
    let q = r.queue_mut(me);
    assert_eq!(q.nodes.len(), before + 1);
    let node = q.nodes.back().unwrap();
    assert_eq!((node.kind, node.params.clone()), (0x17, vec![tsl_sim::actions::Param::String(b"MetalStrain".to_vec())]));
    let requests = tsl_sim::presentation::take_requests(&mut r);
    assert!(requests.iter().all(|q| tsl_sim::presentation::unshown(q).is_none()), "{requests:?}");
    r.run_actions(me, &mut tsl_sim::script::Quiet);
    assert_eq!(tsl_sim::presentation::take_sounds(&mut r), [(me, b"MetalStrain".to_vec())]);
}

/// PlaySound with the area as OBJECT_SELF (an area's heartbeat script): the area is a game object but no CSWSObject
/// (AsSWSObject null), so returns before AddAction: nothing is queued and no message comes.
#[test]
fn play_sound_on_the_area_queues_nothing() {
    let Some(mut r) = runner() else { return };
    let area = r.server.area_id();
    let before = r.queue_mut(area).nodes.len();
    assert!(matches!(r.engine_call("PlaySound", &[s("MetalStrain")], area), Answer::Push(_)));
    assert_eq!(r.queue_mut(area).nodes.len(), before);
    assert!(tsl_sim::presentation::take_requests(&mut r).is_empty());
}

#[test]
fn a_sound_objects_play_and_fade_reach_the_client() {
    let Some(mut r) = runner() else { return };
    let sound = r.server.area.as_ref().and_then(|a| a.objects.iter().find_map(|(id, t)| matches!(t, tsl_sim::area::Thing::Sound(_)).then_some(id.0)));
    let Some(sound) = sound else {
        eprintln!("no sound object in the save's area; skipped");
        return;
    };
    push(&mut r, "SoundObjectPlay", &[Value::Object(sound)]);
    push(&mut r, "SoundObjectFadeAndStop", &[Value::Object(sound), Value::Float(1.5)]);
    let traffic = tsl_sim::presentation::take_sound_traffic(&mut r);
    assert_eq!(traffic.len(), 2, "{traffic:?}");
    match &traffic[0] {
        tsl_sim::presentation::SoundTraffic::Frame(f) => {
            assert_eq!((f[0], f[1], f[2]), (b'P', 0x17, 2));
            assert_eq!(u32::from_le_bytes([f[3], f[4], f[5], f[6]]), sound | 0x8000_0000);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(traffic[1], tsl_sim::presentation::SoundTraffic::FadeAndStop { sound, argument: 1500 });
}

/// DisplayMessageBox's SetPausedByCombat reads the in-game GUI's in the handler: each request keeps the dialog
/// state it was made in.
#[test]
fn a_request_keeps_the_dialog_state_of_its_call() {
    let Some(mut r) = runner() else { return };
    push(&mut r, "DisplayMessageBox", &[Value::Int(48228)]);
    r.server.dialogue.gui_state = 1;
    push(&mut r, "DisplayMessageBox", &[Value::Int(48228)]);
    let got: Vec<u32> = tsl_sim::presentation::take_requests_with_dialog_state(&mut r).into_iter().filter(|(q, _)| matches!(q, Request::MessageBox { .. })).map(|(_, s)| s).collect();
    assert_eq!(got, [0, 1]);
}
