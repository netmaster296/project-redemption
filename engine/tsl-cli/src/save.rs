//! `tsl save`: look inside a saved game, and make edited copies of saves for testing particular
//! situations (a story flag set, a counter at some value) without playing up to them.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use tsl_formats::erf::Erf;
use tsl_formats::gff::{Gff, LocString, Struct, Value};
use tsl_formats::save::party::{NPC_NAMES, PUPPET_NAMES, npc_name};
use tsl_formats::save::{self, Edits, GIT_LISTS, GLOBALS_FILE, GitObject, Globals, ModuleState, ObjectKind, Save};
use tsl_formats::tlk::Tlk;
use tsl_formats::{Entry, ResType, Result as FormatResult};

const RES: ResType = ResType(0);
const UTC: ResType = ResType(2027);
const SAV: ResType = ResType(2057);

pub const USAGE: &str = "\
usage: redemption-cli save <command> SAVE ...

SAVE is a save's folder, such as \"000018 - Game17\" in cloudsaves\\<account> in the game folder.

commands:
  info SAVE                summary: the load-screen details, the party, the module the player is in
  globals SAVE [TEXT]      global variables, or those whose names contain TEXT
  party SAVE               the party table: members, NPCs, influence, credits, journal, logs
  set SAVE OUT [OPTIONS]   copy SAVE into the new folder OUT, changed by:
      --number NAME=VALUE    a global number (-128 to 127)
      --bool NAME=0|1        a global boolean
      --name TEXT            the save's name on the load screen
                           (options repeat; files no option touches are copied as they are)
  verify DIR               parse every save in DIR, and check that the GFF writer keeps every
                           value of every GFF in them (and count those it reproduces exactly)

Names stored as talk-table references are looked up in the game's dialog.tlk when it's found.";

