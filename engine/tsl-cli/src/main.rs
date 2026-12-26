//! `redemption-cli`: Project Redemption command-line asset, archive, and save inspector.

mod audio;
mod devroom;
mod k1;
mod k1port;
mod mdl;
mod movie;
mod replay;
mod save;
mod savewrite;
mod verify;
mod wok;

use std::path::{Path, PathBuf};
use std::{env, fs, process};

use tsl_formats::gff::{Gff, Struct, Value};
use tsl_formats::twoda::TwoDA;
use tsl_formats::{Archive, Install, ResType};
use tsl_nwscript::ncs::{Arg, Ncs};
use tsl_nwscript::nss::Definitions;
use tsl_nwscript::verify::check;

const STEAM_APP_MANIFEST: &str = "appmanifest_208580.acf";
const GAME_FOLDER: &str = "Knights of the Old Republic II";

/// Default read-only GOG install subpaths checked across local drives on Windows.
const GOG_SUBPATHS: &[&str] = &[
    r"GOG Games\Star Wars - KotOR2",
    r"Program Files (x86)\GOG Galaxy\Games\Star Wars - KotOR2",
    r"Program Files\GOG Galaxy\Games\Star Wars - KotOR2",
];

const USAGE: &str = "\
usage: redemption-cli [--game DIR] <command>

commands:
  info                        summary of chitin.key, the BIFs and the talk table
  list [EXT]                  resources in the BIFs, optionally only one type (e.g. 2da)
  extract NAME.EXT [DIR]      write a BIF resource to DIR (default: current folder)
  2da FILE|NAME [ROWS]        print a 2DA table, from a file or the BIFs (default: 20 rows)
  gff FILE|NAME.EXT           print a GFF tree, from a file or from the BIFs
  tlk STRREF                  print a talk-table string
  ncs FILE|NAME               disassemble a compiled script, from a file or the BIFs
  replay [LOG]                re-run script runs on the Rust VM
  erf FILE [NAME.EXT DIR]     list an ERF/MOD/SAV/RIM archive, or extract one resource from it
  devroom OUT.mod             build the dev room test module to OUT.mod (outside the game install)
  builtins [LOG]              check engine routines against recorded calls
  verify                      parse every resource in the install and report failures
  save COMMAND SAVE...        read a saved game, or copy one with changes (`redemption-cli save` for more)
  wok NAME[.EXT]|FILE         summary of a walkmesh (.wok, .pwk or .dwk; default .wok)
  wok height MODULE X Y [Z]   area walkmesh height and material under a point (Z: 0)
  wok line MODULE X Y Z X Y Z [RADIUS [HEIGHT]]
                              direct-line and line-of-sight tests between points
  wok check                   build every module's area walkmesh and check the queries on it
  mdl NAME|FILE               summary of a binary model: node tree, meshes, textures, animations
  mdl obj NAME|FILE OUT       export a model's meshes to a Wavefront OBJ file
  mdl check                   parse every model in the install and report node types and oddities
  mdl check-anim FILE [--skeleton REF]
                              validate an animation MDL (names, skin bones, quats, rootdummy, events, loops)
  mdl check-pack MANIFEST [--skeleton REF]
                              validate a redeemed_anim.toml pack (clip packs, 2DA patches, movesets, GLBs)
  mdl ascii FILE              read an ASCII model and summarize it
  mdl ascii write NAME OUT    write a model as ASCII text
  mdl ascii roundtrip [N]     every model through text and back, compared by category
  audio info FILE|NAME        inspect a sound resource and how it decodes; `audio decode FILE|NAME OUT.wav`
  movie list|info|frames|audio...
                              decode .bik movies in pure Rust (`redemption-cli movie` for more)
  view ARGS...                launch the `redemption` renderer with ARGS (`redemption-cli view 203tel`)
  swg [--swg-dir DIR] COMMAND optional read-in-place Star Wars Galaxies .tre/IFF/DDS inspector:
    info                      summary of mounted .tre archives, species, swoops, ships, textures
    list [FILTER [LIMIT]]     list virtual paths matching FILTER
    inspect PATH              print IFF/FORM chunk tree or DDS dimensions of PATH
    extract PATH OUT          extract one resource to OUT (outside the SWG install)
  k1 [--k1 DIR] COMMAND       compare KOTOR I and KOTOR II data formats (--k1 DIR, Steam, GOG, or TSL_K1_DIR):
    routines                  compare NWScript routine and constant tables
    fields EXT                compare GFF fields of one type (are, git, ifo, utc, ...)
    2da [NAME [KEY [COLS]]]   compare 2DA tables
    module NAME               inspect a module's resource dependencies
    modules                   list modules sorted by size
    tlk                       compare talk tables by strref
    model NAME|FILE OUT       rewrite a model (+.mdx) into output folder OUT
    port MODULE OUT [--exit MODULE[:TAG]]
                              rebuild a module under OUT (modules/, override/, streammusic/, streamvoice/, lips/)

