//! `tsl replay`: re-runs script runs recorded in the game (legacy-hook with `scripts = record`)
//! on the Rust VM. Each engine call gets the game's recorded results, every argument is
//! checked against what the game passed, and the run's end (status and what it left on the
//! stack) is compared. A difference means the Rust VM and the game's disagree.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use tsl_nwscript::Type;
use tsl_nwscript::builtins;
use tsl_nwscript::ncs::{CODE_START, Ncs};
use tsl_nwscript::nss::Definitions;
use tsl_nwscript::vm::{Host, StoredAction, Value, Vm, VmError};

const MAX_REPORTED: usize = 25;
/// Returned by the replay host to stop a run once it has diverged.
const STOP: i32 = i32::MIN;

struct Run {
    seq: u64,
    name: String,
    hash: String,
    self_object: Option<u32>,
    start: usize,
    bp: usize,
    stack: Vec<Value>,
    calls: Vec<Call>,
    end: Option<(i32, Vec<Value>)>,
}

struct Call {
    routine: u16,
    argc: u8,
    result: i32,
    args: Vec<Value>,
    returns: Vec<Value>,
}

/// The newest session log next to this executable.
pub fn newest_log() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.with_file_name("scriptlogs");
    fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "log"))
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

pub fn run(log: &Path, defs: &Definitions) -> Result<(), Box<dyn Error>> {
    let runs = parse(&fs::read_to_string(log)?)?;
    let code_dir = log.with_file_name("code");
    let mut scripts: HashMap<String, Ncs> = HashMap::new();
    let (mut identical, mut calls) = (0usize, 0usize);
    let mut differences: Vec<String> = Vec::new();
    let mut by_script: HashMap<String, usize> = HashMap::new();

    for run in &runs {
        if !scripts.contains_key(&run.hash) {
            let bytes = fs::read(code_dir.join(format!("{}.ncs", run.hash)))?;
            scripts.insert(run.hash.clone(), Ncs::decode(&bytes)?);
        }
        let ncs = &scripts[&run.hash];
        calls += run.calls.len();
        match replay(run, ncs, defs) {
            Ok(()) => identical += 1,
            Err(why) => {
                *by_script.entry(run.name.clone()).or_default() += 1;
                differences.push(format!("run {} {} (from {:#x}): {why}", run.seq, run.name, run.start));
            }
        }
    }

    println!("{}: {} runs, {calls} engine calls", log.display(), runs.len());
    println!("  {identical} identical, {} different", differences.len());
    let mut worst: Vec<_> = by_script.into_iter().collect();
    worst.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (script, n) in worst.iter().take(10) {
        println!("  {n:>5}x {script}");
    }
    for difference in differences.iter().take(MAX_REPORTED) {
        println!("  DIFF {difference}");
    }
    Ok(())
}

/// Re-runs one recorded run; Err says where it first went differently.
fn replay(run: &Run, ncs: &Ncs, defs: &Definitions) -> Result<(), String> {
    let mut host = ReplayHost { defs, calls: run.calls.iter(), next: 0, difference: None };
    let mut vm = Vm::new(ncs);
    if let Some(object) = run.self_object {
        vm = vm.with_self(object);
    }
    let start = StoredAction { resume_at: CODE_START + run.start, stack: run.stack.clone(), bp: run.bp };
    let result = vm.run_action(&start, &mut host);
    if let Some(difference) = host.difference {
        return Err(difference);
    }
    let Some((status, left)) = &run.end else { return Err("no end recorded".into()) };
    let ours = match result {
        Ok(()) => 0,
        Err(e) => e.code(),
    };
    if ours != *status {
        return Err(format!("ended with {ours}, game {status}"));
    }
    if host.calls.len() > 0 {
        return Err(format!("game made {} more engine calls", host.calls.len()));
    }
    if ours == 0 {
        let ours_left = &vm.stack()[run.stack.len().min(vm.stack().len())..];
        if !same_values(ours_left, left) {
            return Err(format!("left {ours_left:?}, game {left:?}"));
        }
    }
    Ok(())
}