/// The usage with the commands other files add.
pub fn usage() -> String {
    let (head, tail) = USAGE.split_once("

Names stored").unwrap_or((USAGE, ""));
    format!("{head}
{}

Names stored{tail}", crate::savewrite::USAGE)
}

const GFF_VERSION: &[u8] = b"V3.2";

pub fn run(game: Option<&Path>, args: &[String]) -> Result<(), Box<dyn Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let open = || -> Result<Save, Box<dyn Error>> { Ok(Save::open(arg(1).ok_or(USAGE)?)?) };
    match arg(0) {
        Some("info") => info(&open()?, talk_table(game).as_ref()),
        Some("globals") => {
            let save = open()?;
            print_globals(save.globals.as_ref().ok_or(format!("no {GLOBALS_FILE}"))?, arg(2));
            Ok(())
        }
        Some("party") => party(&open()?),
        Some("set") => set(&args[1..]),
        Some("verify") => verify(Path::new(arg(1).ok_or(USAGE)?)),
        Some("write") => crate::savewrite::write(game, &args[1..]),
        _ => {
            println!("{}", usage());
            Ok(())
        }
    }
}

fn talk_table(game: Option<&Path>) -> Option<Tlk> {
    Tlk::parse(fs::read(game?.join("dialog.tlk")).ok()?).ok()
}

fn info(save: &Save, tlk: Option<&Tlk>) -> Result<(), Box<dyn Error>> {
    println!("{}", save.dir.display());
    let missing = save.missing();
    if !missing.is_empty() {
        println!("{:<11}{}", "missing", missing.join(", "));
    }
    if let Some(info) = &save.info {
        let name = match &info.save_name {
            Some(name) => format!("{name:?}"),
            None if info.autosave => "(autosave)".to_string(),
            None => "(none)".to_string(),
        };
        println!("{:<11}{name}, number {}", "save", info.save_number);
        println!("{:<11}{} (local time)", "saved", date_time(info.timestamp).unwrap_or_else(|| info.timestamp.to_string()));
        println!("{:<11}{}", "played", duration(info.seconds_played));
        println!("{:<11}{}", "PC", info.pc_name);
        match info.area_name.as_str() {
            "" => println!("{:<11}module {}", "area", info.last_module),
            area => println!("{:<11}{area} (module {})", "area", info.last_module),
        }
        let portraits: Vec<&str> = info.portraits.iter().map(|p| p.as_str()).collect();
        println!("{:<11}{}", "portraits", portraits.join(" "));
        let cheats = if info.cheat_used == 0 { "none recorded".to_string() } else { format!("used (CHEATUSED {})", info.cheat_used) };
        println!("{:<11}{cheats}", "cheats");
        let story: Vec<String> = info.story_hints.iter().map(i64::to_string).collect();
        println!("{:<11}gameplay {}, story {}", "hints", info.gameplay_hint, story.join(" "));
    }
    if let Some(g) = &save.globals {
        let (booleans, numbers, strings, locations) = (g.booleans.len(), g.numbers.len(), g.strings.len(), g.locations.len());
        println!("{:<11}{booleans} booleans, {numbers} numbers, {strings} strings, {locations} locations", "globals");
    }
    if let Some(party) = &save.party {
        let members: Vec<String> = party.members.iter().map(|m| npc(m.npc)).collect();
        let members = if members.is_empty() { "PC only".to_string() } else { format!("PC, {}", members.join(", ")) };
        let solo = if party.solo_mode { " (solo mode)" } else { "" };
        println!("{:<11}{members}{solo}; {} credits, XP pool {}", "party", party.credits, party.xp_pool);
        let joined: Vec<&str> = party.npcs.iter().zip(NPC_NAMES).filter(|(a, _)| a.available).map(|(_, name)| name).collect();
        println!("{:<11}{}", "joined", joined.join(", "));
    }
    let Some(game) = &save.game else { return Ok(()) };
    println!("{}", contents_summary(game)?);
    let modules: Vec<&str> = game.module_names().into_iter().map(|m| m.as_str()).collect();
    println!("{:<11}{}", "modules", modules.join(" "));

    let Some(info) = &save.info else { return Ok(()) };
    let Some(module) = save.current_module()? else {
        println!("current module {}: no saved state in SAVEGAME.sav", info.last_module);
        return Ok(());
    };
    let files: Vec<String> = module.erf.entries.iter().map(|e| e.file_name()).collect();
    println!("current module {}: {}", module.name, files.join(" "));
    if let Some(pc) = module.player()? {
        println!("  player {} at {}", text(pc.name.as_ref(), tlk), at(pc.position));
    }
    let objects = module.objects()?;
    let of = |kind: ObjectKind| objects.iter().filter(move |o| o.kind == kind);
    for kind in [ObjectKind::Creature, ObjectKind::Placeable] {
        println!("  {} {}:", of(kind).count(), plural(kind));
        print_objects(of(kind), tlk);
    }
    let others: Vec<String> = GIT_LISTS
        .iter()
        .filter(|(_, kind)| !matches!(kind, ObjectKind::Creature | ObjectKind::Placeable))
        .map(|(_, kind)| format!("{} {}", of(*kind).count(), plural(*kind)))
        .collect();
    println!("  also {}", others.join(", "));
    Ok(())
}

fn plural(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Creature => "creatures",
        ObjectKind::Placeable => "placeables",
        ObjectKind::Door => "doors",
        ObjectKind::Trigger => "triggers",
        ObjectKind::Waypoint => "waypoints",
        ObjectKind::Sound => "sounds",
        ObjectKind::Store => "stores",
        ObjectKind::Encounter => "encounters",
        ObjectKind::AreaEffect => "area effects",
        ObjectKind::Camera => "cameras",
    }
}

/// One line on what SAVEGAME.sav holds, by kind of resource.
fn contents_summary(game: &save::SaveGame) -> FormatResult<String> {
    let entries = &game.archive.entries;
    let creatures = |prefix: &str| entries.iter().filter(|e| e.restype == UTC && e.resref.as_str().starts_with(prefix)).count();
    let mut parts = vec![
        count(game.module_names().len(), "module state"),
        count(creatures("availnpc"), "NPC"),
        count(creatures("availpup"), "puppet"),
    ];
    if game.archive.find("pc", UTC).is_some() {
        parts.push("pc.utc".into());
    }
    if let Some(inventory) = game.gff("inventory", RES)? {
        let items = match inventory.root.get("ItemList") {
            Some(Value::List(items)) => items.len(),
            _ => 0,
        };
        parts.push(format!("inventory.res ({items} items)"));
    }
    let known = |name: &str| name.ends_with(".sav") || name.starts_with("avail") || ["pc.utc", "inventory.res"].contains(&name);
    parts.extend(entries.iter().map(|e| e.file_name()).filter(|name| !known(name)));
    Ok(format!("{:<11}{} resources: {}", "SAVEGAME", entries.len(), parts.join(", ")))
}

