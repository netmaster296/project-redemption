//! Verification by replay: a recorded script session (legacy-hook's scriptlogs) run again in
//! the simulation. The save the session loaded is loaded here; then each script run the game
//! recorded runs here, in the recorded order, for the same object, with every engine call
//! answered by the simulation and compared with the game's recorded result. A run the
//! simulation has queued itself (a signal, a stored action) is delivered from its queue, so
//! what the event sets up (the user-defined event number, the entering object) is the
//! simulation's own; anything else runs directly.
//!
//! When an answer differs, the recorded one goes to the script so it carries on along the
//! game's path, and the run's first divergence is kept; when the script calls a different
//! routine than the game did, the run stops there. Routines the simulation doesn't model are
//! answered from the recording and counted. Random and the dice can't match: the game's rand
//! seed is shared with everything else the game rolls; they're counted apart.
//!
//! A session that warps between modules (the save factory's tour) is replayed module by
//! module: each module's segment starts at its first run (its module scripts, or a new player
//! character id), where the simulation enters that module too.
//!
//! With movement on (`replay_with`), time passes between the runs and the creatures' action
//! queues run (`run`): they walk, and what their walks post (a trigger's OnEnter, a
//! creature's OnBlocked) is queued for the recording's runs to find. A recording with the
//! world time on its runs (`R` lines since ac418f4) runs on it: before each top-level run the
//! clock moves (ticking) to the run's recorded time (`Pace`). An older recording has no clock:
//! a module's time is taken from its creatures' heartbeats (the most any one creature had, at
//! 3.6 s each, CSWSCreature's 3000 ms plus an average 600 of its rand part), spread evenly
//! over its runs. The scripts actions run (ActionDoCommand's situations, a door's
//! OnOpen) wait for the recording; a recorded stored action that one of the object's
//! ActionDoCommand nodes holds is taken from its queue (`Report::from_actions`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use tsl_nwscript::builtins::args_from_slots;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::ncs::CODE_START;
use tsl_nwscript::nss::Definitions;
use tsl_nwscript::scriptlog::{self, Call, Event as Logged, Run};
use tsl_nwscript::vm::{StoredAction, Value, VmError};

use crate::events::{Data, Situation};
use crate::script::{Answer, Observer, RunInfo, Runner};
use crate::server::Server;

/// A stop that isn't the game's: the script called something else than the recording.
const DIVERGED: i32 = i32::MIN + 1;

/// Routines whose answers come from rand (the game's seed is unknown here).
const RAND: [&str; 10] = ["Random", "d2", "d3", "d4", "d6", "d8", "d10", "d12", "d20", "d100"];

/// One script's results.
#[derive(Clone, Debug, Default)]
pub struct ScriptReport {
    pub runs: u64,
    /// Runs whose every compared call matched.
    pub matched: u64,
    pub first_divergence: Option<String>,
}

/// One routine's results.
#[derive(Clone, Debug, Default)]
pub struct RoutineReport {
    pub same: u64,
    pub different: u64,
    pub not_modelled: u64,
    pub examples: Vec<String>,
    /// Why the simulation didn't answer, with counts.
    pub reasons: BTreeMap<&'static str, u64>,
}

/// The replay's numbers.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub runs: u64,
    /// Runs delivered from the simulation's own queue.
    pub from_queue: u64,
    /// Stored actions resumed from the recording's stack (the simulation hadn't queued them).
    pub from_recorded_stack: u64,
    /// With movement: stored actions an ActionDoCommand node of the object held, at its queue's
    /// head (`from_actions`) or further back (`from_actions_behind`: the game got there first).
    pub from_actions: u64,
    pub from_actions_behind: u64,
    /// With movement: how moves to a point ended (`walk::Stop`), and the game time replayed.
    pub move_stops: BTreeMap<String, u64>,
    pub game_ms: u64,
    /// Runs whose script the module's resources don't have, or have different code for.
    pub missing: u64,
    pub different_code: u64,
    pub runs_matched: u64,
    pub runs_diverged: u64,
    pub calls: u64,
    pub calls_same: u64,
    pub calls_different: u64,
    pub calls_not_modelled: u64,
    pub calls_rand: u64,
    /// Of those, the ones the simulation's own draw answered as the game did (its seed the
    /// game's: `seed`).
    pub calls_rand_same: u64,
    /// Calls the recording had after the script had stopped or gone another way.
    pub calls_unreached: u64,
    pub scripts: BTreeMap<String, ScriptReport>,
    pub routines: BTreeMap<String, RoutineReport>,
    /// Modules replayed: (name, first seq, runs).
    pub segments: Vec<(String, u64, u64)>,
    /// The loads' runs alone: from each module's start to its leader change (k_hen_leadchng,
    /// which ends a load): runs, matched, and calls same / different / not modelled.
    pub load_runs: u64,
    pub load_matched: u64,
    pub load_same: u64,
    pub load_different: u64,
    pub load_not_modelled: u64,
    /// The creatures the runtime spawned itself (the arena's `S` lines), made here before the run
    /// they were recorded in: how many, how many got the game's id, and the first that didn't.
    pub spawns: u64,
    pub spawns_same_id: u64,
    pub spawn_differences: Vec<String>,
    /// The attacks the game resolved (the `A` lines) and how the simulation's rounds took them
    /// (fight.rs), with how many were still waiting at the end.
    pub attacks: crate::fight::FightStats,
    pub attacks_left: u64,
    /// Top-level runs that draw rand with enough recorded answers to tell its seed (`seed`),
    /// and how many of them it was found for.
    pub seed_runs: u64,
    pub seed_found: u64,
}

impl Report {
    pub fn print(&self, out: &mut dyn std::fmt::Write) -> std::fmt::Result {
        writeln!(out, "{} runs ({} from the simulation's queue, {} stored actions from the recorded stack, {} scripts missing, {} with other code)", self.runs, self.from_queue, self.from_recorded_stack, self.missing, self.different_code)?;
        if self.game_ms > 0 {
            writeln!(
                out,
                "  movement: {} s of game time; {} stored actions from ActionDoCommand nodes at the head, {} from further back; moves ended {:?}",
                self.game_ms / 1000,
                self.from_actions,
                self.from_actions_behind,
                self.move_stops
            )?;
        }
        writeln!(out, "  {} runs matched every call, {} diverged", self.runs_matched, self.runs_diverged)?;
        writeln!(
            out,
            "{} engine calls: {} same, {} different, {} not modelled (answered from the recording), {} rand-dependent ({} drawn as the game did), {} not reached",
            self.calls, self.calls_same, self.calls_different, self.calls_not_modelled, self.calls_rand, self.calls_rand_same, self.calls_unreached
        )?;
        writeln!(
            out,
            "loads (each module's runs up to its leader change): {} runs, {} matched; calls {} same, {} different, {} not modelled",
            self.load_runs, self.load_matched, self.load_same, self.load_different, self.load_not_modelled
        )?;
        if self.spawns > 0 {
            writeln!(out, "creatures the DLL spawned (the arena): {}, {} with the game's id{}", self.spawns, self.spawns_same_id, if self.spawn_differences.is_empty() { String::new() } else { format!("; {}", self.spawn_differences.join("; ")) })?;
        }
        if self.attacks.recorded > 0 {
            let a = &self.attacks;
            writeln!(
                out,
                "attacks the game resolved: {} ({} by the cast path, left); {} replayed with the game's dice ({} with the game's rand() use after, {} on the game's target where the action had another), {} dropped (not reached in {} s), {} still waiting",
                a.recorded,
                a.cast_path,
                a.replayed,
                a.same_rand,
                a.retargeted,
                a.dropped,
                crate::fight::STALE_MS / 1000,
                self.attacks_left
            )?;
            for e in &a.examples {
                writeln!(out, "      {e}")?;
            }
        }
        if self.seed_runs > 0 {
            writeln!(out, "rand()'s seed at a run's start found for {} of the {} runs whose draws tell it", self.seed_found, self.seed_runs)?;
        }
        for (module, seq, runs) in &self.segments {
            writeln!(out, "  module {module}: from run {seq}, {runs} runs")?;
        }
        Ok(())
    }

