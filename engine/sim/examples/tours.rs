//! The replay over many recorded sessions at once, summed per routine:
//!
//! cargo run --release -p tsl-sim --example tours -- SAVE LOG... [--all] [--reasons] [--movement] [--routines NAME,NAME...]
//!
//! For each LOG (scriptlogs/session-*.log) that loaded SAVE, the replay (`tsl_sim::replay`)
//! runs; the totals and each routine's same / different / not modelled are summed. With
//! --routines only those routines are listed (default: every routine with a difference or a
//! call not modelled).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut wanted: Option<Vec<String>> = None;
    if let Some(at) = args.iter().position(|a| a == "--routines") {
        wanted = args.get(at + 1).map(|list| list.split(',').map(str::to_string).collect());
        args.drain(at..(at + 2).min(args.len()));
    }
    // --all: every routine's row (default: those with a difference or a call not modelled).
    let all = match args.iter().position(|a| a == "--all") {
        Some(at) => {
            args.remove(at);
            true
        }
        None => false,
    };
    // --reasons: under each routine, why the simulation didn't answer.
    let e_reasons = match args.iter().position(|a| a == "--reasons") {
        Some(at) => {
            args.remove(at);
            true
        }
        None => false,
    };
    // --movement: the replay with the action queue running (as `scripts replay ... movement`).
    let movement = match args.iter().position(|a| a == "--movement") {
        Some(at) => {
            args.remove(at);
            true
        }
        None => false,
    };
    if args.len() < 2 {
        eprintln!("usage: tours SAVE LOG... [--all] [--reasons] [--movement] [--routines NAME,NAME...]");
        std::process::exit(2);
    }
    let game: PathBuf = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let save = Path::new(&args[0]);
    let defs = match tsl_sim::script::definitions(&game) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let (mut calls, mut same, mut different, mut not_modelled, mut rand, mut runs, mut matched) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut routines: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
    let mut examples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut reasons: BTreeMap<String, BTreeMap<&'static str, u64>> = BTreeMap::new();
    let mut tours = 0;
    for log in &args[1..] {
        let session = match tsl_sim::replay::Session::open(Path::new(log)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{log}: {e}");
                continue;
            }
        };
        let report = match tsl_sim::replay::replay_with(&game, save, &session, &defs, None, movement) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{log}: {e}");
                continue;
            }
        };
        tours += 1;
        println!(
            "{}: {} runs, {} matched; {} calls, {} same, {} different, {} not modelled",
            Path::new(log).file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()),
            report.runs,
            report.runs_matched,
            report.calls,
            report.calls_same,
            report.calls_different,
            report.calls_not_modelled
        );
        calls += report.calls;
        same += report.calls_same;
        different += report.calls_different;
        not_modelled += report.calls_not_modelled;
        rand += report.calls_rand;
        runs += report.runs;
        matched += report.runs_matched;
        for (name, r) in &report.routines {
            let e = routines.entry(name.clone()).or_default();
            e.0 += r.same;
            e.1 += r.different;
            e.2 += r.not_modelled;
            for (why, n) in &r.reasons {
                *reasons.entry(name.clone()).or_default().entry(why).or_default() += n;
            }
            let shown = examples.entry(name.clone()).or_default();
            for x in &r.examples {
                if shown.len() < 4 {
                    shown.push(x.clone());
                }
            }
        }
    }
    println!("{tours} sessions: {runs} runs ({matched} matched every call); {calls} engine calls: {same} same, {different} different, {not_modelled} not modelled, {rand} rand-dependent");
    for (name, (s, d, n)) in &routines {
        let show = match &wanted {
            Some(list) => list.iter().any(|w| w == name),
            None => all || *d > 0 || *n > 0,
        };
        if show {
            println!("  {name:32} {s:8} same {d:7} different {n:7} not modelled");
            for (why, n) in reasons.get(name).into_iter().flatten() {
                if *n > 0 && (e_reasons || wanted.is_some()) {
                    println!("      {n:8} not modelled: {why}");
                }
            }
            if wanted.is_some() {
                for x in examples.get(name).into_iter().flatten() {
                    println!("      {x}");
                }
            }
        }
    }
}
