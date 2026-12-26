//! `tsl devroom`: builds the dev room, a test module made from the Mandalorian Cache on Dxun
//! (404DXN: one room, ~20 x 21 m) under a module name of its own. Its story content is left
//! out (the cache's droids, its triggers, including the exit to the rest of Dxun, and its
//! module scripts); what it adds are two groups of fighters on factions that are hostile to
//! each other but neutral to the player, so they fight on sight while the player watches.
//!
//! The module is built from the game's own files (read in place) and written outside the install.

use std::error::Error;
use std::path::Path;

use tsl_formats::gff::{Gff, LocString, Struct, Value};
use tsl_formats::{Archive, Install, ResRef, ResType, erf};

pub const MODULE: &str = "devroom";
const BASE_MODULE: &str = "404DXN";
const BASE_AREA: &str = "400dxn";

/// STANDARD_FACTION_PREDATOR and _PREY: each other's enemies, neutral to everyone else.
const PREDATOR: u16 = 11;
const PREY: u16 = 12;

struct Fighter {
    /// Its own template, a copy of `source` (a global one) on `faction`.
    name: &'static str,
    source: &'static str,
    faction: u16,
    at: [f32; 3],
    facing: [f32; 2],
}

const fn fighter(name: &'static str, source: &'static str, faction: u16, at: [f32; 3], facing: [f32; 2]) -> Fighter {
    Fighter { name, source, faction, at, facing }
}

/// Ranged, melee, Force and droid fighters on each side, in the cache's two rows.
const FIGHTERS: [Fighter; 8] = [
    fighter("dev_a_trooper1", "g_sithtroop01", PREDATOR, [-3.30, -7.87, -0.18], [0.0, 1.0]),
    fighter("dev_a_trooper2", "g_sithtroop02", PREDATOR, [0.32, -7.80, -0.18], [0.0, 1.0]),
    fighter("dev_a_darkjedi", "g_darkjedi01", PREDATOR, [3.05, -7.75, -0.18], [0.0, 1.0]),
    fighter("dev_a_thug", "g_thug01", PREDATOR, [5.44, -6.99, -0.18], [0.0, 1.0]),
    fighter("dev_b_mando1", "g_mandalor01", PREY, [-2.91, 7.87, -0.18], [0.0, -1.0]),
    fighter("dev_b_mando2", "g_mandalor02", PREY, [-1.55, 8.01, -0.18], [0.0, -1.0]),
    fighter("dev_b_wardroid", "g_wardroid01", PREY, [1.65, 7.94, -0.18], [0.0, -1.0]),
    fighter("dev_b_soldier", "n_repsold", PREY, [5.86, 8.08, -0.18], [0.0, -1.0]),
];

fn rt(ext: &str) -> ResType {
    ResType::from_extension(ext).unwrap_or_else(|| panic!("unknown resource type {ext}"))
}

fn named(text: &str) -> Value {
    Value::LocString(LocString { strref: None, strings: vec![(0, text.to_string())] })
}

fn root_list<'a>(gff: &'a mut Gff, label: &str) -> Result<&'a mut Vec<Struct>, Box<dyn Error>> {
    match gff.root.get_mut(label) {
        Some(Value::List(list)) => Ok(list),
        _ => Err(format!("{}: no {label} list", gff.file_type).into()),
    }
}

