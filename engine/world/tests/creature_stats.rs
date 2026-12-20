//! The creature stats a load leaves, against the game's own numbers: every creature of every save
//! in the test-save library (<test-saves> read only) is loaded as the game loads it -
//! a saved GIT's creatures by LoadCreature, a module.ifo's player by
//! CSWSPlayer::LoadCharacterFromIFO (a transition autosave's pifo.ifo player by its -1 path, as
//! TEMP:pifo), the party members' availnpcN.utc (and pc.utc, availpupN)
//! by GetNPCObject's LoadFromTemplate(file, 0) - and the numbers SaveStats writes are worked out
//! from it with tsl-rules (the saving throws, GetArmorClass, GetMaxHitPoints(1) and the current
//! hit points, GetMaxForcePoints and the current Force points, asked with the creature out of
//! the party as SaveCreature's SetInParty(0, 1) leaves it), then compared with what the game
//! wrote when it saved that creature.
//!
//! A difference is accepted only where the stored number isn't what a load and a save give
//! each kind explained
//! and recognised here by its arithmetic:
//! - the current Force points of a creature without a Jedi class (or a scaled one): SaveStats
//! writes current - (GetMaxForcePoints - ForcePoints) and GetMaxForcePoints is 0 for it, while
//! ReadStatsFromGff adds the WIS modifier times the level back: every save and load cycle of
//! the game moves the stored number by WIS mod x level + ForcePoints (the snapshot was written
//! after a different number of cycles than the load here makes)
//! - a module's player saved while an NPC was played in the player's place (CSWPartyTable
//! not -1: a Mod_PlayerList creature whose PlayerCreated is 0): GetMaxHitPoints and
//! GetMaxForcePoints take the non-PC formulas then, which the check asks with that party table.
//!
//! Without the install or the saves the test passes without checking anything.

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use tsl_formats::ResType;
use tsl_formats::archive::Archive;
use tsl_formats::erf::Erf;
use tsl_resman::{Kind as Source, ResMan};
use tsl_rules::Creatures;
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::rules_view::{RulesServer, RulesView};
use tsl_world::save::gff::{F, Out, write_gff};
use tsl_world::{Creature, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const SAVES: &str = match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" };

fn resources(root: &Path) -> ResMan {
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    res
}

/// SaveStats' numbers the rules work out, in the order compared.
const FIELDS: [&str; 9] = ["RefSaveThrow", "WillSaveThrow", "FortSaveThrow", "ArmorClass", "MaxHitPoints", "CurrentHitPoints", "PregameCurrent", "MaxForcePoints", "CurrentForce"];
const CURRENT_FORCE: usize = 8;

/// What the struct holds for them (CHARs and SHORTs, signed).
fn stored(r: &dyn Reader, s: u32) -> [Option<i32>; 9] {
    std::array::from_fn(|i| {
        let label = FIELDS[i];
        if i < 3 {
            let (found, v) = r.char(s, label, 0);
            found.then_some(v as i8 as i32)
        } else {
            let (found, v) = r.short(s, label, 0);
            found.then_some(v as i16 as i32)
        }
    })
}

/// The server state SaveStats asked them under: G_PC_LEVEL, and the party table's NPC played in
/// the player's place.
#[derive(Clone, Copy)]
struct Asked {
    pc_level: Option<i32>,
    played_npc: i32,
}

/// What SaveStats would write for the creature as loaded.
fn computed(c: &Creature, tables: &tsl_world::tables::RuleTables, asked: Asked) -> [Option<i32>; 9] {
    let mut alone = c.clone();
    alone.party_member = 0;
    let server = RulesServer { pc_level: asked.pc_level, played_npc: asked.played_npc, ..RulesServer::default() };
    let v = RulesView::of(tables, &alone, server);
    let id = alone.object.id;
    let s = v.creature_stats(id).expect("stats");
    let max = tsl_rules::creature::max_hit_points_virtual(&v, id, true).ok();
    let max_fp = tsl_rules::creature::max_force_points(&v, id).ok();
    let (current, base) = (c.object.current_hp as i16, c.object.max_hp as i16);
    let (cf, bf) = (c.stats.rules.current_force_points, c.stats.force_points as i16);
    [
        tsl_rules::stats::reflex_save(&v, s, false).ok().map(|x| x as i8 as i32),
        tsl_rules::stats::will_save(&v, s, false).ok().map(|x| x as i8 as i32),
        tsl_rules::stats::fort_save(&v, s, false).ok().map(|x| x as i8 as i32),
        tsl_rules::creature::armor_class(&v, id).ok().map(|x| x as i32),
        max.map(|m| m as i32),
        max.map(|m| current.wrapping_sub(m.wrapping_sub(base)) as i32),
        max.map(|_| current as i32),
        max_fp.map(|m| m as i32),
        max_fp.map(|m| cf.wrapping_sub(m.wrapping_sub(bf)) as i32),
    ]
}

/// The Force point drift of a save and load (see the module's docs): GetMaxForcePoints 0 (no
/// Jedi class) and the stored number less than computed by the WIS modifier ReadStatsFromGff
/// cached times the level, plus ForcePoints.
fn force_drift(c: &Creature, tables: &tsl_world::tables::RuleTables, asked: Asked, stored: i32, computed: i32) -> bool {
    let server = RulesServer { pc_level: asked.pc_level, played_npc: asked.played_npc, ..RulesServer::default() };
    let mut alone = c.clone();
    alone.party_member = 0;
    let v = RulesView::of(tables, &alone, server);
    let id = alone.object.id;
    let Ok(level) = tsl_rules::stats::level(&v, id, false) else { return false };
    if tsl_rules::creature::max_force_points(&v, id) != Ok(0) || c.stats.is_pc != 0 {
        return false;
    }
    // The cached modifier as the read left it: the base WIS (ReadStatsFromGff runs first).
    let wis = tsl_rules::tables::stat_modifier(c.stats.abilities[3]) as i32;
    let step = wis * level as i32 + c.stats.force_points as i16 as i32;
    step != 0 && computed - stored == step
}

/// The player-class effects (108, 109), whose handler makes copies (ability and damage effects,
/// the icon: SkipOnLoad, sharing the effect's id) for the player's creature only.
const PLAYER_CLASS: [u16; 2] = [108, 109];

/// What the 108 handler's copies moved besides UpdateAttributesOnEffect: the current hit points
/// by the toughness-free maximum's change (a CON copy's ApplyMovingHitPoints), the current Force
/// points by the maximum's change (a WIS copy's ApplyMovingForce); 109 adds 50 Force points per
/// Force class slot.
#[derive(Clone, Copy, Debug, Default)]
struct Moves {
    hit_points: i32,
    force: i32,
}

/// The creature as it would be had its 108/109 effects made no copies: each copy taken off with
/// RemoveEffect (the attributes and the points UpdateAttributesOnEffect moved follow), then the
/// handler's own moves undone. None when it has no copies.
fn without_class_copies(c: &Creature, tables: &tsl_world::tables::RuleTables, asked: Asked) -> Option<(Creature, Moves)> {
    let ids: Vec<u64> = c.effects.iter().filter(|e| PLAYER_CLASS.contains(&e.kind)).map(|e| e.id).collect();
    let copies: Vec<u32> = c.effects.iter().filter(|e| ids.contains(&e.id) && !PLAYER_CLASS.contains(&e.kind)).map(|e| e.key).collect();
    if copies.is_empty() {
        return None;
    }
    let server = RulesServer { pc_level: asked.pc_level, played_npc: asked.played_npc, ..RulesServer::default() };
    let maxima = |x: &Creature| -> Option<(i32, i32)> {
        let mut alone = x.clone();
        alone.party_member = 0;
        let v = RulesView::of(tables, &alone, server.clone());
        let id = alone.object.id;
        Some((tsl_rules::creature::max_hit_points_virtual(&v, id, false).ok()? as i32, tsl_rules::creature::max_force_points(&v, id).ok()? as i32))
    };
    let mut x = c.clone();
    let id = x.object.id;
    let (hp_with, fp_with) = maxima(&x)?;
    {
        let mut v = RulesView::new_mut(tables, vec![&mut x], server.clone());
        v.answer_unmodelled = true;
        for key in copies {
            tsl_rules::effect_list::remove_effect(&mut v, id, (id, key)).ok()?;
        }
    }
    let (hp_without, fp_without) = maxima(&x)?;
    let force_classes = (0..x.stats.rules.class_count.min(2)).filter(|&s| tsl_rules::effect_small::CLASSES_FORCE.contains(&x.stats.rules.classes[s as usize].class)).count() as i32;
    let has_109 = c.effects.iter().any(|e| e.kind == 109) && c.effects.iter().any(|e| e.kind == 0x43 && e.int(0) == 0x3e);
    let moves = Moves { hit_points: hp_with - hp_without, force: fp_with - fp_without + if has_109 { 50 * force_classes } else { 0 } };
    x.object.set_current_hp(x.object.current_hp as i16 as i32 - moves.hit_points);
    x.stats.rules.current_force_points = (x.stats.rules.current_force_points as i32 - moves.force) as i16;
    Some((x, moves))
}

/// Why a stored number isn't what this load gives, when the arithmetic says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Explained {
    /// The current Force points' save and load drift of a creature with no Force points of its
    /// own (no Jedi class).
    ForceDrift,
    /// The 108 handler's Force move at load: a WIS copy moves the current Force points by the
    /// change in the maximum twice (its own ApplyMovingForce and UpdateAttributesOnEffect's),
    /// SaveStats takes it off once (and 109's 50 a Force class are never taken off): every load
    /// moves the stored number by that much.
    ClassForceMove,
    /// The same for the hit points: a CON copy's ApplyMovingHitPoints moves them by the
    /// toughness-free change in the maximum, besides UpdateAttributesOnEffect's.
    ClassHitPointMove,
    /// A 108/109 effect applied while the creature wasn't the player's made no copies (the
    /// stored numbers have none); the load, the player's, makes them.
    ClassCopiesAtLoad,
}