    /// Per script: runs, matched, first divergence.
    pub fn print_scripts(&self, out: &mut dyn std::fmt::Write) -> std::fmt::Result {
        for (name, s) in &self.scripts {
            write!(out, "  {name:<20} {:>5} runs {:>5} matched", s.runs, s.matched)?;
            if let Some(d) = &s.first_divergence {
                write!(out, "  first: {d}")?;
            }
            writeln!(out)?;
        }
        Ok(())
    }

    /// Per routine: same / different / not modelled.
    pub fn print_routines(&self, out: &mut dyn std::fmt::Write) -> std::fmt::Result {
        for (name, r) in &self.routines {
            write!(out, "  {name:<28} {:>6} same {:>5} different {:>5} not modelled", r.same, r.different, r.not_modelled)?;
            if !r.reasons.is_empty() {
                write!(out, " ({})", r.reasons.iter().map(|(w, n)| format!("{w}: {n}")).collect::<Vec<_>>().join(", "))?;
            }
            writeln!(out)?;
            for e in &r.examples {
                writeln!(out, "      {e}")?;
            }
        }
        Ok(())
    }
}

/// Where the replay is in a recorded run.
struct Cursor<'a> {
    run: Option<&'a Run>,
    next: usize,
    /// The script called something else than the game: the rest isn't compared.
    gone: bool,
    divergence: Option<String>,
}

/// The observer comparing the simulation's calls with a recorded run.
pub struct Replay<'a> {
    defs: &'a Definitions,
    stack: Vec<Cursor<'a>>,
    top: Option<&'a Run>,
    /// The game's rand seed where it was last known, in the recording's order (an attack's
    /// seed after it, or where a run's draws left it): the seed search starts there.
    game_seed: Option<u32>,
    /// Within a load (counted apart).
    in_load: bool,
    pub report: Report,
}

impl<'a> Replay<'a> {
    pub fn new(defs: &'a Definitions) -> Replay<'a> {
        Replay { defs, stack: Vec::new(), top: None, game_seed: None, in_load: false, report: Report::default() }
    }

    fn name(&self, routine: u16) -> &str {
        self.defs.functions.get(routine as usize).map_or("?", |f| f.name.as_str())
    }

    fn diverge(&mut self, why: String) {
        if let Some(c) = self.stack.last_mut()
            && c.divergence.is_none()
        {
            c.divergence = Some(why);
        }
    }

    /// The recorded call the simulation's call should be (nested runs the simulation didn't
    /// start are passed over).
    fn next_call(&mut self) -> Option<&'a Call> {
        let c = self.stack.last_mut()?;
        let run = c.run?;
        while let Some(e) = run.events.get(c.next) {
            c.next += 1;
            match e {
                Logged::Call(call) => return Some(call),
                Logged::Run(_) => {}
            }
        }
        None
    }

    /// The talent the recording's next call (to `routine`) returned, as (type, id), from the
    /// run's later GetTypeFromTalent / GetIdFromTalent on that value (until a call returns a
    /// new structure at its address). None when the recording never asks.
    fn talent_of_next_call(&self, routine: u16) -> Option<(Option<i32>, Option<i32>)> {
        let c = self.stack.last()?;
        if c.gone {
            return None;
        }
        let run = c.run?;
        let mut calls = run.events[c.next.min(run.events.len())..].iter().filter_map(|e| match e {
            Logged::Call(call) => Some(call),
            Logged::Run(_) => None,
        });
        let first = calls.next()?;
        if first.routine != routine {
            return None;
        }
        let Some(&Value::Engine(kind, handle)) = first.returns.first() else { return None };
        let (mut talent_type, mut id) = (None, None);
        for call in calls {
            let on_it = call.args.first() == Some(&Value::Engine(kind, handle));
            match self.name(call.routine) {
                "GetIdFromTalent" if on_it => id = call.returns.first().and_then(|v| if let Value::Int(i) = v { Some(*i) } else { None }),
                "GetTypeFromTalent" if on_it => talent_type = call.returns.first().and_then(|v| if let Value::Int(i) = v { Some(*i) } else { None }),
                _ if call.returns.contains(&Value::Engine(kind, handle)) => break,
                _ => {}
            }
            if id.is_some() && talent_type.is_some() {
                break;
            }
        }
        (id.is_some() || talent_type.is_some()).then_some((talent_type, id))
    }

    fn routine(&mut self, name: &str) -> &mut RoutineReport {
        self.report.routines.entry(name.to_string()).or_default()
    }
}

