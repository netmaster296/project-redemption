//! Where the renderer's data comes from: a resource manager set up the way the game's is
//! with a module loaded, and caches of the models and textures read through it.
//!
//! Textures are found the way picks among a name's types: the first source
//! tier that has any of them wins (override/, then RIMs, then ERFs such as the texture pack
//! then chitin.key), and within a tier TPC beats DDS beats TGA. A texture without TXI text
//! of its own takes a separate name.txi.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tsl_formats::mdl::Model;
use tsl_formats::texture::Texture;
use tsl_formats::twoda::TwoDA;
use tsl_formats::txi::Txi;
use tsl_formats::{ResType, Result};

use crate::area::err as bad;
use tsl_resman::{Kind, ResMan};

/// The texture pack the game loads for "Texture Quality" (swpc_tex_tpa is the highest).
pub const DEFAULT_TEXTURE_PACK: &str = "swpc_tex_tpa";

pub fn restype(ext: &str) -> ResType {
    ResType::from_extension(ext).unwrap_or_else(|| panic!("an extension in ResType's table: {ext}"))
}

/// A texture as the renderer uses it: the image and its options.
pub struct LoadedTexture {
    pub name: String,
    /// Whether any pixel of the largest level is less than opaque (decided once at load).
    pub has_alpha: bool,
    /// internal field as the game's build leaves it, the key its texture registry is sorted by
    /// (room_gob::texture_alpha_mean).
    pub alpha_mean: f32,
    pub texture: Texture,
    pub txi: Txi,
}

impl std::fmt::Debug for LoadedTexture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LoadedTexture({}, {}x{})", self.name, self.texture.width, self.texture.height)
    }
}

pub struct Resources {
    pub resman: ResMan,
    pub module: Option<String>,
    models: HashMap<String, Option<Rc<Model>>>,
    textures: HashMap<String, Option<Rc<LoadedTexture>>>,
    tables: HashMap<String, Option<Rc<TwoDA>>>,
    /// The same tables as the game's C2DA reads them (tsl-world's C2da: appearance.rs's dressing).
    c2das: HashMap<String, Option<Rc<tsl_world::c2da::C2da>>>,
    /// Names asked for and not found, for the summary.
    pub missing: Vec<String>,
    /// The save's module state (CURRENTGAME:<module>, the .sav in SAVEGAME.sav), the area's
    /// .are and module.ifo as the save holds them: see `mount_saved_module`.
    saved: Vec<(String, ResType, Vec<u8>)>,
    /// The install folder, and its dialog.tlk once something asks for a string.
    root: PathBuf,
    tlk: OnceCell<Option<tsl_formats::tlk::Tlk>>,
    /// Opt-in Project Redemption animation pack registry (`None` = 1:1 Vanilla mode by default).
    anim_packs: Option<tsl_anim::ClipPackRegistry>,
}

