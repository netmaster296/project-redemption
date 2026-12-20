//! Additive supermodel clip-pack manifest (`redeemed_anim.toml`) and mounting registry.
//!
//! In `CombatAnimMode::Vanilla` (the default), [`ClipPackRegistry`] is a complete no-op:
//! supermodel chains and 2DA tables remain 100% untouched.
//!
//! In `CombatAnimMode::Redeemed`, original-authored animation packs (such as
//! `s_redeemed_combat.mdl`) splice directly ahead of target base supermodels
//! (`s_female02`, `s_male02`, `s_female03`) without copying or modifying any copyrighted
//! vanilla MDL or 2DA files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use toml_edit::{Document, Item, TableLike};
use tsl_formats::mdl::Model;

use crate::twoda_patch::TwoDaPatch;
use crate::{AnimError, CombatAnimMode, Result};

/// Default manifest file name discovered inside `--resources <dir>` overlay directories.
pub const MANIFEST_FILENAME: &str = "redeemed_anim.toml";

/// One `[[clip_pack]]` entry declared in `redeemed_anim.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPackEntry {
    pub id: String,
    /// Resource name (resref without `.mdl`) resolved via ResMan, or model name for direct files.
    pub mdl: String,
    /// Optional explicit path (absolute or relative to the manifest directory) when mounting
    /// a pack directly from disk outside `override/`.
    pub file: Option<PathBuf>,
    /// Lowercase base supermodel names this pack splices ahead of (e.g. `["s_female02", "s_male02"]`).
    pub attach_before: Vec<String>,
    /// Higher priority packs are searched first (closer to the creature body model).
    pub priority: i32,
    /// Optional explicit `animation_scale` contribution for this link (defaults to transparent `1.0`
    /// so the creature body model's own `animation_scale` propagates unchanged).
    pub animation_scale_override: Option<f32>,
}

/// One `[[twoda_patch]]` reference declared in `redeemed_anim.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TwoDaPatchRef {
    pub table: String,
    pub file: PathBuf,
}

/// One `[[moveset]]` reference declared in `redeemed_anim.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovesetRef {
    pub file: PathBuf,
}

/// Parsed `redeemed_anim.toml` pack manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct PackManifest {
    pub version: u32,
    pub base_dir: Option<PathBuf>,
    pub clip_packs: Vec<ClipPackEntry>,
    pub twoda_patches: Vec<TwoDaPatchRef>,
    pub movesets: Vec<MovesetRef>,
    /// Optional `[models]` section mapping lowercase KOTOR II model resrefs
    /// (e.g. `pmbim`, `pmha01`, `p_visasbb`) to `.glb` paths relative to the manifest directory.
    pub model_overrides: HashMap<String, PathBuf>,
}

/// Alias for [`PackManifest`] used by CLI pack-validation and moveset tooling.
pub type AnimPackManifest = PackManifest;