fn print_objects<'a>(objects: impl Iterator<Item = &'a GitObject>, tlk: Option<&Tlk>) {
    for o in objects {
        let id = o.object_id.map(|id| id.to_string()).unwrap_or_default();
        println!("    {id:>6}  {:<24} {:<28} {}", o.tag, text(o.name.as_ref(), tlk), at(o.position));
    }
}

fn print_globals(globals: &Globals, filter: Option<&str>) {
    let filter = filter.map(str::to_ascii_lowercase);
    let wanted = |name: &str| filter.as_ref().is_none_or(|f| name.to_ascii_lowercase().contains(f.as_str()));
    for (name, value) in globals.booleans.iter().filter(|(n, _)| wanted(n)) {
        println!("boolean   {name} = {}", *value as u8);
    }
    for (name, value) in globals.numbers.iter().filter(|(n, _)| wanted(n)) {
        println!("number    {name} = {value}");
    }
    for (name, value) in globals.strings.iter().filter(|(n, _)| wanted(n)) {
        println!("string    {name} = {value:?}");
    }
    for (name, l) in globals.locations.iter().filter(|(n, _)| wanted(n)) {
        println!("location  {name} = {} facing {}", at(Some(l.position)), at(Some(l.facing)));
    }
}

fn party(save: &Save) -> Result<(), Box<dyn Error>> {
    let party = save.party.as_ref().ok_or("no PARTYTABLE.res")?;
    let has = |file: &str| save.game.as_ref().is_some_and(|g| g.archive.entries.iter().any(|e| e.file_name() == file));
    println!("{:<14}{}", "PC", party.pc_name);
    println!("{:<14}{}  (components {}, chemicals {})", "credits", party.credits, party.components, party.chemicals);
    println!("{:<14}{}", "XP pool", party.xp_pool);
    println!("{:<14}{}", "played", duration(party.seconds_played));
    let leader = |is_leader: bool| if is_leader { " (leader)" } else { "" };
    let members: Vec<String> = party.members.iter().map(|m| format!("{}{}", npc(m.npc), leader(m.is_leader))).collect();
    println!("{:<14}PC{}", "party", members.iter().map(|m| format!(", {m}")).collect::<String>());
    println!("{:<14}{}", "controlling", if party.controlled_npc < 0 { "the PC".to_string() } else { npc(party.controlled_npc) });
    println!("{:<14}{}", "solo mode", if party.solo_mode { "on" } else { "off" });
    println!("{:<14}{}", "cheat used", party.cheat_used);
    println!("{:<14}AI {}, follow {}", "party screen", party.ai_state, party.follow_state);

    println!("\n    NPC          joined  selectable  influence  saved creature");
    for (i, available) in party.npcs.iter().enumerate() {
        let file = format!("availnpc{i}.utc");
        let influence = party.influence.get(i).map(i64::to_string).unwrap_or_default();
        let name = NPC_NAMES.get(i).copied().unwrap_or("?");
        println!(
            "{i:>3} {name:<12} {:<7} {:<11} {influence:>9}  {}",
            yes(available.available),
            yes(available.selectable),
            if has(&file) { file.as_str() } else { "-" }
        );
    }
    for (i, available) in party.puppets_available.iter().enumerate() {
        let file = format!("availpup{i}.utc");
        let name = PUPPET_NAMES.get(i).copied().unwrap_or("?");
        let in_party = if party.puppets.contains(&(i as i64)) { "  (in the party)" } else { "" };
        println!(
            "pup {i} {name:<10} {:<7} {:<11} {:>9}  {}{in_party}",
            yes(available.available),
            yes(available.selectable),
            "",
            if has(&file) { file.as_str() } else { "-" }
        );
    }

    if let Some(map) = &party.galaxy_map {
        println!("\n{:<14}{} points, planets {:#x}, selected {}", "galaxy map", map.points, map.planets, map.selected);
    }
    println!("{:<14}{:?}", "pazaak cards", party.pazaak_cards);
    println!("{:<14}{:?}", "side deck", party.pazaak_side_deck);
    println!("{:<14}{} bits set", "tutorials", party.tutorials_shown.iter().map(|b| b.count_ones()).sum::<u32>());
    println!("{:<14}{}", "last panel", party.last_gui_panel);
    let unusual_prices = party.cost_multipliers.iter().filter(|&&m| m != 1.0).count();
    println!("{:<14}{} ({} not 1.0)", "price mults", party.cost_multipliers.len(), unusual_prices);

    println!("\njournal: {} entries (sort order {})", party.journal.len(), party.journal_sort_order);
    for entry in &party.journal {
        println!("  {:<24} state {:<4} day {:<4} time {}", entry.plot_id, entry.state, entry.date, entry.time);
    }
    let (feedback, dialogue, combat) = (party.feedback_log.len(), party.dialogue_log.len(), party.combat_log.len());
    println!("\nlogs: {feedback} feedback, {dialogue} dialogue, {combat} combat messages; the last of each:");
    if let Some(line) = party.feedback_log.last() {
        println!("  {line}");
    }
    if let Some((speaker, line)) = party.dialogue_log.last() {
        println!("  {speaker}: {line}");
    }
    if let Some(line) = party.combat_log.last() {
        println!("  {line}");
    }
    Ok(())
}

