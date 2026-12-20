//! The creatures of the test saves as the standalone dressing (appearance.rs run by dress.rs over its DressHost)
//! dresses them, against the dressing dress.rs held before the standalone flow (its rules transcribed by hand from the
//! same functions, kept here as `transcribed`): every creature of each save's area (the saved.git) and its
//! party (module.ifo's Mod_PlayerList, the availnpcN.utc in SAVEGAME.sav). The two must agree on everything
//! the transcription covered; the standalone flow's additions (SetAppearanceAlignment's textures, the Handmaiden's
//! appearance) are the only differences allowed, and each is checked to be one. Skipped without the install
//! or the saves.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_formats::save::Save;
use tsl_render::area::Wielded;
use tsl_render::dress::{self, Dress, GOGGLE_HOOK, SLOT_BODY, SLOT_HEAD};
use tsl_render::resources::{DEFAULT_TEXTURE_PACK, Resources};
use tsl_world::gff::{File, Reader};
use tsl_world::{Creature, INVALID, NoTalk};

fn install() -> Option<PathBuf> {
    let root = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    root.join("chitin.key").is_file().then_some(root)
}

/// The save's creatures: its area's (the saved.git), the player and the party members, as redemption
/// load_save_objects reads them.
fn creatures(res: &mut Resources, save: &Save) -> Vec<Creature> {
    let mut out = Vec::new();
    let Ok(Some(state)) = save.current_module() else { return out };
    let read = |restype: u16| state.erf.entries.iter().find(|e| e.restype == ResType(restype)).and_then(|e| state.erf.read(e).ok()).map(<[u8]>::to_vec);
    let ifo = state.erf.find("module", ResType(2014)).and_then(|e| state.erf.read(e).ok()).map(<[u8]>::to_vec);
    let ifo = ifo.as_deref().and_then(File::new);
    let mut ids = ifo.as_ref().map(|f| tsl_world::ObjectIds::from_ifo(f, 0)).unwrap_or_default();
    let rules = tsl_render::area::world_rules(res);
    if let Some(git) = read(2023)
        && let Some(file) = File::new(&git)
    {
        out.extend(tsl_world::Area::new(INVALID).load_git(&file, true, &mut ids, &res.resman, &NoTalk, &rules).creatures);
    }
    if let Some(ifo) = &ifo
        && let Some(list) = ifo.list(0, b"Mod_PlayerList")
        && let Some(pc) = ifo.list_element(&list, 0)
    {
        out.push(tsl_world::git::load_saved_creature(ifo, pc, &mut ids, &res.resman, &NoTalk, &rules).0);
    }
    if let (Some(party), Some(game)) = (&save.party, &save.game) {
        for member in &party.members {
            let Some(entry) = game.archive.find(&format!("availnpc{}", member.npc), ResType(2027)) else { continue };
            let Ok(utc) = game.archive.read(entry) else { continue };
            if let Some(f) = File::new(&utc) {
                out.push(tsl_world::git::load_saved_creature(&f, 0, &mut ids, &res.resman, &NoTalk, &rules).0);
            }
        }
    }
    out
}

fn tag(c: &Creature) -> String {
    let t = &c.object.tag;
    String::from_utf8_lossy(&t[..t.iter().position(|&b| b == 0).unwrap_or(t.len())]).into_owned()
}

/// The old dressing: the model, body texture, head, head texture and headgear.
type Dressed = (String, Option<String>, Option<String>, Option<String>, Option<Wielded>);

/// dress.rs's dress before the lift (master 02ca444), from its own helpers.
fn transcribed(res: &mut Resources, c: &Creature) -> Option<Dressed> {
    let appearance = c.stats.appearance_type as usize;
    let table = res.table("appearance")?;
    let slot = |s: u32| c.equipment.iter().find(|(slot, _)| *slot == s).map(|(_, item)| item);
    let armour = slot(SLOT_BODY);
    let (letter, texture_var) = dress::body_letter(armour.map(|i| (i.body_variation, i.texture_variation)));
    let model_type = table.get(appearance, "modeltype").unwrap_or("F").trim().to_ascii_uppercase();
    let b = model_type == "B";
    let (model, texture) = if b {
        let model = table.get(appearance, &format!("model{letter}")).filter(|m| !m.trim().is_empty());
        let texture = dress::b_texture(table.get(appearance, &format!("tex{letter}")), texture_var, |n| dress::exists(res, n, "tga") || dress::exists(res, n, "tpc"));
        (model, texture)
    } else {
        let texture = dress::race_texture(table.get(appearance, "racetex"), |n| dress::exists(res, n, "tga") || dress::exists(res, n, "tpc"));
        (table.get(appearance, "race"), texture)
    };
    let model = model?.to_string();
    let head_item = slot(SLOT_HEAD);
    let (mut head, mut head_texture) = (None, None);
    if b && dress::has_head(c.stats.head, head_item.is_some()) {
        let int = |column: &str| table.get(appearance, column).and_then(|v| v.trim().parse::<usize>().ok());
        let row = dress::head_row(int("normalhead"), int("backuphead"), c.stats.use_backup_head != 0, c.stats.duplicating_head);
        if let Some(heads) = row.and_then(|_| res.table("heads")) {
            let row = row.unwrap_or(0);
            head = heads.get(row, "head").map(str::to_string);
            if head.is_some() {
                head_texture = heads.get(row, "alttexture").map(str::trim).filter(|t| !t.is_empty()).map(str::to_ascii_lowercase).filter(|t| dress::exists(res, t, "tga") || dress::exists(res, t, "tpc"));
            }
        }
    }
    let headgear = match head_item {
        Some(item) if head.is_some() && dress::headgear_model_loaded(&c.object.tag, c.stats.appearance_type) => {
            dress::item_model(res, item.base_item, item.model_variation, c.stats.gender).map(|model| Wielded { hook: GOGGLE_HOOK.to_string(), model, scale: 1.0 })
        }
        _ => None,
    };
    Some((model, texture, head, head_texture, headgear))
}