impl Observer for Replay<'_> {
    fn run_started(&mut self, _run: &RunInfo) {
        let run = if self.stack.is_empty() {
            self.top
        } else {
            // A nested run: the parent's next event should be the recorded one.
            let parent = self.stack.last_mut().unwrap();
            match parent.run.and_then(|r| r.events.get(parent.next)) {
                Some(Logged::Run(r)) => {
                    parent.next += 1;
                    Some(r)
                }
                _ => None,
            }
        };
        if run.is_none() && !self.stack.is_empty() {
            self.diverge("ran a script the game didn't run here".to_string());
        }
        self.stack.push(Cursor { run, next: 0, gone: run.is_none(), divergence: None });
    }

    fn run_ended(&mut self, _run: &RunInfo, result: &Result<(), VmError>) {
        let Some(mut c) = self.stack.pop() else { return };
        if let Some(run) = c.run {
            let left = run.events[c.next.min(run.events.len())..].iter().filter(|e| matches!(e, Logged::Call(_))).count();
            if left > 0 {
                self.report.calls_unreached += left as u64;
                if c.divergence.is_none() && !c.gone {
                    c.divergence = Some(format!("ended ({result:?}) where the game made {left} more calls"));
                }
            }
        }
        if let Some(d) = c.divergence {
            match self.stack.last_mut() {
                // A nested run's divergence is its parent's too.
                Some(parent) if parent.divergence.is_none() => parent.divergence = Some(format!("in {}: {d}", _run.script)),
                Some(_) => {}
                None => {
                    self.report.runs_diverged += 1;
                    let seq = self.top.map_or(0, |r| r.seq);
                    let s = self.report.scripts.entry(_run.script.clone()).or_default();
                    s.runs += 1;
                    if s.first_divergence.is_none() {
                        s.first_divergence = Some(format!("run {seq} for {:#x}: {d}", _run.self_object));
                    }
                }
            }
        } else if self.stack.is_empty() {
            self.report.runs_matched += 1;
            if self.in_load {
                self.report.load_matched += 1;
            }
            let s = self.report.scripts.entry(_run.script.clone()).or_default();
            s.runs += 1;
            s.matched += 1;
        }
    }

    fn recorded_talent(&mut self, routine: u16) -> Option<(Option<i32>, Option<i32>)> {
        self.talent_of_next_call(routine)
    }

    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        let gone = self.stack.last().is_none_or(|c| c.gone);
        if gone {
            // Not compared: the simulation's answer (or a stop where it has none).
            return match ours {
                Answer::NotModelled(_) => Answer::Fail(DIVERGED),
                other => other,
            };
        }
        let Some(call) = self.next_call() else {
            self.diverge(format!("called {name} after the game's last call"));
            if let Some(c) = self.stack.last_mut() {
                c.gone = true;
            }
            return Answer::Fail(DIVERGED);
        };
        self.report.calls += 1;
        if call.routine != routine {
            let theirs = self.name(call.routine).to_string();
            self.diverge(format!("called {name}{args:?} where the game called {theirs}{:?}", call.args));
            if let Some(c) = self.stack.last_mut() {
                c.gone = true;
            }
            self.report.calls_unreached += 1;
            return Answer::Fail(DIVERGED);
        }
        let params = &self.defs.functions[routine as usize].params[..call.argc as usize];
        let their_args = args_from_slots(params, &call.args).unwrap_or_default();
        let recorded = if call.result < 0 { Answer::Fail(call.result) } else { Answer::Push(call.returns.clone()) };
        if !scriptlog::same_values(args, &their_args) {
            // The arguments differ: an earlier answer the recording replaced, or the VM.
            self.diverge(format!("{name} got {args:?}, the game passed {their_args:?}"));
        }
        let is_rand = RAND.contains(&name);
        // TSL_HP_TRACE: every hit-point call, the game's answer and the simulation's.
        if hp_trace() && HP_CALLS.contains(&name) {
            let t = self.top.and_then(|r| r.time).map_or(0, |t| t.1);
            eprintln!("hp call {name} {args:?} run {} t {t}: game {recorded:?} sim {ours:?}", self.top.map_or(0, |r| r.seq));
        }
        match ours {
            Answer::NotModelled(why) => {
                self.report.calls_not_modelled += 1;
                if self.in_load {
                    self.report.load_not_modelled += 1;
                }
                // TSL_REPLAY_NM=Name prints each unmodelled call of that routine.
                if std::env::var("TSL_REPLAY_NM").is_ok_and(|n| n == name) {
                    eprintln!("not modelled {name}{args:?} in run {}: game {recorded:?} ({why})", self.top.map_or(0, |t| t.seq));
                }
                let r = self.routine(name);
                r.not_modelled += 1;
                *r.reasons.entry(why).or_default() += 1;
                if r.examples.len() < 3 {
                    r.examples.push(format!("{args:?}: game {recorded:?}, not modelled ({why})"));
                }
                recorded
            }
            ours => {
                let same = match (&ours, &recorded) {
                    (Answer::Push(a), Answer::Push(b)) => scriptlog::same_values(a, b),
                    (a, b) => a == b,
                };
                if is_rand {
                    self.report.calls_rand += 1;
                    self.report.calls_rand_same += same as u64;
                    return recorded;
                }
                let top = self.top.map_or(0, |t| t.seq);
                let r = self.routine(name);
                if same {
                    r.same += 1;
                    self.report.calls_same += 1;
                    if self.in_load {
                        self.report.load_same += 1;
                    }
                    ours
                } else {
                    r.different += 1;
                    // TSL_REPLAY_DIFF=Name prints each differing call of that routine.
                    if std::env::var("TSL_REPLAY_DIFF").is_ok_and(|n| n == name) {
                        eprintln!("diff {name}{args:?} in run {top}: game {recorded:?}, sim {ours:?}");
                    }
                    if r.examples.len() < 4 {
                        r.examples.push(format!("{args:?}: game {recorded:?}, sim {ours:?}"));
                    }
                    self.report.calls_different += 1;
                    if self.in_load {
                        self.report.load_different += 1;
                    }
                    self.diverge(format!("{name}{args:?}: game {recorded:?}, sim {ours:?}"));
                    recorded
                }
            }
        }
    }
}

/// The calls TSL_HP_TRACE prints.
const HP_CALLS: [&str; 3] = ["GetCurrentHitPoints", "GetMaxHitPoints", "GetIsDead"];

/// TSL_HP_TRACE set: the hit-point calls, the simulation's hit-point changes between runs and
/// the damage it lands, on stderr (a per-creature timeline against the game's).
pub(crate) fn hp_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_HP_TRACE").is_some())
}

/// TSL_HP_TRACE: every creature's hit points that changed since the last snapshot.
fn hp_snapshot(runner: &Runner, last: &mut HashMap<u32, (i32, i32)>, at: u32) {
    let Some(area) = runner.server.area.as_ref() else { return };
    for id in &area.list {
        if let Some(c) = area.creature(*id) {
            let now = (c.data.object.current_hp as i32, c.data.object.max_hp as i32);
            if last.insert(id.0, now) != Some(now) {
                eprintln!("hp sim {:#x} {} / {} t {at}", id.0, now.0, now.1);
            }
        }
    }
}

/// A recorded session and where its code is.
pub struct Session {
    pub log: PathBuf,
    pub runs: Vec<Run>,
}

impl Session {
    pub fn open(log: &Path) -> Result<Session, String> {
        let text = std::fs::read(log).map_err(|e| format!("{}: {e}", log.display()))?;
        let runs = scriptlog::parse(&String::from_utf8_lossy(&text))?;
        Ok(Session { log: log.to_path_buf(), runs })
    }

    /// The modules the save factory warped to, from the session's netlog (netlogs/session-
    /// <same time>.tsv next to scriptlogs/).
    pub fn warps(&self) -> Vec<String> {
        let Some(name) = self.log.file_stem() else { return Vec::new() };
        let netlog = self.log.parent().and_then(Path::parent).map(|d| d.join("netlogs").join(format!("{}.tsv", name.to_string_lossy())));
        let Some(text) = netlog.and_then(|p| std::fs::read(p).ok()) else { return Vec::new() };
        String::from_utf8_lossy(&text)
            .lines()
            .filter_map(|l| l.split('\t').nth(8))
            .filter_map(|n| n.strip_prefix("savefactory: warping to "))
            .map(str::to_string)
            .collect()
    }
}

/// The FNV-1a of a script's code as the logs name it.
fn code_hash_of(runner: &mut Runner, script: &str) -> Option<String> {
    let bytes = runner.server.resman.read(script, tsl_formats::ResType(2010)).ok().flatten()?;
    Some(format!("{:016x}", scriptlog::code_hash(bytes.get(CODE_START..)?)))
}

/// Where each module's segment starts: the first run (after the previous segment's start)
/// of one of the module's own scripts (module.ifo's Mod_On*), or of a player character id not
/// seen before (the player is made anew in each module).
pub(crate) fn segment_starts(session: &Session, game: &Path, first: &str, first_pc: u32, warps: &[String]) -> Vec<(String, usize)> {
    let mut out = vec![(first.to_string(), 0)];
    let mut from = 0;
    let mut seen_pcs: Vec<u32> = vec![first_pc];
    let mut current = first.to_ascii_lowercase();
    for module in warps {
        let previous = current.clone();
        // Moving to the module it's in: only the new player tells (its scripts run anyway).
        let (module_scripts, area_scripts) = if module.eq_ignore_ascii_case(&current) { (Vec::new(), Vec::new()) } else { own_scripts(game, module) };
        current = module.to_ascii_lowercase();
        let found = session.runs.iter().enumerate().skip(from + 1).find(|(_, r)| {
            let pc = |s: u32| (0x7f00_0001..=0x7fff_ffff).contains(&s) && !seen_pcs.contains(&s);
            let new_pc = r.self_object.is_some_and(pc) || first_pc_answer(r).is_some_and(pc);
            let named = module_name_answer(r).is_some_and(|n| n.eq_ignore_ascii_case(module) && !module.eq_ignore_ascii_case(&previous));
            (r.self_object == Some(0) && module_scripts.contains(&r.name)) || (r.start == 0 && area_scripts.contains(&r.name)) || new_pc || named
        });
        let Some((at, run)) = found else { break };
        if let Some(pc) = run.self_object.filter(|&s| s >= 0x7f00_0001).or_else(|| first_pc_answer(run)) {
            seen_pcs.push(pc);
        }
        // The new module's player: everything it runs from here on is this module's.
        for r in &session.runs[at..] {
            if let Some(s) = r.self_object.filter(|&s| (0x7f00_0001..=0x7fff_ffff).contains(&s)) {
                if !seen_pcs.contains(&s) {
                    seen_pcs.push(s);
                }
                break;
            }
        }
        out.push((module.clone(), at));
        from = at;
    }
    out
}