impl PackManifest {
    /// Parses a `redeemed_anim.toml` string.
    pub fn parse(toml_str: &str) -> Result<Self> {
        let doc = Document::parse(toml_str).map_err(|e| AnimError::Toml(e.to_string()))?;
        let root = doc.as_table();

        let version_i64 = root.get("version").and_then(Item::as_integer).unwrap_or(1);
        let version = u32::try_from(version_i64)
            .map_err(|_| AnimError::Validation(format!("invalid manifest version {version_i64}")))?;
        if version != 1 {
            return Err(AnimError::Validation(format!("unsupported redeemed_anim.toml version {version} (expected 1)")));
        }

        let mut clip_packs = Vec::new();
        if let Some(items) = root.get("clip_pack") {
            let arr = items
                .as_array_of_tables()
                .ok_or_else(|| AnimError::Validation("`clip_pack` must be an array of tables".into()))?;
            for table in arr.iter() {
                clip_packs.push(parse_clip_pack(table)?);
            }
        }

        let mut twoda_patches = Vec::new();
        if let Some(items) = root.get("twoda_patch") {
            let arr = items
                .as_array_of_tables()
                .ok_or_else(|| AnimError::Validation("`twoda_patch` must be an array of tables".into()))?;
            for table in arr.iter() {
                let tbl = required_str(table, "table", "twoda_patch")?.to_ascii_lowercase();
                let file = PathBuf::from(required_str(table, "file", "twoda_patch")?);
                twoda_patches.push(TwoDaPatchRef { table: tbl, file });
            }
        }

        let mut movesets = Vec::new();
        if let Some(items) = root.get("moveset") {
            let arr = items
                .as_array_of_tables()
                .ok_or_else(|| AnimError::Validation("`moveset` must be an array of tables".into()))?;
            for table in arr.iter() {
                let file = PathBuf::from(required_str(table, "file", "moveset")?);
                movesets.push(MovesetRef { file });
            }
        }

        let mut model_overrides = HashMap::new();
        if let Some(items) = root.get("models") {
            let table = items
                .as_table_like()
                .ok_or_else(|| AnimError::Validation("`models` must be a table mapping resref -> glb path".into()))?;
            for (resref, val) in table.iter() {
                let key = resref.trim().to_ascii_lowercase();
                if key.is_empty() {
                    return Err(AnimError::Validation("`models` contains an empty model resref key".into()));
                }
                let raw_path = val
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        AnimError::Validation(format!("models.{key}: value must be a non-empty file path string"))
                    })?;
                model_overrides.insert(key, PathBuf::from(raw_path));
            }
        }

        Ok(PackManifest { version, base_dir: None, clip_packs, twoda_patches, movesets, model_overrides })
    }

    /// Loads `redeemed_anim.toml` from `path` (either the file itself or a directory containing it).
    pub fn load(path: &Path) -> Result<Self> {
        let file_path = if path.is_dir() { path.join(MANIFEST_FILENAME) } else { path.to_path_buf() };
        let text = fs::read_to_string(&file_path)?;
        let mut manifest = Self::parse(&text)?;
        manifest.base_dir = file_path.parent().map(Path::to_path_buf);
        Ok(manifest)
    }

    /// Discovers every `redeemed_anim.toml` present inside `overlay_dirs` (skipping directories
    /// that do not contain a manifest).
    pub fn discover_in_overlays(overlay_dirs: &[PathBuf]) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        for dir in overlay_dirs {
            let candidate = dir.join(MANIFEST_FILENAME);
            if candidate.is_file() {
                out.push(Self::load(&candidate)?);
            }
        }
        Ok(out)
    }

    /// Resolves a relative path declared inside this manifest against `base_dir`.
    pub fn resolve_path(&self, rel: &Path) -> PathBuf {
        if rel.is_absolute() {
            rel.to_path_buf()
        } else if let Some(base) = &self.base_dir {
            base.join(rel)
        } else {
            rel.to_path_buf()
        }
    }

    /// Returns all `[models]` resref overrides with paths resolved against `base_dir`.
    pub fn resolved_model_overrides(&self) -> HashMap<String, PathBuf> {
        self.model_overrides
            .iter()
            .map(|(k, rel)| (k.clone(), self.resolve_path(rel)))
            .collect()
    }
}

fn required_str<'a>(table: &'a dyn TableLike, key: &str, section: &str) -> Result<&'a str> {
    table
        .get(key)
        .and_then(Item::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AnimError::Validation(format!("{section}: missing non-empty string `{key}`")))
}

fn parse_clip_pack(table: &dyn TableLike) -> Result<ClipPackEntry> {
    let id = required_str(table, "id", "clip_pack")?.to_string();
    let mdl = required_str(table, "mdl", "clip_pack")?.to_ascii_lowercase();
    let file = match table.get("file") {
        Some(item) => {
            let s = item
                .as_str()
                .ok_or_else(|| AnimError::Validation(format!("clip_pack {id}: `file` must be a string")))?;
            Some(PathBuf::from(s))
        }
        None => None,
    };
    let attach_item = table
        .get("attach_before")
        .ok_or_else(|| AnimError::Validation(format!("clip_pack {id}: missing `attach_before` list")))?;
    let arr = attach_item
        .as_array()
        .ok_or_else(|| AnimError::Validation(format!("clip_pack {id}: `attach_before` must be an array")))?;
    let mut attach_before = Vec::with_capacity(arr.len());
    for v in arr.iter() {
        let s = v
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AnimError::Validation(format!("clip_pack {id}: `attach_before` entries must be non-empty strings")))?;
        attach_before.push(s.to_ascii_lowercase());
    }
    if attach_before.is_empty() {
        return Err(AnimError::Validation(format!("clip_pack {id}: `attach_before` cannot be empty")));
    }
    let priority = table.get("priority").and_then(Item::as_integer).unwrap_or(100) as i32;
    let animation_scale_override = match table.get("animation_scale_override") {
        Some(item) => {
            let f = item
                .as_float()
                .or_else(|| item.as_integer().map(|i| i as f64))
                .ok_or_else(|| AnimError::Validation(format!("clip_pack {id}: `animation_scale_override` must be numeric")))?;
            let f = f as f32;
            if !f.is_finite() || f <= 0.0 {
                return Err(AnimError::Validation(format!(
                    "clip_pack {id}: `animation_scale_override` must be finite and > 0"
                )));
            }
            Some(f)
        }
        None => None,
    };
    Ok(ClipPackEntry { id, mdl, file, attach_before, priority, animation_scale_override })
}

