//! Recorded script sessions: the logs legacy-hook writes (scriptlogs/session-<time>.log, see
//! its scripts.rs), read into runs. A line per event:
//!
//! - `R seq depth name self self_valid code_hash code_len start bp stack`: a run starting
//! - `C routine argc result args returns`: an engine call (written when it returns, so a run
//! it started, ExecuteScript's, comes before it)
//! - `E seq status sp slots`: the run's end, with the slots left above where it started
//! - `S template x,y,z facing faction id`: a creature the runtime spawned itself (the dev room
//! arena) at a top-level run's first engine call: CreateObject(OBJECT_TYPE_CREATURE
//! template, Location(position, facing)) with the id it answered, then
//! ChangeToStandardFaction (faction -1: not changed); floats as bits in hex. Kept with the
//! top-level run it was made in (`Run::spawns`): it happened before that run's calls
//! - `A attacker target seed_in seed_out via [day ms]`: an attack the game resolved
//! : the attacker's and
//! target's ids, rand's seed when it started and when it returned (hex), and its caller
//! . Kept with the
//! next top-level run, or the one it happened in (`Run::attacks`): it happened before that
//! run's calls, or during it
//!
//! Values are `i:<int>`, `f:<float bits hex>`, `s:<bytes hex>`, `o:<object hex>`
//! `e<kind>:<pointer hex>`. Each distinct script's code is in code/<hash>.ncs next to the log.
//!
//! A run keeps what happened inside it in order: its engine calls and the runs nested in it.

use std::path::{Path, PathBuf};

use crate::vm::Value;

/// One engine call: the routine, its argument count, the handler's result (negative: the
/// script stops), the stack slots it popped (bottom to top) and the ones it pushed.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub routine: u16,
    pub argc: u8,
    pub result: i32,
    pub args: Vec<Value>,
    pub returns: Vec<Value>,
}

/// What happened inside a run, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Call(Call),
    /// A script run while this one ran (ExecuteScript's, or a conditional's).
    Run(Run),
}

/// A creature the runtime spawned itself (an `S` line).
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    pub template: String,
    pub position: [f32; 3],
    /// Location's facing, in degrees.
    pub facing: f32,
    /// The standard faction it was changed to; None if it wasn't.
    pub faction: Option<u32>,
    /// What CreateObject answered (OBJECT_INVALID for a failed load).
    pub id: u32,
}

/// An attack the game resolved (an `A` line): ResolveAttack's attacker and target, and rand's
/// seed around it, so a replay's round rolls the game's dice for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attack {
    pub attacker: u32,
    pub target: u32,
    pub seed_in: u32,
    pub seed_out: u32,
    /// The caller: b'a' AIActionPhysicalAttacks, b'c' the cast path, b'?' another.
    pub via: u8,
    /// The world time (GetWorldTime's day and ms) when the game resolved it; None in logs
    /// from before the runtime wrote it.
    pub time: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub seq: u64,
    pub depth: u32,
    pub name: String,
    /// OBJECT_SELF, when the run has one.
    pub self_object: Option<u32>,
    /// The id the VM held for OBJECT_SELF, valid or not.
    pub self_raw: u32,
    pub hash: String,
    pub code_len: usize,
    /// Where the run started in the code (without the 13-byte header): 0 for a script, else a
    /// stored action's resume point.
    pub start: usize,
    pub bp: usize,
    /// The VM stack it started on (a stored action's saved stack).
    pub stack: Vec<Value>,
    pub events: Vec<Event>,
    /// The status and the slots left above where it started; None if the log was cut off.
    pub end: Option<(i32, Vec<Value>)>,
    /// Creatures the runtime spawned before this (top-level) run's first engine call.
    pub spawns: Vec<Spawn>,
    /// Attacks the game resolved before this (top-level) run started, or while it ran.
    pub attacks: Vec<Attack>,
    /// The world time (GetWorldTime's day and ms) when the run started; None in logs from
    /// before the runtime wrote it.
    pub time: Option<(u32, u32)>,
    /// rand's seed when the run started (the thread's, `_getptd`); None in logs from
    /// before the runtime wrote it.
    pub seed: Option<u32>,
}

impl Run {
    /// The run's engine calls, in order (nested runs' left out).
    pub fn calls(&self) -> impl Iterator<Item = &Call> {
        self.events.iter().filter_map(|e| match e {
            Event::Call(c) => Some(c),
            Event::Run(_) => None,
        })
    }