/// One creature loaded and checked.
struct Tally {
    creatures: usize,
    same: [usize; 9],
    explained: BTreeMap<Explained, usize>,
    differences: Vec<String>,
    by_kind: BTreeMap<&'static str, usize>,
}

impl Tally {
    fn check(&mut self, what: &str, st: [Option<i32>; 9], c: &Creature, tables: &tsl_world::tables::RuleTables, asked: Asked) {
        let cm = computed(c, tables, asked);
        self.creatures += 1;
        let without = without_class_copies(c, tables, asked);
        let moves = without.as_ref().map(|w| w.1);
        let without = without.map(|(x, _)| computed(&x, tables, asked));
        // The stored state had no copies: every field is what the creature without them gives.
        let copies_at_load = st != cm && without.is_some_and(|w| w == st);
        let mut diffs = Vec::new();
        for i in 0..FIELDS.len() {
            let delta = st[i].zip(cm[i]).map(|(a, b)| b - a);
            let explained = if st[i] == cm[i] {
                None
            } else if copies_at_load {
                Some(Explained::ClassCopiesAtLoad)
            } else if i == CURRENT_FORCE && moves.is_some_and(|m| m.force != 0 && delta == Some(m.force)) {
                Some(Explained::ClassForceMove)
            } else if matches!(FIELDS[i], "CurrentHitPoints" | "PregameCurrent") && moves.is_some_and(|m| m.hit_points != 0 && delta == Some(m.hit_points)) {
                Some(Explained::ClassHitPointMove)
            } else if i == CURRENT_FORCE
                && let (Some(a), Some(b)) = (st[i], cm[i])
                && force_drift(c, tables, asked, a, b)
            {
                Some(Explained::ForceDrift)
            } else {
                diffs.push(format!("{} stored {:?} computed {:?}", FIELDS[i], st[i], cm[i]));
                continue;
            };
            self.same[i] += 1;
            if let Some(why) = explained {
                *self.explained.entry(why).or_default() += 1;
            }
        }
        if !diffs.is_empty() {
            self.differences.push(format!("{what} {}: {}", String::from_utf8_lossy(&c.object.tag), diffs.join(", ")));
        }
    }
}

