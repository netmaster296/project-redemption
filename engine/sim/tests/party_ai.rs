//! What the creature AI does when it counts a guest's character (`coop_party_ai`
//! "The AI counts a guest"), on the real k_ai_master (needs the install and the 231TEL test save
//! skipped without them).
//!
//! In co-op the host's client party no longer holds a guest's creature, so GetPartyMemberByIndex
//! never names it for the AI scripts. The DLL's `coop_party_ai` answers those scans past the
//! host's own members with the guests' characters. The simulation has one list for that answer
//! the client party's slots: with the guest's character left out of it, the AI sees what the
//! unmodded host sees; with it in, what `coop_party_ai = on` shows the AI scripts.
//!
//! The guest's character here is the party's other companion, hurt, its AI off (local boolean 87)
//! as coop_orders.rs leaves a guest's. The companion that stays the host's fights a cannok that
//! attacks the player, round after round, on its own k_hen_* scripts and k_ai_master.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_nwscript::commands::globals::Kind;
use tsl_nwscript::commands::locals;
use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Lenient, Observer, RunInfo, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// SW_FLAG_AI_OFF.
const AI_OFF: i32 = 87;

/// Lenient, and a record of what the AI's scripts asked of the party and did with it.
struct Tracer {
    inner: Lenient,
    /// The script running now, innermost last.
    running: Vec<(String, u32)>,
    /// GetPartyMemberByIndex answers: (index, answer) -> times.
    reads: BTreeMap<(i32, u32), u64>,
    /// The talents and attacks the scripts queued: (routine, caster, target) -> times.
    actions: BTreeMap<(String, u32, u32), u64>,
}

impl Observer for Tracer {
    fn run_started(&mut self, run: &RunInfo) {
        self.running.push((run.script.clone(), run.self_object));
    }
    fn run_ended(&mut self, _run: &RunInfo, _result: &Result<(), tsl_nwscript::vm::VmError>) {
        self.running.pop();
    }
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        let me = self.running.last().map_or(0, |r| r.1);
        let answer = self.inner.call(routine, name, args, ours);
        match (name, args.first(), &answer) {
            ("GetPartyMemberByIndex", Some(Value::Int(i)), Answer::Push(v)) => {
                if let [Value::Object(id)] = v.as_slice() {
                    *self.reads.entry((*i, *id)).or_default() += 1;
                }
            }
            ("ActionUseTalentOnObject" | "ActionAttack", _, _) => {
                let target = args.iter().find_map(|a| if let Value::Object(o) = a { Some(*o) } else { None }).unwrap_or(0);
                *self.actions.entry((name.to_string(), me, target)).or_default() += 1;
            }
            _ => {}
        }
        answer
    }
}

struct Scene {
    r: Runner,
    tracer: Tracer,
    pc: u32,
    /// The companion that stays the host's, and the guest's character.
    companion: u32,
    guest: u32,
    foe: u32,
}

