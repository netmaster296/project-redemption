use std::path::PathBuf;

use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::{Value, VmError};
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_sim::script::{Answer, ENGINE_TALENT, Engine, Lenient, Observer, RunInfo, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

struct Recorder {
    lenient: Lenient,
    runs: Vec<String>,
    calls: Vec<String>,
    /// The impact scripts' calls (k_sup_*): the run, the routine, the arguments and the answer
    /// as the scriptlog writes them ([`logged`]).
    impact: Vec<(String, u16, Vec<String>, Vec<String>)>,
}

/// A value as the runtime scriptlog writes it: `i:N`, `f:` and the bits in hex, `o:` the id in
/// hex, `s:` the bytes in hex; an engine structure `eK:` with its address, which can't match
/// the simulation's handle, so it is written `eK:*` here and in [`recorded_run`].
fn logged(v: &Value) -> String {
    match v {
        Value::Int(i) => format!("i:{i}"),
        Value::Float(f) => format!("f:{:08x}", f.to_bits()),
        Value::Object(o) => format!("o:{o:x}"),
        Value::String(t) => format!("s:{}", t.bytes().map(|b| format!("{b:02x}")).collect::<String>()),
        Value::Engine(k, _) => format!("e{k}:*"),
    }
}

/// The `nth` recorded run of `script` in a session of the scriptlog (TSL_SCRIPTLOGS or the main
/// repo's): its object (the `R` line's, hex) and its calls (`C` lines: routine, arguments in
/// parameter order, answer) up to its `E` line, nested runs left out; None without the recording.
fn recorded_run(session: &str, script: &str, nth: usize) -> Option<(u32, Vec<(u16, Vec<String>, Vec<String>)>)> {
    let log = env_or("TSL_SCRIPTLOGS", "").join(session);
    let text = std::fs::read_to_string(&log).ok()?;
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r').split('\t').collect::<Vec<_>>());
    let start = lines.by_ref().filter(|f| f.len() > 4 && f[0] == "R" && f[3] == script).nth(nth)?;
    let (number, object) = (start[1].to_string(), u32::from_str_radix(start[4], 16).ok()?);
    let field = |f: Option<&&str>| -> Vec<String> {
        let f = f.copied().unwrap_or("");
        if f.is_empty() {
            return Vec::new();
        }
        f.split(',').map(|v| if v.starts_with('e') { format!("{}:*", &v[..v.find(':').unwrap_or(v.len())]) } else { v.to_string() }).collect()
    };
    let mut calls = Vec::new();
    let mut depth = 0;
    for f in lines {
        match f[0] {
            "R" => depth += 1,
            "E" if depth > 0 => depth -= 1,
            "E" if f.get(1) == Some(&number.as_str()) => return Some((object, calls)),
            // The log writes the arguments as they lie on the stack: the last parameter first.
            "C" if depth == 0 => calls.push((f[1].parse().ok()?, field(f.get(4)).into_iter().rev().collect(), field(f.get(5)))),
            _ => {}
        }
    }
    None
}

impl Observer for Recorder {
    fn run_started(&mut self, run: &RunInfo) {
        self.runs.push(run.script.clone());
    }
    fn run_ended(&mut self, _run: &RunInfo, _result: &Result<(), VmError>) {}
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        self.calls.push(name.to_string());
        let answer = self.lenient.call(routine, name, args, ours);
        if let Some(run) = self.runs.last().filter(|r| r.starts_with("k_sup")) {
            let pushed = match &answer {
                Answer::Push(v) => v.iter().map(logged).collect(),
                other => vec![format!("{other:?}")],
            };
            self.impact.push((run.clone(), routine, args.iter().map(logged).collect(), pushed));
        }
        answer
    }
}

fn hit_points(r: &Runner, id: u32) -> i32 {
    r.server.area.as_ref().unwrap().creature(ObjectId(id)).unwrap().data.object.current_hp as i32
}

/// A party medpac with a useable cast-spell property: its id, the property's index, its spell
/// row, its stack and cost value.
fn medpac(r: &Runner) -> Option<(u32, usize, u16, u32, u16)> {
    r.server.party.items.iter().find_map(|i| {
        let index = i.properties[0].iter().position(|p| p.kind == 10 && p.useable != 0 && p.upgrade_type == 0xff)?;
        let p = &i.properties[0][index];
        i.object.tag.to_ascii_lowercase().starts_with(b"g_i_medeqpmnt").then_some((i.object.id.0, index, p.subtype, i.stack_size, p.cost_value))
    })
}

fn stack_of(r: &Runner, item: u32) -> Option<u32> {
    r.server.party.items.iter().find(|i| i.object.id.0 == item).map(|i| i.stack_size)
}

fn kinds(r: &Runner, id: u32) -> Vec<u32> {
    r.server.state(id).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect()).unwrap_or_default()
}

