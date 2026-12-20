use super::*;
use crate::toserver::fake::{Fake, PC};
use crate::toserver::{Handled, ReadKind, client, handle};

const AREA: u32 = 0x500;
const MY_AREA_ID: u32 = 0x3;

fn frame(minor: u8, body: &[u8]) -> Vec<u8> {
    let mut f = vec![b'p', 0xf, minor];
    f.extend_from_slice(body);
    f
}

fn bool4(v: u32) -> [u8; 4] {
    [v as u8, 0, 0, 0]
}

fn string(s: &[u8]) -> Vec<u8> {
    let mut v = (s.len() as u32).to_le_bytes().to_vec();
    v.extend_from_slice(s);
    v
}

fn floats(v: [f32; 3]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn run(w: &mut Fake, f: &[u8]) -> Handled {
    handle(w, 1, f).unwrap_or_else(|e| panic!("{f:02x?}: {e:?}"))
}

fn debug() -> Fake {
    Fake::permissive().with(Ask::Cheat(CheatAsk::DebugMode), 1)
}

fn calls(w: &Fake) -> Vec<Call> {
    w.calls.clone()
}

fn c(c: CheatCall) -> Call {
    Call::Cheat(c)
}

fn effect(kind: u16, steps: Vec<EffectStep>) -> Effect {
    Effect { kind, steps }
}

#[test]
fn the_dispatcher_hands_major_f_to_this_handler() {
    // No longer one the game keeps.
    assert_eq!(crate::toserver::left_to_the_game(0xf), None);
    assert_eq!(crate::toserver::major_name(0xf), "Cheat");
}

#[test]
fn the_clients_own_cheat_frames_are_read_whole() {
    for f in [client::cheat_2(), client::cheat_4()] {
        assert_eq!(f.len(), 3);
        let mut w = Fake::permissive();
        let h = run(&mut w, &f);
        assert_eq!(h.read, 0, "{f:02x?}");
        assert!(h.reads.is_empty());
        // 2 heals; 4 finds no client party in a world that has none.
        assert_eq!(h.ret, Some(if f[2] == 2 { 1 } else { 0 }));
    }
}

/// 15/2 is before the gate: a player who is not in debug mode gets the heal effect, the Force
/// effect with the creature's maximum, and the Force points set to the
/// maximum.
#[test]
fn cheat_2_heals_without_the_gate() {
    let mut w = Fake::permissive()
        .with(Ask::Cheat(CheatAsk::MaxHitPoints(PC)), 40)
        .with(Ask::Cheat(CheatAsk::MaxForcePoints(PC)), 0xffff_8001);
    let h = run(&mut w, &client::cheat_2());
    assert_eq!(h.ret, Some(1));
    assert_eq!(
        calls(&w),
        [
            c(CheatCall::ApplyEffect { to: PC, effect: effect(4, vec![EffectStep::Subtype(0)]) }),
            c(CheatCall::ApplyEffect { to: PC, effect: effect(0x27, vec![EffectStep::Integer(0, 40), EffectStep::Subtype(0)]) }),
            c(CheatCall::WriteStatsWord { creature: PC, offset: 0x130, value: 0xffff_8001 }),
        ]
    );
}

#[test]
fn cheat_2_without_a_player_object_gives_0() {
    let mut w = Fake::permissive().with(Ask::PlayerObject(1), NONE);
    assert_eq!(run(&mut w, &client::cheat_2()).ret, Some(0));
    assert!(w.calls.is_empty());
}

/// 15/4: every member of the client's party gets the opposite of the leader's dword.
#[test]
fn cheat_4_toggles_the_party() {
    let mut w = Fake::permissive()
        .with(Ask::Cheat(CheatAsk::ClientPartyExists), 1)
        .with(Ask::Cheat(CheatAsk::ClientPartyLeader), 0x20)
        .with(Ask::CreatureDword(0x20, 0xfc), 0)
        .with(Ask::ClientPartyCount, 3)
        .with(Ask::ClientPartyMember(0), 0x20)
        .with(Ask::ClientPartyMember(1), 0x21)
        .with(Ask::ClientPartyMember(2), NONE);
    let h = run(&mut w, &client::cheat_4());
    assert_eq!(h.ret, Some(1));
    assert_eq!(
        calls(&w),
        [
            Call::WriteCreature { creature: 0x20, offset: 0xfc, width: 4, value: 1 },
            Call::WriteCreature { creature: 0x21, offset: 0xfc, width: 4, value: 1 },
        ]
    );
    // Already on: off.
    let mut w = Fake::permissive()
        .with(Ask::Cheat(CheatAsk::ClientPartyExists), 1)
        .with(Ask::Cheat(CheatAsk::ClientPartyLeader), 0x20)
        .with(Ask::CreatureDword(0x20, 0xfc), 1)
        .with(Ask::ClientPartyCount, 1)
        .with(Ask::ClientPartyMember(0), 0x20);
    run(&mut w, &client::cheat_4());
    assert_eq!(calls(&w), [Call::WriteCreature { creature: 0x20, offset: 0xfc, width: 4, value: 0 }]);
    // No party, or no leader: 0 and nothing written.
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &client::cheat_4()).ret, Some(0));
    let mut w = Fake::permissive().with(Ask::Cheat(CheatAsk::ClientPartyExists), 1).with(Ask::Cheat(CheatAsk::ClientPartyLeader), NONE);
    assert_eq!(run(&mut w, &client::cheat_4()).ret, Some(0));
    assert!(w.calls.is_empty());
}

