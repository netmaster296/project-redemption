//! `tsl k1`: KOTOR I's data next to KOTOR II's, toward playing KOTOR I areas in KOTOR II
//! : what differs between the games' script routines and constants, GFF
//! fields and 2DA rows, what a KOTOR I module is made of and how much of it KOTOR II lacks
//! and KOTOR I models rebuilt in KOTOR II's layout.
//!
//! KOTOR I is found in the Steam libraries (app 32370) unless `--k1 DIR` (right after `k1`)
//! or TSL_K1_DIR names it; KOTOR II is the install every other command uses.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use tsl_formats::gff::{Gff, Struct, Value};
use tsl_formats::lyt::Layout;
use tsl_formats::mdl::{Game, Model};
use tsl_formats::twoda::TwoDA;
use tsl_formats::{Archive, Install, ResType};
use tsl_nwscript::Type;
use tsl_nwscript::ncs::{Arg, Ncs};
use tsl_nwscript::nss::{Definitions, Function};
use tsl_resman::{Kind, ResMan};

type CliResult<T = ()> = Result<T, Box<dyn Error>>;

pub(crate) const APP_MANIFEST: &str = "appmanifest_32370.acf";
pub(crate) const GAME_FOLDER: &str = "swkotor";
const MAX_EXAMPLES: usize = 12;

pub fn run(k2_root: &Path, args: &[String]) -> CliResult {
    let mut args = args.to_vec();
    let mut k1_root = env::var_os("TSL_K1_DIR").map(PathBuf::from);
    if args.first().map(String::as_str) == Some("--k1") && args.len() >= 2 {
        k1_root = Some(PathBuf::from(args.remove(1)));
        args.remove(0);
    }
    let has_key = |d: &Path| tsl_formats::install::resolve_path_ci(d, "chitin.key").is_file();
    let k1_root = k1_root
        .or_else(|| crate::steam_app_folder(APP_MANIFEST, GAME_FOLDER).filter(|d| has_key(d)))
        .or_else(|| {
            #[cfg(windows)]
            {
                for drive in ['C', 'D', 'E', 'F', 'G'] {
                    for sub in [
                        r"GOG Games\Star Wars - KotOR",
                        r"Program Files (x86)\GOG Galaxy\Games\Star Wars - KotOR",
                        r"Program Files\GOG Galaxy\Games\Star Wars - KotOR",
                    ] {
                        let dir = PathBuf::from(format!("{drive}:\\{sub}"));
                        if has_key(&dir) {
                            return Some(dir);
                        }
                    }
                }
            }
            None
        })
        .ok_or("KOTOR I data not found in Steam or GOG libraries; use redemption-cli k1 --k1 DIR or TSL_K1_DIR")?;
    let arg = |i: usize| args.get(i).map(String::as_str);
    let k1 = Install::open(&k1_root)?;
    let k2 = || Install::open(k2_root);
    match arg(0) {
        Some("routines") => routines(&k1, &k2()?),
        Some("fields") => fields(&k1, &k2()?, arg(1).ok_or(crate::USAGE)?),
        Some("2da") => match arg(1) {
            None => twoda_survey(&k1, &k2()?),
            Some(name) => twoda_detail(&k1, &k2()?, name.trim_end_matches(".2da"), arg(2), arg(3)),
        },
        Some("module") => {
            let k2 = k2()?;
            let context = Context::new(&k1, &k2)?;
            let survey = context.survey(arg(1).ok_or(crate::USAGE)?)?;
            survey.print();
            Ok(())
        }
        Some("modules") => modules(&k1, &k2()?),
        Some("tlk") => talk_tables(&k1, &k2()?),
        Some("model") => convert_model(&k1, arg(1).ok_or(crate::USAGE)?, Path::new(arg(2).ok_or(crate::USAGE)?)),
        Some("port") => crate::k1port::run(&k1, &k2()?, &args[1..]),
        _ => Err(crate::USAGE.into()),
    }
}

// --- resources ----------------------------------------------------------------------------

pub(crate) fn restype(ext: &str) -> ResType {
    ResType::from_extension(ext).expect("an extension in ResType's table")
}

/// Calls `f` with (archive name, resref, bytes) for every resource of `restype` in the
/// install's BIFs and loose archives (modules, rims/, texture packs); not override/, so the
/// games' own data is compared rather than mods.
fn each_resource(install: &Install, restype: ResType, mut f: impl FnMut(&str, &str, Vec<u8>)) -> CliResult {
    let name = |archive: &Archive| archive.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for bif in &install.bifs {
        let bif_name = name(bif);
        for entry in bif.entries.iter().filter(|e| e.restype == restype) {
            f(&bif_name, entry.resref.as_str(), bif.read(entry)?);
        }
    }
    for path in install.archive_paths()? {
        let archive = Archive::open(&path)?;
        let archive_name = name(&archive);
        for entry in archive.entries.iter().filter(|e| e.restype == restype) {
            f(&archive_name, entry.resref.as_str(), archive.read(entry)?);
        }
    }
    Ok(())
}

/// The install's nwscript.nss.
pub(crate) fn definitions(install: &Install) -> CliResult<Definitions> {
    let nss = install.bif_resource("nwscript", restype("nss"))?.ok_or("no nwscript.nss")?;
    Ok(Definitions::parse(&String::from_utf8_lossy(&nss))?)
}

/// A 2DA as the game uses it: override/ first, then the BIFs.
pub(crate) fn current_2da(install: &Install, name: &str) -> CliResult<Option<(TwoDA, &'static str)>> {
    let loose = tsl_formats::install::resolve_path_ci(&install.root, &format!("override/{name}.2da"));
    if loose.is_file() {
        return Ok(Some((TwoDA::parse(&fs::read(loose)?)?, "override")));
    }
    Ok(install.bif_resource(name, restype("2da"))?.map(|data| TwoDA::parse(&data)).transpose()?.map(|t| (t, "BIFs")))
}

