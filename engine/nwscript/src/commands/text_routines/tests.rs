use super::*;
use crate::commands::presentation::Args;

#[test]
fn handlers_are_the_registrys_and_end_with_ret_8() {
    for h in HANDLERS {
        for &r in h.routines {
            assert_eq!(handler_of(r).map(|x| x.address), Some(h.address));
        }
    }
}

#[derive(Default)]
struct World {
    logging: bool,
    talk: Vec<(i32, &'static str)>,
    name: Option<String>,
    matched: Option<Vec<String>>,
    objects: Vec<(u32, Transition)>,
    waypoints: Vec<(&'static str, u32)>,
    tags: Vec<(&'static str, u32)>,
    doors: Vec<(u32, u32)>,
    floating: Vec<u32>,
    players: Vec<(u32, u32)>,
    creatures: Vec<u32>,
    time: (u32, u32),
    module: bool,
    calls: Vec<TextCall>,
}

impl TextEnv for World {
    fn logging(&mut self) -> bool {
        self.logging
    }
    fn talk_table(&mut self, strref: i32) -> Option<String> {
        self.talk.iter().find(|t| t.0 == strref).map(|t| t.1.to_string())
    }
    fn random_name(&mut self) -> Option<String> {
        self.name.clone()
    }
    fn matched_strings(&mut self) -> Option<Vec<String>> {
        self.matched.clone()
    }
    fn transition(&mut self, id: u32) -> Option<Transition> {
        self.objects.iter().find(|o| o.0 == id).map(|o| o.1.clone())
    }
    fn waypoint(&mut self, tag: &str) -> u32 {
        self.waypoints.iter().find(|w| w.0 == tag).map_or(INVALID, |w| w.1)
    }
    fn object_by_tag(&mut self, tag: &str) -> u32 {
        self.tags.iter().find(|w| w.0 == tag).map_or(INVALID, |w| w.1)
    }
    fn linked_door(&mut self, door: u32) -> Option<u32> {
        self.doors.iter().find(|d| d.0 == door).map(|d| d.1)
    }
    fn floating_target(&mut self, id: u32) -> bool {
        self.floating.contains(&id)
    }
    fn client_player(&mut self, id: u32) -> Option<u32> {
        self.players.iter().find(|p| p.0 == id).map(|p| p.1)
    }
    fn creature(&mut self, id: u32) -> bool {
        self.creatures.contains(&id)
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.time
    }
    fn has_module(&mut self) -> bool {
        self.module
    }
    fn call(&mut self, call: TextCall) {
        if let TextCall::SetTime { hour, .. } = &call {
            self.time = (self.time.0, *hour as u32 * 1000);
        }
        self.calls.push(call);
    }
}

fn s(v: &str) -> Value {
    Value::String(v.into())
}

fn i(v: i32) -> Value {
    Value::Int(v)
}

fn o(v: u32) -> Value {
    Value::Object(v)
}

fn go(w: &mut World, routine: u16, args: &[Value]) -> Done {
    run(routine, args.len() as i32, &mut Args::new(args), w).unwrap().unwrap()
}

#[test]
fn a_failed_pop_is_minus_2001_and_calls_nothing() {
    for (routine, args) in [
        (routine::PRINT_STRING, vec![i(1)]),
        (routine::PRINT_FLOAT, vec![s("x")]),
        (routine::PRINT_FLOAT, vec![Value::Float(1.0), s("x")]),
        (routine::WRITE_TIMESTAMPED_LOG_ENTRY, vec![i(1)]),
        (routine::GET_STRING_BY_STRREF, vec![s("x")]),
        (routine::TEST_STRING_AGAINST_PATTERN, vec![s("x")]),
        (routine::GET_MATCHED_SUBSTRING, vec![]),
        (routine::GET_TRANSITION_TARGET, vec![i(1)]),
        (routine::FLOATING_TEXT_STRREF_ON_CREATURE, vec![s("x"), o(1), i(0)]),
        (routine::FLOATING_TEXT_STRING_ON_CREATURE, vec![s("x"), i(1), i(0)]),
        (routine::SEND_MESSAGE_TO_PC, vec![o(1), i(1)]),
        (routine::PLAY_PAZAAK, vec![i(1), s("x"), s("y")]),
        (routine::SET_TIME, vec![i(1), i(2), i(3)]),
    ] {
        let mut w = World { module: true, ..World::default() };
        let d = run(routine, 4.max(args.len() as i32), &mut Args::new(&args), &mut w).unwrap().unwrap();
        assert_eq!(d, Done { code: POP_FAILED, push: None }, "{routine}");
        assert!(w.calls.is_empty(), "{routine}");
    }
}

#[test]
fn print_string_logs_its_line_while_logging_is_on() {
    let mut w = World { logging: true, ..World::default() };
    go(&mut w, routine::PRINT_STRING, &[s("hello")]);
    // nwscript.nss' PrintString(string): argc 1, no tag.
    run(routine::PRINT_STRING, 2, &mut Args::new(&[s("tagged"), i(1)]), &mut w).unwrap().unwrap();
    run(routine::PRINT_STRING, 2, &mut Args::new(&[s("two"), i(2)]), &mut w).unwrap().unwrap();
    assert_eq!(w.calls, [TextCall::Log { text: "hello\n".into() }, TextCall::Log { text: "PRINTSTRING: tagged\n".into() }, TextCall::Log { text: "two\n".into() }]);
    let mut w = World::default();
    go(&mut w, routine::PRINT_STRING, &[s("hello")]);
    assert_eq!(w.calls, [TextCall::Unwritten { text: "hello\n".into() }]);
}

#[test]
fn print_float_clamps_and_builds_a_format_it_never_prints() {
    assert_eq!(print_float_arguments(None, None), (18, 9));
    assert_eq!(print_float_arguments(Some(17), Some(9)), (17, 9));
    assert_eq!(print_float_arguments(Some(18), Some(10)), (18, 9));
    assert_eq!(print_float_arguments(Some(500), Some(-3)), (18, 0));
    assert_eq!(print_float_arguments(Some(-1), Some(2)), (0, 2));
    assert_eq!(print_float_format(18, 9, 0), "%18.09f\n");
    assert_eq!(print_float_format(5, 2, 1), "PRINTFLOAT2: %5.02f\n");
    assert_eq!(print_float_line(1.5, 8, 2, 0), "    1.50\n");
    let mut w = World { logging: true, ..World::default() };
    go(&mut w, routine::PRINT_FLOAT, &[Value::Float(1.5), i(6), i(1)]);
    assert_eq!(w.calls, [TextCall::Unwritten { text: "   1.5\n".into() }]);
    // WriteTimestampedLogEntry writes nothing either.
    let mut w = World { logging: true, ..World::default() };
    go(&mut w, routine::WRITE_TIMESTAMPED_LOG_ENTRY, &[s("entry")]);
    assert_eq!(w.calls, [TextCall::Unwritten { text: "entry".into() }]);
}

#[test]
fn names_and_strrefs_are_the_hosts_and_unknown_ones_are_declined() {
    let mut w = World { name: Some("Ziv".into()), talk: vec![(42, "Kreia")], ..World::default() };
    assert_eq!(go(&mut w, routine::RANDOM_NAME, &[]).push, Some(s("Ziv")));
    assert_eq!(go(&mut w, routine::GET_STRING_BY_STRREF, &[i(42)]).push, Some(s("Kreia")));
    assert_eq!(run(routine::GET_STRING_BY_STRREF, 1, &mut Args::new(&[i(43)]), &mut w), Some(Err(Declined::Unknown)));
    let mut w = World::default();
    assert_eq!(run(routine::RANDOM_NAME, 0, &mut Args::new(&[]), &mut w), Some(Err(Declined::Unknown)));
}

#[test]
fn patterns_are_tested_by_a_fresh_expression() {
    let t = |p: &str, s: &str| test_string_against_pattern(p, s);
    assert_eq!(t("hello", "HELLO"), Some(1));
    assert_eq!(t("hel**", "hello there"), Some(1));
    assert_eq!(t("bye", "hello"), Some(0));
    // An empty pattern is never parsed: it never matches.
    assert_eq!(t("", ""), Some(0));
    // A parse error leaves no chain: no match.
    assert_eq!(t("(abc", "abc"), Some(0));
    // The empty group after a list writes through a null tail in the game.
    assert_eq!(t("a()", "a"), None);
    let mut w = World::default();
    assert_eq!(go(&mut w, routine::TEST_STRING_AGAINST_PATTERN, &[s("*n"), s("7")]).push, Some(i(1)));
    assert_eq!(run(routine::TEST_STRING_AGAINST_PATTERN, 2, &mut Args::new(&[s("a()"), s("a")]), &mut w), Some(Err(Declined::Faults)));
}

#[test]
fn the_matched_substring_by_index() {
    let mut w = World { matched: Some(vec!["all".into(), "one".into()]), ..World::default() };
    assert_eq!(go(&mut w, routine::GET_MATCHED_SUBSTRING, &[i(1)]).push, Some(s("one")));
    assert_eq!(go(&mut w, routine::GET_MATCHED_SUBSTRING, &[i(2)]).push, Some(s("")));
    assert_eq!(go(&mut w, routine::GET_MATCHED_SUBSTRING, &[i(-1)]).push, Some(s("")));
    let mut w = World::default();
    assert_eq!(go(&mut w, routine::GET_MATCHED_SUBSTRING, &[i(0)]).push, Some(s("")));
}

#[test]
fn a_transition_targets_a_waypoint_a_tag_or_a_linked_door() {
    let mut w = World {
        objects: vec![
            (0x10, Transition::Trigger { flags: 2, linked_to: "wp_to".into() }),
            (0x11, Transition::Trigger { flags: 1, linked_to: "door_to".into() }),
            (0x12, Transition::Door),
            (0x13, Transition::Door),
            (0x14, Transition::Other),
        ],
        waypoints: vec![("wp_to", 0x50)],
        tags: vec![("door_to", 0x51), ("wp_to", 0x99)],
        doors: vec![(0x12, 0x52)],
        ..World::default()
    };
    for (id, target) in [(0x10, 0x50), (0x11, 0x51), (0x12, 0x52), (0x13, INVALID), (0x14, INVALID), (0x15, INVALID)] {
        assert_eq!(go(&mut w, routine::GET_TRANSITION_TARGET, &[o(id)]).push, Some(o(target)), "{id:#x}");
    }
}

#[test]
fn a_floating_text_is_sent_only_without_the_broadcast_flag() {
    let world = || World { floating: vec![0x10], players: vec![(0x10, 7)], ..World::default() };
    let mut w = world();
    go(&mut w, routine::FLOATING_TEXT_STRREF_ON_CREATURE, &[i(1234), o(0x10), i(0)]);
    go(&mut w, routine::FLOATING_TEXT_STRING_ON_CREATURE, &[s("words"), o(0x10), i(0)]);
    assert_eq!(
        w.calls,
        [
            TextCall::FloatingText { player: 7, object: 0x10, text: Floating::StrRef(1234) },
            TextCall::FloatingText { player: 7, object: 0x10, text: Floating::Text("words".into()) }
        ]
    );
    // The broadcast flag (nwscript.nss' default), a creature with no player, or no creature: nothing.
    let mut w = World { floating: vec![0x10, 0x11], players: vec![(0x10, 7)], ..World::default() };
    go(&mut w, routine::FLOATING_TEXT_STRREF_ON_CREATURE, &[i(1), o(0x10), i(1)]);
    go(&mut w, routine::FLOATING_TEXT_STRREF_ON_CREATURE, &[i(1), o(0x11), i(0)]);
    go(&mut w, routine::FLOATING_TEXT_STRREF_ON_CREATURE, &[i(1), o(0x12), i(0)]);
    run(routine::FLOATING_TEXT_STRREF_ON_CREATURE, 2, &mut Args::new(&[i(1), o(0x10)]), &mut w).unwrap().unwrap();
    assert!(w.calls.is_empty());
}

#[test]
fn send_message_needs_exactly_two_arguments() {
    let mut w = World { creatures: vec![0x10], ..World::default() };
    go(&mut w, routine::SEND_MESSAGE_TO_PC, &[o(0x10), s("hi")]);
    go(&mut w, routine::SEND_MESSAGE_TO_PC, &[o(0x11), s("hi")]);
    assert_eq!(w.calls, [TextCall::Feedback { creature: 0x10, text: "hi".into() }]);
    let mut w = World { creatures: vec![0x10], ..World::default() };
    let args = [o(0x10), s("hi"), i(1)];
    assert_eq!(run(routine::SEND_MESSAGE_TO_PC, 3, &mut Args::new(&args), &mut w), Some(Ok(Done { code: POP_FAILED, push: None })));
    assert!(w.calls.is_empty());
}

#[test]
fn pazaak_takes_its_optional_arguments_by_argc() {
    let mut w = World::default();
    go(&mut w, routine::PLAY_PAZAAK, &[i(3), s("k_end"), i(100), i(1), o(0x20)]);
    let args = [i(3), s("k_end"), i(100), i(1), o(0x20)];
    run(routine::PLAY_PAZAAK, 3, &mut Args::new(&args), &mut w).unwrap().unwrap();
    assert_eq!(
        w.calls,
        [
            TextCall::Pazaak { deck: 3, script: "k_end".into(), wager: 100, tutorial: true, opponent: 0x20 },
            TextCall::Pazaak { deck: 3, script: "k_end".into(), wager: 100, tutorial: false, opponent: INVALID },
        ]
    );
}

#[test]
fn songs_and_time() {
    let mut w = World { module: true, time: (3, 0), ..World::default() };
    go(&mut w, routine::UNLOCK_ALL_SONGS, &[]);
    go(&mut w, routine::SET_TIME, &[i(13), i(5), i(0), i(0)]);
    assert_eq!(
        w.calls,
        [
            TextCall::WriteIni { file: SONGS_FILE, section: SONGS_SECTION, key: SONGS_KEY, value: "2047".into() },
            TextCall::SetTime { hour: 13, minute: 5, second: 0, millisecond: 0 },
            // The world time read after the set.
            TextCall::TimeOfDay { day: 3, time: 13_000 },
        ]
    );
    let mut w = World::default();
    assert_eq!(run(routine::SET_TIME, 4, &mut Args::new(&[i(13), i(5), i(0), i(0)]), &mut w), Some(Err(Declined::NoModule)));
}