/// The gate: without the debug mode the rest of the message is skipped and the
/// handler gives 1; nothing is done whatever the minor.
#[test]
fn the_gate_skips_the_rest_and_gives_1() {
    let bodies: [(u8, Vec<u8>); 8] = [
        (1, [string(b""), floats([1.0, 2.0, 3.0])].concat()),
        (9, bool4(1).to_vec()),
        (0x19, vec![5]),
        (3, [vec![0x1c, 0, 0, 0, 1], 7u32.to_le_bytes().to_vec()].concat()),
        (8, string(b"k_test")),
        (0xf, vec![]),
        (0xe, vec![0; 21]),
        (0x12, vec![]),
    ];
    for (minor, body) in bodies {
        let f = frame(minor, &body);
        let mut w = Fake::permissive();
        let h = run(&mut w, &f);
        assert_eq!(h.ret, Some(1), "minor {minor:#x}");
        assert!(w.calls.is_empty(), "minor {minor:#x}: {:?}", w.calls);
        assert_eq!(h.read as usize, body.len(), "minor {minor:#x} skipped the body");
        if !body.is_empty() {
            assert_eq!(h.reads.len(), 1);
            assert_eq!(h.reads[0].kind, ReadKind::Skip);
        }
    }
}

/// An overflowed message gives 0 before the gate: a read that went past the end
/// can only come from the dispatcher, so the test reads a minor that overflows at once.
#[test]
fn a_short_debug_switch_gives_0() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &frame(0x15, &[1]));
    assert_eq!(h.ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn the_debug_switch_needs_an_administrator() {
    let f = frame(0x15, &bool4(1));
    // Not an administrator: 1, nothing set.
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &f).ret, Some(1));
    assert!(w.calls.is_empty());
    // An administrator: the mode is set and sent to everybody, then the gate sees it on and the
    // chain finds no minor 0x15: 0.
    let mut w = Fake::permissive().with(Ask::Cheat(CheatAsk::PlayerAdmin(1)), 1).with(Ask::Cheat(CheatAsk::DebugMode), 1);
    assert_eq!(run(&mut w, &f).ret, Some(0));
    assert_eq!(calls(&w), [c(CheatCall::SetDebugMode { on: 1 }), c(CheatCall::SendDebugMode { on: 1 })]);
    // Turned off: the gate closes behind it and gives 1.
    let mut w = Fake::permissive().with(Ask::Cheat(CheatAsk::PlayerAdmin(1)), 1);
    assert_eq!(run(&mut w, &frame(0x15, &bool4(0))).ret, Some(1));
    assert_eq!(calls(&w), [c(CheatCall::SetDebugMode { on: 0 }), c(CheatCall::SendDebugMode { on: 0 })]);
    // Bytes left over: 0.
    let mut w = Fake::permissive().with(Ask::Cheat(CheatAsk::PlayerAdmin(1)), 1);
    assert_eq!(run(&mut w, &frame(0x15, &[1, 0, 0, 0, 9])).ret, Some(0));
    assert!(w.calls.is_empty());
    // A record the game would dereference as null is refused.
    let mut w = Fake::permissive().with(Ask::Cheat(CheatAsk::PlayerAdmin(1)), NONE);
    assert!(matches!(handle(&mut w, 1, &f), Err(Decline::Refused(_))));
}

