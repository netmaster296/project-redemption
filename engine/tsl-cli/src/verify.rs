//! `tsl verify`: read every resource in the install and fully parse the formats tsl-formats
//! understands, so a parser bug shows up as a named failure rather than a mystery later.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use tsl_formats::bwm::Walkmesh;
use tsl_formats::gff::Gff;
use tsl_formats::lyt::Layout;
use tsl_formats::mdl::{Game, Model, Part};
use tsl_formats::texture::Texture;
use tsl_formats::twoda::TwoDA;
use tsl_formats::vis::Visibility;
use tsl_formats::{Archive, Error, Install, ResType, Result};
use tsl_nwscript::ncs::{Arg, Ncs};
use tsl_nwscript::nss::Definitions;
use tsl_nwscript::verify::{StubHost, check};
use tsl_nwscript::vm::{Vm, VmError};
use tsl_resman::{Kind, ResMan, read_location};

const MAX_REPORTED_FAILURES: usize = 25;
/// Stored actions run per script before its chain counts as endless. The scripts whose
/// chains end need far fewer (at most 74 in KOTOR II, 67 in KOTOR I); the others are
/// patrols that queue their next leg from every leg (KOTOR I's k_ptar_tstfl1_sp walks
/// between waypoints with ActionForceMoveToObject and ActionDoCommand of itself), which
/// the game runs for as long as the area is loaded.
const MAX_STORED_ACTIONS: usize = 1000;

#[derive(Default)]
struct Report {
    /// Per format: (parsed, failed). Formats not parsed yet are only bounds-checked.
    parsed: BTreeMap<&'static str, (usize, usize)>,
    resources: usize,
    bytes: u64,
    failures: Vec<String>,
    /// nwscript.nss, for checking and running compiled scripts.
    defs: Option<Definitions>,
    /// Script runs on the stub engine: outcome -> count.
    runs: BTreeMap<String, usize>,
    instructions: u64,
    /// Stored actions run after the scripts that queued them, and the most one script that
    /// ended queued.
    actions_run: u64,
    longest_chain: usize,
    /// Findings about the game's own bytecode (BioWare compiler quirks), not our failures.
    notes: Vec<String>,
    /// GFFs our writer reproduces byte for byte, and where a few others first differ.
    gff_identical: usize,
    gff_layout_examples: Vec<String>,
    /// Walkmeshes our writer reproduces byte for byte.
    bwm_identical: usize,
    /// Binary 2DAs our writer reproduces byte for byte.
    twoda_identical: usize,
    /// .lip files without the "LIP V1.0" magic: CLIP::LoadLip declines them (the head is not
    /// animated), so they are not failures.
    lips_declined: usize,
    /// Binary models: nodes and animations read, and models whose .mdx came from elsewhere.
    model_nodes: usize,
    model_animations: usize,
    mdx_apart: usize,
}

