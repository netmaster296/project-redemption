//! The client creature's footstep audio and real-time surface VFX:
//!
//! 1. **Exe-faithful `CombatHost` footstep hook (`footstep`, `do_footstep_visual`)** with
//!    upgraded per-surface audio coverage across all KOTOR II `surfacemat.2da` materials
//!    (Sand/Beach, Shallow Water/Puddles/Swamp/DeepWater, Grass, Dirt, Stone/Basalt, Metal,
//!    Wood, Leaves, Carpet) so zero walkable surfaces are silent or monotone.
//! 2. **Real-time Sand & Shallow-Water Surface VFX (`FootstepSurfaceState`)** rendered via
//!    ring-buffered procedural `SceneEmitter`s:
//!    - **Beach / Sand:** Alternating left/right depressed armored bootprint decals aligned
//!      flush to sloped walkmesh triangles and rotated to creature facing heading, persisting
//!      ~6.8 s with smooth alpha fade, plus speed-scaled sunlit sand-kick dust puffs.
//!    - **Shallow Coastal Water:** Super Mario Sunshine-style staggered concentric expanding
//!      turquoise/white water ripple rings + sunlit specular crest glint on the water plane,
//!      sparkling arcing splash droplets + spray crown, and a 16-slot live `WaterRippleImpact`
//!      ring buffer feeding `telos_surface.rs`'s GPU ocean ripple/caustic shader.
//!    - **Party-Wide Stride-Cadence Tracking:** Drives player AND following party members on
//!      real foot-plant phase (`snd_footstep` animation events with automatic stride-distance
//!      fallback for clips/companions lacking event tags, never firing every frame).

use std::collections::HashMap;
use std::rc::Rc;

use glam::{Quat, Vec3};
use tsl_formats::twoda::TwoDA;

use crate::creature_combat::{
    Bits3, CombatHost, FOOTSTEP_PITCH, FOOTSTEP_TYPE, ROLLING, SIZE_CATEGORY, SURFACE_NAME, appearance_row, peek_u8, peek_u16, table,
};
use crate::particles::{Emitter, EmitterDef, Particle, ParticleBlend, Render, Update, Values, flag, key};
use crate::resources::LoadedTexture;

/// The animations whose steps leave a visual (DoFootstepVisual's list).
pub const STEP_ANIMATIONS: [u16; 9] = [0x2712, 0x2713, 0x2714, 0x275e, 0x275f, 0x2764, 0x2765, 0x2766, 0x2767];
/// The effects by kind (0 splash, 1 dust, 2 leaf).
pub const STEP_EFFECTS: [&str; 3] = ["fx_step_splash", "fx_step_dust", "fx_step_leaf"];

/// Canonical shallow coastal bay wading water plane Z in `231tel` (Telos Surface Restoration Zone),
/// synced 1:1 with `telos_surface::DEFAULT_TELOS_SURFACE_WATER_Z` (`Z = 94.09`, ankle-deep over
/// `WOK mat 13` `Z = 94.023`).
pub const TELOS_SURFACE_WATER_Z: f32 = 94.09;
/// Ring-buffer cap matching `telos_surface.rs::MAX_DYNAMIC_WATER_RIPPLES`.
pub const MAX_DYNAMIC_WATER_RIPPLES: usize = 16;
/// Lifetime (seconds) of a GPU water ripple impact record.
pub const WATER_RIPPLE_IMPACT_LIFE_S: f32 = 1.95;
/// Persistence duration (seconds) of depressed sand/dirt footprint decals (within 5-8 s).
pub const FOOTPRINT_LIFE_S: f32 = 6.8;
/// Maximum simultaneous sand footprint decals (ring-buffered, zero perf regression).
pub const MAX_SAND_FOOTPRINTS: usize = 96;
/// Maximum simultaneous inland dirt footprint decals.
pub const MAX_DIRT_FOOTPRINTS: usize = 64;
/// Maximum simultaneous polar snow footprint decals (`261tel`).
pub const MAX_SNOW_FOOTPRINTS: usize = 96;
/// Maximum simultaneous sand/dirt/snow kick dust puffs.
pub const MAX_SAND_DUST_PARTICLES: usize = 96;
/// Maximum simultaneous primary water ripple rings.
pub const MAX_WATER_RIPPLE_RINGS: usize = 72;
/// Maximum simultaneous additive sunlit ripple glint rings.
pub const MAX_WATER_GLINT_RINGS: usize = 48;
/// Maximum simultaneous arcing water splash droplets.
pub const MAX_WATER_DROPLETS: usize = 128;
/// Maximum simultaneous sunlit water spray crown sparkles.
pub const MAX_WATER_MIST: usize = 48;
/// Maximum queued staggered echo ripple rings waiting to spawn.
pub const MAX_PENDING_RINGS: usize = 64;

/// Lateral half-stance distance (meters) from creature centerline to left/right boot center.
pub const BOOT_LATERAL_OFFSET_M: f32 = 0.14;
/// Vertical lift (meters) along ground normal so footprint decals stay flush with zero Z-fighting.
pub const FOOTPRINT_NORMAL_LIFT_M: f32 = 0.022;
/// Vertical lift (meters) above water plane so concentric water ripples render cleanly over water.
pub const WATER_RIPPLE_SURFACE_LIFT_M: f32 = 0.026;

fn f(x: f32) -> f64 {
    f64::from(x)
}

fn fl(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// The footstep's priority group: 0x13 for the player's creature, 0x14 for SIZECATEGORY 1..3, else 0x12.
pub fn footstep_group(player: bool, size: i32) -> u8 {
    if player {
        0x13
    } else if (1..=3).contains(&size) {
        0x14
    } else {
        0x12
    }
}

/// What the surface leaves after the sound: the dust (1), a splash, the creak
/// (5), or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepVisual {
    Dust,
    Splash,
    Creak,
    None,
}

pub fn step_visual(surface: i32) -> StepVisual {
    match surface {
        1 => StepVisual::Dust,
        6 | 11 | 12 | 13 => StepVisual::Splash,
        5 => StepVisual::Creak,
        _ => StepVisual::None,
    }
}

/// Semantic walkmesh surface category driving BOTH distinct per-surface footstep audio
/// and real-time ground/water VFX across `231tel`, `232tel`, `233tel`, and all KOTOR II areas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceKind {
    /// Sunlit beach / coastal sand (`231telD` beach `mat 1`, or explicit `Sand` surface).
    Sand,
    /// Deep polar snow (`261teld` `mat 9` snow plateau, or explicit `Snow` surface).
    Snow,
    /// Shallow coastal bay, puddles, creeks, swamp, or water (`mat 6, 11, 12, 13, 17`).
    ShallowWater,
    /// Lush grass / meadows (`mat 3, 19`).
    Grass,
    /// Inland dirt / soil / crater ground (`mat 1` away from beach, `mat 0`).
    Dirt,
    /// Basalt rock / stone (`mat 4`).
    Stone,
    /// Military base steel / durasteel decking & metal thresholds (`mat 10, 18`).
    Metal,
    /// Timber / wood decking (`mat 5`).
    Wood,
    /// Fallen foliage / leaf litter (`mat 14`).
    Leaves,
    /// Carpeted / fabric interior flooring (`mat 9`).
    Carpet,
    /// Non-walkable / pit / undefined surface.
    None,
}

impl SurfaceKind {
    /// Natural fractional pitch variance (`0.0..=1.0`) tailored per surface so consecutive
    /// strides never sound robotic or monotone (retail `footstepsounds.2da` rows 0..3 have `0.0`).
    pub fn default_pitch_variance(self) -> f32 {
        match self {
            SurfaceKind::ShallowWater => 0.12,
            SurfaceKind::Sand | SurfaceKind::Snow => 0.11,
            SurfaceKind::Leaves | SurfaceKind::Wood => 0.10,
            SurfaceKind::Grass => 0.09,
            SurfaceKind::Dirt | SurfaceKind::Stone | SurfaceKind::Metal | SurfaceKind::Carpet => 0.08,
            SurfaceKind::None => 0.0,
        }
    }

    /// True if this surface leaves depressed bootprint decals & kick-up dust/powder puffs.
    pub fn leaves_footprints(self) -> bool {
        matches!(self, SurfaceKind::Sand | SurfaceKind::Dirt | SurfaceKind::Snow)
    }

    /// True if this surface spawns concentric water ripple rings & splash droplets.
    pub fn is_water(self) -> bool {
        self == SurfaceKind::ShallowWater
    }
}

/// Area biome context disambiguating shared KOTOR II `surfacemat.2da` IDs (`mat 1` = beach sand
/// vs crater dirt on `231tel`/`233tel`, `mat 9` = polar snow vs interior carpet on `261tel`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaFootstepBiome {
    #[default]
    Generic,
    /// Telos IV Surface Restoration Zone (`231tel` / `233tel`).
    TelosSurface,
    /// Telos IV Polar Plateau (`261tel`, where outdoor `261teld` snow uses `mat 9` at `X < 500`).
    TelosPolar,
}

/// Classifies a walkmesh triangle's `surfacemat.2da` material row into a [`SurfaceKind`].
///
/// Uses BOTH the `surfacemat.2da` `Label`/`Name` columns (when loaded) AND verified KOTOR II
/// numeric surface IDs, plus `231tel` coastal beach disambiguation (`mat 1` at coastal elevation
/// `Z < 100.0` or `Y > 280.0` is `Sand`, whereas `231telA` crash crater `Z >= 100.0` is `Dirt`)
/// and `261tel` polar snow disambiguation (`mat 9` outdoors at `X < 500.0` is `Snow`).
/// Note: in `231tel`, dry beach (`mat 1`, `Z=93.99..94.24`) and shallow coastal bay water
/// (`mat 13`, `Z=94.02..94.16`) overlap in Z, so walkmesh material ID ALWAYS governs the
/// shoreline boundary -- dry `mat 1` sand is never falsely promoted to water!
/// Exact 13-knot Catmull-Rom `231telD` coastal bay shoreline Y(x) matching
/// `telos_surface::telos_bay_shore_y` and `TELOS_SURFACE_WGSL::telos_bay_shore_y` 1:1 so
/// shallow-water ripple rings ONLY fire inside visible translucent water (never on dry beach sand!).
#[inline]
pub fn telos_bay_shore_y(world_x: f32) -> f32 {
    crate::telos_surface::telos_bay_shore_y(world_x)
}

pub fn classify_surface_material(
    surface_row: i32,
    surfacemat: Option<&TwoDA>,
    world_pos: [f32; 3],
    water_level_z: Option<f32>,
    biome: AreaFootstepBiome,
) -> SurfaceKind {
    let is_telos_surface = biome == AreaFootstepBiome::TelosSurface;
    let is_telos_polar_outdoors = biome == AreaFootstepBiome::TelosPolar && world_pos[0] < 500.0;
    // On `231telD` coastal bay, `WOK mat 13` extends slightly south onto dry beach sand at some cove
    // points; keep steps strictly south of the visible ocean waterline classified as beach `Sand`!
    let dry_beach_edge_on_bay = is_telos_surface
        && surface_row == 13
        && world_pos[1] > 270.0
        && world_pos[1] < telos_bay_shore_y(world_pos[0]);
    if dry_beach_edge_on_bay {
        return SurfaceKind::Sand;
    }

    // Row 0 (`NotDefined` in retail `surfacemat.2da`, whose display Name is `"Dirt"`) must NEVER
    // classify as beach sand or dirt decals!
    if surface_row <= 0 {
        return SurfaceKind::None;
    }

    // 1. Check explicit `surfacemat.2da` Label / Name strings first (supports mods & custom rows).
    if let Some(table) = surfacemat
        && (surface_row as usize) < table.rows()
    {
        let r = surface_row as usize;
        let label = table.get(r, "label").unwrap_or("").trim().to_ascii_lowercase();
        let name = table.get(r, "name").unwrap_or("").trim().to_ascii_lowercase();
        if label == "notdefined" {
            return SurfaceKind::None;
        }
        let has = |needle: &str| label.contains(needle) || name.contains(needle);
        if has("water") || has("puddle") || has("swamp") || label == "mud" {
            return SurfaceKind::ShallowWater;
        }
        if has("snow") {
            return SurfaceKind::Snow;
        }
        if has("sand") {
            return SurfaceKind::Sand;
        }
        if has("grass") {
            return SurfaceKind::Grass;
        }
        if has("metal") {
            return SurfaceKind::Metal;
        }
        if has("stone") || has("rock") {
            return SurfaceKind::Stone;
        }
        if has("wood") {
            return SurfaceKind::Wood;
        }
        if has("leaf") || has("leaves") {
            return SurfaceKind::Leaves;
        }
        if has("carpet") {
            return if is_telos_polar_outdoors { SurfaceKind::Snow } else { SurfaceKind::Carpet };
        }
        if has("dirt") {
            return if is_telos_polar_outdoors {
                SurfaceKind::Snow
            } else {
                classify_dirt_vs_sand(world_pos, water_level_z, is_telos_surface)
            };
        }
        if label == "door" {
            return SurfaceKind::Metal;
        }
    }

    // 2. Authoritative KOTOR II `surfacemat.2da` numeric row mapping.
    match surface_row {
        6 | 11 | 12 | 13 | 17 => SurfaceKind::ShallowWater,
        1 => {
            if is_telos_polar_outdoors {
                SurfaceKind::Snow
            } else {
                classify_dirt_vs_sand(world_pos, water_level_z, is_telos_surface)
            }
        }
        3 | 19 => SurfaceKind::Grass,
        4 => SurfaceKind::Stone,
        5 => SurfaceKind::Wood,
        9 => {
            if is_telos_polar_outdoors {
                SurfaceKind::Snow
            } else {
                SurfaceKind::Carpet
            }
        }
        10 | 18 => SurfaceKind::Metal,
        14 => SurfaceKind::Leaves,
        _ => SurfaceKind::None,
    }
}

fn classify_dirt_vs_sand(world_pos: [f32; 3], water_level_z: Option<f32>, is_telos_surface: bool) -> SurfaceKind {
    // In `231tel` (Telos Surface Restoration Zone), retail `231telD` coastal beach sand (`mat 1`)
    // exists strictly along the north bay shoreline (`X=299..426, Y=281.5..316.0, Z=93.6..94.7`).
    // Returning early prevents `water_level_z` from misclassifying south-canyon cliffs (`Z ~ 94.1`) as sand!
    if is_telos_surface {
        return if (299.0..=426.0).contains(&world_pos[0])
            && (281.5..=316.0).contains(&world_pos[1])
            && (93.6..=94.7).contains(&world_pos[2])
        {
            SurfaceKind::Sand
        } else {
            SurfaceKind::Dirt
        };
    }
    if let Some(wz) = water_level_z
        && (world_pos[2] - wz).abs() <= 1.25
    {
        return SurfaceKind::Sand;
    }
    SurfaceKind::Dirt
}

/// Selected retail KOTOR II footstep WAV resref and pitch variance for a single stride.
#[derive(Clone, Debug, PartialEq)]
pub struct FootstepAudioChoice {
    pub sound: String,
    pub pitch_variance: f32,
}