    /// Engine calls in this run and every run inside it.
    pub fn call_count(&self) -> usize {
        self.events
            .iter()
            .map(|e| match e {
                Event::Call(_) => 1,
                Event::Run(r) => r.call_count(),
            })
            .sum()
    }

    /// Whether this run is a stored action resuming (DelayCommand, AssignCommand,
    /// ActionDoCommand) rather than a script from its start.
    pub fn is_stored_action(&self) -> bool {
        self.start != 0
    }
}

/// The top-level runs of a session log, in order. Runs still open where the log ends are
/// kept without an end.
pub fn parse(text: &str) -> Result<Vec<Run>, String> {
    let mut open: Vec<Run> = Vec::new();
    let mut done = Vec::new();
    // Spawns outside any run, for the next top-level run.
    let mut loose: Vec<Spawn> = Vec::new();
    let mut loose_attacks: Vec<Attack> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let bad = || format!("line {}: can't parse {line:?}", n + 1);
        match f.first() {
            Some(&"R") if f.len() >= 11 => {
                let self_raw = u32::from_str_radix(f[4], 16).map_err(|_| bad())?;
                open.push(Run {
                    seq: f[1].parse().map_err(|_| bad())?,
                    depth: f[2].parse().map_err(|_| bad())?,
                    name: f[3].to_string(),
                    self_object: (f[5] == "1").then_some(self_raw),
                    self_raw,
                    hash: f[6].to_string(),
                    code_len: f[7].parse().map_err(|_| bad())?,
                    start: f[8].parse().map_err(|_| bad())?,
                    bp: f[9].parse().map_err(|_| bad())?,
                    stack: values(f[10])?,
                    events: Vec::new(),
                    end: None,
                    spawns: if open.is_empty() { std::mem::take(&mut loose) } else { Vec::new() },
                    attacks: if open.is_empty() { std::mem::take(&mut loose_attacks) } else { Vec::new() },
                    time: if f.len() >= 13 {
                        let hex = |t: &str| u32::from_str_radix(t, 16).map_err(|_| bad());
                        Some((hex(f[11])?, hex(f[12])?))
                    } else {
                        None
                    },
                    seed: if f.len() >= 14 { Some(u32::from_str_radix(f[13], 16).map_err(|_| bad())?) } else { None },
                })
            }
            Some(&"S") if f.len() >= 6 => {
                let float = |t: &str| u32::from_str_radix(t, 16).map(f32::from_bits).map_err(|_| bad());
                let xyz: Vec<&str> = f[2].split(',').collect();
                if xyz.len() != 3 {
                    return Err(bad());
                }
                let faction: i64 = f[4].parse().map_err(|_| bad())?;
                let spawn = Spawn {
                    template: f[1].to_string(),
                    position: [float(xyz[0])?, float(xyz[1])?, float(xyz[2])?],
                    facing: float(f[3])?,
                    faction: u32::try_from(faction).ok(),
                    id: u32::from_str_radix(f[5], 16).map_err(|_| bad())?,
                };
                match open.first_mut() {
                    Some(top) => top.spawns.push(spawn),
                    None => loose.push(spawn),
                }
            }
            Some(&"A") if f.len() >= 6 => {
                let hex = |t: &str| u32::from_str_radix(t, 16).map_err(|_| bad());
                let time = if f.len() >= 8 { Some((hex(f[6])?, hex(f[7])?)) } else { None };
                let attack = Attack { attacker: hex(f[1])?, target: hex(f[2])?, seed_in: hex(f[3])?, seed_out: hex(f[4])?, via: f[5].bytes().next().unwrap_or(b'?'), time };
                match open.first_mut() {
                    Some(top) => top.attacks.push(attack),
                    None => loose_attacks.push(attack),
                }
            }
            Some(&"C") if f.len() >= 6 => {
                let call = Call {
                    routine: f[1].parse().map_err(|_| bad())?,
                    argc: f[2].parse().map_err(|_| bad())?,
                    result: f[3].parse().map_err(|_| bad())?,
                    args: values(f[4])?,
                    returns: values(f[5])?,
                };
                // A call outside any run (the runtime own self-tests) isn't part of a script.
                if let Some(run) = open.last_mut() {
                    run.events.push(Event::Call(call));
                }
            }
            Some(&"E") if f.len() >= 5 => {
                let mut run = open.pop().ok_or_else(bad)?;
                if run.seq.to_string() != f[1] {
                    return Err(bad());
                }
                run.end = Some((f[2].parse().map_err(|_| bad())?, values(f[4])?));
                match open.last_mut() {
                    Some(outer) => outer.events.push(Event::Run(run)),
                    None => done.push(run),
                }
            }
            _ if line.is_empty() => {}
            _ => return Err(bad()),
        }
    }
    // Cut off: close what's open, innermost first.
    while let Some(run) = open.pop() {
        match open.last_mut() {
            Some(outer) => outer.events.push(Event::Run(run)),
            None => done.push(run),
        }
    }
    Ok(done)
}