#[test]
fn level_up_sets_the_experience_below_level_50() {
    let mut w = debug().with(Ask::CreatureLevel(PC), 12).with(Ask::Cheat(CheatAsk::ExpNeededForLevelUp(PC)), 66000);
    let h = run(&mut w, &frame(0x12, &[]));
    assert_eq!(h.ret, Some(0));
    assert_eq!(calls(&w), [c(CheatCall::SetExperience { creature: PC, experience: 66000 })]);
    let mut w = debug().with(Ask::CreatureLevel(PC), 0x32).with(Ask::Cheat(CheatAsk::ExpNeededForLevelUp(PC)), 66000);
    run(&mut w, &frame(0x12, &[]));
    assert!(w.calls.is_empty());
}

fn jump_world() -> Fake {
    let mut w = debug()
        .with(Ask::Cheat(CheatAsk::ModuleArea), AREA)
        .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_WIDTH }), 10)
        .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_HEIGHT }), 5)
        .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_ID }), MY_AREA_ID);
    w.point = vec3([11.0, 12.0, 13.0]);
    w
}

/// 1: the safe location replaces the point when found; the walk is `AddAction(5, 0xffff, x, y,
/// z, the area's id, 0)`.
#[test]
fn jump_walks_to_the_safe_location() {
    let f = frame(1, &[string(b""), floats([1.0, 2.0, 3.0])].concat());
    let mut w = jump_world().with(Ask::Cheat(CheatAsk::SafeLocation { area: AREA, point: vec3([1.0, 2.0, 3.0]), range: 20.0f32.to_bits(), creature: PC, straight: 1 }), 1);
    let h = run(&mut w, &f);
    assert_eq!(h.ret, Some(1));
    assert_eq!(h.read as usize, f.len() - 3);
    assert_eq!(calls(&w), [Call::AddAction { object: PC, kind: 5, group: 0xffff, params: vec![Param::Float(11.0f32.to_bits()), Param::Float(12.0f32.to_bits()), Param::Float(13.0f32.to_bits()), Param::Object(MY_AREA_ID), Param::Int(0)] }]);
    // Not found: the point asked is walked to.
    let mut w = jump_world();
    run(&mut w, &f);
    assert_eq!(calls(&w), [Call::AddAction { object: PC, kind: 5, group: 0xffff, params: vec![Param::float(1.0), Param::float(2.0), Param::float(3.0), Param::Object(MY_AREA_ID), Param::Int(0)] }]);
}