fn set(args: &[String]) -> Result<(), Box<dyn Error>> {
    let (Some(from), Some(to)) = (args.first(), args.get(1)) else { return Err(USAGE.into()) };
    let mut edits = Edits::default();
    let mut options = args[2..].iter();
    while let Some(option) = options.next() {
        let mut next = || options.next().ok_or_else(|| format!("{option} needs a value"));
        match option.as_str() {
            "--number" => {
                let value = next()?;
                let (name, number) = value.split_once('=').ok_or("expected --number NAME=VALUE")?;
                let number = number.parse().map_err(|_| format!("{name}: global numbers are -128 to 127, not {number}"))?;
                edits.numbers.push((name.to_string(), number));
            }
            "--bool" => {
                let value = next()?;
                let (name, flag) = value.split_once('=').ok_or("expected --bool NAME=0|1")?;
                let flag = match flag {
                    "0" => false,
                    "1" => true,
                    _ => return Err(format!("{name}: booleans are 0 or 1, not {flag}").into()),
                };
                edits.booleans.push((name.to_string(), flag));
            }
            "--name" => edits.save_name = Some(next()?.clone()),
            other => return Err(format!("unknown option {other}\n\n{USAGE}").into()),
        }
    }

    let before = Save::open(from)?;
    let files = save::copy_with_edits(Path::new(from), Path::new(to), &edits)?;
    if let Some(globals) = &before.globals {
        for (name, value) in &edits.numbers {
            println!("number   {name}: {} -> {value}", globals.number(name).map_or("?".into(), |v| v.to_string()));
        }
        for (name, value) in &edits.booleans {
            println!("boolean  {name}: {} -> {}", globals.boolean(name).map_or("?".into(), |v| (v as u8).to_string()), *value as u8);
        }
    }
    if let (Some(name), Some(info)) = (&edits.save_name, &before.info) {
        println!("name     {:?} -> {name:?}", info.save_name.as_deref().unwrap_or(""));
    }
    for file in &files {
        println!("{:<8} {}", if file.rewritten { "rewrote" } else { "copied" }, file.name);
    }
    println!("wrote {to} ({} files)", files.len());
    Ok(())
}