/// Returns the verified retail `sounds.bif` footstep clip pool for a `(SurfaceKind, step_row)`.
/// Every resref listed here is verified present in retail KOTOR II `chitin.key` (`sounds.bif`).
pub fn verified_surface_clip_pool(surface: SurfaceKind, step_row: i32) -> &'static [&'static str] {
    match step_row {
        5 => &["fs_stomp1", "fs_stomp2", "fs_stomp3"],
        6 => &["fs_flap"],
        7 => &["fs_flaphuge"],
        _ => match surface {
            // Mix both water & puddle clips so shallow bay wading has 4 rich distinct splash hits
            // instead of vanilla's 67%-repeated `fs_puddle2`!
            SurfaceKind::ShallowWater => &["fs_water1", "fs_puddle1", "fs_water2", "fs_puddle2"],
            SurfaceKind::Sand | SurfaceKind::Dirt => &["fs_dirt1", "fs_dirt2", "fs_dirt3"],
            SurfaceKind::Grass => &["fs_grass1", "fs_grass2", "fs_grass3"],
            SurfaceKind::Stone => match step_row {
                1 => &["fs_stone_hard1", "fs_stone_hard2", "fs_stone_hard3"],
                2 => &["fs_stone_droid1", "fs_stone_droid2"],
                3 => &["fs_stone_drhvy1", "fs_stone_drhvy2"],
                _ => &["fs_stone_soft1", "fs_stone_soft2", "fs_stone_soft3"],
            },
            SurfaceKind::Wood => match step_row {
                1 => &["fs_stone_hard1", "fs_stone_hard2", "fs_stone_hard3"],
                2 => &["fs_stone_droid1", "fs_stone_droid2"],
                3 => &["fs_stone_drhvy1", "fs_stone_drhvy2"],
                _ => &["fs_stone_soft1", "fs_stone_soft2", "fs_stone_soft3"],
            },
            SurfaceKind::Metal => match step_row {
                1 => &["fs_metal_hard1", "fs_metal_hard2", "fs_metal_hard3"],
                2 => &["fs_metal_droid1", "fs_metal_droid2"],
                3 => &["fs_metal_drhvy1", "fs_metal_drhvy2"],
                _ => &["fs_metal_soft1", "fs_metal_soft2", "fs_metal_soft3"],
            },
            SurfaceKind::Leaves => &["fs_leaf1", "fs_leaf2"],
            SurfaceKind::Carpet | SurfaceKind::Snow => &["fs_carpet1", "fs_carpet2"],
            SurfaceKind::None => &[],
        },
    }
}

/// Picks a clip from `pool` avoiding immediate consecutive repeats of `last_clip`.
fn pick_non_repeating(pool: &[&str], last_clip: Option<&str>, rand_val: u32) -> Option<String> {
    if pool.is_empty() {
        return None;
    }
    if pool.len() == 1 {
        return Some(pool[0].to_string());
    }
    let start = (rand_val as usize) % pool.len();
    if let Some(prev) = last_clip
        && pool[start].eq_ignore_ascii_case(prev)
    {
        let next = (start + 1 + ((rand_val as usize / pool.len()) % (pool.len() - 1))) % pool.len();
        return Some(pool[next].to_string());
    }
    Some(pool[start].to_string())
}

/// Resolves an authentic, verified-existing, pitch-varied footstep clip for ANY surface material
/// and creature `FootstepType`, filling all vanilla gaps (`Swamp`, `DeepWater`, `Door`, `Shuffle`,
/// monotone `0.0` pitch, and repetitive `fs_puddle2` on `231tel` coastal water).
#[allow(clippy::too_many_arguments)]
pub fn resolve_surface_footstep_sound(
    surface: SurfaceKind,
    raw_surface: i32,
    step_row: i32,
    footstepsounds: Option<&TwoDA>,
    surfacemat: Option<&TwoDA>,
    last_clip: Option<&str>,
    rand_val: u32,
    speed: f32,
) -> Option<FootstepAudioChoice> {
    if surface == SurfaceKind::None {
        return None;
    }
    // Check `Rolling` in `footstepsounds.2da` (e.g. T3-M4, G0-T0): rolling droids use WalkLoop on dry ground,
    // but still emit audible water splashes when rolling through shallow coastal water!
    let is_rolling = footstepsounds
        .and_then(|t| (step_row >= 0 && (step_row as usize) < t.rows()).then(|| t.get(step_row as usize, "rolling")))
        .flatten()
        .is_some_and(|v| {
            let s = v.trim();
            !s.is_empty() && s != "****"
        });
    if is_rolling && !surface.is_water() {
        return None;
    }

    // Effective row: map empty `Shuffle` row 4 (or out-of-range rows) to `Soft` (0) so zero creatures are silent.
    let eff_row = if step_row == 4 || step_row < 0 { 0 } else { step_row };
    let table_pitch = footstepsounds
        .filter(|t| (eff_row as usize) < t.rows())
        .and_then(|t| t.get(eff_row as usize, "pitchoffset"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);

    // Subtle speed-sensitive pitch jitter boost so running splashes & beach sprints sound livelier than slow walks.
    let speed_bonus = ((speed - 1.5).clamp(0.0, 5.0) / 5.0) * 0.03;
    let base_pitch = surface.default_pitch_variance() + speed_bonus;
    let pitch_variance = if table_pitch.abs() > 0.001 { table_pitch.abs().clamp(0.04, 0.35) } else { base_pitch };

    // Shallow water always rotates through our full 4-clip splash pool (`fs_water1/2` + `fs_puddle1/2`)
    // unless creature is winged/stomp.
    if surface == SurfaceKind::ShallowWater && !matches!(eff_row, 5 | 6 | 7) {
        let pool = verified_surface_clip_pool(SurfaceKind::ShallowWater, eff_row);
        let sound = pick_non_repeating(pool, last_clip, rand_val)?;
        return Some(FootstepAudioChoice { sound, pitch_variance });
    }

    // Try authentic `surfacemat.2da` -> `footstepsounds.2da` lookup first (preserving modded tables!).
    if let (Some(fs), Some(sm)) = (footstepsounds, surfacemat)
        && raw_surface >= 0
        && (raw_surface as usize) < sm.rows()
        && (eff_row as usize) < fs.rows()
    {
        let base_col = sm.get(raw_surface as usize, "name").unwrap_or("").trim();
        if !base_col.is_empty() && base_col != "****" {
            let mut candidates: Vec<&str> = Vec::with_capacity(3);
            for d in 0..3 {
                let col = format!("{base_col}{d}");
                if let Some(cell) = fs.get(eff_row as usize, &col) {
                    let s = cell.trim();
                    if !s.is_empty() && s != "****" && !candidates.iter().any(|c| c.eq_ignore_ascii_case(s)) {
                        candidates.push(s);
                    }
                }
            }
            if let Some(sound) = pick_non_repeating(&candidates, last_clip, rand_val) {
                return Some(FootstepAudioChoice { sound, pitch_variance });
            }
        }
    }

    // Fallback to verified retail `sounds.bif` pool for this semantic surface (covers `Swamp`,
    // `DeepWater`, `Door`, `Shuffle`, and scenes without loaded 2DAs).
    let pool = verified_surface_clip_pool(surface, eff_row);
    let sound = pick_non_repeating(pool, last_clip, rand_val)?;
    Some(FootstepAudioChoice { sound, pitch_variance })
}

pub fn footstep<H: CombatHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let area = h.dword(0x20);
    if area == 0 {
        return;
    }
    let row = appearance_row(h, this);
    let mut step_row = h.int_at(table::APPEARANCE, i32::from(row), FOOTSTEP_TYPE);
    let (rolling, _) = h.string_at(table::FOOTSTEPSOUNDS, step_row, ROLLING);
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    let surface = h.surface_at(area, at);
    let is_water_surface = matches!(surface, 6 | 11 | 12 | 13 | 17);
    if rolling != 0 && !is_water_surface {
        return;
    }
    let mut silent = false;
    if h.dword(0x19c) == 1 {
        step_row = 0;
        let server = h.server_creature(this);
        if server != 0 && peek_u8(h, server, 0x518) != 0 {
            silent = true;
        }
    }
    let eff_row = if step_row == 4 || step_row < 0 { 0 } else { step_row };
    let (_, mut column) = h.string_at(table::SURFACEMAT, surface, SURFACE_NAME);
    let digit = (h.rand() as u32) % 3;
    let mut sound = if is_water_surface && !matches!(eff_row, 5 | 6 | 7) {
        // Rotate across all 4 retail splash WAVs (`fs_water1/2`, `fs_puddle1/2`) on coastal/shallow water.
        let pool = verified_surface_clip_pool(SurfaceKind::ShallowWater, eff_row);
        let idx = ((h.rand() as u32).wrapping_add(digit)) as usize % pool.len();
        pool[idx].to_string()
    } else if !column.is_empty() {
        column.push_str(&digit.to_string());
        h.string_named(table::FOOTSTEPSOUNDS, eff_row, &column)
    } else {
        String::new()
    };

    let semantic = classify_surface_material(surface, None, at.map(fl), None, AreaFootstepBiome::Generic);
    if sound.is_empty() {
        let pool = verified_surface_clip_pool(semantic, eff_row);
        if !pool.is_empty() {
            sound = pool[(digit as usize) % pool.len()].to_string();
        }
    }

    let table_pitch = h.float_at(table::FOOTSTEPSOUNDS, eff_row, FOOTSTEP_PITCH);
    let pitch = if table_pitch.abs() > 0.001 {
        table_pitch.abs().clamp(0.04, 0.35)
    } else {
        semantic.default_pitch_variance()
    };
    let me = h.dword(4);
    let group = if me == h.player_creature_id() {
        footstep_group(true, 0)
    } else {
        let row = appearance_row(h, this);
        footstep_group(false, h.int_at(table::APPEARANCE, i32::from(row), SIZE_CATEGORY))
    };
    let (_, range) = h.group_range(group);
    let listener = h.listener();
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    let d: [f32; 3] = std::array::from_fn(|i| (f(fl(at[i])) - f(fl(listener[i]))) as f32);
    let distance = crate::control::magnitude(d);
    if f(distance) > f(range) + 2.0 {
        return;
    }
    if !silent && !sound.is_empty() {
        h.play_one_shot(&sound, at, 0.0, group, 0, 0, 0.0, pitch);
    }
    if step_row != 6 && step_row != 7 {
        match step_visual(surface) {
            StepVisual::Dust => {
                // High-craft sand/dirt footprints & sunlit kick dust are emitted by
                // `Scene::step_surface_footsteps` (avoiding clunky 8s legacy `fx_Smoke` clouds).
                h.set_dword(0x318, 0);
            }
            StepVisual::Splash => {
                // Crisp Super Mario Sunshine concentric ripple rings & sparkling droplets are
                // emitted by `Scene::step_surface_footsteps` directly under the wading boot.
                h.set_dword(0x318, 1);
            }
            StepVisual::Creak => h.footstep_audio(this, 0),
            StepVisual::None => h.set_dword(0x318, 0),
        }
    }
    h.rumble(this, step_row as u32);
}

/// The f32 constants the step's offset uses: 0.5 for a splash, 0.1 for the others.
const HALF: f32 = 0.5;
const TENTH: f32 = 0.1;
/// The doubles: the ground above a hit and without one, the
/// sideways step's test.
const ABOVE_HIT: f64 = 0.009_999_999_776_482_582;
const ABOVE_MISS: f64 = 0.349_999_994_039_535_5;
const SIDEWAYS: f64 = 9.999_999_747_378_752e-6;

/// The point of a step visual before the ground: the position plus (minus for 0x2713) the
/// orientation times 0.5 for a splash or 0.1, each product and sum a float.
pub fn step_point(position: [f32; 3], orientation: [f32; 3], splash: bool, animation: u16) -> [f32; 3] {
    let scale = if splash { HALF } else { TENTH };
    let s: [f32; 3] = std::array::from_fn(|i| (f(scale) * f(orientation[i])) as f32);
    if animation == 0x2713 {
        std::array::from_fn(|i| (f(position[i]) - f(s[i])) as f32)
    } else {
        std::array::from_fn(|i| (f(s[i]) + f(position[i])) as f32)
    }
}

/// The sideways direction of a splash: the orientation crossed with (0, 0, 1) as the engine writes
/// it, each component a float: `(o.z 0 - o.y 1, o.x 1 - o.z 0, o.y 0 - o.x 0)`.
pub fn sideways(o: [f32; 3]) -> [f32; 3] {
    let (zero, one) = (0.0f64, 1.0f64);
    [(f(o[2]) * zero - f(o[1]) * one) as f32, (f(o[0]) * one - f(o[2]) * zero) as f32, (f(o[1]) * zero - f(o[0]) * zero) as f32]
}

pub fn do_footstep_visual<H: CombatHost + ?Sized>(h: &mut H, kind: u8, flag: u32) {
    let this = h.this();
    let block = h.operator_new(0x130);
    let effect = if block != 0 { h.visual_effect(block, 1) } else { 0 };
    if effect == 0 {
        return;
    }
    let Some(name) = STEP_EFFECTS.get(usize::from(kind)) else { return };
    if h.effect_load(effect, name, 0xff, 8) == 0 || h.dword(0x20) == 0 {
        return;
    }
    let animation = peek_u16(h, this, 0x48);
    let mut at: Bits3 = [0; 3];
    if STEP_ANIMATIONS.contains(&animation) {
        if h.object_gob(this, 0xff, 1) != 0 {
            let p = [0x24, 0x28, 0x2c].map(|o| fl(h.dword(o)));
            let o = [0x30, 0x34, 0x38].map(|o| fl(h.dword(o)));
            let mut point = step_point(p, o, kind == 0, animation);
            let from = [p[0].to_bits(), p[1].to_bits(), ((f(p[2]) + 1.0) as f32).to_bits()];
            let ground = fl(h.dword(0x31c));
            let off = (f(p[2]) - f(ground)) as f32;
            let ray = flag != 0 || f(f(off).abs() as f32) > 1.0;
            let area = h.dword(0x20);
            if ray && h.peek(area, 0x188) != 0 {
                let id = h.dword(4);
                h.ignore_object(id);
                let scene = h.peek(h.dword(0x20), 0x188);
                let to = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
                let (hit, out) = h.scene_ray(scene, from, to);
                let ground = if hit != 0 { (f(fl(out[2])) + ABOVE_HIT) as f32 } else { (f(fl(h.dword(0x2c))) + ABOVE_MISS) as f32 };
                h.set_dword(0x31c, ground.to_bits());
            }
            if kind == 0 {
                let c = sideways(o);
                let square = ((f(c[0]) * f(c[0]) + f(c[1]) * f(c[1])) + f(c[2]) * f(c[2])) as f32;
                if f(square) > SIDEWAYS {
                    let n = tsl_world::object::normalize(c);
                    if h.rand() % 2 != 0 {
                        let k = (f64::from(h.rand() % 20) / 100.0) as f32;
                        point = std::array::from_fn(|i| (f((f(k) * f(n[i])) as f32) + f(point[i])) as f32);
                    } else {
                        let k = (f64::from(h.rand() % 20) / 100.0) as f32;
                        point = std::array::from_fn(|i| (f(point[i]) - f((f(k) * f(n[i])) as f32)) as f32);
                    }
                }
                point[2] = fl(h.dword(0x31c));
            }
            at = point.map(f32::to_bits);
        }
    } else {
        at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    }
    let scene = h.peek(h.dword(0x20), 0x188);
    h.effect_scene(effect, scene);
    h.poke(effect, 0x11c, 1);
    h.poke(effect, 0x118, 1);
    h.effect_position(effect, at);
    let o = [h.dword(0x30), h.dword(0x34), h.dword(0x38)];
    h.effect_orientation(effect, o);
    h.effect_set_animation(effect, 1);
}

// ================================================================================================
// Real-Time Sand & Shallow-Water Surface VFX + Party-Wide Stride-Cadence Engine
// ================================================================================================

/// Alternating left/right boot parity for natural bilateral footprint offsets & mirrored boot soles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FootSide {
    #[default]
    Left,
    Right,
}

impl FootSide {
    pub fn toggle(self) -> Self {
        match self {
            FootSide::Left => FootSide::Right,
            FootSide::Right => FootSide::Left,
        }
    }

    /// Lateral sign along creature's right vector (`-1.0` = left boot, `+1.0` = right boot).
    pub fn lateral_sign(self) -> f32 {
        match self {
            FootSide::Left => -1.0,
            FootSide::Right => 1.0,
        }
    }

    /// Texture atlas tile index (`0` = left boot sole, `1` = mirrored right boot sole).
    pub fn frame_index(self) -> i32 {
        match self {
            FootSide::Left => 0,
            FootSide::Right => 1,
        }
    }
}