The game data folder is discovered read-only from --game DIR, REDEMPTION_GAME_DIR, TSL_GAME_DIR,
Steam libraries, or default GOG install paths.

Copyright (c) 2026 Project Redemption Contributors. Provided AS IS, without warranty.
Licensed under PR-SCL v1.0 or later (including Section 1); see LICENSE for terms and source.";

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut game = discover_install();
    if args.first().map(String::as_str) == Some("--game") {
        if args.len() < 2 {
            eprintln!("error: --game requires a directory path");
            process::exit(1);
        }
        game = Some(PathBuf::from(args.remove(1)));
        args.remove(0);
    }
    if args.is_empty() || matches!(args.first().map(String::as_str), Some("-h" | "--help" | "help")) {
        println!("{USAGE}");
        return;
    }
    if args.first().map(String::as_str) == Some("view") {
        // `redemption` is its own binary (it links wgpu); it lives next to redemption-cli.exe.
        let exe = env::current_exe().ok().and_then(|p| {
            let name = if cfg!(windows) { "redemption.exe" } else { "redemption" };
            p.parent().map(|d| d.join(name))
        });
        let mut command = process::Command::new(exe.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("redemption")));
        if let Some(game) = &game {
            command.arg("--game").arg(game);
        }
        match command.args(&args[1..]).status() {
            Ok(status) => process::exit(status.code().unwrap_or(1)),
            Err(e) => {
                eprintln!("error: can't run redemption ({e}); build it with cargo build --release -p tsl-render");
                process::exit(1);
            }
        }
    }
    if args.first().map(String::as_str) == Some("save") {
        // Saves don't need the install; with one, names stored as strrefs are looked up.
        if let Err(e) = save::run(game.as_deref(), &args[1..]) {
            eprintln!("error: {e}");
            process::exit(1);
        }
        return;
    }
    if args.first().map(String::as_str) == Some("swg") {
        if let Err(e) = run_swg_cli(&args[1..]) {
            eprintln!("error: {e}");
            process::exit(1);
        }
        return;
    }
    if args.first().map(String::as_str) == Some("mdl") {
        match args.get(1).map(String::as_str) {
            Some("check-anim") => {
                if let Err(e) = mdl::run_check_anim(game.as_deref(), &args[2..]) {
                    eprintln!("error: {e}");
                    process::exit(1);
                }
                return;
            }
            Some("check-pack") => {
                if let Err(e) = mdl::run_check_pack(game.as_deref(), &args[2..]) {
                    eprintln!("error: {e}");
                    process::exit(1);
                }
                return;
            }
            _ => {}
        }
    }
    // Standalone file commands can run without a KOTOR II install when operating on local files.
    if game.is_none() {
        match try_run_standalone(&args) {
            Some(Ok(())) => return,
            Some(Err(e)) => {
                eprintln!("error: {e}");
                process::exit(1);
            }
            None => {}
        }
    }
    let Some(game) = game else {
        eprintln!("error: compatible game data not found in Steam or GOG libraries; use --game DIR or set REDEMPTION_GAME_DIR");
        process::exit(1);
    };
    if let Err(e) = run(&game, &args) {
        eprintln!("error: {e}");
        process::exit(1);
    }
}

