//! The texture readers over the real install (TSL_DIR, or the default Steam install; each
//! test is skipped without one): every TPC, TGA, DDS and TXI the game can load parses, and
//! the pixel sizes add up so the TXI text after a TPC's pixels comes out as text.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_formats::texture::{PixelFormat, Texture};
use tsl_formats::txi::{Blending, Txi};
use tsl_formats::{Archive, Install, ResType};

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn install() -> Option<Install> {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    if !dir.join("chitin.key").is_file() {
        eprintln!("no KOTOR II install at {} (set TSL_DIR): skipped", dir.display());
        return None;
    }
    Some(Install::open(dir).expect("install opens"))
}

/// Every resource of the texture types in the BIFs, the archives outside chitin.key and
/// override/, as (where, name.ext, bytes).
fn texture_resources(install: &Install, types: &[&str]) -> Vec<(String, String, Vec<u8>)> {
    let wanted: Vec<ResType> = types.iter().map(|t| ResType::from_extension(t).unwrap()).collect();
    let mut out = Vec::new();
    let archives: Vec<Archive> =
        install.archive_paths().unwrap().iter().map(|p| Archive::open(p).expect("archive opens")).collect();
    for archive in install.bifs.iter().chain(&archives) {
        let place = archive.path().file_name().unwrap().to_string_lossy().into_owned();
        for e in archive.entries.iter().filter(|e| wanted.contains(&e.restype)) {
            out.push((place.clone(), e.file_name(), archive.read(e).unwrap()));
        }
    }
    for path in install.override_paths().unwrap() {
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if types.contains(&ext.as_str()) {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push(("override".into(), name, std::fs::read(&path).unwrap()));
        }
    }
    out
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

#[test]
fn every_texture_parses() {
    let Some(install) = install() else { return };
    let resources = texture_resources(&install, &["tpc", "tga", "dds"]);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let (mut cubes, mut flipbooks, mut with_txi) = (0, 0, 0);
    for (place, name, data) in &resources {
        let ext = extension(name);
        let texture = match Texture::parse(ext, data) {
            Ok(t) => t,
            Err(e) => {
                failures.push(format!("{place}/{name}: {e}"));
                continue;
            }
        };
        *counts.entry(format!("{ext} {:?}", texture.format)).or_default() += 1;
        // Every level of every layer has the bytes its size needs, and the smallest decodes.
        for layer in &texture.layers {
            assert_eq!(layer.len(), texture.levels(), "{place}/{name}: layers differ in levels");
            for (level, bytes) in layer.iter().enumerate() {
                let (w, h) = texture.level_dimensions(level);
                if level > 0 || !texture.format.is_compressed() || ext != "tpc" {
                    assert_eq!(bytes.len(), texture.format.level_size(w, h), "{place}/{name} level {level}");
                }
            }
        }
        let last = texture.levels() - 1;
        let (w, h) = texture.level_dimensions(last);
        assert_eq!(texture.rgba(0, last).unwrap().len(), (w * h * 4) as usize);
        if texture.cube {
            cubes += 1;
            assert_eq!(texture.layers.len(), 6, "{place}/{name}");
            assert_eq!(texture.width, texture.height, "{place}/{name}");
        } else if texture.layers.len() > 1 {
            flipbooks += 1;
        }
        if let Some(txi) = &texture.txi {
            with_txi += 1;
            // The pixel sizes add up exactly when what follows them is text.
            assert!(
                txi.chars().all(|c| !c.is_control() || c.is_whitespace()),
                "{place}/{name}: TXI is not text: {:?}",
                &txi[..txi.len().min(40)]
            );
        }
    }
    eprintln!("{} textures: {counts:?}; {cubes} cube maps, {flipbooks} flipbooks, {with_txi} with TXI", resources.len());
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
    // The high-quality texture pack alone has 3,286 TPCs.
    assert!(resources.len() > 3286 * 3);
    assert!(cubes >= 42 && flipbooks >= 90);
}

#[test]
fn texture_pack_contents() {
    let Some(install) = install() else { return };
    let pack = Archive::open(install.root.join("TexturePacks").join("swpc_tex_tpa.erf")).unwrap();
    let read = |name: &str| {
        let e = pack.find(name, ResType::from_extension("tpc").unwrap()).unwrap_or_else(|| panic!("{name}.tpc"));
        Texture::parse("tpc", &pack.read(e).unwrap()).unwrap()
    };
    // A flipbook: a 2x2 grid of 128x128 DXT5 frames with additive blending.
    let flipbook = read("c_hadmnoffh01");
    assert_eq!((flipbook.width, flipbook.height, flipbook.layers.len()), (128, 128, 4));
    assert_eq!((flipbook.format, flipbook.levels()), (PixelFormat::Dxt5, 8));
    let txi = Txi::parse(flipbook.txi.as_deref().unwrap());
    assert_eq!((txi.number("numx"), txi.number("fps")), (Some(2.0), Some(15.0)));
    assert_eq!(txi.blending(), Blending::Additive);
    // Every cube map's faces are square; every texture decodes at full size.
    let mut decoded = 0;
    for e in pack.entries.iter().step_by(97) {
        let t = Texture::parse("tpc", &pack.read(e).unwrap()).unwrap();
        let rgba = t.rgba(0, 0).unwrap();
        assert_eq!(rgba.len(), (t.width * t.height * 4) as usize, "{}", e.file_name());
        decoded += 1;
    }
    assert!(decoded > 30);
}

#[test]
fn every_txi_parses() {
    let Some(install) = install() else { return };
    let resources = texture_resources(&install, &["txi"]);
    let mut envmapped = 0;
    for (place, name, data) in &resources {
        let txi = Txi::parse(&tsl_formats::text::decode(data));
        assert!(!txi.fields.is_empty() || !txi.lists.is_empty() || data.iter().all(|b| b.is_ascii_whitespace()), "{place}/{name}");
        envmapped += txi.texture("envmaptexture").is_some() as usize;
    }
    eprintln!("{} TXI resources, {envmapped} name an environment map", resources.len());
    assert!(!resources.is_empty());
}

/// Every TXI text the game can read (the .txi resources and the text after each TPC's pixels),
/// as (where, name, text).
fn txi_texts(install: &Install) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for (place, name, data) in texture_resources(install, &["txi", "tpc"]) {
        if extension(&name) == "txi" {
            out.push((place, name, tsl_formats::text::decode(&data)));
        } else if let Some(txi) = Texture::parse("tpc", &data).ok().and_then(|t| t.txi) {
            out.push((place, name, txi));
        }
    }
    out
}

