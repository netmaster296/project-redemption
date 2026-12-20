//! The Exile's vitality against files the engine wrote.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_sim::server::Server;
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The library save's SAVEGAME.sav entry NAME.utc.
fn expected_creature_utc(save: &str, name: &str) -> Option<Vec<u8>> {
    let dir = Path::new(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    let s = tsl_formats::save::Save::open(&dir).ok()?;
    let game = s.game.as_ref()?;
    let entry = game.archive.find(name, ResType(2027))?;
    game.archive.read(entry).ok()
}

/// Every pc.utc, availnpcN.utc and availpupN.utc of the library's saves, each distinct file once (name, bytes).
fn expected_save_files() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let Ok(dirs) = std::fs::read_dir(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }) else { return out };
    let mut saves: Vec<String> = dirs.filter_map(|d| d.ok()).map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('_')).collect();
    saves.sort();
    let names: Vec<String> = std::iter::once("pc".to_string()).chain((0..12).map(|i| format!("availnpc{i}"))).chain((0..3).map(|i| format!("availpup{i}"))).collect();
    for save in &saves {
        for name in &names {
            if let Some(bytes) = expected_creature_utc(save, name)
                && !out.iter().any(|(_, b)| *b == bytes)
            {
                out.push((format!("{save}/{name}.utc"), bytes));
            }
        }
    }
    out
}

/// A quick character file (the rules need a server; the character itself is not used).
fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

/// The file's top-level SHORT fields of the hit and Force points.
fn stored(bytes: &[u8]) -> Vec<(&'static str, i16)> {
    use tsl_world::gff::{File, Reads};
    let f = File::new(bytes).expect("a GFF");
    ["HitPoints", "CurrentHitPoints", "MaxHitPoints", "PregameCurrent", "ForcePoints", "CurrentForce", "MaxForcePoints"]
        .into_iter()
        .map(|label| (label, f.short(0, label, 0x7fff).1 as i16))
        .collect()
}