/// G_PC_LEVEL from a save's GLOBALVARS.res.
fn pc_level_of(dir: &Path) -> Option<i32> {
    let bytes = std::fs::read(dir.join("GLOBALVARS.res")).ok()?;
    let f = File::new(&bytes)?;
    let names = f.list(0, b"CatNumber")?;
    let (_, values) = f.void(0, b"ValNumber", 2000);
    (0..f.list_count(&names)).find_map(|i| {
        let e = f.list_element(&names, i)?;
        let name = f.text(e, "Name", b"").1;
        name.eq_ignore_ascii_case(b"G_PC_LEVEL").then(|| values.get(i as usize).map(|&v| v as i8 as i32)).flatten()
    })
}

/// The save's party table's NPC played in the player's place.
fn controlled_npc_of(dir: &Path) -> i32 {
    let Ok(bytes) = std::fs::read(dir.join("PARTYTABLE.res")) else { return -1 };
    File::new(&bytes).map_or(-1, |f| f.int(0, "PT_CONTROLLED_NPC", u32::MAX).1 as i32)
}

/// How the game loads a creature record, and loads it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loader {
    /// A saved GIT's Creature List entry: CSWSArea::LoadCreatures' LoadCreature.
    Git,
    /// A saved module.ifo's Mod_PlayerList element: CSWSPlayer::LoadCharacterFromIFO(index)
    Player,
    /// TEMP:pifo's: LoadCharacterFromIFO(-1), the player at every module change, and a
    /// transition autosave's pifo.ifo.
    Pifo,
    /// A party member's availnpcN.utc: GetNPCObject's LoadFromTemplate(file, 0).
    Member,
}

/// Where a record is in its file: the top-level struct, a list's element, or the GIT Creature
/// List's element with this ObjectId.
#[derive(Clone)]
enum Place {
    Top,
    Element(&'static str, u32),
    Creature(u32),
}

/// A record as the save stores it: its file's bytes and where in them.
#[derive(Clone)]
struct Record {
    bytes: Rc<Vec<u8>>,
    place: Place,
}

impl Record {
    fn out(&self) -> Option<Out> {
        let top = tsl_world::save::game::raw(&self.bytes)?;
        match &self.place {
            Place::Top => Some(top),
            Place::Element(label, i) => match top.get(label) {
                Some(F::List(items)) => items.get(*i as usize).cloned(),
                _ => None,
            },
            Place::Creature(id) => match top.get("Creature List") {
                Some(F::List(items)) => items.iter().find(|e| e.value("ObjectId") == Some(*id)).cloned(),
                _ => None,
            },
        }
    }
}

/// One creature of a save as loaded: where it is (`key`: the party file, the module's player -
/// "current" for the save's own, which a transition autosave keeps in pifo.ifo -, or the module
/// and object id of a GIT creature), what the struct stores, the creature, the server state
/// SaveStats asked under, and the record and its loader (to load it again).
struct Loaded {
    key: String,
    what: String,
    stored: [Option<i32>; 9],
    creature: Creature,
    asked: Asked,
    record: Record,
    loader: Loader,
}

/// The module a save is in (savenfo.res LASTMODULE), lowercased.
fn current_module_of(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join("savenfo.res")).ok()?;
    let f = File::new(&bytes)?;
    Some(String::from_utf8_lossy(&f.text(0, "LASTMODULE", b"").1).to_ascii_lowercase())
}

fn transition_autosave(dir: &Path) -> bool {
    let Ok(bytes) = std::fs::read(dir.join("savenfo.res")) else { return false };
    File::new(&bytes).is_some_and(|f| f.byte(0, "PCAUTOSAVE", 0).1 != 0)
}