/// Ground-conformed world-space placement for a single boot plant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BootPlant {
    /// World position of the boot sole lifted slightly along `normal` for zero Z-fighting.
    pub pos: Vec3,
    /// Unit surface normal of the supporting walkmesh triangle (guaranteed `+Z` hemisphere).
    pub normal: Vec3,
    /// Slope tilt quaternion mapping `+Z` onto `normal`.
    pub slope_quat: Quat,
    /// Tangent-plane heading angle (radians) around `normal` so the boot toe points along facing.
    pub slope_yaw: f32,
    /// Horizontal forward unit vector (XY plane) along creature facing.
    pub forward: Vec3,
    /// Horizontal right unit vector (XY plane) to creature's right.
    pub right: Vec3,
    /// Left or right foot.
    pub side: FootSide,
}

/// Computes the exact alternating left/right boot world position and slope-aligned heading
/// so sand footprints sit cleanly under each boot and lie 100% flush even on sloped beaches.
pub fn compute_boot_plant(
    creature_pos: Vec3,
    facing: Vec3,
    ground_z: f32,
    ground_normal: Vec3,
    side: FootSide,
    speed: f32,
) -> BootPlant {
    let mut n = ground_normal.normalize_or_zero();
    if n.length_squared() < 0.25 {
        n = Vec3::Z;
    } else if n.z < 0.0 {
        n = -n;
    }

    let mut fwd_xy = Vec3::new(facing.x, facing.y, 0.0).normalize_or_zero();
    if fwd_xy.length_squared() < 0.25 {
        fwd_xy = Vec3::Y;
    }
    // Right-handed +Z up: forward x +Z = right.
    let right_xy = fwd_xy.cross(Vec3::Z).normalize_or(Vec3::X);

    // Slight forward stride reach scaled gently by speed (walk ~0.08m, run ~0.14m).
    let reach = 0.08 + ((speed - 1.5).clamp(0.0, 5.0) / 5.0) * 0.06;
    let offset_xy = right_xy * (side.lateral_sign() * BOOT_LATERAL_OFFSET_M) + fwd_xy * reach;

    // Project XY offset onto the sloped walkmesh plane passing through `(creature_pos.xy, ground_z)`.
    let dz = if n.z.abs() > 0.15 {
        -(n.x * offset_xy.x + n.y * offset_xy.y) / n.z
    } else {
        0.0
    };
    let surface_pt = Vec3::new(creature_pos.x + offset_xy.x, creature_pos.y + offset_xy.y, ground_z + dz.clamp(-0.25, 0.25));
    let pos = surface_pt + n * FOOTPRINT_NORMAL_LIFT_M;

    // Align quad's `+Z` onto `n`, then solve `slope_yaw` around `n` so quad's `+Y` (`up = n x right`)
    // points along creature facing projected onto the slope!
    let slope_quat = Quat::from_rotation_arc(Vec3::Z, n);
    let fwd_slope = (fwd_xy - n * fwd_xy.dot(n)).normalize_or(fwd_xy);
    let desired_right = fwd_slope.cross(n).normalize_or(right_xy);
    let base_x = slope_quat * Vec3::X;
    let base_y = slope_quat * Vec3::Y;
    let slope_yaw = desired_right.dot(base_y).atan2(desired_right.dot(base_x));

    BootPlant {
        pos,
        normal: n,
        slope_quat,
        slope_yaw,
        forward: fwd_xy,
        right: right_xy,
        side,
    }
}

/// Natural stride length (meters between alternating left/right foot plants) scaled by speed.
pub fn stride_length_for_speed(speed_mps: f32) -> f32 {
    let t = ((speed_mps - 1.4) / 4.2).clamp(0.0, 1.0);
    0.76 + t * 0.44
}

/// Per-creature movement & stride-cadence tracker driving alternating Left/Right boot placement
/// and automatic fallback stepping for party companions / animations lacking `snd_footstep` tags.
#[derive(Clone, Debug)]
pub struct StrideTracker {
    pub prev_pos: Vec3,
    pub initialized: bool,
    pub stride_accum_m: f32,
    pub next_foot: FootSide,
    pub last_event_step_time: f32,
    pub last_step_time: f32,
    pub smoothed_speed: f32,
    pub last_clip: String,
}

impl Default for StrideTracker {
    fn default() -> Self {
        Self {
            prev_pos: Vec3::ZERO,
            initialized: false,
            stride_accum_m: 0.0,
            next_foot: FootSide::Left,
            last_event_step_time: -10.0,
            last_step_time: -10.0,
            smoothed_speed: 0.0,
            last_clip: String::new(),
        }
    }
}

impl StrideTracker {
    /// Minimum wall-clock gap (seconds) between two steps on the same creature (prevents per-frame spam).
    pub const MIN_STEP_INTERVAL_S: f32 = 0.17;
    /// Minimum horizontal speed (m/s) considered walking.
    pub const MIN_WALK_SPEED_MPS: f32 = 0.35;
    /// Maximum plausible per-frame horizontal jump (m) before treating movement as a teleport/load.
    pub const MAX_TELEPORT_JUMP_M: f32 = 2.5;

    /// Records a step triggered explicitly by an animation's `"snd_footstep"` event and returns
    /// the alternating `(FootSide, smoothed_speed)` to plant.
    pub fn record_event_step(&mut self, pos: Vec3, now: f32) -> (FootSide, f32) {
        if !self.initialized {
            self.prev_pos = pos;
            self.initialized = true;
        }
        let side = self.next_foot;
        self.next_foot = side.toggle();
        self.last_event_step_time = now;
        self.last_step_time = now;
        self.stride_accum_m = 0.0;
        let speed = self.smoothed_speed.max(1.8);
        (side, speed)
    }

    /// Updates motion velocity and, when the creature is not currently driven by `"snd_footstep"`
    /// animation events (`has_event_clip == false` or events stalled), returns `Some((FootSide, speed))`
    /// strictly on natural foot-plant stride cadence.
    pub fn observe_motion(
        &mut self,
        pos: Vec3,
        dt: f32,
        now: f32,
        has_event_clip: bool,
    ) -> Option<(FootSide, f32)> {
        if !self.initialized {
            self.prev_pos = pos;
            self.initialized = true;
            return None;
        }
        let delta = pos - self.prev_pos;
        self.prev_pos = pos;
        if dt <= 1e-5 {
            return None;
        }
        let moved_xy = (delta.x * delta.x + delta.y * delta.y).sqrt();
        // Reject teleports / module spawns / vertical drops.
        if moved_xy > Self::MAX_TELEPORT_JUMP_M || delta.z.abs() > 1.5 {
            self.stride_accum_m = 0.0;
            self.smoothed_speed = 0.0;
            return None;
        }
        let inst_speed = moved_xy / dt;
        // Exponential smoothing keeps speed stable across jittery frames.
        let alpha = (dt * 10.0).clamp(0.08, 0.55);
        self.smoothed_speed = self.smoothed_speed * (1.0 - alpha) + inst_speed * alpha;

        if self.smoothed_speed < Self::MIN_WALK_SPEED_MPS || moved_xy < 0.002 {
            // Gently decay residual stride while idle so starting to walk steps promptly.
            self.stride_accum_m = (self.stride_accum_m - dt * 0.5).max(0.0);
            return None;
        }

        // If the creature's current animation genuinely fires `"snd_footstep"` events and one fired
        // recently, defer exclusively to those exact animation keyframes (zero double-stepping!).
        if has_event_clip && (now - self.last_event_step_time) < 0.72 {
            self.stride_accum_m = 0.0;
            return None;
        }

        self.stride_accum_m += moved_xy;
        let stride_m = stride_length_for_speed(self.smoothed_speed);
        if self.stride_accum_m >= stride_m && (now - self.last_step_time) >= Self::MIN_STEP_INTERVAL_S {
            self.stride_accum_m = (self.stride_accum_m - stride_m).min(stride_m * 0.45);
            let side = self.next_foot;
            self.next_foot = side.toggle();
            self.last_step_time = now;
            return Some((side, self.smoothed_speed));
        }
        None
    }
}

/// Live water ripple impact record matching `telos_surface.rs::push_water_ripple_aged`
/// (`world_xy`, `age_s`, `time_s`, `strength`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterRippleImpact {
    pub world_xy: [f32; 2],
    pub water_z: f32,
    pub age_s: f32,
    pub time_s: f32,
    pub strength: f32,
}

/// Queued staggered concentric water ripple ring (2nd & 3rd expanding echo rings per wading step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingRippleRing {
    pub pos: Vec3,
    pub delay_s: f32,
    pub strength: f32,
    pub with_glint: bool,
    pub rot_offset: f32,
}

/// Indices into `Scene::instances` and `Scene::emitters` for the dedicated surface footstep rig.
#[derive(Clone, Copy, Debug)]
pub struct FootstepEmitterRig {
    pub anchor_instance: usize,
    pub sand_footprints: usize,
    pub dirt_footprints: usize,
    pub snow_footprints: usize,
    pub sand_dust: usize,
    pub snow_puffs: usize,
    pub water_ripples: usize,
    pub water_ripple_glints: usize,
    pub water_droplets: usize,
    pub water_mist: usize,
}

/// Per-scene real-time footstep VFX & GPU ripple feed state held inside `CombatFx`.
#[derive(Default)]
pub struct FootstepSurfaceState {
    pub rig: Option<FootstepEmitterRig>,
    pub trackers: HashMap<usize, StrideTracker>,
    /// Active water ripple impacts (ring-buffered, max `MAX_DYNAMIC_WATER_RIPPLES = 16`).
    pub water_ripples: Vec<WaterRippleImpact>,
    /// Newly spawned water ripple impacts waiting for `Scene::drain_water_ripples()` (feeds `telos_surface.rs`).
    pub pending_drain_ripples: Vec<WaterRippleImpact>,
    /// Staggered 2nd & 3rd concentric water ripple rings counting down their spawn delay.
    pub pending_rings: Vec<PendingRippleRing>,
    /// Optional explicit coastal water surface elevation (`94.12` on `231tel`).
    pub water_level_z: Option<f32>,
    /// Cached detection of the loaded scene's biome (`231tel`/`233tel` surface vs `261tel` polar).
    pub detected_biome: Option<AreaFootstepBiome>,
    /// Deterministic PRNG state for dust/droplet scatter & clip variation.
    pub rng_state: u32,
}

impl FootstepSurfaceState {
    pub fn next_rand(&mut self) -> u32 {
        if self.rng_state == 0 {
            self.rng_state = 0x5EED_F007;
        }
        // Xorshift32: fast, zero-dependency, deterministic.
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        x
    }

    pub fn next_f32(&mut self) -> f32 {
        (self.next_rand() & 0x00FF_FFFF) as f32 / 16_777_216.0
    }

    /// Records a live water ripple impact (ring-buffered to `MAX_DYNAMIC_WATER_RIPPLES = 16`)
    /// and queues it for `drain_water_ripples()` consumers (`telos_surface.rs`).
    pub fn record_water_ripple_impact(&mut self, world_xy: [f32; 2], water_z: f32, time_s: f32, strength: f32) {
        let impact = WaterRippleImpact {
            world_xy,
            water_z,
            age_s: 0.0,
            time_s,
            strength: strength.clamp(0.2, 1.5),
        };
        if self.water_ripples.len() >= MAX_DYNAMIC_WATER_RIPPLES {
            self.water_ripples.remove(0);
        }
        self.water_ripples.push(impact);
        if self.pending_drain_ripples.len() >= MAX_DYNAMIC_WATER_RIPPLES * 2 {
            self.pending_drain_ripples.remove(0);
        }
        self.pending_drain_ripples.push(impact);
    }

    /// Queues staggered concentric echo rings (Ring 2 @ +0.13 s, Ring 3 @ +0.27 s) for a water step.
    pub fn queue_staggered_rings(&mut self, surface_pos: Vec3, strength: f32) {
        let r2_rot = self.next_f32() * std::f32::consts::TAU;
        let r3_rot = self.next_f32() * std::f32::consts::TAU;
        for ring in [
            PendingRippleRing {
                pos: surface_pos,
                delay_s: 0.13,
                strength: (strength * 0.88).clamp(0.25, 1.3),
                with_glint: true,
                rot_offset: r2_rot,
            },
            PendingRippleRing {
                pos: surface_pos,
                delay_s: 0.27,
                strength: (strength * 0.72).clamp(0.20, 1.1),
                with_glint: false,
                rot_offset: r3_rot,
            },
        ] {
            if self.pending_rings.len() >= MAX_PENDING_RINGS {
                self.pending_rings.remove(0);
            }
            self.pending_rings.push(ring);
        }
    }

    /// Advances live `water_ripples` ages (culling expired impacts) and ticks `pending_rings`,
    /// returning every staggered ring whose delay reached `<= 0.0` this frame.
    pub fn tick(&mut self, dt: f32) -> Vec<PendingRippleRing> {
        if dt <= 0.0 {
            return Vec::new();
        }
        let dt = dt.min(0.1);
        for imp in &mut self.water_ripples {
            imp.age_s += dt;
        }
        self.water_ripples.retain(|imp| imp.age_s < WATER_RIPPLE_IMPACT_LIFE_S);

        let mut ready = Vec::new();
        let mut kept = Vec::with_capacity(self.pending_rings.len());
        for mut ring in std::mem::take(&mut self.pending_rings) {
            ring.delay_s -= dt;
            if ring.delay_s <= 0.0 {
                ready.push(ring);
            } else {
                kept.push(ring);
            }
        }
        self.pending_rings = kept;
        ready
    }

    /// Drains newly recorded water ripple impacts for `telos_surface.rs::push_water_ripple_aged`.
    pub fn drain_water_ripples(&mut self) -> Vec<WaterRippleImpact> {
        std::mem::take(&mut self.pending_drain_ripples)
    }
}

/// Ring-buffered particle insertion guaranteeing O(1) bounded vertex/memory cost.
pub fn push_particle_ring(particles: &mut Vec<Particle>, particle: Particle, max_cap: usize) {
    if max_cap == 0 {
        return;
    }
    if particles.len() >= max_cap {
        let excess = particles.len() - max_cap + 1;
        particles.drain(..excess);
    }
    particles.push(particle);
}

/// Spawns one depressed sand or dirt bootprint decal + speed-scaled sunlit kick-up dust puffs.
pub fn emit_sand_or_dirt_step(
    state: &mut FootstepSurfaceState,
    footprint_emitter: &mut Emitter,
    dust_emitter: &mut Emitter,
    plant: &BootPlant,
    speed: f32,
    is_sand: bool,
) {
    // 1. Alternating Left/Right depressed bootprint decal aligned flush to sloped ground plane.
    let fp = Particle {
        pos: plant.pos,
        prev: plant.pos,
        rot: plant.slope_yaw,
        dir: plant.normal,
        q: plant.slope_quat,
        frame: plant.side.frame_index(),
        stuck: true,
        age: 0.0,
        ..Particle::default()
    };
    let cap = if is_sand { MAX_SAND_FOOTPRINTS } else { MAX_DIRT_FOOTPRINTS };
    push_particle_ring(&mut footprint_emitter.particles, fp, cap);

    // 2. Speed-scaled sunlit sand-kick dust puffs spawning near the heel/toe push-off.
    let speed_t = ((speed - 1.2) / 4.2).clamp(0.0, 1.0);
    let puff_count: usize = if is_sand {
        2 + (speed_t * 3.0).round() as usize // walk: 2 puffs, run/sprint: 4-5 puffs
    } else {
        1 + (speed_t * 2.0).round() as usize // inland dirt: 1-3 subtler puffs
    };
    let heel_origin = plant.pos - plant.forward * 0.11 + plant.normal * 0.04;
    for _ in 0..puff_count {
        let jx = (state.next_f32() - 0.5) * 0.16;
        let jy = (state.next_f32() - 0.5) * 0.16;
        let jz = state.next_f32() * 0.04;
        let out_lat = (state.next_f32() - 0.5) * 0.75 + plant.side.lateral_sign() * 0.25;
        let back_spd = 0.25 + speed_t * 0.85 + state.next_f32() * 0.35;
        let up_spd = 0.38 + speed_t * 0.55 + state.next_f32() * 0.32;
        let vel = -plant.forward * back_spd + plant.right * (out_lat * (0.45 + speed_t * 0.5)) + Vec3::Z * up_spd;
        let pos = heel_origin + Vec3::new(jx, jy, jz);
        let p = Particle {
            pos,
            prev: pos,
            vel,
            dir: vel.normalize_or(Vec3::Z),
            rot: state.next_f32() * std::f32::consts::TAU,
            frame: (state.next_rand() % 4) as i32,
            age: state.next_f32() * 0.04,
            ..Particle::default()
        };
        push_particle_ring(&mut dust_emitter.particles, p, MAX_SAND_DUST_PARTICLES);
    }
}