/// Active clip-pack, 2DA patch, and moveset registry mounted by the engine.
///
/// Defaults to [`CombatAnimMode::Vanilla`], in which every query is a zero-effect no-op.
#[derive(Clone, Debug, Default)]
pub struct ClipPackRegistry {
    mode: CombatAnimMode,
    packs: Vec<ClipPackEntry>,
    patches: Vec<TwoDaPatch>,
    movesets: Vec<String>,
}

impl ClipPackRegistry {
    /// Creates an empty registry in the specified [`CombatAnimMode`].
    pub fn new(mode: CombatAnimMode) -> Self {
        Self { mode, packs: Vec::new(), patches: Vec::new(), movesets: Vec::new() }
    }

    /// Creates a default `Vanilla` registry (no splicing, no patching).
    pub fn vanilla() -> Self {
        Self::new(CombatAnimMode::Vanilla)
    }

    /// Creates an empty `Redeemed` registry ready for clip-packs and 2DA patches.
    pub fn redeemed() -> Self {
        Self::new(CombatAnimMode::Redeemed)
    }

    pub fn mode(&self) -> CombatAnimMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: CombatAnimMode) {
        self.mode = mode;
    }

    /// Registers a clip-pack entry, maintaining descending `priority` order (tie-break by `id`).
    pub fn register_pack(&mut self, pack: ClipPackEntry) {
        self.packs.retain(|p| p.id != pack.id);
        self.packs.push(pack);
        self.packs.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    }

    /// Registers an in-memory [`TwoDaPatch`].
    pub fn register_patch(&mut self, patch: TwoDaPatch) {
        self.patches.push(patch);
    }

    /// Registers a raw moveset TOML string to be applied to a [`crate::ClipMetadataCatalog`].
    pub fn register_moveset_toml(&mut self, toml_str: String) {
        self.movesets.push(toml_str);
    }

    /// Registers all clip-packs, 2DA patches, and moveset files declared in `manifest`.
    pub fn register_manifest(&mut self, manifest: &PackManifest) -> Result<()> {
        for mut pack in manifest.clip_packs.clone() {
            if let Some(rel) = &pack.file {
                pack.file = Some(manifest.resolve_path(rel));
            }
            self.register_pack(pack);
        }
        for patch_ref in &manifest.twoda_patches {
            let full = manifest.resolve_path(&patch_ref.file);
            let mut patch = TwoDaPatch::load(&full)?;
            if !patch.target.eq_ignore_ascii_case(&patch_ref.table) {
                patch.target = patch_ref.table.to_ascii_lowercase();
            }
            self.register_patch(patch);
        }
        for moveset_ref in &manifest.movesets {
            let full = manifest.resolve_path(&moveset_ref.file);
            self.movesets.push(fs::read_to_string(full)?);
        }
        Ok(())
    }

    /// All registered clip-packs (regardless of mode, for inspection).
    pub fn packs(&self) -> &[ClipPackEntry] {
        &self.packs
    }

    /// All registered 2DA patches (empty slice in `Vanilla` mode).
    pub fn active_patches(&self) -> &[TwoDaPatch] {
        if self.mode.is_redeemed() { &self.patches } else { &[] }
    }

    /// All loaded moveset TOML texts (empty slice in `Vanilla` mode).
    pub fn active_movesets(&self) -> &[String] {
        if self.mode.is_redeemed() { &self.movesets } else { &[] }
    }

    /// Clip-packs that should be spliced immediately ahead of `supermodel_name`, ordered
    /// by descending priority. Always empty in `Vanilla` mode.
    pub fn packs_before(&self, supermodel_name: &str) -> Vec<&ClipPackEntry> {
        if !self.mode.is_redeemed() {
            return Vec::new();
        }
        self.packs
            .iter()
            .filter(|p| p.attach_before.iter().any(|t| t.eq_ignore_ascii_case(supermodel_name)))
            .collect()
    }

    /// Whether `model_name` matches a registered clip-pack MDL name.
    pub fn pack_by_mdl(&self, model_name: &str) -> Option<&ClipPackEntry> {
        if !self.mode.is_redeemed() {
            return None;
        }
        self.packs.iter().find(|p| p.mdl.eq_ignore_ascii_case(model_name))
    }

    /// Splices matching clip-packs ahead of their `attach_before` targets in `base_chain`.
    ///
    /// - In [`CombatAnimMode::Vanilla`]: returns `base_chain` completely unchanged.
    /// - In [`CombatAnimMode::Redeemed`]: whenever a model in `base_chain` matches one or more
    /// packs' `attach_before` lists, each pack is loaded via `load_pack` and inserted directly
    /// ahead of that model (deduplicated by lowercase model name).
    pub fn splice_chain<F>(&self, base_chain: Vec<Rc<Model>>, mut load_pack: F) -> Vec<Rc<Model>>
    where
        F: FnMut(&ClipPackEntry) -> Option<Rc<Model>>,
    {
        if !self.mode.is_redeemed() || self.packs.is_empty() {
            return base_chain;
        }
        let mut seen: HashSet<String> = base_chain.iter().map(|m| m.name.to_ascii_lowercase()).collect();
        let mut out = Vec::with_capacity(base_chain.len() + self.packs.len());
        for model in base_chain {
            for pack in self.packs_before(&model.name) {
                let pack_key = pack.mdl.to_ascii_lowercase();
                if seen.contains(&pack_key) {
                    continue;
                }
                if let Some(loaded) = load_pack(pack) {
                    let loaded_key = loaded.name.to_ascii_lowercase();
                    if seen.insert(loaded_key) {
                        seen.insert(pack_key);
                        out.push(loaded);
                    }
                }
            }
            out.push(model);
        }
        out
    }

    /// Computes the exact cumulative `animation_scale` for each slot in `chain`, matching
    /// `the game`: a clip owned by `chain[k]`
    /// receives the product of `animation_scale` across `chain[0..k]`, so a clip on the
    /// creature's own model (`k == 0`) has scale `1.0`, while a clip on a spliced pack or
    /// `s_female02` receives `pmbam.animation_scale` (`1.060`).
    ///
    /// Spliced clip-pack links contribute their `animation_scale_override.unwrap_or(1.0)`
    /// (transparent `1.0` by default) so they never disturb downstream supermodel scales.
    pub fn chain_animation_scales(&self, chain: &[Rc<Model>]) -> Vec<f32> {
        let mut scales = Vec::with_capacity(chain.len());
        let mut accum = 1.0f32;
        for model in chain {
            scales.push(accum);
            let link_scale = if let Some(pack) = self.pack_by_mdl(&model.name) {
                pack.animation_scale_override.unwrap_or(1.0)
            } else if model.animation_scale > 0.0 {
                model.animation_scale
            } else {
                1.0
            };
            accum *= link_scale;
        }
        scales
    }
}