struct ReplayHost<'a> {
    defs: &'a Definitions,
    calls: std::slice::Iter<'a, Call>,
    next: usize,
    difference: Option<String>,
}

impl ReplayHost<'_> {
    fn stop(&mut self, why: String) -> Result<(), VmError> {
        self.difference = Some(why);
        Err(VmError::Engine(STOP))
    }
}

impl Host for ReplayHost<'_> {
    fn call(&mut self, vm: &mut Vm, routine: u16, argc: u8) -> Result<(), VmError> {
        let index = self.next;
        self.next += 1;
        let name = self.defs.functions.get(routine as usize).map_or("?", |f| f.name.as_str());
        let Some(call) = self.calls.next() else {
            return self.stop(format!("call {index}: {name}, but the game made no more calls"));
        };
        if (call.routine, call.argc) != (routine, argc) {
            let theirs = self.defs.functions.get(call.routine as usize).map_or("?", |f| f.name.as_str());
            return self.stop(format!("call {index}: {name} ({argc} args), game called {theirs} ({} args)", call.argc));
        }
        let Some(func) = self.defs.functions.get(routine as usize) else {
            return self.stop(format!("call {index}: unknown routine {routine}"));
        };
        let Some(params) = func.params.get(..argc as usize) else {
            return self.stop(format!(
                "call {index}: {} passed {argc} args, but definition only has {}",
                func.name,
                func.params.len()
            ));
        };
        let slots: usize = params.iter().map(|p| p.ty.slots()).sum();
        let mut ours = Vec::with_capacity(slots);
        for _ in 0..slots {
            ours.push(vm.pop()?);
        }
        ours.reverse();
        if !same_values(&ours, &call.args) {
            return self.stop(format!("call {index}: {name} got {ours:?}, game passed {:?}", call.args));
        }
        if params.iter().any(|p| p.ty == Type::Action) && vm.stored_action().is_none() {
            return self.stop(format!("call {index}: {name} takes an action, but none was stored"));
        }
        for value in &call.returns {
            vm.push(value.clone());
        }
        if call.result < 0 { Err(VmError::Engine(call.result)) } else { Ok(()) }
    }
}

/// Equal as the recording can tell: floats by bits, engine structures only by kind (their
/// values are the game's pointers, which the Rust VM never sees for ones it creates itself).
fn same_values(ours: &[Value], theirs: &[Value]) -> bool {
    ours.len() == theirs.len()
        && ours.iter().zip(theirs).all(|pair| match pair {
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Engine(a, _), Value::Engine(b, _)) => a == b,
            (a, b) => a == b,
        })
}

fn parse(text: &str) -> Result<Vec<Run>, String> {
    let mut open: Vec<Run> = Vec::new();
    let mut done = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let bad = || format!("line {}: can't parse {line:?}", n + 1);
        match f.first() {
            Some(&"R") if f.len() >= 11 => open.push(Run {
                seq: f[1].parse().map_err(|_| bad())?,
                name: f[3].to_string(),
                self_object: (f[5] == "1").then(|| u32::from_str_radix(f[4], 16)).transpose().map_err(|_| bad())?,
                hash: f[6].to_string(),
                start: f[8].parse().map_err(|_| bad())?,
                bp: f[9].parse().map_err(|_| bad())?,
                stack: values(f[10])?,
                calls: Vec::new(),
                end: None,
            }),
            Some(&"C") if f.len() >= 6 => {
                let run = open.last_mut().ok_or_else(bad)?;
                run.calls.push(Call {
                    routine: f[1].parse().map_err(|_| bad())?,
                    argc: f[2].parse().map_err(|_| bad())?,
                    result: f[3].parse().map_err(|_| bad())?,
                    args: values(f[4])?,
                    returns: values(f[5])?,
                });
            }
            Some(&"E") if f.len() >= 5 => {
                let mut run = open.pop().ok_or_else(bad)?;
                if run.seq.to_string() != f[1] {
                    return Err(bad());
                }
                run.end = Some((f[2].parse().map_err(|_| bad())?, values(f[4])?));
                done.push(run);
            }
            // A run still in progress when the log was cut off.
            _ if line.is_empty() => {}
            _ => return Err(bad()),
        }
    }
    Ok(done)
}