impl Resources {
    /// Sources as the game has them with `module` loaded: chitin.key, the texture pack,
    /// the module (its .mod, or its .rim, _s.rim and _dlg.erf), and override/. A KOTOR I
    /// install (rims/global.rim) works too: its modules use the same layout.
    /// The install folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn new(root: &Path, module: Option<&str>, texture_pack: &str) -> Result<Resources> {
        let mut resman = ResMan::new(root);
        resman.add("HD0:CHITIN", Kind::KeyFile, 0)?;
        if root.join("TexturePacks").join(format!("{texture_pack}.erf")).is_file() {
            resman.add(&format!("TEXTUREPACKS:{texture_pack}"), Kind::Encapsulated, 2)?;
        }
        if root.join("TexturePacks").join("swpc_tex_gui.erf").is_file() {
            resman.add("TEXTUREPACKS:swpc_tex_gui", Kind::Encapsulated, 2)?;
        }
        // KOTOR I keeps its global RIM in rims/ (RIMS:GLOBAL in its executable).
        if root.join("rims").join("global.rim").is_file() {
            resman.add("RIMS:global", Kind::Image, 0)?;
        }
        // A module in an overlay folder (redemption --resources) replaces the install's.
        let overlay = module.and_then(tsl_resman::overlay_module);
        if let Some(name) = &overlay {
            resman.add(name, Kind::Encapsulated, 2)?;
        } else if let Some(module) = module {
            let folder = root.join("modules");
            let exists = |name: String| folder.join(name).is_file();
            if exists(format!("{module}.mod")) {
                resman.add(&format!("MODULES:{module}"), Kind::Encapsulated, 2)?;
            } else if exists(format!("{module}.rim")) {
                resman.add(&format!("MODULES:{module}"), Kind::Image, 0)?;
                if exists(format!("{module}_s.rim")) {
                    resman.add(&format!("MODULES:{module}_s"), Kind::Image, 0)?;
                }
                if exists(format!("{module}_dlg.erf")) {
                    resman.add(&format!("MODULES:{module}_dlg"), Kind::Encapsulated, 2)?;
                }
            } else {
                return Err(bad(format!("no module {module} (.mod or .rim) in {}", folder.display())));
            }
        }
        resman.add("OVERRIDE:", Kind::Directory, 0)?;
        tsl_resman::add_overlay_overrides(&mut resman)?;
        Ok(Resources {
            resman,
            module: module.map(str::to_string),
            models: HashMap::new(),
            textures: HashMap::new(),
            tables: HashMap::new(),
            c2das: HashMap::new(),
            missing: Vec::new(),
            saved: Vec::new(),
            root: root.to_path_buf(),
            tlk: OnceCell::new(),
            anim_packs: None,
        })
    }

    /// Current animation mode (`CombatAnimMode::Vanilla` by default).
    pub fn anim_mode(&self) -> tsl_anim::CombatAnimMode {
        self.anim_packs.as_ref().map_or(tsl_anim::CombatAnimMode::Vanilla, tsl_anim::ClipPackRegistry::mode)
    }

    /// The mounted Redeemed clip-pack registry, if configured.
    pub fn anim_packs(&self) -> Option<&tsl_anim::ClipPackRegistry> {
        self.anim_packs.as_ref()
    }

    /// Configures an opt-in Redeemed clip-pack & 2DA patch registry. Passing a `Vanilla`
    /// registry clears any active overlay and restores 1:1 vanilla behavior.
    pub fn set_anim_packs(&mut self, registry: tsl_anim::ClipPackRegistry) {
        self.tables.clear();
        self.c2das.clear();
        self.anim_packs = if registry.mode().is_redeemed() { Some(registry) } else { None };
    }

    /// Returns a clone of the mounted Redeemed animation pack registry, if any.
    pub fn anim_packs_cloned(&self) -> Option<tsl_anim::ClipPackRegistry> {
        self.anim_packs.clone()
    }

    /// Discovers `redeemed_anim.toml` manifests inside registered `--resources` overlays and
    /// activates [`tsl_anim::CombatAnimMode::Redeemed`] when at least one manifest is present.
    /// Returns the number of loaded manifests (never called implicitly in Vanilla mode).
    pub fn enable_redeemed_overlays(&mut self) -> Result<usize> {
        let overlays = tsl_resman::overlays();
        let manifests = tsl_anim::PackManifest::discover_in_overlays(&overlays)
            .map_err(|e| bad(format!("redeemed_anim.toml: {e}")))?;
        if manifests.is_empty() {
            return Ok(0);
        }
        let mut registry = tsl_anim::ClipPackRegistry::redeemed();
        for manifest in &manifests {
            registry.register_manifest(manifest).map_err(|e| bad(format!("redeemed_anim.toml: {e}")))?;
        }
        self.set_anim_packs(registry);
        Ok(manifests.len())
    }

    /// Loads a model directly from a filesystem path (`.mdl` + optional sibling `.mdx`),
    /// cached under its lowercase model name without touching the game install.
    pub fn load_model_file(&mut self, path: &Path) -> Option<Rc<Model>> {
        let mdl = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("model {}: {e}", path.display());
                return None;
            }
        };
        let mdx = std::fs::read(path.with_extension("mdx")).unwrap_or_default();
        let mut model = match Model::load(&mdl, &mdx) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("model {}: {e}", path.display());
                return None;
            }
        };
        crate::model_seams::weld_model(&mut model, &mdl, &mdx);
        let key = model.name.to_ascii_lowercase();
        let rc = Rc::new(model);
        self.models.insert(key, Some(rc.clone()));
        Some(rc)
    }

    /// A loaded save's module state mounted the way the game mounts it. CSWSModule's
    /// AddModuleResources finds `<module>.sav` in CURRENTGAME: and the resource
    /// loader job registers it last, "CURRENTGAME:<module>", as an encapsulated
    /// source of class 2 (flag 4). A new source goes to the front of its list, so for a
    /// lookup (`ResMan::search_order`: directories, class 1 archives, RIMs, class 2 archives
    /// then the key files) the saved state wins over the module's.mod, the texture packs
    /// and the key files, and loses to override/ and to a module's RIMs. This keeps the
    /// state's.are and module.ifo (the area's lighting and fog are the saved ones: 601DAN's
    /// save holds fog 50..300 where the install's.are has 25..200) and answers `read` with
    /// them under that rule. Other resources are not mounted (the objects come from the.git
    /// through tsl-world).
    pub fn mount_saved_module(&mut self, state: &tsl_formats::save::ModuleState) {
        self.saved.clear();
        for entry in &state.erf.entries {
            if entry.restype != restype("are") && entry.restype != restype("ifo") {
                continue;
            }
            if let Ok(data) = state.erf.read(entry) {
                self.saved.push((entry.resref.as_str().to_ascii_lowercase(), entry.restype, data.to_vec()));
            }
        }
    }

    /// `mount_saved_module` for the module the save was made in, when SAVEGAME.sav holds one (an
    /// autosave made on the way into a module doesn't).
    pub fn mount_save(&mut self, save: &tsl_formats::save::Save) {
        if let Ok(Some(state)) = save.current_module() {
            self.mount_saved_module(&state);
        }
    }

    /// A dialog.tlk string (Windows-1252 decoded; empty when there is none).
    pub fn talk_text(&self, strref: u32) -> String {
        let tlk = self.tlk.get_or_init(|| tsl_formats::tlk::Tlk::parse(std::fs::read(self.root.join("dialog.tlk")).ok()?).ok());
        tlk.as_ref().and_then(|t| t.text(strref & 0x00ff_ffff)).unwrap_or_default()
    }

    pub fn read(&self, name: &str, ext: &str) -> Result<Option<Vec<u8>>> {
        let rt = restype(ext);
        if !self.saved.is_empty() {
            let lower = name.to_ascii_lowercase();
            if let Some((_, _, data)) = self.saved.iter().find(|(n, t, _)| *t == rt && *n == lower) {
                // CURRENTGAME: is class 2: it beats other class 2 archives and the key files
                // but not override/, class 1 archives or RIMs.
                let beaten = self.resman.lookup(name, rt, |_| true).is_some_and(|s| match s.kind {
                    Kind::Directory | Kind::Image => true,
                    Kind::Encapsulated => s.class == 1,
                    Kind::KeyFile => false,
                });
                if !beaten {
                    return Ok(Some(data.clone()));
                }
            }
        }
        self.resman.read(name, rt)
    }

    /// A binary model and its MDX.
    pub fn model(&mut self, name: &str) -> Option<Rc<Model>> {
        let key = name.to_ascii_lowercase();
        if let Some(cached) = self.models.get(&key) {
            return cached.clone();
        }
        let loaded = (|| -> Result<Option<Model>> {
            let Some(mdl) = self.read(&key, "mdl")? else { return Ok(None) };
            let mdx = self.read(&key, "mdx")?.unwrap_or_default();
            let mut model = Model::load(&mdl, &mdx)?;
            // NewCAurObject's seam weld, once per model here.
            crate::model_seams::weld_model(&mut model, &mdl, &mdx);
            Ok(Some(model))
        })();
        let model = match loaded {
            Ok(Some(model)) => Some(Rc::new(model)),
            Ok(None) => {
                self.missing.push(format!("{key}.mdl"));
                None
            }
            Err(e) => {
                eprintln!("model {key}: {e}");
                None
            }
        };
        self.models.insert(key, model.clone());
        model
    }

    /// The model and its supermodels, nearest first (for animations).
    ///
    /// In default `Vanilla` mode (`anim_packs` absent or `Vanilla`), this follows the exact
    /// original `model.supermodel` chain unchanged. When an opt-in `Redeemed` clip-pack
    /// registry is configured, matching additive clip-packs splice immediately ahead of their
    /// `attach_before` supermodels (priority descending, deduplicated).
    pub fn model_chain(&mut self, name: &str) -> Vec<Rc<Model>> {
        let mut chain: Vec<Rc<Model>> = Vec::new();
        let mut next = Some(name.to_string());
        while let Some(name) = next.take() {
            if chain.len() > 16 || chain.iter().any(|m| m.name.eq_ignore_ascii_case(&name)) {
                break;
            }
            let Some(model) = self.model(&name) else { break };
            next = model.supermodel.clone();
            chain.push(model);
        }
        let Some(registry) = self.anim_packs.clone().filter(|r| r.mode().is_redeemed()) else {
            return chain;
        };
        registry.splice_chain(chain, |pack| match &pack.file {
            Some(path) => self.load_model_file(path),
            None => self.model(&pack.mdl),
        })
    }

    /// Cumulative `animation_scale` per model in `chain`, matching `the game`
    /// and treating spliced Redeemed clip-packs as transparent `1.0` scale links.
    pub fn model_chain_scales(&self, chain: &[Rc<Model>]) -> Vec<f32> {
        match &self.anim_packs {
            Some(registry) if registry.mode().is_redeemed() => registry.chain_animation_scales(chain),
            _ => {
                let refs: Vec<&Model> = chain.iter().map(Rc::as_ref).collect();
                tsl_anim::plain_chain_animation_scales(&refs)
            }
        }
    }

    pub fn table(&mut self, name: &str) -> Option<Rc<TwoDA>> {
        let key = name.to_ascii_lowercase();
        if let Some(cached) = self.tables.get(&key) {
            return cached.clone();
        }
        let patches: Vec<tsl_anim::TwoDaPatch> =
            self.anim_packs.as_ref().map(|r| r.active_patches().to_vec()).unwrap_or_default();
        let table = self
            .read(&key, "2da")
            .ok()
            .flatten()
            .and_then(|d| {
                let mut twoda = TwoDA::parse(&d).ok()?;
                if !patches.is_empty()
                    && let Err(e) = tsl_anim::apply_patches_to_twoda(&mut twoda, &key, &patches)
                {
                    eprintln!("2da patch {key}: {e}");
                }
                Some(twoda)
            })
            .map(Rc::new);
        self.tables.insert(key, table.clone());
        table
    }

    /// The 2DA `name` as the game's C2DA holds it (tsl-world's C2da), or None.
    pub fn c2da(&mut self, name: &str) -> Option<Rc<tsl_world::c2da::C2da>> {
        let key = name.to_ascii_lowercase();
        if let Some(cached) = self.c2das.get(&key) {
            return cached.clone();
        }
        let patches: Vec<tsl_anim::TwoDaPatch> =
            self.anim_packs.as_ref().map(|r| r.active_patches().to_vec()).unwrap_or_default();
        let table = self
            .read(&key, "2da")
            .ok()
            .flatten()
            .and_then(|d| {
                let bytes = if patches.is_empty() {
                    d
                } else {
                    match tsl_anim::apply_patches_to_bytes(&d, &key, &patches) {
                        Ok((patched, _)) => patched,
                        Err(e) => {
                            eprintln!("2da patch {key}: {e}");
                            d
                        }
                    }
                };
                tsl_world::c2da::C2da::load(&bytes).ok()
            })
            .map(Rc::new);
        self.c2das.insert(key, table.clone());
        table
    }

    /// Returns a cached custom runtime texture (`key`) if already loaded, without constructing it.
    pub fn cached_texture(&self, key: &str) -> Option<Rc<LoadedTexture>> {
        self.textures.get(&key.to_ascii_lowercase()).and_then(|v| v.clone())
    }

    /// Inserts a pre-built runtime `LoadedTexture` into the `Resources` cache under `key`.
    pub fn insert_custom_texture(&mut self, key: &str, tex: LoadedTexture) -> Rc<LoadedTexture> {
        let rc = Rc::new(tex);
        self.textures.insert(key.to_ascii_lowercase(), Some(rc.clone()));
        rc
    }

    /// Returns an already-cached `Model` by name without hitting disk.
    pub fn cached_model(&self, name: &str) -> Option<Rc<Model>> {
        self.models.get(&name.to_ascii_lowercase()).and_then(|v| v.clone())
    }

    /// Pre-loads and seam-welds unique `.mdl`/`.mdx` models in parallel across CPU cores while
    /// preserving exact `ResMan` lookup precedence (`saved` entries are skipped for main-thread read).
    pub fn preload_models(&mut self, names: &[String]) {
        use std::collections::HashSet;
        let mdl_rt = restype("mdl");
        let mdx_rt = restype("mdx");
        let mut seen: HashSet<String> = HashSet::with_capacity(names.len());
        let mut jobs: Vec<(String, tsl_resman::Location, Option<tsl_resman::Location>)> = Vec::new();
        for raw in names {
            let key = raw.trim().to_ascii_lowercase();
            if key.is_empty() || self.models.contains_key(&key) || !seen.insert(key.clone()) {
                continue;
            }
            if !self.saved.is_empty()
                && self.saved.iter().any(|(n, rt, _)| (*rt == mdl_rt || *rt == mdx_rt) && *n == key)
            {
                continue;
            }
            let Some(mdl_loc) = self.resman.locate(&key, mdl_rt) else {
                continue;
            };
            let mdx_loc = self.resman.locate(&key, mdx_rt);
            jobs.push((key, mdl_loc, mdx_loc));
        }
        if jobs.is_empty() {
            return;
        }
        let workers = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2)
            .clamp(2, 8)
            .min(jobs.len())
            .max(1);
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let mut loaded: Vec<(String, Option<Model>)> = Vec::with_capacity(jobs.len());
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let jobs = &jobs;
                    let next_idx = &next_idx;
                    s.spawn(move || {
                        let mut reader = ArchiveReader::new();
                        let mut out = Vec::new();
                        loop {
                            let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= jobs.len() {
                                break;
                            }
                            let (key, mdl_loc, mdx_loc) = &jobs[idx];
                            let res = (|| -> Result<Model> {
                                let mdl = reader.read_location(mdl_loc)?;
                                let mdx = match mdx_loc {
                                    Some(loc) => reader.read_location(loc)?,
                                    None => Vec::new(),
                                };
                                let mut model = Model::load(&mdl, &mdx)?;
                                crate::model_seams::weld_model(&mut model, &mdl, &mdx);
                                Ok(model)
                            })();
                            match res {
                                Ok(m) => out.push((key.clone(), Some(m))),
                                Err(e) => {
                                    eprintln!("model {key}: {e}");
                                    out.push((key.clone(), None));
                                }
                            }
                        }
                        out
                    })
                })
                .collect();
            for h in handles {
                if let Ok(part) = h.join() {
                    loaded.extend(part);
                }
            }
        });
        for (key, model) in loaded {
            self.models.insert(key, model.map(Rc::new));
        }
    }

    /// Pre-loads and parses unique textures (TPC/DDS/TGA + TXI + `alpha_mean`) in parallel across
    /// CPU cores while preserving exact `ResMan` tier precedence.
    pub fn preload_textures(&mut self, names: &[String]) {
        use std::collections::HashSet;
        let tier = |kind: Kind| match kind {
            Kind::Directory => 0usize,
            Kind::Image => 1,
            Kind::Encapsulated => 2,
            Kind::KeyFile => 3,
        };
        let txi_rt = restype("txi");
        let mut seen: HashSet<String> = HashSet::with_capacity(names.len());
        let mut jobs: Vec<(String, &'static str, tsl_resman::Location, Option<tsl_resman::Location>)> = Vec::new();
        for raw in names {
            let key = raw.trim().to_ascii_lowercase();
            if key.is_empty()
                || key == "null"
                || self.textures.contains_key(&key)
                || redemption_runtime_texture_file(&key).is_some()
                || !seen.insert(key.clone())
            {
                continue;
            }
            if !self.saved.is_empty() && self.saved.iter().any(|(n, _, _)| *n == key) {
                continue;
            }
            let mut best: Option<(usize, usize, &'static str, tsl_resman::Location)> = None;
            for (order, &ext) in Texture::TYPES.iter().enumerate() {
                let rt = restype(ext);
                if let Some(source) = self.resman.lookup(&key, rt, |_| true) {
                    let rank = (tier(source.kind), order);
                    if best.as_ref().is_none_or(|(t, o, _, _)| rank < (*t, *o))
                        && let Some(loc) = source.locate(&key, rt)
                    {
                        best = Some((rank.0, rank.1, ext, loc));
                    }
                }
            }
            let Some((_, _, ext, loc)) = best else {
                continue;
            };
            let txi_loc = self.resman.locate(&key, txi_rt);
            jobs.push((key, ext, loc, txi_loc));
        }
        if jobs.is_empty() {
            return;
        }
        let workers = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2)
            .clamp(2, 8)
            .min(jobs.len())
            .max(1);
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let mut loaded: Vec<(String, Option<LoadedTexture>)> = Vec::with_capacity(jobs.len());
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let jobs = &jobs;
                    let next_idx = &next_idx;
                    s.spawn(move || {
                        let mut reader = ArchiveReader::new();
                        let mut out = Vec::new();
                        loop {
                            let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= jobs.len() {
                                break;
                            }
                            let (key, ext, loc, txi_loc) = &jobs[idx];
                            let res = (|| -> Result<LoadedTexture> {
                                let data = reader.read_location(loc)?;
                                let texture = Texture::parse(ext, &data)?;
                                let txi = match &texture.txi {
                                    Some(text) => Txi::parse(text),
                                    None => match txi_loc {
                                        Some(tloc) => {
                                            let bytes = reader.read_location(tloc)?;
                                            Txi::parse(&tsl_formats::text::decode(&bytes))
                                        }
                                        None => Txi::default(),
                                    },
                                };
                                let has_alpha = texture_uses_alpha_fast(&texture);
                                let alpha_mean = crate::room_gob::texture_alpha_mean(ext, &texture, &txi);
                                Ok(LoadedTexture { name: key.clone(), has_alpha, alpha_mean, texture, txi })
                            })();
                            match res {
                                Ok(tex) => out.push((key.clone(), Some(tex))),
                                Err(e) => {
                                    eprintln!("texture {key}: {e}");
                                    out.push((key.clone(), None));
                                }
                            }
                        }
                        out
                    })
                })
                .collect();
            for h in handles {
                if let Ok(part) = h.join() {
                    loaded.extend(part);
                }
            }
        });
        for (key, tex) in loaded {
            self.textures.insert(key, tex.map(Rc::new));
        }
    }

    /// Returns a cached custom runtime texture (`key`), building it once via `make` when absent.
    pub fn custom_texture(&mut self, key: &str, make: impl FnOnce(&mut Resources) -> Option<LoadedTexture>) -> Option<Rc<LoadedTexture>> {
        let lower = key.to_ascii_lowercase();
        if let Some(cached) = self.textures.get(&lower) {
            return cached.clone();
        }
        let made = make(self).map(Rc::new);
        self.textures.insert(lower, made.clone());
        made
    }

    /// The texture `name` as the game would load it, or None.
    pub fn texture(&mut self, name: &str) -> Option<Rc<LoadedTexture>> {
        let key = name.to_ascii_lowercase();
        if key.is_empty() || key == "null" {
            return None;
        }
        if let Some(cached) = self.textures.get(&key) {
            return cached.clone();
        }
        let loaded = self.load_texture(&key);
        let texture = match loaded {
            Ok(Some(t)) => Some(Rc::new(t)),
            Ok(None) => {
                self.missing.push(format!("{key} (texture)"));
                None
            }
            Err(e) => {
                eprintln!("texture {key}: {e}");
                None
            }
        };
        self.textures.insert(key, texture.clone());
        texture
    }

    fn load_texture(&self, name: &str) -> Result<Option<LoadedTexture>> {
        // Project Redemption runtime texture override for the Exile's Clone Wars Jedi General
        // Armored Robes (`pfbm99` / `pmbm99`) and Undivided Force medallion (`pr_iundiv`),
        // cleanly bypassing vanilla game files on disk.
        if let Some(tga_bytes) = load_redemption_runtime_texture(name) {
            let texture = Texture::parse("tga", &tga_bytes)?;
            let txi = Txi::default();
            let has_alpha = texture_uses_alpha_fast(&texture);
            let alpha_mean = crate::room_gob::texture_alpha_mean("tga", &texture, &txi);
            return Ok(Some(LoadedTexture { name: name.to_string(), has_alpha, alpha_mean, texture, txi }));
        }
        // Source tiers in order: CExoResMan::Exists reports the source kind.
        let tier = |kind: Kind| match kind {
            Kind::Directory => 0,
            Kind::Image => 1,
            Kind::Encapsulated => 2,
            Kind::KeyFile => 3,
        };
        let mut best: Option<(usize, usize, &str)> = None;
        for (order, ext) in Texture::TYPES.iter().enumerate() {
            if let Some(source) = self.resman.lookup(name, restype(ext), |_| true) {
                let rank = (tier(source.kind), order);
                if best.is_none_or(|(t, o, _)| rank < (t, o)) {
                    best = Some((rank.0, rank.1, ext));
                }
            }
        }
        let Some((_, _, ext)) = best else { return Ok(None) };
        let data = self.read(name, ext)?.ok_or_else(|| bad("texture vanished"))?;
        let texture = Texture::parse(ext, &data)?;
        let txi = match &texture.txi {
            Some(text) => Txi::parse(text),
            None => match self.read(name, "txi")? {
                Some(bytes) => Txi::parse(&tsl_formats::text::decode(&bytes)),
                None => Txi::default(),
            },
        };
        let has_alpha = texture_uses_alpha_fast(&texture);
        let alpha_mean = crate::room_gob::texture_alpha_mean(ext, &texture, &txi);
        Ok(Some(LoadedTexture { name: name.to_string(), has_alpha, alpha_mean, texture, txi }))
    }
}