/// A Mod_PlayerList's players, each loaded as `loader` (LoadCharacterFromIFO from a module.ifo,
/// or from TEMP:pifo) under `key(i)`.
#[allow(clippy::too_many_arguments)]
fn load_players(bytes: Rc<Vec<u8>>, loader: Loader, key: &dyn Fn(u32) -> String, what: &str, asked: Asked, res: &ResMan, rules: &mut TableSet, out: &mut Vec<Loaded>) -> usize {
    let Some(file) = File::new(&bytes) else { return 0 };
    let Some(list) = file.list(0, b"Mod_PlayerList") else { return 0 };
    let mut n = 0;
    for i in 0..file.list_count(&list) {
        let Some(s) = file.list_element(&list, i) else { continue };
        // A module left while an NPC was played in the player's place keeps that NPC as its
        // player (not made by the player: PlayerCreated 0): the party table's held it
        // then.
        let played_npc = if file.int(s, "PlayerCreated", 0).1 == 0 { 0 } else { -1 };
        let controlled = rules.played_npc;
        rules.played_npc = played_npc;
        let ids = &mut ObjectIds::default();
        let loaded = match loader {
            Loader::Pifo => tsl_world::git::load_character_from_pifo(&file, s, ids, res, &tsl_world::NoTalk, rules),
            _ => tsl_world::git::load_character_from_ifo(&file, s, ids, res, &tsl_world::NoTalk, rules),
        };
        rules.played_npc = controlled;
        let Some((c, _)) = loaded else { continue };
        n += 1;
        let record = Record { bytes: bytes.clone(), place: Place::Element("Mod_PlayerList", i) };
        out.push(Loaded { key: key(i), what: what.to_string(), stored: stored(&file, s), creature: c, asked: Asked { played_npc, ..asked }, record, loader });
    }
    n
}

/// Every creature of a save, loaded as the game loads each kind.
fn load_save(dir: &Path, res: &ResMan, rules: &mut TableSet, tally: Option<&mut BTreeMap<&'static str, usize>>) -> Vec<Loaded> {
    let mut out = Vec::new();
    let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
    let Ok(archive) = Archive::open(dir.join("SAVEGAME.sav")) else { return out };
    let save = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
    let [utc, sav, ifo, git] = ["utc", "sav", "ifo", "git"].map(|x| ResType::from_extension(x).unwrap());
    rules.pc_level = pc_level_of(dir);
    let controlled = controlled_npc_of(dir);
    let current = current_module_of(dir);
    let transition = transition_autosave(dir);
    let asked = Asked { pc_level: rules.pc_level, played_npc: controlled };
    rules.played_npc = controlled;
    for entry in archive.entries.iter().filter(|e| e.restype == utc) {
        let Ok(bytes) = archive.read(entry) else { continue };
        let bytes = Rc::new(bytes);
        let Some(file) = File::new(&bytes) else { continue };
        let Some(top) = file.top_level() else { continue };
        let (c, _) = tsl_world::git::load_npc_file(&file, top, &mut ObjectIds::default(), res, &tsl_world::NoTalk, rules);
        if let Some(c) = c {
            *kinds.entry("party files").or_default() += 1;
            let record = Record { bytes: bytes.clone(), place: Place::Top };
            out.push(Loaded { key: format!("file {}", entry.file_name().to_ascii_lowercase()), what: format!("{save} {}", entry.file_name()), stored: stored(&file, top), creature: c, asked, record, loader: Loader::Member });
        }
    }
    // A transition autosave's player: pifo.ifo's.
    if transition && let Ok(bytes) = std::fs::read(dir.join("pifo.ifo")) {
        let n = load_players(Rc::new(bytes), Loader::Pifo, &|i| format!("player current {i}"), &format!("{save} pifo.ifo player"), asked, res, rules, &mut out);
        *kinds.entry("module players").or_default() += n;
    }
    for entry in archive.entries.iter().filter(|e| e.restype == sav) {
        let Ok(bytes) = archive.read(entry) else { continue };
        let Ok(module) = Erf::parse(bytes) else { continue };
        let name = entry.file_name().to_ascii_lowercase();
        let name = name.trim_end_matches(".sav").to_string();
        for e in module.entries.iter().filter(|e| e.restype == ifo) {
            let Ok(data) = module.read(e) else { continue };
            // The save's own module's player, unless the save is a transition autosave (that
            // stash is the module's last visit's).
            let current = current.as_deref() == Some(name.as_str()) && !transition;
            let key = |i: u32| if current { format!("player current {i}") } else { format!("player {name} {i}") };
            let n = load_players(Rc::new(data.to_vec()), Loader::Player, &key, &format!("{save} {name}.sav player"), asked, res, rules, &mut out);
            *kinds.entry("module players").or_default() += n;
        }
        for e in module.entries.iter().filter(|e| e.restype == git) {
            let Ok(data) = module.read(e) else { continue };
            let bytes = Rc::new(data.to_vec());
            let Some(file) = File::new(&bytes) else { continue };
            let mut area = tsl_world::Area::new(tsl_world::INVALID);
            let loaded = area.load_git(&file, true, &mut ObjectIds::default(), res, &tsl_world::NoTalk, rules);
            let top = file.top_level().unwrap_or(0);
            let Some(list) = file.list(top, b"Creature List") else { continue };
            let structs: Vec<u32> = (0..file.list_count(&list)).filter_map(|i| file.list_element(&list, i)).collect();
            for c in loaded.creatures.into_iter().filter(|c| c.stats_error == 0) {
                if let Some(&s) = structs.iter().find(|&&s| file.dword(s, "ObjectId", 0).1 == c.object.id.0) {
                    *kinds.entry("area creatures").or_default() += 1;
                    let record = Record { bytes: bytes.clone(), place: Place::Creature(c.object.id.0) };
                    out.push(Loaded { key: format!("git {name} {:#x}", c.object.id.0), what: format!("{save} {name}.sav"), stored: stored(&file, s), creature: c, asked, record, loader: Loader::Git });
                }
            }
        }
    }
    if let Some(t) = tally {
        for (k, n) in kinds {
            *t.entry(k).or_default() += n;
        }
    }
    out
}