/// Computes cumulative `animation_scale` for a plain supermodel chain (no clip-packs).
pub fn plain_chain_animation_scales(chain: &[&Model]) -> Vec<f32> {
    let mut scales = Vec::with_capacity(chain.len());
    let mut accum = 1.0f32;
    for model in chain {
        scales.push(accum);
        let link = if model.animation_scale > 0.0 { model.animation_scale } else { 1.0 };
        accum *= link;
    }
    scales
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Game, NODE_HEADER, Node, Part};

    fn dummy_model(name: &str, supermodel: Option<&str>, scale: f32) -> Rc<Model> {
        Rc::new(Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: name.into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: scale,
            supermodel: supermodel.map(str::to_string),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec![name.into()],
            nodes: vec![Node {
                flags: NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: name.into(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: Part::None,
            }],
            animations: Vec::new(),
        })
    }

    #[test]
    fn parses_manifest_and_splices_only_in_redeemed_mode() {
        let toml = r#"
version = 1

[[clip_pack]]
id = "rk_lightsaber_forms"
mdl = "s_redeemed_combat"
attach_before = ["s_female02", "s_male02"]
priority = 100
animation_scale_override = 1.0

[[clip_pack]]
id = "rk_high_prio_override"
mdl = "rk_override_pack"
attach_before = ["s_female02"]
priority = 200

[[twoda_patch]]
table = "animations"
file = "patches/animations.patch.toml"

[[moveset]]
file = "movesets/saber_forms.toml"

[models]
pmbim = "models/pmbim_tier3.glb"
PMHA01 = "models/pmha01_tier3.glb"
p_visasbb = "models/p_visas_tier3.glb"
"#;
        let manifest = PackManifest::parse(toml).unwrap();
        assert_eq!(manifest.version, 1);
        assert_eq!(manifest.clip_packs.len(), 2);
        assert_eq!(manifest.twoda_patches.len(), 1);
        assert_eq!(manifest.movesets.len(), 1);
        assert_eq!(manifest.model_overrides.len(), 3);
        assert_eq!(manifest.model_overrides.get("pmbim"), Some(&PathBuf::from("models/pmbim_tier3.glb")));
        assert_eq!(manifest.model_overrides.get("pmha01"), Some(&PathBuf::from("models/pmha01_tier3.glb")));
        assert_eq!(manifest.model_overrides.get("p_visasbb"), Some(&PathBuf::from("models/p_visas_tier3.glb")));

        let pmbam = dummy_model("pmbam", Some("s_female02"), 1.06);
        let sf02 = dummy_model("s_female02", Some("s_female01"), 1.0);
        let sf01 = dummy_model("s_female01", Some("s_male02"), 0.944);
        let sm02 = dummy_model("s_male02", None, 1.0);
        let pack_a = dummy_model("s_redeemed_combat", Some("s_female02"), 1.0);
        let pack_b = dummy_model("rk_override_pack", Some("s_female02"), 1.0);

        let base = vec![pmbam.clone(), sf02.clone(), sf01.clone(), sm02.clone()];

        // Default mode is Vanilla: zero splicing!
        let mut reg = ClipPackRegistry::default();
        assert!(reg.mode().is_vanilla());
        for p in &manifest.clip_packs {
            reg.register_pack(p.clone());
        }
        let vanilla_chain = reg.splice_chain(base.clone(), |_| panic!("must not load packs in Vanilla mode"));
        let vanilla_names: Vec<&str> = vanilla_chain.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(vanilla_names, ["pmbam", "s_female02", "s_female01", "s_male02"]);

        // Switch to Redeemed mode: packs splice ahead of s_female02 in descending priority order,
        // and deduplicate so s_redeemed_combat is not added a second time ahead of s_male02.
        reg.set_mode(CombatAnimMode::Redeemed);
        let redeemed_chain = reg.splice_chain(base, |entry| match entry.mdl.as_str() {
            "s_redeemed_combat" => Some(pack_a.clone()),
            "rk_override_pack" => Some(pack_b.clone()),
            _ => None,
        });
        let names: Vec<&str> = redeemed_chain.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            ["pmbam", "rk_override_pack", "s_redeemed_combat", "s_female02", "s_female01", "s_male02"]
        );

        // Verify cumulative animation_scale matches the game (pmbam=1.0, packs=1.06, sf02=1.06, sm02=1.06*0.944).
        let scales = reg.chain_animation_scales(&redeemed_chain);
        assert!((scales[0] - 1.0).abs() < 1e-6);
        assert!((scales[1] - 1.06).abs() < 1e-6);
        assert!((scales[2] - 1.06).abs() < 1e-6);
        assert!((scales[3] - 1.06).abs() < 1e-6);
        assert!((scales[4] - 1.06).abs() < 1e-6);
        assert!((scales[5] - 1.06 * 0.944).abs() < 1e-5);
    }
}