/// What a run's first GetFirstPC answered in the recording (the player's id then).
fn first_pc_answer(run: &Run) -> Option<u32> {
    run.calls().find(|c| c.routine == GET_FIRST_PC).and_then(|c| match c.returns.first() {
        Some(Value::Object(o)) => Some(*o),
        _ => None,
    })
}

/// GetFirstPC's routine number.
const GET_FIRST_PC: u16 = 548;
/// GetModuleName's.
const GET_MODULE_NAME: u16 = 561;

/// What a run's (or a run inside it) GetModuleName answered in the recording.
fn module_name_answer(run: &Run) -> Option<String> {
    for e in &run.events {
        match e {
            Logged::Call(c) if c.routine == GET_MODULE_NAME => {
                if let Some(Value::String(name)) = c.returns.first() {
                    return Some(name.clone());
                }
            }
            Logged::Run(inner) => {
                if let Some(name) = module_name_answer(inner) {
                    return Some(name);
                }
            }
            _ => {}
        }
    }
    None
}

/// A module's own scripts (module.ifo's Mod_On*) and its entry area's (the .are's), lowercased.
fn own_scripts(game: &Path, module: &str) -> (Vec<String>, Vec<String>) {
    use tsl_world::gff::{File, Reader};
    let Ok(res) = crate::server::module_resources(game, module) else { return (Vec::new(), Vec::new()) };
    let name = |r: &File, s: u32, label: &str| String::from_utf8_lossy(&tsl_world::object::resref_text(&r.resref(s, label.as_bytes(), [0; 16]).1)).to_ascii_lowercase();
    let Some(ifo) = res.read("module", tsl_formats::ResType(2014)).ok().flatten() else { return (Vec::new(), Vec::new()) };
    let Some(f) = File::new(&ifo) else { return (Vec::new(), Vec::new()) };
    let top = f.top_level().unwrap_or(0);
    let module_scripts: Vec<String> = crate::server::MODULE_SCRIPTS.iter().map(|(label, _)| name(&f, top, label)).filter(|s| !s.is_empty()).collect();
    let area = name(&f, top, "Mod_Entry_Area");
    let area_scripts = res
        .read(&area, tsl_formats::ResType(2012))
        .ok()
        .flatten()
        .and_then(|b| {
            let a = File::new(&b)?;
            let top = a.top_level().unwrap_or(0);
            Some(["OnEnter", "OnExit", "OnHeartbeat", "OnUserDefined"].iter().map(|l| name(&a, top, l)).filter(|s| !s.is_empty()).collect())
        })
        .unwrap_or_default();
    (module_scripts, area_scripts)
}

/// Replays a session from `save` (the save it loaded first), up to `limit` runs per module
/// (None: all). The modules it warped to come from its netlog.
pub fn replay(game: &Path, save: &Path, session: &Session, defs: &Definitions, limit: Option<usize>) -> Result<Report, String> {
    replay_with(game, save, session, defs, limit, false)
}

/// A module's game time from its runs: its creatures' heartbeats (the most runs of one
/// heartbeat script for one object) at 3.6 s each, and a few seconds besides.
pub(crate) fn segment_ms(runs: &[Run]) -> u64 {
    let mut counts: HashMap<(&str, u32), u64> = HashMap::new();
    for r in runs {
        if r.start == 0 && r.name.contains("heartbt") {
            *counts.entry((r.name.as_str(), r.self_object.unwrap_or(r.self_raw))).or_default() += 1;
        }
    }
    counts.values().copied().max().unwrap_or(0) * 3600 + 3000
}

/// How far the replay's clock moves before each run of a module's segment (with movement).
/// A recording with the world time on its `R` lines (GetWorldTime's day and ms) runs on it: the
/// clock moves to each top-level run's recorded time, the time between ticking as it passes
/// (`pass_time`). The segment's first timed run sets the clock instead when the save's time is
/// more than `ALIGN_MS` away from it, or past it (the game's own clock ran through a load
/// screen, or the save's time isn't the one it loaded). A recording without times spreads the
/// segment's estimated time (`segment_ms`) evenly over its runs; a timed recording's untimed
/// run passes no time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pace {
    /// No time passes (no movement).
    Still,
    /// The even spread: ms per run.
    Spread(u64),
    /// The recorded clock; whether the clock has been brought to it yet.
    Recorded { aligned: bool },
}

/// The most the replay ticks through to reach the first recorded time of a segment; further
/// (or behind), the clock is set to it.
pub(crate) const ALIGN_MS: u64 = 10_000;

impl Pace {
    pub(crate) fn new(runs: &[Run], movement: bool) -> Pace {
        if !movement || runs.is_empty() {
            Pace::Still
        } else if runs.iter().any(|r| r.time.is_some()) {
            Pace::Recorded { aligned: false }
        } else {
            Pace::Spread(segment_ms(runs) / runs.len() as u64)
        }
    }

    /// The ms to pass before `run` (the clock set first where the recorded clock is too far).
    pub(crate) fn before(&mut self, clock: &mut crate::clock::WorldTimer, run: &Run) -> u64 {
        match self {
            Pace::Still => 0,
            Pace::Spread(ms) => *ms,
            Pace::Recorded { aligned } => {
                let Some(at) = run.time else { return 0 };
                let gap = clock.world_time().and_then(|now| clock.subtract(at, now)).map(|(days, ms)| days as u64 * clock.day_ms as u64 + ms as u64);
                if !*aligned {
                    *aligned = true;
                    let set = gap.is_none_or(|ms| ms > ALIGN_MS);
                    if std::env::var_os("TSL_FIGHT_TRACE").is_some() {
                        eprintln!("fight clock: the save's {:x?}, the first recorded {at:x?} (gap {gap:?} ms){}", clock.world_time(), if set { ": set" } else { ": ticked through" });
                    }
                    if set {
                        clock.set_world_time(at.0, at.1);
                        return 0;
                    }
                }
                // A run recorded at a time the replay has passed (the clock set past it): none.
                gap.unwrap_or(0)
            }
        }
    }
}