fn lower(s: &Option<String>) -> Option<String> {
    s.as_ref().map(|s| s.to_ascii_lowercase())
}

#[test]
fn the_lift_dresses_the_saves_as_the_transcription_did_but_for_the_alignment() {
    let Some(root) = install() else {
        eprintln!("no install: skipped");
        return;
    };
    let Ok(dirs) = std::fs::read_dir(Path::new(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" })) else {
        eprintln!("no test saves: skipped");
        return;
    };
    let (mut creatures_seen, mut same, mut evil, mut handmaiden, mut env) = (0, 0, 0, 0, 0);
    let mut unexplained = Vec::new();
    for dir in dirs.flatten() {
        let Ok(save) = Save::open(dir.path()) else { continue };
        let Some(module) = save.info.as_ref().map(|i| i.last_module.to_ascii_lowercase()) else { continue };
        let Ok(mut res) = Resources::new(&root, Some(&module), DEFAULT_TEXTURE_PACK) else { continue };
        res.mount_save(&save);
        for c in creatures(&mut res, &save) {
            creatures_seen += 1;
            let resolved: Option<Dress> = dress::dress(&mut res, &c).ok();
            let old = transcribed(&mut res, &c);
            let who = format!("{} {} (appearance {}, GoodEvil {})", dir.file_name().to_string_lossy(), tag(&c), c.stats.appearance_type, c.stats.good_evil);
            if resolved.as_ref().is_some_and(|d| d.env_map.as_ref().is_some_and(|(on, _)| *on)) {
                env += 1;
            }
            match (&resolved, &old) {
                (None, None) => same += 1,
                (Some(d), Some((model, texture, head, head_texture, headgear))) => {
                    let new = (d.model.to_ascii_lowercase(), lower(&d.texture), lower(&d.head), lower(&d.head_texture), d.headgear.clone());
                    let old = (model.to_ascii_lowercase(), lower(texture), lower(head), lower(head_texture), headgear.clone());
                    if new == old {
                        same += 1;
                    } else if d.appearance != c.stats.appearance_type {
                        // SetAppearanceAlignment's server change (the Handmaiden).
                        handmaiden += 1;
                        assert_eq!(tag(&c).to_ascii_lowercase(), "handmaiden", "{who}: the appearance changed for another tag");
                    } else if c.stats.good_evil <= 40 && new.0 == old.0 && new.2 == old.2 && new.4 == old.4 {
                        // The same models, other textures: the alignment's.
                        evil += 1;
                        println!("{who}: body {:?} -> {:?}, head {:?} -> {:?}", old.1, new.1, old.3, new.3);
                    } else if new.0 == old.0 && new.2 == old.2 && new.4 == old.4 && new.3 != old.3 && new.1 == old.1 {
                        // A good alignment's ALTTEXTURE without CreateHead's Exists (SetAppearanceAlignment
                        // replaces the head's texture with the cell as it is).
                        same += 1;
                        println!("{who}: the head texture {:?} -> {:?} (SetAppearanceAlignment's ALTTEXTURE)", old.3, new.3);
                    } else {
                        unexplained.push(format!("{who}: transcribed {old:?}, standalone {new:?}"));
                    }
                }
                _ => unexplained.push(format!("{who}: transcribed {old:?}, standalone {:?}", resolved.map(|d| d.model))),
            }
        }
    }
    println!("{creatures_seen} creatures: {same} dressed alike, {evil} with alignment textures, {handmaiden} Handmaiden changes, {env} with an env map on");
    assert!(unexplained.is_empty(), "{}", unexplained.join("\n"));
    assert!(creatures_seen > 100, "{creatures_seen}");
    // Colonel Tobin (851NIH, GoodEvil 10) is the saves' one dark-side creature with a head of the alignment
    // columns: his head takes heads.2da row 143's HEADTEXVVVE.
    assert_eq!(evil, 1, "the one creature of the saves with alignment textures");
}

const PARTY_SAVE: &str = "__REDEMPTION_TEST_SAVES__/301NAR-party";

/// SetAppearanceAlignment on 301NAR-party's Atton and Mira with their GoodEvil set (in memory): heads.2da's
/// HEADTEXVVVE at 10 and below, HEADTEXVVE to 20, HEADTEXVE to 30, HEADTEXE to 40, nothing above; the body's
/// TEX<letter>EVIL + "01" at 40 and below for the letters the engine asks (A without armour, B, I, L and the
/// "TEXMEVIL" of BodyVariation 14, a column appearance.2da doesn't have: Atton's N armour keeps its texture).
#[test]
fn the_party_on_the_dark_side_takes_the_alignment_textures() {
    let Some(root) = install() else {
        eprintln!("no install: skipped");
        return;
    };
    let Ok(save) = Save::open(PARTY_SAVE) else {
        eprintln!("no {PARTY_SAVE}: skipped");
        return;
    };
    let module = save.info.as_ref().map(|i| i.last_module.to_ascii_lowercase()).unwrap_or_default();
    let mut res = Resources::new(&root, Some(&module), DEFAULT_TEXTURE_PACK).unwrap();
    res.mount_save(&save);
    let party = creatures(&mut res, &save);
    let member = |name: &str| party.iter().find(|c| tag(c) == name).cloned().unwrap_or_else(|| panic!("{name} in {PARTY_SAVE}"));
    let dressed = |res: &mut Resources, c: &Creature, good_evil: u16| {
        let mut c = c.clone();
        c.stats.good_evil = good_evil;
        dress::dress(res, &c).unwrap()
    };
    let atton = member("atton");
    let heads: Vec<Option<String>> = [0, 10, 11, 20, 21, 30, 31, 40, 41, 100].iter().map(|&g| lower(&dressed(&mut res, &atton, g).head_texture)).collect();
    let d2 = Some("p_attnh1d2".to_string());
    let d1 = Some("p_attnh1d1".to_string());
    assert_eq!(heads, [d2.clone(), d2, d1.clone(), d1.clone(), d1.clone(), d1.clone(), d1.clone(), d1, None, None]);
    // His armour is N (BodyVariation 14): "TEXMEVIL" isn't a column, the texture stays TEXN's.
    let evil = dressed(&mut res, &atton, 0);
    assert_eq!((evil.model.as_str(), lower(&evil.texture)), ("pmbnm", Some("pfbn08".to_string())));
    let mira = member("mira");
    let evil = dressed(&mut res, &mira, 5);
    assert_eq!(lower(&evil.head_texture), Some("p_mirahd2".to_string()));
    let good = dressed(&mut res, &mira, 60);
    assert_eq!(lower(&good.head_texture), None, "heads.2da row 117 has no ALTTEXTURE: RestoreTexture");
}

/// Writes a copy of 301NAR-party into $TSL_EVIL_SAVE_OUT with every party member's GoodEvil set to
/// $TSL_EVIL_GOODEVIL (0 without it), for redemption screenshots of the dark-side party (
/// "Dressing creatures"). Does nothing without the variable; never writes into the test saves.
#[test]
fn write_a_dark_side_copy_of_the_party_save() {
    let Some(out) = std::env::var_os("TSL_EVIL_SAVE_OUT").map(PathBuf::from) else { return };
    assert!(!out.starts_with(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }) && !out.starts_with(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }), "never into the test saves");
    let good_evil: u8 = std::env::var("TSL_EVIL_GOODEVIL").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let save = Save::open(PARTY_SAVE).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    for entry in std::fs::read_dir(PARTY_SAVE).unwrap().flatten() {
        if entry.file_name() != "SAVEGAME.sav" {
            std::fs::copy(entry.path(), out.join(entry.file_name())).unwrap();
        }
    }
    let game = save.game.as_ref().unwrap();
    let mut resources = Vec::new();
    for e in &game.archive.entries {
        let mut data = game.archive.read(e).unwrap().to_vec();
        if e.restype == ResType(2027) && e.resref.as_str().to_ascii_lowercase().starts_with("availnpc") {
            let mut gff = tsl_formats::gff::Gff::parse(&data).unwrap();
            gff.root.set("GoodEvil", tsl_formats::gff::Value::Byte(good_evil));
            data = gff.write();
        }
        resources.push((e.resref.clone(), e.restype, data));
    }
    std::fs::write(out.join("SAVEGAME.sav"), tsl_formats::erf::write(b"SAV ", &resources)).unwrap();
    println!("wrote {} with the party at GoodEvil {good_evil}", out.display());
}