// --- script routines ----------------------------------------------------------------------

/// How the KOTOR II routine with a KOTOR I routine's number relates to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fit {
    /// Same name, return type and parameters.
    Same,
    /// KOTOR I's parameters followed by more, all optional. KOTOR II's commands read those
    /// only when a call passed them (they check the argument count, as GetIsInCombat's does
    /// at ), so KOTOR I's compiled calls work unchanged.
    Extended,
    /// Another routine under the number, or none.
    Different,
}

fn fit(k1: &Function, k2: Option<&Function>) -> Fit {
    let Some(k2) = k2 else { return Fit::Different };
    let same_head = k1.name == k2.name
        && k1.returns == k2.returns
        && k1.params.len() <= k2.params.len()
        && k1.params.iter().zip(&k2.params).all(|(a, b)| a.ty == b.ty);
    if !same_head {
        Fit::Different
    } else if k1.params.len() == k2.params.len() {
        Fit::Same
    } else if k2.params[k1.params.len()..].iter().all(|p| p.default.is_some()) {
        Fit::Extended
    } else {
        Fit::Different
    }
}

fn type_name(ty: Type, defs: &Definitions) -> String {
    match ty {
        Type::Engine(n) => defs.engine_types.get(n as usize).cloned().unwrap_or_else(|| ty.to_string()),
        _ => ty.to_string(),
    }
}

fn signature(f: &Function, defs: &Definitions) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let head = format!("{} {}", type_name(p.ty, defs), p.name);
            match &p.default {
                Some(default) => format!("{head} = {default}"),
                None => head,
            }
        })
        .collect();
    format!("{} {}({})", type_name(f.returns, defs), f.name, params.join(", "))
}

/// The two games' routine tables compared, number by number.
pub(crate) struct Routines {
    pub(crate) k1: Definitions,
    pub(crate) k2: Definitions,
    fits: Vec<Fit>,
}

impl Routines {
    pub(crate) fn new(k1: &Install, k2: &Install) -> CliResult<Routines> {
        let (k1, k2) = (definitions(k1)?, definitions(k2)?);
        let fits = k1.functions.iter().enumerate().map(|(i, f)| fit(f, k2.functions.get(i))).collect();
        Ok(Routines { k1, k2, fits })
    }

    /// The KOTOR I routines a compiled script calls that KOTOR II's table doesn't run the
    /// same way.
    pub(crate) fn misfits(&self, ncs: &Ncs) -> BTreeSet<u16> {
        ncs.instructions
            .iter()
            .filter_map(|ins| match ins.arg {
                Arg::Action { routine, .. } if self.fits.get(routine as usize).is_none_or(|&f| f == Fit::Different) => {
                    Some(routine)
                }
                _ => None,
            })
            .collect()
    }

    /// The globals a script names with a string constant: the last string pushed before a
    /// call to GetGlobal*/SetGlobal* (the identifier is the first parameter, so pushed last).
    pub(crate) fn global_names(&self, ncs: &Ncs) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut last = None;
        for ins in &ncs.instructions {
            match &ins.arg {
                Arg::Str(bytes) => last = Some(String::from_utf8_lossy(bytes).to_ascii_lowercase()),
                Arg::Action { routine, .. } => {
                    let name = self.k1_name(*routine);
                    if name.starts_with("GetGlobal") || name.starts_with("SetGlobal") {
                        names.extend(last.take());
                    }
                }
                _ => {}
            }
        }
        names
    }

    pub(crate) fn k1_name(&self, routine: u16) -> &str {
        self.k1.functions.get(routine as usize).map_or("?", |f| f.name.as_str())
    }
}

