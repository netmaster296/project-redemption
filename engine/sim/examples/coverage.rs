//! Which engine functions the script host answers, ranked by how often the recordings call the
//! ones it doesn't, and by how many of the game's own scripts call them.
//!
//! cargo run --release -p tsl-sim --example coverage -- SAVE [LOG|FOLDER...]
//!
//! Every routine of nwscript.nss is called once on the SAVE's world with default arguments
//! (0, 0.0, "", OBJECT_INVALID, a new engine structure) as the player's creature; one that
//! reaches the host's last arm answers "not modelled" and is listed with
//! - the number of times the LOGs (scriptlogs/session-*.log; a folder means every .log in it)
//! call it, and the number of logs that do;
//! - the number of the install's compiled scripts (BIFs, modules, rims) with an ACTION
//! instruction for it (the scripts a standalone game would run, recorded or not).
//! A routine that takes an `action` (DelayCommand, AssignCommand, ActionDoCommand) is answered from
//! a script's stored action (`stored_action_call`), which the probe has none of: counted as answered.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tsl_formats::{Archive, Install, ResType};
use tsl_nwscript::Type;
use tsl_nwscript::ncs::{Arg, Ncs};
use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Runner};
use tsl_sim::server::Server;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: coverage SAVE [LOG|FOLDER...]");
        std::process::exit(2);
    }
    let game: PathBuf = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let defs = tsl_sim::script::definitions(&game).expect("definitions");
    let server = Server::load_save(&game, Path::new(&args[0])).expect("the save");
    let me = server.party.creatures.first().copied().unwrap_or(0x7fff_ffff);
    let mut runner = Runner::new(server, defs.clone());

    // Every routine once, with default arguments: first with an object that doesn't exist (a
    // handler that looks the object up declines it), then, for those still unanswered, with the
    // player's creature as every object argument.
    let args_for = |f: &tsl_nwscript::nss::Function, object: u32| -> Vec<Value> {
        f.params
            .iter()
            .flat_map(|p| match p.ty {
                Type::Int => vec![Value::Int(0)],
                Type::Float => vec![Value::Float(0.0)],
                Type::String => vec![Value::String(String::new())],
                Type::Object => vec![Value::Object(object)],
                Type::Vector => vec![Value::Float(0.0); 3],
                Type::Engine(k) => vec![Value::Engine(k, 0)],
                Type::Void | Type::Action => Vec::new(),
            })
            .collect()
    };
    let mut unhandled: BTreeSet<String> = BTreeSet::new();
    let mut handled = 0;
    for f in &defs.functions {
        if f.params.iter().any(|p| p.ty == Type::Action) {
            handled += 1;
            continue;
        }
        let mut answer = runner.engine_call(&f.name, &args_for(f, 0x7f00_0000), me);
        if matches!(answer, Answer::NotModelled("not modelled")) {
            answer = runner.engine_call(&f.name, &args_for(f, me), me);
        }
        match answer {
            Answer::NotModelled("not modelled") => {
                unhandled.insert(f.name.clone());
            }
            _ => handled += 1,
        }
    }
    println!("{} routines: {handled} answered, {} not modelled", defs.functions.len(), unhandled.len());

    // How many of the install's scripts call each routine.
    let mut scripts: BTreeMap<String, u32> = BTreeMap::new();
    let mut total_scripts = 0u32;
    if std::env::var_os("COVERAGE_NO_SCRIPTS").is_none() {
        let install = Install::open(&game).expect("the install");
        let mut count = |ncs_bytes: Vec<u8>| {
            let Ok(ncs) = Ncs::decode(&ncs_bytes) else { return };
            total_scripts += 1;
            let routines: BTreeSet<u16> = ncs.instructions.iter().filter_map(|i| if let Arg::Action { routine, .. } = i.arg { Some(routine) } else { None }).collect();
            for r in routines {
                if let Some(f) = defs.functions.get(r as usize) {
                    *scripts.entry(f.name.clone()).or_default() += 1;
                }
            }
        };
        let ncs_type = ResType(2010);
        for bif in &install.bifs {
            for entry in bif.entries.iter().filter(|e| e.restype == ncs_type) {
                if let Ok(bytes) = bif.read(entry) {
                    count(bytes);
                }
            }
        }
        for path in install.archive_paths().expect("archives") {
            let Ok(archive) = Archive::open(&path) else { continue };
            for entry in archive.entries.iter().filter(|e| e.restype == ncs_type) {
                if let Ok(bytes) = archive.read(entry) {
                    count(bytes);
                }
            }
        }
        println!("{total_scripts} compiled scripts in the install");
    }

    // How often the recordings call them.
    let mut logs: Vec<PathBuf> = Vec::new();
    for a in &args[1..] {
        let p = PathBuf::from(a);
        if p.is_dir() {
            logs.extend(tsl_sim::replay::session_logs(&p));
        } else {
            logs.push(p);
        }
    }
    let mut calls: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    let mut total = 0u64;
    let mut sessions = 0;
    for log in &logs {
        let Ok(session) = tsl_sim::replay::Session::open(log) else { continue };
        sessions += 1;
        for (name, n) in tsl_sim::replay::routine_counts(&session, &defs) {
            total += n;
            if unhandled.contains(&name) {
                let e = calls.entry(name).or_default();
                e.0 += n;
                e.1 += 1;
            }
        }
    }
    if sessions > 0 {
        let not: u64 = calls.values().map(|c| c.0).sum();
        println!("{sessions} logs, {total} engine calls, {not} of them to routines not modelled ({} routines)", calls.len());
    }
    let mut ranked: Vec<&String> = unhandled.iter().collect();
    ranked.sort_by(|a, b| {
        let (ca, cb) = (calls.get(*a).map_or(0, |c| c.0), calls.get(*b).map_or(0, |c| c.0));
        cb.cmp(&ca).then(scripts.get(*b).cmp(&scripts.get(*a))).then(a.cmp(b))
    });
    println!("  {:36} {:>10} {:>9} {:>9}", "routine", "calls", "in logs", "scripts");
    for name in ranked {
        let (n, in_logs) = calls.get(name).copied().unwrap_or_default();
        let s = scripts.get(name).copied().unwrap_or(0);
        if n > 0 || s > 0 {
            println!("  {name:36} {n:10} {in_logs:9} {s:9}");
        }
    }
    let silent = unhandled.iter().filter(|n| !calls.contains_key(*n) && !scripts.contains_key(*n)).count();
    println!("not modelled and called by no log and no script: {silent}");
}