fn values(list: &str) -> Result<Vec<Value>, String> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    list.split(',').map(value).collect()
}

fn value(text: &str) -> Result<Value, String> {
    let (kind, raw) = text.split_once(':').ok_or_else(|| format!("bad value {text:?}"))?;
    let hex = |s: &str| u32::from_str_radix(s, 16).map_err(|_| format!("bad value {text:?}"));
    Ok(match kind {
        "i" => Value::Int(raw.parse().map_err(|_| format!("bad value {text:?}"))?),
        "f" => Value::Float(f32::from_bits(hex(raw)?)),
        "o" => Value::Object(hex(raw)?),
        "s" => {
            if !raw.is_ascii() || !raw.len().is_multiple_of(2) {
                return Err(format!("bad value {text:?}"));
            }
            Value::String(
                (0..raw.len() / 2)
                    .map(|i| u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).map(|b| b as char))
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("bad value {text:?}"))?,
            )
        }
        k if k.starts_with('e') => Value::Engine(k[1..].parse().map_err(|_| format!("bad value {text:?}"))?, hex(raw)?),
        _ => return Err(format!("unknown value {text:?}")),
    })
}

/// `tsl builtins`: checks the Rust engine functions against every recorded call of them: the
/// game's results for the same arguments.
pub fn check_builtins(logs: &[PathBuf], defs: &Definitions) -> Result<(), Box<dyn Error>> {
    // Per function: (identical, different, examples of differences).
    let mut results: std::collections::BTreeMap<&str, (usize, usize, Vec<String>)> = Default::default();
    for log in logs {
        for run in parse(&fs::read_to_string(log)?)? {
            for call in &run.calls {
                let Some(f) = defs.functions.get(call.routine as usize) else { continue };
                let Some(builtin) = builtins::find(&f.name) else { continue };
                let entry = results.entry(f.name.as_str()).or_default();
                let Some(params) = f.params.get(..call.argc as usize) else { continue };
                let ours = builtins::args_from_slots(params, &call.args).and_then(|a| builtin(&a));
                match ours {
                    Some(ours) if same_values(&ours, &call.returns) => entry.0 += 1,
                    // Left to the game: nothing to compare.
                    None => {}
                    Some(ours) => {
                        entry.1 += 1;
                        if entry.2.len() < 3 {
                            entry.2.push(format!("args {:?}: game {:?}, rust {ours:?}", call.args, call.returns));
                        }
                    }
                }
            }
        }
    }
    println!("{} logs; Rust engine functions against the game's recorded results:", logs.len());
    for (name, (same, different, examples)) in &results {
        println!("  {name:<20} {same:>6} identical {different:>4} different");
        for example in examples {
            println!("      {example}");
        }
    }
    let implemented = defs.functions.iter().filter(|f| builtins::find(&f.name).is_some()).count();
    println!("{implemented} engine functions implemented in Rust; {} seen in the logs", results.len());
    Ok(())
}

/// Every session log next to this executable.
pub fn all_logs() -> Vec<PathBuf> {
    let Ok(exe) = std::env::current_exe() else { return Vec::new() };
    let mut logs: Vec<PathBuf> = fs::read_dir(exe.with_file_name("scriptlogs"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "log"))
        .collect();
    logs.sort();
    logs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_rejects_non_ascii_and_odd_length_hex_without_panicking() {
        assert_eq!(value("s:4142").unwrap(), Value::String("AB".into()));
        assert!(value("s:414").is_err());
        assert!(value("s:éé").is_err());
    }
}