#[test]
fn jump_checks_the_area_and_its_size() {
    let msg = |w: &Fake| match &w.calls[..] {
        [Call::ServerChat { player: 1, text }] => String::from_utf8(text.clone()).unwrap(),
        other => panic!("{other:?}"),
    };
    // x past 10 tiles of 10, y negative, NaN passes.
    let mut w = jump_world();
    assert_eq!(run(&mut w, &frame(1, &[string(b""), floats([100.5, 0.0, 0.0])].concat())).ret, Some(0));
    assert_eq!(msg(&w), "X co-ordinate outside of area, should be in [0.000000, 100.000000]");
    let mut w = jump_world();
    assert_eq!(run(&mut w, &frame(1, &[string(b""), floats([0.0, -0.5, 0.0])].concat())).ret, Some(0));
    assert_eq!(msg(&w), "Y co-ordinate outside of area, should be in [0.000000, 50.000000]");
    let mut w = jump_world();
    assert_eq!(run(&mut w, &frame(1, &[string(b""), floats([f32::NAN, 50.0, 0.0])].concat())).ret, Some(1));
    let mut w = jump_world();
    assert_eq!(run(&mut w, &frame(1, &[string(b""), floats([100.0, 50.0, 0.0])].concat())).ret, Some(1));
    // No area from the module, none from the creature: "Area x not valid."; with a name: the other.
    let mut w = debug().with(Ask::Cheat(CheatAsk::ObjectArea(PC)), 0);
    assert_eq!(run(&mut w, &frame(1, &[string(b"abc"), floats([0.0; 3])].concat())).ret, Some(0));
    assert_eq!(msg(&w), "Area abc not valid.");
    let mut w = debug().with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA);
    assert_eq!(run(&mut w, &frame(1, &[string(b"abc"), floats([0.0; 3])].concat())).ret, Some(0));
    assert_eq!(msg(&w), "Area abc is not a valid area.");
    // Without a name the creature's area serves.
    let mut w = debug()
        .with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA)
        .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_WIDTH }), 10)
        .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_HEIGHT }), 10);
    assert_eq!(run(&mut w, &frame(1, &[string(b""), floats([1.0; 3])].concat())).ret, Some(1));
    // A short body: 0 (overflow), nothing done.
    let mut w = jump_world();
    assert_eq!(run(&mut w, &frame(1, &string(b""))).ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn byte_0x19_sets_the_module_byte() {
    let mut w = debug();
    let h = run(&mut w, &frame(0x19, &[7]));
    assert_eq!(h.ret, Some(0));
    assert_eq!(calls(&w), [c(CheatCall::WriteModuleByte { offset: 0x230, value: 7 })]);
    let mut w = debug();
    assert_eq!(run(&mut w, &frame(0x19, &[])).ret, Some(0));
    assert!(w.calls.is_empty());
    let mut w = debug().with(Ask::ModuleExists, 0);
    run(&mut w, &frame(0x19, &[7]));
    assert!(w.calls.is_empty());
}

/// 0x20: the step tolerance is 0.1 while the safe location is asked, the walk is made only when the
/// location is farther than 0.1 (squared, over 0.01), and the tolerance is put back.
#[test]
fn unstick_walks_when_the_location_is_farther_than_a_tenth() {
    let here = vec3([1.0, 1.0, 1.0]);
    let base = || {
        let mut w = debug()
            .with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA)
            .with(Ask::Cheat(CheatAsk::AreaDword { area: AREA, offset: AREA_ID }), MY_AREA_ID)
            .with(Ask::Path(PC, 4), 0.5f32.to_bits())
            .with(Ask::Position(PC, 0), 1.0f32.to_bits())
            .with(Ask::Position(PC, 1), 1.0f32.to_bits())
            .with(Ask::Position(PC, 2), 1.0f32.to_bits())
            .with(Ask::Cheat(CheatAsk::SafeLocation { area: AREA, point: here, range: 10.0f32.to_bits(), creature: PC, straight: 1 }), 1);
        w.point = vec3([2.0, 1.0, 1.0]);
        w
    };
    let mut w = base();
    let h = run(&mut w, &frame(0x20, &[]));
    assert_eq!(h.ret, Some(0));
    assert_eq!(
        calls(&w),
        [
            Call::WritePath { creature: PC, offset: 4, value: 0.1f32.to_bits() },
            Call::ComputeStepTolerance { creature: PC },
            Call::ClearAllActions { object: PC, flag: 1 },
            Call::AddAction { object: PC, kind: 5, group: 0xffff, params: vec![Param::float(2.0), Param::float(1.0), Param::float(1.0), Param::Object(MY_AREA_ID), Param::Int(1)] },
            Call::WritePath { creature: PC, offset: 4, value: 0.5f32.to_bits() },
            Call::ComputeStepTolerance { creature: PC },
        ]
    );
    // 0.09 away: the square is under 0.01, no walk; 0.11 away: a walk.
    let mut w = base();
    w.point = vec3([1.09, 1.0, 1.0]);
    run(&mut w, &frame(0x20, &[]));
    assert_eq!(w.calls.len(), 4, "{:?}", w.calls);
    let mut w = base();
    w.point = vec3([1.11, 1.0, 1.0]);
    run(&mut w, &frame(0x20, &[]));
    assert_eq!(w.calls.len(), 6);
    // Not found: only the tolerance writes.
    let mut w = base().with(Ask::Cheat(CheatAsk::SafeLocation { area: AREA, point: here, range: 10.0f32.to_bits(), creature: PC, straight: 1 }), 0);
    run(&mut w, &frame(0x20, &[]));
    assert_eq!(w.calls.len(), 4);
}