#[test]
fn every_saved_creature_has_the_stats_game_wrote() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() || !Path::new(SAVES).is_dir() {
        return;
    }
    let res = resources(root);
    let two_da = ResType::from_extension("2da").unwrap();
    let mut rules = TableSet::load(1, |name| res.read(name, two_da).ok().flatten());
    let mut dirs: Vec<_> = std::fs::read_dir(SAVES).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let mut t = Tally { creatures: 0, same: [0; 9], explained: BTreeMap::new(), differences: Vec::new(), by_kind: BTreeMap::new() };
    for dir in dirs {
        let loaded = load_save(&dir, &res, &mut rules, Some(&mut t.by_kind));
        let tables = rules.rule_tables.as_ref().unwrap();
        for l in &loaded {
            t.check(&l.what, l.stored, &l.creature, tables, l.asked);
        }
    }
    let report = format!(
        "{} creatures ({:?}); the same by field: {:?}; of those explained: {:?}; differences: {}",
        t.creatures,
        t.by_kind,
        FIELDS.iter().zip(t.same).collect::<Vec<_>>(),
        t.explained,
        t.differences.len()
    );
    eprintln!("{report}");
    if let Ok(out) = std::env::var("TSL_CREATURE_STATS_OUT") {
        let mut text = report.clone();
        text.push('\n');
        for d in &t.differences {
            text.push_str(d);
            text.push('\n');
        }
        let _ = std::fs::write(out, text);
    }
    for d in t.differences.iter().take(40) {
        eprintln!("  {d}");
    }
    assert!(t.creatures > 1000, "the saves' creatures: {}", t.creatures);
    assert!(t.differences.is_empty(), "{} creatures with stats other than the game's", t.differences.len());
}

/// A record loaded as `loader` loads it, under `asked`'s G_PC_LEVEL and party table.
fn load_record(loader: Loader, record: &Out, asked: Asked, res: &ResMan, rules: &mut TableSet) -> Option<Creature> {
    let bytes = write_gff(b"GFF ", record);
    let file = File::new(&bytes)?;
    let top = file.top_level()?;
    rules.pc_level = asked.pc_level;
    rules.played_npc = asked.played_npc;
    let ids = &mut ObjectIds::default();
    let talk = &tsl_world::NoTalk;
    match loader {
        Loader::Git => Some(tsl_world::git::load_saved_creature(&file, top, ids, res, talk, rules).0).filter(|c| c.stats_error == 0),
        Loader::Player => tsl_world::git::load_character_from_ifo(&file, top, ids, res, talk, rules).map(|(c, _)| c),
        Loader::Pifo => tsl_world::git::load_character_from_pifo(&file, top, ids, res, talk, rules).map(|(c, _)| c),
        Loader::Member => tsl_world::git::load_npc_file(&file, top, ids, res, talk, rules).0,
    }
}

/// WriteFieldSHORT's value into the record (the field replaced, or added).
fn set_short(record: &mut Out, label: &str, v: i32) {
    let mut f = Out::new(0);
    f.short(label, v as u32);
    let (_, value) = f.fields.remove(0);
    match record.fields.iter_mut().find(|(l, _)| l == label) {
        Some((_, at)) => *at = value,
        None => record.push(label, value),
    }
}

/// The creature after `n` loads (n >= 1) of `l`'s record, each from what the save before it
/// wrote: SaveStats' CurrentHitPoints and CurrentForce for the creature as loaded (what the
/// loaders read back of what it works out), the rest of the record as it was. The first load is
/// the save's own (`l.creature`); the player's next ones are a module change's (TEMP:pifo).
fn after_loads(l: &Loaded, n: usize, res: &ResMan, rules: &mut TableSet) -> Option<Creature> {
    let mut c = l.creature.clone();
    if n <= 1 {
        return Some(c);
    }
    let mut record = l.record.out()?;
    let again = if l.loader == Loader::Player { Loader::Pifo } else { l.loader };
    for _ in 1..n {
        let cm = computed(&c, rules.rule_tables.as_ref()?, l.asked);
        for (label, i) in [("CurrentHitPoints", 5), ("CurrentForce", CURRENT_FORCE)] {
            if let Some(v) = cm[i] {
                set_short(&mut record, label, v);
            }
        }
        c = load_record(again, &record, l.asked, res, rules)?;
    }
    Some(c)
}

/// Where a save stands on a route (the modules a session went through, in order): twice the
/// index of its module, one less for a transition autosave (on the way into the module, before
/// it loaded), the first from `from` on. None when its module isn't on the route there.
fn position(route: &[String], module: &str, transition: bool, from: i64) -> Option<i64> {
    let first = ((from + 1).max(0) / 2) as usize;
    (first..route.len()).find(|&i| route[i] == module).map(|i| 2 * i as i64 - transition as i64)
}