/// What `verify` found in one save, or in all of them.
#[derive(Default)]
struct Counts {
    gffs: usize,
    identical: usize,
    /// Re-encoded differently, but parsing to the same tree.
    same_tree: Vec<String>,
    /// Re-encoded to a different tree, or not parsed at all.
    broken: Vec<String>,
    module_states: usize,
    objects: usize,
}

impl Counts {
    /// Parses a GFF, re-encodes it, and compares the result with the original.
    fn round_trip(&mut self, name: &str, data: &[u8]) {
        self.gffs += 1;
        let gff = match Gff::parse(data) {
            Ok(gff) => gff,
            Err(e) => return self.broken.push(format!("{name}: {e}")),
        };
        let written = gff.write();
        if written == data {
            self.identical += 1;
        } else if Gff::parse(&written).is_ok_and(|again| same_tree(&again.root, &gff.root)) {
            self.same_tree.push(name.to_string());
        } else {
            self.broken.push(format!("{name}: re-encoded to a different tree"));
        }
    }

    fn add(&mut self, other: Counts) {
        self.gffs += other.gffs;
        self.identical += other.identical;
        self.same_tree.extend(other.same_tree);
        self.broken.extend(other.broken);
        self.module_states += other.module_states;
        self.objects += other.objects;
    }
}

impl fmt::Display for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} GFFs, {} byte-identical when re-encoded", self.gffs, self.identical)?;
        if !self.same_tree.is_empty() {
            write!(f, ", {} the same but laid out differently", self.same_tree.len())?;
        }
        if !self.broken.is_empty() {
            write!(f, ", {} BROKEN", self.broken.len())?;
        }
        write!(f, "; {} module states, {} area objects", self.module_states, self.objects)
    }
}

/// Whether two trees hold the same values. Floats compare by their bits, so a NaN (some .git
/// files have them) equals itself.
fn same_tree(a: &Struct, b: &Struct) -> bool {
    a.id == b.id
        && a.fields.len() == b.fields.len()
        && a.fields.iter().zip(&b.fields).all(|(x, y)| x.label == y.label && same_value(&x.value, &y.value))
}

fn same_value(a: &Value, b: &Value) -> bool {
    let bits = |floats: &[f32]| floats.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Double(x), Value::Double(y)) => x.to_bits() == y.to_bits(),
        (Value::Vector(x), Value::Vector(y)) => bits(x) == bits(y),
        (Value::Orientation(x), Value::Orientation(y)) => bits(x) == bits(y),
        (Value::Struct(x), Value::Struct(y)) => same_tree(x, y),
        (Value::List(x), Value::List(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_tree(x, y)),
        _ => a == b,
    }
}

/// `tsl save verify DIR`: every save folder in DIR is opened as `info` would, then each GFF
/// in it (the folder's files, SAVEGAME.sav's resources, and the resources of each module state
/// inside that) is re-encoded with the GFF writer and read back. `set` rewrites the GFFs it
/// edits, so the writer must keep every value. Most files also come out byte for byte; the
/// rest are laid out in the order the game's save code added their fields, which no general
/// rule reproduces, and the game reads either layout.
fn verify(dir: &Path) -> Result<(), Box<dyn Error>> {
    let mut folders: Vec<PathBuf> = fs::read_dir(dir)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    let (mut saves, mut failed, mut totals) = (0, 0, Counts::default());
    for folder in folders {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        saves += 1;
        match verify_save(&folder) {
            Ok((counts, missing)) => {
                let missing = if missing.is_empty() { String::new() } else { format!(" (missing {})", missing.join(", ")) };
                println!("{name}: {counts}{missing}");
                for problem in &counts.broken {
                    println!("    BROKEN {problem}");
                }
                if !counts.same_tree.is_empty() {
                    println!("    laid out differently: {}", counts.same_tree.join(", "));
                }
                totals.add(counts);
            }
            Err(e) => {
                println!("{name}: FAILED: {e}");
                failed += 1;
            }
        }
    }
    println!("\n{saves} saves, {} parsed, {failed} failed", saves - failed);
    println!("all: {totals}");
    if failed > 0 {
        return Err(format!("{failed} saves failed to open").into());
    }
    if !totals.broken.is_empty() {
        return Err(format!("{} broken files in the saves", totals.broken.len()).into());
    }
    Ok(())
}