/// Per-worker short-lived archive file-handle cache used inside parallel preload scopes
/// (`preload_models`, `preload_textures`, `area::world_rules`). Dropped immediately when
/// the scope ends so no archive handles are ever held open across runtime saves.
pub(crate) struct ArchiveReader {
    files: HashMap<PathBuf, (std::fs::File, u64)>,
}

impl ArchiveReader {
    pub(crate) fn new() -> Self {
        Self { files: HashMap::new() }
    }

    pub(crate) fn read_location(&mut self, loc: &tsl_resman::Location) -> Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        match loc.size {
            None => Ok(std::fs::read(&loc.path)?),
            Some(size) => {
                let (file, file_len) = match self.files.entry(loc.path.clone()) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let f = std::fs::File::open(&loc.path)?;
                        let len = f.metadata()?.len();
                        e.insert((f, len))
                    }
                };
                let end = loc
                    .offset
                    .checked_add(u64::from(size))
                    .ok_or_else(|| bad("archive span overflow"))?;
                if end > *file_len {
                    return Err(bad(format!(
                        "{}: span {}..{} exceeds file length {}",
                        loc.path.display(),
                        loc.offset,
                        end,
                        *file_len
                    )));
                }
                file.seek(SeekFrom::Start(loc.offset))?;
                let mut buf = vec![0u8; size as usize];
                file.read_exact(&mut buf)?;
                Ok(buf)
            }
        }
    }
}

