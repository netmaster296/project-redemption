use super::*;
use crate::resources::{MOD, NWM, RIM, RSV, SAV};

const ROOT: &str = r"C:\g\";

fn facts() -> Facts {
    Facts {
        has_module: true,
        created: true,
        included: true,
        game_in_progress: 0,
        aliases: vec![
            ("HD0".into(), ROOT.into()),
            ("MODULES".into(), format!(r"{ROOT}modules\")),
            ("CURRENTGAME".into(), format!(r"{ROOT}currentgame\")),
            ("GAMEINPROGRESS".into(), format!(r"{ROOT}gameinprogress\")),
            ("NWMFILES".into(), format!(r"{ROOT}nwm\")),
        ],
        languages: vec![r"HD0:localized\english".into()],
        resources: vec![("MODULES:".into(), "201tel".into(), RIM)],
        files: vec![(format!(r"{ROOT}modules\201tel.rim"), 1000), (format!(r"{ROOT}gameinprogress\001ebo.sav"), 5000)],
        game_in_progress_files: vec!["001ebo.sav".into()],
        free: Some(1 << 40),
    }
}

fn s(t: &str) -> String {
    t.to_string()
}

#[test]
fn a_rim_module_is_found_in_modules_in_order() {
    let mut h = Script::new(facts());
    let (answer, target) = load_module(&mut h, "201tel", 7);
    assert_eq!(answer, 1);
    // SetEstimatedSaveSize: 001ebo.sav's 5,000 bytes and 2,500,000 for a module that isn't a
    // saved state, * 10 / 9.
    let estimate = (5000u32 + 2_500_000) * 10 / 9;
    assert_eq!(estimate, 2_783_333);
    let want = vec![
        Step::Loading,
        Step::Unload,
        Step::Created(s("CURRENTGAME:"), true),
        Step::Included(s("201tel"), true),
        Step::AddDirectory(s("GAMEINPROGRESS:")),
        Step::GameInProgress(1),
        Step::Exists(s("201tel"), RSV, false),
        Step::Exists(s("201tel"), SAV, false),
        Step::GameInProgress(0),
        Step::RemoveDirectory(s("GAMEINPROGRESS:")),
        Step::AddDirectory(s("NWMFILES:")),
        Step::Exists(s("201tel"), NWM, false),
        Step::RemoveDirectory(s("NWMFILES:")),
        Step::AddDirectory(s("MODULES:")),
        Step::FoldersAdded,
        Step::Exists(s("201tel"), MOD, false),
        Step::Exists(s("201tel"), RIM, true),
        Step::Opened(s(r"HD0:localized\english\modules\201tel"), RIM, false),
        // SetEstimatedSaveSize opens each file of GAMEINPROGRESS:.
        Step::Opened(s("GAMEINPROGRESS:001ebo"), SAV, true),
        Step::Estimated(estimate),
        Step::RemoveDirectory(s("MODULES:")),
        Step::FoldersRemoved,
        Step::Target(s("201tel"), format!(r"{ROOT}modules\201tel.rim"), format!(r"{ROOT}currentgame\201tel.rim"), RIM),
        Step::Started(KIND_FILE),
        Step::BarReset(s("201tel")),
    ];
    assert_eq!(h.steps, want, "\n{}", h.steps.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("\n"));
    assert_eq!(target.found_as, "MODULES:201tel");
}

/// The module's state in GAMEINPROGRESS: (a .sav): taken from there, the load state's kind 3,
/// no other place asked; the estimate without the 2,500,000 a module file adds. The counter
/// already up (a save under way) adds and removes no folder.
#[test]
fn a_saved_state_comes_from_gameinprogress() {
    let mut f = facts();
    f.has_module = false;
    f.resources.push(("GAMEINPROGRESS:".into(), "201tel".into(), SAV));
    f.files.push((format!(r"{ROOT}gameinprogress\201tel.sav"), 7000));
    f.game_in_progress_files.push("201tel.sav".into());
    let mut h = Script::new(f.clone());
    let (answer, target) = load_module(&mut h, "201tel", 7);
    assert_eq!(answer, 1);
    let estimate = (5000u32 + 7000) * 10 / 9;
    let want = vec![
        Step::Loading,
        Step::Created(s("CURRENTGAME:"), true),
        Step::Included(s("201tel"), true),
        Step::AddDirectory(s("GAMEINPROGRESS:")),
        Step::GameInProgress(1),
        Step::Exists(s("201tel"), RSV, false),
        Step::Exists(s("201tel"), SAV, true),
        Step::Opened(s("GAMEINPROGRESS:001ebo"), SAV, true),
        Step::Opened(s("GAMEINPROGRESS:201tel"), SAV, true),
        Step::Estimated(estimate),
        Step::GameInProgress(0),
        Step::RemoveDirectory(s("GAMEINPROGRESS:")),
        Step::Target(s("201tel"), format!(r"{ROOT}gameinprogress\201tel.sav"), format!(r"{ROOT}currentgame\201tel.sav"), SAV),
        Step::Started(KIND_SAVED),
        Step::BarReset(s("201tel")),
    ];
    assert_eq!(h.steps, want);
    assert_eq!(target.found_as, "GAMEINPROGRESS:201tel");
    // The counter at 1 (a save holding GAMEINPROGRESS:): no folder added or removed.
    f.game_in_progress = 1;
    f.resources.retain(|r| r.0 != "GAMEINPROGRESS:");
    f.resources.push(("MODULES:".into(), "201tel".into(), RIM));
    let mut h = Script::new(f);
    load_module(&mut h, "201tel", 7);
    assert_eq!(h.steps[3..6], [Step::GameInProgress(2), Step::Exists(s("201tel"), RSV, false), Step::Exists(s("201tel"), SAV, false)]);
    assert_eq!(h.steps[6], Step::GameInProgress(1));
    assert!(!h.steps.iter().any(|s| matches!(s, Step::AddDirectory(a) if a == "GAMEINPROGRESS:")));
    // modulesave.2da leaving the module out: no GAMEINPROGRESS: at all, CURRENTGAME: there
    // already (CreateDirectory2 fails): cleaned.
    let mut f = facts();
    f.included = false;
    f.created = false;
    let mut h = Script::new(f);
    load_module(&mut h, "201tel", 7);
    assert_eq!(h.steps[..5], [Step::Loading, Step::Unload, Step::Created(s("CURRENTGAME:"), false), Step::Cleaned(s("CURRENTGAME:")), Step::Included(s("201tel"), false)]);
    assert_eq!(h.steps[5], Step::AddDirectory(s("NWMFILES:")));
}

/// MODULES:'s .mod: the language folders last first, the first whose
/// modules\<name> opens taken; .rim isn't asked about once the .mod is found.
#[test]
fn a_mod_module_is_taken_from_the_last_language_folder_holding_it() {
    let mut f = facts();
    f.languages = vec![r"HD0:localized\english".into(), r"FULLPATH:C:\mods\a".into(), r"FULLPATH:C:\mods\b".into()];
    f.aliases.push(("FULLPATH".into(), String::new()));
    f.resources = vec![("MODULES:".into(), "001ebo".into(), MOD)];
    f.game_in_progress_files.clear();
    f.files = vec![(r"C:\mods\a\modules\001ebo.mod".into(), 4000), (format!(r"{ROOT}localized\english\modules\001ebo.mod"), 4000)];
    let mut h = Script::new(f);
    let (answer, target) = load_module(&mut h, "001ebo", 1);
    assert_eq!(answer, 1);
    let after_nwm: Vec<String> = h.steps.iter().skip_while(|t| **t != Step::RemoveDirectory(s("NWMFILES:"))).skip(1).map(|t| t.to_string()).collect();
    assert_eq!(
        after_nwm[..8],
        [
            "AddResourceDirectory(MODULES:)",
            "add_modules_folders",
            "Exists(001ebo, 2011) -> 1",
            r"CExoFile(FULLPATH:C:\mods\b\modules\001ebo, 2011) opened 0",
            r"CExoFile(FULLPATH:C:\mods\a\modules\001ebo, 2011) opened 1",
            "estimate = 3750000",
            "RemoveResourceDirectory(MODULES:)",
            "remove_modules_folders",
        ]
    );
    assert_eq!(target.found_as, r"FULLPATH:C:\mods\a\modules\001ebo");
    assert_eq!(target.source, r"C:\mods\a\modules\001ebo.mod");
    assert_eq!(target.restype, MOD);
}

/// No file anywhere: SaveLoad_Status(player, 1, 3) and 0, the load state untouched. A source
/// bigger than CURRENTGAME:'s free space: (1, 1) and 0; GetFreeDiskSpace answering 0: no check.
/// A name with a folder: Exists asks for the whole name, CURRENTGAME: and the load state get
/// what follows its first '\'.
#[test]
fn failures_and_a_name_with_a_folder() {
    let mut f = facts();
    f.resources.clear();
    let mut h = Script::new(f);
    assert_eq!(load_module(&mut h, "999xyz", 0x1234).0, 0);
    assert_eq!(h.steps.last(), Some(&Step::Status(0x1234, 1, 3)));
    assert!(!h.steps.iter().any(|s| matches!(s, Step::Target(..) | Step::Started(_) | Step::Estimated(_))));
    let mut f = facts();
    f.free = Some(999);
    let mut h = Script::new(f.clone());
    assert_eq!(load_module(&mut h, "201tel", 5).0, 0);
    assert_eq!(h.steps.last(), Some(&Step::Status(5, 1, 1)));
    f.free = Some(1000);
    assert_eq!(load_module(&mut Script::new(f.clone()), "201tel", 5).0, 1, "a source as big as the free space fits");
    f.free = None;
    f.files[0].1 = -1;
    assert_eq!(load_module(&mut Script::new(f), "201tel", 5).0, 1, "no free space read: no check");
    // GetSize's int sign-extended: a negative size is bigger than any free space.
    let mut f = facts();
    f.files[0].1 = -1;
    let mut h = Script::new(f);
    assert_eq!(load_module(&mut h, "201tel", 5).0, 0);
    // A name with a folder.
    let mut f = facts();
    f.resources = vec![("MODULES:".into(), r"sub\201tel".into(), RIM)];
    f.files.push((format!(r"{ROOT}modules\sub\201tel.rim"), 10));
    let mut h = Script::new(f);
    let (answer, target) = load_module(&mut h, r"sub\201tel", 0);
    assert_eq!(answer, 1);
    assert_eq!(target.name, "201tel");
    assert_eq!(target.destination, format!(r"{ROOT}currentgame\201tel.rim"));
    assert_eq!(target.source, format!(r"{ROOT}modules\sub\201tel.rim"));
    assert!(h.steps.contains(&Step::Exists(s(r"sub\201tel"), RIM, true)));
}

/// CExoAliasListInternal::ResolveFileName: no alias (no ':', or one at the start)
/// answers ""; a '\' right after the ':' is skipped; "%s%s.%s" with the type's extension
/// "%s%s" without one (0xffff).
#[test]
fn resolve_file_name_as_the_game() {
    let mut h = Script::new(facts());
    assert_eq!(resolve_file_name(&mut h, "MODULES:201tel", RIM), format!(r"{ROOT}modules\201tel.rim"));
    assert_eq!(resolve_file_name(&mut h, r"MODULES:\201tel", MOD), format!(r"{ROOT}modules\201tel.mod"));
    assert_eq!(resolve_file_name(&mut h, "CURRENTGAME:", NO_TYPE), format!(r"{ROOT}currentgame\"));
    assert_eq!(resolve_file_name(&mut h, "201tel", RIM), "");
    assert_eq!(resolve_file_name(&mut h, ":201tel", RIM), "");
    assert_eq!(resolve_file_name(&mut h, "NOSUCH:x", RIM), "x.rim");
    assert_eq!(resolve_file_name(&mut h, r"HD0:localized\english\modules\x", RSV), format!(r"{ROOT}localized\english\modules\x.rsv"));
}

/// SetEstimatedSaveSize: an empty GAMEINPROGRESS: is 3,750,000 (0x393870) whatever
/// the type; a file that doesn't open counts 2,500,000 (0x2625a0); the sum * 10 wraps at 32
/// bits and divides unsigned; a file whose last three characters are no type opens without an
/// extension.
#[test]
fn estimated_save_size_as_the_game() {
    let mut f = facts();
    f.game_in_progress_files.clear();
    let mut h = Script::new(f);
    set_estimated_save_size(&mut h, MOD);
    assert_eq!(h.steps, [Step::Estimated(0x0039_3870)]);
    let mut f = facts();
    f.game_in_progress_files = vec!["001ebo.sav".into(), "gone.sav".into(), "notes".into()];
    let mut h = Script::new(f);
    set_estimated_save_size(&mut h, SAV);
    let total = 5000u32 + 2_500_000 + 2_500_000;
    assert_eq!(h.steps.last(), Some(&Step::Estimated(total * 10 / 9)));
    assert!(h.steps.contains(&Step::Opened(s("GAMEINPROGRESS:n"), NO_TYPE, false)), "{:?}", h.steps);
    // Wrapping: 500,000,000 bytes * 10 passes 2^32.
    let mut f = facts();
    f.files = vec![(format!(r"{ROOT}gameinprogress\big.sav"), 500_000_000)];
    f.game_in_progress_files = vec!["big.sav".into()];
    let mut h = Script::new(f);
    set_estimated_save_size(&mut h, RSV);
    assert_eq!(h.steps.last(), Some(&Step::Estimated(((500_000_000u64 * 10) % (1 << 32)) as u32 / 9)));
}

/// : CopyFileA, a failure answers 0 after GetLastError; a read-only copy (or a
/// missing one: GetFileAttributesA's 0xffffffff) made FILE_ATTRIBUTE_NORMAL.
#[test]
fn the_copy_as_the_game() {
    #[derive(Default)]
    struct C {
        ok: bool,
        attributes: u32,
        log: Vec<String>,
    }
    impl Copy for C {
        fn copy_file(&mut self, from: &str, to: &str) -> bool {
            self.log.push(format!("copy {from} {to}"));
            self.ok
        }
        fn last_error(&mut self) {
            self.log.push("error".into());
        }
        fn file_attributes(&mut self, path: &str) -> u32 {
            self.log.push(format!("attributes {path}"));
            self.attributes
        }
        fn set_file_attributes(&mut self, path: &str, attributes: u32) {
            self.log.push(format!("set {path} {attributes:#x}"));
        }
    }
    let mut c = C { ok: false, ..C::default() };
    assert_eq!(copy_module_file(&mut c, "a", "b"), 0);
    assert_eq!(c.log, ["copy a b", "error"]);
    let mut c = C { ok: true, attributes: 0x21, ..C::default() };
    assert_eq!(copy_module_file(&mut c, "a", "b"), 1);
    assert_eq!(c.log, ["copy a b", "attributes b", "set b 0x80"]);
    let mut c = C { ok: true, attributes: 0x20, ..C::default() };
    assert_eq!(copy_module_file(&mut c, "a", "b"), 1);
    assert_eq!(c.log, ["copy a b", "attributes b"]);
    let mut c = C { ok: true, attributes: u32::MAX, ..C::default() };
    copy_module_file(&mut c, "a", "b");
    assert_eq!(c.log.last().map(String::as_str), Some("set b 0x80"));
}

/// The replay: the game's resource calls and hooked callees answered in order; a call the Rust
/// doesn't make, or one it makes that the game didn't, is a difference; UnloadModule's and the
/// language folders' own calls aren't LoadModule's (the runtime records the hooked call only).
#[test]
fn the_replay_answers_from_the_games_calls() {
    struct L;
    impl Aliases for L {
        fn alias_path(&mut self, alias: &str) -> String {
            match alias.to_ascii_uppercase().as_str() {
                "MODULES" => r"C:\g\modules\".into(),
                "CURRENTGAME" => r"C:\g\currentgame\".into(),
                "HD0" => r"C:\g\".into(),
                _ => String::new(),
            }
        }
    }
    impl Lookups for L {
        fn create_directory(&mut self, _: &str) -> Option<bool> {
            None
        }
        fn include_module_in_save(&mut self, _: &str) -> bool {
            false
        }
        fn file_opens(&mut self, _: &str) -> bool {
            false
        }
        fn file_size(&mut self, _: &str) -> i32 {
            10
        }
        fn directory_list(&mut self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn free_disk_space(&mut self, _: &str) -> Option<u64> {
            Some(1 << 30)
        }
    }
    let add = |n: &str| Event::Res(Call::Add { name: n.into(), kind: Kind::Directory, class: 0, result: true });
    let remove = |n: &str| Event::Res(Call::Remove { name: n.into(), kind: Kind::Directory, result: true });
    let exists = |t: u16, r: bool| Event::Res(Call::Exists { resref: "201TEL".into(), restype: t, result: r });
    let events = vec![
        Event::Unload,
        add("NWMFILES:"),
        exists(NWM, false),
        remove("NWMFILES:"),
        add("MODULES:"),
        Event::FoldersAdd,
        exists(MOD, false),
        exists(RIM, true),
        remove("MODULES:"),
        Event::FoldersRemove,
    ];
    let mut r = Replay::new(&events, L, vec![r"HD0:localized\english".into()]);
    r.has_module = true;
    let (answer, target) = load_module(&mut r, "201tel", 0);
    assert!(r.created_unknown);
    let (d, steps) = r.finish();
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(answer, 1);
    assert_eq!(target.source, r"C:\g\modules\201tel.rim");
    assert!(steps.contains(&Step::Estimated(0x0039_3870)));
    // The game asked about the .rim first: a difference, and its extra call noted.
    let mut swapped = events.clone();
    swapped.swap(6, 7);
    let mut r = Replay::new(&swapped, L, Vec::new());
    r.has_module = true;
    load_module(&mut r, "201tel", 0);
    let (d, _) = r.finish();
    assert!(!d.is_empty());
    // No UnloadModule in the record while there was a module: a difference.
    let mut r = Replay::new(&events[1..], L, Vec::new());
    r.has_module = true;
    load_module(&mut r, "201tel", 0);
    assert!(!r.finish().0.is_empty());
}

const GAME: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

/// The install's modules: each found with the game's choice. A module with a.mod in Modules\
/// takes it (a.mod before a.rim; no language folder holds one on this install); one with only
/// a.rim takes the.rim; the destination is CURRENTGAME:'s folder with the same extension; the
/// estimate of an empty GAMEINPROGRESS: is 3,750,000. The module's own folder is checked
/// against the file system here, not against the standalone flow.
#[test]
fn every_install_module_is_found_as_game_finds_it() {
    let game = std::path::Path::new(GAME);
    let Ok(entries) = std::fs::read_dir(game.join("modules")) else { return };
    let files: Vec<String> = entries.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let mut modules: Vec<String> = files
        .iter()
        .filter_map(|n| {
            let (stem, ext) = n.rsplit_once('.')?;
            ((ext == "mod" || ext == "rim") && !stem.ends_with("_s") && !stem.ends_with("_dlg") && !stem.ends_with("_loc") && !stem.ends_with("_a") && !stem.ends_with("_adx")).then(|| stem.to_string())
        })
        .collect();
    modules.sort();
    modules.dedup();
    let mut checked = 0;
    for m in &modules {
        let mut resman = tsl_resman::ResMan::new(game);
        let mut h = crate::resman::InstallLoad::new(&mut resman, None);
        let (answer, target) = load_module(&mut h, m, 0);
        assert_eq!(answer, 1, "{m}");
        let ext = if files.contains(&format!("{m}.mod")) { "mod" } else { "rim" };
        let want_type = if ext == "mod" { MOD } else { RIM };
        assert_eq!(target.restype, want_type, "{m}");
        assert_eq!(target.found_as, format!("MODULES:{m}"), "{m}");
        let source = std::path::PathBuf::from(&target.source);
        assert!(source.is_file(), "{m}: {source:?}");
        assert!(target.source.to_ascii_lowercase().ends_with(&format!(r"modules\{m}.{ext}")), "{m}: {}", target.source);
        assert!(target.destination.to_ascii_lowercase().ends_with(&format!(r"currentgame\{m}.{ext}")), "{m}: {}", target.destination);
        assert_eq!(h.estimate, Some(EMPTY_ESTIMATE));
        assert_eq!(h.kind, Some(KIND_FILE));
        // Every folder it added is off again.
        assert!(resman.sources(Kind::Directory).is_empty(), "{m}: {:?}", resman.sources(Kind::Directory).iter().map(|s| &s.name).collect::<Vec<_>>());
        checked += 1;
    }
    eprintln!("{checked} install modules found");
    assert!(checked > 80 || modules.is_empty());
    assert_eq!(load_module(&mut crate::resman::InstallLoad::new(&mut tsl_resman::ResMan::new(game), None), "nosuchmodule", 3).0, 0);
}

/// A test save's module states, extracted from its SAVEGAME.sav into a folder as the game's
/// load does to GAMEINPROGRESS:: a module modulesave.2da includes and the save holds comes from
/// there (a .sav, kind 3); the estimate is the extracted files' sizes as the archive lists them,
/// * 10 / 9.
#[test]
fn a_test_saves_states_come_from_gameinprogress() {
    let game = std::path::Path::new(GAME);
    let saves = std::env::var_os("TSL_TEST_SAVES").map(std::path::PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into());
    let save = saves.join("201TEL").join("SAVEGAME.sav");
    let Ok(bytes) = std::fs::read(&save) else {
        eprintln!("no test save; skipped");
        return;
    };
    let erf = tsl_formats::erf::Erf::parse(bytes).expect("SAVEGAME.sav");
    let dir = std::env::temp_dir().join(format!("tsl-module-gip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sizes = 0u32;
    let mut states = Vec::new();
    for e in &erf.entries {
        let name = e.file_name();
        std::fs::write(dir.join(&name), erf.read(e).unwrap()).unwrap();
        sizes = sizes.wrapping_add(e.size);
        if e.restype.0 == SAV {
            states.push(e.resref.as_str().to_ascii_lowercase());
        }
    }
    assert!(!states.is_empty(), "the save holds module states");
    let mut resman = tsl_resman::ResMan::new(game);
    resman.add("HD0:CHITIN", Kind::KeyFile, 0).unwrap();
    resman.add("OVERRIDE:", Kind::Directory, 0).unwrap();
    let mut checked = 0;
    for m in &states {
        let mut h = crate::resman::InstallLoad::new(&mut resman, Some(dir.clone()));
        if !Load::include_module_in_save(&mut h, m) {
            continue;
        }
        let (answer, target) = load_module(&mut h, m, 0);
        assert_eq!(answer, 1, "{m}");
        assert_eq!((target.restype, target.found_as.as_str()), (SAV, format!("GAMEINPROGRESS:{m}").as_str()), "{m}");
        assert_eq!(std::path::Path::new(&target.source), dir.join(format!("{m}.sav")), "{m}");
        assert_eq!(h.kind, Some(KIND_SAVED));
        assert_eq!(h.estimate, Some(sizes.wrapping_mul(10) / 9), "{m}");
        assert_eq!(h.count, 0);
        checked += 1;
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("{checked} of the save's {} module states loaded from GAMEINPROGRESS:", states.len());
    assert!(checked > 0);
}
