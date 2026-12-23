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
        let has_alpha = texture.uses_alpha();
        let alpha_mean = crate::room_gob::texture_alpha_mean(ext, &texture, &txi);
        Ok(Some(LoadedTexture { name: name.to_string(), has_alpha, alpha_mean, texture, txi }))
    }
}