fn routines(k1: &Install, k2: &Install) -> CliResult {
    let r = Routines::new(k1, k2)?;
    let count = |fit: Fit| r.fits.iter().filter(|&&f| f == fit).count();
    println!(
        "nwscript.nss: KOTOR I {} routines, KOTOR II {} ({} only in KOTOR II, numbered {}..{})",
        r.k1.functions.len(),
        r.k2.functions.len(),
        r.k2.functions.len().saturating_sub(r.k1.functions.len()),
        r.k1.functions.len(),
        r.k2.functions.len().saturating_sub(1)
    );
    println!("  same number, name, return type and parameters: {}", count(Fit::Same));
    println!("  same, with optional parameters added in KOTOR II: {}", count(Fit::Extended));
    for (i, f) in r.k1.functions.iter().enumerate().filter(|&(i, _)| r.fits[i] == Fit::Extended) {
        let added: Vec<String> =
            r.k2.functions[i].params[f.params.len()..].iter().map(|p| format!("{} {}", type_name(p.ty, &r.k2), p.name)).collect();
        println!("      {i:>3} {}: + {}", f.name, added.join(", "));
    }
    println!("  a different routine (or none) under the number: {}", count(Fit::Different));
    for (i, f) in r.k1.functions.iter().enumerate().filter(|&(i, _)| r.fits[i] == Fit::Different) {
        let theirs = r.k2.functions.get(i).map_or("none".to_string(), |g| signature(g, &r.k2));
        println!("      {i:>3} KOTOR I  {}\n          KOTOR II {theirs}", signature(f, &r.k1));
    }
    if r.k1.engine_types != r.k2.engine_types {
        println!("  engine structures differ: {:?} vs {:?}", r.k1.engine_types, r.k2.engine_types);
    }

    // KOTOR I's compiled scripts against KOTOR II's table.
    let (mut scripts, mut unreadable, mut calls, mut extended_calls) = (0, 0, 0, 0);
    let mut fine = 0;
    let mut misfit_scripts: BTreeMap<u16, (usize, Vec<String>)> = BTreeMap::new();
    each_resource(k1, restype("ncs"), |archive, name, data| {
        let Ok(ncs) = Ncs::decode(&data) else {
            unreadable += 1;
            return;
        };
        scripts += 1;
        for ins in &ncs.instructions {
            if let Arg::Action { routine, .. } = ins.arg {
                calls += 1;
                extended_calls += usize::from(r.fits.get(routine as usize) == Some(&Fit::Extended));
            }
        }
        let misfits = r.misfits(&ncs);
        fine += usize::from(misfits.is_empty());
        for routine in misfits {
            let entry = misfit_scripts.entry(routine).or_default();
            entry.0 += 1;
            if entry.1.len() < 4 {
                entry.1.push(format!("{archive}/{name}"));
            }
        }
    })?;
    println!(
        "KOTOR I's compiled scripts (BIFs and archives): {scripts} ({unreadable} unreadable), {calls} engine calls"
    );
    println!("  scripts calling only routines KOTOR II runs the same way: {fine}");
    println!("  calls to routines KOTOR II extended (they work as compiled): {extended_calls}");
    for (routine, (n, examples)) in &misfit_scripts {
        let theirs = r.k2.functions.get(*routine as usize).map_or("none", |f| f.name.as_str());
        println!(
            "  {n:>5} scripts call {routine} {} (KOTOR II: {theirs}), e.g. {}",
            r.k1_name(*routine),
            examples.join(", ")
        );
    }

    // Compiled scripts carry constants as values, so a constant whose value means something
    // else in KOTOR II changes what a KOTOR I script does.
    let k2_constants: BTreeMap<&str, &str> = r.k2.constants.iter().map(|c| (c.name.as_str(), c.value.as_str())).collect();
    let mut changed = Vec::new();
    let mut only_k1: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in &r.k1.constants {
        match k2_constants.get(c.name.as_str()) {
            Some(&value) if value != c.value => changed.push(format!("{} {} -> {value}", c.name, c.value)),
            Some(_) => {}
            None => only_k1.entry(prefix(&c.name)).or_default().push(&c.name),
        }
    }
    let k1_names: HashSet<&str> = r.k1.constants.iter().map(|c| c.name.as_str()).collect();
    let only_k2 = r.k2.constants.iter().filter(|c| !k1_names.contains(c.name.as_str())).count();
    println!(
        "constants: KOTOR I {}, KOTOR II {}; {} with the same name and another value, {} only in KOTOR I, {only_k2} only in KOTOR II",
        r.k1.constants.len(),
        r.k2.constants.len(),
        changed.len(),
        only_k1.values().map(Vec::len).sum::<usize>()
    );
    for line in &changed {
        println!("  changed  {line}");
    }
    for (prefix, names) in &only_k1 {
        let shown: Vec<&str> = names.iter().take(6).copied().collect();
        let more = if names.len() > shown.len() { format!(" (+{})", names.len() - shown.len()) } else { String::new() };
        println!("  KOTOR I only  {prefix}_* {:>3}: {}{more}", names.len(), shown.join(" "));
    }
    Ok(())
}

/// A constant's name up to its first underscore (NPC, ANIMATION, ...).
fn prefix(name: &str) -> &str {
    name.split('_').next().unwrap_or(name)
}

// --- GFF fields ---------------------------------------------------------------------------

/// Every field path in an install's GFFs of one type, with its types and how many files
/// have it. Paths name nested fields as `Struct.Label` and list members as `List[].Label`.
#[derive(Default)]
struct Schema {
    files: usize,
    fields: BTreeMap<String, (BTreeSet<&'static str>, usize)>,
}

impl Schema {
    fn of(install: &Install, restype: ResType) -> CliResult<Schema> {
        let mut schema = Schema::default();
        each_resource(install, restype, |_, _, data| {
            let Ok(gff) = Gff::parse(&data) else { return };
            schema.files += 1;
            let mut seen = BTreeMap::new();
            collect_fields(&gff.root, "", &mut seen);
            for (path, types) in seen {
                let entry = schema.fields.entry(path).or_default();
                entry.0.extend(types);
                entry.1 += 1;
            }
        })?;
        Ok(schema)
    }
}

fn collect_fields(s: &Struct, prefix: &str, out: &mut BTreeMap<String, BTreeSet<&'static str>>) {
    for field in &s.fields {
        let path = format!("{prefix}{}", field.label);
        match &field.value {
            Value::Struct(child) => {
                collect_fields(child, &format!("{path}."), out);
                out.entry(path).or_default().insert("struct");
            }
            Value::List(items) => {
                for item in items {
                    collect_fields(item, &format!("{path}[]."), out);
                }
                out.entry(path).or_default().insert("list");
            }
            other => {
                out.entry(path).or_default().insert(field_type(other));
            }
        }
    }
}

fn field_type(value: &Value) -> &'static str {
    match value {
        Value::Byte(_) => "byte",
        Value::Char(_) => "char",
        Value::Word(_) => "word",
        Value::Short(_) => "short",
        Value::Dword(_) => "dword",
        Value::Int(_) => "int",
        Value::Dword64(_) => "dword64",
        Value::Int64(_) => "int64",
        Value::Float(_) => "float",
        Value::Double(_) => "double",
        Value::String(_) => "string",
        Value::ResRef(_) => "resref",
        Value::LocString(_) => "locstring",
        Value::Void(_) => "void",
        Value::Struct(_) => "struct",
        Value::List(_) => "list",
        Value::Orientation(_) => "orientation",
        Value::Vector(_) => "vector",
        Value::StrRef(_) => "strref",
    }
}