/// Spawns one primary concentric turquoise/white water ripple ring (plus optional additive sunlit glint).
pub fn emit_water_ripple_ring(
    ripple_emitter: &mut Emitter,
    glint_emitter: &mut Emitter,
    pos: Vec3,
    rot_offset: f32,
    with_glint: bool,
) {
    let ring = Particle {
        pos,
        prev: pos,
        rot: rot_offset,
        dir: Vec3::Z,
        q: Quat::IDENTITY,
        frame: 0,
        age: 0.0,
        ..Particle::default()
    };
    push_particle_ring(&mut ripple_emitter.particles, ring, MAX_WATER_RIPPLE_RINGS);

    if with_glint {
        let glint = Particle {
            pos: pos + Vec3::new(0.0, 0.0, 0.004),
            prev: pos + Vec3::new(0.0, 0.0, 0.004),
            rot: rot_offset + 0.7,
            dir: Vec3::Z,
            q: Quat::IDENTITY,
            frame: 0,
            age: 0.0,
            ..Particle::default()
        };
        push_particle_ring(&mut glint_emitter.particles, glint, MAX_WATER_GLINT_RINGS);
    }
}

/// Spawns a full Super Mario Sunshine shallow-water footstep burst:
/// immediate primary concentric ripple ring + sunlit glint, staggered 2nd & 3rd echo rings queued,
/// sparkling sunlit arcing splash droplets + spray crown, and a live `WaterRippleImpact` for GPU water!
#[allow(clippy::too_many_arguments)]
pub fn emit_water_step(
    state: &mut FootstepSurfaceState,
    ripple_emitter: &mut Emitter,
    glint_emitter: &mut Emitter,
    droplet_emitter: &mut Emitter,
    mist_emitter: &mut Emitter,
    plant: &BootPlant,
    water_surface_z: f32,
    speed: f32,
    time_s: f32,
) {
    let speed_t = ((speed - 1.0) / 4.2).clamp(0.0, 1.0);
    let strength = 0.72 + speed_t * 0.68; // 0.72 walk -> 1.40 sprint
    let surface_pos = Vec3::new(plant.pos.x, plant.pos.y, water_surface_z + WATER_RIPPLE_SURFACE_LIFT_M);

    // 1. Immediate Ring 1 + sunlit specular crest glint on the water surface.
    let rot0 = state.next_f32() * std::f32::consts::TAU;
    emit_water_ripple_ring(ripple_emitter, glint_emitter, surface_pos, rot0, true);

    // 2. Queue Ring 2 (+0.13s) and Ring 3 (+0.27s) for staggered concentric wave packets.
    state.queue_staggered_rings(surface_pos, strength);

    // 3. Push live GPU ripple impact for `telos_surface.rs` ocean waves/normals/caustics.
    state.record_water_ripple_impact([plant.pos.x, plant.pos.y], water_surface_z, time_s, strength);

    // 4. Sparkling sunlit water-splash droplets arcing up and outward from the wading boot!
    let drop_count: usize = 6 + (speed_t * 5.0).round() as usize; // walk: 6, run: 10-11
    for i in 0..drop_count {
        let base_ang = (i as f32 / drop_count as f32) * std::f32::consts::TAU;
        let ang = base_ang + (state.next_f32() - 0.5) * 0.55;
        let radial = Vec3::new(ang.cos(), ang.sin(), 0.0);
        let horiz_spd = 0.52 + speed_t * 0.78 + state.next_f32() * 0.55;
        let up_spd = 1.55 + speed_t * 0.95 + state.next_f32() * 0.85;
        // Slight forward splash momentum along the wading stride.
        let vel = radial * horiz_spd + plant.forward * (0.28 + speed_t * 0.65) + Vec3::Z * up_spd;
        let pos = surface_pos + radial * (0.05 + state.next_f32() * 0.07) + Vec3::Z * 0.02;
        let drop = Particle {
            pos,
            prev: pos,
            vel,
            dir: vel.normalize_or(Vec3::Z),
            rot: state.next_f32() * std::f32::consts::TAU,
            frame: (state.next_rand() % 4) as i32,
            age: state.next_f32() * 0.03,
            ..Particle::default()
        };
        push_particle_ring(&mut droplet_emitter.particles, drop, MAX_WATER_DROPLETS);
    }

    // 5. Crisp sunlit spray crown sparkles right at the wading impact.
    let mist_count: usize = 2 + usize::from(speed_t > 0.45);
    for _ in 0..mist_count {
        let ang = state.next_f32() * std::f32::consts::TAU;
        let radial = Vec3::new(ang.cos(), ang.sin(), 0.0);
        let vel = radial * (0.35 + state.next_f32() * 0.45) + plant.forward * (0.20 * speed_t) + Vec3::Z * (0.65 + speed_t * 0.55);
        let pos = surface_pos + radial * 0.06 + Vec3::Z * 0.04;
        let mist = Particle {
            pos,
            prev: pos,
            vel,
            dir: vel.normalize_or(Vec3::Z),
            rot: state.next_f32() * std::f32::consts::TAU,
            frame: (state.next_rand() % 4) as i32,
            age: 0.0,
            ..Particle::default()
        };
        push_particle_ring(&mut mist_emitter.particles, mist, MAX_WATER_MIST);
    }
}

/// Spawns 1-2 subtle sunlit grass/pollen motes on brisk running/sprinting strides across meadows.
pub fn emit_grass_sprint_motes(
    state: &mut FootstepSurfaceState,
    dust_emitter: &mut Emitter,
    plant: &BootPlant,
    speed: f32,
) {
    if speed < 3.0 {
        return;
    }
    let count = if speed > 4.8 { 2 } else { 1 };
    for _ in 0..count {
        let out = (state.next_f32() - 0.5) * 0.7;
        let vel = -plant.forward * (0.35 + state.next_f32() * 0.3) + plant.right * out + Vec3::Z * (0.45 + state.next_f32() * 0.35);
        let pos = plant.pos + Vec3::Z * 0.06;
        let mote = Particle {
            pos,
            prev: pos,
            vel,
            dir: vel.normalize_or(Vec3::Z),
            rot: state.next_f32() * std::f32::consts::TAU,
            frame: (state.next_rand() % 4) as i32,
            age: 0.14, // Starts smaller/softer along fade curve so grass motes stay airy & delicate.
            ..Particle::default()
        };
        push_particle_ring(&mut dust_emitter.particles, mote, MAX_SAND_DUST_PARTICLES);
    }
}

// ================================================================================================
// Procedural Emitter & Texture Construction (Zero External Asset Dependencies)
// ================================================================================================

fn make_fountain_def(
    render: Render,
    blend: ParticleBlend,
    flags: u32,
    grid: (u32, u32),
    texture_name: &str,
    render_order: i16,
) -> EmitterDef {
    EmitterDef {
        update: Update::Fountain,
        render,
        blend,
        spawn_type: 0,
        flags,
        grid,
        texture: texture_name.to_string(),
        chunk: None,
        two_sided: true,
        looping: false,
        render_order,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    }
}