/// Time passing in the simulation, in frames of 1/30 s: the clock, the creatures' action
/// queues (in the area's list order), the doors that finish swinging; the door events the
/// actions posted delivered (their states; their scripts are the recording's), and the
/// DestroyObject events of items (an item leaves its holder: the party's inventory it was in
/// stays empty for the next module); the combat rounds' deliveries (an effect applied - the
/// damage -, the attack's data, an on-hit effect), whose scripts (OnDamaged, OnAttacked, OnDeath)
/// are the recording's runs. A creature's DestroyObject only spawns its body bag (`create::body_bag`:
/// the bag takes an id the recording never names); the creature stays, as other objects do:
/// the replay's clock is the recording's estimate, and a creature destroyed a moment early in
/// it would lose the scripts the recording still runs for it.
fn pass_time(runner: &mut Runner, mut ms: u64, observer: &mut dyn Observer) {
    while ms > 0 {
        let step = ms.min(33);
        ms -= step;
        runner.server.clock.advance(step * 1000);
        let creatures: Vec<u32> = match runner.server.area.as_ref() {
            Some(area) => area.list.iter().filter(|id| area.creature(**id).is_some()).map(|id| id.0).collect(),
            None => return,
        };
        for id in creatures {
            runner.update_actions(id, observer);
        }
        let now = runner.server.clock.world_time().unwrap_or((0, 0));
        if let Some(f) = runner.fights.as_mut() {
            f.reached = Some(now);
        }
        loop {
            let at = runner.server.events.events.iter().position(|e| {
                let wanted = match e.kind {
                    crate::events::kind::OPEN_OBJECT | crate::events::kind::CLOSE_OBJECT => true,
                    // A dead fighter's body bag reaching the area (create::body_bag queued it).
                    crate::events::kind::SPAWN_BODY_BAG => true,
                    // The rounds' deliveries: the damage (and other effects) landing, the attack's
                    // data, an on-hit effect on the attacker (their scripts are the recording's).
                    crate::events::kind::APPLY_EFFECT | crate::events::kind::ON_MELEE_ATTACKED | crate::combat::EVENT_ITEM_ON_HIT => true,
                    crate::events::kind::DESTROY_OBJECT => matches!(runner.object_kind(e.object), Some(tsl_nwscript::commands::kind::ITEM | tsl_nwscript::commands::kind::CREATURE)),
                    _ => false,
                };
                wanted && runner.server.clock.compare(now, (e.day, e.time)) >= 0
            });
            let Some(at) = at else { break };
            let e = runner.server.events.events.remove(at).expect("event");
            if e.kind == crate::events::kind::DESTROY_OBJECT && runner.object_kind(e.object) == Some(tsl_nwscript::commands::kind::CREATURE) {
                let bag = crate::create::body_bag(runner, e.object);
                if std::env::var_os("TSL_FIGHT_TRACE").is_some() {
                    eprintln!("fight destroy: {:#x} at {} bag {bag:x?}", e.object, now.1);
                }
            } else {
                // The door's events through CSWSDoor::EventHandler's lift (event_handlers.rs), the
                // rest through their objects' handlers.
                runner.deliver(e, observer);
            }
        }
        runner.commit_doors();
    }
}

/// `replay`, with time passing between the runs and the creatures walking when `movement`.
pub fn replay_with(game: &Path, save: &Path, session: &Session, defs: &Definitions, limit: Option<usize>, movement: bool) -> Result<Report, String> {
    let server = Server::load_save(game, save)?;
    let first = server.module.name.clone();
    let first_pc = server.party.creatures.first().copied().unwrap_or(INVALID);
    let mut runner = Runner::new(server, defs.clone());
    // The conversations that set the VM's parameters in the recording aren't run here.
    runner.server.script_params_unknown = true;
    runner.hold_scripts = movement;
    // A recording with the game's attacks: the rounds follow them (fight.rs).
    if session.runs.iter().any(|r| !r.attacks.is_empty()) {
        let mut fights = crate::fight::Fights::default();
        if std::env::var_os("TSL_FIGHT_TRACE").is_some() {
            fights.watch = Some(Default::default());
        }
        runner.fights = Some(fights);
    }
    crate::load::queue_load_events(&mut runner);
    let warps = session.warps();
    let starts = segment_starts(session, game, &first, first_pc, &warps);
    let mut replay = Replay::new(defs);
    let mut hp_last = HashMap::new();
    for (i, (module, start)) in starts.iter().enumerate() {
        let end = starts.get(i + 1).map_or(session.runs.len(), |s| s.1);
        if i > 0 {
            runner.server.enter_module(save, module)?;
            runner.scripts.clear();
            crate::load::queue_load_events(&mut runner);
        }
        // TSL_MODULE_TRACE: each module's party and object counters as the simulation entered it.
        if std::env::var_os("TSL_MODULE_TRACE").is_some() {
            let s = &runner.server;
            eprintln!("module {module} (run {}): {:?}, party {:x?}, counters {:x?}, party items {}", session.runs.get(*start).map_or(0, |r| r.seq), s.load, s.party.creatures, s.ids, s.party.items.len());
        }
        let take = limit.unwrap_or(usize::MAX).min(end - start);
        replay.report.segments.push((module.clone(), session.runs.get(*start).map_or(0, |r| r.seq), take as u64));
        replay.in_load = true;
        let runs = &session.runs[*start..*start + take];
        let mut pace = Pace::new(runs, movement);
        // Each run's next recorded attack's seed (the seed search's bound).
        let mut next_seed_in = vec![None; runs.len()];
        for k in (0..runs.len().saturating_sub(1)).rev() {
            next_seed_in[k] = runs[k + 1].attacks.first().map(|a| a.seed_in).or(next_seed_in[k + 1]);
        }
        for (k, run) in runs.iter().enumerate() {
            if replay.in_load {
                replay.report.load_runs += 1;
            }
            if let Some(fights) = runner.fights.as_mut() {
                let now = runner.server.clock.world_time().unwrap_or((0, 0));
                if fights.watch.is_some() {
                    for a in &run.attacks {
                        eprintln!("fight add: {:#x} on {:#x} at {} (game {:x?}) run {}", a.attacker, a.target, now.1, a.time, run.seq);
                    }
                }
                fights.add(&run.attacks, now);
            }
            let step = pace.before(&mut runner.server.clock, run);
            if step > 0 {
                pass_time(&mut runner, step, &mut replay);
                replay.report.game_ms += step;
            }
            if let Some(f) = runner.fights.as_mut() {
                f.reached = runner.server.clock.world_time();
            }
            if hp_trace() {
                hp_snapshot(&runner, &mut hp_last, run.time.map_or(0, |t| t.1));
            }
            replay_run(&mut runner, &mut replay, run, next_seed_in[k]);
            if run.name.as_bytes().eq_ignore_ascii_case(crate::load::LEADER_CHANGE) {
                replay.in_load = false;
            }
        }
    }
    replay.report.move_stops = runner.stats.move_stops.clone();
    if let Some(fights) = &runner.fights {
        replay.report.attacks = fights.stats.clone();
        replay.report.attacks_left = fights.left();
    }
    Ok(replay.report)
}

/// The creatures the runtime spawned at the run's first engine call (the arena's `S` lines), made
/// here as its CreateObject made them: before the run, in the recorded order, so they take the
/// module's next ids as the game's did. Their OnSpawn runs at their first AI update, as a
/// script-made creature's.
fn deliver_spawns(runner: &mut Runner, report: &mut Report, run: &Run) {
    for s in &run.spawns {
        report.spawns += 1;
        let ours = crate::create::spawn(runner, s);
        if std::env::var_os("TSL_FIGHT_TRACE").is_some() {
            eprintln!("fight spawn: {} game {:#x} sim {ours:x?} at {} run {}", s.template, s.id, runner.now().1, run.seq);
        }
        if ours == Some(s.id) {
            report.spawns_same_id += 1;
        } else if report.spawn_differences.len() < 4 {
            report.spawn_differences.push(format!("{} before run {}: game {:#x}, sim {:x?}", s.template, run.seq, s.id, ours));
        }
    }
}