/// A comma-separated list of recorded values.
pub fn values(list: &str) -> Result<Vec<Value>, String> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    list.split(',').map(value).collect()
}

/// One recorded value.
pub fn value(text: &str) -> Result<Value, String> {
    let (kind, raw) = text.split_once(':').ok_or_else(|| format!("bad value {text:?}"))?;
    let hex = |s: &str| u32::from_str_radix(s, 16).map_err(|_| format!("bad value {text:?}"));
    Ok(match kind {
        "i" => Value::Int(raw.parse().map_err(|_| format!("bad value {text:?}"))?),
        "f" => Value::Float(f32::from_bits(hex(raw)?)),
        "o" => Value::Object(hex(raw)?),
        "s" => Value::String(
            (0..raw.len() / 2)
                .map(|i| u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).map(|b| b as char))
                .collect::<Result<_, _>>()
                .map_err(|_| format!("bad value {text:?}"))?,
        ),
        k if k.starts_with('e') => Value::Engine(k[1..].parse().map_err(|_| format!("bad value {text:?}"))?, hex(raw)?),
        _ => return Err(format!("unknown value {text:?}")),
    })
}

/// Equal as a recording can tell: floats by bits, engine structures only by kind (their
/// values are the game's pointers).
pub fn same_values(ours: &[Value], theirs: &[Value]) -> bool {
    ours.len() == theirs.len() && ours.iter().zip(theirs).all(|pair| same_value(pair.0, pair.1))
}

pub fn same_value(ours: &Value, theirs: &Value) -> bool {
    match (ours, theirs) {
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        (Value::Engine(a, _), Value::Engine(b, _)) => a == b,
        (a, b) => a == b,
    }
}

/// Where a run's code was saved: code/<hash>.ncs next to the log.
pub fn code_path(log: &Path, hash: &str) -> PathBuf {
    log.with_file_name("code").join(format!("{hash}.ncs"))
}