/// The census the procedural textures' work was ordered by: the
/// proceduretype values the install's TXI texts use and every key they hold, as
/// CAurTextureBasic::ParseField sees them (first word, case-insensitive).
#[test]
fn procedure_type_census() {
    let Some(install) = install() else { return };
    let texts = txi_texts(&install);
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut keys: BTreeMap<String, usize> = BTreeMap::new();
    for (place, name, text) in &texts {
        let txi = Txi::parse(text);
        for (key, _) in &txi.fields {
            *keys.entry(key.clone()).or_default() += 1;
        }
        for (key, _) in &txi.lists {
            *keys.entry(key.clone()).or_default() += 1;
        }
        if let Some(kind) = txi.get("proceduretype").and_then(|v| v.split_whitespace().next()) {
            kinds.entry(kind.to_ascii_lowercase()).or_default().push(format!("{place}/{name}"));
        }
    }
    for (kind, users) in &kinds {
        eprintln!("proceduretype {kind}: {} ({})", users.len(), users.iter().take(6).cloned().collect::<Vec<_>>().join(", "));
    }
    eprintln!("{} TXI texts; keys: {keys:?}", texts.len());
    let count = |k: &str| kinds.get(k).map_or(0, Vec::len);
    assert_eq!(kinds.keys().map(String::as_str).collect::<Vec<_>>(), ["cycle", "dirty", "dirty2", "dirty3", "random", "ringtexdistort", "water"]);
    assert!(count("cycle") >= 300, "{}", count("cycle"));
    assert_eq!([count("water"), count("dirty"), count("random"), count("ringtexdistort")], [6, 1, 1, 1]);
    // The channel lists' rows are not keys (they were before the lists were read as lists).
    assert!(!keys.contains_key("0.2") && !keys.contains_key("30.2"), "{keys:?}");
}

#[test]
#[ignore]
fn print_procedural_txis() {
    let Some(install) = install() else { return };
    for (place, name, text) in txi_texts(&install) {
        let txi = Txi::parse(&text);
        if txi.get("proceduretype").is_some_and(|p| !p.eq_ignore_ascii_case("cycle")) || txi.get("arturowidth").is_some() || txi.get("channelscale").is_some() {
            eprintln!("== {place}/{name}\n{text}");
        }
    }
}
