//! The server's side of the render client's link (plan 3's rc-sim-link
//! sections 3 and 5): player 0's per-player update and the module change's messages, as the engine
//! does them, over a loaded save.
//!
//! - : a player in state 2 is updated when 200,000
//! us have passed since its last update (0x30d40, `cmp`), and told by 5/2
//! when it controls a new object that is in an area; nothing at all without
//! `Runner::enable_client_updates`.
//! - SendMessageToPlayer writes into the peer's ring; the client's
//! ProcessReceivedFrames hands the frames on, in order, only when it runs.

use std::path::PathBuf;

use tsl_net::ids::OBJECT_INVALID;
use tsl_nwscript::vm::Value;
use tsl_session::owner::{Call, RecordingOwner};
use tsl_sim::client_link::Link;
use tsl_sim::client_update::{self, SimLuo};
use tsl_sim::script::{Answer, Lenient, Observer, RunInfo, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

const FRAME_US: u64 = 33_333;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// 101PER's test save with its load run (None without the install or the save).
fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 101PER test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

/// The frames the client's pump hands on.
fn pump(r: &mut Runner) -> Vec<Vec<u8>> {
    let mut owner = RecordingOwner::default();
    r.client_state_mut().unwrap().link.pump_client(&mut owner);
    owner
        .calls
        .into_iter()
        .map(|c| match c {
            Call::HandleMessage { frame, flags: 0, .. } => frame,
            other => panic!("the client's pump made {other:?}"),
        })
        .collect()
}

/// 5/2 with `object` as WriteOBJECTIDServer writes it (bit 31 set; OBJECT_INVALID as it is).
fn obj_control(object: u32) -> Vec<u8> {
    let wire = if object == OBJECT_INVALID { object } else { object | 0x8000_0000 };
    let mut f = vec![b'P', 5, 2];
    f.extend_from_slice(&wire.to_le_bytes());
    f
}

/// Every script run and engine call, in order, answered as `Lenient` answers.
struct Trace {
    lenient: Lenient,
    seen: Vec<String>,
}

impl Observer for Trace {
    fn run_started(&mut self, run: &RunInfo) {
        self.seen.push(format!("run {} on {:#x} at {}", run.script, run.self_object, run.start));
    }
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        self.seen.push(format!("call {routine} {name} {args:?}"));
        self.lenient.call(routine, name, args, ours)
    }
}

/// Where every creature of the area stands, by id.
fn positions(r: &Runner) -> Vec<(u32, [u32; 3])> {
    let a = r.server.area.as_ref().unwrap();
    let mut v: Vec<(u32, [u32; 3])> =
        a.objects.keys().filter_map(|id| a.creature(*id).map(|c| (id.0, c.data.object.position().map(f32::to_bits)))).collect();
    v.sort_unstable();
    v
}

/// (a) Off, no client exists and nothing is sent; on, the simulation itself runs the same: the
/// same scripts and engine calls in the same order, the creatures in the same places, the same
/// clock, over three seconds of 101PER.
#[test]
fn off_nothing_changes_and_on_the_simulation_runs_the_same() {
    let Some((mut off, lenient)) = runner() else { return };
    let Some((mut on, lenient_on)) = runner() else { return };
    on.enable_client_updates();
    let mut a = Trace { lenient, seen: Vec::new() };
    let mut b = Trace { lenient: lenient_on, seen: Vec::new() };
    for _ in 0..90 {
        off.frame(FRAME_US, &mut a);
        on.frame(FRAME_US, &mut b);
    }
    assert!(off.client_state().is_none() && client_update::take_log(&mut off).is_empty());
    assert!(!a.seen.is_empty(), "101PER runs scripts in its first seconds");
    assert_eq!(a.seen.len(), b.seen.len());
    assert!(a.seen == b.seen, "the first difference: {:?}", a.seen.iter().zip(&b.seen).find(|(x, y)| x != y));
    assert_eq!(positions(&off), positions(&on));
    assert_eq!(off.server.clock, on.server.clock);
    assert_eq!(off.server.rand_seed, on.server.rand_seed);
    // The client was told it controls the player's creature.
    let c = on.client_state().unwrap();
    assert!(c.tally.updates > 0 && c.tally.obj_control == 1, "{}", c.tally.line());
}