impl Report {
    /// Decodes a compiled script, checks it statically, then runs it (and any actions it
    /// stores) on a stub engine where every engine function returns its type's default.
    fn check_script(&mut self, where_: impl Fn() -> String, data: &[u8]) {
        let ncs = match Ncs::decode(data) {
            Ok(ncs) => ncs,
            Err(e) => return self.record("ncs", where_, Err(Error::Format(e))),
        };
        self.record("ncs", &where_, Ok(()));
        let Some(defs) = self.defs.take() else { return };
        // Static problems are in BioWare's bytecode (their compiler loses track of locals around
        // some jumps); the game runs those scripts regardless, and so do we.
        let problems = check(&ncs, &defs);
        let counts = self.parsed.entry("ncs-check").or_default();
        if problems.is_empty() {
            counts.0 += 1;
        } else {
            counts.1 += 1;
            self.notes.push(format!("{}: {}", where_(), problems.join("; ")));
        }

        // A call passing more or fewer arguments than the engine function takes misaligns the
        // stack (14 KOTOR I scripts, apparently compiled against an older nwscript.nss: 12
        // pass AddPartyMember one argument, not two, and 2 pass ActionBarkString two, not
        // one). The game's VM checks each slot's type as it pops (StackPopInteger
        // fails on anything but an int), so it stops such a script where ours does.
        let miscounted_call = ncs.instructions.iter().any(|ins| match ins.arg {
            Arg::Action { routine, argc } => defs
                .functions
                .get(routine as usize)
                .is_some_and(|f| (argc as usize) < f.required() || argc as usize > f.params.len()),
            _ => false,
        });
        let mut host = StubHost::new(&defs);
        let mut vm = Vm::new(&ncs);
        let mut outcome = vm.run(&mut host);
        let mut executed = vm.instructions_executed() as u64;
        // Stored actions may store more; run them all, as the engine would later, up to a
        // bound: a patrol or polling loop queues itself again from every run, forever.
        let mut actions_run = 0;
        while outcome.is_ok()
            && actions_run < MAX_STORED_ACTIONS
            && let Some(action) = host.actions.pop()
        {
            let mut vm = Vm::new(&ncs);
            outcome = vm.run_action(&action, &mut host);
            executed += vm.instructions_executed() as u64;
            actions_run += 1;
        }
        self.instructions += executed;
        self.actions_run += actions_run as u64;
        let label = match outcome {
            Ok(()) if !host.actions.is_empty() => {
                format!("stored actions still queuing more after {MAX_STORED_ACTIONS} (patrol loops)")
            }
            Ok(()) => {
                self.longest_chain = self.longest_chain.max(actions_run);
                "completed".to_string()
            }
            // Every engine function returns 0 here, so loops waiting on the engine never end and
            // divisions by engine values divide by zero; neither says anything about the VM.
            Err(VmError::TooManyInstructions) => "instruction limit (stub engine values)".to_string(),
            Err(VmError::DivideByZero) => "divided by a stub engine value of 0".to_string(),
            Err(VmError::BadStack) if miscounted_call => "bad stack after a call with the wrong argument count".to_string(),
            Err(e) => {
                self.failures.push(format!("{}: script stopped: {e}", where_()));
                format!("stopped: {e}")
            }
        };
        *self.runs.entry(label).or_default() += 1;
        self.defs = Some(defs);
    }

    /// Parses a binary model with its .mdx: the one beside it (same archive or folder) if
    /// there is one, else the one the engine's separate lookup would find.
    fn check_model(&mut self, install: &Install, where_: impl Fn() -> String, name: &str, mdl: &[u8], mdx: Option<Vec<u8>>) {
        if mdl.first().is_some_and(|&b| b != 0) {
            self.notes.push(format!("{}: ASCII model, not read", where_()));
            return;
        }
        let mdx = match mdx {
            Some(mdx) => mdx,
            None => match crate::mdl::fallback_mdx(install, name) {
                Ok(found) => {
                    self.mdx_apart += usize::from(found.is_some());
                    found.map(|(mdx, _)| mdx).unwrap_or_default()
                }
                Err(e) => return self.record("mdl", where_, Err(Error::Format(e.to_string()))),
            },
        };
        let model = match Model::parse(mdl, &mdx) {
            Ok(model) => model,
            Err(e) => return self.record("mdl", where_, Err(e)),
        };
        self.model_nodes += model.nodes.len() + model.animations.iter().map(|a| a.nodes.len()).sum::<usize>();
        self.model_animations += model.animations.len();
        for problem in model.check() {
            self.notes.push(format!("{}: {problem}", where_()));
        }
        self.record("mdl", &where_, Ok(()));
        // tsl-formats' writer must give back the same model, in the file's own layout and,
        // for KOTOR I's, converted to KOTOR II's.
        self.record("mdl write", &where_, rewrite_model(&model));
        if model.game == Game::Kotor1 {
            self.record("mdl to k2", &where_, rewrite_model(&model.for_game(Game::Kotor2)));
        }
    }

    fn record(&mut self, format: &'static str, where_: impl FnOnce() -> String, result: Result<()>) {
        let counts = self.parsed.entry(format).or_default();
        match result {
            Ok(()) => counts.0 += 1,
            Err(e) => {
                counts.1 += 1;
                self.failures.push(format!("{}: {e}", where_()));
            }
        }
    }