fn fields(k1: &Install, k2: &Install, ext: &str) -> CliResult {
    let ext = ext.trim_start_matches('.');
    let restype = ResType::from_extension(ext).ok_or_else(|| format!("unknown resource type .{ext}"))?;
    let (a, b) = (Schema::of(k1, restype)?, Schema::of(k2, restype)?);
    println!(".{ext}: KOTOR I {} files, KOTOR II {} (BIFs and archives, not override/)", a.files, b.files);
    let types = |set: &BTreeSet<&str>| set.iter().copied().collect::<Vec<_>>().join("/");
    let show = |title: &str, only: &Schema, other: &Schema| {
        let rows: Vec<_> = only.fields.iter().filter(|(path, _)| !other.fields.contains_key(*path)).collect();
        println!("  only in {title}: {} fields (files with it of {})", rows.len(), only.files);
        for (path, (ty, n)) in rows {
            println!("    {path:<40} {:<10} {n}", types(ty));
        }
    };
    show("KOTOR I", &a, &b);
    show("KOTOR II", &b, &a);
    let both: Vec<_> = a.fields.iter().filter_map(|(path, x)| b.fields.get(path).map(|y| (path, x, y))).collect();
    println!("  in both: {} fields", both.len());
    for (path, (ta, na), (tb, nb)) in both {
        if ta != tb {
            println!("    {path:<40} KOTOR I {} ({na}), KOTOR II {} ({nb})", types(ta), types(tb));
        }
    }
    Ok(())
}

// --- 2DA tables ---------------------------------------------------------------------------

/// The column rows are matched by: `label` where both tables have one, else the first.
fn key_column(a: &TwoDA, b: &TwoDA, key: Option<&str>) -> Option<(usize, usize)> {
    let name = key.map(str::to_string).or_else(|| {
        if a.column("label").is_some() && b.column("label").is_some() { Some("label".into()) } else { a.columns.first().cloned() }
    })?;
    Some((a.column(&name)?, b.column(&name)?))
}

fn key_of(table: &TwoDA, row: usize, column: usize) -> String {
    table.cell(row, column).trim().to_ascii_lowercase()
}

/// Whether the row labels are 0, 1, 2, ... (most tables), rather than ids the engine looks
/// rows up by (visualeffects.2da: 1044, 2000, ...).
fn numbered_rows(table: &TwoDA) -> bool {
    table.row_labels.iter().enumerate().all(|(i, label)| label.trim() == i.to_string())
}

/// KOTOR II's row standing where each KOTOR I row is: the same row number, or the row with
/// the same label where either table's labels are ids.
fn counterparts(a: &TwoDA, b: &TwoDA) -> (Vec<Option<usize>>, &'static str) {
    if numbered_rows(a) && numbered_rows(b) {
        ((0..a.rows()).map(|r| Some(r).filter(|&r| r < b.rows())).collect(), "number")
    } else {
        let by_label: BTreeMap<String, usize> =
            b.row_labels.iter().enumerate().map(|(i, l)| (l.trim().to_ascii_lowercase(), i)).collect();
        (a.row_labels.iter().map(|l| by_label.get(&l.trim().to_ascii_lowercase()).copied()).collect(), "label")
    }
}

fn twoda_survey(k1: &Install, k2: &Install) -> CliResult {
    let names: BTreeSet<String> = k1
        .bifs
        .iter()
        .flat_map(|bif| bif.entries.iter().filter(|e| e.restype == restype("2da")).map(|e| e.resref.as_str().to_string()))
        .collect();
    println!(
        "{:<20} {:>7} {:>7} {:>9} {:>9} {:>9}  key (rows by number or label)",
        "2DA", "K1 rows", "K2 rows", "same key", "K1 cols+", "K2 cols+"
    );
    let mut missing = Vec::new();
    for name in &names {
        let Some((a, _)) = current_2da(k1, name)? else { continue };
        let Some((b, _)) = current_2da(k2, name)? else {
            missing.push(name.as_str());
            continue;
        };
        let only_a = a.columns.iter().filter(|c| b.column(c).is_none()).count();
        let only_b = b.columns.iter().filter(|c| a.column(c).is_none()).count();
        let (rows, by) = counterparts(&a, &b);
        let (same, key) = match key_column(&a, &b, None) {
            Some((ka, kb)) => {
                let same = rows.iter().enumerate().filter(|&(r, j)| j.is_some_and(|j| key_of(&a, r, ka) == key_of(&b, j, kb))).count();
                (same.to_string(), format!("{} ({by})", a.columns[ka]))
            }
            None => ("-".into(), format!("({by})")),
        };
        println!("{name:<20} {:>7} {:>7} {same:>9} {only_a:>9} {only_b:>9}  {key}", a.rows(), b.rows());
    }
    println!("only in KOTOR I: {}", missing.join(" "));
    Ok(())
}