/// One recorded top-level run, in the simulation.
fn replay_run<'a>(runner: &mut Runner, replay: &mut Replay<'a>, run: &'a Run, next_seed_in: Option<u32>) {
    replay.report.runs += 1;
    deliver_spawns(runner, &mut replay.report, run);
    let self_object = run.self_object.unwrap_or(run.self_raw);
    if run.start == 0 {
        match code_hash_of(runner, &run.name) {
            None => {
                replay.report.missing += 1;
                return;
            }
            Some(h) if h != run.hash => replay.report.different_code += 1,
            _ => {}
        }
    }
    replay.top = Some(run);
    if run.start == 0 {
        runner.held_ran(&run.name, self_object);
    }
    // The module's own load events are over once a run comes that the simulation didn't queue:
    // the player moving in has joined (load.rs `player_joins`), and its party's events (the
    // acquisitions, the triggers it arrives in, OnClientEnter, the area's OnEnter) are queued
    // now; the run may be one of them.
    if run.start == 0 && runner.server.player_override.is_some() && queued(runner, run, self_object).is_none() {
        crate::load::player_joins(runner);
    }
    seed::find(runner, replay, run, next_seed_in);
    // A creature's OnNotice with no perception event queued: its AIUpdate's perception runs
    // now, as the game's must have (perception.rs), and may queue it.
    if run.start == 0 && queued(runner, run, self_object).is_none() {
        crate::perception::catch_up(runner, self_object, &run.name);
    }
    // Delivered from the queue if the simulation queued it.
    if let Some(at) = queued(runner, run, self_object) {
        let event = runner.server.events.events.remove(at).unwrap();
        replay.report.from_queue += 1;
        use tsl_nwscript::commands::kind as k;
        match (&event.data, runner.object_kind(event.object)) {
            // The recording ran this situation, so its object took timed events in the game; one
            // whose handler drops them here (a sound's empty handler, a waypoint's and an
            // encounter's, which take none) is another object there (the simulation's ids differ
            // from the game's after an object it doesn't make): the situation runs as recorded.
            (Data::Situation(s), Some(k::SOUND | k::WAYPOINT | k::ENCOUNTER)) => {
                let s = (**s).clone();
                runner.run_situation(&s, self_object, replay);
            }
            _ => runner.deliver(event, replay),
        }
    } else if run.start == 0 {
        mark_ai_script(runner, run, self_object);
        // CSWParty::SetLeader: the client's party is put together and rotated to the player
        // before its leader-change script, and answers once the script ran.
        let leader_change = run.name.as_bytes().eq_ignore_ascii_case(crate::load::LEADER_CHANGE);
        if leader_change {
            crate::load::leader_change_begins(runner);
        }
        runner.run_script(run.name.as_bytes(), self_object, replay);
        if leader_change {
            crate::load::leader_set(runner);
        }
    } else if let Some((at, situation)) = do_command_node(runner, run, self_object) {
        // An ActionDoCommand of the object's queue holds it: taken off and run.
        if at == 0 {
            replay.report.from_actions += 1;
        } else {
            replay.report.from_actions_behind += 1;
        }
        runner.run_situation(&situation, self_object, replay);
    } else {
        replay.report.from_recorded_stack += 1;
        let s = Situation { script: run.name.clone(), action: StoredAction { resume_at: run.start + CODE_START, stack: run.stack.clone(), bp: run.bp }, code: None };
        runner.run_situation(&s, self_object, replay);
    }
    replay.top = None;
}

/// The ActionDoCommand node of the object's queue whose situation this recorded run resumes:
/// its place in the queue (0: the head), taken off with its situation.
fn do_command_node(runner: &mut Runner, run: &Run, self_object: u32) -> Option<(usize, Situation)> {
    use crate::actions::Param;
    let queue = &mut runner.server.states.get_mut(&self_object)?.actions;
    let at = queue.nodes.iter().position(|n| {
        n.kind == tsl_nwscript::commands::actions::kind::DO_COMMAND
            && matches!(n.params.first(), Some(Param::Situation(s)) if s.script == run.name && s.action.resume_at == run.start + CODE_START)
    })?;
    let node = queue.nodes.remove(at)?;
    if at == 0 {
        queue.started = (0, 0);
    }
    match node.params.into_iter().next() {
        Some(Param::Situation(s)) => Some((at, *s)),
        _ => None,
    }
}

/// The queued event that runs this recorded run, if the simulation queued it.
fn queued(runner: &Runner, run: &Run, self_object: u32) -> Option<usize> {
    runner.server.events.events.iter().position(|e| {
        e.object == self_object
            && match &e.data {
                Data::Situation(s) => run.start != 0 && s.script == run.name && s.action.resume_at == run.start + CODE_START,
                Data::Script(se) => run.start == 0 && runner.signal_script(self_object, se).is_some_and(|s| s.eq_ignore_ascii_case(&run.name)),
                // A spell's impact runs its script as the caster.
                Data::Impact(i) => run.start == 0 && i.script.eq_ignore_ascii_case(run.name.as_bytes()),
                _ => false,
            }
    })
}

/// A creature's OnSpawn or heartbeat run directly: the creature's state as its AIUpdate leaves
/// it (a creature not spawned yet scaled first, as SpawnInHeartbeatPerception does before
/// OnSpawn).
fn mark_ai_script(runner: &mut Runner, run: &Run, self_object: u32) {
    let Some(area) = runner.server.area.as_ref() else { return };
    let Some(c) = area.creature(tsl_world::ObjectId(self_object)) else { return };
    let name = run.name.as_bytes();
    let now = runner.server.clock.world_time().unwrap_or((0, 0));
    let spawn_script = c.data.scripts[8].eq_ignore_ascii_case(name) || c.data.scripts[0].eq_ignore_ascii_case(name);
    if spawn_script && runner.server.state(self_object).is_some_and(|s| !s.spawned) {
        crate::creature_stats::scale_at_spawn(runner, self_object);
    }
    let Some((is_spawn, is_beat)) = runner
        .server
        .area
        .as_ref()
        .and_then(|a| a.creature(tsl_world::ObjectId(self_object)))
        .map(|c| (c.data.scripts[8].eq_ignore_ascii_case(name), c.data.scripts[0].eq_ignore_ascii_case(name)))
    else {
        return;
    };
    if is_spawn {
        runner.server.state_mut(self_object).spawned = true;
        if let Some(area) = runner.server.area.as_mut()
            && let Some(crate::area::Thing::Creature(cr)) = area.objects.get_mut(&tsl_world::ObjectId(self_object))
        {
            cr.data.creation_script_fired = 1;
        }
    } else if is_beat {
        let st = runner.server.state_mut(self_object);
        st.spawned = true;
        st.last_heartbeat = now;
        if let Some(area) = runner.server.area.as_mut()
            && let Some(crate::area::Thing::Creature(cr)) = area.objects.get_mut(&tsl_world::ObjectId(self_object))
        {
            cr.data.creation_script_fired = 1;
        }
    }
}

/// Every session log in a folder, oldest first.
pub fn session_logs(dir: &Path) -> Vec<PathBuf> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "log"))
        .collect();
    logs.sort();
    logs
}

/// Not used by the replay itself: the simulation's own order of top-level runs for a load,
/// to compare with a recording's (`compare_order`).
pub fn own_order(game: &Path, save: &Path, defs: &Definitions, ms: u32) -> Result<Vec<(String, u32)>, String> {
    let server = Server::load_save(game, save)?;
    let mut runner = Runner::new(server, defs.clone());
    let mut order = Order(Vec::new());
    crate::load::run_load(&mut runner, ms, &mut order);
    Ok(order.0)
}

/// The order top-level runs started in.
struct Order(Vec<(String, u32)>);