fn verify_save(folder: &Path) -> Result<(Counts, Vec<&'static str>), Box<dyn Error>> {
    let save = Save::open(folder)?;
    let mut counts = Counts::default();

    let mut files: Vec<PathBuf> = fs::read_dir(folder)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for path in files {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.eq_ignore_ascii_case(save::GAME_FILE) {
            continue;
        }
        let data = fs::read(&path)?;
        if is_gff(&data) {
            counts.round_trip(&name, &data);
        }
        // `set` stores the globals back into the parsed file; unchanged, that must change nothing.
        if name.eq_ignore_ascii_case(GLOBALS_FILE) {
            let mut gff = Gff::parse(&data)?;
            let plain = gff.write();
            Globals::from_gff(&gff)?.store(&mut gff)?;
            if gff.write() != plain {
                counts.broken.push(format!("{name}: storing the globals unchanged changed the file"));
            }
        }
    }

    if let Some(game) = &save.game {
        for entry in &game.archive.entries {
            let data = game.archive.read(entry)?;
            if entry.restype == SAV {
                counts.module_states += 1;
                // A broken module state is reported with the rest; it doesn't stop the check.
                if let Err(e) = verify_module(entry, data, &mut counts) {
                    counts.broken.push(format!("{}: {e}", entry.file_name()));
                }
            } else if is_gff(&data) {
                counts.round_trip(&entry.file_name(), &data);
            }
        }
    }
    Ok((counts, save.missing()))
}

fn verify_module(entry: &Entry, data: Vec<u8>, counts: &mut Counts) -> FormatResult<()> {
    let erf = Erf::parse(data)?;
    for inner in &erf.entries {
        let inner_data = erf.read(inner)?;
        if is_gff(inner_data) {
            counts.round_trip(&format!("{}/{}", entry.file_name(), inner.file_name()), inner_data);
        }
    }
    let module = ModuleState { name: entry.resref.clone(), erf };
    counts.objects += module.objects()?.len();
    Ok(())
}

fn is_gff(data: &[u8]) -> bool {
    data.get(4..8) == Some(GFF_VERSION)
}

fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

fn npc(id: i64) -> String {
    npc_name(id).map_or_else(|| format!("NPC {id}"), str::to_string)
}

fn yes(flag: bool) -> &'static str {
    if flag { "yes" } else { "no" }
}

/// A name as the game would show it: the text stored with it, else the talk table's.
fn text(name: Option<&LocString>, tlk: Option<&Tlk>) -> String {
    let Some(name) = name else { return String::new() };
    if let Some((_, text)) = name.strings.iter().find(|(_, text)| !text.is_empty()) {
        return text.clone();
    }
    match name.strref {
        Some(strref) => tlk.and_then(|t| t.text(strref)).unwrap_or_else(|| format!("strref {strref}")),
        None => String::new(),
    }
}

fn at(position: Option<[f32; 3]>) -> String {
    match position {
        Some([x, y, z]) => format!("({x:.2}, {y:.2}, {z:.2})"),
        None => "-".to_string(),
    }
}

fn duration(seconds: i64) -> String {
    format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// A Windows FILETIME (100 ns ticks since 1601) as a calendar date and time.
fn date_time(filetime: i64) -> Option<String> {
    const SECONDS_1601_TO_1970: i64 = 11_644_473_600;
    let seconds = filetime.checked_div(10_000_000)?.checked_sub(SECONDS_1601_TO_1970)?;
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days.checked_add(719_468)?;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Some(format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60))
}

#[cfg(test)]
mod tests {
    #[test]
    fn filetime_to_date() {
        // savenfo.res of a save made at 09:40:52 local time on 11 October 2026.
        assert_eq!(super::date_time(134_361_852_528_540_000).as_deref(), Some("2026-10-11 09:40:52"));
        assert_eq!(super::date_time(116_444_736_000_000_000).as_deref(), Some("1970-01-01 00:00:00"));
        assert_eq!(super::date_time(0).as_deref(), Some("1601-01-01 00:00:00"));
    }
}