#[test]
fn a_medpac_talent_goes_through_the_round_to_the_item_cast() {
    let Some((mut r, lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let Some((item, index, spell, stack, cost_value)) = medpac(&r) else {
        eprintln!("no medpac with a cast-spell property; skipped");
        return;
    };
    let full = hit_points(&r, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp((full / 2).max(1));
    }
    let hurt = hit_points(&r, pc);
    r.clear_all_actions(pc, true);
    // ActionUseTalentOnObject(an item's talent, the player): AddUseTalentOnObjectActions with the
    // item given is UseItem(item, property, 0, the target, its
    // position, the caller's area, 0).
    let h = r.new_engine(Engine::Talent { kind: 0, id: spell as i32, item, property: index as i32, class: 0xff, caster_level: 0xff, meta: 0xff });
    let called = tsl_sim::cast::use_talent(&mut r, pc, "ActionUseTalentOnObject", &[Value::Engine(ENGINE_TALENT, h), Value::Object(pc)]);
    assert_eq!(called, tsl_sim::actions::Called::Done);
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let action = r.creature_of(pc).unwrap().data.combat_round.actions.iter().find(|a| a.kind == 10).cloned().expect("the round's item cast action");
    let raw = action.raw.expect("its words");
    assert_eq!((raw[0x64 / 4], raw[0x68 / 4], raw[0x6c / 4]), (item, index as u32, 0));
    assert_eq!([raw[0x38 / 4], raw[0x3c / 4], raw[0x40 / 4]], at.map(f32::to_bits));
    assert_eq!((raw[0x44 / 4], raw[0x48 / 4], raw[0x84 / 4]), (pc, 0, 0));
    assert_eq!((raw[0x14 / 4], raw[0x18 / 4], raw[0x7c / 4]), (0x7f00_0000, 1, 4), "ClearData's values");
    assert_eq!(kinds(&r, pc), vec![kind::COMBAT], "the combat action at the queue's end");

    let mut rec = Recorder { lenient, runs: Vec::new(), calls: Vec::new(), impact: Vec::new() };
    // The combat action takes the round's action (AIActionCombat's case 10): the cast node at the
    // front with the facing and the check in front of it (0x11, 0x13, 0x2e), the combat action
    // behind them (answer 4: to the back). The player is its own target: the check (in its own
    // use range) and the facing finish in the same update, which leaves the cast at the head.
    let mut saw_nodes = None;
    for _ in 0..30 {
        r.frame(33_333, &mut rec);
        let k = kinds(&r, pc);
        if k.contains(&kind::ITEM_CAST_SPELL) {
            saw_nodes = Some(k);
            break;
        }
    }
    let nodes = saw_nodes.expect("AIActionCombat queued the item cast");
    assert_eq!(nodes, vec![kind::ITEM_CAST_SPELL, kind::COMBAT], "{nodes:x?}");
    let cast_node = r.server.state(pc).unwrap().actions.nodes.iter().find(|n| n.kind == kind::ITEM_CAST_SPELL).unwrap().clone();
    assert_eq!(cast_node.params[..4], [Param::Object(item), Param::Int(index as i32), Param::Int(0), Param::Object(pc)]);
    for _ in 0..300 {
        r.frame(33_333, &mut rec);
    }
    if cost_value == 1 && stack > 1 {
        assert_eq!(stack_of(&r, item), Some(stack - 1), "one use taken off the stack");
    }
    eprintln!("medpac {item:#x} (spell {spell}, cost value {cost_value}): hit points {hurt} -> {}; scripts {:?}", hit_points(&r, pc), rec.runs.iter().filter(|s| s.starts_with("k_sup") || s.starts_with("k_sp")).collect::<Vec<_>>());
    assert!(rec.calls.iter().any(|c| c == "GetSpellId") && rec.calls.iter().any(|c| c == "ApplyEffectToObject"), "the impact script ran: {:?}", rec.runs);
    assert!(hit_points(&r, pc) > hurt, "healed");

    let Some((caller, recorded)) = recorded_run("test session.log", "k_sup_healing", 0) else {
        eprintln!("no recorded interaction session (test session.log); the comparison skipped");
        return;
    };
    assert_eq!(caller, pc, "the recorded run's caller is the player");
    let ours: Vec<_> = rec.impact.iter().filter(|c| c.0 == "k_sup_healing").map(|c| (c.1, c.2.clone(), c.3.clone())).collect();
    let stats = |c: &(u16, Vec<String>, Vec<String>)| match c.0 {
        315 | 331 => (c.0, c.1.clone(), Vec::new()),
        78 => (c.0, Vec::new(), c.2.clone()),
        _ => c.clone(),
    };
    assert_eq!(recorded.iter().map(|c| c.0).collect::<Vec<_>>(), [248, 315, 331, 78, 752, 220, 168], "the recording's routines");
    assert_eq!(ours.iter().map(stats).collect::<Vec<_>>(), recorded.iter().map(stats).collect::<Vec<_>>(), "k_sup_healing's calls against the game's");
}

/// A grenade thrown at another creature of the area (the nearest one): UseItem from the talent
/// with the target, AIActionCombat's case 10 (a grenade's item, base item type 6, keeps its target
/// whatever FORCEHOSTILE says), AddItemCastSpellActions from the round (a creature
/// target: the facing and the check; a move into the spell's range when it is farther), the
/// item cast action throwing it.
#[test]
fn a_grenade_thrown_at_a_creature() {
    let Some((mut r, lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let found = r.server.party.items.iter().find_map(|i| {
        let index = i.properties[0].iter().position(|p| p.kind == 10 && p.useable != 0 && p.upgrade_type == 0xff)?;
        let p = &i.properties[0][index];
        i.object.tag.to_ascii_lowercase().windows(4).any(|w| w == b"gren").then_some((i.object.id.0, index, p.subtype, i.stack_size, p.cost_value))
    });
    let Some((item, index, spell, stack, cost_value)) = found else {
        eprintln!("no grenade with a cast-spell property; skipped");
        return;
    };
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let target = r
        .server
        .area
        .as_ref()
        .unwrap()
        .objects
        .values()
        .filter_map(|t| if let Thing::Creature(c) = t { Some((c.data.object.id.0, c.data.object.position())) } else { None })
        .filter(|(id, _)| *id != pc)
        .min_by(|a, b| {
            let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
            d(a.1).total_cmp(&d(b.1))
        });
    let Some((target, target_at)) = target else {
        eprintln!("no other creature in the area; skipped");
        return;
    };
    r.clear_all_actions(pc, true);
    let h = r.new_engine(Engine::Talent { kind: 0, id: spell as i32, item, property: index as i32, class: 0xff, caster_level: 0xff, meta: 0xff });
    tsl_sim::cast::use_talent(&mut r, pc, "ActionUseTalentOnObject", &[Value::Engine(ENGINE_TALENT, h), Value::Object(target)]);
    let action = r.creature_of(pc).unwrap().data.combat_round.actions.iter().find(|a| a.kind == 10).cloned().expect("the round's item cast action");
    let raw = action.raw.unwrap();
    assert_eq!((raw[0x64 / 4], raw[0x44 / 4]), (item, target));
    assert_eq!([raw[0x38 / 4], raw[0x3c / 4], raw[0x40 / 4]], target_at.map(f32::to_bits), "the target's position as the point");
    let mut rec = Recorder { lenient, runs: Vec::new(), calls: Vec::new(), impact: Vec::new() };
    let mut queued = None;
    for _ in 0..30 {
        r.frame(33_333, &mut rec);
        if let Some(n) = r.server.state(pc).unwrap().actions.nodes.iter().find(|n| n.kind == kind::ITEM_CAST_SPELL) {
            queued = Some(n.clone());
            break;
        }
    }
    // The save's nearest creature is in the player's visible list as seen, so
    // AddItemCastSpellActions from the round queues the cast node.
    let seen = r.server.state(pc).unwrap().perception.visible.iter().find(|e| e.id == target).map(|e| e.flags);
    let node = queued.unwrap_or_else(|| panic!("no item cast node for the grenade (the target's visible entry {seen:?})"));
    assert_eq!(node.params[..4], [Param::Object(item), Param::Int(index as i32), Param::Int(0), Param::Object(target)]);
    // The point the cast node carries is the one passed in (the target's position at UseItem).
    assert_eq!([node.word(4), node.word(5), node.word(6)], target_at.map(f32::to_bits));
    for _ in 0..300 {
        r.frame(33_333, &mut rec);
    }
    eprintln!("grenade {item:#x} (spell {spell}, cost value {cost_value}, stack {stack} -> {:?}) at {target:#x}; scripts {:?}", stack_of(&r, item), rec.runs.iter().filter(|s| s.starts_with("k_s")).collect::<Vec<_>>());
    if cost_value == 1 && stack > 1 {
        assert_eq!(stack_of(&r, item), Some(stack - 1), "one grenade used");
    }
    // The impact script ran as the thrower with the grenade's spell (no recording on this save
    // throws one; the recorded grenades are other spells on other saves).
    assert!(rec.runs.iter().any(|s| s == "k_sup_grenade"), "k_sup_grenade ran: {:?}", rec.runs);
    let first = rec.impact.iter().find(|c| c.0 == "k_sup_grenade").expect("its calls");
    assert_eq!((first.1, &first.3[..]), (248, &[format!("i:{spell}")][..]), "GetSpellId answers the grenade's spell");
}
