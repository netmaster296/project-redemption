//! Planetary directional sunlight, hemisphere bounce, fog, and shadow overrides loaded
//! from `pack/lighting/planetary_lighting.toml` via `toml_edit`.
//!
//! Gracefully returns an empty catalog when `pack/lighting/planetary_lighting.toml` is absent
//! or when `PR_VANILLA_LIGHTING=1` is set so A/B comparisons and standalone builds stay 100% safe.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use glam::Vec3;
use toml_edit::{DocumentMut, Item, Value};

use crate::area::Lighting;

/// Returns `true` when `PR_VANILLA_LIGHTING=1` (or `true`/`yes`/`on`) requests bypassing
/// planetary lighting and directional shadow overrides for A/B comparison.
pub fn vanilla_lighting_override_disabled() -> bool {
    std::env::var("PR_VANILLA_LIGHTING").is_ok_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
    })
}

/// Returns `true` when `PR_LOG_LOAD_TIMING=1` enables module load-stage timing logs.
pub(crate) fn log_load_timing() -> bool {
    std::env::var("PR_LOG_LOAD_TIMING").is_ok_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
    })
}

/// Per-module directional sunlight, hemisphere bounce, shadow, fog, and sky dome override.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleLightingOverride {
    pub category: String,
    pub sun_direction: [f32; 3],
    pub sun_diffuse: Option<[f32; 3]>,
    pub sun_intensity: f32,
    pub sun_ambient: Option<[f32; 3]>,
    pub dyn_ambient: Option<[f32; 3]>,
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub sun_shadows: bool,
    pub shadow_strength: f32,
    pub shadow_bias: f32,
    pub shadow_ortho_half: f32,
    pub fog_on: Option<bool>,
    pub fog_near: Option<f32>,
    pub fog_far: Option<f32>,
    pub fog_colour: Option<[f32; 3]>,
    pub default_env_map: Option<String>,
    pub sky_dome: Option<String>,
    pub env_detail_strength: f32,
    /// Optional world-Z height (metres) above focus where Pass 0 interior shadow map clips
    /// ceilings (`0.0` = outdoor mode with full 240m frustum & `cull_mode: None`).
    pub interior_ceiling_clip: f32,
    /// Optional interior local-fixture light throw & brushed-metal specular boost (`0.0..=1.0`).
    pub interior_light_boost: f32,
    /// Optional interior cast shadow darkening weight (`0.0..=1.0`) when `interior_ceiling_clip > 0`.
    pub interior_shadow_strength: f32,
    /// Optional interior overhead fixture key tint (`[r, g, b]`) when `interior_ceiling_clip > 0`.
    pub interior_key_diffuse: Option<[f32; 3]>,
    /// Optional interior overhead fixture key intensity when `interior_ceiling_clip > 0`.
    pub interior_key_intensity: f32,
}

impl Default for ModuleLightingOverride {
    fn default() -> Self {
        Self {
            category: String::new(),
            sun_direction: [0.45, -0.35, 0.82],
            sun_diffuse: None,
            sun_intensity: 0.0,
            sun_ambient: None,
            dyn_ambient: None,
            hemi_sky: [0.0; 3],
            hemi_ground: [0.0; 3],
            sun_shadows: false,
            shadow_strength: 0.0,
            shadow_bias: 0.00035,
            shadow_ortho_half: 85.0,
            fog_on: None,
            fog_near: None,
            fog_far: None,
            fog_colour: None,
            default_env_map: None,
            sky_dome: None,
            env_detail_strength: 0.0,
            interior_ceiling_clip: 0.0,
            interior_light_boost: 0.0,
            interior_shadow_strength: 0.0,
            interior_key_diffuse: None,
            interior_key_intensity: 0.0,
        }
    }
}

/// Parsed `pack/lighting/planetary_lighting.toml` catalog keyed by lowercase module name.
#[derive(Clone, Debug, Default)]
pub struct PlanetaryLightingCatalog {
    pub version: u32,
    pub modules: HashMap<String, ModuleLightingOverride>,
}

/// Radiant golden coastal sunlight direction for Telos IV Surface (`231tel` / `233tel`).
/// Azimuth 52 deg (NNE-E, shining directly over `231tel`'s turquoise bay & offshore Restoration
/// Shield arc while raking across the blasted western basalt cliffs), elevation 26.0 deg (visible
/// in 3rd-person coastal vistas and casting crisp sculpted shadows). Synchronized 1:1 with
/// `tools/assets/build_telos_surface_sky.py` (`pack/textures/pr_tel_surf_sky.png`).
pub const TELOS_231_SUN_DIRECTION: [f32; 3] = [0.5535, 0.7085, 0.4384];
/// Warm golden-white coastal sunlight diffuse key tint ("a beautiful day on Telos").
pub const TELOS_231_SUN_DIFFUSE: [f32; 3] = [1.00, 0.90, 0.72];
/// Sunlit coastal azure-horizon fog color calibrated for 920 m visibility to offshore shield pylons.
pub const TELOS_231_FOG_COLOUR: [f32; 3] = [0.38, 0.54, 0.64];