#[test]
fn kill_applies_effect_0x13_made_by_the_first_object() {
    let f = frame(7, &[0x11u32.to_le_bytes(), 0x22u32.to_le_bytes()].concat());
    let mut w = debug();
    let h = run(&mut w, &f);
    assert_eq!(h.ret, Some(1));
    assert_eq!(
        calls(&w),
        [c(CheatCall::ApplyEffect {
            to: 0x22,
            effect: effect(0x13, vec![EffectStep::Subtype(0), EffectStep::Creator(0x11), EffectStep::Integer(0, 1), EffectStep::Integer(1, 1)]),
        })]
    );
    // The target is no object: 0.
    let mut w = debug().with(Ask::Exists(0x22), 0);
    assert_eq!(run(&mut w, &f).ret, Some(0));
    let mut w = debug().with(Ask::IsObject(0x22), 0);
    assert_eq!(run(&mut w, &f).ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn the_globals() {
    let mut w = debug();
    assert_eq!(run(&mut w, &frame(9, &bool4(1))).ret, Some(1));
    assert_eq!(
        calls(&w),
        [c(CheatCall::WriteGlobal { address: 0xa7e084, value: 1 }), c(CheatCall::WriteGlobal { address: 0xa0f59c, value: 1 })]
    );
    let mut w = debug();
    assert_eq!(run(&mut w, &frame(0x16, &bool4(1))).ret, Some(1));
    assert_eq!(calls(&w), [c(CheatCall::WriteGlobal { address: 0xa0f5a0, value: 1 })]);
    // Overflow: 0, and the globals are untouched. Bytes left over are not tested.
    for minor in [9, 0x16] {
        let mut w = debug();
        assert_eq!(run(&mut w, &frame(minor, &[1])).ret, Some(0));
        assert!(w.calls.is_empty());
        let mut w = debug();
        assert_eq!(run(&mut w, &frame(minor, &[1, 0, 0, 0, 9])).ret, Some(1));
    }
}

#[test]
fn cast_arguments_follow_the_pushes() {
    // The pushes at, last to first: 0, 0xff, -1, 0, 0, 0, 0, has_location, 0
    // target, x, y, z, 0, 0, 0, 0xff, spell.
    let both = frame(3, &[0x1cu32.to_le_bytes().to_vec(), vec![3], 0x46fu32.to_le_bytes().to_vec(), floats([1.0, 2.0, 3.0])].concat());
    let mut w = debug();
    let h = run(&mut w, &both);
    assert_eq!(h.ret, Some(1));
    assert_eq!(h.read as usize, both.len() - 3);
    let f = |v: f32| v.to_bits();
    assert_eq!(
        calls(&w),
        [
            Call::ActionManager { creature: PC, n: 1 },
            Call::AddCastSpellActions { creature: PC, args: [0x1c, 0xff, 0, 0, 0, f(1.0), f(2.0), f(3.0), 0x46f, 0, 1, 0, 0, 0, 0, u32::MAX, 0xff, 0] },
        ]
    );
    // Nothing optional: the target is OBJECT_INVALID, no location.
    let mut w = debug();
    run(&mut w, &frame(3, &[0x1cu32.to_le_bytes().to_vec(), vec![0]].concat()));
    assert_eq!(
        calls(&w)[1],
        Call::AddCastSpellActions { creature: PC, args: [0x1c, 0xff, 0, 0, 0, 0, 0, 0, INVALID, 0, 0, 0, 0, 0, 0, u32::MAX, 0xff, 0] }
    );
    // A flag whose field is missing: 0, nothing queued.
    let mut w = debug();
    assert_eq!(run(&mut w, &frame(3, &[0x1cu32.to_le_bytes().to_vec(), vec![1]].concat())).ret, Some(0));
    assert!(w.calls.is_empty());
    let mut w = Fake::permissive().with(Ask::PlayerObject(1), NONE).with(Ask::Cheat(CheatAsk::DebugMode), 1);
    assert_eq!(run(&mut w, &frame(3, &[0; 5])).ret, Some(0));
}

#[test]
fn toggle_0xf_flips_the_players_dword() {
    for (before, after) in [(0, 1), (1, 0), (5, 0)] {
        let mut w = debug().with(Ask::PlayerDword(1, 0x20), before);
        assert_eq!(run(&mut w, &frame(0xf, &[])).ret, Some(1));
        assert_eq!(calls(&w), [Call::WritePlayerDword { player: 1, offset: 0x20, value: after }]);
    }
}

#[test]
fn script_runs_on_the_creature() {
    let f = frame(8, &string(b"k_test"));
    let mut w = debug();
    let h = run(&mut w, &f);
    assert_eq!(h.ret, Some(1));
    assert_eq!(calls(&w), [Call::RunScript { script: b"k_test".to_vec(), object: PC, flag: 1 }]);
    // Bytes left over: 0.
    let mut w = debug();
    assert_eq!(run(&mut w, &frame(8, &[string(b"k"), vec![0]].concat())).ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn damage_effect_instant_or_timed() {
    let body = |duration: f32| [0x30u32.to_le_bytes().to_vec(), vec![5, 0], duration.to_le_bytes().to_vec(), 0x31u32.to_le_bytes().to_vec(), vec![9]].concat();
    let ids = |steps: Vec<EffectStep>| c(CheatCall::ApplyEffect { to: 0x30, effect: effect(0x1e, steps) });
    let mut w = debug();
    let f = frame(0xa, &body(0.0));
    let h = run(&mut w, &f);
    assert_eq!(h.ret, Some(1));
    assert_eq!(h.read as usize, f.len() - 3);
    assert_eq!(
        calls(&w),
        [ids(vec![EffectStep::ObjectId(0, 0x31), EffectStep::Integer(0, 5), EffectStep::Integer(1, 9), EffectStep::Subtype(0)])]
    );
    let mut w = debug();
    run(&mut w, &frame(0xa, &body(1.5)));
    assert_eq!(
        calls(&w),
        [ids(vec![EffectStep::ObjectId(0, 0x31), EffectStep::Integer(0, 5), EffectStep::Integer(1, 9), EffectStep::Subtype(1), EffectStep::Duration(1.5f32.to_bits())])]
    );
    // No such object: 0.
    let mut w = debug().with(Ask::Exists(0x30), 0);
    assert_eq!(run(&mut w, &frame(0xa, &body(0.0))).ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn an_unknown_minor_gives_0() {
    for minor in [0, 5, 6, 0x10, 0x11, 0x13, 0x14, 0x17, 0x18, 0x1a, 0x21] {
        let mut w = debug();
        let h = run(&mut w, &frame(minor, &[]));
        assert_eq!(h.ret, Some(0), "{minor:#x}");
        assert!(w.calls.is_empty());
    }
}

/// 0xd: `rand % 3` volleys per creature (the condition draws again each pass), the delay
/// `rand % 0x8fc + 3000`, and the flight time `distance / (ln(distance) * 3 + 2) * 1000`.
#[test]
fn the_smite_draws_in_order() {
    let pos = |o: u32, v: [f32; 3]| (0..3).map(move |i| (Ask::Position(o, i as u8), v[i].to_bits())).collect::<Vec<_>>();
    let mut w = debug()
        .with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA)
        .with(Ask::Cheat(CheatAsk::AreaFirst(AREA)), PC)
        .with(Ask::Cheat(CheatAsk::AreaNext { area: AREA, after: PC }), 0x40)
        .with(Ask::Cheat(CheatAsk::AreaNext { area: AREA, after: 0x40 }), NONE)
        .with(Ask::Cheat(CheatAsk::Orientation(PC, 0)), 1.0f32.to_bits());
    for (q, a) in pos(PC, [0.0; 3]).into_iter().chain(pos(0x40, [3.0, 4.0, 0.0])) {
        w = w.with(q, a);
    }
    // Self is skipped (no draw); creature 0x40: cond 4 % 3 = 1 > 0, delay 100 % 0x8fc + 3000, then cond 3 % 3 = 0.
    w.rands = [4, 100, 3].into();
    let h = run(&mut w, &frame(0xd, &bool4(1)));
    assert_eq!(h.ret, Some(0));
    let mut it = calls(&w).into_iter();
    // The effect on the area: four times the facing plus the position.
    assert_eq!(
        it.next(),
        Some(c(CheatCall::AreaApplyEffect {
            area: AREA,
            effect: effect(0x1e, vec![EffectStep::Subtype(0), EffectStep::Creator(PC), EffectStep::Integer(0, 0x20)]),
            at: vec3([4.0, 0.0, 0.0]),
            facing: vec3([1.0, 0.0, 0.0]),
        }))
    );
    assert_eq!(it.next(), Some(c(CheatCall::Virtual7c { object: PC, argument: 0x2721 })));
    assert_eq!(it.next(), Some(c(CheatCall::Rand)));
    let event = |delay: u32, effect: Effect| c(CheatCall::AddEffectEvent { delay, caller: PC, object: 0x40, kind: 5, effect });
    assert_eq!(it.next(), Some(c(CheatCall::Rand)));
    assert_eq!(it.next(), Some(event(3100, effect(0x1e, vec![EffectStep::Subtype(0), EffectStep::Creator(PC)]))));
    // Distance 5: ln 5 as a float is 1.609438; 5 / (1.609438 * 3 + 2) * 1000 = 732.2.
    let late = 3100 + 732;
    assert_eq!(it.next(), Some(event(late, effect(0x1e, vec![EffectStep::Subtype(0), EffectStep::Creator(PC)]))));
    assert_eq!(it.next(), Some(event(late, effect(0x1e, vec![EffectStep::Subtype(0), EffectStep::Creator(PC), EffectStep::Integer(0, 0x3d)]))));
    let mut steps = vec![EffectStep::Subtype(0), EffectStep::Creator(PC), EffectStep::NumIntegers(0x15), EffectStep::Integer(0, 0x32)];
    steps.extend((1..=12).map(|i| EffectStep::Integer(i, u32::MAX)));
    steps.push(EffectStep::Integer(0x10, 0x3e8));
    assert_eq!(it.next(), Some(event(late, effect(0x26, steps))));
    assert_eq!(it.next(), Some(c(CheatCall::Rand)));
    assert_eq!(it.next(), None);
}

#[test]
fn the_smite_with_an_empty_area_does_nothing() {
    let mut w = debug().with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA).with(Ask::Cheat(CheatAsk::AreaFirst(AREA)), NONE);
    assert_eq!(run(&mut w, &frame(0xd, &bool4(0))).ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn the_nasty_hits_what_stands_in_the_trigger() {
    let mut w = debug()
        .with(Ask::Cheat(CheatAsk::ObjectArea(PC)), AREA)
        .with(Ask::Cheat(CheatAsk::Orientation(PC, 0)), 1.0f32.to_bits())
        .with(Ask::Cheat(CheatAsk::ClientObjectPlayer(PC)), 7)
        .with(Ask::Cheat(CheatAsk::AreaFirst(AREA)), PC)
        .with(Ask::Cheat(CheatAsk::AreaNext { area: AREA, after: PC }), 0x40)
        .with(Ask::Cheat(CheatAsk::AreaNext { area: AREA, after: 0x40 }), 0x41)
        .with(Ask::Cheat(CheatAsk::AreaNext { area: AREA, after: 0x41 }), NONE)
        .with(Ask::Cheat(CheatAsk::InTrigger { trigger: 1, creature: 0x40 }), 1)
        .with(Ask::Cheat(CheatAsk::ClientObjectPlayer(0x40)), 9);
    let h = run(&mut w, &frame(0xb, &bool4(1)));
    assert_eq!(h.ret, Some(0));
    assert_eq!(
        calls(&w),
        [
            c(CheatCall::TriggerNew),
            c(CheatCall::TriggerSquare { trigger: 1, area: AREA, at: vec3([-2.5, 0.0, 0.0]), size: 2.5f32.to_bits() }),
            c(CheatCall::Nasty { player: 7, object: PC }),
            c(CheatCall::ApplyEffect {
                to: 0x40,
                effect: effect(0x26, vec![EffectStep::Subtype(0), EffectStep::NumIntegers(0x15), EffectStep::Integer(0, 0xa), EffectStep::Integer(0x10, 0x3e8), EffectStep::ObjectId(0, PC)]),
            }),
            c(CheatCall::Nasty { player: 9, object: PC }),
            c(CheatCall::Virtual7c { object: PC, argument: 0x2715 }),
            c(CheatCall::TriggerDelete { trigger: 1 }),
        ]
    );
}

fn goon_frame() -> Vec<u8> {
    let mut resref = [0u8; 16];
    resref[..6].copy_from_slice(b"g_item");
    frame(0xe, &[0x77u32.to_le_bytes().to_vec(), vec![3], resref.to_vec()].concat())
}

#[test]
fn the_goon_hides_out_of_sight() {
    let mut resref = [0u8; 16];
    resref[..6].copy_from_slice(b"g_item");
    let mut w = debug()
        .with(Ask::Cheat(CheatAsk::ModuleArea), AREA)
        .with(Ask::Position(PC, 0), 10.0f32.to_bits())
        .with(Ask::Position(PC, 1), 20.0f32.to_bits())
        .with(Ask::Position(PC, 2), 1.0f32.to_bits())
        .with(Ask::Cheat(CheatAsk::NonVisibleLocation { area: AREA, point: vec3([10.0, 35.0, 1.0]), hint: 0, range: 30.0f32.to_bits(), creature: 1 }), 1)
        .with(Ask::Cheat(CheatAsk::Height { area: AREA, point: vec3([5.5, 6.5, 0.0]) }), 2.75f32.to_bits())
        .with(Ask::ResourceExists { resref, kind: 0x7e9 }, 1);
    w.point = vec3([5.5, 6.5, 0.0]);
    let f = goon_frame();
    let h = run(&mut w, &f);
    assert_eq!(h.ret, Some(1));
    assert_eq!(h.read as usize, f.len() - 3);
    let at = vec3([5.5, 6.5, 2.75]);
    assert_eq!(
        calls(&w),
        [
            c(CheatCall::CreatureNew),
            c(CheatCall::GoonFields { creature: 1, word: 3 }),
            c(CheatCall::GoonName { creature: 1, offset: 0x34, text: b"Hostile".to_vec() }),
            c(CheatCall::GoonName { creature: 1, offset: 0x3c, text: b"Nudist".to_vec() }),
            c(CheatCall::EncounterNew { area: AREA }),
            Call::AddAction {
                object: PC,
                kind: 0xe,
                group: 0xffff,
                params: vec![Param::Str(b"Debug target position: (5, 6, 2).".to_vec()), Param::Int(1)],
            },
            c(CheatCall::GoonScript { creature: 1, slot: 0, text: b"b_heart".to_vec() }),
            c(CheatCall::GoonScript { creature: 1, slot: 3, text: b"b_attacked".to_vec() }),
            c(CheatCall::GoonScript { creature: 1, slot: 4, text: b"b_damage".to_vec() }),
            c(CheatCall::GoonScript { creature: 1, slot: 10, text: b"b_death".to_vec() }),
            c(CheatCall::GoonPlace { creature: 1, area: AREA, at }),
            c(CheatCall::GoonItem { resref, area: AREA, at }),
        ]
    );
}

#[test]
fn the_goon_without_a_hiding_place() {
    let mut w = debug().with(Ask::Cheat(CheatAsk::ModuleArea), AREA);
    w.point = vec3([-1.0, -1.0, -1.0]);
    let h = run(&mut w, &goon_frame());
    assert_eq!(h.ret, Some(0));
    assert_eq!(
        calls(&w).last(),
        Some(&Call::AddAction { object: PC, kind: 0xe, group: 0xffff, params: vec![Param::Str(b"No spawn position available.".to_vec()), Param::Int(1)] })
    );
    // Another point: the goon is placed where it stands, the message says so.
    let mut w = debug().with(Ask::Cheat(CheatAsk::ModuleArea), AREA);
    w.point = vec3([2.9, 3.0, 4.0]);
    let h = run(&mut w, &goon_frame());
    assert_eq!(h.ret, Some(1));
    assert!(calls(&w).contains(&Call::AddAction {
        object: PC,
        kind: 0xe,
        group: 0xffff,
        params: vec![Param::Str(b"Debug target position: (2, 3, 0)".to_vec()), Param::Int(1)]
    }));
    // No area in the module: the creature is made and dropped, the handler gives 0.
    let mut w = debug();
    assert_eq!(run(&mut w, &goon_frame()).ret, Some(0));
    assert_eq!(calls(&w).len(), 4);
}

/// Every minor the handler takes is read whole from the layout its code reads.
#[test]
fn every_minor_reads_its_frame_whole() {
    let frames = vec![
        frame(0x15, &bool4(1)),
        frame(1, &[string(b"x"), floats([1.0; 3])].concat()),
        frame(0x19, &[1]),
        frame(7, &[0; 8]),
        frame(9, &bool4(0)),
        frame(0x16, &bool4(0)),
        frame(3, &[0x1cu32.to_le_bytes().to_vec(), vec![3], vec![0; 16]].concat()),
        frame(8, &string(b"s")),
        frame(0xa, &[vec![0; 4], vec![0; 2], vec![0; 4], vec![0; 4], vec![0]].concat()),
        goon_frame(),
        frame(0xb, &bool4(0)),
        frame(0xd, &bool4(0)),
    ];
    for f in frames {
        let mut w = debug().with(Ask::Cheat(CheatAsk::PlayerAdmin(1)), 1).with(Ask::Cheat(CheatAsk::AreaFirst(0)), NONE);
        let h = run(&mut w, &f);
        assert_eq!(h.read as usize, f.len() - 3, "minor {:#x}: {:?}", f[2], h.reads);
    }
}