impl Observer for Order {
    fn run_started(&mut self, run: &RunInfo) {
        if run.depth == 0 {
            self.0.push((run.script.clone(), run.self_object));
        }
    }

    fn call(&mut self, _: u16, _: &str, _: &[Value], ours: Answer) -> Answer {
        // Not modelled: answered as nothing (0 / OBJECT_INVALID / ""), so scripts carry on.
        match ours {
            Answer::NotModelled(_) => Answer::Fail(crate::script::NOT_MODELLED),
            other => other,
        }
    }
}

/// How much of a recording's order of top-level runs the simulation's own order has, in order:
/// the longest common prefix and the number of recorded runs found in order (a greedy match).
pub fn compare_order(ours: &[(String, u32)], theirs: &[(String, u32)]) -> (usize, usize) {
    let prefix = ours.iter().zip(theirs).take_while(|(a, b)| a == b).count();
    let mut found = 0;
    let mut at = 0;
    for t in theirs {
        if let Some(i) = ours[at..].iter().position(|o| o == t) {
            found += 1;
            at += i + 1;
        }
    }
    (prefix, found)
}

/// For reports: a recorded run's (script, self) list.
pub fn recorded_order(session: &Session, from: usize, count: usize) -> Vec<(String, u32)> {
    session.runs.iter().skip(from).take(count).map(|r| (r.name.clone(), r.self_object.unwrap_or(INVALID))).collect()
}