/// Builds the 9 configured `Emitter`s + their mipmapped procedural RGBA8 `LoadedTexture`s.
pub fn build_footstep_emitters() -> [(&'static str, Emitter, Rc<LoadedTexture>, bool); 9] {
    let fp_tex = Rc::new({
        let (w, h, rgba) = build_sand_footprint_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_sand_footprint", w, h, rgba)
    });
    let snow_fp_tex = Rc::new({
        let (w, h, rgba) = build_snow_footprint_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_snow_footprint", w, h, rgba)
    });
    let dust_tex = Rc::new({
        let (w, h, rgba) = build_sand_dust_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_sand_dust", w, h, rgba)
    });
    let snow_puff_tex = Rc::new({
        let (w, h, rgba) = build_snow_puff_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_snow_puff", w, h, rgba)
    });
    let ripple_tex = Rc::new({
        let (w, h, rgba) = build_water_ripple_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_water_ripple", w, h, rgba)
    });
    let glint_tex = Rc::new({
        let (w, h, rgba) = build_water_ripple_glint_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_water_ripple_glint", w, h, rgba)
    });
    let drop_tex = Rc::new({
        let (w, h, rgba) = build_water_droplet_rgba();
        crate::env_overhaul::make_rgba_loaded_texture("pr_fx_water_droplet", w, h, rgba)
    });

    // 1. Coastal Beach Sand Footprints (slope-aligned via `SPLAT` + `stuck`, 6.8 s smooth decay).
    // Note: in `particles.rs`, `SPLAT` uses `SIZE_END`/`SIZE_END_Y` directly as half-extents!
    let mut sand_fp_v = Values::default();
    sand_fp_v.set(key::BIRTHRATE, &[0.0]);
    sand_fp_v.set(key::LIFE_EXP, &[FOOTPRINT_LIFE_S]);
    sand_fp_v.set(key::PERCENT_START, &[0.0]);
    sand_fp_v.set(key::PERCENT_MID, &[0.54]);
    sand_fp_v.set(key::PERCENT_END, &[1.0]);
    sand_fp_v.set(key::ALPHA_START, &[0.80]);
    sand_fp_v.set(key::ALPHA_MID, &[0.68]);
    sand_fp_v.set(key::ALPHA_END, &[0.0]);
    sand_fp_v.set(key::SIZE_START, &[0.115]);
    sand_fp_v.set(key::SIZE_START_Y, &[0.205]);
    sand_fp_v.set(key::SIZE_END, &[0.115]); // full boot width ~23 cm
    sand_fp_v.set(key::SIZE_END_Y, &[0.205]); // full boot length ~41 cm
    sand_fp_v.set(key::COLOR_START, &[1.00, 0.96, 0.88]);
    sand_fp_v.set(key::COLOR_MID, &[0.98, 0.93, 0.84]);
    sand_fp_v.set(key::COLOR_END, &[0.95, 0.89, 0.78]);
    let sand_fp = Emitter::new(
        make_fountain_def(Render::BillboardToWorldZ, ParticleBlend::Normal, flag::SPLAT, (2, 1), "pr_fx_sand_footprint", 1),
        sand_fp_v,
    );

    // 2. Inland Dirt / Crater Footprints (reuses bootprint texture with earthier warm-brown tint).
    let mut dirt_fp_v = Values::default();
    dirt_fp_v.set(key::BIRTHRATE, &[0.0]);
    dirt_fp_v.set(key::LIFE_EXP, &[5.6]);
    dirt_fp_v.set(key::PERCENT_START, &[0.0]);
    dirt_fp_v.set(key::PERCENT_MID, &[0.48]);
    dirt_fp_v.set(key::PERCENT_END, &[1.0]);
    dirt_fp_v.set(key::ALPHA_START, &[0.62]);
    dirt_fp_v.set(key::ALPHA_MID, &[0.48]);
    dirt_fp_v.set(key::ALPHA_END, &[0.0]);
    dirt_fp_v.set(key::SIZE_START, &[0.110]);
    dirt_fp_v.set(key::SIZE_START_Y, &[0.195]);
    dirt_fp_v.set(key::SIZE_END, &[0.110]);
    dirt_fp_v.set(key::SIZE_END_Y, &[0.195]);
    dirt_fp_v.set(key::COLOR_START, &[0.74, 0.64, 0.52]);
    dirt_fp_v.set(key::COLOR_MID, &[0.70, 0.60, 0.48]);
    dirt_fp_v.set(key::COLOR_END, &[0.65, 0.56, 0.45]);
    let dirt_fp = Emitter::new(
        make_fountain_def(Render::BillboardToWorldZ, ParticleBlend::Normal, flag::SPLAT, (2, 1), "pr_fx_sand_footprint", 2),
        dirt_fp_v,
    );

    // 3. Polar Snow Footprints (`261tel`, crisp glacier-blue shadowed deep snow depressions + frost rim, 8.0 s).
    let mut snow_fp_v = Values::default();
    snow_fp_v.set(key::BIRTHRATE, &[0.0]);
    snow_fp_v.set(key::LIFE_EXP, &[8.0]);
    snow_fp_v.set(key::PERCENT_START, &[0.0]);
    snow_fp_v.set(key::PERCENT_MID, &[0.58]);
    snow_fp_v.set(key::PERCENT_END, &[1.0]);
    snow_fp_v.set(key::ALPHA_START, &[0.84]);
    snow_fp_v.set(key::ALPHA_MID, &[0.68]);
    snow_fp_v.set(key::ALPHA_END, &[0.0]);
    snow_fp_v.set(key::SIZE_START, &[0.120]);
    snow_fp_v.set(key::SIZE_START_Y, &[0.215]);
    snow_fp_v.set(key::SIZE_END, &[0.120]);
    snow_fp_v.set(key::SIZE_END_Y, &[0.215]);
    snow_fp_v.set(key::COLOR_START, &[1.00, 1.00, 1.00]);
    snow_fp_v.set(key::COLOR_MID, &[0.96, 0.98, 1.00]);
    snow_fp_v.set(key::COLOR_END, &[0.92, 0.96, 1.00]);
    let snow_fp = Emitter::new(
        make_fountain_def(Render::BillboardToWorldZ, ParticleBlend::Normal, flag::SPLAT, (2, 1), "pr_fx_snow_footprint", 3),
        snow_fp_v,
    );

    // 4. Sunlit Sand-Kick Dust Puffs.
    let mut dust_v = Values::default();
    dust_v.set(key::BIRTHRATE, &[0.0]);
    dust_v.set(key::LIFE_EXP, &[0.68]);
    dust_v.set(key::MASS, &[0.14]);
    dust_v.set(key::PARTICLE_ROT, &[1.05]);
    dust_v.set(key::PERCENT_START, &[0.0]);
    dust_v.set(key::PERCENT_MID, &[0.30]);
    dust_v.set(key::PERCENT_END, &[1.0]);
    dust_v.set(key::SIZE_START, &[0.13]);
    dust_v.set(key::SIZE_MID, &[0.30]);
    dust_v.set(key::SIZE_END, &[0.48]);
    dust_v.set(key::ALPHA_START, &[0.48]);
    dust_v.set(key::ALPHA_MID, &[0.30]);
    dust_v.set(key::ALPHA_END, &[0.0]);
    dust_v.set(key::COLOR_START, &[0.98, 0.90, 0.72]);
    dust_v.set(key::COLOR_MID, &[0.94, 0.84, 0.66]);
    dust_v.set(key::COLOR_END, &[0.88, 0.78, 0.60]);
    let sand_dust = Emitter::new(
        make_fountain_def(Render::Normal, ParticleBlend::Normal, 0, (2, 2), "pr_fx_sand_dust", 4),
        dust_v,
    );

    // 5. Crisp Icy Snow-Powder Kick Puffs (`261tel`).
    let mut snow_puff_v = Values::default();
    snow_puff_v.set(key::BIRTHRATE, &[0.0]);
    snow_puff_v.set(key::LIFE_EXP, &[0.62]);
    snow_puff_v.set(key::MASS, &[0.18]);
    snow_puff_v.set(key::PARTICLE_ROT, &[1.20]);
    snow_puff_v.set(key::PERCENT_START, &[0.0]);
    snow_puff_v.set(key::PERCENT_MID, &[0.32]);
    snow_puff_v.set(key::PERCENT_END, &[1.0]);
    snow_puff_v.set(key::SIZE_START, &[0.12]);
    snow_puff_v.set(key::SIZE_MID, &[0.28]);
    snow_puff_v.set(key::SIZE_END, &[0.42]);
    snow_puff_v.set(key::ALPHA_START, &[0.54]);
    snow_puff_v.set(key::ALPHA_MID, &[0.32]);
    snow_puff_v.set(key::ALPHA_END, &[0.0]);
    snow_puff_v.set(key::COLOR_START, &[0.96, 0.99, 1.00]);
    snow_puff_v.set(key::COLOR_MID, &[0.88, 0.94, 1.00]);
    snow_puff_v.set(key::COLOR_END, &[0.80, 0.90, 0.98]);
    let snow_puffs = Emitter::new(
        make_fountain_def(Render::Normal, ParticleBlend::Normal, 0, (2, 2), "pr_fx_snow_puff", 5),
        snow_puff_v,
    );

    // 6. Primary Super Mario Sunshine Concentric Turquoise/White Water Ripple Rings.
    let mut ripple_v = Values::default();
    ripple_v.set(key::BIRTHRATE, &[0.0]);
    ripple_v.set(key::LIFE_EXP, &[1.35]);
    ripple_v.set(key::MASS, &[0.0]);
    ripple_v.set(key::PARTICLE_ROT, &[0.24]);
    ripple_v.set(key::PERCENT_START, &[0.0]);
    ripple_v.set(key::PERCENT_MID, &[0.36]);
    ripple_v.set(key::PERCENT_END, &[1.0]);
    ripple_v.set(key::SIZE_START, &[0.30]);
    ripple_v.set(key::SIZE_MID, &[1.08]);
    ripple_v.set(key::SIZE_END, &[1.98]);
    ripple_v.set(key::ALPHA_START, &[0.92]);
    ripple_v.set(key::ALPHA_MID, &[0.56]);
    ripple_v.set(key::ALPHA_END, &[0.0]);
    ripple_v.set(key::COLOR_START, &[1.00, 1.00, 1.00]);
    ripple_v.set(key::COLOR_MID, &[0.82, 0.98, 1.00]);
    ripple_v.set(key::COLOR_END, &[0.42, 0.90, 0.98]);
    let water_ripples = Emitter::new(
        make_fountain_def(Render::BillboardToWorldZ, ParticleBlend::Normal, 0, (1, 1), "pr_fx_water_ripple", 6),
        ripple_v,
    );

    // 7. Additive Sunlit Specular Water Ripple Glint.
    let mut glint_v = Values::default();
    glint_v.set(key::BIRTHRATE, &[0.0]);
    glint_v.set(key::LIFE_EXP, &[1.15]);
    glint_v.set(key::MASS, &[0.0]);
    glint_v.set(key::PARTICLE_ROT, &[-0.42]);
    glint_v.set(key::PERCENT_START, &[0.0]);
    glint_v.set(key::PERCENT_MID, &[0.34]);
    glint_v.set(key::PERCENT_END, &[1.0]);
    glint_v.set(key::SIZE_START, &[0.28]);
    glint_v.set(key::SIZE_MID, &[1.04]);
    glint_v.set(key::SIZE_END, &[1.82]);
    glint_v.set(key::ALPHA_START, &[0.62]);
    glint_v.set(key::ALPHA_MID, &[0.30]);
    glint_v.set(key::ALPHA_END, &[0.0]);
    glint_v.set(key::COLOR_START, &[1.00, 1.00, 0.96]);
    glint_v.set(key::COLOR_MID, &[0.62, 0.97, 1.00]);
    glint_v.set(key::COLOR_END, &[0.25, 0.84, 0.96]);
    let water_glints = Emitter::new(
        make_fountain_def(Render::BillboardToWorldZ, ParticleBlend::Lighten, 0, (1, 1), "pr_fx_water_ripple_glint", 7),
        glint_v,
    );

    // 8. Sparkling Sunlit Water-Splash Droplets (crisp gravity arc).
    let mut drop_v = Values::default();
    drop_v.set(key::BIRTHRATE, &[0.0]);
    drop_v.set(key::LIFE_EXP, &[0.54]);
    drop_v.set(key::MASS, &[0.68]);
    drop_v.set(key::PARTICLE_ROT, &[1.80]);
    drop_v.set(key::PERCENT_START, &[0.0]);
    drop_v.set(key::PERCENT_MID, &[0.45]);
    drop_v.set(key::PERCENT_END, &[1.0]);
    drop_v.set(key::SIZE_START, &[0.068]);
    drop_v.set(key::SIZE_MID, &[0.084]);
    drop_v.set(key::SIZE_END, &[0.032]);
    drop_v.set(key::ALPHA_START, &[0.95]);
    drop_v.set(key::ALPHA_MID, &[0.80]);
    drop_v.set(key::ALPHA_END, &[0.0]);
    drop_v.set(key::COLOR_START, &[0.98, 1.00, 1.00]);
    drop_v.set(key::COLOR_MID, &[0.76, 0.97, 1.00]);
    drop_v.set(key::COLOR_END, &[0.52, 0.92, 0.98]);
    let water_droplets = Emitter::new(
        make_fountain_def(Render::Normal, ParticleBlend::Normal, 0, (2, 2), "pr_fx_water_droplet", 8),
        drop_v,
    );

    // 9. Sunlit Splash Spray Crown Sparkles (additive).
    let mut mist_v = Values::default();
    mist_v.set(key::BIRTHRATE, &[0.0]);
    mist_v.set(key::LIFE_EXP, &[0.38]);
    mist_v.set(key::MASS, &[0.32]);
    mist_v.set(key::PARTICLE_ROT, &[-1.35]);
    mist_v.set(key::PERCENT_START, &[0.0]);
    mist_v.set(key::PERCENT_MID, &[0.36]);
    mist_v.set(key::PERCENT_END, &[1.0]);
    mist_v.set(key::SIZE_START, &[0.11]);
    mist_v.set(key::SIZE_MID, &[0.24]);
    mist_v.set(key::SIZE_END, &[0.32]);
    mist_v.set(key::ALPHA_START, &[0.62]);
    mist_v.set(key::ALPHA_MID, &[0.28]);
    mist_v.set(key::ALPHA_END, &[0.0]);
    mist_v.set(key::COLOR_START, &[0.95, 1.00, 1.00]);
    mist_v.set(key::COLOR_MID, &[0.55, 0.95, 1.00]);
    mist_v.set(key::COLOR_END, &[0.22, 0.80, 0.95]);
    let water_mist = Emitter::new(
        make_fountain_def(Render::Normal, ParticleBlend::Lighten, 0, (2, 2), "pr_fx_water_droplet", 9),
        mist_v,
    );

    [
        ("sand_footprints", sand_fp, fp_tex.clone(), true),
        ("dirt_footprints", dirt_fp, fp_tex, true),
        ("snow_footprints", snow_fp, snow_fp_tex, true),
        ("sand_dust", sand_dust, dust_tex, true),
        ("snow_puffs", snow_puffs, snow_puff_tex, true),
        ("water_ripples", water_ripples, ripple_tex, true),
        ("water_glints", water_glints, glint_tex, false),
        ("water_droplets", water_droplets, drop_tex.clone(), true),
        ("water_mist", water_mist, drop_tex, false),
    ]
}

// --- Procedural Texture Generators (Deterministic, Anti-Aliased, Zero Border Bleed) -------------

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash2(x: f32, y: f32, seed: f32) -> f32 {
    let h = (x * 127.1 + y * 311.7 + seed * 74.7).sin() * 43_758.547;
    h - h.floor()
}

fn value_noise2(x: f32, y: f32, seed: f32) -> f32 {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1.0, iy, seed);
    let c = hash2(ix, iy + 1.0, seed);
    let d = hash2(ix + 1.0, iy + 1.0, seed);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn fbm2(x: f32, y: f32, seed: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    for k in 0..4 {
        sum += amp * value_noise2(x * freq, y * freq, seed + k as f32 * 13.7);
        freq *= 2.03;
        amp *= 0.5;
    }
    sum
}

/// Evaluates an anatomical rugged field-boot sole SDF (negative inside sole/heel, positive outside).
/// `lx` in `[-1, 1]` (`+lx` = medial/arch side of left foot), `ly` in `[-1, 1]` (`-1` = heel, `+1` = toe).
/// Produces a realistic rounded armored boot forefoot + clean recessed instep arch gap + solid D-shaped heel
/// (zero artificial center arch dot, unmistakably mirrored Left vs Right feet).
fn boot_sole_sdf(lx: f32, ly: f32) -> (f32, bool) {
    // 1. Forefoot sole (`ly` in `-0.06..+0.78`): sturdy rounded boot toe, broader ball, natural medial bias.
    let toe_curve = 0.065 * smoothstep(0.05, 0.72, ly);
    let half_w = 0.48 - 0.08 * smoothstep(0.42, 0.78, ly) - 0.10 * smoothstep(0.18, -0.06, ly);
    // Superellipse (`p = 2.35`) gives a grounded rugged boot toe box instead of a pointy dress shoe.
    let nx = ((lx - toe_curve) / half_w.max(0.20)).abs();
    let ny = ((ly - 0.36) / 0.42).abs();
    let mut d_fore = (nx.powf(2.35) + ny.powf(2.35)).powf(1.0 / 2.35) - 1.0;
    // Asymmetric medial arch curve along inner rear sole (`+lx`, `ly` near `0.0..+0.20`).
    let arch_carve = 0.30 * smoothstep(-0.04, 0.38, lx) * smoothstep(0.28, -0.05, ly);
    d_fore += arch_carve;
    // Clean sculpted bevel at rear of forefoot pad before the open instep arch.
    let sole_rear_cut = (-0.035 - ly) * 1.65;
    let d_fore_pad = d_fore.max(sole_rear_cut) * 0.42;

    // 2. Sturdy D-shaped armored boot heel block (`ly` in `-0.78..-0.24`), cleanly separated from forefoot.
    let hnx = ((lx + 0.025) / 0.39).abs();
    let hny = ((ly + 0.50) / 0.27).abs();
    let d_heel_oval = (hnx.powf(2.4) + hny.powf(2.4)).powf(1.0 / 2.4) - 1.0;
    // Flat front heel breast at `ly = -0.24` (signature rugged boot heel silhouette!).
    let heel_front_cut = (ly + 0.235) * 2.1;
    let d_heel = d_heel_oval.max(heel_front_cut) * 0.34;

    let d = d_fore_pad.min(d_heel);
    let in_heel = d_heel < d_fore_pad;
    (d, in_heel)
}

/// Shared bootprint palette builder generating a `256 x 256` RGBA8 2x1 atlas (`frame 0` = Left boot,
/// `frame 1` = Right boot). Row `y = 0` = HEEL (`-facing`), row `y = 255` = TOE (`+facing`).
fn build_footprint_atlas_with_palette(cav_base: [f32; 3], rim_rgb: [f32; 3], rim_strength: f32) -> (u32, u32, Vec<u8>) {
    const W: u32 = 256;
    const H: u32 = 256;
    const HALF_W: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    for py in 0..H {
        let v = (py as f32 + 0.5) / H as f32;
        let ly = v * 2.0 - 1.0;
        let edge_v = smoothstep(0.03, 0.11, v) * smoothstep(0.03, 0.11, 1.0 - v);

        for px in 0..W {
            let is_right = px >= HALF_W;
            let u_tile = ((px % HALF_W) as f32 + 0.5) / HALF_W as f32;
            let edge_u = smoothstep(0.06, 0.15, u_tile) * smoothstep(0.06, 0.15, 1.0 - u_tile);
            let tile_mask = edge_u * edge_v;

            let raw_lx = u_tile * 2.0 - 1.0;
            let lx = if is_right { -raw_lx } else { raw_lx };

            let grain = fbm2(u_tile * 22.0, v * 42.0, if is_right { 7.3 } else { 2.1 });
            let (d_raw, in_heel) = boot_sole_sdf(lx, ly);
            let d = d_raw + (grain - 0.5) * 0.018;

            // Smooth recessed cavity depth (deepest at heel & ball of foot, softer across lateral instep).
            let cavity = smoothstep(0.025, -0.09, d);
            // Crisp sculpted horizontal lug treads across forefoot & heel (not in instep).
            let in_pad = (ly > 0.02 || ly < -0.26) as i32 as f32;
            let tread_freq = if in_heel { 24.0 } else { 32.0 };
            let tread_wave = (ly * tread_freq).sin() * 0.5 + 0.5;
            let tread_rib = 1.0 - 0.24 * in_pad * smoothstep(0.35, 0.75, tread_wave);

            // Directional inner-wall bevel shadow (simulates sunlight raking into recessed sand/snow).
            let (d_shift, _) = boot_sole_sdf(lx + 0.038, ly - 0.032);
            let inner_rim_shadow = smoothstep(-0.015, 0.065, d_shift - d) * cavity;
            // Subtle sunlit opposite inner wall catchlight.
            let (d_lit, _) = boot_sole_sdf(lx - 0.035, ly + 0.030);
            let inner_catch = smoothstep(0.01, 0.07, d_lit - d) * cavity * 0.16;

            // Soft raised displaced sand/snow lip around the outside of the impression.
            let rim_band = (1.0 - smoothstep(0.0, 0.11, (d - 0.038).abs())) * smoothstep(-0.015, 0.025, d);
            let rim_alpha = rim_band * rim_strength * (0.72 + 0.28 * grain);

            let heel_weight = if in_heel { 1.06 } else { 0.96 };
            let cav_alpha = cavity * (0.58 + 0.20 * tread_rib * heel_weight + 0.12 * inner_rim_shadow);
            let alpha = ((cav_alpha + rim_alpha) * tile_mask).clamp(0.0, 0.90);

            let shade = (0.94 * tread_rib - 0.24 * inner_rim_shadow + inner_catch + (grain - 0.5) * 0.10).clamp(0.42, 1.08);
            let cav_rgb = [
                (cav_base[0] * shade).min(1.0),
                (cav_base[1] * shade).min(1.0),
                (cav_base[2] * shade).min(1.0),
            ];
            let rim_w = if alpha > 1e-4 { (rim_alpha / (cav_alpha + rim_alpha)).clamp(0.0, 1.0) } else { 0.0 };
            let r = cav_rgb[0] * (1.0 - rim_w) + rim_rgb[0] * rim_w;
            let g = cav_rgb[1] * (1.0 - rim_w) + rim_rgb[1] * rim_w;
            let b = cav_rgb[2] * (1.0 - rim_w) + rim_rgb[2] * rim_w;

            let idx = ((py * W + px) * 4) as usize;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (W, H, rgba)
}

/// Generates a `256 x 256` RGBA8 2x1 atlas (`frame 0` = Left boot, `frame 1` = Right boot)
/// depicting a realistic depressed armored bootprint in sunlit beach sand.
pub fn build_sand_footprint_rgba() -> (u32, u32, Vec<u8>) {
    build_footprint_atlas_with_palette([0.62, 0.52, 0.37], [0.97, 0.90, 0.74], 0.30)
}

/// Generates a `256 x 256` RGBA8 2x1 atlas (`frame 0` = Left boot, `frame 1` = Right boot)
/// depicting a crisp glacier-blue shadowed bootprint with bright frosted rim in deep polar snow (`261tel`).
pub fn build_snow_footprint_rgba() -> (u32, u32, Vec<u8>) {
    build_footprint_atlas_with_palette([0.52, 0.68, 0.88], [0.97, 0.99, 1.00], 0.42)
}

/// Shared wispy granular plume atlas builder (`256 x 256` RGBA8 2x2 grid: 4 unique FBM-warped
/// clouds + sparkling kicked-up grains, zero cotton-ball blobs).
fn build_dust_atlas_with_palette(low_rgb: [f32; 3], hi_rgb: [f32; 3]) -> (u32, u32, Vec<u8>) {
    const W: u32 = 256;
    const H: u32 = 256;
    const CELL: u32 = 128;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    let centers: [[(f32, f32, f32); 5]; 4] = [
        [(0.00, 0.02, 0.62), (-0.28, -0.14, 0.46), (0.30, 0.12, 0.44), (0.08, -0.26, 0.40), (-0.16, 0.24, 0.38)],
        [(0.06, -0.04, 0.60), (-0.30, 0.16, 0.46), (0.26, -0.18, 0.44), (-0.10, 0.28, 0.38), (0.22, 0.20, 0.36)],
        [(-0.05, 0.04, 0.61), (0.28, -0.10, 0.45), (-0.26, -0.20, 0.42), (0.12, 0.26, 0.40), (-0.22, 0.18, 0.36)],
        [(0.02, 0.00, 0.59), (-0.26, 0.08, 0.47), (0.28, 0.18, 0.43), (-0.06, -0.28, 0.41), (0.20, -0.22, 0.35)],
    ];

    for py in 0..H {
        let row = (py / CELL) as usize;
        let ly = ((py % CELL) as f32 + 0.5) / CELL as f32 * 2.0 - 1.0;
        for px in 0..W {
            let col = (px / CELL) as usize;
            let lx = ((px % CELL) as f32 + 0.5) / CELL as f32 * 2.0 - 1.0;
            let tile = row * 2 + col;
            let seed = 11.0 + tile as f32 * 7.3;

            let wx = (fbm2(lx * 2.4 + 3.1, ly * 2.4 + 1.7, seed) - 0.5) * 0.34;
            let wy = (fbm2(lx * 2.4 + 7.9, ly * 2.4 + 5.2, seed + 4.1) - 0.5) * 0.34;
            let pxw = lx + wx;
            let pyw = ly + wy;

            let mut density = 0.0f32;
            for &(cx, cy, rad) in &centers[tile] {
                let d = ((pxw - cx).powi(2) + (pyw - cy).powi(2)).sqrt() / rad;
                let w = smoothstep(1.0, 0.0, d);
                density = density.max(w * 0.85) + w * 0.16;
            }
            let wisp = fbm2(pxw * 4.2 + 5.0, pyw * 4.2 + 5.0, seed + 9.2);
            let fine = value_noise2(lx * 24.0, ly * 24.0, seed + 19.0);
            let grains = smoothstep(0.84, 0.96, fine) * smoothstep(0.86, 0.25, (lx * lx + ly * ly).sqrt()) * 0.52;

            let r_edge = (lx * lx + ly * ly).sqrt();
            let radial_cut = smoothstep(0.94, 0.62, r_edge);
            let plume_alpha = ((density * (0.38 + 0.82 * wisp) - 0.14) * radial_cut).clamp(0.0, 0.72);
            let alpha = (plume_alpha + grains * radial_cut).clamp(0.0, 0.85);

            let sun = (0.48 + 0.30 * (ly * 0.5 + 0.5) + 0.22 * wisp).clamp(0.0, 1.0);
            let r = low_rgb[0] + (hi_rgb[0] - low_rgb[0]) * sun;
            let g = low_rgb[1] + (hi_rgb[1] - low_rgb[1]) * sun;
            let b = low_rgb[2] + (hi_rgb[2] - low_rgb[2]) * sun;

            let idx = ((py * W + px) * 4) as usize;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (W, H, rgba)
}

/// Generates a `256 x 256` RGBA8 2x2 atlas of 4 organic airy sunlit sand-kick dust plumes.
pub fn build_sand_dust_rgba() -> (u32, u32, Vec<u8>) {
    build_dust_atlas_with_palette([0.87, 0.79, 0.62], [1.00, 0.95, 0.84])
}

/// Generates a `256 x 256` RGBA8 2x2 atlas of 4 crisp icy-white snow powder kick plumes (`261tel`).
pub fn build_snow_puff_rgba() -> (u32, u32, Vec<u8>) {
    build_dust_atlas_with_palette([0.80, 0.89, 0.98], [0.98, 0.99, 1.00])
}

/// Generates a `256 x 256` RGBA8 Super Mario Sunshine-style concentric turquoise & luminous white
/// water ripple ring (transparent hollow center, razor-crisp sunlit liquid wave crest, Caribbean
/// turquoise refraction band, delicate inner capillary echo ring, and strict zero-alpha outer margin).
pub fn build_water_ripple_rgba() -> (u32, u32, Vec<u8>) {
    const W: u32 = 256;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    for py in 0..H {
        let ny = (py as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for px in 0..W {
            let nx = (px as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r_raw = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);
            // Delicate organic liquid shimmer (stays gracefully circular, never polygonal!).
            let wobble = 0.0075 * (ang * 6.0 + 0.4).sin() + 0.0045 * (ang * 11.0 - 1.1).cos();
            let r = (r_raw + wobble).max(0.0);

            // 1. Razor-crisp sunlit white-aqua leading wave crest (`r ~ 0.74`).
            let crest = (-(r - 0.74).powi(2) / (2.0 * 0.025 * 0.025)).exp();
            // 2. Luminous Caribbean turquoise refraction band trailing inside crest (`r ~ 0.66`).
            let turq_band = (-(r - 0.66).powi(2) / (2.0 * 0.072 * 0.072)).exp();
            // 3. Delicate inner capillary harmonic ripple (`r ~ 0.47`).
            let inner_ring = (-(r - 0.47).powi(2) / (2.0 * 0.022 * 0.022)).exp();
            // 4. Whisper-soft outer refraction skirt (`r ~ 0.81`).
            let outer_skirt = (-(r - 0.81).powi(2) / (2.0 * 0.036 * 0.036)).exp() * 0.24;

            // Gentle lacy aeration modulation along breaking ripple crest.
            let shimmer = 0.82 + 0.18 * (ang * 9.0 + r * 18.0).sin();
            let outer_cut = smoothstep(0.95, 0.85, r_raw);
            let inner_cut = smoothstep(0.32, 0.42, r_raw);

            let a_crest = crest * 0.94 * shimmer;
            let a_turq = turq_band * 0.56;
            let a_inner = inner_ring * 0.42;
            let alpha = ((a_crest + a_turq * (1.0 - a_crest * 0.70) + a_inner + outer_skirt) * outer_cut * inner_cut).clamp(0.0, 0.95);

            // Color mix: crisp luminous white-foam peak over pure Super Mario Sunshine turquoise!
            let white_w = (crest * 0.94 + inner_ring * 0.36).clamp(0.0, 1.0);
            let turq_rgb = [0.14, 0.85, 0.96];
            let crest_rgb = [0.96, 0.99, 1.00];
            let cr = turq_rgb[0] * (1.0 - white_w) + crest_rgb[0] * white_w;
            let cg = turq_rgb[1] * (1.0 - white_w) + crest_rgb[1] * white_w;
            let cb = turq_rgb[2] * (1.0 - white_w) + crest_rgb[2] * white_w;

            let idx = ((py * W + px) * 4) as usize;
            rgba[idx] = (cr * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (cg * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (cb * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (W, H, rgba)
}

/// Generates a `256 x 256` RGBA8 additive sunlit specular ripple glint ring (sparkling broken
/// golden-aqua sun highlights dancing around the expanding crest).
pub fn build_water_ripple_glint_rgba() -> (u32, u32, Vec<u8>) {
    const W: u32 = 256;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    for py in 0..H {
        let ny = (py as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        for px in 0..W {
            let nx = (px as f32 + 0.5) / W as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let ang = ny.atan2(nx);

            let crest = (-(r - 0.74).powi(2) / (2.0 * 0.020 * 0.020)).exp();
            let inner = (-(r - 0.47).powi(2) / (2.0 * 0.016 * 0.016)).exp() * 0.48;
            let arc_sparkle = (0.5 + 0.5 * (ang * 7.0 + 0.3).sin()).powf(3.0)
                + 0.65 * (0.5 + 0.5 * (ang * 13.0 - 1.2).cos()).powf(4.0);
            let outer_cut = smoothstep(0.94, 0.84, r);
            let alpha = ((crest + inner) * (0.24 + 0.76 * arc_sparkle.min(1.0)) * outer_cut).clamp(0.0, 0.94);

            let idx = ((py * W + px) * 4) as usize;
            rgba[idx] = 246;
            rgba[idx + 1] = 254;
            rgba[idx + 2] = 255;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (W, H, rgba)
}

/// Generates a `128 x 128` RGBA8 2x2 atlas of 4 razor-crisp physical liquid water-splash droplets
/// & micro-spray clusters (zero cartoon stars or fuzzy blobs).
pub fn build_water_droplet_rgba() -> (u32, u32, Vec<u8>) {
    const W: u32 = 128;
    const H: u32 = 128;
    const CELL: u32 = 64;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    let bead = |lx: f32, ly: f32, cx: f32, cy: f32, rx: f32, ry: f32| -> (f32, f32, f32) {
        let dx = (lx - cx) / rx;
        let dy = (ly - cy) / ry;
        let d = (dx * dx + dy * dy).sqrt();
        // Crisp meniscus edge (tight anti-aliased liquid boundary, NOT blurry fog!).
        let body = smoothstep(1.0, 0.72, d);
        // Bright Fresnel rim glow around clear droplet perimeter.
        let rim = smoothstep(0.45, 0.88, d) * body * 0.55;
        // Pin-sharp sunlit specular highlight offset upper-left.
        let sd = ((dx + 0.34).powi(2) + (dy - 0.36).powi(2)).sqrt();
        let spec = smoothstep(0.36, 0.04, sd) * body;
        (body, rim, spec)
    };

    for py in 0..H {
        let row = (py / CELL) as usize;
        let ly = ((py % CELL) as f32 + 0.5) / CELL as f32 * 2.0 - 1.0;
        for px in 0..W {
            let col = (px / CELL) as usize;
            let lx = ((px % CELL) as f32 + 0.5) / CELL as f32 * 2.0 - 1.0;
            let tile = row * 2 + col;
            let border = smoothstep(0.94, 0.80, lx.abs().max(ly.abs()));

            let (body, rim, spec) = match tile {
                0 => {
                    // Crisp glossy primary water droplet + tiny companion micro-bead.
                    let (b1, r1, s1) = bead(lx, ly, -0.04, 0.06, 0.52, 0.56);
                    let (b2, r2, s2) = bead(lx, ly, 0.44, -0.34, 0.18, 0.20);
                    (b1.max(b2 * 0.90), r1.max(r2), s1.max(s2))
                }
                1 => {
                    // Dynamic arcing splash teardrop + two trailing satellite micro-droplets.
                    let (b1, r1, s1) = bead(lx, ly, 0.04, 0.20, 0.34, 0.50);
                    let (b2, r2, s2) = bead(lx, ly, -0.14, -0.34, 0.20, 0.24);
                    let (b3, r3, s3) = bead(lx, ly, -0.30, -0.60, 0.11, 0.13);
                    (b1.max(b2 * 0.92).max(b3 * 0.85), r1.max(r2).max(r3), s1.max(s2).max(s3))
                }
                2 => {
                    // Asymmetric 4-droplet sunlit spray burst!
                    let (b1, r1, s1) = bead(lx, ly, -0.30, 0.28, 0.28, 0.30);
                    let (b2, r2, s2) = bead(lx, ly, 0.28, 0.12, 0.24, 0.26);
                    let (b3, r3, s3) = bead(lx, ly, -0.06, -0.26, 0.21, 0.23);
                    let (b4, r4, s4) = bead(lx, ly, 0.36, -0.38, 0.14, 0.15);
                    (
                        b1.max(b2 * 0.94).max(b3 * 0.90).max(b4 * 0.84),
                        r1.max(r2).max(r3).max(r4),
                        s1.max(s2).max(s3).max(s4),
                    )
                }
                _ => {
                    // Slender splashing water streak + twin glistening sunlit spray beads.
                    let (b1, r1, s1) = bead(lx, ly, 0.02, 0.08, 0.22, 0.58);
                    let (b2, r2, s2) = bead(lx, ly, -0.36, -0.14, 0.17, 0.20);
                    let (b3, r3, s3) = bead(lx, ly, 0.34, 0.34, 0.15, 0.17);
                    (b1.max(b2 * 0.92).max(b3 * 0.88), r1.max(r2).max(r3), s1.max(s2).max(s3))
                }
            };

            let alpha = ((body * 0.78 + rim * 0.22 + spec * 0.30) * border).clamp(0.0, 0.98);
            let bright = (rim * 0.55 + spec * 0.95).clamp(0.0, 1.0);
            let r: f32 = 0.42 + 0.58 * bright;
            let g: f32 = 0.88 + 0.12 * bright;
            let b: f32 = 1.00;

            let idx = ((py * W + px) * 4) as usize;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (W, H, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_surfacemat() -> TwoDA {
        let mut t = TwoDA::new(vec!["label".into(), "walk".into(), "grass".into(), "sound".into(), "name".into()]);
        let rows: [(&str, &str, &str, &str, &str); 20] = [
            ("NotDefined", "0", "0", "", "Dirt"),
            ("Dirt", "1", "0", "DT", "Dirt"),
            ("Obscuring", "0", "0", "", ""),
            ("Grass", "1", "1", "GR", "Grass"),
            ("Stone", "1", "0", "ST", "Stone"),
            ("Wood", "1", "0", "WD", "Wood"),
            ("Water", "1", "0", "WT", "Water"),
            ("Nonwalk", "0", "0", "", ""),
            ("Transparent", "0", "0", "", ""),
            ("Carpet", "1", "0", "CP", "Carpet"),
            ("Metal", "1", "0", "MT", "Metal"),
            ("Puddles", "1", "0", "WT", "Puddles"),
            ("Swamp", "1", "0", "WT", ""),
            ("Mud", "1", "0", "WT", "Puddles"),
            ("Leaves", "1", "0", "LV", "Leaves"),
            ("Lava", "0", "0", "", ""),
            ("BottomlessPit", "1", "0", "", ""),
            ("DeepWater", "0", "0", "", ""),
            ("Door", "1", "0", "", ""),
            ("NonWalkGrass", "0", "1", "", ""),
        ];
        for (i, (l, w, g, s, n)) in rows.into_iter().enumerate() {
            t.push_row(&i.to_string(), vec![l.into(), w.into(), g.into(), s.into(), n.into()]);
        }
        t
    }

    fn mock_footstepsounds() -> TwoDA {
        let mut t = TwoDA::new(vec![
            "label".into(),
            "pitchoffset".into(),
            "rolling".into(),
            "dirt0".into(),
            "dirt1".into(),
            "dirt2".into(),
            "grass0".into(),
            "grass1".into(),
            "grass2".into(),
            "stone0".into(),
            "stone1".into(),
            "stone2".into(),
            "wood0".into(),
            "wood1".into(),
            "wood2".into(),
            "water0".into(),
            "water1".into(),
            "water2".into(),
            "carpet0".into(),
            "carpet1".into(),
            "carpet2".into(),
            "metal0".into(),
            "metal1".into(),
            "metal2".into(),
            "puddles0".into(),
            "puddles1".into(),
            "puddles2".into(),
            "leaves0".into(),
            "leaves1".into(),
            "leaves2".into(),
        ]);
        t.push_row(
            "0",
            vec![
                "Soft", "", "", "fs_dirt1", "fs_dirt2", "fs_dirt3", "fs_grass1", "fs_grass2", "fs_grass3",
                "fs_stone_soft1", "fs_stone_soft2", "fs_stone_soft3", "fs_stone_soft1", "fs_stone_soft2",
                "fs_stone_soft3", "fs_water1", "fs_water2", "fs_water2", "fs_carpet1", "fs_carpet2", "fs_carpet2",
                "fs_metal_soft1", "fs_metal_soft2", "fs_metal_soft3", "fs_puddle1", "fs_puddle2", "fs_puddle2",
                "fs_leaf1", "fs_leaf2", "fs_leaf2",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );
        t.push_row(
            "1",
            vec![
                "Hard", "", "", "fs_dirt1", "fs_dirt2", "fs_dirt3", "fs_grass1", "fs_grass2", "fs_grass3",
                "fs_stone_hard1", "fs_stone_hard2", "fs_stone_hard3", "fs_stone_hard1", "fs_stone_hard2",
                "fs_stone_hard3", "fs_water1", "fs_water2", "fs_water2", "fs_carpet1", "fs_carpet2", "fs_carpet2",
                "fs_metal_hard1", "fs_metal_hard2", "fs_metal_hard3", "fs_puddle1", "fs_puddle2", "fs_puddle2",
                "fs_leaf1", "fs_leaf2", "fs_leaf2",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );
        t.push_row("2", vec!["Droid"; 30].into_iter().enumerate().map(|(i, s)| if i == 0 { s.into() } else { "".into() }).collect());
        t.push_row("3", vec!["Droid_Heavy"; 30].into_iter().enumerate().map(|(i, s)| if i == 0 { s.into() } else { "".into() }).collect());
        // Row 4: Shuffle (all surface columns blank in retail!)
        t.push_row("4", vec!["Shuffle"; 30].into_iter().enumerate().map(|(i, s)| if i == 0 { s.into() } else { "".into() }).collect());
        // Row 5..7 filler, Row 8 Rolling_Droid
        for r in 5..8 {
            t.push_row(&r.to_string(), vec!["".into(); 30]);
        }
        let mut rolling = vec!["".into(); 30];
        rolling[0] = "Rolling_Droid".into();
        rolling[1] = "0.3".into();
        rolling[2] = "fs_wheel_drdslow".into();
        t.push_row("8", rolling);
        t
    }

    #[test]
    fn the_groups_and_visuals_by_surface() {
        assert_eq!(footstep_group(true, 2), 0x13);
        assert_eq!(footstep_group(false, 1), 0x14);
        assert_eq!(footstep_group(false, 3), 0x14);
        assert_eq!(footstep_group(false, 4), 0x12);
        assert_eq!(footstep_group(false, 0), 0x12);
        assert_eq!(step_visual(1), StepVisual::Dust);
        for s in [6, 11, 12, 13] {
            assert_eq!(step_visual(s), StepVisual::Splash);
        }
        assert_eq!(step_visual(5), StepVisual::Creak);
        for s in [0, 2, 3, 4, 7, 8, 9, 10, 14, 15] {
            assert_eq!(step_visual(s), StepVisual::None);
        }
    }

    #[test]
    fn a_step_lands_ahead_except_on_0x2713() {
        let p = [10.0, 20.0, 1.0];
        let o = [0.0, 1.0, 0.0];
        assert_eq!(step_point(p, o, true, 0x2712), [10.0, 20.5, 1.0]);
        assert_eq!(step_point(p, o, true, 0x2713), [10.0, 19.5, 1.0]);
        assert_eq!(step_point(p, o, false, 0x2714)[1], (20.0f64 + f64::from(0.1f32)) as f32);
    }

    #[test]
    fn the_splash_steps_sideways_across_the_facing() {
        // (o.z*0 - o.y, o.x - o.z*0, o.y*0 - o.x*0): facing +y gives -x.
        assert_eq!(sideways([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]);
        assert_eq!(sideways([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn surface_classification_distinguishes_telos_beach_sand_water_crater_and_base_metal() {
        let sm = mock_surfacemat();
        // `231telD` coastal beach (`mat 1`, Z=94.00..94.24): MUST be Sand, NEVER misclassified as water!
        assert_eq!(
            classify_surface_material(1, Some(&sm), [350.0, 290.0, 94.01], Some(TELOS_SURFACE_WATER_Z), AreaFootstepBiome::TelosSurface),
            SurfaceKind::Sand
        );
        // `231telA` crash crater dirt (`mat 1`, Z=111.0, Y=240.0): inland Dirt.
        assert_eq!(
            classify_surface_material(1, Some(&sm), [225.0, 240.0, 111.0], Some(TELOS_SURFACE_WATER_Z), AreaFootstepBiome::TelosSurface),
            SurfaceKind::Dirt
        );
        // `231telD` shallow coastal bay water (`mat 13` Mud/Puddles) + Water/Puddles/Swamp/DeepWater -> ShallowWater!
        for row in [6, 11, 12, 13, 17] {
            assert_eq!(
                classify_surface_material(row, Some(&sm), [360.0, 310.0, 94.06], Some(TELOS_SURFACE_WATER_Z), AreaFootstepBiome::TelosSurface),
                SurfaceKind::ShallowWater,
                "row {row} should classify as ShallowWater"
            );
        }
        // `261teld` polar plateau snow (`mat 9` outdoors at X < 500 -> Snow; `261telf` shuttle interior at X > 500 -> Carpet!).
        assert_eq!(
            classify_surface_material(9, Some(&sm), [-20.0, 10.0, 18.1], None, AreaFootstepBiome::TelosPolar),
            SurfaceKind::Snow
        );
        assert_eq!(
            classify_surface_material(9, Some(&sm), [854.0, -210.0, 20.3], None, AreaFootstepBiome::TelosPolar),
            SurfaceKind::Carpet
        );
        // Other distinct walkable surfaces across 231tel / 232tel / 233tel:
        assert_eq!(classify_surface_material(3, Some(&sm), [340.0, 200.0, 95.0], None, AreaFootstepBiome::TelosSurface), SurfaceKind::Grass);
        assert_eq!(classify_surface_material(4, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Stone);
        assert_eq!(classify_surface_material(5, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Wood);
        assert_eq!(classify_surface_material(9, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Carpet);
        assert_eq!(classify_surface_material(10, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Metal);
        assert_eq!(classify_surface_material(14, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Leaves);
        assert_eq!(classify_surface_material(18, Some(&sm), [0.0, 0.0, 0.0], None, AreaFootstepBiome::Generic), SurfaceKind::Metal);
    }

    #[test]
    fn every_walkable_surface_has_distinct_non_silent_varied_audio() {
        let sm = mock_surfacemat();
        let fs = mock_footstepsounds();

        let surfaces = [
            (SurfaceKind::Sand, 1, "fs_dirt"),
            (SurfaceKind::ShallowWater, 13, "fs_"),
            (SurfaceKind::ShallowWater, 12, "fs_"), // Swamp (blank Name in retail!) must NOT be silent!
            (SurfaceKind::ShallowWater, 17, "fs_"), // DeepWater (blank Name in retail!) must NOT be silent!
            (SurfaceKind::Grass, 3, "fs_grass"),
            (SurfaceKind::Stone, 4, "fs_stone_"),
            (SurfaceKind::Metal, 10, "fs_metal_"),
            (SurfaceKind::Metal, 18, "fs_metal_"), // Door (blank Name in retail!) must NOT be silent!
            (SurfaceKind::Leaves, 14, "fs_leaf"),
            (SurfaceKind::Carpet, 9, "fs_carpet"),
            (SurfaceKind::Wood, 5, "fs_stone_"),
        ];
        for (kind, raw, prefix) in surfaces {
            let a = resolve_surface_footstep_sound(kind, raw, 0, Some(&fs), Some(&sm), None, 0, 3.0)
                .unwrap_or_else(|| panic!("surface {kind:?} (row {raw}) returned silent None"));
            assert!(a.sound.starts_with(prefix), "surface {kind:?} got unexpected {}", a.sound);
            assert!(a.pitch_variance >= 0.08, "surface {kind:?} pitch_variance too flat: {}", a.pitch_variance);

            // Second consecutive step MUST avoid repeating the exact same clip!
            let b = resolve_surface_footstep_sound(kind, raw, 0, Some(&fs), Some(&sm), Some(&a.sound), 0, 3.0).unwrap();
            assert_ne!(a.sound, b.sound, "surface {kind:?} repeated clip {} back-to-back", a.sound);
        }

        // Shallow water rotates through BOTH `fs_water*` and `fs_puddle*` clips!
        let water_clips: std::collections::HashSet<String> = (0..16)
            .filter_map(|r| resolve_surface_footstep_sound(SurfaceKind::ShallowWater, 13, 0, Some(&fs), Some(&sm), None, r, 3.2))
            .map(|c| c.sound)
            .collect();
        assert!(water_clips.contains("fs_water1") && water_clips.contains("fs_puddle1"));

        // Shuffle row 4 must NEVER be silent (falls back to Soft row 0).
        let shuf = resolve_surface_footstep_sound(SurfaceKind::Metal, 10, 4, Some(&fs), Some(&sm), None, 1, 2.0);
        assert!(shuf.is_some_and(|c| c.sound.starts_with("fs_metal_soft")));

        // Rolling droid (row 8) is silent on dry sand/metal (WalkLoop handles wheels), but splashes in water!
        assert!(resolve_surface_footstep_sound(SurfaceKind::Sand, 1, 8, Some(&fs), Some(&sm), None, 0, 2.0).is_none());
        assert!(resolve_surface_footstep_sound(SurfaceKind::ShallowWater, 13, 8, Some(&fs), Some(&sm), None, 0, 2.0).is_some());
    }

    #[test]
    fn stride_cadence_gates_movement_alternates_feet_and_respects_event_clips() {
        let mut t = StrideTracker::default();
        // Frame 0 initializes position.
        assert!(t.observe_motion(Vec3::ZERO, 0.016, 0.0, false).is_none());
        // Standing still emits nothing.
        assert!(t.observe_motion(Vec3::new(0.001, 0.0, 0.0), 0.016, 0.016, false).is_none());
        // Teleport jump > 2.5m is ignored cleanly.
        assert!(t.observe_motion(Vec3::new(10.0, 0.0, 0.0), 0.016, 0.032, false).is_none());

        // Walk forward at 2.0 m/s for 2.0 seconds -> should fire alternating Left, Right, Left... (~2-3 steps, NOT 120!).
        let mut steps = Vec::new();
        let mut pos = Vec3::new(10.0, 0.0, 0.0);
        let mut now = 0.032;
        for _ in 0..120 {
            let dt = 1.0 / 60.0;
            now += dt;
            pos.y += 2.0 * dt;
            if let Some((side, _)) = t.observe_motion(pos, dt, now, false) {
                steps.push(side);
            }
        }
        assert!((3..=6).contains(&steps.len()), "expected 3..=6 walk steps in 4m, got {}", steps.len());
        for w in steps.windows(2) {
            assert_ne!(w[0], w[1], "feet must strictly alternate Left/Right");
        }

        // When driven by an event-tagged clip (`has_event_clip == true`), stride fallback stays quiet after an event!
        let (ev_side, _) = t.record_event_step(pos, now);
        assert_ne!(ev_side, *steps.last().unwrap());
        for _ in 0..25 {
            let dt = 1.0 / 60.0;
            now += dt;
            pos.y += 4.0 * dt;
            assert!(t.observe_motion(pos, dt, now, true).is_none(), "must not double-fire while snd_footstep is active");
        }
    }

    #[test]
    fn alternating_boot_plants_offset_bilaterally_and_conform_to_beach_slope() {
        let pos = Vec3::new(350.0, 295.0, 94.10);
        let facing = Vec3::new(0.0, 1.0, 0.0); // Facing +Y (north toward bay), so right is +X, left is -X.
        let flat_left = compute_boot_plant(pos, facing, 94.10, Vec3::Z, FootSide::Left, 3.0);
        let flat_right = compute_boot_plant(pos, facing, 94.10, Vec3::Z, FootSide::Right, 3.0);
        assert!(flat_left.pos.x < pos.x - 0.10, "left boot offset should be -X: {:?}", flat_left.pos);
        assert!(flat_right.pos.x > pos.x + 0.10, "right boot offset should be +X: {:?}", flat_right.pos);
        assert!((flat_left.pos.z - (94.10 + FOOTPRINT_NORMAL_LIFT_M)).abs() < 1e-4);
        assert!(flat_left.slope_yaw.abs() < 1e-4, "facing +Y on flat ground should have yaw ~0, got {}", flat_left.slope_yaw);

        // Facing +X: right is -Y, quad +Y (up = Z x right) must align with +X!
        let east = compute_boot_plant(pos, Vec3::X, 94.10, Vec3::Z, FootSide::Right, 3.0);
        let quad = crate::particles::axis_angle(east.normal, east.slope_yaw) * east.slope_quat;
        let q_right = quad * Vec3::X;
        let q_up = east.normal.cross(q_right);
        assert!(q_up.dot(Vec3::X) > 0.999, "boot toe (+Y) must align with +X facing, got {q_up:?}");

        // Sloped beach normal tilted 20 deg toward +Y: quad plane must be tangent to slope & toe aligned with slope!
        let slope_n = Vec3::new(0.0, 0.342, 0.940).normalize();
        let sloped = compute_boot_plant(pos, Vec3::new(1.0, 1.0, 0.0).normalize(), 94.10, slope_n, FootSide::Left, 3.5);
        let squad = crate::particles::axis_angle(sloped.normal, sloped.slope_yaw) * sloped.slope_quat;
        let sr = squad * Vec3::X;
        let su = sloped.normal.cross(sr);
        assert!(sr.dot(slope_n).abs() < 1e-4, "boot right must lie in slope tangent plane");
        assert!(su.dot(slope_n).abs() < 1e-4, "boot toe must lie in slope tangent plane");
        let want_fwd = (Vec3::new(1.0, 1.0, 0.0).normalize() - slope_n * Vec3::new(1.0, 1.0, 0.0).normalize().dot(slope_n)).normalize();
        assert!(su.dot(want_fwd) > 0.999, "sloped boot toe {su:?} must match projected facing {want_fwd:?}");
    }

    #[test]
    fn footprint_ring_buffer_sand_dust_and_staggered_water_ripples_expand_and_cull() {
        let [(_, mut sand_fp, _, _), _, _, (_, mut sand_dust, _, _), _, (_, mut ripples, _, _), (_, mut glints, _, _), (_, mut drops, _, _), (_, mut mist, _, _)] =
            build_footstep_emitters();
        let mut state = FootstepSurfaceState::default();
        let plant = compute_boot_plant(Vec3::new(350.0, 305.0, 94.06), Vec3::Y, 94.06, Vec3::Z, FootSide::Left, 4.2);

        // Ring-buffer cap enforcement on sand footprints (never grows unbounded!).
        for _ in 0..(MAX_SAND_FOOTPRINTS + 25) {
            emit_sand_or_dirt_step(&mut state, &mut sand_fp, &mut sand_dust, &plant, 4.2, true);
        }
        assert_eq!(sand_fp.particles.len(), MAX_SAND_FOOTPRINTS);
        assert!(sand_dust.particles.len() <= MAX_SAND_DUST_PARTICLES);
        assert!(!sand_dust.particles.is_empty());

        // Aging past `FOOTPRINT_LIFE_S` culls all footprints cleanly via `check_life`.
        sand_fp.check_life(FOOTPRINT_LIFE_S + 0.2);
        sand_fp.check_life(0.05);
        assert!(sand_fp.particles.is_empty(), "footprints must expire cleanly after ~6.8s");

        // Water step spawns immediate Ring 1 + glint + arcing droplets + queues Ring 2 & 3 + GPU impact!
        emit_water_step(&mut state, &mut ripples, &mut glints, &mut drops, &mut mist, &plant, TELOS_SURFACE_WATER_Z, 4.5, 1.0);
        assert_eq!(ripples.particles.len(), 1);
        assert_eq!(glints.particles.len(), 1);
        assert!(drops.particles.len() >= 8, "running water step should spray >=8 droplets");
        assert_eq!(state.pending_rings.len(), 2, "must queue 2 staggered concentric echo rings");
        assert_eq!(state.water_ripples.len(), 1);
        assert!((ripples.particles[0].pos.z - (TELOS_SURFACE_WATER_Z + WATER_RIPPLE_SURFACE_LIFT_M)).abs() < 1e-4);

        // Tick 0.14s -> Ring 2 fires; tick another 0.15s -> Ring 3 fires!
        let ready1 = state.tick(0.08);
        assert!(ready1.is_empty());
        let ready2 = state.tick(0.07);
        assert_eq!(ready2.len(), 1);
        for r in ready2 {
            emit_water_ripple_ring(&mut ripples, &mut glints, r.pos, r.rot_offset, r.with_glint);
        }
        let ready3 = state.tick(0.08);
        assert!(ready3.is_empty());
        let ready4 = state.tick(0.08);
        assert_eq!(ready4.len(), 1);
        for r in ready4 {
            emit_water_ripple_ring(&mut ripples, &mut glints, r.pos, r.rot_offset, r.with_glint);
        }
        assert_eq!(ripples.particles.len(), 3, "all 3 concentric staggered water ripple rings should be live");
        assert_eq!(glints.particles.len(), 2);

        // GPU ripple ring buffer caps strictly at MAX_DYNAMIC_WATER_RIPPLES and culls expired impacts.
        for k in 0..24 {
            state.record_water_ripple_impact([350.0 + k as f32, 310.0], TELOS_SURFACE_WATER_Z, 2.0, 1.0);
        }
        assert_eq!(state.water_ripples.len(), MAX_DYNAMIC_WATER_RIPPLES);
        let drained = state.drain_water_ripples();
        assert!(!drained.is_empty());
        assert!(state.drain_water_ripples().is_empty());
        for _ in 0..25 {
            let _ = state.tick(0.1);
        }
        assert!(state.water_ripples.is_empty(), "expired GPU water ripples must cull cleanly");
    }

    #[test]
    fn procedural_textures_have_crisp_shapes_and_zero_border_bleed() {
        let (fw, fh, fp) = build_sand_footprint_rgba();
        assert_eq!((fw, fh), (256, 256));
        // Borders strictly transparent (zero square quad edges or tile bleed!).
        for x in 0..fw {
            assert_eq!(fp[(x * 4 + 3) as usize], 0, "footprint bottom border not transparent at x={x}");
            assert_eq!(fp[(((fh - 1) * fw + x) * 4 + 3) as usize], 0, "footprint top border not transparent");
        }
        for y in 0..fh {
            assert_eq!(fp[((y * fw) * 4 + 3) as usize], 0, "footprint left border not transparent");
            assert_eq!(fp[((y * fw + 127) * 4 + 3) as usize], 0, "footprint mid seam not transparent");
            assert_eq!(fp[((y * fw + 128) * 4 + 3) as usize], 0, "footprint mid seam right not transparent");
            assert_eq!(fp[((y * fw + fw - 1) * 4 + 3) as usize], 0, "footprint right border not transparent");
        }
        // Left and right tiles are mirrored (not identical clones) and visibly opaque in sole.
        let mut left_sum = 0u64;
        let mut diff_sum = 0u64;
        for y in 0..fh {
            for x in 0..128 {
                let al = fp[((y * fw + x) * 4 + 3) as usize];
                let ar = fp[((y * fw + 128 + x) * 4 + 3) as usize];
                left_sum += u64::from(al);
                diff_sum += u64::from(al.abs_diff(ar));
            }
        }
        assert!(left_sum > 150_000, "footprint sole should have rich visible detail");
        assert!(diff_sum > 20_000, "left and right bootprint tiles must be anatomically mirrored");

        // Water ripple ring: hollow center, crisp turquoise/white ring, transparent corners.
        let (rw, rh, rip) = build_water_ripple_rgba();
        assert_eq!((rw, rh), (256, 256));
        assert_eq!(rip[3], 0, "ripple corner must be transparent");
        assert_eq!(rip[(((rh / 2) * rw + rw / 2) * 4 + 3) as usize], 0, "ripple center must be hollow/transparent");
        let crest_px = ((rh / 2) * rw + (rw as f32 * 0.87) as u32) as usize * 4;
        assert!(rip[crest_px + 3] > 180, "ripple crest must be crisp and clearly visible: a={}", rip[crest_px + 3]);
        assert!(rip[crest_px + 2] > 230, "ripple crest must carry bright turquoise/white blue channel");

        // Optional visual QA contact sheet dump when `PR_DUMP_FOOTSTEP_QA_PNG=<path>` is set.
        if let Ok(out_path) = std::env::var("PR_DUMP_FOOTSTEP_QA_PNG")
            && !out_path.is_empty()
        {
            dump_visual_qa_sheet(&out_path);
        }
    }

    fn dump_visual_qa_sheet(out_path: &str) {
        const CW: usize = 1024;
        const CH: usize = 512;
        let mut img = vec![0u8; CW * CH * 4];
        let set_bg = |buf: &mut [u8], x0: usize, y0: usize, w: usize, h: usize, f: &dyn Fn(usize, usize) -> [u8; 3]| {
            for y in y0..(y0 + h).min(CH) {
                for x in x0..(x0 + w).min(CW) {
                    let c = f(x - x0, y - y0);
                    let i = (y * CW + x) * 4;
                    buf[i] = c[0];
                    buf[i + 1] = c[1];
                    buf[i + 2] = c[2];
                    buf[i + 3] = 255;
                }
            }
        };
        let blend_over = |buf: &mut [u8], x: usize, y: usize, src: [f32; 4], tint: [f32; 3], alpha_mul: f32, additive: bool| {
            if x >= CW || y >= CH {
                return;
            }
            let a = (src[3] * alpha_mul).clamp(0.0, 1.0);
            if a <= 1e-4 {
                return;
            }
            let i = (y * CW + x) * 4;
            let sr = src[0] * tint[0];
            let sg = src[1] * tint[1];
            let sb = src[2] * tint[2];
            let dr = buf[i] as f32 / 255.0;
            let dg = buf[i + 1] as f32 / 255.0;
            let db = buf[i + 2] as f32 / 255.0;
            let (or, og, ob) = if additive {
                ((dr + sr * a).min(1.0), (dg + sg * a).min(1.0), (db + sb * a).min(1.0))
            } else {
                (dr * (1.0 - a) + sr * a, dg * (1.0 - a) + sg * a, db * (1.0 - a) + sb * a)
            };
            buf[i] = (or * 255.0).round() as u8;
            buf[i + 1] = (og * 255.0).round() as u8;
            buf[i + 2] = (ob * 255.0).round() as u8;
        };
        let sample_rgba = |tex: &[u8], tw: usize, th: usize, u: f32, v: f32| -> [f32; 4] {
            let sx = (u.clamp(0.0, 0.9999) * tw as f32) as usize;
            let sy = (v.clamp(0.0, 0.9999) * th as f32) as usize;
            let i = (sy * tw + sx) * 4;
            [tex[i] as f32 / 255.0, tex[i + 1] as f32 / 255.0, tex[i + 2] as f32 / 255.0, tex[i + 3] as f32 / 255.0]
        };

        let (fw, fh, fp) = build_sand_footprint_rgba();
        let (sfw, sfh, sfp) = build_snow_footprint_rgba();
        let (dw, dh, dust) = build_sand_dust_rgba();
        let (spw, sph, spuff) = build_snow_puff_rgba();
        let (rw, rh, rip) = build_water_ripple_rgba();
        let (gw, gh, glt) = build_water_ripple_glint_rgba();
        let (pw, ph, drp) = build_water_droplet_rgba();

        // Top row (256x256 x 4): Raw texture audits.
        set_bg(&mut img, 0, 0, 256, 256, &|x, y| if ((x / 16) + (y / 16)) % 2 == 0 { [218, 198, 158] } else { [204, 184, 144] });
        set_bg(&mut img, 256, 0, 256, 256, &|_, _| [38, 42, 48]);
        set_bg(&mut img, 512, 0, 256, 256, &|_, y| {
            let t = y as f32 / 255.0;
            [(18.0 + 18.0 * t) as u8, (112.0 + 48.0 * t) as u8, (132.0 + 52.0 * t) as u8]
        });
        set_bg(&mut img, 768, 0, 256, 256, &|_, y| {
            let t = y as f32 / 255.0;
            [(14.0 + 14.0 * t) as u8, (92.0 + 42.0 * t) as u8, (116.0 + 48.0 * t) as u8]
        });
        // Blit raw textures (flip Y on display so toe `+v` points UP visually!).
        for y in 0..256 {
            let v = 1.0 - (y as f32 + 0.5) / 256.0;
            for x in 0..256 {
                let u = (x as f32 + 0.5) / 256.0;
                blend_over(&mut img, x, y, sample_rgba(&fp, fw as usize, fh as usize, u, v), [1.0, 0.96, 0.88], 1.0, false);
                blend_over(&mut img, 256 + x, y, sample_rgba(&dust, dw as usize, dh as usize, u, v), [0.98, 0.90, 0.72], 1.0, false);
                blend_over(&mut img, 512 + x, y, sample_rgba(&rip, rw as usize, rh as usize, u, v), [1.0; 3], 1.0, false);
                blend_over(&mut img, 512 + x, y, sample_rgba(&glt, gw as usize, gh as usize, u, v), [1.0, 1.0, 0.96], 0.65, true);
                blend_over(&mut img, 768 + x, y, sample_rgba(&drp, pw as usize, ph as usize, u, v), [1.0; 3], 1.0, false);
            }
        }

        // Bottom row (3 in-situ gameplay simulations: Beach Trail | Shallow Bay Wading | Polar Snow Trail).
        // 1. Beach Sand Trail (x=0..341, y=256..512)
        set_bg(&mut img, 0, 256, 341, 256, &|x, y| {
            let n = fbm2(x as f32 * 0.04, y as f32 * 0.08, 4.0);
            let rip_s = ((y as f32 * 0.16 + n * 2.4).sin() * 0.5 + 0.5) * 14.0;
            [(210.0 + rip_s) as u8, (187.0 + rip_s * 0.9) as u8, (144.0 + rip_s * 0.7) as u8]
        });
        for step in 0..6 {
            let is_right = step % 2 == 1;
            let cx = 56.0 + step as f32 * 44.0;
            let cy = 384.0 + if is_right { 22.0 } else { -22.0 };
            let alpha = 0.28 + 0.56 * (step as f32 / 5.0);
            // Draw rotated bootprint pointing +X (east along beach).
            for dy in -28..=28 {
                for dx in -44..=44 {
                    let u_local = ((dy as f32) / 56.0 + 0.5).clamp(0.0, 1.0);
                    let v_local = ((dx as f32) / 88.0 + 0.5).clamp(0.0, 1.0);
                    let u = if is_right { 0.5 + u_local * 0.5 } else { u_local * 0.5 };
                    let s = sample_rgba(&fp, fw as usize, fh as usize, u, v_local);
                    blend_over(&mut img, (cx + dx as f32) as usize, (cy + dy as f32) as usize, s, [1.0, 0.96, 0.88], alpha, false);
                }
            }
            if step >= 4 {
                // Sand kick dust puffs trailing behind active strides!
                for p in 0..3 {
                    let dcx = cx - 26.0 - p as f32 * 14.0;
                    let dcy = cy + (p as f32 - 1.0) * 10.0;
                    let rad = 18 + p * 6;
                    for dy in -(rad as isize)..=(rad as isize) {
                        for dx in -(rad as isize)..=(rad as isize) {
                            let u = (dx as f32 / (2.0 * rad as f32) + 0.5) * 0.5 + (p % 2) as f32 * 0.5;
                            let v = (dy as f32 / (2.0 * rad as f32) + 0.5) * 0.5;
                            let s = sample_rgba(&dust, dw as usize, dh as usize, u, v);
                            blend_over(&mut img, (dcx + dx as f32) as usize, (dcy + dy as f32) as usize, s, [0.98, 0.90, 0.72], 0.44 - p as f32 * 0.1, false);
                        }
                    }
                }
            }
        }

        // 2. Super Mario Sunshine Shallow Coastal Water Wading (x=341..683, y=256..512)
        set_bg(&mut img, 341, 256, 342, 256, &|x, y| {
            let c1 = ((x as f32 * 0.08 + y as f32 * 0.05).sin() * (x as f32 * 0.06 - y as f32 * 0.09).cos()).abs();
            let caust = c1.powf(3.0) * 52.0;
            let depth = y as f32 / 255.0;
            [
                (38.0 - 16.0 * depth + caust * 0.7).clamp(0.0, 255.0) as u8,
                (176.0 - 42.0 * depth + caust * 0.95).clamp(0.0, 255.0) as u8,
                (198.0 - 28.0 * depth + caust).clamp(0.0, 255.0) as u8,
            ]
        });
        // 3 staggered concentric expanding ripple rings + glint + arcing droplets!
        for (rad, alpha, with_glint) in [(112isize, 0.42f32, false), (78isize, 0.70f32, true), (42isize, 0.92f32, true)] {
            let cx = 512isize;
            let cy = 392isize;
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    let u = dx as f32 / (2.0 * rad as f32) + 0.5;
                    let v = dy as f32 / (2.0 * rad as f32) + 0.5;
                    let s = sample_rgba(&rip, rw as usize, rh as usize, u, v);
                    blend_over(&mut img, (cx + dx) as usize, (cy + dy) as usize, s, [0.92, 0.99, 1.0], alpha, false);
                    if with_glint {
                        let g = sample_rgba(&glt, gw as usize, gh as usize, u, v);
                        blend_over(&mut img, (cx + dx) as usize, (cy + dy) as usize, g, [1.0, 1.0, 0.96], alpha * 0.62, true);
                    }
                }
            }
        }
        // Arcing splash droplets radiating around wading boot.
        for k in 0..10 {
            let ang = k as f32 * 0.628 + 0.25;
            let dist = 26.0 + (k % 3) as f32 * 18.0;
            let dcx = 512.0 + ang.cos() * dist;
            let dcy = 382.0 + ang.sin() * dist * 0.75 - 12.0;
            let rad = 11isize;
            let tx = (k % 2) as f32 * 0.5;
            let ty = ((k / 2) % 2) as f32 * 0.5;
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    let u = tx + (dx as f32 / (2.0 * rad as f32) + 0.5) * 0.5;
                    let v = ty + (dy as f32 / (2.0 * rad as f32) + 0.5) * 0.5;
                    let s = sample_rgba(&drp, pw as usize, ph as usize, u, v);
                    blend_over(&mut img, (dcx + dx as f32) as usize, (dcy + dy as f32) as usize, s, [0.96, 1.0, 1.0], 0.95, false);
                }
            }
        }

        // 3. Telos Polar Plateau Snow Trail (x=683..1024, y=256..512) using dedicated icy-blue `build_snow_footprint_rgba` + snow powder!
        set_bg(&mut img, 683, 256, 341, 256, &|x, y| {
            let n = fbm2(x as f32 * 0.03, y as f32 * 0.04, 9.0) * 18.0;
            [(212.0 + n) as u8, (224.0 + n) as u8, (238.0 + n * 0.8).min(255.0) as u8]
        });
        for step in 0..5 {
            let is_right = step % 2 == 1;
            let cx = 740.0 + step as f32 * 48.0;
            let cy = 384.0 + if is_right { 22.0 } else { -22.0 };
            let alpha = 0.36 + 0.54 * (step as f32 / 4.0);
            for dy in -28..=28 {
                for dx in -44..=44 {
                    let u_local = ((dy as f32) / 56.0 + 0.5).clamp(0.0, 1.0);
                    let v_local = ((dx as f32) / 88.0 + 0.5).clamp(0.0, 1.0);
                    let u = if is_right { 0.5 + u_local * 0.5 } else { u_local * 0.5 };
                    let s = sample_rgba(&sfp, sfw as usize, sfh as usize, u, v_local);
                    blend_over(&mut img, (cx + dx as f32) as usize, (cy + dy as f32) as usize, s, [1.0; 3], alpha, false);
                }
            }
            if step >= 3 {
                for p in 0..3 {
                    let dcx = cx - 24.0 - p as f32 * 14.0;
                    let dcy = cy + (p as f32 - 1.0) * 11.0;
                    let rad = 20 + p * 6;
                    for dy in -(rad as isize)..=(rad as isize) {
                        for dx in -(rad as isize)..=(rad as isize) {
                            let u = (dx as f32 / (2.0 * rad as f32) + 0.5) * 0.5 + (p % 2) as f32 * 0.5;
                            let v = (dy as f32 / (2.0 * rad as f32) + 0.5) * 0.5;
                            let s = sample_rgba(&spuff, spw as usize, sph as usize, u, v);
                            blend_over(&mut img, (dcx + dx as f32) as usize, (dcy + dy as f32) as usize, s, [1.0; 3], 0.60 - p as f32 * 0.12, false);
                        }
                    }
                }
            }
        }

        let file = std::fs::File::create(out_path).expect("create QA sheet png");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), CW as u32, CH as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(&img).expect("png data");
    }
}