/// The 231TEL save with a cannok attacking the player; the guest's character is Atton (the
/// party's first companion), its AI off and its hit points at `hurt` per cent; Mira stays the
/// host's companion. `in_client_party`: whether the client party holds the guest's character
/// (what the AI's scans can reach). None without the install or the save.
fn scene(hurt: i64, in_client_party: bool) -> Option<Scene> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("231TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 231TEL save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let inner = Lenient::new(&r.scripts.defs);
    let mut tracer = Tracer { inner, running: Vec::new(), reads: BTreeMap::new(), actions: BTreeMap::new() };
    r.queue_load_events();
    r.run_due_events(&mut tracer);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    tracer.reads.clear();
    tracer.actions.clear();
    let party = r.server.party.creatures.clone();
    assert!(party.len() >= 3, "the save's party: {party:x?}");
    let (pc, guest, companion) = (party[0], party[1], party[2]);
    assert!(locals::set(&mut r.server.state_mut(guest).locals, AI_OFF, 1, Kind::Boolean));
    if !in_client_party {
        r.server.party.client_slots.retain(|&c| c != guest);
    }
    let area = r.server.area.as_mut().unwrap();
    let foe = area.list.iter().find(|id| area.creature(**id).is_some_and(|c| c.data.object.tag.eq_ignore_ascii_case(b"cannok"))).expect("a cannok").0;
    let at = area.creature(ObjectId(pc)).unwrap().data.object.position.map(f32::from_bits);
    if let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(foe)) {
        c.data.object.current_hp = 5000;
    }
    if let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(guest)) {
        c.data.object.current_hp = (c.data.object.max_hp as i64 * hurt / 100).max(1) as u32;
    }
    r.set_position(foe, [at[0] + 1.2, at[1], at[2]]);
    assert_eq!(r.action_call(foe, "ActionAttack", &[Value::Object(pc), Value::Int(0)], None), tsl_sim::actions::Called::Done);
    Some(Scene { r, tracer, pc, companion, guest, foe })
}

fn hp(r: &Runner, id: u32) -> i32 {
    r.creature_of(id).map_or(0, |c| c.data.object.current_hp as i32)
}

/// 30 s at 30 frames a second; the guest's hit points at the start, after, and the highest.
fn fight(s: &mut Scene) -> (i32, i32, i32) {
    let start = hp(&s.r, s.guest);
    let mut high = start;
    for _ in 0..900 {
        s.r.frame(33_333, &mut s.tracer);
        high = high.max(hp(&s.r, s.guest));
    }
    (start, hp(&s.r, s.guest), high)
}

/// What the AI's scans read while the companion fights: the guest's character handed to the
/// real k_ai_master when the client party holds it, and only OBJECT_INVALID in its place when it
/// does not. The fight itself goes on either way: the companion keeps attacking the cannok, and
/// nothing is ever queued on the guest's character by the AI (its own is off, and a companion's
/// AI only heals, buffs or protects).
#[test]
fn the_ais_scans_reach_the_guest_only_when_the_client_party_holds_it() {
    let Some(mut counted) = scene(15, true) else { return };
    let Some(mut left_out) = scene(15, false) else { return };
    let (c_start, c_end, _) = fight(&mut counted);
    let (l_start, l_end, _) = fight(&mut left_out);
    let reads_of = |s: &Scene, who: u32| -> u64 { s.tracer.reads.iter().filter(|((_, id), _)| *id == who).map(|(_, n)| n).sum() };
    let attacks_by = |s: &Scene, who: u32| -> u64 { s.tracer.actions.iter().filter(|((name, me, _), _)| name == "ActionAttack" && *me == who).map(|(_, n)| n).sum() };
    eprintln!(
        "companion {:#x}, guest {:#x}, player {:#x}: reads of the guest: {} when counted, {} when left out; the companion's attacks {} and {}; the guest's hit points {c_start} -> {c_end} and {l_start} -> {l_end}",
        counted.companion,
        counted.guest,
        counted.pc,
        reads_of(&counted, counted.guest),
        reads_of(&left_out, left_out.guest),
        attacks_by(&counted, counted.companion),
        attacks_by(&left_out, left_out.companion)
    );
    // One scan of the three members per round: eleven rounds in 30 s, none without the guest.
    assert!(reads_of(&counted, counted.guest) >= 5, "the AI never read the guest's character: {:x?}", counted.tracer.reads);
    assert_eq!(reads_of(&left_out, left_out.guest), 0, "left out, the AI is never handed the guest's character");
    // The same fight otherwise.
    for s in [&counted, &left_out] {
        assert!(attacks_by(s, s.companion) >= 3, "the companion fights on: {:x?}", s.tracer.actions);
        assert_eq!(attacks_by(s, s.guest), 0, "a guest's character with its AI off is not commanded by the AI: {:x?}", s.tracer.actions);
        let _ = s.foe;
    }
}