/// The seven fields as the simulation reads the file (tsl-world's ReadStatsFromGff and LoadCreature with its items) and
/// SaveStats writes it again (`rules_values`), under the rules given. The ids start from CGameObjectArray's constructor's
/// counters: the file's items keep their own ids (AddObjectAtPos), which the new game's counters would collide with (the
/// creature, made with OBJECT_INVALID, would take the id of one of Atton's items and the item would not be equipped).
fn read_and_saved(server: &Server, bytes: &[u8], rules: &dyn tsl_world::rules::Rules) -> (Vec<(&'static str, i16)>, tsl_world::Creature) {
    let file = tsl_world::gff::File::new(bytes).unwrap();
    let mut ids = tsl_world::ObjectIds::default();
    let (c, _) = tsl_world::git::load_saved_creature(&file, 0, &mut ids, &server.resman, &tsl_world::NoTalk, rules);
    let out = c.rules_values(rules);
    let ours = stored(bytes)
        .iter()
        .map(|&(label, _)| {
            let v = match label {
                "HitPoints" => Some(c.object.max_hp as u16 as u32),
                "ForcePoints" => Some(c.stats.force_points as u32),
                _ => out.value(label),
            };
            (label, v.map_or(0x7fff, |v| v as u16 as i16))
        })
        .collect();
    (ours, c)
}

#[test]
fn the_games_pc_file_reads_and_saves_back_to_the_same_points() {
    let Some(game) = game() else { return };
    let Some(bytes) = expected_creature_utc("101PER", "pc") else {
        eprintln!("no library save 101PER; skipped");
        return;
    };
    let server = Server::new_game(&game, "201TEL", &bic(&game), 0).expect("the new game starts");
    assert_eq!(server.rules.played_npc, -1, "the player plays its own character, as when the engine wrote the file");
    let exe = stored(&bytes);
    assert_eq!(
        exe,
        [("HitPoints", 156), ("CurrentHitPoints", 156), ("MaxHitPoints", 241), ("PregameCurrent", 241), ("ForcePoints", 228), ("CurrentForce", 228), ("MaxForcePoints", 701)],
        "the library's pc.utc as the engine wrote it"
    );
    let (ours, c) = read_and_saved(&server, &bytes, &server.rules);
    assert_eq!(c.stats.is_pc, 1);
    assert_eq!(ours, exe, "the seven fields as SaveStats writes them again, against the game's");
    // The same file under the other branch: GetMaxHitPoints answers base + (CON + feats) x level.
    let played = tsl_world::rules::WithPlayedNpc { inner: &server.rules, played_npc: 8 };
    let (other, _) = read_and_saved(&server, &bytes, &played);
    assert_ne!(other, exe, "the record branch is what makes the numbers the game's");
}

/// The same over every party member's file of the library (availnpcN.utc, availpupN.utc: IsPC 0, so ReadStatsFromGff's
/// non-PC branch - CurrentHitPoints + CON modifier x level, at least the level, then the HitPoints comparison - and
/// GetMaxHitPoints' base + (CON + feats) x level) and every distinct pc.utc: each written back as the engine wrote it. The one
/// field that may not come back is a non-Jedi's CurrentForce: the read
/// adds WIS x level and the write takes off max - ForcePoints, so it grows at every save after a load, in the engine as here
/// (`a_non_jedis_force_points_grow_at_each_save_as_in_the_exe`).
#[test]
fn every_party_file_game_wrote_reads_and_saves_back_to_the_same_points() {
    let Some(game) = game() else { return };
    let files = expected_save_files();
    if files.is_empty() {
        eprintln!("no library saves; skipped");
        return;
    }
    let server = Server::new_game(&game, "201TEL", &bic(&game), 0).expect("the new game starts");
    let (mut wrong, mut grows) = (Vec::new(), Vec::new());
    for (name, bytes) in &files {
        let exe = stored(bytes);
        let (ours, _) = read_and_saved(&server, bytes, &server.rules);
        let others_same = ours.iter().zip(&exe).all(|(a, b)| a.0 == "CurrentForce" || a == b);
        let max_force = exe.iter().find(|f| f.0 == "MaxForcePoints").map_or(-1, |f| f.1);
        if ours == exe {
            continue;
        } else if others_same && max_force == 0 {
            grows.push(name.clone());
        } else {
            wrong.push(format!("{name}: exe {exe:?}, ours {ours:?}"));
        }
    }
    assert!(files.len() > 10, "the library's files: {}", files.len());
    assert!(wrong.is_empty(), "{} of {} files differ:
{}", wrong.len(), files.len(), wrong.join("
"));
    assert!(grows.len() < files.len() / 4, "only a non-Jedi's Force points grow: {grows:?}");
}

/// Bao-Dur (availnpc1, class 9 at level 14, WIS 14: modifier 2; ForcePoints 48, MaxForcePoints 0) has CurrentForce 1908 in
/// fifteen of the library's saves and 1984 in the last, 950COR's: one load and save later the engine had added 76 = 2 x 14 (the
/// non-PC branch of ReadStatsFromGff : CurrentForce + WIS modifier x level) + 48 (SaveStats : current -
/// (GetMaxForcePoints 0 - ForcePoints 48)). The simulation reads 001EBO's file and saves it to 950COR's numbers, every field.
#[test]
fn a_non_jedis_force_points_grow_at_each_save_as_in_the_game() {
    let Some(game) = game() else { return };
    let (Some(before), Some(after)) = (expected_creature_utc("001EBO", "availnpc1"), expected_creature_utc("950COR", "availnpc1")) else {
        eprintln!("no library saves 001EBO and 950COR; skipped");
        return;
    };
    let server = Server::new_game(&game, "201TEL", &bic(&game), 0).expect("the new game starts");
    let (exe_before, exe_after) = (stored(&before), stored(&after));
    let force = |f: &[(&str, i16)]| f.iter().find(|x| x.0 == "CurrentForce").map(|x| x.1);
    assert_eq!((force(&exe_before), force(&exe_after)), (Some(1908), Some(1984)), "the game's two files");
    let (ours, _) = read_and_saved(&server, &before, &server.rules);
    assert_eq!(ours, exe_after, "001EBO's Bao-Dur read and saved gives what the engine saved after one more load");
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("exile-vitality-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The quick character of the class selection's slot `slot`.
fn quick_bic(game: &Path, slot: usize) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(slot);
    c.quick(&t);
    c.set_name(b"Exile").unwrap();
    c.bic(&t)
}

/// The server's game written into a slot of a scratch folder (as the save screen writes it); its SAVEGAME.sav's NAME.utc.
fn saved_utc(game: &Path, server: &Server, folder: &str, name: &str) -> Vec<u8> {
    use tsl_world::save::env::{GameEnv, WriteOptions};
    let env = GameEnv::open(game).unwrap();
    let mut saved = env.new_game();
    server.save_game(&mut saved, &env.res, &env.talk, Some(1)).expect("saves");
    let out = scratch(folder).join("000004 - Game3");
    let module = server.module.name.to_ascii_lowercase();
    let nfo = tsl_world::save::game::Nfo { last_module: module.clone().into_bytes(), pc_name: b"Exile".to_vec(), area_name: module.into_bytes(), played: 1, ..Default::default() };
    let options = WriteOptions { name: Some(folder.as_bytes().to_vec()), number: Some(4), overwrite: true, nfo: Some(nfo), ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
    let s = tsl_formats::save::Save::open(&out).unwrap();
    let archive = &s.game.as_ref().unwrap().archive;
    archive.read(archive.find(name, ResType(2027)).expect("the save holds the file")).unwrap()
}

/// What a top-level field of a GFF holds, as text (for the abilities and the feats).
fn bytes_of(bytes: &[u8], label: &str) -> u8 {
    use tsl_world::gff::{File, Reads};
    File::new(bytes).unwrap().byte(0, label, 0xff).1
}

fn feats(bytes: &[u8]) -> Vec<u16> {
    use tsl_world::gff::{File, Reader, Reads};
    let f = File::new(bytes).unwrap();
    let Some(list) = f.list(0, b"FeatList") else { return Vec::new() };
    let mut v: Vec<u16> = (0..f.list_count(&list)).filter_map(|i| f.list_element(&list, i)).map(|e| f.word(e, "Feat", 0).1).collect();
    v.sort();
    v
}

const EXPECTED_GUARDIAN_AT_THE_FIRST_SWITCH: [(&str, i16); 7] =
    [("HitPoints", 0), ("CurrentHitPoints", 0), ("MaxHitPoints", 38), ("PregameCurrent", 38), ("ForcePoints", 0), ("CurrentForce", 0), ("MaxForcePoints", 0)];

#[test]
fn the_new_games_guardian_writes_at_the_first_switch_what_game_wrote() {
    let Some(game) = game() else { return };
    let bic = quick_bic(&game, 2);
    let abilities: Vec<u8> = ["Str", "Dex", "Con", "Int", "Wis", "Cha"].iter().map(|l| bytes_of(&bic, l)).collect();
    assert_eq!(abilities, [14, 14, 14, 14, 12, 10], "the quick Guardian's abilities are the engine file's");
    assert_eq!(feats(&bic), [5, 6, 8, 11, 28, 29, 30, 31, 39, 40, 43, 44, 55, 84, 101, 107, 206, 207], "and its feats");
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = tsl_sim::script::Runner::new(Server::new_game(&game, "001EBO", &bic, 0).expect("the new game starts"), defs);
    let call = |r: &mut tsl_sim::script::Runner, name: &str, args: &[tsl_nwscript::vm::Value]| match r.engine_call(name, args, tsl_nwscript::commands::INVALID) {
        tsl_sim::script::Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    };
    use tsl_nwscript::vm::Value;
    assert_eq!(call(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), [Value::Int(1)]);
    assert_eq!(call(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), [Value::Int(1)]);
    let pc = saved_utc(&game, &r.server, "guardian-first-switch", "pc");
    assert_eq!(stored(&pc), EXPECTED_GUARDIAN_AT_THE_FIRST_SWITCH, "the simulation's pc.utc against the game's");
}

/// - hit points: CurrentHitPoints 0 + (GetMaxHitPoints(1) - HitPoints 0). GetMaxHitPoints answers the non-record
/// branch: base 0 + (CON modifier 2 + feats) x level 1, and the creature has no feat yet (the FeatList is
/// read after): 2. Then the FeatList (Toughness 84: +1, feat 206: +25) moves the maximum 2 -> 28 and SetCurrentHitPoints
/// adds the 26: 28. ReadItemsFromGff equips nothing that changes CON (the prologue's Exile wears none).
/// - Force points: CurrentForce 0 + (GetMaxForcePoints - ForcePoints 0); GetMaxForcePoints, non-record branch:
/// ForcePoints 0 + WIS modifier 1 x level 1 = 1, a Jedi class: at least the level, 1; no feat changes it: 1.
///
/// becomes -1 at the function's end, and the maximums are the record branch's again: 38 and 0.
/// So the game's Guardian stands at 28 of 38 hit points and 1 of 0 Force points after the prologue (the round-5b report's
/// "28/38, force 1/0"; a quick Sentinel, LvlStatHitDie 8: 28 of 36).
#[test]
fn the_switch_back_gives_the_guardian_the_points_expected_code_works_out() {
    let Some(game) = game() else { return };
    let bic = quick_bic(&game, 2);
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = tsl_sim::script::Runner::new(Server::new_game(&game, "001EBO", &bic, 0).expect("the new game starts"), defs);
    use tsl_nwscript::vm::Value;
    for (name, args) in [("AddAvailableNPCByTemplate", vec![Value::Int(8), Value::String("p_t3m4".into())]), ("SwitchPlayerCharacter", vec![Value::Int(8)]), ("SwitchPlayerCharacter", vec![Value::Int(-1)])] {
        match r.engine_call(name, &args, tsl_nwscript::commands::INVALID) {
            tsl_sim::script::Answer::Push(v) => assert_eq!(v, [Value::Int(1)], "{name}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(r.server.rules.played_npc, -1);
    let pc = r.server.party.controlled_creature();
    let id = tsl_world::ObjectId(pc);
    let (current, force) = {
        let c = &r.server.area.as_ref().unwrap().creature(id).unwrap().data;
        (c.object.current_hit_points() as i16, c.stats.rules.current_force_points)
    };
    let maxima = tsl_sim::combat::with_view(&mut r, &mut tsl_sim::script::Quiet, |v| {
        (tsl_rules::creature::max_hit_points_virtual(v, id, true).ok(), tsl_rules::creature::max_force_points(v, id).ok())
    });
    assert_eq!((current, maxima.map(|m| m.0)), (28, Some(Some(38))), "the hit points: current, maximum");
    assert_eq!((force, maxima.map(|m| m.1)), (1, Some(Some(0))), "the Force points: current, maximum");
}

/// EV-2: a save made after the switch back and loaded in a second server (as a second process loads it) gives the Exile the
/// same current and maximum points. SaveStats with at -1: CurrentHitPoints = 28 - (38 - 0) = -10
/// CurrentForce = 1 - (0 - 0) = 1; ReadStatsFromGff's PC branch with at -1 (the save's PT_CONTROLLED_NPC): -10 + 38 =
/// 28 and 1 + 0 = 1.
#[test]
fn the_guardian_after_the_switch_back_keeps_her_points_across_a_save_and_a_load() {
    let Some(game) = game() else { return };
    let bic = quick_bic(&game, 2);
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = tsl_sim::script::Runner::new(Server::new_game(&game, "201TEL", &bic, 0).expect("the new game starts"), defs);
    use tsl_nwscript::vm::Value;
    for (name, args) in [("AddAvailableNPCByTemplate", vec![Value::Int(8), Value::String("p_t3m4".into())]), ("SwitchPlayerCharacter", vec![Value::Int(8)]), ("SwitchPlayerCharacter", vec![Value::Int(-1)])] {
        match r.engine_call(name, &args, tsl_nwscript::commands::INVALID) {
            tsl_sim::script::Answer::Push(v) => assert_eq!(v, [Value::Int(1)], "{name}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    let points = |server: &Server| {
        let c = &server.area.as_ref().unwrap().creature(tsl_world::ObjectId(server.party.controlled_creature())).unwrap().data;
        let v = c.rules_values(&server.rules);
        let max = |label: &str| v.value(label).map(|x| x as u16 as i16);
        ((c.object.current_hp as u16 as i16, max("MaxHitPoints")), (c.stats.rules.current_force_points, max("MaxForcePoints")))
    };
    let before = points(&r.server);
    assert_eq!(before, ((28, Some(38)), (1, Some(0))), "after the switch back, as the game's code works it out");
    let player = saved_player(&game, &r.server, "guardian-after-switch-back");
    assert_eq!(player[1..4], [("CurrentHitPoints", -10), ("MaxHitPoints", 38), ("PregameCurrent", 28)], "the save's player record");
    let out = scratch_slot("guardian-after-switch-back");
    let second = Server::load_save(&game, &out).expect("the written save loads");
    assert_eq!(points(&second), before, "the Exile's current and maximum points after the load");
}

/// The folder `saved_utc` wrote.
fn scratch_slot(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("exile-vitality-tests").join(folder).join("000004 - Game3")
}

/// The save's player (module.ifo's Mod_PlayerList, in the module's .sav inside SAVEGAME.sav): its seven point fields.
fn saved_player(game: &Path, server: &Server, folder: &str) -> Vec<(&'static str, i16)> {
    use tsl_formats::gff::Value;
    saved_utc_or_none(game, server, folder);
    let s = tsl_formats::save::Save::open(scratch_slot(folder)).unwrap();
    let archive = &s.game.as_ref().unwrap().archive;
    let module = server.module.name.to_ascii_lowercase();
    let sav = archive.read(archive.find(&module, ResType(2057)).expect("the module's .sav")).unwrap().to_vec();
    let inner = tsl_formats::erf::Erf::parse(sav).expect("an ERF");
    let ifo = inner.read(inner.find("module", ResType(2014)).expect("module.ifo")).unwrap().to_vec();
    let gff = tsl_formats::gff::Gff::parse(&ifo).unwrap();
    let player = match gff.root.get("Mod_PlayerList") {
        Some(Value::List(l)) => l[0].clone(),
        other => panic!("Mod_PlayerList: {other:?}"),
    };
    EXPECTED_GUARDIAN_AT_THE_FIRST_SWITCH
        .iter()
        .map(|&(label, _)| match player.get(label) {
            Some(Value::Short(v)) => (label, *v),
            other => panic!("{label}: {other:?}"),
        })
        .collect()
}

/// `saved_utc` without asking for a file.
fn saved_utc_or_none(game: &Path, server: &Server, folder: &str) {
    use tsl_world::save::env::{GameEnv, WriteOptions};
    let env = GameEnv::open(game).unwrap();
    let mut saved = env.new_game();
    server.save_game(&mut saved, &env.res, &env.talk, Some(1)).expect("saves");
    let out = scratch(folder).join("000004 - Game3");
    let module = server.module.name.to_ascii_lowercase();
    let nfo = tsl_world::save::game::Nfo { last_module: module.clone().into_bytes(), pc_name: b"Exile".to_vec(), area_name: module.into_bytes(), played: 1, ..Default::default() };
    let options = WriteOptions { name: Some(folder.as_bytes().to_vec()), number: Some(4), overwrite: true, nfo: Some(nfo), ..WriteOptions::default() };
    env.write(&mut saved, &out, &options).expect("written");
}