    /// Parses `data` if it is a format we read; otherwise only counts it. Text formats are
    /// recognised by `restype`, the others by their header.
    fn check(&mut self, where_: impl FnOnce() -> String, data: &[u8], restype: Option<ResType>) {
        self.resources += 1;
        self.bytes += data.len() as u64;
        if data.get(4..8) == Some(b"V3.2") {
            let name = where_();
            match Gff::parse(data) {
                Ok(gff) => {
                    self.record("gff", || name.clone(), Ok(()));
                    let written = gff.write();
                    let same = Gff::parse(&written).is_ok_and(|again| again == gff);
                    let result = if same { Ok(()) } else { Err(Error::Format("written GFF reads back differently".into())) };
                    self.record("gff write", || name.clone(), result);
                    if written == data {
                        self.gff_identical += 1;
                    } else if self.gff_layout_examples.len() < 5 {
                        let at = written.iter().zip(data).position(|(a, b)| a != b).unwrap_or(written.len().min(data.len()));
                        self.gff_layout_examples.push(format!("{name}: first differs at {at:#x} ({} vs {} bytes)", written.len(), data.len()));
                    }
                }
                Err(e) => self.record("gff", || name, Err(e)),
            }
        } else if data.starts_with(b"2DA ") {
            let name = where_();
            let parsed = TwoDA::parse(data);
            if let Ok(table) = &parsed {
                // Written back in the binary form: the same table, and for binary originals
                // the same bytes.
                let result = table.write().and_then(|written| {
                    self.twoda_identical += usize::from(written == data);
                    match TwoDA::parse(&written) {
                        Ok(again) if again.columns == table.columns
                            && again.row_labels == table.row_labels
                            && (0..table.rows()).all(|r| again.row(r) == table.row(r)) => Ok(()),
                        _ => Err(Error::Format("written 2DA reads back differently".into())),
                    }
                });
                self.record("2da write", || name.clone(), result);
            }
            self.record("2da", || name, parsed.map(drop));
        } else if data.starts_with(b"BWM V1.0") {
            let name = where_();
            let result = Walkmesh::parse(data).and_then(|mesh| {
                let written = mesh.write();
                self.bwm_identical += usize::from(written == data);
                match Walkmesh::parse(&written) {
                    Ok(again) if again == mesh => Ok(()),
                    _ => Err(Error::Format("written walkmesh reads back differently".into())),
                }
            });
            // Counted by resource type: .wok, .pwk or .dwk.
            let kind = restype.and_then(ResType::extension).unwrap_or("bwm");
            self.record(kind, || name, result);
        } else if restype == ResType::from_extension("lyt") {
            self.record("lyt", where_, Layout::parse(data).map(drop));
        } else if restype == ResType::from_extension("lip") {
            // The lip-sync files of lips/*.mod (formats/tests/real_lips.rs counts the curves).
            if data.starts_with(b"LIP V1.0") {
                self.record("lip", where_, tsl_formats::lip::Lip::parse(data).map(drop));
            } else {
                self.lips_declined += 1;
            }
        } else if restype == ResType::from_extension("vis") {
            self.record("vis", where_, Visibility::parse(data).map(drop));
        } else if let Some(ext) = restype.and_then(ResType::extension).filter(|e| Texture::TYPES.contains(e)) {
            // Every level's bytes, and the smallest level decoded.
            let result = Texture::parse(ext, data).and_then(|t| t.rgba(0, t.levels() - 1).map(drop));
            self.record(ext, where_, result);
        } else if data.starts_with(b"NCS V1.0") {
            let name = where_();
            self.check_script(|| name.clone(), data);
        }
    }
}

/// Writes a model and reads it back: Ok if it reads as the same model.
fn rewrite_model(model: &Model) -> Result<()> {
    let (mdl, mdx) = model.write()?;
    reads_back(model, &mdl, &mdx)
}

/// Ok if `mdl` and `mdx` read as `model`.
pub(crate) fn reads_back(model: &Model, mdl: &[u8], mdx: &[u8]) -> Result<()> {
    let again = Model::parse(mdl, mdx)?;
    // NaNs never compare equal; the common ones are cheap to set aside, the rest compare
    // equal in debug form.
    if again == *model || without_uv_nans(&again) == without_uv_nans(model) || format!("{again:?}") == format!("{model:?}") {
        return Ok(());
    }
    let node = model
        .nodes
        .iter()
        .chain(model.animations.iter().flat_map(|a| &a.nodes))
        .zip(again.nodes.iter().chain(again.animations.iter().flat_map(|a| &a.nodes)))
        .find(|(a, b)| format!("{a:?}") != format!("{b:?}"))
        .map_or_else(|| "the headers".to_string(), |(a, _)| format!("node {}", a.name));
    Err(Error::Format(format!("written model reads back differently ({node})")))
}