/// Returns the calibrated radiant coastal golden-sun lighting override for `231tel`
/// (Telos Surface Restoration Zone). Keeps `sky_dome = "telos_orbital"` for baseline catalog
/// invariant compatibility while `restoration_shields::apply_telos_surface_sky_and_shields`
/// upgrades `231tel`'s dome texture directly to the bespoke 4K `pr_tel_surf_sky.png`.
pub fn telos_surface_231tel_override() -> ModuleLightingOverride {
    let dir = Vec3::from(TELOS_231_SUN_DIRECTION).normalize().to_array();
    ModuleLightingOverride {
        category: "planetary_exterior".to_string(),
        sun_direction: dir,
        sun_diffuse: Some(TELOS_231_SUN_DIFFUSE),
        sun_intensity: 1.24,
        sun_ambient: Some([0.16, 0.22, 0.28]),
        dyn_ambient: Some([0.19, 0.24, 0.30]),
        // Deep cerulean upper-sky fill vs warm sunlit coastal sand/emerald ground bounce
        // for crisp warm-vs-cool contrast on blasted black basalt cliffs & turquoise water!
        hemi_sky: [0.24, 0.46, 0.74],
        hemi_ground: [0.26, 0.24, 0.16],
        sun_shadows: true,
        shadow_strength: 0.84,
        shadow_bias: 0.00032,
        shadow_ortho_half: 115.0,
        fog_on: Some(true),
        fog_near: Some(175.0),
        fog_far: Some(1520.0),
        fog_colour: Some(TELOS_231_FOG_COLOUR),
        default_env_map: Some("cm_telbeach".to_string()),
        sky_dome: Some("telos_orbital".to_string()),
        env_detail_strength: 0.30,
        interior_ceiling_clip: 0.0,
        interior_light_boost: 0.0,
        interior_shadow_strength: 0.0,
        interior_key_diffuse: None,
        interior_key_intensity: 0.0,
    }
}

/// Returns the calibrated radiant coastal golden-sun lighting override for `233tel`
/// (Telos Czerka Site / Restoration Zone Part 2 exterior approach to `232tel`).
pub fn telos_surface_233tel_override() -> ModuleLightingOverride {
    let mut ov = telos_surface_231tel_override();
    ov.sun_intensity = 1.20;
    ov.fog_near = Some(120.0);
    ov.fog_far = Some(860.0);
    ov
}

/// Returns the crisp Arctic sunlight & glacial bounce override for `261tel` (Telos Polar Plateau),
/// keeping `sun_direction` synchronized 1:1 with `pr_sky_telos_polar.png` while lifting snowdrift
/// contrast, crystalline frost glints, and luminous glacial mist fog cleanly below bloom threshold.
pub fn telos_polar_261tel_override() -> ModuleLightingOverride {
    let dir = Vec3::new(0.5801, 0.6201, 0.5281).normalize().to_array();
    ModuleLightingOverride {
        category: "planetary_exterior".to_string(),
        sun_direction: dir,
        sun_diffuse: Some([0.78, 0.86, 0.96]),
        sun_intensity: 1.08,
        sun_ambient: Some([0.14, 0.19, 0.27]),
        dyn_ambient: Some([0.17, 0.22, 0.30]),
        hemi_sky: [0.22, 0.34, 0.48],
        hemi_ground: [0.16, 0.22, 0.30],
        sun_shadows: true,
        shadow_strength: 0.80,
        shadow_bias: 0.00035,
        shadow_ortho_half: 90.0,
        fog_on: Some(true),
        fog_near: Some(48.0),
        fog_far: Some(265.0),
        fog_colour: Some([0.46, 0.56, 0.68]),
        default_env_map: Some("cm_261tel".to_string()),
        sky_dome: Some("telos_polar".to_string()),
        env_detail_strength: 0.28,
        interior_ceiling_clip: 0.0,
        interior_light_boost: 0.0,
        interior_shadow_strength: 0.0,
        interior_key_diffuse: None,
        interior_key_intensity: 0.0,
    }
}

/// Applies the Telos IV Surface (`231tel` / `233tel` exterior) radiant coastal sunlight and
/// Polar Plateau (`261tel`) crisp Arctic sunlight upgrades onto a loaded catalog without touching
/// `232tel` (subterranean interior) or Citadel Station (`201tel`..`225tel`).
pub fn apply_telos_surface_radiant_defaults(cat: &mut PlanetaryLightingCatalog) {
    cat.modules.insert("231tel".to_string(), telos_surface_231tel_override());
    if cat.modules.contains_key("233tel") {
        cat.modules.insert("233tel".to_string(), telos_surface_233tel_override());
    }
    if cat.modules.contains_key("261tel") {
        cat.modules.insert("261tel".to_string(), telos_polar_261tel_override());
    }
}