/// Builds the module; returns (resources, bytes).
pub fn build(install: &Install, out: &Path) -> Result<(usize, usize), Box<dyn Error>> {
    let base = Archive::open(tsl_formats::install::resolve_path_ci(
        &install.root,
        &format!("modules/{BASE_MODULE}.rim"),
    ))?;
    let base_s = Archive::open(tsl_formats::install::resolve_path_ci(
        &install.root,
        &format!("modules/{BASE_MODULE}_s.rim"),
    ))?;
    let read = |a: &Archive, name: &str, ext: &str| -> Result<Vec<u8>, Box<dyn Error>> {
        let entry = a.find(name, rt(ext)).ok_or_else(|| format!("{}: no {name}.{ext}", a.path().display()))?;
        Ok(a.read(entry)?)
    };
    let mut resources: Vec<(ResRef, ResType, Vec<u8>)> = Vec::new();

    // module.ifo: our name and tag, our area, no module scripts.
    let mut ifo = Gff::parse(&read(&base, "module", "ifo")?)?;
    ifo.root.set("Mod_Tag", Value::String(MODULE.to_uppercase()));
    ifo.root.set("Mod_Name", named("Dev Room"));
    ifo.root.set("Mod_Entry_Area", Value::ResRef(ResRef::new(MODULE)));
    for area in root_list(&mut ifo, "Mod_Area_list")? {
        area.set("Area_Name", Value::ResRef(ResRef::new(MODULE)));
    }
    for field in ifo.root.fields.iter_mut().filter(|f| f.label.starts_with("Mod_On")) {
        field.value = Value::ResRef(ResRef::new(""));
    }
    resources.push((ResRef::new("module"), rt("ifo"), ifo.write()));

    // The area: the cache's, renamed.
    let mut are = Gff::parse(&read(&base, BASE_AREA, "are")?)?;
    are.root.set("Tag", Value::String(MODULE.to_uppercase()));
    are.root.set("Name", named("Dev Room"));
    resources.push((ResRef::new(MODULE), rt("are"), are.write()));

    // What's in it: the cache's doors, placeables, sounds and waypoints; our fighters instead
    // of its droids; none of its triggers.
    let mut git = Gff::parse(&read(&base, BASE_AREA, "git")?)?;
    *root_list(&mut git, "TriggerList")? = Vec::new();
    let creatures = root_list(&mut git, "Creature List")?;
    let template = creatures.first().map(|c| c.id).unwrap_or(4);
    *creatures = FIGHTERS
        .iter()
        .map(|Fighter { name, at: [x, y, z], facing: [dx, dy], .. }| {
            let mut s = Struct { id: template, fields: Vec::new() };
            s.set("XPosition", Value::Float(*x));
            s.set("YPosition", Value::Float(*y));
            s.set("ZPosition", Value::Float(*z));
            s.set("XOrientation", Value::Float(*dx));
            s.set("YOrientation", Value::Float(*dy));
            s.set("TemplateResRef", Value::ResRef(ResRef::new(name)));
            s
        })
        .collect();
    resources.push((ResRef::new(MODULE), rt("git"), git.write()));

    // The fighters: copies of global templates on our factions, with the standard spawn script.
    for Fighter { name, source, faction, .. } in FIGHTERS {
        let bytes = install.bif_resource(source, rt("utc"))?.ok_or_else(|| format!("no {source}.utc"))?;
        let mut utc = Gff::parse(&bytes)?;
        utc.root.set("Tag", Value::String(name.to_string()));
        utc.root.set("TemplateResRef", Value::ResRef(ResRef::new(name)));
        utc.root.set("FactionID", Value::Word(faction));
        utc.root.set("ScriptSpawn", Value::ResRef(ResRef::new("k_def_spawn01")));
        utc.root.set("Plot", Value::Byte(0));
        resources.push((ResRef::new(name), rt("utc"), utc.write()));
    }

    // Layout, visibility and pathfinding under the area's new name.
    for ext in ["lyt", "vis"] {
        let bytes = install.bif_resource(BASE_AREA, rt(ext))?.ok_or_else(|| format!("no {BASE_AREA}.{ext}"))?;
        resources.push((ResRef::new(MODULE), rt(ext), bytes));
    }
    resources.push((ResRef::new(MODULE), rt("pth"), read(&base_s, BASE_AREA, "pth")?));

    // The cache's own templates and scripts, which its doors and placeables use.
    for entry in &base_s.entries {
        if entry.restype == rt("pth") || entry.restype == rt("utc") || entry.restype == rt("utt") {
            continue;
        }
        resources.push((entry.resref.clone(), entry.restype, base_s.read(entry)?));
    }

    let bytes = erf::write(b"MOD ", &resources);
    std::fs::write(out, &bytes)?;
    Ok((resources.len(), bytes.len()))
}