/// The model with NaNs in its meshes' UV animation fields set to 0. Files leave those
/// uninitialised when the animation is off (a third of KOTOR I's models hold a NaN there),
/// and a NaN never compares equal, even to itself.
fn without_uv_nans(model: &Model) -> Model {
    let mut model = model.clone();
    let nodes = model.nodes.iter_mut().chain(model.animations.iter_mut().flat_map(|a| a.nodes.iter_mut()));
    for node in nodes {
        if let Part::Mesh(mesh) = &mut node.part {
            let [u, v] = &mut mesh.uv_direction;
            for value in [u, v, &mut mesh.uv_jitter, &mut mesh.uv_jitter_speed] {
                if value.is_nan() {
                    *value = 0.0;
                }
            }
        }
    }
    model
}

/// Archives up to this size are rebuilt with tsl-formats' ERF writer (the texture packs, at
/// hundreds of MB, are skipped).
const ERF_REWRITE_LIMIT: u64 = 64 << 20;

/// Rebuilds an ERF-family archive with the writer, writes it out, reopens it and compares
/// every resource. Ok(false): not an ERF, or too big to bother.
fn rewrite_erf(archive: &Archive) -> Result<bool> {
    let size = fs::metadata(archive.path())?.len();
    if size > ERF_REWRITE_LIMIT {
        return Ok(false);
    }
    let mut tag = [0u8; 4];
    {
        use std::io::Read;
        let mut f = fs::File::open(archive.path())?;
        if f.read_exact(&mut tag).is_err() {
            return Ok(false);
        }
    }
    if !matches!(&tag, b"ERF " | b"MOD " | b"SAV ") {
        return Ok(false);
    }
    let resources: Vec<_> = archive
        .entries
        .iter()
        .map(|e| Ok((e.resref.clone(), e.restype, archive.read(e)?)))
        .collect::<Result<_>>()?;
    let temp = std::env::temp_dir().join(format!("tsl-erf-{}.tmp", std::process::id()));
    fs::write(&temp, tsl_formats::erf::write(&tag, &resources))?;
    let again = Archive::open(&temp);
    let same = again.map(|again| {
        again.entries.len() == resources.len()
            && again.entries.iter().zip(&resources).all(|(e, r)| {
                e.resref == r.0 && e.restype == r.1 && again.read(e).is_ok_and(|bytes| bytes == r.2)
            })
    });
    let _ = fs::remove_file(&temp);
    if same? { Ok(true) } else { Err(Error::Format("rebuilt archive reads back differently".into())) }
}