/// (b) The 200 ms period: an update, then one 150 ms later is skipped and one 200 ms after the
/// first is made; 5/2 goes once for the creature the
/// player controls, and once again when control moves to another creature in the area, after
/// that update's 5/1.
#[test]
fn the_update_period_and_control() {
    let Some((mut r, _)) = runner() else { return };
    r.enable_client_updates();
    let pc = *r.server.party.creatures.first().unwrap();
    let t0 = r.client_state().unwrap().real_us;
    // The timer is given: the high-resolution timer (real time, which a pause does not
    // stop), counted from the world clock's snapshot when client updates came on, from TIMER_BASE.
    assert_eq!(t0, r.server.clock.snapshot);
    let base = client_update::TIMER_BASE;
    client_update::update_client_game_objects(&mut r, 0);
    let c = r.client_state().unwrap();
    assert_eq!((c.tally.updates, c.tally.obj_control), (1, 1));
    assert_eq!((c.player.update.last, c.player.update.controls, c.player.update.state), (base + t0, pc, 2));
    // 150 ms on: too soon, nothing.
    r.client_state_mut().unwrap().real_us = t0 + 150_000;
    client_update::update_client_game_objects(&mut r, 0);
    assert_eq!(r.client_state().unwrap().tally.updates, 1);
    // 200 ms after the first: updated; the control unchanged, so no 5/2.
    r.client_state_mut().unwrap().real_us = t0 + 200_000;
    client_update::update_client_game_objects(&mut r, 0);
    let c = r.client_state().unwrap();
    assert_eq!((c.tally.updates, c.tally.obj_control, c.player.update.last), (2, 1, base + t0 + 200_000));
    // Forced: updated at once whatever the time.
    client_update::update_client_game_objects(&mut r, 1);
    assert_eq!(r.client_state().unwrap().tally.updates, 3);
    // Control moves to another creature of the area (CSWParty::SetLeader's SetGameObject).
    let other = r
        .server
        .area
        .as_ref()
        .unwrap()
        .objects
        .keys()
        .map(|id| id.0)
        .filter(|&id| id != pc && r.server.area.as_ref().unwrap().creature(ObjectId(id)).is_some())
        .min()
        .expect("101PER has another creature");
    r.server.party.controlled = Some(other);
    r.client_state_mut().unwrap().real_us = t0 + 400_000;
    client_update::update_client_game_objects(&mut r, 0);
    let c = r.client_state().unwrap();
    assert_eq!((c.tally.updates, c.tally.obj_control, c.player.update.controls), (4, 2, other));
    // The client gets the two 5/2 frames, in order (the 5/1 frames are rc-sim-visit's).
    let frames: Vec<Vec<u8>> = pump(&mut r).into_iter().filter(|f| f[1] == 5 && f[2] == 2).collect();
    assert_eq!(frames, [obj_control(pc), obj_control(other)]);
    // A creature with no area loses the control (OBJECT_INVALID told), at once.
    r.server.party.controlled = Some(0x7eee_eeee);
    r.client_state_mut().unwrap().real_us = t0 + 450_000;
    client_update::update_client_game_objects(&mut r, 0);
    let c = r.client_state().unwrap();
    assert_eq!((c.tally.updates, c.player.update.controls, c.player.update.last), (4, OBJECT_INVALID, base + t0 + 450_000));
    assert_eq!(pump(&mut r), [obj_control(OBJECT_INVALID)]);
    let log = client_update::take_log(&mut r);
    eprintln!("{}", log.join("\n"));
    assert_eq!(log.iter().filter(|l| l.contains("5/2 ObjControl")).count(), 3);
}

/// (c) Leaving 101PER: 3/8, then 5/2
/// OBJECT_INVALID, in that order; the player has no LUO, state 0, 0, controls nothing; each
/// of the five objects ClearPlayerOnDestroyGame renews renewed once; the flags gone with
/// the object array.
#[test]
fn leaving_a_module_dumps_and_clears_the_player() {
    let Some((mut r, mut lenient)) = runner() else { return };
    r.enable_client_updates();
    r.frame(FRAME_US, &mut lenient);
    assert_eq!(pump(&mut r).iter().filter(|f| f[1] == 5 && f[2] == 2).count(), 1);
    {
        let c = r.client_state_mut().unwrap();
        c.player.luos = vec![SimLuo::default(); 3];
        c.player.update.field_7c = 1;
        c.flags_360.insert(0x22, 1);
    }
    let party = r.server.party.creatures.clone();
    tsl_sim::lifecycle::leave_module(&mut r.server, &party);
    assert_eq!(pump(&mut r), [vec![b'P', 3, 8], obj_control(OBJECT_INVALID)]);
    let c = r.client_state().unwrap();
    let p = &c.player;
    assert!(p.luos.is_empty());
    assert_eq!((p.update.state, p.update.field_7c, p.update.controls), (0, 0, OBJECT_INVALID));
    assert_eq!([p.puo_10, p.sheet_50, p.object_58, p.object_4c, p.store_54].map(|s| s.renewed), [1; 5]);
    assert!(c.flags_360.is_empty());
    assert_eq!((c.tally.dumps, c.tally.clears, c.tally.luos_destroyed), (1, 1, 3));
    let log = client_update::take_log(&mut r);
    eprintln!("{}", log.join("\n"));
    let at = |text: &str| log.iter().position(|l| l.contains(text)).unwrap_or_else(|| panic!("no {text:?} in {log:#?}"));
    assert!(at("3/8 DumpPlayer") < at("ClearPlayerOnDestroyGame") && at("ClearPlayerOnDestroyGame") < at("5/2 ObjControl 0x7f000000"));
}