/// Runs standalone file-inspection commands without requiring a KOTOR II install.
/// Returns `None` if the command needs an install (or its target is not a local file).
fn try_run_standalone(args: &[String]) -> Option<Result<(), Box<dyn std::error::Error>>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("erf") => Some(run_erf(args)),
        Some("gff") if arg(1).is_some_and(|p| Path::new(p).is_file()) => Some((|| {
            let data = fs::read(arg(1).unwrap())?;
            let gff = Gff::parse(&data)?;
            println!("{}", gff.file_type.trim_end());
            print_struct(&gff.root, 1);
            Ok(())
        })()),
        Some("2da") if arg(1).is_some_and(|p| Path::new(p).is_file()) => Some((|| {
            let rows = arg(2).map(str::parse).transpose()?.unwrap_or(20);
            let data = fs::read(arg(1).unwrap())?;
            print_2da(&TwoDA::parse(&data)?, rows);
            Ok(())
        })()),
        Some("mdl") if arg(1) == Some("ascii") && arg(2).is_some_and(|p| Path::new(p).is_file()) => {
            Some(mdl::run_standalone(&args[1..]))
        }
        Some("mdl") if arg(1).is_some_and(|p| Path::new(p).is_file()) => Some(mdl::run_standalone(&args[1..])),
        Some("mdl") if arg(1) == Some("obj") && arg(2).is_some_and(|p| Path::new(p).is_file()) => {
            Some(mdl::run_standalone(&args[1..]))
        }
        Some("audio") if matches!(arg(1), Some("info" | "decode")) && arg(2).is_some_and(|p| Path::new(p).is_file()) => {
            Some(audio::run(Path::new("."), &args[1..]))
        }
        Some("movie")
            if matches!(arg(1), Some("info" | "frames" | "audio")) && arg(2).is_some_and(|p| Path::new(p).is_file()) =>
        {
            Some(movie::run(Path::new("."), &args[1..]))
        }
        _ => None,
    }
}

fn run_erf(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let archive = Archive::open(arg(1).ok_or(USAGE)?)?;
    match arg(2) {
        None => {
            for e in &archive.entries {
                println!("{:<24} {:>9}", e.file_name(), e.size);
            }
        }
        Some(target) => {
            let (name, restype) = split_name(target)?;
            let entry = archive.find(name, restype).ok_or("not in the archive")?;
            let out = Path::new(arg(3).unwrap_or(".")).join(entry.file_name());
            fs::write(&out, archive.read(entry)?)?;
            println!("wrote {}", out.display());
        }
    }
    Ok(())
}

/// Refuses any output path `out` (file or directory, relative or non-existent) that resolves
/// inside any game installation directory in `roots` (strict read-in-place policy).
pub(crate) fn guard_outside_install(out: &Path, roots: &[&Path]) -> Result<(), String> {
    let absolute = if out.is_absolute() {
        out.to_path_buf()
    } else {
        env::current_dir().map_err(|e| e.to_string())?.join(out)
    };
    let mut existing = absolute.as_path();
    let mut tail = Vec::new();
    while !existing.exists() {
        let name = existing
            .file_name()
            .ok_or_else(|| format!("{} has no existing ancestor directory", out.display()))?;
        tail.push(name.to_os_string());
        existing = existing
            .parent()
            .ok_or_else(|| format!("{} has no existing ancestor directory", out.display()))?;
    }
    let mut resolved = fs::canonicalize(existing).map_err(|e| format!("{}: {e}", existing.display()))?;
    for seg in tail.into_iter().rev() {
        if seg == ".." {
            resolved.pop();
        } else if seg != "." {
            resolved.push(seg);
        }
    }
    for root in roots {
        if let Ok(canon_root) = fs::canonicalize(root)
            && resolved.starts_with(&canon_root)
        {
            return Err(format!(
                "{} is inside a game installation directory ({}); output must be outside the game install (read-in-place policy)",
                out.display(),
                canon_root.display()
            ));
        }
    }
    Ok(())
}