/// FNV-1a over the code (without its header), as the logs name the code they save.
pub fn code_hash(code: &[u8]) -> u64 {
    code.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_runs_come_before_the_call_that_ran_them() {
        let log = "R\t1\t0\touter\t0\t1\tab\t10\t0\t0\t\n\
                   C\t30\t2\t0\ts:41,o:7fffffff\to:2de\n\
                   R\t2\t1\tinner\t2de\t1\tcd\t5\t0\t1\ti:7\n\
                   C\t42\t1\t0\to:2de\ti:1\n\
                   E\t2\t0\t1\t\n\
                   C\t8\t3\t0\ti:0,o:2de,s:\t\n\
                   E\t1\t0\t0\t\n\
                   R\t3\t0\tcut\t7f000000\t0\tef\t5\t12\t0\t\n";
        let runs = parse(log).unwrap();
        assert_eq!(runs.len(), 2);
        let outer = &runs[0];
        assert_eq!((outer.name.as_str(), outer.self_object, outer.call_count()), ("outer", Some(0), 3));
        assert!(matches!(&outer.events[1], Event::Run(r) if r.name == "inner" && r.stack == [Value::Int(7)]));
        assert_eq!(outer.calls().map(|c| c.routine).collect::<Vec<_>>(), [30, 8]);
        assert_eq!(outer.calls().nth(1).unwrap().args, [Value::Int(0), Value::Object(0x2de), Value::String(String::new())]);
        let cut = &runs[1];
        assert_eq!((cut.self_object, cut.end.clone(), cut.is_stored_action()), (None, None, true));
    }

    #[test]
    fn spawns_belong_to_the_top_level_run_they_were_made_in() {
        // Before any run (kept for the next one), inside a top-level run, and inside a nested
        // one (still the top-level run's: the runtime spawns before its first call).
        let log = "S\tg_dark_mas01m\tc08eb852,c10eb852,be0f5c29\t42b40000\t11\t2fe\n\
                   R\t1\t0\tk_def_heartbt\t2de\t1\tab\t10\t0\t0\t\n\
                   S\tn_darkjedim\tbfc66666,410028f6,be3851ec\t43870000\t-1\t7f000000\n\
                   R\t2\t1\tinner\t2de\t1\tcd\t5\t0\t1\t\n\
                   S\tg_darkjedi03\t40cf0a3d,c0e80000,be3851ec\t42b40000\t12\t300\n\
                   E\t2\t0\t1\t\n\
                   C\t42\t1\t0\to:2de\ti:1\n\
                   E\t1\t0\t0\t\n\
                   R\t3\t0\tnext\t2de\t1\tef\t5\t0\t0\t\n\
                   E\t3\t0\t0\t\n";
        let runs = parse(log).unwrap();
        assert_eq!(runs.len(), 2);
        let spawns = &runs[0].spawns;
        assert_eq!(spawns.iter().map(|s| (s.template.as_str(), s.faction, s.id)).collect::<Vec<_>>(), [
            ("g_dark_mas01m", Some(11), 0x2fe),
            ("n_darkjedim", None, 0x7f00_0000),
            ("g_darkjedi03", Some(12), 0x300)
        ]);
        assert_eq!((spawns[0].position, spawns[0].facing), ([-4.46, -8.92, -0.14], 90.0));
        assert_eq!(runs[0].call_count(), 1);
        assert!(runs[1].spawns.is_empty());
        assert!(parse("S\tx\t1,2\t0\t1\t2fe\n").is_err());
    }

    #[test]
    fn attacks_belong_to_the_next_top_level_run_or_the_one_they_happened_in() {
        let log = "A\t301\t305\t1234abcd\t5678ef01\ta\t4a\t14\n\
                   A\t305\t301\t5678ef01\t9abc0000\tc\n\
                   R\t1\t0\tk_ai_master\t301\t1\tab\t10\t0\t0\t\n\
                   R\t2\t1\tinner\t301\t1\tcd\t5\t0\t1\t\n\
                   A\t303\t307\t1\t2\ta\n\
                   E\t2\t0\t1\t\n\
                   E\t1\t0\t0\t\n\
                   R\t3\t0\tnext\t2de\t1\tef\t5\t0\t0\t\t4a\t20\n\
                   E\t3\t0\t0\t\n\
                   R\t4\t0\tseeded\t2de\t1\tef\t5\t0\t0\t\t4a\t30\t1234abcd\n\
                   E\t4\t0\t0\t\n";
        let runs = parse(log).unwrap();
        assert_eq!(runs[0].attacks, [
            Attack { attacker: 0x301, target: 0x305, seed_in: 0x1234_abcd, seed_out: 0x5678_ef01, via: b'a', time: Some((0x4a, 0x14)) },
            Attack { attacker: 0x305, target: 0x301, seed_in: 0x5678_ef01, seed_out: 0x9abc_0000, via: b'c', time: None },
            Attack { attacker: 0x303, target: 0x307, seed_in: 1, seed_out: 2, via: b'a', time: None },
        ]);
        assert!(runs[1].attacks.is_empty());
        assert_eq!((runs[0].time, runs[1].time), (None, Some((0x4a, 0x20))));
        assert_eq!((runs[1].seed, runs[2].seed), (None, Some(0x1234_abcd)), "rand()'s seed after the time");
        assert!(parse("A\t301\t305\tzz\t1\ta\n").is_err());
    }

    #[test]
    fn values_decode() {
        assert_eq!(value("f:3f800000").unwrap(), Value::Float(1.0));
        assert_eq!(value("s:41e9").unwrap(), Value::String("A\u{e9}".into()));
        assert_eq!(value("e2:1234").unwrap(), Value::Engine(2, 0x1234));
        assert!(same_values(&[Value::Engine(1, 5)], &[Value::Engine(1, 9)]));
        assert!(!same_values(&[Value::Float(0.0)], &[Value::Float(-0.0)]));
    }
}