/// Every routine the logs' calls use, with call counts (the coverage list's denominator).
pub fn routine_counts(session: &Session, defs: &Definitions) -> HashMap<String, u64> {
    fn walk(run: &Run, defs: &Definitions, out: &mut HashMap<String, u64>) {
        for e in &run.events {
            match e {
                Logged::Call(c) => *out.entry(defs.functions.get(c.routine as usize).map_or("?".to_string(), |f| f.name.clone())).or_default() += 1,
                Logged::Run(r) => walk(r, defs, out),
            }
        }
    }
    let mut out = HashMap::new();
    for r in &session.runs {
        walk(r, defs, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::WorldTimer;

    /// A heartbeat run (`segment_ms` counts them) for creature 2de, with a recorded time or none.
    fn log(times: &[Option<(u32, u32)>]) -> Vec<Run> {
        let mut text = String::new();
        for (seq, t) in times.iter().enumerate() {
            let time = t.map_or(String::new(), |(day, ms)| format!("	{day:x}	{ms:x}"));
            text += &format!("R	{}	0	k_hen_heartbt01	2de	1	ab	10	0	0	{time}
E	{}	0	0	
", seq + 1, seq + 1);
        }
        scriptlog::parse(&text).unwrap()
    }

    fn clock_at(day: u32, ms: u32) -> WorldTimer {
        let mut t = WorldTimer::default();
        t.set_minutes_per_hour(2);
        t.set_world_time(day, ms);
        t
    }

    /// The ms each run's `Pace` passes, the clock advanced by them as `pass_time` does.
    fn steps(runs: &[Run], clock: &mut WorldTimer, movement: bool) -> Vec<u64> {
        let mut pace = Pace::new(runs, movement);
        runs.iter()
            .map(|r| {
                let ms = pace.before(clock, r);
                clock.advance(ms * 1000);
                ms
            })
            .collect()
    }

    #[test]
    fn an_untimed_recording_spreads_the_heartbeats_time_evenly() {
        // Four heartbeats: 4 x 3.6 s + 3 s over four runs.
        let runs = log(&[None, None, None, None]);
        let mut clock = clock_at(0xeb, 1000);
        assert_eq!(steps(&runs, &mut clock, true), [4350; 4]);
        assert_eq!(clock.world_time(), Some((0xeb, 1000 + 4 * 4350)));
        assert_eq!(steps(&runs, &mut clock_at(0xeb, 0), false), [0; 4]);
    }

    #[test]
    fn a_timed_recording_runs_on_its_clock() {
        // The save's time 0.5 s before the first run: ticked through; then the recorded gaps,
        // the same frame's runs none, across midnight (a day is 2,880,000 ms).
        let runs = log(&[Some((0xeb, 2_879_000)), Some((0xeb, 2_879_000)), Some((0xeb, 2_879_700)), Some((0xec, 300))]);
        let mut clock = clock_at(0xeb, 2_878_500);
        assert_eq!(steps(&runs, &mut clock, true), [500, 0, 700, 600]);
        assert_eq!(clock.world_time(), Some((0xec, 300)));
        // A save's time far from the recording's (or past it): the clock is set, nothing ticks.
        for start in [2_000_000, 2_879_500] {
            let mut clock = clock_at(0xeb, start);
            assert_eq!(steps(&runs, &mut clock, true), [0, 0, 700, 600], "from {start}");
            assert_eq!(clock.world_time(), Some((0xec, 300)));
        }
        // A run recorded before the clock (it was set past it) passes nothing; an untimed one too.
        let runs = log(&[Some((0xeb, 5000)), Some((0xeb, 4000)), None, Some((0xeb, 5500))]);
        assert_eq!(steps(&runs, &mut clock_at(0xeb, 5000), true), [0, 0, 0, 500]);
        assert_eq!(steps(&runs, &mut clock_at(0xeb, 0), false), [0; 4]);
    }
}

/// The game's rand seed at a recorded run's start. The seed is one per thread and everything
/// the client draws moves it too (animations, particles), so between the attacks' recorded seeds
/// it is unknown - but a run's own draws tell it: Random(n) is rand % n, the dice
/// rand % sides + 1 each, and GetCreatureTalentBest / Random draw what tsl-ai's picker draws.
/// From where the seed was last known, the first seed whose draws give every Random and dice
/// answer of the run is taken when those answers are worth at least `MIN_DIGITS` decimal digits
/// (a wrong seed passing them is one in a million per seed tried), and the run starts on it.
/// The talent picks then pick the game's talents: the AI's GetCreatureTalentRandom / Best, the
/// talents it queues in the round, the feat in effect at each attack.
mod seed {
    use super::*;

    /// How far past the last known seed the search goes (rand calls).
    const WINDOW: u32 = 200_000;
    /// Without the next attack's seed: the draws' answers must be worth this many decimal
    /// digits (log10 of the choices).
    const MIN_DIGITS: f64 = 6.5;
    /// With it: this many digits over log10 of the rand calls left to it.
    const MARGIN: f64 = 2.0;
    /// The most rand calls the talent picks before the run's first answer can take.
    const MAX_PREFIX: u32 = 256;

    /// A recorded call that draws: Random(n) with its answer, dice (count, sides) with the
    /// total, a talent pick with its arguments.
    enum Draw<'a> {
        Random(i32, i32),
        Dice(i32, i32, i32),
        Talent(&'a str, Vec<Value>),
        /// A routine that draws as many times as its geometry takes (GetRandomDestination): the
        /// draws after it can't be placed.
        Unplaced,
    }

    fn draws_of<'a>(defs: &'a Definitions, run: &'a Run, out: &mut Vec<Draw<'a>>) {
        for e in &run.events {
            match e {
                Logged::Run(nested) => draws_of(defs, nested, out),
                Logged::Call(call) => {
                    let Some(f) = defs.functions.get(call.routine as usize) else { continue };
                    let name = f.name.as_str();
                    let int = |v: Option<&Value>| if let Some(Value::Int(i)) = v { Some(*i) } else { None };
                    match name {
                        "Random" => {
                            if let (Some(n), Some(v)) = (int(call.args.first()), int(call.returns.first())) {
                                out.push(Draw::Random(n, v));
                            }
                        }
                        "d2" | "d3" | "d4" | "d6" | "d8" | "d10" | "d12" | "d20" | "d100" => {
                            let sides: i32 = name[1..].parse().unwrap_or(0);
                            let count = if call.argc == 0 { 1 } else { int(call.args.first()).unwrap_or(1) };
                            if let Some(v) = int(call.returns.first()) {
                                out.push(Draw::Dice(count, sides, v));
                            }
                        }
                        "GetCreatureTalentBest" | "GetCreatureTalentRandom" => {
                            let params = &f.params[..(call.argc as usize).min(f.params.len())];
                            if let Some(a) = args_from_slots(params, &call.args) {
                                out.push(Draw::Talent(name, a));
                            }
                        }
                        "GetRandomDestination" => out.push(Draw::Unplaced),
                        _ => {}
                    }
                }
            }
        }
    }

    fn digits(d: &Draw) -> f64 {
        match d {
            Draw::Random(n, _) => (n.unsigned_abs().max(1) as f64).log10(),
            // A sum tells less than its dice: count them at most once.
            Draw::Dice(_, sides, _) => (sides.unsigned_abs().max(1) as f64).log10(),
            Draw::Talent(..) | Draw::Unplaced => 0.0,
        }
    }

    /// From `seed`, the draws in order: the seed after them, or None at an answer they don't give
    /// (or a pick the simulation can't tell).
    fn run_draws(draws: &[Draw], mut seed: u32, pick: &dyn Fn(&str, &[Value], u32) -> Option<u32>) -> Option<u32> {
        for d in draws {
            match d {
                Draw::Random(n, v) => {
                    let (next, value) = tsl_nwscript::commands::random::random(seed, *n);
                    if value != *v {
                        return None;
                    }
                    seed = next.unwrap_or(seed);
                }
                Draw::Dice(count, sides, v) => {
                    let (next, total) = tsl_nwscript::commands::random::dice(seed, *count, *sides);
                    if total != *v {
                        return None;
                    }
                    seed = next.unwrap_or(seed);
                }
                Draw::Talent(name, args) => seed = pick(name, args, seed)?,
                // Where the seed goes from here depends on the geometry: what came before is all
                // that tells.
                Draw::Unplaced => break,
            }
        }
        Some(seed)
    }

    /// MSVC's rand step and its inverse.
    fn step(seed: u32) -> u32 {
        seed.wrapping_mul(214_013).wrapping_add(2_531_011)
    }

    /// 214013's inverse modulo 2^32 (Newton's iteration).
    const INVERSE: u32 = {
        let mut x: u32 = 214_013;
        let mut i = 0;
        while i < 5 {
            x = x.wrapping_mul(2u32.wrapping_sub(214_013u32.wrapping_mul(x)));
            i += 1;
        }
        x
    };

    fn back(seed: u32) -> u32 {
        seed.wrapping_sub(2_531_011).wrapping_mul(INVERSE)
    }

    /// Rand calls from `from` to `to`, if under `limit`.
    fn distance(from: u32, to: u32, limit: u32) -> Option<u32> {
        let mut s = from;
        for n in 0..limit {
            if s == to {
                return Some(n);
            }
            s = step(s);
        }
        None
    }

    /// Before a top-level run: the seed it starts on, searched from the last known seed (an
    /// attack's or where the last run found left it) up to the next recorded attack's seed (its
    /// `seed_in`, `bound`) when that is within reach. A seed at `p` of `d` rand calls left is
    /// taken when the answers it gives are worth `MARGIN` digits more than log10(d - p): the
    /// chance that some wrong seed before the game's passes is then about 1%.
    pub(super) fn find(runner: &mut Runner, replay: &mut Replay<'_>, run: &Run, bound: Option<u32>) {
        // A seed found for a run that never started isn't this one's.
        runner.pending_seed = None;
        if let Some(last) = run.attacks.last() {
            replay.game_seed = Some(last.seed_out);
        }
        // A recording with the seed on its `R` lines: the run's own.
        if run.depth == 0
            && let Some(seed) = run.seed
        {
            replay.game_seed = Some(seed);
            runner.pending_seed = Some(seed);
            return;
        }
        let Some(anchor) = replay.game_seed else { return };
        let mut draws = Vec::new();
        draws_of(replay.defs, run, &mut draws);
        // Draws after a routine that draws an unknown number of times can't be placed.
        if let Some(at) = draws.iter().position(|d| matches!(d, Draw::Unplaced)) {
            draws.truncate(at);
        }
        // The talent picks before the first answer are found going back from it.
        let first = draws.iter().position(|d| !matches!(d, Draw::Talent(..))).unwrap_or(draws.len());
        let (prefix, rest) = draws.split_at(first);
        let worth: f64 = rest.iter().map(digits).sum();
        if worth < MARGIN {
            return;
        }
        let span = bound.and_then(|b| distance(anchor, b, WINDOW));
        let (window, least) = match span {
            Some(d) => (d, None),
            None => (WINDOW, Some(MIN_DIGITS)),
        };
        if worth < least.unwrap_or(MARGIN) {
            return;
        }
        replay.report.seed_runs += 1;
        let found = {
            let Some(pick) = crate::script_ai::talent_draws(runner) else { return };
            let mut at = anchor;
            let mut found = None;
            for p in 0..window {
                let needed = least.unwrap_or_else(|| ((window - p) as f64 + 1.0).log10() + MARGIN);
                if worth < needed {
                    break;
                }
                if let Some(end) = run_draws(rest, at, &pick) {
                    // Past the next attack's seed: not this one (nor a later one).
                    if span.is_some() && distance(at, end, window - p + 1).is_none() {
                        break;
                    }
                    // The run's start: the seed the picks before the first answer start from.
                    let mut start = at;
                    let mut known = prefix.is_empty();
                    for _ in 0..MAX_PREFIX {
                        if known {
                            break;
                        }
                        start = back(start);
                        known = run_draws(prefix, start, &pick) == Some(at);
                    }
                    if known {
                        found = Some((start, end));
                    }
                    break;
                }
                at = step(at);
            }
            found
        };
        if std::env::var_os("TSL_SEED_TRACE").is_some() {
            let Some(pick) = crate::script_ai::talent_draws(runner) else { return };
            // The longest run of answers some seed in the window gives.
            let (mut best, mut at) = ((0, 0), anchor);
            for p in 0..window {
                let mut n = 0;
                while n < rest.len() && run_draws(&rest[..n + 1], at, &pick).is_some() {
                    n += 1;
                }
                if n > best.0 {
                    best = (n, p);
                }
                at = step(at);
            }
            let kinds: Vec<String> = rest.iter().map(|d| match d {
                Draw::Random(n, v) => format!("R{n}={v}"),
                Draw::Dice(c, s, v) => format!("{c}d{s}={v}"),
                Draw::Talent(name, _) => name.trim_start_matches("GetCreatureTalent").to_string(),
                Draw::Unplaced => "GetRandomDestination".to_string(),
            }).collect();
            eprintln!("seed run {} {} worth {worth:.1} window {window} found {} best {}/{} at {} [{}]", run.seq, run.name, found.is_some(), best.0, rest.len(), best.1, kinds.join(" "));
        }
        let Some((start, end)) = found else { return };
        replay.report.seed_found += 1;
        replay.game_seed = Some(end);
        runner.pending_seed = Some(start);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_step_goes_back() {
            assert_eq!(INVERSE.wrapping_mul(214_013), 1);
            for s in [0u32, 1, 0xdead_beef, u32::MAX] {
                assert_eq!(back(step(s)), s);
            }
        }
    }
}