/// Zero-allocation fast equivalent of `Texture::uses_alpha()`, scanning compressed DXT1/DXT3/DXT5
/// and uncompressed RGBA/BGRA mip-0 data in place without decoding RGB pixels or allocating.
pub(crate) fn texture_uses_alpha_fast(tex: &Texture) -> bool {
    use tsl_formats::texture::PixelFormat;
    if !tex.format.has_alpha() || tex.width == 0 || tex.height == 0 {
        return false;
    }
    let Some(data) = tex.layers.first().and_then(|l| l.first()) else {
        return false;
    };
    let (w, h) = (tex.width as usize, tex.height as usize);
    let Some(need) = tex.format.checked_level_size(tex.width, tex.height) else {
        return false;
    };
    if data.len() < need {
        return false;
    }
    let slice = &data[..need];
    match tex.format {
        PixelFormat::Grey | PixelFormat::Rgb | PixelFormat::Dxt1Rgb => false,
        PixelFormat::Rgba | PixelFormat::Bgra => slice.as_chunks::<4>().0.iter().any(|px| px[3] < 255),
        PixelFormat::Dxt1 => {
            let blocks_x = w.div_ceil(4);
            let aligned = (w & 3) == 0 && (h & 3) == 0;
            for (i, block) in slice.chunks_exact(8).enumerate() {
                let c0 = u16::from_le_bytes([block[0], block[1]]);
                let c1 = u16::from_le_bytes([block[2], block[3]]);
                if c0 > c1 {
                    continue;
                }
                let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
                if (bits & (bits >> 1) & 0x5555_5555) == 0 {
                    continue;
                }
                if aligned {
                    return true;
                }
                let bx = (i % blocks_x) * 4;
                let by = (i / blocks_x) * 4;
                if bx + 3 < w && by + 3 < h {
                    return true;
                }
                for t in 0..16 {
                    if ((bits >> (2 * t)) & 3) == 3 && bx + (t & 3) < w && by + (t >> 2) < h {
                        return true;
                    }
                }
            }
            false
        }
        PixelFormat::Dxt3 => {
            let blocks_x = w.div_ceil(4);
            let aligned = (w & 3) == 0 && (h & 3) == 0;
            for (i, block) in slice.chunks_exact(16).enumerate() {
                let alpha = u64::from_le_bytes(block[0..8].try_into().unwrap());
                if alpha == u64::MAX {
                    continue;
                }
                if aligned {
                    return true;
                }
                let bx = (i % blocks_x) * 4;
                let by = (i / blocks_x) * 4;
                if bx + 3 < w && by + 3 < h {
                    return true;
                }
                for t in 0..16 {
                    if ((alpha >> (4 * t)) & 0xf) < 0xf && bx + (t & 3) < w && by + (t >> 2) < h {
                        return true;
                    }
                }
            }
            false
        }
        PixelFormat::Dxt5 => {
            let blocks_x = w.div_ceil(4);
            let aligned = (w & 3) == 0 && (h & 3) == 0;
            for (i, block) in slice.chunks_exact(16).enumerate() {
                let (a0, a1) = (block[0] as u32, block[1] as u32);
                let mut bits = 0u64;
                for (k, &b) in block[2..8].iter().enumerate() {
                    bits |= (b as u64) << (8 * k);
                }
                let bx = (i % blocks_x) * 4;
                let by = (i / blocks_x) * 4;
                let inside = aligned || (bx + 3 < w && by + 3 < h);
                if a0 == 255 && a1 == 255 {
                    if bits == 0 {
                        continue;
                    }
                    for t in 0..16 {
                        if ((bits >> (3 * t)) & 7) == 6 && (inside || (bx + (t & 3) < w && by + (t >> 2) < h)) {
                            return true;
                        }
                    }
                    continue;
                }
                let palette: [u8; 8] = std::array::from_fn(|idx| {
                    let idx = idx as u32;
                    match idx {
                        0 => a0 as u8,
                        1 => a1 as u8,
                        _ if a0 > a1 => ((a0 * (8 - idx) + a1 * (idx - 1)) / 7) as u8,
                        2..=5 => ((a0 * (6 - idx) + a1 * (idx - 1)) / 5) as u8,
                        6 => 0,
                        _ => 255,
                    }
                });
                for t in 0..16 {
                    if palette[((bits >> (3 * t)) & 7) as usize] < 255
                        && (inside || (bx + (t & 3) < w && by + (t >> 2) < h))
                    {
                        return true;
                    }
                }
            }
            false
        }
    }
}