/// The modules the game entered between two saves on a route, each save its module and whether
/// it's a transition autosave: those after the first save's place up to the second's. A first
/// save off the route stands before it (a tour's first save). None when the second's module
/// isn't on the route after the first.
fn entered_between(route: &[String], from: (&str, bool), to: (&str, bool)) -> Option<Vec<String>> {
    let start = position(route, from.0, from.1, -1).unwrap_or(-1);
    let end = position(route, to.0, to.1, start)?;
    Some(route.iter().enumerate().filter(|&(i, _)| start < 2 * i as i64 && 2 * i as i64 <= end).map(|(_, m)| m.clone()).collect())
}

/// LoadCharacterFromIFO(-1) and (index) over the same element (the test saves' transition
/// autosaves' pifo.ifo players): the same stats, but TEMP:pifo's ReadItemsFromGff(0, 1, 0) makes
/// each item a new object where a module.ifo's (1, 1, 0) keeps the saved ids.
#[test]
fn a_pifo_player_loads_as_a_module_s_with_new_item_ids() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() || !Path::new(SAVES).is_dir() {
        return;
    }
    let res = resources(root);
    let two_da = ResType::from_extension("2da").unwrap();
    let rules = TableSet::load(1, |name| res.read(name, two_da).ok().flatten());
    let tables = rules.rule_tables.as_ref().unwrap();
    let asked = Asked { pc_level: None, played_npc: -1 };
    let mut checked = 0;
    for dir in std::fs::read_dir(SAVES).unwrap().flatten().map(|e| e.path()) {
        let Ok(bytes) = std::fs::read(dir.join("pifo.ifo")) else { continue };
        let f = File::new(&bytes).unwrap();
        let list = f.list(0, b"Mod_PlayerList").expect("a player list");
        let s = f.list_element(&list, 0).expect("a player");
        let saved: Vec<u32> = f.list(s, b"Equip_ItemList").map_or(Vec::new(), |l| (0..f.list_count(&l)).filter_map(|i| f.list_element(&l, i)).map(|e| f.dword(e, "ObjectId", 0).1).collect());
        let ids = |c: &Creature| -> Vec<u32> { c.equipment.iter().map(|(_, i)| i.object.id.0).collect() };
        let (from_ifo, _) = tsl_world::git::load_character_from_ifo(&f, s, &mut ObjectIds::default(), &res, &tsl_world::NoTalk, &rules).expect("loads");
        let (from_pifo, _) = tsl_world::git::load_character_from_pifo(&f, s, &mut ObjectIds::default(), &res, &tsl_world::NoTalk, &rules).expect("loads");
        assert!(!saved.is_empty(), "{}: equipped", dir.display());
        let mut kept = ids(&from_ifo);
        kept.sort_unstable();
        let mut written = saved.clone();
        written.sort_unstable();
        assert_eq!(kept, written, "{}: a module.ifo's items keep their ids", dir.display());
        assert!(ids(&from_pifo).iter().all(|id| !saved.contains(id)), "{}: TEMP:pifo's items are new objects: {:?} against {saved:?}", dir.display(), ids(&from_pifo));
        assert_eq!(computed(&from_ifo, tables, asked), computed(&from_pifo, tables, asked), "{}: the same stats", dir.display());
        checked += 1;
    }
    eprintln!("{checked} pifo.ifo players");
}

/// The ST1 library's steps (tools/creature_stats_tour.txt's route): a transition autosave
/// stands before its module (DoPCAutosave runs in StartNewModule before ExecuteLoadModule), a
/// save in its module; a copy that caught a later save makes a longer step.
#[test]
fn the_modules_entered_between_two_saves() {
    let route: Vec<String> = "101per 151har 201tel 231tel 262tel 301nar 351nar 401dxn 501ond 601dan 701kor".split(' ').map(String::from).collect();
    let between = |from: (&str, bool), to: (&str, bool)| entered_between(&route, from, to).map(|v| v.join(" "));
    // 001EBO loaded from disk, then 151HAR's copy: the autosave into 201TEL.
    assert_eq!(between(("001ebo", false), ("201tel", true)).as_deref(), Some("101per 151har"));
    assert_eq!(between(("201tel", true), ("201tel", false)).as_deref(), Some("201tel"));
    assert_eq!(between(("201tel", false), ("231tel", false)).as_deref(), Some("231tel"));
    assert_eq!(between(("231tel", false), ("301nar", true)).as_deref(), Some("262tel"));
    assert_eq!(between(("301nar", true), ("301nar", false)).as_deref(), Some("301nar"));
    // 351NAR, then 401DXN's copy: the 501OND autosave.
    assert_eq!(between(("351nar", false), ("501ond", false)).as_deref(), Some("401dxn 501ond"));
    // The same save twice: nothing entered.
    assert_eq!(between(("601dan", false), ("601dan", false)).as_deref(), Some(""));
    assert_eq!(between(("601dan", false), ("950cor", false)), None);
}