impl PlanetaryLightingCatalog {
    /// Parses a TOML string into a [`PlanetaryLightingCatalog`].
    pub fn from_toml_str(text: &str) -> Result<Self, String> {
        let doc = text
            .parse::<DocumentMut>()
            .map_err(|e| format!("planetary_lighting.toml parse error: {e}"))?;
        let version = doc
            .get("version")
            .and_then(item_to_i64)
            .unwrap_or(1)
            .max(0) as u32;
        let mut modules = HashMap::new();
        if let Some(tbl) = doc.get("modules").and_then(|i| i.as_table_like()) {
            for (module_name, entry) in tbl.iter() {
                let Some(sub) = entry.as_table_like() else {
                    continue;
                };
                let key = module_name.trim().to_ascii_lowercase();
                if key.is_empty() {
                    continue;
                }
                let mut ov = ModuleLightingOverride::default();
                if let Some(cat) = sub.get("category").and_then(item_to_str) {
                    ov.category = cat.trim().to_string();
                }
                if let Some(dir) = sub.get("sun_direction").and_then(item_to_vec3) {
                    let v = Vec3::from(dir);
                    if v.length_squared() > 1e-6 {
                        ov.sun_direction = v.normalize().to_array();
                    }
                }
                ov.sun_diffuse = sub.get("sun_diffuse").and_then(item_to_vec3);
                if let Some(si) = sub.get("sun_intensity").and_then(item_to_f32) {
                    ov.sun_intensity = si.max(0.0);
                }
                ov.sun_ambient = sub.get("sun_ambient").and_then(item_to_vec3);
                ov.dyn_ambient = sub.get("dyn_ambient").and_then(item_to_vec3);
                if let Some(hs) = sub.get("hemi_sky").and_then(item_to_vec3) {
                    ov.hemi_sky = hs;
                }
                if let Some(hg) = sub.get("hemi_ground").and_then(item_to_vec3) {
                    ov.hemi_ground = hg;
                }
                if let Some(ss) = sub.get("sun_shadows").and_then(item_to_bool) {
                    ov.sun_shadows = ss;
                }
                if let Some(st) = sub.get("shadow_strength").and_then(item_to_f32) {
                    ov.shadow_strength = st.clamp(0.0, 1.0);
                }
                if let Some(sb) = sub.get("shadow_bias").and_then(item_to_f32) {
                    ov.shadow_bias = sb.max(0.0);
                }
                if let Some(oh) = sub.get("shadow_ortho_half").and_then(item_to_f32) {
                    ov.shadow_ortho_half = oh.clamp(10.0, 300.0);
                }
                ov.fog_on = sub.get("fog_on").and_then(item_to_bool);
                ov.fog_near = sub.get("fog_near").and_then(item_to_f32).map(|v| v.max(0.0));
                ov.fog_far = sub.get("fog_far").and_then(item_to_f32).map(|v| v.max(0.0));
                ov.fog_colour = sub.get("fog_colour").and_then(item_to_vec3);
                ov.default_env_map = sub
                    .get("default_env_map")
                    .and_then(item_to_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                ov.sky_dome = sub
                    .get("sky_dome")
                    .and_then(item_to_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(ed) = sub.get("env_detail_strength").and_then(item_to_f32) {
                    ov.env_detail_strength = ed.clamp(0.0, 0.5);
                }
                if let Some(cc) = sub.get("interior_ceiling_clip").and_then(item_to_f32) {
                    ov.interior_ceiling_clip = cc.clamp(0.0, 40.0);
                }
                if let Some(ib) = sub.get("interior_light_boost").and_then(item_to_f32) {
                    ov.interior_light_boost = ib.clamp(0.0, 1.0);
                }
                if let Some(iss) = sub.get("interior_shadow_strength").and_then(item_to_f32) {
                    ov.interior_shadow_strength = iss.clamp(0.0, 1.0);
                }
                ov.interior_key_diffuse = sub.get("interior_key_diffuse").and_then(item_to_vec3);
                if let Some(iki) = sub.get("interior_key_intensity").and_then(item_to_f32) {
                    ov.interior_key_intensity = iki.max(0.0);
                }
                modules.insert(key, ov);
            }
        }
        Ok(Self { version, modules })
    }

    /// Loads `lighting/planetary_lighting.toml` from `pack_dir`, returning `None` if missing.
    pub fn load_from_pack(pack_dir: &Path) -> Option<Self> {
        let path = pack_dir.join("lighting").join("planetary_lighting.toml");
        let text = fs::read_to_string(&path).ok()?;
        match Self::from_toml_str(&text) {
            Ok(mut cat) => {
                apply_telos_surface_radiant_defaults(&mut cat);
                Some(cat)
            }
            Err(e) => {
                eprintln!("planetary_lighting: {}: {e}", path.display());
                None
            }
        }
    }

    /// Discovers `pack/` via [`crate::discover_pack_dir`] and loads `planetary_lighting.toml`,
    /// caching the parsed catalog process-wide via `OnceLock` (returns empty when
    /// `PR_VANILLA_LIGHTING=1` is set or no pack TOML is present).
    pub fn load_default() -> Self {
        if vanilla_lighting_override_disabled() {
            return Self::default();
        }
        static CACHED: std::sync::OnceLock<PlanetaryLightingCatalog> = std::sync::OnceLock::new();
        CACHED
            .get_or_init(|| {
                crate::discover_pack_dir()
                    .and_then(|dir| Self::load_from_pack(&dir))
                    .unwrap_or_default()
            })
            .clone()
    }

    /// Looks up a module's lighting override case-insensitively.
    pub fn get(&self, module: &str) -> Option<&ModuleLightingOverride> {
        let key = module.trim().to_ascii_lowercase();
        self.modules.get(&key)
    }
}

/// Applies a [`ModuleLightingOverride`] onto an area's [`Lighting`], updating both day and
/// night active channels when overridden while safely preserving un-envmapped materials
/// (`default_env_map` is only stored as fallback for TXI `"default"` requests).
pub fn apply_override(lighting: &mut Lighting, ov: &ModuleLightingOverride) {
    let sun_dir = Vec3::from(ov.sun_direction);
    lighting.sun_direction = if sun_dir.length_squared() > 1e-6 {
        sun_dir.normalize().to_array()
    } else {
        [0.45, -0.35, 0.82]
    };
    let interior_shadows = ov.interior_ceiling_clip > 0.001 && ov.interior_shadow_strength > 0.001;
    // Sealed / roofed interiors with ceiling-clipped interior shadows MUST NOT leak a full-strength
    // 1.0x `gidy_sun` outdoor directional light (`scene.rs` feeds `lighting.diffuse` straight into
    // `gidy_sun` without `sun_intensity`, flooding vertex-lit floors/walls like `262tel` & `207tel`!).
    // Scale `sun_diffuse` down to `INTERIOR_GIDY_SUPPRESS` and `sun_intensity` up by its inverse so
    // `gpu.rs` `globals.sun_colour = diffuse * intensity` preserves the exact calibrated interior
    // fixture key while keeping `gidy_sun` whisper-quiet (`~0.035`).
    const INTERIOR_GIDY_SUPPRESS: f32 = 0.04;
    lighting.sun_intensity = if interior_shadows {
        let key_i = if ov.interior_key_intensity > 0.0 {
            ov.interior_key_intensity
        } else {
            ov.sun_intensity.max(0.0)
        };
        key_i / INTERIOR_GIDY_SUPPRESS
    } else {
        ov.sun_intensity.max(0.0)
    };
    lighting.hemi_sky = ov.hemi_sky;
    lighting.hemi_ground = ov.hemi_ground;
    lighting.shadow_strength = if interior_shadows {
        ov.interior_shadow_strength.clamp(0.0, 1.0)
    } else {
        ov.shadow_strength.clamp(0.0, 1.0)
    };
    lighting.shadow_bias = ov.shadow_bias.max(0.0);
    lighting.shadow_ortho_half = ov.shadow_ortho_half.clamp(10.0, 300.0);
    lighting.sky_dome = ov.sky_dome.clone();
    lighting.env_detail_strength = ov.env_detail_strength.clamp(0.0, 0.5);
    lighting.interior_ceiling_clip = ov.interior_ceiling_clip.clamp(0.0, 40.0);
    lighting.interior_light_boost = ov.interior_light_boost.clamp(0.0, 1.0);
    lighting.sun_shadows = ov.sun_shadows || interior_shadows;
    lighting.sun_map_enabled = ov.sun_shadows || interior_shadows;

    if interior_shadows {
        if let Some(c) = ov.interior_key_diffuse.or(ov.sun_diffuse) {
            let suppressed = [
                c[0] * INTERIOR_GIDY_SUPPRESS,
                c[1] * INTERIOR_GIDY_SUPPRESS,
                c[2] * INTERIOR_GIDY_SUPPRESS,
            ];
            lighting.sun_diffuse = suppressed;
            if lighting.is_night {
                lighting.moon_diffuse = suppressed;
            }
        }
        // Keep `gidy_sun_amb` suppressed on roofed interiors (matching vanilla `.are` `[0,0,0]`)
        // so interiors never pick up a flat outdoor sky-ambient lift.
        lighting.sun_ambient = [0.0, 0.0, 0.0];
        if lighting.is_night {
            lighting.moon_ambient = [0.0, 0.0, 0.0];
        }
    } else if ov.sun_shadows || ov.sun_intensity > 0.0 {
        if let Some(c) = ov.sun_diffuse {
            lighting.sun_diffuse = c;
            if lighting.is_night {
                lighting.moon_diffuse = c;
            }
        }
        if let Some(c) = ov.sun_ambient {
            lighting.sun_ambient = c;
            if lighting.is_night {
                lighting.moon_ambient = c;
            }
        }
    }
    if let Some(c) = ov.dyn_ambient {
        lighting.dyn_ambient = c;
    }
    if let Some(on) = ov.fog_on {
        lighting.sun_fog_on = on;
        lighting.moon_fog_on = on;
    }
    if let Some(near) = ov.fog_near {
        lighting.sun_fog_near = near;
        if lighting.is_night {
            lighting.moon_fog_near = near;
        }
    }
    if let Some(far) = ov.fog_far {
        lighting.sun_fog_far = far;
        if lighting.is_night {
            lighting.moon_fog_far = far;
        }
    }
    if let Some(c) = ov.fog_colour {
        lighting.sun_fog_colour = c;
        if lighting.is_night {
            lighting.moon_fog_colour = c;
        }
    }
    if lighting.default_env_map.as_deref().is_none_or(|s| s.trim().is_empty())
        && let Some(env) = &ov.default_env_map
    {
        lighting.default_env_map = Some(env.clone());
    }
}

fn item_to_i64(item: &Item) -> Option<i64> {
    item.as_value().and_then(Value::as_integer)
}

fn item_to_f32(item: &Item) -> Option<f32> {
    let v = item.as_value()?;
    if let Some(f) = v.as_float() {
        Some(f as f32)
    } else {
        v.as_integer().map(|i| i as f32)
    }
}

fn item_to_bool(item: &Item) -> Option<bool> {
    item.as_value().and_then(Value::as_bool)
}

fn item_to_str(item: &Item) -> Option<&str> {
    item.as_value().and_then(Value::as_str)
}

fn item_to_vec3(item: &Item) -> Option<[f32; 3]> {
    let arr = item.as_value()?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    let val_f32 = |v: &Value| -> Option<f32> {
        if let Some(f) = v.as_float() {
            Some(f as f32)
        } else {
            v.as_integer().map(|i| i as f32)
        }
    };
    Some([
        val_f32(arr.get(0)?)?,
        val_f32(arr.get(1)?)?,
        val_f32(arr.get(2)?)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TOML: &str = r#"
version = 1

[modules.601dan]
category = "planetary_exterior"
sun_direction = [0.58, -0.42, 0.70]
sun_diffuse = [0.96, 0.78, 0.52]
sun_intensity = 1.15
sun_ambient = [0.22, 0.24, 0.28]
dyn_ambient = [0.24, 0.25, 0.27]
hemi_sky = [0.30, 0.36, 0.46]
hemi_ground = [0.22, 0.19, 0.14]
sun_shadows = true
shadow_strength = 0.78
shadow_bias = 0.0008
shadow_ortho_half = 85.0
fog_on = true
fog_near = 42.0
fog_far = 310.0
fog_colour = [0.38, 0.42, 0.44]
default_env_map = "cm_bright"
sky_dome = "dantooine_golden"
env_detail_strength = 0.28

[modules.101per]
category = "station_interior"
sun_direction = [0.0, 0.0, 1.0]
sun_intensity = 0.0
hemi_sky = [0.16, 0.18, 0.22]
hemi_ground = [0.10, 0.09, 0.08]
sun_shadows = false
shadow_strength = 0.0
env_detail_strength = 0.22
"#;

    #[test]
    fn parses_planetary_lighting_toml_and_normalizes_sun_direction() {
        let cat = PlanetaryLightingCatalog::from_toml_str(SAMPLE_TOML).expect("valid toml");
        assert_eq!(cat.version, 1);
        let dan = cat.get("601DAN").expect("case-insensitive module lookup");
        assert_eq!(dan.category, "planetary_exterior");
        let dir_len = Vec3::from(dan.sun_direction).length();
        assert!((dir_len - 1.0).abs() < 1e-5, "sun_direction must be normalized, got {dir_len}");
        assert!(dan.sun_shadows);
        assert_eq!(dan.sun_intensity, 1.15);
        assert_eq!(dan.shadow_ortho_half, 85.0);
        assert_eq!(dan.sky_dome.as_deref(), Some("dantooine_golden"));
        assert_eq!(dan.default_env_map.as_deref(), Some("cm_bright"));
        assert!((dan.env_detail_strength - 0.28).abs() < 1e-6);

        let per = cat.get("101per").expect("101per present");
        assert!(!per.sun_shadows);
        assert_eq!(per.sun_intensity, 0.0);
    }

    #[test]
    fn apply_override_updates_lighting_and_respects_existing_default_env_map() {
        let cat = PlanetaryLightingCatalog::from_toml_str(SAMPLE_TOML).unwrap();
        let dan = cat.get("601dan").unwrap();

        let mut lighting = Lighting {
            is_night: true,
            default_env_map: Some("cm_dantooine".to_string()),
            ..Default::default()
        };
        apply_override(&mut lighting, dan);
        assert!(lighting.sun_map_enabled);
        assert!(lighting.sun_shadows);
        assert_eq!(lighting.sun_intensity, 1.15);
        assert_eq!(lighting.default_env_map.as_deref(), Some("cm_dantooine"));
        let active = lighting.active();
        assert_eq!(active.diffuse, [0.96, 0.78, 0.52]);
        assert_eq!(active.ambient, [0.22, 0.24, 0.28]);
        assert_eq!(active.fog_near, 42.0);
        assert_eq!(active.fog_far, 310.0);
        assert!(active.sun_map_enabled);

        // Blank default_env_map adopts the TOML fallback.
        let mut blank_env = Lighting::default();
        apply_override(&mut blank_env, dan);
        assert_eq!(blank_env.default_env_map.as_deref(), Some("cm_bright"));
    }

    #[test]
    fn missing_pack_dir_returns_none_gracefully() {
        assert!(PlanetaryLightingCatalog::load_from_pack(Path::new("nonexistent_pack_dir_xyz")).is_none());
    }

    #[test]
    fn parses_interior_ceiling_clip_and_light_boost_and_applies_cleanly() {
        let toml = r#"
version = 1

[modules.003ebo]
category = "ship_interior"
sun_direction = [0.24, -0.26, 0.935]
sun_diffuse = [0.0, 0.0, 0.0]
sun_intensity = 0.0
sun_shadows = false
shadow_strength = 0.0
shadow_ortho_half = 24.0
interior_ceiling_clip = 2.35
interior_light_boost = 0.52
interior_shadow_strength = 0.68
interior_key_diffuse = [0.92, 0.94, 0.98]
interior_key_intensity = 0.56
"#;
        let cat = PlanetaryLightingCatalog::from_toml_str(toml).expect("valid interior toml");
        let ebo = cat.get("003ebo").expect("003ebo entry");
        assert!((ebo.interior_ceiling_clip - 2.35).abs() < 1e-6);
        assert!((ebo.interior_light_boost - 0.52).abs() < 1e-6);
        assert!((ebo.interior_shadow_strength - 0.68).abs() < 1e-6);
        assert!(!ebo.sun_shadows, "sealed interior keeps outdoor sun_shadows = false");

        let mut lighting = Lighting::default();
        apply_override(&mut lighting, ebo);
        let active = lighting.active();
        assert!((active.interior_ceiling_clip - 2.35).abs() < 1e-6);
        assert!((active.interior_light_boost - 0.52).abs() < 1e-6);
        assert!((active.shadow_strength - 0.68).abs() < 1e-6);
        assert!(active.sun_map_enabled, "interior_ceiling_clip enables Pass 0 interior shadows");
        assert!(
            active.diffuse[0] <= 0.05 && active.ambient == [0.0, 0.0, 0.0],
            "sealed interior must suppress gidy_sun/gidy_sun_amb flood, got diffuse={:?}",
            active.diffuse
        );
        let effective_key = Vec3::from(active.diffuse) * active.sun_intensity;
        let expected_key = Vec3::from([0.92, 0.94, 0.98]) * 0.56;
        assert!(
            (effective_key - expected_key).length() < 1e-4,
            "globals.sun_colour product must match interior_key_diffuse * interior_key_intensity"
        );
    }

    #[test]
    fn repo_planetary_lighting_toml_exteriors_satisfy_invariants_if_present() {
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return;
        };
        let Some(cat) = PlanetaryLightingCatalog::load_from_pack(&pack_dir) else {
            return;
        };
        assert!(!cat.modules.is_empty());
        for (name, ov) in &cat.modules {
            if matches!(ov.category.as_str(), "planetary_exterior" | "void_exterior") {
                assert!(ov.sun_shadows, "{name}: exterior must enable sun_shadows");
                assert!(ov.sun_intensity >= 0.65, "{name}: exterior sun_intensity {} < 0.65", ov.sun_intensity);
                assert!(ov.sun_direction[2] >= 0.25, "{name}: exterior sun_direction.z {} < 0.25", ov.sun_direction[2]);
                assert_eq!(ov.interior_ceiling_clip, 0.0, "{name}: exterior must not enable interior ceiling clip");
            }
        }
        // Verify Ebon Hawk & Telos interiors enable ceiling-clipped interior shadows & light throw.
        for interior in ["003ebo", "201tel", "202tel", "204tel", "207tel", "262tel"] {
            let ov = cat.get(interior).unwrap_or_else(|| panic!("missing {interior}"));
            assert!(ov.interior_ceiling_clip > 1.5, "{interior} must set interior_ceiling_clip > 1.5");
            assert!(ov.interior_light_boost >= 0.12, "{interior} must set interior_light_boost >= 0.12");
            assert!(
                ov.sun_shadows || ov.interior_shadow_strength > 0.4,
                "{interior} must enable interior shadow strength"
            );
        }
    }

    #[test]
    fn telos_sky_domes_and_exterior_overrides_satisfy_invariants_if_present() {
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return;
        };
        let Some(cat) = PlanetaryLightingCatalog::load_from_pack(&pack_dir) else {
            return;
        };

        // All Citadel Station orbital modules explicitly declare `telos_citadel` sky dome.
        for module in [
            "201tel", "202tel", "203tel", "204tel", "208tel", "209tel", "220tel", "221tel",
            "222tel",
        ] {
            let ov = cat.get(module).unwrap_or_else(|| panic!("missing {module} in planetary_lighting.toml"));
            assert_eq!(
                ov.sky_dome.as_deref(),
                Some("telos_citadel"),
                "{module} must map to telos_citadel sky_dome"
            );
        }
        for module in ["231tel", "233tel"] {
            let ov = cat.get(module).unwrap_or_else(|| panic!("missing {module}"));
            assert_eq!(ov.sky_dome.as_deref(), Some("telos_orbital"));
        }
        assert_eq!(
            cat.get("261tel").and_then(|ov| ov.sky_dome.as_deref()),
            Some("telos_polar")
        );

        // Verify 4K Telos sky dome PNGs: power-of-two >= 4096x2048, bloom-safe (<= 208),
        // and seamless horizontal 360-degree wrap across column 0 vs column width-1.
        let tex_dir = pack_dir.join("textures");
        for sky_png in [
            "pr_sky_telos_citadel.png",
            "pr_sky_telos.png",
            "pr_sky_telos_polar.png",
        ] {
            let path = tex_dir.join(sky_png);
            let file = fs::File::open(&path)
                .unwrap_or_else(|e| panic!("missing Telos sky dome {}: {e}", path.display()));
            let mut dec = png::Decoder::new(std::io::BufReader::new(file));
            dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            let mut reader = dec.read_info().expect("valid PNG header");
            let mut buf = vec![0u8; reader.output_buffer_size().expect("PNG output size")];
            let info = reader.next_frame(&mut buf).expect("valid PNG frame");
            assert!(
                info.width >= 4096 && info.height >= 2048,
                "{sky_png} must be >= 4096x2048 for crisp pinpoint stars, got {}x{}",
                info.width,
                info.height
            );
            assert_eq!(info.width, info.height * 2, "{sky_png} must keep 2:1 equirectangular aspect");
            let stride = info.line_size;
            let bpp = match info.color_type {
                png::ColorType::Rgb => 3,
                png::ColorType::Rgba => 4,
                other => panic!("{sky_png}: unexpected PNG color type {other:?}"),
            };
            let mut max_rgb = 0u8;
            let mut seam_diff_sum = 0u64;
            let mut seam_samples = 0u64;
            for y in 0..info.height as usize {
                let row = &buf[y * stride..y * stride + info.width as usize * bpp];
                for px in row.chunks_exact(bpp) {
                    max_rgb = max_rgb.max(px[0]).max(px[1]).max(px[2]);
                }
                let left = &row[0..3];
                let right = &row[(info.width as usize - 1) * bpp..(info.width as usize - 1) * bpp + 3];
                for c in 0..3 {
                    seam_diff_sum += left[c].abs_diff(right[c]) as u64;
                    seam_samples += 1;
                }
            }
            assert!(
                max_rgb <= 208,
                "{sky_png}: max RGB {max_rgb} exceeds bloom-safe ceiling 208"
            );
            let mean_seam = seam_diff_sum as f64 / seam_samples.max(1) as f64;
            assert!(
                mean_seam < 4.0,
                "{sky_png}: horizontal 0/360 wrap seam diff {mean_seam:.2} >= 4.0"
            );
        }

        // Verify all 11 Citadel exterior tower, skyline, Ravager, and viewport glass overrides exist.
        let ov_dir = tex_dir.join("overrides");
        for name in [
            "tel_sstn.png",
            "tel_sstn2.png",
            "tel_sstn3.png",
            "tel_sstn4.png",
            "tel_sstn5.png",
            "tel_sstn6.png",
            "tel_sstn7.png",
            "tel_bdrp.png",
            "tel_stsf.png",
            "tel_rav.png",
            "tel_wn03.png",
        ] {
            let path = ov_dir.join(name);
            let file = fs::File::open(&path)
                .unwrap_or_else(|e| panic!("missing Telos exterior override {}: {e}", path.display()));
            let dec = png::Decoder::new(std::io::BufReader::new(file));
            let reader = dec.read_info().expect("valid override PNG");
            let info = reader.info();
            assert!(
                info.width >= 512 && info.height >= 512,
                "{name} must be >= 512x512, got {}x{}",
                info.width,
                info.height
            );
        }
    }

    #[test]
    fn telos_surface_231tel_radiant_coastal_sun_and_232tel_subterranean_invariants() {
        let ov231 = telos_surface_231tel_override();
        assert_eq!(ov231.category, "planetary_exterior");
        let dir = Vec3::from(ov231.sun_direction);
        assert!((dir.length() - 1.0).abs() < 1e-4, "sun_direction must be unit length");
        assert!(dir.x > 0.45 && dir.y > 0.55 && dir.z >= 0.35 && dir.z <= 0.55,
            "231tel sun must shine from ENE coastal sky at crisp ~26 deg elevation, got {dir:?}");
        let diff = ov231.sun_diffuse.expect("231tel sun_diffuse");
        assert!(diff[0] > diff[1] && diff[1] > diff[2],
            "231tel sunlight must be warm golden-white (R > G > B), got {diff:?}");
        assert!(ov231.sun_intensity >= 1.15, "231tel sun_intensity must feel radiant");
        assert!(ov231.hemi_sky[2] > ov231.hemi_sky[0] * 2.0,
            "231tel hemi_sky must deliver crisp cerulean sky bounce, got {:?}", ov231.hemi_sky);
        assert!(ov231.sun_shadows && ov231.shadow_strength >= 0.80);
        assert!(ov231.fog_far.unwrap_or(0.0) >= 850.0,
            "231tel fog_far must keep distant offshore Restoration Shield pylons crisp");
        assert_eq!(ov231.sky_dome.as_deref(), Some("telos_orbital"));
        assert_eq!(ov231.interior_ceiling_clip, 0.0);

        let mut lighting = Lighting::default();
        apply_override(&mut lighting, &ov231);
        assert!(lighting.sun_shadows && lighting.sun_map_enabled);
        assert_eq!(lighting.active().diffuse, TELOS_231_SUN_DIFFUSE);

        // Verify live pack catalog applies 231tel/233tel radiant upgrade while keeping 232tel subterranean
        // and Citadel Station 201tel..209tel completely untouched.
        if let Some(pack_dir) = crate::discover_pack_dir()
            && let Some(cat) = PlanetaryLightingCatalog::load_from_pack(&pack_dir)
        {
            let live_231 = cat.get("231tel").expect("231tel present");
            assert_eq!(live_231.sun_diffuse, Some(TELOS_231_SUN_DIFFUSE));
            assert!(live_231.sun_intensity >= 1.20);
            let live_232 = cat.get("232tel").expect("232tel present");
            assert_eq!(live_232.category, "subterranean");
            assert!(!live_232.sun_shadows, "232tel subterranean base must remain indoor");
            let live_261 = cat.get("261tel").expect("261tel present");
            assert_eq!(live_261.sun_diffuse, Some([0.78, 0.86, 0.96]));
            assert!((live_261.sun_intensity - 1.08).abs() < 1e-4);
            assert_eq!(live_261.sky_dome.as_deref(), Some("telos_polar"));
            assert_eq!(
                cat.get("204tel").and_then(|m| m.sky_dome.as_deref()),
                Some("telos_citadel")
            );
            // Verify bespoke 4K pr_tel_surf_sky.png if generated in pack/textures
            let surf_sky = pack_dir.join("textures").join("pr_tel_surf_sky.png");
            if surf_sky.is_file() {
                let file = fs::File::open(&surf_sky).expect("open pr_tel_surf_sky.png");
                let mut dec = png::Decoder::new(std::io::BufReader::new(file));
                dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
                let mut reader = dec.read_info().expect("valid PNG header");
                let mut buf = vec![0u8; reader.output_buffer_size().expect("PNG size")];
                let info = reader.next_frame(&mut buf).expect("valid PNG frame");
                assert!(info.width >= 4096 && info.height >= 2048);
                assert_eq!(info.width, info.height * 2);
                let stride = info.line_size;
                let bpp = match info.color_type {
                    png::ColorType::Rgb => 3,
                    png::ColorType::Rgba => 4,
                    other => panic!("unexpected color type {other:?}"),
                };
                let mut max_rgb = 0u8;
                let mut seam_diff = 0u64;
                for y in 0..info.height as usize {
                    let row = &buf[y * stride..y * stride + info.width as usize * bpp];
                    for px in row.chunks_exact(bpp) {
                        max_rgb = max_rgb.max(px[0]).max(px[1]).max(px[2]);
                    }
                    let l = &row[0..3];
                    let r = &row[(info.width as usize - 1) * bpp..(info.width as usize - 1) * bpp + 3];
                    for c in 0..3 {
                        seam_diff += l[c].abs_diff(r[c]) as u64;
                    }
                }
                assert!(max_rgb <= 208, "pr_tel_surf_sky.png max_rgb {max_rgb} > 208");
                let mean_seam = seam_diff as f64 / (info.height as usize * 3) as f64;
                assert!(mean_seam < 2.0, "pr_tel_surf_sky.png wrap seam {mean_seam:.2} >= 2.0");
            }
        }
    }
}