pub fn run(install: &Install) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let mut report = Report::default();
    let nwscript = install.bif_resource("nwscript", ResType::from_extension("nss").unwrap())?.ok_or("no nwscript.nss")?;
    let defs = Definitions::parse(&String::from_utf8_lossy(&nwscript))?;
    println!("nwscript.nss: {} engine functions, {} constants", defs.functions.len(), defs.constants.len());
    report.defs = Some(defs);

    let tlk = install.talk_table()?;
    let texts = (0..tlk.len() as u32).filter(|&i| tlk.text(i).is_some_and(|t| !t.is_empty())).count();
    println!("dialog.tlk: {} strings, {texts} with text", tlk.len());

    for bif in &install.bifs {
        check_archive(&mut report, install, bif);
    }
    let mut archives = 0;
    for path in install.archive_paths()? {
        match Archive::open(&path) {
            Ok(archive) => {
                archives += 1;
                check_archive(&mut report, install, &archive);
                let result = rewrite_erf(&archive);
                if !matches!(result, Ok(false)) {
                    report.record("erf write", || path.display().to_string(), result.map(drop));
                }
            }
            Err(e) => report.record("archive", || path.display().to_string(), Err(e)),
        }
    }
    for path in install.override_paths()? {
        let data = fs::read(&path)?;
        let restype = path.extension().and_then(|e| ResType::from_extension(&e.to_string_lossy()));
        report.check(|| path.display().to_string(), &data, restype);
        if restype == ResType::from_extension("mdl") {
            let mdx = fs::read(path.with_extension("mdx")).ok();
            let name = path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            report.check_model(install, || path.display().to_string(), &name, &data, mdx);
        }
    }

    // tsl-resman must return exactly what each BIF holds for every chitin.key resource.
    let mut resman = ResMan::new(&install.root);
    resman.add("HD0:CHITIN", Kind::KeyFile, 0)?;
    for bif in &install.bifs {
        for entry in &bif.entries {
            let where_ = || format!("resman {}", entry.file_name());
            let Some(location) = resman.locate(entry.resref.as_str(), entry.restype) else {
                report.record("resman", where_, Err(Error::Format("not found".into())));
                continue;
            };
            if location.path != bif.path() {
                continue; // the name is in several BIFs; the first key entry wins
            }
            let result = match (read_location(&location), bif.read(entry)) {
                (Ok(ours), Ok(theirs)) if ours == theirs => Ok(()),
                (Ok(_), Ok(_)) => Err(Error::Format("bytes differ".into())),
                (Err(e), _) | (_, Err(e)) => Err(e),
            };
            report.record("resman", where_, result);
        }
    }

    println!(
        "read {} resources ({:.1} GB) from {} BIFs, {archives} archives and override/ in {:.1}s",
        report.resources,
        report.bytes as f64 / 1e9,
        install.bifs.len(),
        start.elapsed().as_secs_f64()
    );
    for (format, (ok, failed)) in &report.parsed {
        println!("  {format:<9} {ok:>6} parsed  {failed:>4} failed");
    }
    let gffs = report.parsed.get("gff").map_or(0, |c| c.0);
    println!("  gff write {:>6} byte-identical to the original", report.gff_identical);
    if report.gff_identical < gffs {
        for example in &report.gff_layout_examples {
            println!("      {example}");
        }
    }
    println!("  bwm write {:>6} byte-identical to the original", report.bwm_identical);
    println!("  2da write {:>6} byte-identical to the original", report.twoda_identical);
    println!("  lip       {:>6} declined by LoadLip (no LIP V1.0 magic), not counted as failures", report.lips_declined);
    println!(
        "  mdl       {} nodes, {} animations; {} with the .mdx found apart from the .mdl",
        report.model_nodes, report.model_animations, report.mdx_apart
    );
    for (outcome, n) in &report.runs {
        println!("  ncs run   {n:>6} {outcome}");
    }
    println!(
        "  ncs run   {} instructions executed, {} stored actions run (at most {} for a script that ended)",
        report.instructions, report.actions_run, report.longest_chain
    );
    for note in report.notes.iter().take(MAX_REPORTED_FAILURES) {
        println!("  NOTE {note}");
    }
    for failure in report.failures.iter().take(MAX_REPORTED_FAILURES) {
        println!("  FAIL {failure}");
    }
    if report.failures.len() > MAX_REPORTED_FAILURES {
        println!("  ... {} more failures", report.failures.len() - MAX_REPORTED_FAILURES);
    }
    if report.failures.is_empty() {
        println!("all resources OK");
        Ok(())
    } else {
        Err(format!("{} failures", report.failures.len()).into())
    }
}

fn check_archive(report: &mut Report, install: &Install, archive: &Archive) {
    let name = archive.path().file_name().map(Path::new).unwrap_or(archive.path()).display().to_string();
    for entry in &archive.entries {
        let where_ = || format!("{name}/{}", entry.file_name());
        match archive.read(entry) {
            Ok(data) => {
                report.check(where_, &data, Some(entry.restype));
                if Some(entry.restype) == ResType::from_extension("mdl") {
                    let mdx = archive.find(entry.resref.as_str(), ResType::from_extension("mdx").unwrap());
                    match mdx.map(|e| archive.read(e)).transpose() {
                        Ok(mdx) => report.check_model(install, where_, entry.resref.as_str(), &data, mdx),
                        Err(e) => report.record("mdl", where_, Err(e)),
                    }
                }
            }
            Err(e) => report.record("read", where_, Err(e)),
        }
    }
}