/// the game's own loads and saves against tsl-world's load, after a live session: `BEFORE`
/// (TSL_CREATURE_STATS_BEFORE) a save and `AFTER` (TSL_CREATURE_STATS_AFTER) one the game wrote
/// after it. What the game did between the two decides what is compared and how:
///
/// - The modules it entered: those of `TSL_CREATURE_STATS_ROUTE` (the modules the session was
/// taken to, in order: a save factory tour's list) after BEFORE's place on it up to AFTER's
/// a transition autosave standing before its module (it is written before the module loads).
/// Without a route: AFTER's module (the game loaded BEFORE and went there).
/// - Whether the game loaded BEFORE from disk (TSL_CREATURE_STATS_LOADED, 1 unless "0": a
/// tour's first step; its later ones went on from where the game was when it wrote BEFORE).
///
/// ReadStatsFromGff works the current points out again at every load (a non-PC's
/// Force with the WIS modifier times its level), and a save writes what the creature in memory
/// holds, so a creature's record in AFTER is its BEFORE record through as many loads as the game
/// made of it in between: the player and the party's members (their availnpcN files: an NPC
/// outside the party is carried, never loaded) one at the disk load (a transition autosave's at
/// the move into its module, counted there) and one at every module entered ( writes
/// the player into TEMP:pifo and UpdateMembers the members' files, and the next module loads them
/// back); a module's creatures one at the disk load of the module BEFORE is in and one at each
/// entry into their module (CSWSArea::LoadCreatures from its stash). The module the game is in
/// when it writes a save stays in memory until it leaves it, when saves it again
/// unloaded: none. For a creature loaded (n > 0) tsl-world's load of BEFORE's record, n times
/// gives SaveStats' numbers; for one not loaded they must be what BEFORE stored. The creatures
/// compared: the player, the party's members, and those of BEFORE's and AFTER's modules and the
/// ones entered (by object id). The maximums, armour class and saves must agree; the current
/// points are listed, not failed (time passes in the modules between the two). Without both
/// folders the test does nothing.
#[test]
fn the_game_saves_what_tsl_world_loads() {
    let (Ok(before), Ok(after)) = (std::env::var("TSL_CREATURE_STATS_BEFORE"), std::env::var("TSL_CREATURE_STATS_AFTER")) else { return };
    let root = Path::new(INSTALL);
    let res = resources(root);
    let two_da = ResType::from_extension("2da").unwrap();
    let mut rules = TableSet::load(1, |name| res.read(name, two_da).ok().flatten());
    let (from_dir, to_dir) = (Path::new(&before), Path::new(&after));
    let then = load_save(from_dir, &res, &mut rules, None);
    let now = load_save(to_dir, &res, &mut rules, None);
    let (from_module, to_module) = (current_module_of(from_dir).unwrap_or_default(), current_module_of(to_dir).unwrap_or_default());
    let (from_transition, to_transition) = (transition_autosave(from_dir), transition_autosave(to_dir));
    let route: Vec<String> = match std::env::var("TSL_CREATURE_STATS_ROUTE") {
        Ok(r) => r.split_whitespace().map(|m| m.to_ascii_lowercase()).collect(),
        Err(_) => vec![to_module.clone()],
    };
    let from_disk = std::env::var("TSL_CREATURE_STATS_LOADED").map_or(true, |v| v != "0");
    // BEFORE off the route: the route starts after it (a tour's first save).
    let entered = entered_between(&route, (&from_module, from_transition), (&to_module, to_transition))
        .unwrap_or_else(|| panic!("{after}'s module {to_module} isn't on the route {route:?} after {before}'s {from_module}"));
    // A transition autosave's player and party are loaded at the move into its module.
    let disk = from_disk && !from_transition;
    let members: Vec<String> = std::fs::read(from_dir.join("PARTYTABLE.res"))
        .ok()
        .and_then(|b| {
            let f = File::new(&b)?;
            let list = f.list(0, b"PT_MEMBERS")?;
            Some((0..f.list_count(&list)).filter_map(|i| f.list_element(&list, i)).map(|e| format!("file availnpc{}.utc", f.int(e, "PT_MEMBER_ID", 0).1 as i32)).collect())
        })
        .unwrap_or_default();
    let party_loads = entered.len() + disk as usize;
    // How many times the game loaded the creature between the two saves; None: not compared.
    let loads = |key: &str| -> Option<usize> {
        if key == "player current 0" || members.iter().any(|m| m == key) {
            return Some(party_loads);
        }
        let module = key.strip_prefix("git ")?.split(' ').next()?;
        let n = entered.iter().filter(|m| m.as_str() == module).count() + (disk && module == from_module) as usize;
        (n > 0 || module == from_module || module == to_module).then_some(n)
    };
    let kind = |transition: bool| if transition { "a transition autosave" } else { "a save" };
    eprintln!(
        "the game: {before} ({}, {from_module}{}) -> {after} ({}, {to_module}); modules entered between: {entered:?}; the player and party loaded {party_loads} times",
        kind(from_transition),
        if disk { ", loaded from disk" } else { "" },
        kind(to_transition)
    );
    let (mut matched, mut kept, mut same, mut lines) = (0usize, 0usize, [0usize; 9], Vec::new());
    let mut fixed_differ = 0usize;
    // The fields the loads change (the computed number isn't the one BEFORE stores) that the
    // game then wrote as computed: the drifts and moves the first test explains, seen happen.
    let mut changed = Vec::new();
    for b in &then {
        let Some(n) = loads(&b.key) else { continue };
        let Some(a) = now.iter().find(|a| a.key == b.key) else { continue };
        matched += 1;
        let predicted = if n == 0 {
            kept += 1;
            b.stored
        } else {
            let c = after_loads(b, n, &res, &mut rules).unwrap_or_else(|| panic!("{} {} loads again", b.what, b.key));
            computed(&c, rules.rule_tables.as_ref().unwrap(), b.asked)
        };
        let mut diffs = Vec::new();
        for i in 0..FIELDS.len() {
            if predicted[i] == a.stored[i] {
                same[i] += 1;
                if predicted[i] != b.stored[i] {
                    changed.push(format!("{} {} {}: {:?} -> {:?} ({n} loads)", b.key, String::from_utf8_lossy(&b.creature.object.tag), FIELDS[i], b.stored[i], a.stored[i]));
                }
            } else {
                if !matches!(FIELDS[i], "CurrentHitPoints" | "PregameCurrent" | "CurrentForce") {
                    fixed_differ += 1;
                }
                diffs.push(format!("{} saved {:?} predicted {:?} (stored before {:?}, {n} loads)", FIELDS[i], a.stored[i], predicted[i], b.stored[i]));
            }
        }
        if !diffs.is_empty() {
            lines.push(format!("{} {}: {}", b.key, String::from_utf8_lossy(&b.creature.object.tag), diffs.join(", ")));
        }
    }
    eprintln!(
        "{matched} creatures in both saves ({kept} kept in memory, {} loaded again); the same by field: {:?}; {} creatures differ; {} fields the loads change, written so",
        matched - kept,
        FIELDS.iter().zip(same).collect::<Vec<_>>(),
        lines.len(),
        changed.len()
    );
    for l in &lines {
        eprintln!("  {l}");
    }
    for c in &changed {
        eprintln!("  changed as predicted: {c}");
    }
    assert!(matched > 0, "no creature of {before} in {after}");
    assert_eq!(fixed_differ, 0, "maximums, armour class or saves the game wrote differ from tsl-world's load");
}