/// A whole module change (`enter_module_without_save`, as a script's StartNewModule ends): the
/// client state goes along, the 3/8 and 5/2 OBJECT_INVALID are sent, the player arrives in state
/// 2, and the next update tells it the new module's creature (the ids start again, so the same
/// id may come back).
#[test]
fn the_client_goes_along_to_the_next_module() {
    let Some((mut r, mut lenient)) = runner() else { return };
    r.enable_client_updates();
    r.frame(FRAME_US, &mut lenient);
    pump(&mut r);
    r.server.enter_module_without_save("102per", None).expect("102PER loads");
    let c = r.client_state().expect("the client went along");
    assert_eq!((c.player.update.state, c.player.update.controls, c.tally.arrivals), (2, OBJECT_INVALID, 1));
    assert_eq!(pump(&mut r), [vec![b'P', 3, 8], obj_control(OBJECT_INVALID)]);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    // The clock came along, and so did the last update's time: the next update is 200 ms after it.
    for _ in 0..7 {
        r.frame(FRAME_US, &mut lenient);
    }
    let pc = r.server.party.controlled_creature();
    assert_eq!(r.client_state().unwrap().player.update.controls, pc);
    assert_eq!(pump(&mut r).into_iter().filter(|f| f[1] == 5 && f[2] == 2).collect::<Vec<_>>(), [obj_control(pc)]);
    eprintln!("{}", client_update::take_log(&mut r).join("\n"));
}

/// (d) A frame the server sends waits in the client's ring until the client's pump, and the pump
/// hands the frames on in the order they were sent; the server's pump hands on nothing (the
/// client sends no reply until waves 4 and 5).
#[test]
fn frames_arrive_at_the_pump_in_order() {
    let Some((mut r, mut lenient)) = runner() else { return };
    r.enable_client_updates();
    r.client_state_mut().unwrap().link = Link::with_checks(true, None);
    r.frame(FRAME_US, &mut lenient);
    {
        let c = r.client_state_mut().unwrap();
        // : the 5/1 (rc-sim-visit's), then the 5/2.
        assert_eq!((c.link.stats.sent, c.link.stats.to_client), (2, 0), "the 5/1 and the 5/2 are in the ring, not handed on");
        assert!(c.link.send(&[b'P', 3, 8]));
        assert!(c.link.send(&tsl_net::small::object_control(0x44)));
    }
    let frames = pump(&mut r);
    let pc = r.server.party.controlled_creature();
    assert_eq!(frames[0][..3], [b'P', 5, 1]);
    assert_eq!(frames[1..], [obj_control(pc), vec![b'P', 3, 8], obj_control(0x44)]);
    assert!(pump(&mut r).is_empty(), "each frame is handed on once");
    r.frame(FRAME_US, &mut lenient);
    let c = r.client_state().unwrap();
    assert_eq!((c.link.stats.to_server, c.tally.replies.len()), (0, 0));
    let check = c.link.check.as_ref().unwrap();
    assert_eq!((check.frames, check.mismatched, check.not_decodable), (4, 0, 0), "{}", check.line());
}

/// TSL_CLIENT_FRAMES's sidecar opens with tsl-net's framelog reader, frame for frame what the link
/// carried (written to a temporary folder).
#[test]
fn the_sidecar_reads_back() {
    let dir = std::env::temp_dir().join(format!("tsl-client-frames-{}", std::process::id()));
    let mut l = Link::with_checks(false, Some(&dir));
    l.set_time(5_000_000);
    assert!(l.send(&tsl_net::small::object_control(0x10)));
    l.set_time(5_250_000);
    assert!(l.send(&[b'P', 3, 8]));
    let path = l.frames.as_ref().unwrap().path.clone();
    drop(l);
    let bytes = std::fs::read(&path).unwrap();
    let loaded = tsl_net::framelog::Loaded::from_bytes(&bytes).unwrap();
    assert!(!loaded.truncated);
    let got: Vec<(u32, u8, Vec<u8>)> = loaded.frames.iter().map(|f| (f.t_ms, f.kind, f.bytes.clone())).collect();
    assert_eq!(got, [(0, 2, obj_control(0x10)), (250, 2, vec![b'P', 3, 8])]);
    assert_eq!(loaded.frames[0].major_minor(), Some((5, Some(2))));
    let _ = std::fs::remove_dir_all(&dir);
}