/// One table compared row by row: does each KOTOR I row's key stand at the same row in
/// KOTOR II, and are its other cells (or just `columns`, comma-separated) the same there.
fn twoda_detail(k1: &Install, k2: &Install, name: &str, key: Option<&str>, columns: Option<&str>) -> CliResult {
    let (a, from_a) = current_2da(k1, name)?.ok_or_else(|| format!("KOTOR I has no {name}.2da"))?;
    let (b, from_b) = current_2da(k2, name)?.ok_or_else(|| format!("KOTOR II has no {name}.2da"))?;
    println!(
        "{name}.2da: KOTOR I {} rows x {} columns ({from_a}), KOTOR II {} rows x {} columns ({from_b})",
        a.rows(),
        a.columns.len(),
        b.rows(),
        b.columns.len()
    );
    let only = |x: &TwoDA, y: &TwoDA| x.columns.iter().filter(|c| y.column(c).is_none()).cloned().collect::<Vec<_>>().join(" ");
    println!("  columns only in KOTOR I: {}", only(&a, &b));
    println!("  columns only in KOTOR II: {}", only(&b, &a));
    let (ka, kb) = key_column(&a, &b, key).ok_or("no key column in both tables")?;
    let (rows, by) = counterparts(&a, &b);
    let wanted: Option<Vec<String>> = columns.map(|c| c.split(',').map(|c| c.trim().to_ascii_lowercase()).collect());
    let compared: Vec<(usize, usize)> = a
        .columns
        .iter()
        .enumerate()
        .filter(|&(i, c)| i != ka && wanted.as_ref().is_none_or(|w| w.contains(&c.to_ascii_lowercase())))
        .filter_map(|(i, c)| b.column(c).map(|j| (i, j)))
        .collect();
    let names: Vec<&str> = compared.iter().map(|&(i, _)| a.columns[i].as_str()).collect();
    let what = if wanted.is_some() { names.join(" ") } else { "every shared column".to_string() };
    println!("  rows by {by}, keyed by {}; compared: {what}", a.columns[ka]);
    let mut k2_rows: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in 0..b.rows() {
        k2_rows.entry(key_of(&b, row, kb)).or_default().push(b.row_labels[row].clone());
    }
    let (mut same_row, mut equal, mut changed, mut moved, mut absent) = (0, 0, Vec::new(), Vec::new(), Vec::new());
    for (row, there) in rows.iter().enumerate() {
        let k = key_of(&a, row, ka);
        let id = &a.row_labels[row];
        match there {
            Some(j) if key_of(&b, *j, kb) == k => {
                same_row += 1;
                let diffs: Vec<String> = compared
                    .iter()
                    .filter(|&&(i, jc)| !a.cell(row, i).trim().eq_ignore_ascii_case(b.cell(*j, jc).trim()))
                    .map(|&(i, jc)| format!("{} {:?} vs {:?}", a.columns[i], a.cell(row, i), b.cell(*j, jc)))
                    .collect();
                if diffs.is_empty() {
                    equal += 1;
                } else {
                    changed.push(format!("{id} {k}: {}", diffs.join(", ")));
                }
            }
            _ => match k2_rows.get(&k).filter(|_| !k.is_empty()) {
                Some(at) => moved.push(format!("{id} {k} -> {}", at.join(", "))),
                None => absent.push(format!("{id} {k}")),
            },
        }
    }
    println!("  KOTOR I rows whose key KOTOR II has at the same row: {same_row} ({equal} the same in the compared columns)");
    for line in changed.iter().take(MAX_EXAMPLES) {
        println!("      differs: {line}");
    }
    println!("  KOTOR I rows whose key is at another KOTOR II row: {}", moved.len());
    for line in moved.iter().take(MAX_EXAMPLES) {
        println!("      {line}");
    }
    println!("  KOTOR I rows whose key KOTOR II lacks: {}", absent.len());
    for line in absent.iter().take(MAX_EXAMPLES) {
        println!("      {line}");
    }
    Ok(())
}

// --- modules ------------------------------------------------------------------------------

/// GIT instance lists.
pub(crate) const INSTANCE_LISTS: [&str; 9] = [
    "Creature List",
    "Placeable List",
    "Door List",
    "TriggerList",
    "WaypointList",
    "SoundList",
    "StoreList",
    "Encounter List",
    "CameraList",
];

/// What surveying KOTOR I modules needs from both games, loaded once.
struct Context<'a> {
    k1: &'a Install,
    routines: Routines,
    appearance: TwoDA,
    placeables: TwoDA,
    doors: TwoDA,
    /// Names KOTOR II has for each resource type (BIFs, archives outside Modules/,
    /// override/), to count which of a module's resources would collide with or could
    /// come from KOTOR II's.
    k2_names: BTreeMap<ResType, HashSet<String>>,
}