/// tsl-world's own save and load: a non-PC's current Force points grow by its WIS modifier times
/// its level, plus its ForcePoints, at every load (ReadStatsFromGff, adds the modifier
/// times the level to CurrentForce for a creature whose stats' (IsPC) is 0, whoever loads
/// it; SaveStats, writes current - (GetMaxForcePoints - ForcePoints), and
/// GetMaxForcePoints is 0 without a Force class), while a PC's come back as they were: the
/// numbers the tours see grow only where the game loaded the creature. The test saves' creatures
/// with a growth, each loaded three times through its record as the save writes it.
#[test]
fn a_non_pc_s_force_grows_at_every_load_and_a_pc_s_does_not() {
    let root = Path::new(INSTALL);
    let dir = Path::new(SAVES).join("601DAN");
    if !root.join("chitin.key").is_file() || !dir.is_dir() {
        return;
    }
    let res = resources(root);
    let two_da = ResType::from_extension("2da").unwrap();
    let mut rules = TableSet::load(1, |name| res.read(name, two_da).ok().flatten());
    let loaded = load_save(&dir, &res, &mut rules, None);
    let (mut grown, mut pcs) = (0, 0);
    for l in &loaded {
        if !matches!(l.loader, Loader::Git | Loader::Player) {
            continue;
        }
        let tables = rules.rule_tables.as_ref().unwrap();
        let first = computed(&l.creature, tables, l.asked)[CURRENT_FORCE];
        let is_pc = l.creature.stats.is_pc != 0;
        let mut alone = l.creature.clone();
        alone.party_member = 0;
        let asked = RulesServer { pc_level: l.asked.pc_level, played_npc: l.asked.played_npc, ..RulesServer::default() };
        let (level, max) = {
            let v = RulesView::of(tables, &alone, asked);
            (tsl_rules::stats::level(&v, alone.object.id, false), tsl_rules::creature::max_force_points(&v, alone.object.id))
        };
        let (Ok(level), Ok(max)) = (level, max) else { continue };
        let (level, force_points) = (level as i32, l.creature.stats.force_points as i16 as i32);
        let step = tsl_rules::tables::stat_modifier(l.creature.stats.abilities[3]) as i32 * level + force_points;
        // ReadStatsFromGff takes CurrentForce plus the modifier times the level when ForcePoints
        // plus that is above the level (else the level, or less), and GetMaxForcePoints is 0
        // without a Force class, so SaveStats adds ForcePoints back: such a creature's saved
        // number grows by `step` a cycle (kept inside a short here). A PC without the
        // player-class effects (108, 109: their copies move the points at each load, the first
        // test's ClassForceMove) keeps its own.
        let grows = !is_pc && max == 0 && step > level && l.stored[CURRENT_FORCE].is_some_and(|s| s + 3 * step < 30_000);
        let plain_pc = is_pc && l.creature.effects.iter().all(|e| e.kind != 108 && e.kind != 109);
        if !(grows || plain_pc) {
            continue;
        }
        let thrice = after_loads(l, 3, &res, &mut rules).expect("loads again");
        let third = computed(&thrice, rules.rule_tables.as_ref().unwrap(), l.asked)[CURRENT_FORCE];
        let (Some(first), Some(third)) = (first, third) else { continue };
        if grows {
            assert_eq!(third - first, 2 * step, "{} {}: two more loads grow it twice", l.what, l.key);
            grown += 1;
        } else {
            assert_eq!(third, first, "{} {}: a PC's comes back as it was", l.what, l.key);
            pcs += 1;
        }
    }
    eprintln!("{grown} non-PCs grew at each load, {pcs} PCs kept theirs");
    assert!(grown > 0 && pcs > 0, "601DAN has both: {grown} grown, {pcs} PCs");
}