/// Returns all candidate Project Redemption Malachor V media/texture asset directories in priority
/// order (v20/v19 first, falling back to v8 -> v2) without mutating the KOTOR II install folder.
pub fn malachor_media_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["PR_MALACHOR_MEDIA_DIR", "PR_MALACHOR_FRAMES_DIR"] {
        if let Ok(p) = std::env::var(var) {
            let pb = PathBuf::from(p);
            if pb.is_dir() && !dirs.contains(&pb) {
                dirs.push(pb);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for rel in [
            "assets/malachor",
            "../../assets/malachor",
            "malachor",
            "malachor_v20",
            "assets/malachor_v20",
            "../../assets/malachor_v20",
            "malachor_v19",
            "assets/malachor_v19",
            "../../assets/malachor_v19",
            "malachor_v8",
            "assets/malachor_v8",
            "../../assets/malachor_v8",
            "malachor_v7",
            "assets/malachor_v7",
            "../../assets/malachor_v7",
            "malachor_v6",
            "assets/malachor_v6",
            "../../assets/malachor_v6",
            "malachor_v5",
            "assets/malachor_v5",
            "../../assets/malachor_v5",
            "malachor_v4",
            "assets/malachor_v4",
            "../../assets/malachor_v4",
            "malachor_v3",
            "assets/malachor_v3",
            "../../assets/malachor_v3",
            "malachor_v2",
            "assets/malachor_v2",
            "../../assets/malachor_v2",
        ] {
            let cand = dir.join(rel);
            if cand.is_dir() && !dirs.contains(&cand) {
                dirs.push(cand);
            }
        }
    }
    for dev in [
        r"C:\Users\Jack\project-redemption\assets\malachor",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\2766aef5-3b35-40e0-bbcb-85005f7ca36f\scratch\malachor_v19",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v8",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v7",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v6",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v5",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v4",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\5d2c7c5a-a901-4e5b-a16f-d305af76e54c\scratch\malachor_v3",
        r"C:\Users\Jack\.gemini\antigravity-cli\brain\64278234-b8a5-4b3f-93cc-2ceac16e0761\scratch\malachor_v2",
    ] {
        let pb = PathBuf::from(dev);
        if pb.is_dir() && !dirs.contains(&pb) {
            dirs.push(pb);
        }
    }
    dirs
}

/// Discovers the highest-priority Project Redemption Malachor V media/texture asset directory.
pub fn malachor_media_dir() -> Option<PathBuf> {
    malachor_media_dirs().into_iter().next()
}

/// Finds a file by relative path across all candidate Malachor V media directories (v20/v19 -> v2).
pub fn find_malachor_media_file(rel: &str) -> Option<PathBuf> {
    malachor_media_dirs()
        .into_iter()
        .map(|d| d.join(rel))
        .find(|p| p.is_file())
}

/// Finds a custom drop-in dialogue voice-over WAV (`voices/<resref>.wav`) across Malachor media dirs.
pub fn find_malachor_voice_wav(resref: &str) -> Option<PathBuf> {
    let low = resref.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    find_malachor_media_file(&format!("voices/{low}.wav"))
}

/// Finds a matching binary KOTOR II `LIP V1.0` file (`voices/<resref>.lip`) across Malachor media dirs.
pub fn find_malachor_voice_lip(resref: &str) -> Option<PathBuf> {
    let low = resref.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    find_malachor_media_file(&format!("voices/{low}.lip"))
}

/// Returns all candidate `pack/ui/` directories in priority order for Project Redemption
/// runtime UI textures (`pr_align_{light,dark,purple}.tga`, `pr_rep_flag_{pos,neg}.tga`).
pub fn pack_ui_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_if_dir = |p: PathBuf| {
        if p.is_dir() && !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(pack) = crate::discover_pack_dir() {
        push_if_dir(pack.join("ui"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for rel in ["pack/ui", "../pack/ui", "../../pack/ui", "../../../pack/ui"] {
            push_if_dir(dir.join(rel));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        push_if_dir(cwd.join("pack").join("ui"));
        push_if_dir(cwd.join("..").join("pack").join("ui"));
    }
    push_if_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("ui"),
    );
    dirs
}

/// Finds a UI texture file relative to `pack/ui/` across all discovered pack directories.
pub fn find_pack_ui_file(rel: &str) -> Option<PathBuf> {
    pack_ui_dirs()
        .into_iter()
        .map(|d| d.join(rel))
        .find(|p| p.is_file())
}

fn redemption_runtime_texture_file(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "pfbm99" | "pmbm99" => Some("pr_exile_general_robe.tga"),
        "pr_align_light" => Some("pr_align_light.tga"),
        "pr_align_dark" => Some("pr_align_dark.tga"),
        "pr_align_purple" => Some("pr_align_purple.tga"),
        "pr_iundiv" => Some("pr_iundiv.tga"),
        "pr_rep_flag_pos" => Some("pr_rep_flag_pos.tga"),
        "pr_rep_flag_neg" => Some("pr_rep_flag_neg.tga"),
        "pr_feat_brawler" => Some("pr_feat_brawler.tga"),
        "pr_feat_tact_prec" => Some("pr_feat_tact_prec.tga"),
        _ => None,
    }
}

fn find_redemption_runtime_texture_path(name: &str) -> Option<PathBuf> {
    match name.to_ascii_lowercase().as_str() {
        "pr_align_light" => find_pack_ui_file("pr_align_light.tga"),
        "pr_align_dark" => find_pack_ui_file("pr_align_dark.tga"),
        "pr_align_purple" | "pr_iundiv" => find_pack_ui_file("pr_align_purple.tga")
            .or_else(|| find_malachor_media_file("pr_iundiv.tga")),
        "pr_rep_flag_pos" => find_pack_ui_file("pr_rep_flag_pos.tga"),
        "pr_rep_flag_neg" => find_pack_ui_file("pr_rep_flag_neg.tga"),
        "pr_feat_brawler" => find_pack_ui_file("pr_feat_brawler.tga"),
        "pr_feat_tact_prec" => find_pack_ui_file("pr_feat_tact_prec.tga"),
        "pfbm99" | "pmbm99" => find_malachor_media_file("pr_exile_general_robe.tga"),
        _ => None,
    }
}

/// Returns `true` if `name` is a known Project Redemption runtime-injected texture (such as the
/// Exile's Clone Wars Jedi General armored robe `pfbm99` / `pmbm99`, the 3 unique Blue/Red/Purple
/// alignment icons `pr_align_{light,dark,purple}` / `pr_iundiv`, or the White/Black Flag
/// reputation icons `pr_rep_flag_{pos,neg}`) whose backing `.tga` exists.
pub fn has_redemption_runtime_texture(name: &str) -> bool {
    find_redemption_runtime_texture_path(name).is_some()
}

fn load_redemption_runtime_texture(name: &str) -> Option<Vec<u8>> {
    let path = find_redemption_runtime_texture_path(name)?;
    std::fs::read(path).ok()
}

#[cfg(test)]
mod fast_alpha_tests {
    use super::texture_uses_alpha_fast;
    use tsl_formats::texture::{PixelFormat, Texture};

    fn make_tex(w: u32, h: u32, format: PixelFormat, bytes: Vec<u8>) -> Texture {
        Texture { width: w, height: h, format, layers: vec![vec![bytes]], cube: false, txi: None, alpha_test: 0.0 }
    }

    #[test]
    fn fast_alpha_matches_uses_alpha_across_formats() {
        // Opaque and transparent DXT1 (4x4 and non-multiple-of-4 2x2).
        let dxt1_opaque = make_tex(4, 4, PixelFormat::Dxt1, vec![0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(texture_uses_alpha_fast(&dxt1_opaque), dxt1_opaque.uses_alpha());
        assert!(!texture_uses_alpha_fast(&dxt1_opaque));

        // c0 <= c1 with index 3 at texel (3,0) -> transparent on 4x4, opaque on 2x2!
        let dxt1_edge = vec![0x00, 0x00, 0xFF, 0xFF, 0b1100_0000, 0, 0, 0];
        let t4 = make_tex(4, 4, PixelFormat::Dxt1, dxt1_edge.clone());
        let t2 = make_tex(2, 2, PixelFormat::Dxt1, dxt1_edge);
        assert_eq!(texture_uses_alpha_fast(&t4), t4.uses_alpha());
        assert!(texture_uses_alpha_fast(&t4));
        assert_eq!(texture_uses_alpha_fast(&t2), t2.uses_alpha());
        assert!(!texture_uses_alpha_fast(&t2));

        // DXT3 opaque vs transparent
        let dxt3_op = make_tex(4, 4, PixelFormat::Dxt3, vec![0xFF; 16]);
        let mut dxt3_tr_bytes = vec![0xFF; 16];
        dxt3_tr_bytes[0] = 0xFE;
        let dxt3_tr = make_tex(4, 4, PixelFormat::Dxt3, dxt3_tr_bytes);
        assert_eq!(texture_uses_alpha_fast(&dxt3_op), dxt3_op.uses_alpha());
        assert_eq!(texture_uses_alpha_fast(&dxt3_tr), dxt3_tr.uses_alpha());

        // DXT5 a0=255, a1=255 with index 6 -> transparent, with index 0 -> opaque
        let mut dxt5_op = vec![0u8; 16];
        dxt5_op[0] = 255;
        dxt5_op[1] = 255;
        let t5_op = make_tex(4, 4, PixelFormat::Dxt5, dxt5_op.clone());
        let mut dxt5_tr = dxt5_op;
        dxt5_tr[2] = 6; // texel 0 -> index 6 -> alpha 0
        let t5_tr = make_tex(4, 4, PixelFormat::Dxt5, dxt5_tr);
        assert_eq!(texture_uses_alpha_fast(&t5_op), t5_op.uses_alpha());
        assert!(!texture_uses_alpha_fast(&t5_op));
        assert_eq!(texture_uses_alpha_fast(&t5_tr), t5_tr.uses_alpha());
        assert!(texture_uses_alpha_fast(&t5_tr));
    }

    #[test]
    fn alignment_icon_runtime_textures_resolve_and_parse_unconditionally() {
        // Committed Light/Dark/Purple alignment icons & White/Black Flag reputation icons
        // MUST all resolve unconditionally on disk in pack/ui/ (zero silent skip!).
        for name in ["pr_align_light", "pr_align_dark", "pr_align_purple", "pr_iundiv"] {
            assert!(super::redemption_runtime_texture_file(name).is_some(), "{name} must be mapped");
            assert!(super::has_redemption_runtime_texture(name), "{name}.tga must exist in pack/ui/");
            let bytes = super::load_redemption_runtime_texture(name)
                .unwrap_or_else(|| panic!("{name}.tga failed to load from pack/ui/"));
            let tex = Texture::parse("tga", &bytes)
                .unwrap_or_else(|e| panic!("{name} failed to parse as TGA: {e}"));
            assert!(tex.width >= 64 && tex.height >= 64, "{name} dimensions {}x{}", tex.width, tex.height);
            assert!(super::texture_uses_alpha_fast(&tex), "{name} should preserve icon transparency");
        }
        // Committed White Flag (Rep Gained) & Black Flag (Rep Lost) icons MUST always resolve on disk.
        for name in ["pr_rep_flag_pos", "pr_rep_flag_neg"] {
            assert!(super::redemption_runtime_texture_file(name).is_some(), "{name} must be mapped");
            assert!(super::has_redemption_runtime_texture(name), "{name}.tga must exist in pack/ui/");
            let bytes = super::load_redemption_runtime_texture(name)
                .unwrap_or_else(|| panic!("{name}.tga failed to load from pack/ui/"));
            let tex = Texture::parse("tga", &bytes)
                .unwrap_or_else(|e| panic!("{name} failed to parse as TGA: {e}"));
            assert_eq!((tex.width, tex.height), (256, 256), "{name} must be 256x256");
            assert!(super::texture_uses_alpha_fast(&tex), "{name} must preserve transparent silhouette");
        }
    }
}