/// One KOTOR I module, as `tsl k1 module` reports it.
#[derive(Default)]
struct Survey {
    module: String,
    area: String,
    /// Resources in the module's own archives, by extension.
    resources: BTreeMap<String, usize>,
    rooms: usize,
    room_faces: usize,
    /// Models of rooms and of the area's objects (via appearance, placeables and
    /// genericdoors.2da), and the textures and lightmaps the room models use.
    room_models: BTreeSet<String>,
    object_models: BTreeSet<String>,
    missing_models: BTreeSet<String>,
    textures: BTreeSet<String>,
    lightmaps: BTreeSet<String>,
    instances: BTreeMap<&'static str, usize>,
    /// Modules doors and triggers lead to.
    exits: BTreeSet<String>,
    appearance_rows: BTreeSet<i64>,
    placeable_rows: BTreeSet<i64>,
    door_rows: BTreeSet<i64>,
    scripts: usize,
    /// Scripts calling a routine KOTOR II numbers differently, per routine.
    misfits: BTreeMap<String, usize>,
    /// Globals the module's scripts read or set by a constant name.
    globals: BTreeSet<String>,
    /// Resources KOTOR II also has by name: (type, of these names, how many it has).
    in_k2: Vec<(&'static str, usize, usize)>,
    /// What the module's GFFs name that KOTOR I loads from outside the module (its BIFs or
    /// global.rim), by type, each with whether KOTOR II has that name.
    outside: BTreeMap<ResType, BTreeMap<String, bool>>,
}

/// The types a resref in a module's GFFs can name (scripts, dialogs, templates, sounds),
/// for finding what a module uses from outside itself.
pub(crate) const REFERENCE_TYPES: [&str; 12] = ["ncs", "dlg", "utc", "utp", "utd", "uti", "utt", "ute", "uts", "utw", "utm", "wav"];

/// Every non-empty resref value in a GFF struct and the structs and lists under it.
fn collect_resrefs(s: &Struct, out: &mut BTreeSet<String>) {
    for field in &s.fields {
        match &field.value {
            Value::ResRef(r) if !r.as_str().is_empty() => {
                out.insert(r.as_str().to_string());
            }
            Value::Struct(child) => collect_resrefs(child, out),
            Value::List(items) => items.iter().for_each(|item| collect_resrefs(item, out)),
            _ => {}
        }
    }
}

impl<'a> Context<'a> {
    fn new(k1: &'a Install, k2: &Install) -> CliResult<Context<'a>> {
        let table = |name: &str| -> CliResult<TwoDA> { Ok(current_2da(k1, name)?.ok_or_else(|| format!("no {name}.2da"))?.0) };
        let mut k2_names: BTreeMap<ResType, HashSet<String>> = BTreeMap::new();
        let types: Vec<ResType> = ["mdl", "tpc", "tga", "wok"].iter().chain(&REFERENCE_TYPES).map(|e| restype(e)).collect();
        for bif in &k2.bifs {
            for e in bif.entries.iter().filter(|e| types.contains(&e.restype)) {
                k2_names.entry(e.restype).or_default().insert(e.resref.as_str().to_string());
            }
        }
        for path in k2.archive_paths()? {
            let in_modules = path.parent().and_then(|d| d.file_name()).is_some_and(|d| d.eq_ignore_ascii_case("modules"));
            if in_modules {
                continue; // another module's resources are not loaded with ours
            }
            for e in Archive::open(&path)?.entries.iter().filter(|e| types.contains(&e.restype)) {
                k2_names.entry(e.restype).or_default().insert(e.resref.as_str().to_string());
            }
        }
        for path in k2.override_paths()? {
            let ext = path.extension().and_then(|e| ResType::from_extension(&e.to_string_lossy()));
            if let (Some(t), Some(stem)) = (ext.filter(|t| types.contains(t)), path.file_stem()) {
                k2_names.entry(t).or_default().insert(stem.to_string_lossy().to_ascii_lowercase());
            }
        }
        Ok(Context {
            k1,
            routines: Routines::new(k1, k2)?,
            appearance: table("appearance")?,
            placeables: table("placeables")?,
            doors: table("genericdoors")?,
            k2_names,
        })
    }

    /// Resources as KOTOR I finds them with `module` loaded: override/, the module's RIMs,
    /// the global RIM, the texture pack, chitin.key.
    fn resources(&self, module: &str) -> CliResult<ResMan> {
        let mut resman = ResMan::new(&self.k1.root);
        resman.add("HD0:CHITIN", Kind::KeyFile, 0)?;
        resman.add("TEXTUREPACKS:swpc_tex_tpa", Kind::Encapsulated, 2)?;
        resman.add("RIMS:global", Kind::Image, 0)?;
        resman.add(&format!("MODULES:{module}_s"), Kind::Image, 0)?;
        resman.add(&format!("MODULES:{module}"), Kind::Image, 0)?;
        resman.add("OVERRIDE:", Kind::Directory, 0)?;
        Ok(resman)
    }

    fn survey(&self, module: &str) -> CliResult<Survey> {
        let module = module.to_ascii_lowercase();
        let mut s = Survey { module: module.clone(), ..Survey::default() };
        let mut archives = Vec::new();
        for suffix in ["", "_s"] {
            let path = tsl_formats::install::resolve_path_ci(&self.k1.root, &format!("modules/{module}{suffix}.rim"));
            if path.is_file() {
                archives.push(Archive::open(&path)?);
            } else if suffix.is_empty() {
                return Err(format!("no module {module} ({})", path.display()).into());
            }
        }
        let mut in_module = HashSet::new();
        for e in archives.iter().flat_map(|a| &a.entries) {
            *s.resources.entry(e.restype.to_string()).or_default() += 1;
            in_module.insert((e.resref.as_str().to_string(), e.restype));
        }
        let resman = self.resources(&module)?;
        let gff = |name: &str, ext: &str| -> CliResult<Option<Gff>> {
            Ok(resman.read(name, restype(ext))?.map(|data| Gff::parse(&data)).transpose()?)
        };

        let ifo = gff("module", "ifo")?.ok_or("no module.ifo")?;
        s.area = match ifo.root.get("Mod_Entry_Area") {
            Some(Value::ResRef(area)) => area.as_str().to_string(),
            _ => return Err("module.ifo has no Mod_Entry_Area".into()),
        };

        if let Some(lyt) = resman.read(&s.area, restype("lyt"))? {
            let layout = Layout::parse(&lyt)?;
            s.rooms = layout.rooms.len();
            for room in &layout.rooms {
                let name = room.model.as_str().to_string();
                match self.model(&resman, &name)? {
                    Some(model) => {
                        for mesh in model.nodes.iter().filter_map(|n| n.mesh()) {
                            s.room_faces += mesh.faces.len();
                            for (i, texture) in mesh.textures.iter().enumerate() {
                                let texture = texture.to_ascii_lowercase();
                                if !texture.is_empty() && texture != "null" {
                                    if i == 0 { s.textures.insert(texture) } else { s.lightmaps.insert(texture) };
                                }
                            }
                        }
                        s.room_models.insert(name);
                    }
                    None => {
                        s.missing_models.insert(name);
                    }
                }
            }
        }

        let git = gff(&s.area, "git")?.ok_or_else(|| format!("no {}.git", s.area))?;
        for list in INSTANCE_LISTS {
            let Some(Value::List(items)) = git.root.get(list) else { continue };
            s.instances.insert(list, items.len());
            for item in items {
                if let Some(Value::ResRef(target)) = item.get("LinkedToModule")
                    && !target.as_str().is_empty()
                {
                    s.exits.insert(target.as_str().to_string());
                }
                let Some(Value::ResRef(template)) = item.get("TemplateResRef") else { continue };
                let (ext, field, rows) = match list {
                    "Creature List" => ("utc", "Appearance_Type", &mut s.appearance_rows),
                    "Placeable List" => ("utp", "Appearance", &mut s.placeable_rows),
                    "Door List" => ("utd", "GenericType", &mut s.door_rows),
                    _ => continue,
                };
                if let Some(row) = gff(template.as_str(), ext)?.and_then(|t| t.root.get(field).and_then(Value::as_int)) {
                    rows.insert(row);
                }
            }
        }
        let model_of = |table: &TwoDA, row: i64, columns: &[&str]| -> Option<String> {
            let row = usize::try_from(row).ok()?;
            columns.iter().find_map(|c| table.get(row, c)).map(str::to_ascii_lowercase)
        };
        let objects: Vec<String> = s
            .appearance_rows
            .iter()
            .filter_map(|&r| model_of(&self.appearance, r, &["race", "modela"]))
            .chain(s.placeable_rows.iter().filter_map(|&r| model_of(&self.placeables, r, &["modelname"])))
            .chain(s.door_rows.iter().filter_map(|&r| model_of(&self.doors, r, &["modelname"])))
            .collect();
        for name in objects {
            if self.model(&resman, &name)?.is_some() {
                s.object_models.insert(name);
            } else {
                s.missing_models.insert(name);
            }
        }

        let mut named = BTreeSet::new();
        for archive in &archives {
            for e in &archive.entries {
                let data = archive.read(e)?;
                if e.restype == restype("ncs") {
                    let Ok(ncs) = Ncs::decode(&data) else { continue };
                    s.scripts += 1;
                    for routine in self.routines.misfits(&ncs) {
                        *s.misfits.entry(self.routines.k1_name(routine).to_string()).or_default() += 1;
                    }
                    s.globals.extend(self.routines.global_names(&ncs));
                } else if let Ok(gff) = Gff::parse(&data) {
                    collect_resrefs(&gff.root, &mut named);
                }
            }
        }
        for name in &named {
            for ext in REFERENCE_TYPES {
                let t = restype(ext);
                if !in_module.contains(&(name.clone(), t)) && resman.locate(name, t).is_some() {
                    let in_k2 = self.k2_names.get(&t).is_some_and(|names| names.contains(name));
                    s.outside.entry(t).or_default().insert(name.clone(), in_k2);
                }
            }
        }

        let k2_has = |ext: &str, names: &mut dyn Iterator<Item = &String>| -> (usize, usize) {
            let set = self.k2_names.get(&restype(ext));
            names.fold((0, 0), |(total, found), n| (total + 1, found + usize::from(set.is_some_and(|s| s.contains(n)))))
        };
        let (n, found) = k2_has("mdl", &mut s.room_models.iter().chain(&s.object_models));
        s.in_k2.push(("model names", n, found));
        let textures: BTreeSet<&String> = s.textures.iter().chain(&s.lightmaps).collect();
        let (n, found_tpc) = k2_has("tpc", &mut textures.iter().copied());
        let (_, found_tga) = k2_has("tga", &mut textures.iter().copied());
        s.in_k2.push(("textures (tpc)", n, found_tpc));
        s.in_k2.push(("textures (tga)", n, found_tga));
        Ok(s)
    }

    /// A binary model as the module would load it, if it has one.
    fn model(&self, resman: &ResMan, name: &str) -> CliResult<Option<Model>> {
        let Some(mdl) = resman.read(name, restype("mdl"))? else { return Ok(None) };
        let mdx = resman.read(name, restype("mdx"))?.unwrap_or_default();
        Ok(Model::parse(&mdl, &mdx).ok())
    }
}

impl Survey {
    fn print(&self) {
        println!("module {} (area {})", self.module, self.area);
        let resources: Vec<String> = self.resources.iter().map(|(ext, n)| format!("{ext} {n}")).collect();
        println!("  in its RIMs: {}", resources.join(", "));
        println!(
            "  layout: {} rooms, {} faces in their models; {} textures and {} lightmaps",
            self.rooms,
            self.room_faces,
            self.textures.len(),
            self.lightmaps.len()
        );
        let instances: Vec<String> = self.instances.iter().filter(|(_, n)| **n > 0).map(|(list, n)| format!("{list} {n}")).collect();
        println!("  instances: {}", instances.join(", "));
        println!(
            "  object rows: appearance {:?}, placeables {:?}, genericdoors {:?}",
            self.appearance_rows, self.placeable_rows, self.door_rows
        );
        println!("  models: {} rooms, {} objects; not found: {:?}", self.room_models.len(), self.object_models.len(), self.missing_models);
        println!("  exits to: {:?}", self.exits);
        println!("  scripts: {}; globals they name: {}", self.scripts, self.globals.iter().cloned().collect::<Vec<_>>().join(" "));
        for (routine, n) in &self.misfits {
            println!("    {n} call {routine}, which KOTOR II numbers differently");
        }
        for (what, n, found) in &self.in_k2 {
            println!("  {what}: {found} of {n} names also in KOTOR II");
        }
        println!("  named by its GFFs, loaded from outside the module (KOTOR I's BIFs, global.rim):");
        for (t, names) in &self.outside {
            let lacking: Vec<&str> = names.iter().filter(|(_, in_k2)| !**in_k2).map(|(n, _)| n.as_str()).collect();
            let shared: Vec<&str> = names.iter().filter(|(_, in_k2)| **in_k2).map(|(n, _)| n.as_str()).collect();
            println!("    {t} {}: KOTOR II has {} by name ({}); lacks {}", names.len(), shared.len(), shared.join(" "), lacking.join(" "));
        }
        let textures: Vec<&str> = self.textures.iter().take(MAX_EXAMPLES).map(String::as_str).collect();
        println!("  textures: {}{}", textures.join(" "), if self.textures.len() > MAX_EXAMPLES { " ..." } else { "" });
    }
}

/// Every KOTOR I module, one line each, smallest first by room faces.
fn modules(k1: &Install, k2: &Install) -> CliResult {
    let context = Context::new(k1, k2)?;
    let mut names: Vec<String> = fs::read_dir(k1.root.join("modules"))?
        .filter_map(|e| e.ok()?.path().file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()))
        .filter(|stem| !stem.ends_with("_s"))
        .collect();
    names.sort();
    names.dedup();
    let mut surveys = Vec::new();
    for name in &names {
        match context.survey(name) {
            Ok(s) => surveys.push(s),
            Err(e) => println!("{name}: {e}"),
        }
    }
    surveys.sort_by_key(|s| s.room_faces);
    println!(
        "{:<11} {:<10} {:>5} {:>7} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4}  exits / scripts calling renumbered routines",
        "module", "area", "rooms", "faces", "tex", "lm", "obj", "crt", "plc", "door", "dlg", "ncs", "glob"
    );
    for s in &surveys {
        let count = |list: &str| s.instances.get(list).copied().unwrap_or(0);
        let misfits: usize = s.misfits.values().sum();
        println!(
            "{:<11} {:<10} {:>5} {:>7} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4} {:>4}  {:?}{}",
            s.module,
            s.area,
            s.rooms,
            s.room_faces,
            s.textures.len(),
            s.lightmaps.len(),
            s.object_models.len(),
            count("Creature List"),
            count("Placeable List"),
            count("Door List"),
            s.resources.get("dlg").copied().unwrap_or(0),
            s.scripts,
            s.globals.len(),
            s.exits,
            if misfits > 0 { format!(" / {misfits}") } else { String::new() }
        );
    }
    Ok(())
}

// --- models -------------------------------------------------------------------------------

/// Writes KOTOR I's model `name` (as KOTOR I would load it: override/, global.rim, the BIFs;
/// or a .mdl file with its .mdx beside it) to `out` in KOTOR II's layout, as `name.mdl` and
/// `name.mdx`, after checking that the files read back as the converted model.
fn convert_model(k1: &Install, name: &str, out: &Path) -> CliResult {
    let (mdl, mdx, name) = if Path::new(name).is_file() {
        let path = Path::new(name);
        let mdx = fs::read(path.with_extension("mdx")).unwrap_or_default();
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        (fs::read(path)?, mdx, stem)
    } else {
        let name = name.trim_end_matches(".mdl").to_ascii_lowercase();
        let mut resman = ResMan::new(&k1.root);
        resman.add("HD0:CHITIN", Kind::KeyFile, 0)?;
        resman.add("RIMS:global", Kind::Image, 0)?;
        resman.add("OVERRIDE:", Kind::Directory, 0)?;
        let mdl = resman.read(&name, restype("mdl"))?.ok_or_else(|| format!("KOTOR I has no {name}.mdl"))?;
        let mdx = resman.read(&name, restype("mdx"))?.unwrap_or_default();
        (mdl, mdx, name)
    };
    let model = Model::parse(&mdl, &mdx)?;
    if model.game != Game::Kotor1 {
        println!("{name}: already in KOTOR II's layout; writing it again");
    }
    let converted = model.for_game(Game::Kotor2);
    let (new_mdl, new_mdx) = converted.write()?;
    crate::verify::reads_back(&converted, &new_mdl, &new_mdx).map_err(|e| format!("{name}: {e}"))?;
    fs::create_dir_all(out)?;
    let mdl_path = out.join(format!("{name}.mdl"));
    let mdx_path = out.join(format!("{name}.mdx"));
    fs::write(&mdl_path, &new_mdl)?;
    fs::write(&mdx_path, &new_mdx)?;
    let meshes = converted.nodes.iter().filter(|n| n.mesh().is_some()).count();
    println!(
        "wrote {} ({} bytes, was {}) and {} ({} bytes)",
        mdl_path.display(),
        new_mdl.len(),
        mdl.len(),
        mdx_path.display(),
        new_mdx.len()
    );
    println!(
        "  {} nodes ({meshes} meshes), {} animations; reads back in KOTOR II's layout as the same model",
        converted.nodes.len(),
        converted.animations.len()
    );
    Ok(())
}

// --- talk tables --------------------------------------------------------------------------

/// The talk tables strref by strref: KOTOR II's began as KOTOR I's, so many strrefs still
/// hold the same text, but others were blanked or reused.
fn talk_tables(k1: &Install, k2: &Install) -> CliResult {
    let (a, b) = (k1.talk_table()?, k2.talk_table()?);
    let (mut empty, mut same, mut blanked, mut changed) = (0, 0, 0, Vec::new());
    for strref in 0..a.len() as u32 {
        let ours = a.text(strref).unwrap_or_default();
        let theirs = b.text(strref).unwrap_or_default();
        if ours.is_empty() {
            empty += 1;
        } else if ours == theirs {
            same += 1;
        } else if theirs.is_empty() {
            blanked += 1;
        } else {
            changed.push((strref, ours, theirs));
        }
    }
    println!("dialog.tlk: KOTOR I {} strings, KOTOR II {}", a.len(), b.len());
    println!("  KOTOR I strrefs with text: {}", a.len() - empty);
    println!("    the same text in KOTOR II: {same}");
    println!("    empty in KOTOR II: {blanked}");
    println!("    other text in KOTOR II: {}", changed.len());
    let short = |s: &str| s.chars().take(50).collect::<String>();
    for (strref, ours, theirs) in changed.iter().take(MAX_EXAMPLES) {
        println!("      {strref}: {:?} -> {:?}", short(ours), short(theirs));
    }
    Ok(())
}