fn run_swg_cli(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use tsl_formats::swg_tre::{IffNode, SwgMount};
    let mut i = 0usize;
    let mut explicit: Option<PathBuf> = None;
    if args.get(i).map(String::as_str) == Some("--swg-dir") {
        explicit = args.get(i + 1).map(PathBuf::from);
        i += 2;
    }
    let Some(root) = SwgMount::discover(explicit.as_deref()) else {
        return Err("no local SWG install found; pass --swg-dir DIR or set REDEMPTION_SWG_DIR".into());
    };
    let mount = SwgMount::open(&root)?;
    let cmd = args.get(i).map(String::as_str).unwrap_or("info");
    match cmd {
        "info" => {
            let s = &mount.summary;
            println!("SWG read-in-place mount: {}", s.root.display());
            println!("  archives: {} mounted ({} skipped)", s.mounted_archives, s.skipped_archives);
            println!("  total indexed files: {}", s.total_files);
            println!(
                "  meshes: {} static (.msh), {} skeletal (.mgn) | textures: {} (.dds)",
                s.static_meshes, s.skeletal_meshes, s.textures_dds
            );
            println!(
                "  catalog highlights: {} alien species, {} swoop/speeder, {} starfighter/ship, {} weapon/cantina props",
                s.alien_species_assets, s.swoop_assets, s.starfighter_assets, s.weapon_prop_assets
            );
        }
        "list" => {
            let filter = args.get(i + 1).map(String::as_str).unwrap_or("");
            let limit = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(40usize);
            for p in mount.list_matching(filter, limit) {
                println!("{p}");
            }
        }
        "inspect" => {
            let vpath = args.get(i + 1).ok_or("usage: redemption-cli swg inspect <virtual_path>")?;
            let bytes = mount.read_file(vpath)?.ok_or_else(|| format!("not found in SWG mount: {vpath}"))?;
            println!("{vpath}: {} bytes", bytes.len());
            if bytes.starts_with(b"DDS ") && bytes.len() >= 20 {
                let h = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
                let w = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
                println!("  DDS texture: {w}x{h}");
            } else if let Ok(node) = IffNode::parse(&bytes) {
                print!("{}", node.format_tree(5));
            } else {
                println!("  raw binary payload (magic {:?})", String::from_utf8_lossy(&bytes[..bytes.len().min(8)]));
            }
        }
        "extract" => {
            let vpath = args.get(i + 1).ok_or("usage: redemption-cli swg extract <virtual_path> <out_file>")?;
            let out = args.get(i + 2).ok_or("usage: redemption-cli swg extract <virtual_path> <out_file>")?;
            let bytes = mount.read_file(vpath)?.ok_or_else(|| format!("not found in SWG mount: {vpath}"))?;
            fs::write(out, &bytes)?;
            println!("extracted {vpath} -> {out} ({} bytes)", bytes.len());
        }
        other => return Err(format!("unknown swg subcommand {other}; expected info|list|inspect|extract").into()),
    }
    Ok(())
}

fn has_chitin_key(dir: &Path) -> bool {
    tsl_formats::install::resolve_path_ci(dir, "chitin.key").is_file()
}

/// Discovers a read-only compatible game data folder from env vars, saved user folder, exe/cwd,
/// Steam libraries, or multi-drive GOG/Retail paths (data files only).
fn discover_install() -> Option<PathBuf> {
    for var in ["REDEMPTION_GAME_DIR", "TSL_GAME_DIR"] {
        if let Some(dir) = env::var_os(var)
            && !dir.is_empty()
        {
            return Some(PathBuf::from(dir));
        }
    }
    #[cfg(windows)]
    if let Ok(local) = env::var("LOCALAPPDATA")
        && let Ok(text) = fs::read_to_string(PathBuf::from(local).join("ProjectRedemption").join("game_dir.txt"))
    {
        let p = PathBuf::from(text.trim());
        if !text.trim().is_empty() && has_chitin_key(&p) {
            return Some(p);
        }
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
        && has_chitin_key(dir)
    {
        return Some(dir.to_path_buf());
    }
    if let Ok(cwd) = env::current_dir()
        && has_chitin_key(&cwd)
    {
        return Some(cwd);
    }
    steam_install().or_else(gog_install)
}

/// Discovers a read-only compatible game data folder in default GOG locations (checks `chitin.key` only).
fn gog_install() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        for drive in ['C', 'D', 'E', 'F', 'G'] {
            for sub in GOG_SUBPATHS {
                let dir = PathBuf::from(format!("{drive}:\\{sub}"));
                if has_chitin_key(&dir) {
                    return Some(dir);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = GOG_SUBPATHS;
        None
    }
}

/// Candidate `libraryfolders.vdf` paths across Windows drives and standard Linux/macOS Steam roots.
fn steam_library_vdf_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for drive in ['C', 'D', 'E', 'F', 'G'] {
            out.push(PathBuf::from(format!(r"{drive}:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf")));
            out.push(PathBuf::from(format!(r"{drive}:\Program Files\Steam\steamapps\libraryfolders.vdf")));
            out.push(PathBuf::from(format!(r"{drive}:\Steam\steamapps\libraryfolders.vdf")));
            out.push(PathBuf::from(format!(r"{drive}:\SteamLibrary\steamapps\libraryfolders.vdf")));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = env::var_os("HOME") {
            let home = PathBuf::from(home);
            out.push(home.join(".steam/steam/steamapps/libraryfolders.vdf"));
            out.push(home.join(".local/share/Steam/steamapps/libraryfolders.vdf"));
            out.push(home.join("Library/Application Support/Steam/steamapps/libraryfolders.vdf"));
        }
    }
    out
}

/// The game folder in whichever Steam library has compatible data installed (checks `chitin.key` only).
fn steam_install() -> Option<PathBuf> {
    steam_app_folder(STEAM_APP_MANIFEST, GAME_FOLDER).filter(|dir| has_chitin_key(dir))
}

/// `folder` in the Steam library that has the app manifest `manifest`.
pub(crate) fn steam_app_folder(manifest: &str, folder: &str) -> Option<PathBuf> {
    for vdf in steam_library_vdf_paths() {
        let Ok(libraries) = fs::read_to_string(&vdf) else { continue };
        let found = libraries
            .lines()
            .filter_map(|line| line.trim().strip_prefix("\"path\""))
            .map(|value| PathBuf::from(value.trim().trim_matches('"').replace(r"\\", r"\")))
            .find(|library| library.join("steamapps").join(manifest).is_file())
            .map(|library| library.join("steamapps").join("common").join(folder));
        if found.is_some() {
            return found;
        }
    }
    None
}

fn run(game: &Path, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("info") => info(&Install::open(game)?),
        Some("audio") => audio::run(game, &args[1..]),
        Some("movie") => movie::run(game, &args[1..]),
        Some("list") => list(&Install::open(game)?, arg(1)),
        Some("extract") => {
            let (name, restype) = split_name(arg(1).ok_or(USAGE)?)?;
            let data = Install::open(game)?.bif_resource(name, restype)?.ok_or("not found in the BIFs")?;
            let out = Path::new(arg(2).unwrap_or(".")).join(format!("{name}.{restype}"));
            fs::write(&out, &data)?;
            println!("wrote {} ({} bytes)", out.display(), data.len());
            Ok(())
        }
        Some("2da") => {
            let name = arg(1).ok_or(USAGE)?;
            let rows = arg(2).map(str::parse).transpose()?.unwrap_or(20);
            let data = if Path::new(name).is_file() {
                fs::read(name)?
            } else {
                Install::open(game)?
                    .bif_resource(name, ResType::from_extension("2da").unwrap())?
                    .ok_or("not found in the BIFs")?
            };
            print_2da(&TwoDA::parse(&data)?, rows);
            Ok(())
        }
        Some("gff") => {
            let target = arg(1).ok_or(USAGE)?;
            let data = if Path::new(target).is_file() {
                fs::read(target)?
            } else {
                let (name, restype) = split_name(target)?;
                Install::open(game)?.bif_resource(name, restype)?.ok_or("not found in the BIFs")?
            };
            let gff = Gff::parse(&data)?;
            println!("{}", gff.file_type.trim_end());
            print_struct(&gff.root, 1);
            Ok(())
        }
        Some("tlk") => {
            let strref: u32 = arg(1).ok_or(USAGE)?.parse()?;
            let tlk = Install::open(game)?.talk_table()?;
            let entry = tlk.entry(strref).ok_or("strref out of range")?;
            println!("{}", tlk.text(strref).unwrap_or_default());
            if !entry.sound.as_str().is_empty() {
                println!("[sound: {}, {:.2}s]", entry.sound, entry.sound_length);
            }
            Ok(())
        }
        Some("ncs") => {
            let target = arg(1).ok_or(USAGE)?;
            let install = Install::open(game)?;
            let data = if Path::new(target).is_file() {
                fs::read(target)?
            } else {
                let name = target.strip_suffix(".ncs").unwrap_or(target);
                install.bif_resource(name, ResType::from_extension("ncs").unwrap())?.ok_or("not found in the BIFs")?
            };
            let nss = install.bif_resource("nwscript", ResType::from_extension("nss").unwrap())?.ok_or("no nwscript.nss")?;
            let defs = Definitions::parse(&String::from_utf8_lossy(&nss))?;
            let ncs = Ncs::decode(&data)?;
            for ins in &ncs.instructions {
                match ins.arg {
                    Arg::Action { routine, .. } => {
                        let name = defs.functions.get(routine as usize).map_or("?", |f| f.name.as_str());
                        println!("{ins}  {name}");
                    }
                    _ => println!("{ins}"),
                }
            }
            for problem in check(&ncs, &defs) {
                println!("PROBLEM {problem}");
            }
            Ok(())
        }
        Some("replay") => {
            let log = match arg(1) {
                Some(path) => PathBuf::from(path),
                None => replay::newest_log().ok_or("no scriptlogs/session-*.log next to redemption-cli")?,
            };
            let install = Install::open(game)?;
            let nss = install.bif_resource("nwscript", ResType::from_extension("nss").unwrap())?.ok_or("no nwscript.nss")?;
            replay::run(&log, &Definitions::parse(&String::from_utf8_lossy(&nss))?)
        }
        Some("builtins") => {
            let logs = match arg(1) {
                Some(path) => vec![PathBuf::from(path)],
                None => replay::all_logs(),
            };
            let install = Install::open(game)?;
            let nss = install.bif_resource("nwscript", ResType::from_extension("nss").unwrap())?.ok_or("no nwscript.nss")?;
            replay::check_builtins(&logs, &Definitions::parse(&String::from_utf8_lossy(&nss))?)
        }
        Some("erf") => run_erf(args),
        Some("verify") => verify::run(&Install::open(game)?),
        Some("wok") => wok::run(&Install::open(game)?, &args[1..]),
        Some("mdl") => mdl::run(&Install::open(game)?, &args[1..]),
        Some("k1") => k1::run(game, &args[1..]),
        Some("devroom") => {
            let install = Install::open(game)?;
            let out = PathBuf::from(arg(1).ok_or("usage: redemption-cli devroom OUT.mod (must be outside the game install)")?);
            guard_outside_install(&out, &[&install.root])?;
            let (count, bytes) = devroom::build(&install, &out)?;
            println!("wrote {} ({count} resources, {bytes} bytes)", out.display());
            Ok(())
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn split_name(file_name: &str) -> Result<(&str, ResType), String> {
    let (name, ext) = file_name.rsplit_once('.').ok_or("expected NAME.EXT")?;
    let restype = ResType::from_extension(ext).ok_or_else(|| format!("unknown resource type .{ext}"))?;
    Ok((name, restype))
}

fn info(install: &Install) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", install.root.display());
    println!("chitin.key: {} BIFs, {} resources", install.key.bifs.len(), install.key.entries.len());
    for bif in &install.bifs {
        println!("  {:<24} {:>6} resources", file_name(bif), bif.entries.len());
    }
    let tlk = install.talk_table()?;
    println!("dialog.tlk: {} strings (language {})", tlk.len(), tlk.language);
    println!("archives outside chitin.key: {}", install.archive_paths()?.len());
    println!("override: {} files", install.override_paths()?.len());
    Ok(())
}

fn list(install: &Install, ext: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let only = ext.map(|e| ResType::from_extension(e).ok_or(format!("unknown type .{e}"))).transpose()?;
    for bif in &install.bifs {
        for e in bif.entries.iter().filter(|e| only.is_none_or(|t| e.restype == t)) {
            println!("{:<24} {:>9}  {}", e.file_name(), e.size, file_name(bif));
        }
    }
    Ok(())
}

fn file_name(archive: &Archive) -> String {
    archive.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn print_2da(table: &TwoDA, rows: usize) {
    let shown = rows.min(table.rows());
    let width = |col: usize| {
        (0..shown).map(|r| table.cell(r, col).len()).chain([table.columns[col].len(), 4]).max().unwrap_or(4).min(24)
    };
    let widths: Vec<usize> = (0..table.columns.len()).map(width).collect();
    let label_width = table.row_labels.iter().take(shown).map(String::len).max().unwrap_or(0);
    print!("{:label_width$}", "");
    for (col, name) in table.columns.iter().enumerate() {
        print!("  {:w$}", name, w = widths[col]);
    }
    println!();
    for row in 0..shown {
        print!("{:label_width$}", table.row_labels[row]);
        for (col, w) in widths.iter().enumerate() {
            let cell = table.cell(row, col);
            print!("  {:w$}", if cell.is_empty() { "****" } else { cell }, w = *w);
        }
        println!();
    }
    if shown < table.rows() {
        println!("... {} of {} rows", shown, table.rows());
    }
}

fn print_struct(s: &Struct, indent: usize) {
    let pad = "  ".repeat(indent);
    for field in &s.fields {
        match &field.value {
            Value::Struct(child) => {
                println!("{pad}{} {{struct {}}}", field.label, child.id);
                print_struct(child, indent + 1);
            }
            Value::List(items) => {
                println!("{pad}{} [{} items]", field.label, items.len());
                for (i, item) in items.iter().enumerate() {
                    println!("{pad}  [{i}] {{struct {}}}", item.id);
                    print_struct(item, indent + 2);
                }
            }
            Value::LocString(s) => {
                let strref = s.strref.map(|r| format!("strref {r}")).unwrap_or_else(|| "no strref".into());
                println!("{pad}{} = {strref} {:?}", field.label, s.strings);
            }
            Value::Void(bytes) => println!("{pad}{} = <{} bytes>", field.label, bytes.len()),
            other => println!("{pad}{} = {}", field.label, scalar(other)),
        }
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Byte(v) => v.to_string(),
        Value::Char(v) => v.to_string(),
        Value::Word(v) => v.to_string(),
        Value::Short(v) => v.to_string(),
        Value::Dword(v) => v.to_string(),
        Value::Int(v) => v.to_string(),
        Value::Dword64(v) => v.to_string(),
        Value::Int64(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Double(v) => v.to_string(),
        Value::String(v) => format!("{v:?}"),
        Value::ResRef(v) => format!("resref {v}"),
        Value::Orientation(q) => format!("{q:?}"),
        Value::Vector(v) => format!("{v:?}"),
        Value::StrRef(v) => format!("strref {v}"),
        Value::LocString(_) | Value::Void(_) | Value::Struct(_) | Value::List(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_outside_install_blocks_nested_nonexistent_and_allows_sibling() {
        let base = env::temp_dir().join(format!("pr_cli_guard_test_{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        let game = base.join("kotor2");
        let outside = base.join("out");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&outside).unwrap();

        // Direct file inside game dir (non-existent).
        assert!(guard_outside_install(&game.join("devroom.mod"), &[&game]).is_err());
        // Non-existent nested subdir inside game dir (previously bypassed naive parent().canonicalize()).
        assert!(guard_outside_install(&game.join("new_sub").join("deep").join("devroom.mod"), &[&game]).is_err());
        // Traversal via `..` back into game dir.
        assert!(guard_outside_install(&outside.join("..").join("kotor2").join("new").join("devroom.mod"), &[&game]).is_err());
        // Outside path is allowed.
        assert!(guard_outside_install(&outside.join("devroom.mod"), &[&game]).is_ok());

        let _ = fs::remove_dir_all(&base);
    }
}
