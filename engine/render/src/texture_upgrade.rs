//! Runtime In-RAM & Disk-Cached 2x Super-Resolution Non-Character Environment Texture & Lightmap
//! Pipeline (M4 / Neon).
//!
//! Performs genuine deterministic **2× edge-directed Catmull-Rom + Contrast-Adaptive Sharpening
//! (CAS)** super-resolution on `ObjectKind::Room | Placeable | Door` diffuse textures (`<= 512px`
//! longest side -> 2× up to `1024px` cap; `> 512px` gets crisp 1× micro-detail enhancement) and
//! smooth 2× upscaling on low-res lightmaps (`<= 256px` -> up to `512px` cap), while strictly
//! preserving:
//! - Lore-accurate 3951 BBY Star Wars color palettes (zero oversaturated neon/purple wash).
//! - Clean alpha-cutout edges via alpha-bleed RGB dilation (zero dark halos on foliage/grates/decals)
//!   while keeping envmap-reflectivity alpha channels untouched.
//! - Bloom-safe luminance ceilings (`<= 0.92` diffuse, `<= 0.78` lightmap).
//! - Strict exclusions: `ObjectKind::Creature`, `ObjectKind::Item`, character/alien/weapon/saber
//!   model prefixes, `gui_scene.rs` empty module, `154har`, the 6 R4-excluded swoop/turret modules,
//!   and `PR_VANILLA_LIGHTING=1` for 1:1 vanilla A/B comparison.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use tsl_formats::texture::{PixelFormat, Texture};

use crate::area::{ObjectKind, Placed};
use crate::nar_shaddaa::{NarDistrict, classify_district};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::{LoadedTexture, Resources};
use crate::scene::Scene;

/// Pipeline version embedded in disk cache headers & filenames so algorithm tuning invalidates
/// stale entries automatically.
pub const UPSCALE_PIPELINE_VERSION: u32 = 3;

/// Maximum longest-side dimension (px) for diffuse textures to receive 2× super-resolution
/// (`<= 512px` -> `2×` up to `1024px` cap; `> 512px` gets crisp 1× detail enhancement).
pub const MAX_DIFFUSE_UPSCALE_SRC: u32 = 512;

/// Maximum longest-side dimension (px) for lightmap textures to receive smooth 2× upscaling
/// (`<= 256px` -> `2×` up to `512px` cap; `> 256px` gets 1× shadow-floor lift & cap).
pub const MAX_LIGHTMAP_UPSCALE_SRC: u32 = 256;

/// R4-excluded swoop/turret modules that must remain strictly untouched by environment texture
/// upgrades and `env_models.toml` overrides.
pub const R4_EXCLUDED_MODULES: &[&str] = &[
    "211tel",
    "371nar",
    "510ond",
    "107per",
    "421dxn",
    "505ond",
];

/// Returns `true` if `module` is one of the 6 R4-excluded swoop/turret minigame modules.
pub fn is_r4_excluded_module(module: &str) -> bool {
    let low = module.trim().to_ascii_lowercase();
    R4_EXCLUDED_MODULES.contains(&low.as_str())
}

const CHARACTER_MODEL_PREFIXES: &[&str] = &[
    "p_",
    "n_",
    "c_",
    "pmh",
    "pfh",
    "pmb",
    "pfb",
    "s_",
    "w_",
    "pr_sera",
    "pr_furnace",
];

/// Returns `true` if `model` matches any creature, head, body, party member, lightsaber, or
/// weapon model prefix that must never receive environment texture upgrades.
pub fn is_character_model(model: &str) -> bool {
    let low = model.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    CHARACTER_MODEL_PREFIXES
        .iter()
        .any(|prefix| low.starts_with(prefix))
}

/// Returns `true` when `placed` in `module` is eligible for non-character environment
/// diffuse/lightmap enhancement (`gui_scene.rs` empty modules, `154har`, and the 6 R4-excluded
/// swoop/turret modules are always skipped).
pub fn should_upgrade_material(module: &str, placed: &Placed) -> bool {
    if vanilla_lighting_override_disabled() {
        return false;
    }
    let low = module.trim().to_ascii_lowercase();
    if low.is_empty() || low == "154har" || is_r4_excluded_module(&low) {
        // Empty module = GUI 3D character/portrait preview (`gui_scene.rs`).
        // `154har` = `malachor_bridge.rs` specialized `151har01`/`151harsb` lightmaps.
        // R4 modules = swoop/turret arenas left 100% vanilla.
        return false;
    }
    if !matches!(
        placed.kind,
        ObjectKind::Room | ObjectKind::Placeable | ObjectKind::Door
    ) {
        return false;
    }
    !is_character_model(&placed.model)
}

fn should_skip_texture(tex: &LoadedTexture) -> bool {
    let low = tex.name.trim().to_ascii_lowercase();
    low.starts_with("__pr_")
        || low.starts_with("pr_")
        || tex.texture.cube
        || tex.texture.layers.len() != 1
        || tex.texture.width < 4
        || tex.texture.height < 4
}

fn is_envmap_alpha_texture(tex: &LoadedTexture) -> bool {
    tex.txi.texture("envmaptexture").is_some()
        || tex.txi.texture("bumpyshinytexture").is_some()
        || tex.txi.flag("isenvironmentmapped") == Some(true)
}

#[inline]
fn downsample_rows_2x2(prev: &[u8], w: usize, h: usize, nw: usize, y_start: usize, dst: &mut [u8]) {
    let row_stride = w * 4;
    let dst_row_stride = nw * 4;
    let rows = dst.len() / dst_row_stride;
    for dy in 0..rows {
        let y = y_start + dy;
        let y0 = (y * 2).min(h - 1);
        let y1 = (y * 2 + 1).min(h - 1);
        let r0 = &prev[y0 * row_stride..][..row_stride];
        let r1 = &prev[y1 * row_stride..][..row_stride];
        let out_row = &mut dst[dy * dst_row_stride..][..dst_row_stride];
        if w >= 2 && w == nw * 2 {
            // Fast power-of-two / even-width inner loop (zero bounds checks per pixel).
            for x in 0..nw {
                let s0 = x * 8;
                let s1 = s0 + 4;
                let d = x * 4;
                out_row[d] = ((r0[s0] as u16 + r0[s1] as u16 + r1[s0] as u16 + r1[s1] as u16 + 2) >> 2) as u8;
                out_row[d + 1] = ((r0[s0 + 1] as u16 + r0[s1 + 1] as u16 + r1[s0 + 1] as u16 + r1[s1 + 1] as u16 + 2) >> 2) as u8;
                out_row[d + 2] = ((r0[s0 + 2] as u16 + r0[s1 + 2] as u16 + r1[s0 + 2] as u16 + r1[s1 + 2] as u16 + 2) >> 2) as u8;
                out_row[d + 3] = ((r0[s0 + 3] as u16 + r0[s1 + 3] as u16 + r1[s0 + 3] as u16 + r1[s1 + 3] as u16 + 2) >> 2) as u8;
            }
        } else {
            for x in 0..nw {
                let x0 = (x * 2).min(w - 1) * 4;
                let x1 = (x * 2 + 1).min(w - 1) * 4;
                let d = x * 4;
                for c in 0..4 {
                    let sum = r0[x0 + c] as u16 + r0[x1 + c] as u16 + r1[x0 + c] as u16 + r1[x1 + c] as u16;
                    out_row[d + c] = ((sum + 2) >> 2) as u8;
                }
            }
        }
    }
}

/// Builds a full 2x2 box-filtered mip chain starting from `level0` (RGBA8, `width * height * 4`).
/// Automatically parallelizes row bands on large textures (e.g. `2048x1024` panoramic sky domes).
pub fn build_rgba_mip_chain(width: u32, height: u32, level0: Vec<u8>) -> Vec<Vec<u8>> {
    let mut mips = vec![level0];
    let mut w = width.max(1) as usize;
    let mut h = height.max(1) as usize;
    while w > 1 || h > 1 {
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let prev = mips.last().expect("at least level0").as_slice();
        let mut next = vec![0u8; nw * nh * 4];
        if nw * nh >= 262_144 && nh >= 64 {
            let workers = std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(8)
                .min(nh / 16)
                .max(1);
            let rows_per_chunk = nh.div_ceil(workers);
            let dst_row_stride = nw * 4;
            std::thread::scope(|s| {
                for (chunk_idx, out_chunk) in next.chunks_mut(rows_per_chunk * dst_row_stride).enumerate() {
                    let y_start = chunk_idx * rows_per_chunk;
                    s.spawn(move || {
                        downsample_rows_2x2(prev, w, h, nw, y_start, out_chunk);
                    });
                }
            });
        } else {
            downsample_rows_2x2(prev, w, h, nw, 0, &mut next);
        }
        mips.push(next);
        w = nw;
        h = nh;
    }
    mips
}

/// Optional module upgrade context (carries Nar Shaddaa district color-grading when active).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpgradeContext {
    pub district: Option<NarDistrict>,
}

impl UpgradeContext {
    pub fn for_module(module: &str) -> Self {
        Self {
            district: classify_district(module),
        }
    }
}

/// 2-pass alpha-bleed RGB dilation for true alpha-cutout textures (foliage, grates, decals).
/// Replaces RGB of near-transparent (`alpha <= 4`) pixels with the weighted average RGB of their
/// opaque/semi-opaque 8-connected neighbors while preserving every alpha byte verbatim, preventing
/// dark interpolation halos during 2× super-resolution and mipmap downsampling.
fn bleed_cutout_rgb(w: usize, h: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let expected = w * h * 4;
    if rgba.len() < expected {
        return None;
    }
    let mut has_transparent = false;
    let mut has_opaque = false;
    for px in rgba[..expected].chunks_exact(4) {
        if px[3] <= 4 {
            has_transparent = true;
        } else if px[3] >= 16 {
            has_opaque = true;
        }
        if has_transparent && has_opaque {
            break;
        }
    }
    if !(has_transparent && has_opaque) {
        return None;
    }

    let mut cur = rgba[..expected].to_vec();
    let mut next = cur.clone();
    let mut valid = vec![false; w * h];
    for (i, px) in cur.chunks_exact(4).enumerate() {
        valid[i] = px[3] > 4;
    }
    let mut next_valid = valid.clone();

    for _pass in 0..2 {
        let mut changed = false;
        for y in 0..h {
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(h - 1);
            for x in 0..w {
                let p = y * w + x;
                if valid[p] {
                    continue;
                }
                let x_lo = x.saturating_sub(1);
                let x_hi = (x + 1).min(w - 1);
                let (mut sr, mut sg, mut sb, mut sw) = (0u32, 0u32, 0u32, 0u32);
                for ny in y_lo..=y_hi {
                    for nx in x_lo..=x_hi {
                        let np = ny * w + nx;
                        if valid[np] {
                            let off = np * 4;
                            let weight = (cur[off + 3] as u32).max(16);
                            sr += cur[off] as u32 * weight;
                            sg += cur[off + 1] as u32 * weight;
                            sb += cur[off + 2] as u32 * weight;
                            sw += weight;
                        }
                    }
                }
                if sw > 0 {
                    let off = p * 4;
                    next[off] = ((sr + sw / 2) / sw) as u8;
                    next[off + 1] = ((sg + sw / 2) / sw) as u8;
                    next[off + 2] = ((sb + sw / 2) / sw) as u8;
                    // Preserve original alpha verbatim.
                    next[off + 3] = rgba[off + 3];
                    next_valid[p] = true;
                    changed = true;
                }
            }
        }
        cur.copy_from_slice(&next);
        valid.copy_from_slice(&next_valid);
        if !changed {
            break;
        }
    }
    Some(cur)
}

/// Heuristic tileability detector: returns `(wrap_x, wrap_y)` so seamlessly tiled room walls/floors
/// wrap cleanly across borders while UV-atlased placeables clamp cleanly without opposite-edge bleed.
fn detect_tile_wrap(w: usize, h: usize, rgba: &[u8]) -> (bool, bool) {
    if w < 8 || h < 8 {
        return (false, false);
    }
    let mut diff_x = 0u64;
    let step_y = (h / 32).max(1);
    let mut cnt_x = 0u64;
    let mut y = 0;
    while y < h {
        let l = (y * w) * 4;
        let r = (y * w + (w - 1)) * 4;
        diff_x += (rgba[l] as i32 - rgba[r] as i32).unsigned_abs() as u64
            + (rgba[l + 1] as i32 - rgba[r + 1] as i32).unsigned_abs() as u64
            + (rgba[l + 2] as i32 - rgba[r + 2] as i32).unsigned_abs() as u64;
        cnt_x += 3;
        y += step_y;
    }

    let mut diff_y = 0u64;
    let step_x = (w / 32).max(1);
    let mut cnt_y = 0u64;
    let mut x = 0;
    while x < w {
        let t = x * 4;
        let b = ((h - 1) * w + x) * 4;
        diff_y += (rgba[t] as i32 - rgba[b] as i32).unsigned_abs() as u64
            + (rgba[t + 1] as i32 - rgba[b + 1] as i32).unsigned_abs() as u64
            + (rgba[t + 2] as i32 - rgba[b + 2] as i32).unsigned_abs() as u64;
        cnt_y += 3;
        x += step_x;
    }

    let wrap_x = cnt_x > 0 && diff_x <= cnt_x * 20;
    let wrap_y = cnt_y > 0 && diff_y <= cnt_y * 20;
    (wrap_x, wrap_y)
}

#[inline]
fn idx_axis(i: isize, len: usize, wrap: bool) -> usize {
    if wrap {
        i.rem_euclid(len as isize) as usize
    } else {
        i.clamp(0, len as isize - 1) as usize
    }
}

/// Fast separable fixed-point 2× Catmull-Rom upscaler with exact half-texel alignment,
/// anti-ringing local extrema clamp, and optional edge-directed diagonal refinement.
///
/// Output texel centers `o = 2x` and `o = 2x + 1` sit at source coordinates `x - 0.25` and `x + 0.25`,
/// preserving UV alignment on tiled walls and placeables with zero 0.5-texel drift.
fn upscale_2x_catmull_rom(
    w: usize,
    h: usize,
    rgba: &[u8],
    ring_margin: i32,
    edge_directed: bool,
) -> Vec<u8> {
    let nw = w * 2;
    let nh = h * 2;
    let (wrap_x, wrap_y) = detect_tile_wrap(w, h, rgba);

    // Precompute neighbor index tables along X and Y (eliminates per-pixel branching).
    let mut xm2 = vec![0usize; w];
    let mut xm1 = vec![0usize; w];
    let mut xp1 = vec![0usize; w];
    let mut xp2 = vec![0usize; w];
    for x in 0..w {
        let xi = x as isize;
        xm2[x] = idx_axis(xi - 2, w, wrap_x) * 4;
        xm1[x] = idx_axis(xi - 1, w, wrap_x) * 4;
        xp1[x] = idx_axis(xi + 1, w, wrap_x) * 4;
        xp2[x] = idx_axis(xi + 2, w, wrap_x) * 4;
    }

    // Pass 1: horizontal 2× Catmull-Rom (`w x h` -> `2w x h`).
    // Exact Catmull-Rom weights at t = 0.25: (-9, 111, 29, -3) / 128; at t = 0.75: (-3, 29, 111, -9) / 128.
    let mut horiz = vec![0u8; nw * h * 4];
    let src_stride = w * 4;
    let mid_stride = nw * 4;
    for y in 0..h {
        let src_row = &rgba[y * src_stride..][..src_stride];
        let dst_row = &mut horiz[y * mid_stride..][..mid_stride];
        for x in 0..w {
            let i_m2 = xm2[x];
            let i_m1 = xm1[x];
            let i_0 = x * 4;
            let i_p1 = xp1[x];
            let i_p2 = xp2[x];
            let d_even = x * 8;
            let d_odd = d_even + 4;

            for c in 0..4 {
                let p_m2 = src_row[i_m2 + c] as i32;
                let p_m1 = src_row[i_m1 + c] as i32;
                let p_0 = src_row[i_0 + c] as i32;
                let p_p1 = src_row[i_p1 + c] as i32;
                let p_p2 = src_row[i_p2 + c] as i32;

                let margin = if c == 3 { 0 } else { ring_margin };

                // Even pixel (`x - 0.25`, between `x-1` and `x`)
                let ve = (-3 * p_m2 + 29 * p_m1 + 111 * p_0 - 9 * p_p1 + 64) >> 7;
                let lo_e = p_m1.min(p_0) - margin;
                let hi_e = p_m1.max(p_0) + margin;
                dst_row[d_even + c] = ve.clamp(lo_e, hi_e).clamp(0, 255) as u8;

                // Odd pixel (`x + 0.25`, between `x` and `x+1`)
                let vo = (-9 * p_m1 + 111 * p_0 + 29 * p_p1 - 3 * p_p2 + 64) >> 7;
                let lo_o = p_0.min(p_p1) - margin;
                let hi_o = p_0.max(p_p1) + margin;
                dst_row[d_odd + c] = vo.clamp(lo_o, hi_o).clamp(0, 255) as u8;
            }
        }
    }

    // Pass 2: vertical 2× Catmull-Rom (`2w x h` -> `2w x 2h`).
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..h {
        let yi = y as isize;
        let r_m2 = &horiz[idx_axis(yi - 2, h, wrap_y) * mid_stride..][..mid_stride];
        let r_m1 = &horiz[idx_axis(yi - 1, h, wrap_y) * mid_stride..][..mid_stride];
        let r_0 = &horiz[y * mid_stride..][..mid_stride];
        let r_p1 = &horiz[idx_axis(yi + 1, h, wrap_y) * mid_stride..][..mid_stride];
        let r_p2 = &horiz[idx_axis(yi + 2, h, wrap_y) * mid_stride..][..mid_stride];

        let (head, tail) = out.split_at_mut((y * 2 + 1) * mid_stride);
        let dst_even = &mut head[(y * 2) * mid_stride..];
        let dst_odd = &mut tail[..mid_stride];

        for i in 0..mid_stride {
            let p_m2 = r_m2[i] as i32;
            let p_m1 = r_m1[i] as i32;
            let p_0 = r_0[i] as i32;
            let p_p1 = r_p1[i] as i32;
            let p_p2 = r_p2[i] as i32;
            let margin = if (i & 3) == 3 { 0 } else { ring_margin };

            let ve = (-3 * p_m2 + 29 * p_m1 + 111 * p_0 - 9 * p_p1 + 64) >> 7;
            let lo_e = p_m1.min(p_0) - margin;
            let hi_e = p_m1.max(p_0) + margin;
            dst_even[i] = ve.clamp(lo_e, hi_e).clamp(0, 255) as u8;

            let vo = (-9 * p_m1 + 111 * p_0 + 29 * p_p1 - 3 * p_p2 + 64) >> 7;
            let lo_o = p_0.min(p_p1) - margin;
            let hi_o = p_0.max(p_p1) + margin;
            dst_odd[i] = vo.clamp(lo_o, hi_o).clamp(0, 255) as u8;
        }
    }

    // Optional fast edge-directed diagonal refinement: eliminates 45° staircase jagging on
    // angled masonry arches, cracks, foliage stems, and carved paneling.
    if edge_directed && w >= 4 && h >= 4 {
        #[inline]
        fn luma(px: &[u8]) -> i32 {
            (px[0] as i32 * 54 + px[1] as i32 * 183 + px[2] as i32 * 19) >> 8
        }
        for y in 0..(h - 1) {
            let row0 = y * src_stride;
            let row1 = (y + 1) * src_stride;
            let o_y0 = (y * 2 + 1) * mid_stride;
            let o_y1 = (y * 2 + 2) * mid_stride;
            for x in 0..(w - 1) {
                let p00 = &rgba[row0 + x * 4..][..4];
                let p10 = &rgba[row0 + (x + 1) * 4..][..4];
                let p01 = &rgba[row1 + x * 4..][..4];
                let p11 = &rgba[row1 + (x + 1) * 4..][..4];
                let d_main = (luma(p00) - luma(p11)).abs();
                let d_anti = (luma(p10) - luma(p01)).abs();
                let diff = (d_main - d_anti).abs();
                if diff <= 26 {
                    continue;
                }
                // Blend weight scales smoothly up to 24% on strong diagonal edges.
                let weight = ((diff - 26).min(64) * 24 / 64).max(4);
                let inv_w = 100 - weight;
                let ox0 = (x * 2 + 1) * 4;
                let ox1 = (x * 2 + 2) * 4;
                if d_main < d_anti {
                    // Continuous edge runs TL(00) <-> BR(11): reinforce off-diagonal subpixels along TL/BR average.
                    for c in 0..3 {
                        let diag = (p00[c] as i32 + p11[c] as i32) >> 1;
                        let a_idx = o_y0 + ox0 + c;
                        let b_idx = o_y1 + ox1 + c;
                        out[a_idx] = ((out[a_idx] as i32 * inv_w + diag * weight + 50) / 100) as u8;
                        out[b_idx] = ((out[b_idx] as i32 * inv_w + diag * weight + 50) / 100) as u8;
                    }
                } else {
                    // Continuous edge runs TR(10) <-> BL(01): reinforce along TR/BL average.
                    for c in 0..3 {
                        let diag = (p10[c] as i32 + p01[c] as i32) >> 1;
                        let a_idx = o_y0 + ox1 + c;
                        let b_idx = o_y1 + ox0 + c;
                        out[a_idx] = ((out[a_idx] as i32 * inv_w + diag * weight + 50) / 100) as u8;
                        out[b_idx] = ((out[b_idx] as i32 * inv_w + diag * weight + 50) / 100) as u8;
                    }
                }
            }
        }
    }

    out
}

/// District-calibrated lore-accurate diffuse grading parameters:
/// - **Zero artificial purple/blue wash on Nar Shaddaa!**
/// - Subtle architectural contrast, restrained saturation, and bloom-safe `<= 0.92` ceiling.
fn diffuse_grade_params(district: Option<NarDistrict>) -> (f32, f32, [f32; 3]) {
    match district {
        // SWTOR Hutt Space Promenade: crisp bronze/durasteel contrast, neutral-warm slate balance.
        Some(NarDistrict::Affluent) => (1.09, 1.05, [1.02, 1.00, 0.96]),
        // Reclaimed urban industrial sprawl: weathered smog-ochre patina & crisp grime contrast.
        Some(NarDistrict::Poor) => (1.09, 1.04, [1.04, 0.99, 0.92]),
        // Jekk'Jekk Tarr cyanogen tunnels: subtle eerie industrial cyanogen tint (never neon lime).
        Some(NarDistrict::ToxicJekk) => (1.08, 1.05, [0.95, 1.04, 0.94]),
        // Galaxy-wide 3951 BBY Star Wars standard: clean filmic contrast & natural palette fidelity.
        None => (1.06, 1.04, [1.0, 1.0, 1.0]),
    }
}

/// FidelityFX CAS-inspired Contrast-Adaptive Sharpening + lore-accurate tonal grading +
/// bloom-safe `<= 0.92` soft-knee cap, preserving alpha verbatim.
fn cas_sharpen_and_grade_diffuse(
    width: u32,
    height: u32,
    rgba: &[u8],
    district: Option<NarDistrict>,
    cas_peak: f32,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let expected = w.saturating_mul(h).saturating_mul(4);
    if w == 0 || h == 0 || rgba.len() < expected {
        return rgba.to_vec();
    }

    let (contrast, saturation, tint) = diffuse_grade_params(district);
    let mut out = vec![0u8; expected];
    const INV_255: f32 = 1.0 / 255.0;
    const MAX_OUT: f32 = 0.92;
    let row_stride = w * 4;

    for y in 0..h {
        let row_c = &rgba[y * row_stride..][..row_stride];
        let row_n = &rgba[y.saturating_sub(1) * row_stride..][..row_stride];
        let row_s = &rgba[(y + 1).min(h - 1) * row_stride..][..row_stride];
        let dst_row = &mut out[y * row_stride..][..row_stride];

        for x in 0..w {
            let idx = x * 4;
            let idx_w = x.saturating_sub(1) * 4;
            let idx_e = (x + 1).min(w - 1) * 4;

            // Compute luma across 5-tap cross for adaptive CAS weight & DXT flat-block noise gate.
            let lc = (row_c[idx] as f32 * 0.2126
                + row_c[idx + 1] as f32 * 0.7152
                + row_c[idx + 2] as f32 * 0.0722)
                * INV_255;
            let ln = (row_n[idx] as f32 * 0.2126
                + row_n[idx + 1] as f32 * 0.7152
                + row_n[idx + 2] as f32 * 0.0722)
                * INV_255;
            let ls = (row_s[idx] as f32 * 0.2126
                + row_s[idx + 1] as f32 * 0.7152
                + row_s[idx + 2] as f32 * 0.0722)
                * INV_255;
            let lw = (row_c[idx_w] as f32 * 0.2126
                + row_c[idx_w + 1] as f32 * 0.7152
                + row_c[idx_w + 2] as f32 * 0.0722)
                * INV_255;
            let le = (row_c[idx_e] as f32 * 0.2126
                + row_c[idx_e + 1] as f32 * 0.7152
                + row_c[idx_e + 2] as f32 * 0.0722)
                * INV_255;

            let lmin = lc.min(ln).min(ls).min(lw).min(le);
            let lmax = lc.max(ln).max(ls).max(lw).max(le);
            let span = lmax - lmin;

            // Noise gate suppresses DXT 4x4 block amplification on flat gradients while delivering
            // crisp adaptive contrast on masonry seams, durasteel rivets, terrain, and foliage.
            let gate = ((span - 0.018) / 0.032).clamp(0.0, 1.0);
            let soft_amp = (lmin.min(1.0 - lmax) / lmax.max(1e-4)).clamp(0.0, 1.0).sqrt();
            let w_cas = -cas_peak * soft_amp * gate;
            let inv_norm = 1.0 / (1.0 + 4.0 * w_cas);

            let mut rgb = [0.0f32; 3];
            for c in 0..3 {
                let cc = row_c[idx + c] as f32 * INV_255;
                let cn = row_n[idx + c] as f32 * INV_255;
                let cs = row_s[idx + c] as f32 * INV_255;
                let cw = row_c[idx_w + c] as f32 * INV_255;
                let ce = row_c[idx_e + c] as f32 * INV_255;

                let sharpened = ((cn + cs + cw + ce) * w_cas + cc) * inv_norm;
                // Anti-ringing clamp to local 5-tap envelope + tiny crispness headroom.
                let cmin = cc.min(cn).min(cs).min(cw).min(ce);
                let cmax = cc.max(cn).max(cs).max(cw).max(ce);
                rgb[c] = sharpened.clamp((cmin - 0.03).max(0.0), (cmax + 0.03).min(1.0));
            }

            // Zero-preserving luma S-curve contrast: scales RGB proportionally by `l_out / l_in`
            // so dark hues (e.g. Ravager `lsi_door05`, Ebon Hawk `leh_hyper01`) never black-clip
            // weaker channels to 0 or shift into monochrome neon red/blue.
            let l_in = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            if l_in > 1e-4 {
                let s = l_in * l_in * (3.0 - 2.0 * l_in);
                let l_out = l_in + (s - l_in) * ((contrast - 1.0) * 2.2);
                let gain = (l_out / l_in).clamp(0.5, 1.35);
                rgb[0] = (rgb[0] * gain).clamp(0.0, 1.0);
                rgb[1] = (rgb[1] * gain).clamp(0.0, 1.0);
                rgb[2] = (rgb[2] * gain).clamp(0.0, 1.0);
            }

            let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            for c_idx in 0..3 {
                let graded = (luma + (rgb[c_idx] - luma) * saturation) * tint[c_idx];
                // Smooth soft-knee cap below 0.92 so whites never trigger false bloom.
                let capped = if graded > 0.80 {
                    let excess = graded - 0.80;
                    0.80 + (excess * 0.60).min(MAX_OUT - 0.80)
                } else {
                    graded
                };
                dst_row[idx + c_idx] = (capped.clamp(0.0, MAX_OUT) * 255.0).round() as u8;
            }
            dst_row[idx + 3] = row_c[idx + 3];
        }
    }
    out
}

/// Applies deterministic 1× Contrast-Adaptive micro-detail enhancement, subtle contrast, and
/// bloom-safe `<= 0.92` (`235`) ceiling to an RGBA8 diffuse texture while preserving alpha verbatim.
/// (Used for `> 512px` diffuse textures and direct 1× API callers; runtime environment textures
/// `<= 512px` go through [`upscale_diffuse_rgba`] for true 2× super-resolution.)
pub fn upgrade_diffuse_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    upgrade_diffuse_rgba_with_district(width, height, rgba, None)
}

/// District-aware 1× variant of [`upgrade_diffuse_rgba`] with lore-accurate Nar Shaddaa grading
/// (`Affluent` / `Poor` / `ToxicJekk`, zero artificial purple wash), staying strictly `<= 0.92`
/// bloom-safe and preserving alpha verbatim.
pub fn upgrade_diffuse_rgba_with_district(
    width: u32,
    height: u32,
    rgba: &[u8],
    district: Option<NarDistrict>,
) -> Vec<u8> {
    cas_sharpen_and_grade_diffuse(width, height, rgba, district, 0.145)
}

/// True 2× super-resolution diffuse pipeline for eligible environment textures:
/// - Textures `4..=512px` on longest side -> **2× edge-directed Catmull-Rom upscale** (up to
///   `1024px` cap) with alpha-bleed cutout halo prevention (when `!is_envmap_alpha`), anti-ringing
///   clamping, FidelityFX CAS-inspired adaptive micro-detail restoration, and lore-accurate grading.
/// - Textures `> 512px` (or `< 4px`) -> crisp 1× CAS enhancement without VRAM bloat.
pub fn upscale_diffuse_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    district: Option<NarDistrict>,
    is_envmap_alpha: bool,
) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let expected = w.saturating_mul(h).saturating_mul(4);
    if w == 0 || h == 0 || rgba.len() < expected {
        return (width, height, rgba.to_vec());
    }
    if width >= 4 && height >= 4 && width.max(height) <= MAX_DIFFUSE_UPSCALE_SRC {
        let bled = if !is_envmap_alpha {
            bleed_cutout_rgb(w, h, rgba)
        } else {
            None
        };
        let src = bled.as_deref().unwrap_or(&rgba[..expected]);
        let up = upscale_2x_catmull_rom(w, h, src, 6, true);
        let nw = width * 2;
        let nh = height * 2;
        let final_rgba = cas_sharpen_and_grade_diffuse(nw, nh, &up, district, 0.195);
        (nw, nh, final_rgba)
    } else {
        let enhanced = cas_sharpen_and_grade_diffuse(width, height, rgba, district, 0.15);
        (width, height, enhanced)
    }
}

/// Lifts crushed `#000000`–`#080808` shadow floors in vanilla lightmaps slightly for readable cave
/// and corridor silhouettes while capping peak lightmap energy at `<= 0.78` (`199`) and preserving
/// alpha verbatim.
pub fn upgrade_lightmap_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    upgrade_lightmap_rgba_with_district(width, height, rgba, None)
}

/// District-aware lightmap enhancement with **lore-accurate** 3951 BBY SWTOR/KOTOR II palettes:
/// - `Affluent` (`301/306/307/351/352nar`): grounded cool smog-slate shadows transitioning to warm
///   Hutt Promenade amber-gold highlights (**NO artificial purple/blue wash!**)
/// - `Poor` (`302/303/350nar`): smog-slate shadows to warm sodium-amber industrial worklight
/// - `ToxicJekk` (`304/305nar`): atmospheric cyanogen-emerald haze
/// All channels remain strictly capped `<= 0.78` with alpha preserved verbatim.
pub fn upgrade_lightmap_rgba_with_district(
    width: u32,
    height: u32,
    rgba: &[u8],
    district: Option<NarDistrict>,
) -> Vec<u8> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || rgba.len() < expected {
        return rgba.to_vec();
    }

    const SHADOW_FLOOR: f32 = 0.040;
    const MAX_LM: f32 = 0.78;
    const INV_255: f32 = 1.0 / 255.0;
    let mut out = vec![0u8; expected];

    for (dst, src) in out
        .chunks_exact_mut(4)
        .zip(rgba[..expected].chunks_exact(4))
    {
        let mut base = [0.0f32; 3];
        for c in 0..3 {
            let v = (src[c] as f32) * INV_255;
            let inv = (1.0 - v).clamp(0.0, 1.0);
            base[c] = v + SHADOW_FLOOR * inv * inv * inv;
        }
        let luma = (0.2126 * base[0] + 0.7152 * base[1] + 0.0722 * base[2]).clamp(0.0, 1.0);

        let graded: [f32; 3] = match district {
            Some(NarDistrict::Affluent) => {
                // Lore-accurate SWTOR Promenade: clean neutral-slate shadow bounce -> warm golden-amber
                // architectural highlights (completely free of artificial grape-purple tint!).
                let t = ((luma - 0.14) / 0.56).clamp(0.0, 1.0);
                let cool_slate = [0.95f32, 0.96, 1.00];
                let warm_gold = [1.06f32, 1.01, 0.92];
                let shadow_lift = [0.014f32, 0.013, 0.015];
                [
                    base[0] * (cool_slate[0] * (1.0 - t) + warm_gold[0] * t) + shadow_lift[0] * (1.0 - luma),
                    base[1] * (cool_slate[1] * (1.0 - t) + warm_gold[1] * t) + shadow_lift[1] * (1.0 - luma),
                    base[2] * (cool_slate[2] * (1.0 - t) + warm_gold[2] * t) + shadow_lift[2] * (1.0 - luma),
                ]
            }
            Some(NarDistrict::Poor) => {
                // Smog-slate shadows -> warm sodium-amber & rust reclaimed industrial highlights.
                let t = ((luma - 0.10) / 0.55).clamp(0.0, 1.0);
                let slate = [0.88f32, 0.91, 0.95];
                let amber = [1.14f32, 0.97, 0.80];
                [
                    base[0] * (slate[0] * (1.0 - t) + amber[0] * t),
                    base[1] * (slate[1] * (1.0 - t) + amber[1] * t),
                    base[2] * (slate[2] * (1.0 - t) + amber[2] * t),
                ]
            }
            Some(NarDistrict::ToxicJekk) => {
                // Moody Jekk'Jekk Tarr cyanogen-emerald atmospheric haze.
                let scale = [0.82f32, 1.12, 0.88];
                [
                    base[0] * scale[0] + 0.010 * (1.0 - luma),
                    base[1] * scale[1] + 0.032 * (1.0 - luma),
                    base[2] * scale[2] + 0.016 * (1.0 - luma),
                ]
            }
            None => base,
        };

        for c in 0..3 {
            let capped = if graded[c] > 0.62 {
                let t = (graded[c] - 0.62) / 0.38;
                0.62 + t.min(1.0) * (MAX_LM - 0.62)
            } else {
                graded[c]
            };
            dst[c] = (capped.clamp(0.0, MAX_LM) * 255.0).round() as u8;
        }
        dst[3] = src[3];
    }
    out
}

/// Smooth 2× lightmap upscaling + shadow floor lift + bloom-safe `<= 0.78` cap:
/// - Lightmaps `4..=256px` on longest side -> smooth ring-free 2× Catmull-Rom upscale (up to `512px`)
///   so coarse 2004 baked shadow edges read cleanly without pixel stair-stepping.
/// - Larger lightmaps -> 1× shadow lift & lore-accurate grading.
pub fn upscale_lightmap_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    district: Option<NarDistrict>,
) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let expected = w.saturating_mul(h).saturating_mul(4);
    if w == 0 || h == 0 || rgba.len() < expected {
        return (width, height, rgba.to_vec());
    }
    if width >= 4 && height >= 4 && width.max(height) <= MAX_LIGHTMAP_UPSCALE_SRC {
        let smooth = upscale_2x_catmull_rom(w, h, &rgba[..expected], 0, false);
        let nw = width * 2;
        let nh = height * 2;
        let graded = upgrade_lightmap_rgba_with_district(nw, nh, &smooth, district);
        (nw, nh, graded)
    } else {
        let graded = upgrade_lightmap_rgba_with_district(width, height, rgba, district);
        (width, height, graded)
    }
}

fn district_cache_tag(district: Option<NarDistrict>) -> &'static str {
    match district {
        Some(NarDistrict::Affluent) => "nar_aff",
        Some(NarDistrict::Poor) => "nar_poor",
        Some(NarDistrict::ToxicJekk) => "nar_toxic",
        None => "std",
    }
}

// ============================================================================
// Fast Cross-Module In-RAM Cache & Atomic Raw Disk Cache (`upscale_cache_v3`)
// ============================================================================

const DISK_CACHE_MAGIC: &[u8; 4] = b"PRU2";
const DISK_CACHE_HEADER_BYTES: usize = 24;
const GLOBAL_RAM_CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024; // 256 MB cap across campaign transitions

struct CachedUpgrade {
    width: u32,
    height: u32,
    mips: Vec<Vec<u8>>,
    bytes: usize,
}

#[derive(Default)]
struct GlobalRamCache {
    entries: HashMap<(String, u64), Arc<CachedUpgrade>>,
    total_bytes: usize,
}

static GLOBAL_RAM_CACHE: OnceLock<Mutex<GlobalRamCache>> = OnceLock::new();
static DISK_WRITER_HANDLES: OnceLock<Mutex<Vec<std::thread::JoinHandle<()>>>> = OnceLock::new();

fn disk_cache_enabled() -> bool {
    !std::env::var("PR_UPSCALE_CACHE").is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
    })
}

fn disk_cache_dir() -> Option<PathBuf> {
    if !disk_cache_enabled() {
        return None;
    }
    if let Ok(custom) = std::env::var("PR_UPSCALE_CACHE_DIR")
        && !custom.trim().is_empty()
    {
        return Some(PathBuf::from(custom));
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return Some(
            PathBuf::from(local)
                .join("ProjectRedemption")
                .join("upscale_cache_v3"),
        );
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return Some(
            PathBuf::from(xdg)
                .join("project-redemption")
                .join("upscale_cache_v3"),
        );
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return Some(
            PathBuf::from(home)
                .join(".cache")
                .join("project-redemption")
                .join("upscale_cache_v3"),
        );
    }
    None
}

fn fnv1a64_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// Cached directory scan of clean-room high-resolution diffuse PNG overrides under
/// `<pack_dir>/textures/overrides/<name_low>.png` (scanned once per process, zero per-texture stat).
fn pack_texture_overrides() -> &'static HashMap<String, PathBuf> {
    static OVERRIDES: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    OVERRIDES.get_or_init(|| {
        let mut map = HashMap::new();
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return map;
        };
        let dir = pack_dir.join("textures").join("overrides");
        let Ok(entries) = fs::read_dir(dir) else {
            return map;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                let key = stem.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    map.insert(key, path);
                }
            }
        }
        map
    })
}

fn resolve_override_in_map<'a>(
    map: &'a HashMap<String, PathBuf>,
    model_name: &str,
    node_name: &str,
    tex_name: &str,
) -> Option<(&'a str, &'a std::path::Path)> {
    if map.is_empty() {
        return None;
    }
    let tex_low = tex_name.trim().to_ascii_lowercase();
    if tex_low.is_empty() {
        return None;
    }
    let model_low = model_name.trim().to_ascii_lowercase();
    let model_nodig = model_low.trim_start_matches(|c: char| c.is_ascii_digit());
    let node_low = node_name.trim().to_ascii_lowercase();

    // Priority order:
    // 1. {model_low}__{node_low}__{tex_low}       (exact model + trimesh node)
    // 2. {model_nodig}__{node_low}__{tex_low}     (digit-stripped model + trimesh node)
    // 3. {model_low}__{tex_low}                   (exact model, e.g. 003ebob__leh_scre01)
    // 4. {model_nodig}__{tex_low}                 (digit-stripped model, e.g. ebob__leh_scre01)
    // 5. {tex_low}                                (global fallback, e.g. leh_scre01)
    if !model_low.is_empty() {
        if !node_low.is_empty() {
            let k1 = format!("{model_low}__{node_low}__{tex_low}");
            if let Some((k, p)) = map.get_key_value(&k1) {
                return Some((k.as_str(), p.as_path()));
            }
            if !model_nodig.is_empty() && model_nodig != model_low {
                let k2 = format!("{model_nodig}__{node_low}__{tex_low}");
                if let Some((k, p)) = map.get_key_value(&k2) {
                    return Some((k.as_str(), p.as_path()));
                }
            }
        }
        let k3 = format!("{model_low}__{tex_low}");
        if let Some((k, p)) = map.get_key_value(&k3) {
            return Some((k.as_str(), p.as_path()));
        }
        if !model_nodig.is_empty() && model_nodig != model_low {
            let k4 = format!("{model_nodig}__{tex_low}");
            if let Some((k, p)) = map.get_key_value(&k4) {
                return Some((k.as_str(), p.as_path()));
            }
        }
    }
    map.get_key_value(&tex_low)
        .map(|(k, p)| (k.as_str(), p.as_path()))
}

/// Cached lookup of dedicated `pr_tel_surf_*` PBR albedo PNGs under `<pack_dir>/textures/`
/// strictly scoped to Telos IV Surface outdoor Restoration Zone modules (`231tel` / `233tel`).
/// Never touches or overwrites `tel_rock*.png` used by Citadel Station or Polar Plateau!
fn telos_surface_texture_paths() -> &'static HashMap<&'static str, PathBuf> {
    static MAP: OnceLock<HashMap<&'static str, PathBuf>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::new();
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return map;
        };
        let tex_dir = pack_dir.join("textures");
        for (key, filename) in [
            ("231tel_surf__tel_rock", "pr_tel_surf_cliff_oasis_albedo.png"),
            ("231tel_surf__cliff_basalt", "pr_tel_surf_cliff_basalt_albedo.png"),
            ("231tel_surf__cliff_strata", "pr_tel_surf_cliff_strata_albedo.png"),
            ("231tel_surf__tel_sand01", "pr_tel_surf_sand_albedo.png"),
        ] {
            let p = tex_dir.join(filename);
            if p.is_file() {
                map.insert(key, p);
            }
        }
        map
    })
}

/// Resolves a Telos IV Surface (`231tel` / `233tel`) blasted cliff / coastal sand albedo override
/// strictly scoped with a `__` cache key so Citadel Station & Polar Plateau textures stay untouched.
fn resolve_telos_surface_texture_override(
    module_low: &str,
    model_name: &str,
    node_name: &str,
    tex_name: &str,
) -> Option<(&'static str, &'static std::path::Path)> {
    if !crate::gpu::telos_surface::is_telos_surface_module(module_low) {
        return None;
    }
    let model_low = model_name.trim().to_ascii_lowercase();
    if model_low == "231telf" {
        return None;
    }
    let map = telos_surface_texture_paths();
    if map.is_empty() {
        return None;
    }
    let tex_low = tex_name.trim().to_ascii_lowercase();
    let node_low = node_name.trim().to_ascii_lowercase();
    let key: &'static str = match tex_low.as_str() {
        "tel_rock" => "231tel_surf__tel_rock",
        "tel_rock02" | "tel_rock03" | "tel_rock07" => {
            if node_low.starts_with("cylinder")
                || node_low.starts_with("walkrock")
                || node_low.starts_with("uprock")
                || node_low.starts_with("newrock")
            {
                "231tel_surf__cliff_strata"
            } else {
                "231tel_surf__cliff_basalt"
            }
        }
        "tel_sand01" => "231tel_surf__tel_sand01",
        _ => return None,
    };
    map.get_key_value(key).map(|(&k, p)| (k, p.as_path()))
}

fn resolve_pack_texture_override(
    model_name: &str,
    node_name: &str,
    tex_name: &str,
) -> Option<(&'static str, &'static std::path::Path)> {
    resolve_override_in_map(pack_texture_overrides(), model_name, node_name, tex_name)
}

fn decode_override_png(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = fs::read(path).ok()?;
    let (w, h, rgba) = crate::env_overhaul::decode_png_rgba(&bytes)?;
    if w < 4 || h < 4 {
        return None;
    }
    // KOTOR II retail TPC textures (`base.texture.rgba(0, 0)`) use OpenGL bottom-up scanline
    // order (`row 0 = bottom`), whereas standard PNGs decode top-down (`row 0 = top`). Flip
    // rows vertically so clean-room override PNGs align 1:1 with vanilla TPC UV orientation.
    let row_bytes = (w as usize) * 4;
    let hu = h as usize;
    let mut flipped = Vec::with_capacity(row_bytes * hu);
    for y in (0..hu).rev() {
        let off = y * row_bytes;
        flipped.extend_from_slice(&rgba[off..off + row_bytes]);
    }
    Some((w, h, flipped))
}

/// Fast deterministic content hash over source mip 0 raw bytes + dimensions + pixel format +
/// envmap/district flags (`< 0.01 ms` per DXT texture). Mixes clean-room override PNG metadata
/// when `<pack_dir>/textures/overrides/<stem>.png` is present so stale cache entries auto-invalidate.
fn compute_source_hash(
    base: &LoadedTexture,
    is_lm: bool,
    is_envmap_alpha: bool,
    district: Option<NarDistrict>,
    override_path: Option<&std::path::Path>,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = fnv1a64_bytes(h, &UPSCALE_PIPELINE_VERSION.to_le_bytes());
    h = fnv1a64_bytes(h, &base.texture.width.to_le_bytes());
    h = fnv1a64_bytes(h, &base.texture.height.to_le_bytes());
    let fmt_byte: u8 = match base.texture.format {
        PixelFormat::Grey => 1,
        PixelFormat::Rgb => 2,
        PixelFormat::Rgba => 3,
        PixelFormat::Bgra => 4,
        PixelFormat::Dxt1 => 5,
        PixelFormat::Dxt1Rgb => 6,
        PixelFormat::Dxt3 => 7,
        PixelFormat::Dxt5 => 8,
    };
    let flags: u8 = (u8::from(is_lm))
        | (u8::from(is_envmap_alpha) << 1)
        | (match district {
            None => 0,
            Some(NarDistrict::Affluent) => 1,
            Some(NarDistrict::Poor) => 2,
            Some(NarDistrict::ToxicJekk) => 3,
        } << 2);
    h = fnv1a64_bytes(h, &[fmt_byte, flags]);
    if !is_lm && let Some(ovr_path) = override_path {
        h = fnv1a64_bytes(h, b"PR_OVR_PNG_V2_VFLIP");
        if let Ok(meta) = fs::metadata(ovr_path) {
            h = fnv1a64_bytes(h, &meta.len().to_le_bytes());
            if let Ok(mtime) = meta.modified()
                && let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH)
            {
                h = fnv1a64_bytes(h, &dur.as_secs().to_le_bytes());
                h = fnv1a64_bytes(h, &dur.subsec_nanos().to_le_bytes());
            }
        }
    }
    if let Some(raw0) = base.texture.layers.first().and_then(|l| l.first()) {
        h = fnv1a64_bytes(h, &(raw0.len() as u64).to_le_bytes());
        h = fnv1a64_bytes(h, raw0);
    }
    h
}

fn sanitize_cache_filename(cache_key: &str, source_hash: u64) -> String {
    let mut clean = String::with_capacity(cache_key.len() + 24);
    for b in cache_key.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            clean.push(b as char);
        } else {
            clean.push('_');
        }
    }
    format!("{clean}_{source_hash:016x}_v{UPSCALE_PIPELINE_VERSION}.pru")
}

fn read_disk_cache_entry(
    dir: &std::path::Path,
    cache_key: &str,
    source_hash: u64,
) -> Option<(u32, u32, Vec<u8>)> {
    let path = dir.join(sanitize_cache_filename(cache_key, source_hash));
    let bytes = fs::read(&path).ok()?;
    if bytes.len() < DISK_CACHE_HEADER_BYTES || &bytes[0..4] != DISK_CACHE_MAGIC {
        return None;
    }
    let ver = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    if ver != UPSCALE_PIPELINE_VERSION {
        return None;
    }
    let width = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let height = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let stored_hash = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    if stored_hash != source_hash || width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if bytes.len() != DISK_CACHE_HEADER_BYTES + expected {
        return None;
    }
    Some((width, height, bytes[DISK_CACHE_HEADER_BYTES..].to_vec()))
}

fn write_disk_cache_batch_async(dir: PathBuf, entries: Vec<(String, u64, Arc<CachedUpgrade>)>) {
    if entries.is_empty() {
        return;
    }
    let handle = std::thread::spawn(move || {
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let pid = std::process::id();
        for (idx, (cache_key, source_hash, entry)) in entries.into_iter().enumerate() {
            let Some(level0) = entry.mips.first() else {
                continue;
            };
            let final_name = sanitize_cache_filename(&cache_key, source_hash);
            let final_path = dir.join(&final_name);
            if final_path.is_file() {
                continue;
            }
            let tmp_path = dir.join(format!("{final_name}.tmp.{pid}.{idx}"));
            let mut buf = Vec::with_capacity(DISK_CACHE_HEADER_BYTES + level0.len());
            buf.extend_from_slice(DISK_CACHE_MAGIC);
            buf.extend_from_slice(&UPSCALE_PIPELINE_VERSION.to_le_bytes());
            buf.extend_from_slice(&entry.width.to_le_bytes());
            buf.extend_from_slice(&entry.height.to_le_bytes());
            buf.extend_from_slice(&source_hash.to_le_bytes());
            buf.extend_from_slice(level0);
            if fs::write(&tmp_path, &buf).is_ok() {
                if fs::rename(&tmp_path, &final_path).is_err() {
                    let _ = fs::remove_file(&tmp_path);
                }
            } else {
                let _ = fs::remove_file(&tmp_path);
            }
        }
    });
    let handles = DISK_WRITER_HANDLES.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut list) = handles.lock() {
        // Prune already-finished writers to keep the vec tiny across long play sessions.
        list.retain(|h| !h.is_finished());
        list.push(handle);
    }
}

/// Joins any pending background upscale disk-cache writer threads cleanly (called right before
/// headless process exit so cold runs finish populating `upscale_cache_v3` without adding
/// latency to scene load or rendering).
pub fn flush_disk_cache_writes() {
    let Some(handles) = DISK_WRITER_HANDLES.get() else {
        return;
    };
    let taken: Vec<_> = match handles.lock() {
        Ok(mut list) => std::mem::take(&mut *list),
        Err(_) => return,
    };
    for h in taken {
        let _ = h.join();
    }
}

fn global_ram_get(cache_key: &str, source_hash: u64) -> Option<Arc<CachedUpgrade>> {
    let cache = GLOBAL_RAM_CACHE.get_or_init(|| Mutex::new(GlobalRamCache::default()));
    let guard = cache.lock().ok()?;
    guard.entries.get(&(cache_key.to_string(), source_hash)).cloned()
}

fn global_ram_insert(cache_key: String, source_hash: u64, entry: Arc<CachedUpgrade>) {
    let cache = GLOBAL_RAM_CACHE.get_or_init(|| Mutex::new(GlobalRamCache::default()));
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    if guard.total_bytes.saturating_add(entry.bytes) > GLOBAL_RAM_CACHE_BUDGET_BYTES {
        guard.entries.clear();
        guard.total_bytes = 0;
    }
    let key = (cache_key, source_hash);
    if !guard.entries.contains_key(&key) {
        guard.total_bytes = guard.total_bytes.saturating_add(entry.bytes);
        guard.entries.insert(key, entry);
    }
}

fn materialize_loaded_texture(
    base: &LoadedTexture,
    cached: &CachedUpgrade,
    scoped_override_stem: Option<&str>,
) -> LoadedTexture {
    // Scoped overrides (e.g. `ebob__leh_scre01`) MUST carry a distinct `LoadedTexture::name`
    // because `Gpu::textures` & `Gpu::material_groups` cache GPU views by texture name —
    // otherwise `003ebob` and `003ebop` would collide under `"leh_scre01"`!
    let name = match scoped_override_stem {
        Some(stem) if stem.contains("__") => format!("__pr_ovr_{stem}"),
        _ => base.name.clone(),
    };
    LoadedTexture {
        name,
        has_alpha: base.has_alpha,
        alpha_mean: base.alpha_mean,
        texture: Texture {
            width: cached.width,
            height: cached.height,
            format: PixelFormat::Rgba,
            layers: vec![cached.mips.clone()],
            cube: false,
            txi: base.texture.txi.clone(),
            alpha_test: base.texture.alpha_test,
        },
        txi: base.txi.clone(),
    }
}

fn build_upgraded_cached(
    base: &LoadedTexture,
    district: Option<NarDistrict>,
    is_lm: bool,
    cache_key: &str,
    source_hash: u64,
    override_path: Option<&std::path::Path>,
    disk_dir: Option<&std::path::Path>,
) -> Option<(Arc<CachedUpgrade>, bool)> {
    // 1. Cross-module process-wide RAM cache hit (~0ms)
    if let Some(hit) = global_ram_get(cache_key, source_hash) {
        return Some((hit, false));
    }

    // 2. Fast raw NVMe disk cache hit (~0.3ms/tex in parallel)
    if let Some(dir) = disk_dir
        && let Some((w, h, level0)) = read_disk_cache_entry(dir, cache_key, source_hash)
    {
        let mips = build_rgba_mip_chain(w, h, level0);
        let bytes: usize = mips.iter().map(Vec::len).sum();
        let entry = Arc::new(CachedUpgrade {
            width: w,
            height: h,
            mips,
            bytes,
        });
        global_ram_insert(cache_key.to_string(), source_hash, Arc::clone(&entry));
        return Some((entry, false));
    }

    // 3. Cache miss: check clean-room high-res PNG override (`pack/textures/overrides/<stem>.png`)
    //    first for diffuse textures (skips 2× runtime upscaler while preserving base TXI & alpha_test),
    //    otherwise decode mip 0 & run true 2× super-resolution + mip chain generation.
    let (nw, nh, upgraded0) = if !is_lm
        && let Some(ovr_path) = override_path
        && let Some(decoded) = decode_override_png(ovr_path)
    {
        decoded
    } else {
        let w = base.texture.width;
        let h = base.texture.height;
        let level0 = base.texture.rgba(0, 0).ok()?;
        if is_lm {
            upscale_lightmap_rgba(w, h, &level0, district)
        } else {
            upscale_diffuse_rgba(w, h, &level0, district, is_envmap_alpha_texture(base))
        }
    };
    let mips = build_rgba_mip_chain(nw, nh, upgraded0);
    let bytes: usize = mips.iter().map(Vec::len).sum();
    let entry = Arc::new(CachedUpgrade {
        width: nw,
        height: nh,
        mips,
        bytes,
    });
    global_ram_insert(cache_key.to_string(), source_hash, Arc::clone(&entry));
    Some((entry, true))
}

fn build_upgraded_texture_single(
    base: &LoadedTexture,
    district: Option<NarDistrict>,
    is_lm: bool,
    cache_key: &str,
) -> Option<LoadedTexture> {
    let is_envmap_alpha = !is_lm && is_envmap_alpha_texture(base);
    let ovr = (!is_lm).then(|| resolve_pack_texture_override("", "", &base.name)).flatten();
    let ovr_stem = ovr.map(|(s, _)| s);
    let ovr_path = ovr.map(|(_, p)| p);
    let source_hash = compute_source_hash(base, is_lm, is_envmap_alpha, district, ovr_path);
    let disk_dir = disk_cache_dir();
    let (entry, was_miss) = build_upgraded_cached(
        base,
        district,
        is_lm,
        cache_key,
        source_hash,
        ovr_path,
        disk_dir.as_deref(),
    )?;
    if was_miss && let Some(dir) = disk_dir {
        write_disk_cache_batch_async(dir, vec![(cache_key.to_string(), source_hash, Arc::clone(&entry))]);
    }
    Some(materialize_loaded_texture(base, &entry, ovr_stem))
}

/// Returns the cached runtime-upgraded (2× super-resolved when `<= 512px`) diffuse texture for
/// `base` with optional Nar Shaddaa district color grading, or `base` unchanged when bypassed.
pub fn upgrade_diffuse_for_district(
    res: &mut Resources,
    base: Rc<LoadedTexture>,
    district: Option<NarDistrict>,
) -> Rc<LoadedTexture> {
    if should_skip_texture(&base) {
        return base;
    }
    let tag = district_cache_tag(district);
    let cache_key = format!("__pr_up_diff_{tag}_{}", base.name.to_ascii_lowercase());
    let base_clone = base.clone();
    res.custom_texture(&cache_key, |_| {
        build_upgraded_texture_single(&base_clone, district, false, &cache_key)
    })
    .unwrap_or(base)
}

/// Returns the cached runtime-upgraded (smooth 2× when `<= 256px`) lightmap texture for `base`
/// with optional Nar Shaddaa district color grading, or `base` unchanged when bypassed.
pub fn upgrade_lightmap_for_district(
    res: &mut Resources,
    base: Rc<LoadedTexture>,
    district: Option<NarDistrict>,
) -> Rc<LoadedTexture> {
    if should_skip_texture(&base) {
        return base;
    }
    let tag = district_cache_tag(district);
    let cache_key = format!("__pr_up_lm_{tag}_{}", base.name.to_ascii_lowercase());
    let base_clone = base.clone();
    res.custom_texture(&cache_key, |_| {
        build_upgraded_texture_single(&base_clone, district, true, &cache_key)
    })
    .unwrap_or(base)
}

/// Returns the cached runtime-upgraded diffuse texture for `base`, or `base` unchanged when
/// upgrading is bypassed (cube/flipbook/custom/tiny textures).
pub fn upgrade_diffuse(res: &mut Resources, base: Rc<LoadedTexture>) -> Rc<LoadedTexture> {
    upgrade_diffuse_for_district(res, base, None)
}

/// Returns the cached runtime-upgraded diffuse texture for a room-scoped surface (such as
/// dynamic walkmesh grass in `Scene::add_grass`), resolving `<room>__<tex>.png` overrides in
/// `pack/textures/overrides/` cleanly while respecting `PR_VANILLA_LIGHTING=1`, R4 exclusions,
/// and cross-module RAM/disk caches.
pub fn upgrade_room_diffuse(
    res: &mut Resources,
    base: Rc<LoadedTexture>,
    room_model: &str,
    node_name: &str,
    module: &str,
) -> Rc<LoadedTexture> {
    if vanilla_lighting_override_disabled() || should_skip_texture(&base) {
        return base;
    }
    let low = module.trim().to_ascii_lowercase();
    if low.is_empty() || low == "154har" || is_r4_excluded_module(&low) {
        return base;
    }
    let ctx = UpgradeContext::for_module(&low);
    let tag = district_cache_tag(ctx.district);
    let ovr = resolve_pack_texture_override(room_model, node_name, &base.name);
    let ovr_stem = ovr.map(|(s, _)| s);
    let ovr_path = ovr.map(|(_, p)| p);
    let cache_key = match ovr_stem {
        Some(stem) if stem.contains("__") => format!("__pr_up_diff_{tag}_ovr_{stem}"),
        _ => format!("__pr_up_diff_{tag}_{}", base.name.to_ascii_lowercase()),
    };
    let base_clone = base.clone();
    let district = ctx.district;
    res.custom_texture(&cache_key, |_| {
        let is_envmap_alpha = is_envmap_alpha_texture(&base_clone);
        let source_hash = compute_source_hash(&base_clone, false, is_envmap_alpha, district, ovr_path);
        let disk_dir = disk_cache_dir();
        let (entry, was_miss) = build_upgraded_cached(
            &base_clone,
            district,
            false,
            &cache_key,
            source_hash,
            ovr_path,
            disk_dir.as_deref(),
        )?;
        if was_miss && let Some(dir) = disk_dir {
            write_disk_cache_batch_async(dir, vec![(cache_key.clone(), source_hash, Arc::clone(&entry))]);
        }
        Some(materialize_loaded_texture(&base_clone, &entry, ovr_stem))
    })
    .unwrap_or(base)
}

/// Returns the cached runtime-upgraded lightmap texture for `base`, or `base` unchanged when
/// upgrading is bypassed.
pub fn upgrade_lightmap(res: &mut Resources, base: Rc<LoadedTexture>) -> Rc<LoadedTexture> {
    upgrade_lightmap_for_district(res, base, None)
}

/// Batch-upgrades all eligible non-character diffuse and lightmap textures across `scene.items`
/// using true 2× super-resolution (backed by cross-module RAM + atomic disk cache) in parallel
/// via work-stealing `std::thread::scope`, deduplicating unique `(cache_key)` work units and
/// caching upgraded textures inside `res`.
pub fn upgrade_scene_textures(scene: &mut Scene, res: &mut Resources, module: &str) {
    if vanilla_lighting_override_disabled() {
        return;
    }
    let low = module.trim().to_ascii_lowercase();
    if low.is_empty() || low == "154har" || is_r4_excluded_module(&low) {
        return;
    }

    let ctx = UpgradeContext::for_module(&low);
    let tag = district_cache_tag(ctx.district);

    // Phase 1: collect eligible item slots and deduplicate unique uncached texture jobs.
    let mut item_targets: Vec<(usize, bool, String)> = Vec::new();
    let mut cached_hits: HashMap<String, Rc<LoadedTexture>> = HashMap::new();
    let mut pending_seen: HashSet<String> = HashSet::new();
    let mut pending_jobs: Vec<(
        String,
        Rc<LoadedTexture>,
        bool,
        u64,
        Option<&'static str>,
        Option<&'static std::path::Path>,
    )> = Vec::new();

    for (idx, item) in scene.items.iter().enumerate() {
        let Some(inst) = scene.instances.get(item.instance) else {
            continue;
        };
        if !should_upgrade_material(&low, &inst.placed) {
            continue;
        }
        for (is_lm, tex_opt) in [
            (false, item.material.diffuse_texture.as_ref()),
            (true, item.material.lightmap.as_ref()),
        ] {
            let Some(tex) = tex_opt else { continue };
            if should_skip_texture(tex) {
                continue;
            }
            let ovr = (!is_lm)
                .then(|| {
                    resolve_telos_surface_texture_override(&low, &inst.placed.model, &item.name, &tex.name)
                        .or_else(|| resolve_pack_texture_override(&inst.placed.model, &item.name, &tex.name))
                })
                .flatten();
            let ovr_stem = ovr.map(|(s, _)| s);
            let ovr_path = ovr.map(|(_, p)| p);
            let prefix = if is_lm { "lm" } else { "diff" };
            let cache_key = match ovr_stem {
                Some(stem) if stem.contains("__") => format!("__pr_up_{prefix}_{tag}_ovr_{stem}"),
                _ => format!("__pr_up_{prefix}_{tag}_{}", tex.name.to_ascii_lowercase()),
            };
            item_targets.push((idx, is_lm, cache_key.clone()));
            if cached_hits.contains_key(&cache_key) {
                continue;
            }
            if let Some(cached) = res.cached_texture(&cache_key) {
                cached_hits.insert(cache_key, cached);
            } else if pending_seen.insert(cache_key.clone()) {
                let is_envmap_alpha = !is_lm && is_envmap_alpha_texture(tex);
                let hash = compute_source_hash(tex, is_lm, is_envmap_alpha, ctx.district, ovr_path);
                pending_jobs.push((cache_key, tex.clone(), is_lm, hash, ovr_stem, ovr_path));
            }
        }
    }

    // Phase 2: schedule largest textures first with dynamic work-stealing across CPU cores so
    // a single 512x512 texture never stalls a worker while other cores sit idle.
    if !pending_jobs.is_empty() {
        pending_jobs.sort_by(|a, b| {
            let pa = (a.1.texture.width as u64) * (a.1.texture.height as u64);
            let pb = (b.1.texture.width as u64) * (b.1.texture.height as u64);
            pb.cmp(&pa)
        });
        let job_refs: Vec<(
            &str,
            &LoadedTexture,
            bool,
            u64,
            Option<&'static str>,
            Option<&'static std::path::Path>,
        )> = pending_jobs
            .iter()
            .map(|(k, rc, is_lm, h, stem, path)| (k.as_str(), rc.as_ref(), *is_lm, *h, *stem, *path))
            .collect();
        let workers = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2)
            .clamp(2, 8)
            .min(job_refs.len())
            .max(1);
        let next_idx = AtomicUsize::new(0);
        let district = ctx.district;
        let disk_dir = disk_cache_dir();
        let disk_dir_ref = disk_dir.as_deref();
        let mut results: Vec<(String, LoadedTexture, Option<(String, u64, Arc<CachedUpgrade>)>)> =
            Vec::with_capacity(job_refs.len());

        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let next_idx = &next_idx;
                    let job_refs = &job_refs;
                    s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let i = next_idx.fetch_add(1, Ordering::Relaxed);
                            if i >= job_refs.len() {
                                break;
                            }
                            let (key, base, is_lm, hash, ovr_stem, ovr_path) = job_refs[i];
                            if let Some((entry, was_miss)) = build_upgraded_cached(
                                base,
                                district,
                                is_lm,
                                key,
                                hash,
                                ovr_path,
                                disk_dir_ref,
                            ) {
                                let tex = materialize_loaded_texture(base, &entry, ovr_stem);
                                let to_write = if was_miss && disk_dir_ref.is_some() {
                                    Some((key.to_string(), hash, entry))
                                } else {
                                    None
                                };
                                local.push((key.to_string(), tex, to_write));
                            }
                        }
                        local
                    })
                })
                .collect();
            for h in handles {
                if let Ok(part) = h.join() {
                    results.extend(part);
                }
            }
        });

        let mut disk_writes = Vec::new();
        for (key, tex, to_write) in results {
            let rc = res.insert_custom_texture(&key, tex);
            cached_hits.insert(key, rc);
            if let Some(w) = to_write {
                disk_writes.push(w);
            }
        }
        if !disk_writes.is_empty()
            && let Some(dir) = disk_dir
        {
            write_disk_cache_batch_async(dir, disk_writes);
        }
    }

    // Phase 3: apply upgraded `Rc<LoadedTexture>` handles to scene draw items.
    for (idx, is_lm, key) in item_targets {
        if let Some(upgraded) = cached_hits.get(&key)
            && let Some(item) = scene.items.get_mut(idx)
        {
            if is_lm {
                item.material.lightmap = Some(upgraded.clone());
            } else {
                item.material.diffuse_texture = Some(upgraded.clone());
            }
        }
    }
}

/// Optional clean-room armor/uniform/gear PNG overrides under `<pack_dir>/textures/armor_overrides/`.
/// Separate from `pack/textures/overrides/` so `env_overhaul_gate` & environment-only isolation
/// remain 100% untouched.
fn pack_armor_overrides() -> &'static HashMap<String, PathBuf> {
    static OVERRIDES: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    OVERRIDES.get_or_init(|| {
        let mut map = HashMap::new();
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return map;
        };
        let dir = pack_dir.join("textures").join("armor_overrides");
        let Ok(entries) = fs::read_dir(dir) else {
            return map;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                let key = stem.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    map.insert(key, path);
                }
            }
        }
        map
    })
}

/// Resolves an armor/uniform/gear override PNG from `map` in strict priority order:
/// 1. `{head}__{tex}` (e.g. `n_dolgrenh__n_tsfcmdr01`)
/// 2. `{template}__{tex}`
/// 3. `{model}__{tex}`
/// 4. `{tex}` (global armor/gear fallback)
fn resolve_armor_override_in_map<'a>(
    map: &'a HashMap<String, PathBuf>,
    head_name: &str,
    template_name: &str,
    model_name: &str,
    tex_name: &str,
) -> Option<(&'a str, &'a std::path::Path)> {
    if map.is_empty() {
        return None;
    }
    let tex_low = tex_name.trim().to_ascii_lowercase();
    if tex_low.is_empty() {
        return None;
    }
    for scope in [head_name, template_name, model_name] {
        let scope_low = scope.trim().to_ascii_lowercase();
        if !scope_low.is_empty() {
            let k = format!("{scope_low}__{tex_low}");
            if let Some((stem, p)) = map.get_key_value(&k) {
                return Some((stem.as_str(), p.as_path()));
            }
        }
    }
    map.get_key_value(&tex_low)
        .map(|(stem, p)| (stem.as_str(), p.as_path()))
}

fn resolve_pack_armor_override(
    head_name: &str,
    template_name: &str,
    model_name: &str,
    tex_name: &str,
) -> Option<(&'static str, &'static std::path::Path)> {
    resolve_armor_override_in_map(
        pack_armor_overrides(),
        head_name,
        template_name,
        model_name,
        tex_name,
    )
}

/// Material classification for galaxy-wide armor, uniform, robe, helmet, droid, and weapon
/// enhancement (`upgrade_armor_and_gear_textures`). Face, hair, bare-skin, alien-skin, bump-map,
/// and glowing lightsaber blade textures are strictly excluded (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorMaterialClass {
    /// Plated medium/heavy armors, droid chassis, Mandalorian/Sith/Republic/Onderon soldiers.
    MetallicArmor,
    /// Tunics, Jedi/Sith robes, TSF/Republic/Czerka uniforms, companion cloth & leather outfits.
    WovenClothRobe,
    /// Armored NPC helmets & equippable `I_*` masks/visors/goggles (with per-pixel skin guard).
    HelmetArmor,
    /// Blaster pistols/rifles, vibroblades, lightsaber hilts, stun batons, grenades, gauntlets.
    WeaponGear,
}

impl ArmorMaterialClass {
    #[inline]
    fn cache_tag(self) -> &'static str {
        match self {
            Self::MetallicArmor => "met",
            Self::WovenClothRobe => "clt",
            Self::HelmetArmor => "hlm",
            Self::WeaponGear => "wpn",
        }
    }

    #[inline]
    fn hash_byte(self) -> u8 {
        match self {
            Self::MetallicArmor => 1,
            Self::WovenClothRobe => 2,
            Self::HelmetArmor => 3,
            Self::WeaponGear => 4,
        }
    }
}

/// Classifies a creature/item diffuse texture into an `ArmorMaterialClass`, returning `None` for
/// EVERY face, hair, eye, bare-skin, fur, alien-skin, bump-map, and additive lightsaber blade
/// texture (deny-first + strict allowlist derived from full retail `swpc_tex_tpa.erf` audit).
pub fn classify_armor_gear_texture(
    tex_name: &str,
    txi: &tsl_formats::txi::Txi,
) -> Option<ArmorMaterialClass> {
    let low = tex_name.trim().to_ascii_lowercase();
    if low.is_empty() || low.starts_with("__pr_") {
        return None;
    }
    if txi.flag("isbumpmap") == Some(true)
        || txi.blending() == tsl_formats::txi::Blending::Additive
    {
        return None;
    }
    // Bump/normal map suffix guard (`n_sithsoldier_b`, `p_gtb`, `c_condrd*b`, etc.).
    if low.ends_with("_b")
        || matches!(
            low.as_str(),
            "p_gt"
                | "p_gtb"
                | "c_condrdbossb"
                | "c_condrdlb"
                | "c_condrdmb"
                | "c_mk1_drdb"
                | "c_mk2_drdb"
                | "c_senball01b"
                | "c_tankdroidb"
        )
        || ((low.starts_with("c_drdmouse") || low.starts_with("c_drdmover")) && low.ends_with('b'))
    {
        return None;
    }

    // 1. EXACT armored helmet / equippable visor-mask allowlist (evaluated before generic `*_h`
    //    face-head denials so armored helmets match cleanly while face heads never can).
    if matches!(
        low.as_str(),
        "n_tsfoffh"
            | "n_tsfoff_fh"
            | "n_tsfcmdrh"
            | "n_repsoldh"
            | "n_repsolbh01"
            | "n_repsold_fh01"
            | "n_ondsoldmh1"
            | "n_sithassnh01"
            | "n_darthnihh"
            | "i_auralamp"
            | "i_auralamptelti"
            | "i_bpercvisor"
            | "i_breathmsk"
            | "i_bthnsvisor"
            | "i_eareyeprotn"
            | "i_infragoggle"
            | "i_motiongog"
            | "i_neuralband"
            | "i_neuralband2"
            | "i_ocuenhance"
            | "i_sithmask"
            | "i_sithmask2"
            | "i_tetas_head2"
            | "i_tetas_headband"
            | "i_vacuummsk"
            | "i_verphbnd"
    ) || low.starts_with("i_mask")
        || low.starts_with("i_helm")
    {
        return Some(ArmorMaterialClass::HelmetArmor);
    }

    // 2. Strict face, hair, eye, bare-skin, dancer, fur, alien-skin, and additive-blade exclusion.
    const EXCLUDE_PREFIXES: &[&str] = &[
        "pmh", "pfh",
        "pmba", "pfba", "pfbl",
        "p_atrish", "p_attnh", "p_attonh", "p_bao_durh", "p_bastilah", "p_candh",
        "p_carthh", "p_discipleh", "p_handmaidenh", "p_kreiah", "p_kreiaevilh",
        "p_mirah", "p_visash",
        "p_bao_dura", "p_hanharr", "p_trndoshan",
        "comm_", "n_repcaph", "n_darkjh", "n_dkj", "n_darthmalakh", "n_coltobinh",
        "c_hsecoffh",
        "n_bith", "n_chodo", "n_devaronian", "n_duros", "n_gand", "n_gran",
        "n_rakata", "n_rodian", "n_selkath", "n_sullustan", "n_trndshn",
        "n_twilek", "twilek_", "n_walrusman", "n_weeq", "n_wookie", "n_yoda",
        "n_forcezom",
        "w_lsabre", "w_crhide", "w_notready",
        "i_corpse", "i_panel", "i_rubble", "i_spot", "i_notready",
    ];
    if EXCLUDE_PREFIXES.iter().any(|p| low.starts_with(p))
        || low.contains("_hd")
        || low.ends_with("_h")
        || low.ends_with("_h2")
        || low.ends_with("h01")
        || low.ends_with("h02")
        || (low.starts_with("n_jedmast") && low.ends_with('h'))
        || matches!(
            low.as_str(),
            "n_dolgrenh"
                | "n_repoffh"
                | "n_sithoff_h"
                | "n_sithoff_f_h"
                | "n_sithappren01_h"
                | "n_sithappren02_h"
                | "n_darthband01_h"
                | "n_siona"
                | "n_sionh"
                | "n_trayah"
                | "n_taliah"
                | "n_scrtyoff_h"
                | "n_genvakluh"
                | "n_janalorsoh"
                | "n_vrookh"
                | "n_mastkavarh"
                | "n_zezkaiellh"
                | "w_dirt"
                | "w_minef"
        )
    {
        return None;
    }

    // 3. WeaponGear (`w_*` hilts/barrels/blades/grenades + equippable `i_*` gauntlets/gear).
    if low.starts_with("w_")
        || low.starts_with("i_forearm")
        || low.starts_with("i_gauntlet")
        || low.starts_with("i_belt_")
        || low.starts_with("i_bith_")
        || matches!(low.as_str(), "i_datapad" | "i_glowrod")
    {
        return Some(ArmorMaterialClass::WeaponGear);
    }

    // 4. MetallicArmor (plated player armors, droids, Sith Troopers & Mandalorian beskar armor).
    const METALLIC_PREFIXES: &[&str] = &[
        "pmbe", "pmbf", "pmbg", "pmbh",
        "pfbe", "pfbf", "pfbg", "pfbh",
        "p_hk47", "p_t3m3", "p_t3m4", "p_baodur_arm", "p_watersuit",
        "n_mandalorian", "n_sithsoldier", "n_sithcom0",
        "c_hk50", "c_hk51", "c_turret", "n_astro",
    ];
    if METALLIC_PREFIXES.iter().any(|p| low.starts_with(p))
        || ((low.starts_with("c_drd") || low.starts_with("c_condrd")) && !low.ends_with('b'))
        || matches!(
            low.as_str(),
            "p_mandb"
                | "n_sithassn01"
                | "n_sithappren01"
                | "n_darthmalak01"
                | "n_darthrevan01"
                | "n_darthband"
                | "n_darthband01"
                | "n_spaceman_low"
                | "c_protocol_low"
                | "n_czerka_droid"
        )
    {
        return Some(ArmorMaterialClass::MetallicArmor);
    }

    // 5. WovenClothRobe (player tunics/suits/robes, companion outfits, TSF/Republic/Onderon/Czerka
    //    cloth & leather uniforms, Jedi/Sith robes).
    const CLOTH_PREFIXES: &[&str] = &[
        "pmbb", "pmbc", "pmbd", "pmbi", "pmbj", "pmbk", "pmbm",
        "pfbb", "pfbc", "pfbd", "pfbi", "pfbj", "pfbk", "pfbm", "pfbn",
        "p_attonba", "p_handmaidena", "p_handmaidenb", "p_handmaidbad",
        "p_visasba", "p_visasbb", "p_visasbc", "p_miraa",
        "p_bastilabb", "p_bastillabb", "p_carthbb",
        "n_repoff_low_", "n_ondcomm", "n_ondcomf",
        "n_jedf", "n_jedicoun", "n_jedimem",
        "n_darkjedif", "n_darkjedim", "n_darkjlow", "n_darkjmid",
        "n_sithcomf", "n_sithcomm", "n_sithoff_low_",
        "n_smuggler", "n_swoopgang", "n_tusken",
    ];
    if CLOTH_PREFIXES.iter().any(|p| low.starts_with(p))
        || matches!(
            low.as_str(),
            "p_kreiaa"
                | "p_kreiaevila"
                | "p_discipleb"
                | "p_atrisba"
                | "p_female_scout"
                | "n_tsfoff01"
                | "n_tsfoff_f01"
                | "n_tsfcmdr01"
                | "n_tsfcmdr_f01"
                | "n_repsold01"
                | "n_repsold_f01"
                | "n_ondsoldm1"
                | "n_repoff01"
                | "n_repoff_f01"
                | "n_repofff01"
                | "n_r_off_f01"
                | "n_czerkaoff01"
                | "n_czerkaoffc01"
                | "n_ond_off"
                | "n_jedimalek01"
                | "n_jedirobem"
                | "n_darthniha"
                | "n_trayaa"
                | "n_taliaa"
                | "n_handsis"
                | "n_admrlsaulkar01"
                | "n_calonord01"
                | "n_dodonna01"
                | "n_miner01"
                | "n_medoff01"
                | "n_dantnsalvager"
        )
    {
        return Some(ArmorMaterialClass::WovenClothRobe);
    }

    None
}

#[inline]
fn fast_tex_hash2(x: u32, y: u32) -> f32 {
    let mut n = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    let h = n ^ (n >> 16);
    // Maps deterministically to [-1.0, +1.0].
    (h & 0xffff) as f32 * (2.0 / 65535.0) - 1.0
}

#[inline]
fn helmet_skin_likelihood(r: f32, g: f32, b: f32) -> f32 {
    // Soft detector for warm exposed human skin inside open-face helmet textures (e.g. N_TSFOffH
    // chin/cheek islands): returns 1.0 on human skin tones, 0.0 on steel/ceramic/dark visors.
    let lum = 0.299 * r + 0.587 * g + 0.114 * b;
    if lum < 0.16 || lum > 0.86 || r <= g || g <= b {
        return 0.0;
    }
    let rg = r - g;
    let rb = r - b;
    if rb < 0.05 || rb > 0.48 || rg < 0.015 || rg > 0.26 {
        return 0.0;
    }
    ((rb - 0.05) / 0.10).clamp(0.0, 1.0) * (1.0 - ((rb - 0.34) / 0.14).clamp(0.0, 1.0))
}

/// Applies material-aware tactile micro-detail & anti-ringing local contrast onto an upscaled
/// armor, robe, uniform, helmet, or weapon RGBA buffer. Preserves exact alpha (including
/// `CM_Baremetal` reflectivity masks), keeps dark hues ratio-faithful via zero-preserving luma
/// S-curve, and enforces bloom-safe highlights (`<= 0.88` cloth / `<= 0.90` metal).
fn enhance_armor_material_rgba(
    w: usize,
    h: usize,
    rgba: &[u8],
    class: ArmorMaterialClass,
) -> Vec<u8> {
    let expected = w * h * 4;
    if w == 0 || h == 0 || rgba.len() < expected {
        return rgba.to_vec();
    }

    let mut lum = vec![0.0f32; w * h];
    for i in 0..(w * h) {
        let off = i * 4;
        lum[i] = (0.299 * rgba[off] as f32 + 0.587 * rgba[off + 1] as f32 + 0.114 * rgba[off + 2] as f32)
            * (1.0 / 255.0);
    }

    let mut out = vec![0u8; expected];
    let (sharp_base, contrast_k, max_cap) = match class {
        ArmorMaterialClass::MetallicArmor => (0.26f32, 1.07f32, 0.90f32),
        ArmorMaterialClass::WeaponGear => (0.30f32, 1.08f32, 0.90f32),
        ArmorMaterialClass::WovenClothRobe => (0.20f32, 1.06f32, 0.88f32),
        ArmorMaterialClass::HelmetArmor => (0.24f32, 1.05f32, 0.89f32),
    };

    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let p = y * w + x;
            let off = p * 4;

            let c_r = rgba[off] as f32 * (1.0 / 255.0);
            let c_g = rgba[off + 1] as f32 * (1.0 / 255.0);
            let c_b = rgba[off + 2] as f32 * (1.0 / 255.0);
            let c_a = rgba[off + 3];

            let lc = lum[p];
            let l_tl = lum[ym * w + xm];
            let l_t = lum[ym * w + x];
            let l_tr = lum[ym * w + xp];
            let l_l = lum[y * w + xm];
            let l_r = lum[y * w + xp];
            let l_bl = lum[yp * w + xm];
            let l_b = lum[yp * w + x];
            let l_br = lum[yp * w + xp];

            // 3x3 cross min/max for anti-ringing CAS clamp + neighborhood mean for seam AO.
            let n_min = l_t.min(l_b).min(l_l).min(l_r).min(lc);
            let n_max = l_t.max(l_b).max(l_l).max(l_r).max(lc);
            let n_avg = (l_t + l_b + l_l + l_r) * 0.25;
            let seam = (n_avg - lc).max(0.0);

            // Directional Sobel gradient for metallic bevel catch-lights.
            let gx = (l_tr + 2.0 * l_r + l_br) - (l_tl + 2.0 * l_l + l_bl);
            let gy = (l_bl + 2.0 * l_b + l_br) - (l_tl + 2.0 * l_t + l_tr);

            let skin_damp = if class == ArmorMaterialClass::HelmetArmor {
                1.0 - 0.85 * helmet_skin_likelihood(c_r, c_g, c_b)
            } else {
                1.0
            };

            // Anti-ringing adaptive CAS delta on luminance.
            let local_span = n_max - n_min;
            let cas_w = sharp_base * skin_damp * (1.0 - (local_span * 1.15).clamp(0.0, 0.72));
            let cas_l = (lc + (lc - n_avg) * (cas_w * 2.1)).clamp(n_min * 0.94, (n_max * 1.06).min(1.0));

            // Material-specific tactile micro-detail (strictly zero-mean / gentle, fading cleanly in shadow).
            let mid_fade = (lc * 3.5).clamp(0.0, 1.0) * (1.0 - ((lc - 0.78) * 3.2).clamp(0.0, 0.85));
            let xu = x as u32;
            let yu = y as u32;
            let detail_delta = match class {
                ArmorMaterialClass::MetallicArmor | ArmorMaterialClass::WeaponGear => {
                    // Anisotropic brushed durasteel/beskar streak + subtle bevel highlight + recessed seam AO.
                    let brush = fast_tex_hash2(xu >> 2, yu) * 0.62 + fast_tex_hash2(xu >> 1, yu) * 0.38;
                    let bevel = ((-gx - gy) * 0.125).clamp(-0.045, 0.045);
                    let ao_dip = -seam * 0.24;
                    (brush * 0.017 + bevel * 0.42) * mid_fade + ao_dip
                }
                ArmorMaterialClass::WovenClothRobe => {
                    // Diagonal woven twill/linen grain on cloth midtones; fine leather pebble grain on dark belts/boots.
                    let dark_leather = (1.0 - (lc - 0.18) * 4.5).clamp(0.0, 1.0);
                    let twill_phase = ((xu.wrapping_add(yu)) & 3) as i32;
                    let twill = match twill_phase {
                        0 => 0.55,
                        1 => 0.15,
                        2 => -0.55,
                        _ => -0.15,
                    };
                    let slub = fast_tex_hash2(xu >> 1, yu >> 1) * 0.45 + fast_tex_hash2(xu, yu) * 0.35;
                    let pebble = fast_tex_hash2(xu, yu) * 0.55 + fast_tex_hash2(xu >> 1, yu >> 1) * 0.45;
                    let cloth_tex = (twill * 0.58 + slub * 0.42) * (1.0 - dark_leather) + pebble * dark_leather;
                    let fold_ao = -seam * 0.18;
                    cloth_tex * 0.016 * mid_fade + fold_ao
                }
                ArmorMaterialClass::HelmetArmor => {
                    // Fine ceramic/metallic shell grain + bevel catch strictly suppressed over exposed skin!
                    let micro = fast_tex_hash2(xu >> 1, yu) * 0.60 + fast_tex_hash2(xu, yu) * 0.40;
                    let bevel = ((-gx - gy) * 0.125).clamp(-0.035, 0.035);
                    let ao_dip = -seam * 0.20 * skin_damp;
                    (micro * 0.013 + bevel * 0.35) * mid_fade * skin_damp + ao_dip
                }
            };

            // Zero-preserving S-curve luminance contrast (preserves exact RGB ratios down to black).
            let target_base = (cas_l + detail_delta).clamp(0.0, 1.0);
            let s_curve = target_base * target_base * (3.0 - 2.0 * target_base);
            let eff_contrast = 1.0 + (contrast_k - 1.0) * skin_damp;
            let target_l = (target_base + (s_curve - target_base) * ((eff_contrast - 1.0) * 1.45)).clamp(0.0, max_cap);

            let scale = if lc > 1e-4 {
                (target_l / lc).clamp(0.76, 1.24)
            } else {
                1.0
            };

            let r = (c_r * scale).clamp(0.0, max_cap);
            let g = (c_g * scale).clamp(0.0, max_cap);
            let b = (c_b * scale).clamp(0.0, max_cap);

            out[off] = (r * 255.0 + 0.5) as u8;
            out[off + 1] = (g * 255.0 + 0.5) as u8;
            out[off + 2] = (b * 255.0 + 0.5) as u8;
            out[off + 3] = c_a;
        }
    }
    out
}

/// Lightweight edge-preserving 3×3 bilateral DXT chroma de-block pass applied before 2×
/// Catmull-Rom super-resolution on armor/uniform/robe/weapon diffuse textures. Eliminates 2004
/// 4×4 DXT1/DXT5 green/purple chroma block banding on smooth cloth and armor gradients while
/// keeping faction emblems, piping, stitching, and seams razor-sharp and preserving exact alpha.
fn deblock_dxt_chroma_rgba(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let expected = w * h * 4;
    if w < 4 || h < 4 || rgba.len() < expected {
        return rgba.to_vec();
    }

    // Precompute Y, Cb = B - Y, Cr = R - Y in [0..1] / [-1..1] for fast inner-loop bilateral weights.
    let n = w * h;
    let mut y_buf = vec![0.0f32; n];
    let mut cb_buf = vec![0.0f32; n];
    let mut cr_buf = vec![0.0f32; n];
    for i in 0..n {
        let off = i * 4;
        let r = rgba[off] as f32 * (1.0 / 255.0);
        let g = rgba[off + 1] as f32 * (1.0 / 255.0);
        let b = rgba[off + 2] as f32 * (1.0 / 255.0);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        y_buf[i] = y;
        cb_buf[i] = b - y;
        cr_buf[i] = r - y;
    }

    // Bilateral range tolerances: strict on luminance (keeps seams/logos crisp!), generous on
    // subtle DXT1 chroma quantization jumps across flat cloth/metal gradients.
    const INV_2SY2: f32 = 1.0 / (2.0 * 0.048 * 0.048);
    const INV_2SC2: f32 = 1.0 / (2.0 * 0.095 * 0.095);
    const INV_2SY_FLAT2: f32 = 1.0 / (2.0 * 0.028 * 0.028);

    let mut out = vec![0u8; expected];
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        let on_dxt_y = (y & 3) == 0 || (y & 3) == 3;
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let on_dxt_x = (x & 3) == 0 || (x & 3) == 3;
            let p = y * w + x;
            let off = p * 4;

            let yc = y_buf[p];
            let cbc = cb_buf[p];
            let crc = cr_buf[p];

            // Detect strong local luminance edge (emblem/piping/stitching) to keep edges razor-sharp.
            let grad = (y_buf[y * w + xp] - y_buf[y * w + xm]).abs()
                + (y_buf[yp * w + x] - y_buf[ym * w + x]).abs();
            if grad > 0.24 {
                out[off..off + 4].copy_from_slice(&rgba[off..off + 4]);
                continue;
            }

            let border_boost = if on_dxt_x || on_dxt_y { 1.40f32 } else { 1.0f32 };
            let mut sum_cb = cbc;
            let mut sum_cr = crc;
            let mut w_c = 1.0f32;
            let mut sum_y = yc;
            let mut w_y = 1.0f32;

            for &(ny, nx, sw) in &[
                (ym, xm, 0.45f32),
                (ym, x, 0.80f32),
                (ym, xp, 0.45f32),
                (y, xm, 0.80f32),
                (y, xp, 0.80f32),
                (yp, xm, 0.45f32),
                (yp, x, 0.80f32),
                (yp, xp, 0.45f32),
            ] {
                let np = ny * w + nx;
                let dy = y_buf[np] - yc;
                let dcb = cb_buf[np] - cbc;
                let dcr = cr_buf[np] - crc;
                let dy2 = dy * dy;
                let dc2 = dcb * dcb + dcr * dcr;
                if dy2 > 0.015 {
                    continue;
                }
                let wt = sw * border_boost * (-(dy2 * INV_2SY2 + dc2 * INV_2SC2)).exp();
                sum_cb += cb_buf[np] * wt;
                sum_cr += cr_buf[np] * wt;
                w_c += wt;

                // Whisper-gentle luma smoothing ONLY across flat DXT 4x4 block seams (<= 0.035 step).
                if (on_dxt_x || on_dxt_y) && dy2 < 0.0012 {
                    let wy = sw * 0.30 * (-(dy2 * INV_2SY_FLAT2)).exp();
                    sum_y += y_buf[np] * wy;
                    w_y += wy;
                }
            }

            let y_out = sum_y / w_y;
            let cb_out = sum_cb / w_c;
            let cr_out = sum_cr / w_c;
            let r = (y_out + cr_out).clamp(0.0, 1.0);
            let b = (y_out + cb_out).clamp(0.0, 1.0);
            let g = ((y_out - 0.299 * r - 0.114 * b) * (1.0 / 0.587)).clamp(0.0, 1.0);

            out[off] = (r * 255.0 + 0.5) as u8;
            out[off + 1] = (g * 255.0 + 0.5) as u8;
            out[off + 2] = (b * 255.0 + 0.5) as u8;
            out[off + 3] = rgba[off + 3];
        }
    }
    out
}

/// True 2× super-resolution (for `<= 512px`, capped at `1024px`) + edge-preserving DXT chroma
/// de-blocking + material-aware tactile detail for an armor, robe, uniform, helmet, droid, or
/// weapon diffuse texture.
pub fn upscale_armor_gear_rgba(
    w: u32,
    h: u32,
    rgba: &[u8],
    class: ArmorMaterialClass,
    is_envmap_alpha: bool,
) -> (u32, u32, Vec<u8>) {
    let wu = w as usize;
    let hu = h as usize;
    if wu < 4 || hu < 4 || rgba.len() < wu * hu * 4 {
        return (w, h, enhance_armor_material_rgba(wu, hu, rgba, class));
    }
    let deblocked = deblock_dxt_chroma_rgba(wu, hu, rgba);
    if w <= 512 && h <= 512 {
        let bled = if is_envmap_alpha {
            None
        } else {
            bleed_cutout_rgb(wu, hu, &deblocked)
        };
        let src_slice = bled.as_deref().unwrap_or(&deblocked);
        let nw = wu * 2;
        let nh = hu * 2;
        let up = upscale_2x_catmull_rom(wu, hu, src_slice, 10, true);
        let enhanced = enhance_armor_material_rgba(nw, nh, &up, class);
        (nw as u32, nh as u32, enhanced)
    } else {
        (w, h, enhance_armor_material_rgba(wu, hu, &deblocked, class))
    }
}

fn compute_armor_source_hash(
    base: &LoadedTexture,
    class: ArmorMaterialClass,
    is_envmap_alpha: bool,
    override_path: Option<&std::path::Path>,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = fnv1a64_bytes(h, b"PR_ARMOR_UP_V2");
    h = fnv1a64_bytes(h, &UPSCALE_PIPELINE_VERSION.to_le_bytes());
    h = fnv1a64_bytes(h, &base.texture.width.to_le_bytes());
    h = fnv1a64_bytes(h, &base.texture.height.to_le_bytes());
    h = fnv1a64_bytes(h, &[class.hash_byte(), u8::from(is_envmap_alpha)]);
    if let Some(ovr_path) = override_path {
        h = fnv1a64_bytes(h, b"PR_ARM_OVR_PNG_V1_VFLIP");
        if let Ok(meta) = fs::metadata(ovr_path) {
            h = fnv1a64_bytes(h, &meta.len().to_le_bytes());
            if let Ok(mtime) = meta.modified()
                && let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH)
            {
                h = fnv1a64_bytes(h, &dur.as_secs().to_le_bytes());
                h = fnv1a64_bytes(h, &dur.subsec_nanos().to_le_bytes());
            }
        }
    }
    if let Some(raw0) = base.texture.layers.first().and_then(|l| l.first()) {
        h = fnv1a64_bytes(h, &(raw0.len() as u64).to_le_bytes());
        h = fnv1a64_bytes(h, raw0);
    }
    h
}

fn build_upgraded_armor_cached(
    base: &LoadedTexture,
    class: ArmorMaterialClass,
    cache_key: &str,
    source_hash: u64,
    override_path: Option<&std::path::Path>,
    disk_dir: Option<&std::path::Path>,
) -> Option<(Arc<CachedUpgrade>, bool)> {
    if let Some(hit) = global_ram_get(cache_key, source_hash) {
        return Some((hit, false));
    }
    if let Some(dir) = disk_dir
        && let Some((w, h, level0)) = read_disk_cache_entry(dir, cache_key, source_hash)
    {
        let mips = build_rgba_mip_chain(w, h, level0);
        let bytes: usize = mips.iter().map(Vec::len).sum();
        let entry = Arc::new(CachedUpgrade { width: w, height: h, mips, bytes });
        global_ram_insert(cache_key.to_string(), source_hash, Arc::clone(&entry));
        return Some((entry, false));
    }
    let (nw, nh, upgraded0) = if let Some(ovr_path) = override_path
        && let Some(decoded) = decode_override_png(ovr_path)
    {
        decoded
    } else {
        let w = base.texture.width;
        let h = base.texture.height;
        let level0 = base.texture.rgba(0, 0).ok()?;
        upscale_armor_gear_rgba(w, h, &level0, class, is_envmap_alpha_texture(base))
    };
    let mips = build_rgba_mip_chain(nw, nh, upgraded0);
    let bytes: usize = mips.iter().map(Vec::len).sum();
    let entry = Arc::new(CachedUpgrade { width: nw, height: nh, mips, bytes });
    global_ram_insert(cache_key.to_string(), source_hash, Arc::clone(&entry));
    Some((entry, true))
}

fn materialize_armor_texture(
    base: &LoadedTexture,
    cached: &CachedUpgrade,
    cache_key: &str,
) -> LoadedTexture {
    // Distinct GPU texture name (`__pr_arm_*`) prevents cache collisions across GUI preview
    // views & scoped overrides AND makes repeated upgrade passes idempotent!
    LoadedTexture {
        name: cache_key.to_string(),
        has_alpha: base.has_alpha,
        alpha_mean: base.alpha_mean,
        texture: Texture {
            width: cached.width,
            height: cached.height,
            format: PixelFormat::Rgba,
            layers: vec![cached.mips.clone()],
            cube: false,
            txi: base.texture.txi.clone(),
            alpha_test: base.texture.alpha_test,
        },
        txi: base.txi.clone(),
    }
}

/// Upgrades eligible armor, uniform, robe, droid, armored helmet, and weapon diffuse textures on
/// `items[start_item..]` (strictly `ObjectKind::Creature | ObjectKind::Item`, skipping faces/skin,
/// bump maps, glowing lightsaber blades, `PR_VANILLA_LIGHTING=1`, and R4-excluded modules — while
/// ALLOWING `module == ""` so 3D Character/Equipment/Inventory/Party GUI previews also upgrade!).
pub fn upgrade_armor_and_gear_range(
    items: &mut [crate::scene::DrawItem],
    instances: &[crate::scene::Instance],
    start_item: usize,
    module: &str,
    res: &mut Resources,
) {
    if vanilla_lighting_override_disabled() || start_item >= items.len() {
        return;
    }
    let low = module.trim().to_ascii_lowercase();
    if !low.is_empty() && is_r4_excluded_module(&low) {
        return;
    }

    let mut item_targets: Vec<(usize, String)> = Vec::new();
    let mut cached_hits: HashMap<String, Rc<LoadedTexture>> = HashMap::new();
    let mut pending_seen: HashSet<String> = HashSet::new();
    let mut pending_jobs: Vec<(
        String,
        Rc<LoadedTexture>,
        ArmorMaterialClass,
        u64,
        Option<&'static std::path::Path>,
    )> = Vec::new();

    for (idx, item) in items.iter().enumerate().skip(start_item) {
        let Some(inst) = instances.get(item.instance) else {
            continue;
        };
        if !matches!(inst.placed.kind, ObjectKind::Creature | ObjectKind::Item) {
            continue;
        }
        let Some(tex) = item.material.diffuse_texture.as_ref() else {
            continue;
        };
        if should_skip_texture(tex) {
            continue;
        }

        // Resolve head/template context (inheriting parent's head name for attached head/item parts).
        let root_inst = match inst.attach {
            Some((parent, _)) => instances.get(parent).unwrap_or(inst),
            None => inst,
        };
        let head_name = root_inst.placed.head.as_deref().unwrap_or("");
        let ovr = resolve_pack_armor_override(
            head_name,
            &root_inst.placed.template,
            &inst.placed.model,
            &tex.name,
        );
        let ovr_stem = ovr.map(|(s, _)| s);
        let ovr_path = ovr.map(|(_, p)| p);

        let class = match classify_armor_gear_texture(&tex.name, &tex.txi) {
            Some(c) => c,
            // Explicit clean-room PNG override in `pack/textures/armor_overrides/` is always honored
            // (still blocked for bump/additive via `should_skip_texture` / TXI check).
            None if ovr_path.is_some()
                && tex.txi.flag("isbumpmap") != Some(true)
                && tex.txi.blending() != tsl_formats::txi::Blending::Additive =>
            {
                ArmorMaterialClass::WovenClothRobe
            }
            None => continue,
        };

        let cache_key = match ovr_stem {
            Some(stem) => format!("__pr_arm_ovr_{stem}"),
            None => format!("__pr_arm_{}_{}", class.cache_tag(), tex.name.to_ascii_lowercase()),
        };
        item_targets.push((idx, cache_key.clone()));
        if cached_hits.contains_key(&cache_key) {
            continue;
        }
        if let Some(cached) = res.cached_texture(&cache_key) {
            cached_hits.insert(cache_key, cached);
        } else if pending_seen.insert(cache_key.clone()) {
            let is_envmap_alpha = is_envmap_alpha_texture(tex);
            let hash = compute_armor_source_hash(tex, class, is_envmap_alpha, ovr_path);
            pending_jobs.push((cache_key, tex.clone(), class, hash, ovr_path));
        }
    }

    if !pending_jobs.is_empty() {
        pending_jobs.sort_by(|a, b| {
            let pa = (a.1.texture.width as u64) * (a.1.texture.height as u64);
            let pb = (b.1.texture.width as u64) * (b.1.texture.height as u64);
            pb.cmp(&pa)
        });
        let job_refs: Vec<(&str, &LoadedTexture, ArmorMaterialClass, u64, Option<&'static std::path::Path>)> =
            pending_jobs
                .iter()
                .map(|(k, rc, cls, h, path)| (k.as_str(), rc.as_ref(), *cls, *h, *path))
                .collect();
        let workers = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2)
            .clamp(2, 8)
            .min(job_refs.len())
            .max(1);
        let next_idx = AtomicUsize::new(0);
        let disk_dir = disk_cache_dir();
        let disk_dir_ref = disk_dir.as_deref();
        let mut results: Vec<(String, LoadedTexture, Option<(String, u64, Arc<CachedUpgrade>)>)> =
            Vec::with_capacity(job_refs.len());

        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    let next_idx = &next_idx;
                    let job_refs = &job_refs;
                    s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let i = next_idx.fetch_add(1, Ordering::Relaxed);
                            if i >= job_refs.len() {
                                break;
                            }
                            let (key, base, class, hash, ovr_path) = job_refs[i];
                            if let Some((entry, was_miss)) = build_upgraded_armor_cached(
                                base,
                                class,
                                key,
                                hash,
                                ovr_path,
                                disk_dir_ref,
                            ) {
                                let tex = materialize_armor_texture(base, &entry, key);
                                let to_write = if was_miss && disk_dir_ref.is_some() {
                                    Some((key.to_string(), hash, entry))
                                } else {
                                    None
                                };
                                local.push((key.to_string(), tex, to_write));
                            }
                        }
                        local
                    })
                })
                .collect();
            for h in handles {
                if let Ok(part) = h.join() {
                    results.extend(part);
                }
            }
        });

        let mut disk_writes = Vec::new();
        for (key, tex, to_write) in results {
            let rc = res.insert_custom_texture(&key, tex);
            cached_hits.insert(key, rc);
            if let Some(w) = to_write {
                disk_writes.push(w);
            }
        }
        if !disk_writes.is_empty()
            && let Some(dir) = disk_dir
        {
            write_disk_cache_batch_async(dir, disk_writes);
        }
    }

    for (idx, key) in item_targets {
        if let Some(upgraded) = cached_hits.get(&key)
            && let Some(item) = items.get_mut(idx)
        {
            item.material.diffuse_texture = Some(upgraded.clone());
        }
    }
}

/// Galaxy-wide armor, uniform, robe, droid, armored helmet, and weapon texture enhancement pass
/// across `scene` (invoked on `Scene::build` for both live areas and `gui_scene.rs` 3D character /
/// equipment previews). Leaves `should_upgrade_material` & `upgrade_scene_textures` untouched.
pub fn upgrade_armor_and_gear_textures(scene: &mut Scene, res: &mut Resources) {
    let module = scene.area_module.clone();
    upgrade_armor_and_gear_range(&mut scene.items, &scene.instances, 0, &module, res);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_placed(kind: ObjectKind, model: &str) -> Placed {
        Placed {
            kind,
            object: None,
            model: model.to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: String::new(),
        }
    }

    #[test]
    fn character_prefix_exclusion() {
        for blocked in [
            "p_kreia",
            "N_Bith01",
            "c_kath",
            "pmhc01",
            "PFHB02",
            "pmbbm01",
            "pfbs01",
            "s_female01",
            "w_lsabre01",
            "pr_sera_body",
            "pr_furnace_sith",
        ] {
            assert!(is_character_model(blocked), "{blocked} must be excluded");
        }
        for env in ["301nar01", "plc_comppnl", "dor_per05", "601dan04", "plc_crate"] {
            assert!(!is_character_model(env), "{env} should be eligible");
        }
    }

    #[test]
    fn material_eligibility_skips_154har_and_creatures_and_items() {
        if vanilla_lighting_override_disabled() {
            return;
        }
        assert!(should_upgrade_material(
            "301nar",
            &test_placed(ObjectKind::Room, "301nara")
        ));
        assert!(should_upgrade_material(
            "601dan",
            &test_placed(ObjectKind::Placeable, "plc_crate")
        ));
        assert!(should_upgrade_material(
            "101per",
            &test_placed(ObjectKind::Door, "dor_per05")
        ));

        // 154har must be skipped so malachor_bridge.rs does not double-lift lightmaps.
        assert!(!should_upgrade_material(
            "154har",
            &test_placed(ObjectKind::Room, "151har01")
        ));
        assert!(!should_upgrade_material(
            "154HAR",
            &test_placed(ObjectKind::Placeable, "plc_crate")
        ));

        // Creatures, Items, and character-prefixed models must never be upgraded.
        assert!(!should_upgrade_material(
            "301nar",
            &test_placed(ObjectKind::Creature, "plc_crate")
        ));
        assert!(!should_upgrade_material(
            "301nar",
            &test_placed(ObjectKind::Item, "w_lsabre01")
        ));
        assert!(!should_upgrade_material(
            "301nar",
            &test_placed(ObjectKind::Placeable, "n_twilek01")
        ));

        // Empty module (gui_scene.rs 3D previews) and all 6 R4-excluded swoop/turret modules must skip.
        assert!(!should_upgrade_material(
            "",
            &test_placed(ObjectKind::Placeable, "plc_crate")
        ));
        assert!(!should_upgrade_material(
            "   ",
            &test_placed(ObjectKind::Room, "001ebo")
        ));
        for r4 in R4_EXCLUDED_MODULES {
            assert!(
                !should_upgrade_material(r4, &test_placed(ObjectKind::Room, "room01")),
                "R4 module {r4} must skip texture_upgrade"
            );
            assert!(
                !should_upgrade_material(
                    &r4.to_ascii_uppercase(),
                    &test_placed(ObjectKind::Placeable, "plc_crate")
                ),
                "R4 module {r4} must skip texture_upgrade case-insensitively"
            );
        }
    }

    #[test]
    fn diffuse_upgrade_preserves_alpha_and_caps_under_bloom_limit() {
        let mut src = vec![0u8; 4 * 4 * 4];
        for (i, px) in src.chunks_exact_mut(4).enumerate() {
            px[0] = if i % 2 == 0 { 255 } else { 180 };
            px[1] = 250;
            px[2] = 240;
            px[3] = ((i * 17) % 256) as u8;
        }
        let out = upgrade_diffuse_rgba(4, 4, &src);
        assert_eq!(out.len(), src.len());
        let max_allowed = (0.92f32 * 255.0).round() as u8 + 1;
        for (o, s) in out.chunks_exact(4).zip(src.chunks_exact(4)) {
            assert!(
                o[0] <= max_allowed && o[1] <= max_allowed && o[2] <= max_allowed,
                "RGB {:?} exceeded 0.92 cap",
                o
            );
            assert_eq!(o[3], s[3], "alpha must be preserved");
        }
    }

    #[test]
    fn diffuse_2x_super_res_doubles_dimensions_and_avoids_alpha_cutout_dark_halos() {
        // 8x8 bright green foliage island surrounded by transparent [0, 0, 0, 0] background.
        let (w, h) = (8u32, 8u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 2..6 {
            for x in 2..6 {
                let off = ((y * w + x) * 4) as usize;
                src[off..off + 4].copy_from_slice(&[60, 170, 50, 255]);
            }
        }
        let (nw, nh, out) = upscale_diffuse_rgba(w, h, &src, None, false);
        assert_eq!((nw, nh), (16, 16), "diffuse <= 512px must upscale 2x");
        assert_eq!(out.len(), (nw * nh * 4) as usize);

        let max_allowed = (0.92f32 * 255.0).round() as u8 + 1;
        // Semi-opaque foliage boundary pixels must stay bright green (no black halo bleeding!).
        let mut checked_edge = 0usize;
        for px in out.chunks_exact(4) {
            assert!(px[0] <= max_allowed && px[1] <= max_allowed && px[2] <= max_allowed);
            if px[3] >= 32 {
                assert!(
                    px[1] >= 135,
                    "alpha-cutout edge pixel darkened by black halo: {px:?}"
                );
                checked_edge += 1;
            }
        }
        assert!(checked_edge >= 16);

        // Textures > 512px must remain 1x (no VRAM bloat past 1024px cap).
        let big = vec![128u8; (516 * 4 * 4) as usize];
        let (bw, bh, bout) = upscale_diffuse_rgba(516, 4, &big, None, false);
        assert_eq!((bw, bh), (516, 4));
        assert_eq!(bout.len(), big.len());
    }

    #[test]
    fn lightmap_upgrade_lifts_crushed_blacks_and_caps_highlights() {
        let src = [
            0, 0, 0, 255, // crushed black
            255, 255, 255, 128, // hot white
        ];
        let out = upgrade_lightmap_rgba(2, 1, &src);
        assert!(
            out[0] >= 8 && out[1] >= 8 && out[2] >= 8,
            "black should lift slightly: {:?}",
            &out[0..4]
        );
        assert_eq!(out[3], 255);
        let max_allowed = (0.78f32 * 255.0).round() as u8 + 1;
        assert!(
            out[4] <= max_allowed && out[5] <= max_allowed && out[6] <= max_allowed,
            "white exceeded 0.78 cap: {:?}",
            &out[4..8]
        );
        assert_eq!(out[7], 128);

        // 8x8 lightmap upscales smoothly to 16x16 under bloom-safe cap.
        let lm8 = vec![240u8; 8 * 8 * 4];
        let (lw, lh, lout) = upscale_lightmap_rgba(8, 8, &lm8, None);
        assert_eq!((lw, lh), (16, 16));
        assert!(lout.chunks_exact(4).all(|px| px[0] <= max_allowed && px[1] <= max_allowed && px[2] <= max_allowed));
    }

    #[test]
    fn nar_district_grading_is_lore_accurate_without_purple_wash() {
        let mid_gray = [128, 128, 128, 255];
        let aff_lm = upgrade_lightmap_rgba_with_district(1, 1, &mid_gray, Some(NarDistrict::Affluent));
        let poor_lm = upgrade_lightmap_rgba_with_district(1, 1, &mid_gray, Some(NarDistrict::Poor));
        let toxic_lm = upgrade_lightmap_rgba_with_district(1, 1, &mid_gray, Some(NarDistrict::ToxicJekk));

        // Affluent must NOT apply an artificial purple/blue wash (blue must not exceed red!).
        assert!(
            aff_lm[0] >= aff_lm[2],
            "affluent lightmap must be lore-accurate warm/neutral, not purple-blue: {aff_lm:?}"
        );
        assert!(
            poor_lm[0] > poor_lm[2],
            "poor lightmap midtone must shift warm sodium-amber: {poor_lm:?}"
        );
        assert!(
            toxic_lm[1] > toxic_lm[0] && toxic_lm[1] > toxic_lm[2],
            "toxic lightmap must shift cyanogen-emerald: {toxic_lm:?}"
        );

        let aff_diff = upgrade_diffuse_rgba_with_district(1, 1, &mid_gray, Some(NarDistrict::Affluent));
        assert!(
            aff_diff[0] >= aff_diff[2],
            "affluent diffuse must not add blue-purple wash: {aff_diff:?}"
        );
    }

    #[test]
    fn clean_room_png_override_decodes_and_preserves_txi_and_alpha_test() {
        let dir = std::env::temp_dir().join(format!("pr_tex_ovr_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let png_path = dir.join("leh_scre01.png");
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 8, 8);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            let mut pixels = vec![0u8; 8 * 8 * 4];
            // Top half (PNG rows 0..4) = cyan; bottom half (PNG rows 4..8) = amber.
            for y in 0..8usize {
                let color = if y < 4 { [22u8, 180, 210, 255] } else { [220u8, 140, 30, 255] };
                for x in 0..8usize {
                    let off = (y * 8 + x) * 4;
                    pixels[off..off + 4].copy_from_slice(&color);
                }
            }
            writer.write_image_data(&pixels).expect("png pixels");
        }
        fs::write(&png_path, &png_bytes).expect("write test override png");

        let (w, h, rgba) = decode_override_png(&png_path).expect("decode override png");
        assert_eq!((w, h), (8, 8));
        // Bottom-up TPC order: row 0 = bottom amber, row 7 = top cyan.
        assert_eq!(&rgba[0..4], &[220, 140, 30, 255], "row 0 must hold bottom PNG row for TPC V-alignment");
        let last_row_off = 7 * 8 * 4;
        assert_eq!(&rgba[last_row_off..last_row_off + 4], &[22, 180, 210, 255], "top row must move to row h-1");

        let mips = build_rgba_mip_chain(w, h, rgba);
        let bytes = mips.iter().map(Vec::len).sum();
        let entry = CachedUpgrade { width: w, height: h, mips, bytes };
        let base = LoadedTexture {
            name: "leh_scre01".into(),
            has_alpha: false,
            alpha_mean: 1.0,
            texture: Texture {
                width: 4,
                height: 4,
                format: PixelFormat::Rgba,
                layers: vec![vec![vec![0u8; 64]]],
                cube: false,
                txi: Some("envmaptexture CM_Baremetal\n".into()),
                alpha_test: 0.42,
            },
            txi: tsl_formats::txi::Txi::parse("envmaptexture CM_Baremetal\n"),
        };
        let mat = materialize_loaded_texture(&base, &entry, None);
        assert_eq!((mat.texture.width, mat.texture.height), (8, 8));
        assert_eq!(mat.name, "leh_scre01");
        assert_eq!(mat.texture.txi.as_deref(), Some("envmaptexture CM_Baremetal\n"));
        assert!((mat.texture.alpha_test - 0.42).abs() < 1e-6);
        assert_eq!(mat.txi.texture("envmaptexture"), Some("CM_Baremetal"));

        // Scoped override must materialize with a distinct GPU cache name (`__pr_ovr_<stem>`)
        // so `003ebob` CCTV and `003ebop` cockpit never collide in `Gpu::textures`!
        let mat_scoped = materialize_loaded_texture(&base, &entry, Some("ebob__leh_scre01"));
        assert_eq!(mat_scoped.name, "__pr_ovr_ebob__leh_scre01");
        assert_ne!(mat_scoped.name, mat.name);

        // Verify all 5 scoped lookup tiers:
        let mut map = HashMap::new();
        map.insert("leh_scre01".into(), PathBuf::from("global.png"));
        map.insert("ebob__leh_scre01".into(), PathBuf::from("ebob.png"));
        map.insert("003ebob__leh_scre01".into(), PathBuf::from("003ebob.png"));
        map.insert("ebob__nscr2__leh_scre01".into(), PathBuf::from("ebob_nscr2.png"));
        map.insert("003ebob__nscr2__leh_scre01".into(), PathBuf::from("003ebob_nscr2.png"));

        assert_eq!(
            resolve_override_in_map(&map, "003EBOb", "nscr2", "LEH_scre01").map(|(s, _)| s),
            Some("003ebob__nscr2__leh_scre01")
        );
        assert_eq!(
            resolve_override_in_map(&map, "001EBOb", "nscr2", "LEH_scre01").map(|(s, _)| s),
            Some("ebob__nscr2__leh_scre01")
        );
        assert_eq!(
            resolve_override_in_map(&map, "003EBOb", "Mesh114", "LEH_scre01").map(|(s, _)| s),
            Some("003ebob__leh_scre01")
        );
        assert_eq!(
            resolve_override_in_map(&map, "005EBOb", "Mesh114", "LEH_scre01").map(|(s, _)| s),
            Some("ebob__leh_scre01")
        );
        assert_eq!(
            resolve_override_in_map(&map, "003EBOp", "ck_screens", "LEH_scre01").map(|(s, _)| s),
            Some("leh_scre01")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dark_shadow_hues_preserve_rgb_ratios_without_channel_black_clip() {
        // Ravager `lsi_door05` dark metallic burgundy [23, 5, 3] & [50, 19, 15], plus Ebon Hawk
        // `leh_hyper01` dark hyperspace blue [16, 30, 88]: weak channels must NEVER clip to 0!
        let dark_burgundy = [23u8, 5, 3, 255];
        let out_b = upgrade_diffuse_rgba(1, 1, &dark_burgundy);
        assert!(
            out_b[1] >= 4 && out_b[2] >= 2,
            "dark burgundy G/B must not black-clip to neon red: {out_b:?}"
        );

        let dark_steel = [50u8, 19, 15, 255];
        let out_s = upgrade_diffuse_rgba(1, 1, &dark_steel);
        assert!(
            out_s[1] >= 15 && out_s[2] >= 12,
            "Ravager door steel G/B must stay balanced metallic maroon: {out_s:?}"
        );

        let hyper_blue = [16u8, 30, 88, 255];
        let out_h = upgrade_diffuse_rgba(1, 1, &hyper_blue);
        assert!(
            out_h[0] >= 12 && out_h[1] >= 24,
            "Ebon Hawk hyperspace R/G must not black-clip: {out_h:?}"
        );
    }

    #[test]
    fn armor_gear_classification_enhances_armors_robes_helmets_weapons_and_excludes_all_faces_skin() {
        let plain = tsl_formats::txi::Txi::default();
        let bump = tsl_formats::txi::Txi::parse("isbumpmap 1\n");
        let add = tsl_formats::txi::Txi::parse("blending additive\n");

        // 1. Strict face / hair / bare-skin / dancer / fur / alien / bump / additive blade exclusions!
        for excluded in [
            "PMHC01",
            "PFHA04",
            "PMBAMA01",
            "PFBAMA02",
            "PFBLA01",
            "PFBLMiraD01",
            "N_DolGrenH",
            "P_AttnH1",
            "P_KreiaH",
            "P_HandmaidenH",
            "P_VisasH",
            "P_Bao_DurA",
            "P_Bao_DurAd01",
            "P_Hanharr",
            "N_RepOffH",
            "N_SithOff_H",
            "N_SithAppren01_H",
            "N_Bith01",
            "N_Twilek02",
            "N_Sullustan",
            "N_SithSoldier_B",
            "C_CondrdBossB",
            "P_GT",
            "P_GTB",
            "W_LsabreBlu01",
            "W_CrHide01",
            "I_Corpse01",
            "__pr_sylana_blue_lekku",
        ] {
            assert_eq!(
                classify_armor_gear_texture(excluded, &plain),
                None,
                "{excluded} MUST be strictly excluded from armor/gear enhancement"
            );
        }
        assert_eq!(classify_armor_gear_texture("PMBE01", &bump), None);
        assert_eq!(classify_armor_gear_texture("W_BlstrPstl_001", &add), None);

        // 2. Exact armored helmet & equippable mask/visor allowlist:
        for hlm in ["N_TSFOffH", "N_TSFOff_FH", "N_TSFCmdrH", "N_RepSoldH", "N_OndSoldMH1", "I_SithMask", "I_BthnsVisor"] {
            assert_eq!(classify_armor_gear_texture(hlm, &plain), Some(ArmorMaterialClass::HelmetArmor), "{hlm}");
        }

        // 3. MetallicArmor (plated player armors, droids, Sith Troopers & Mandalorian beskar):
        for met in [
            "PMBE01",
            "PFBH03",
            "P_HK47",
            "P_T3M4",
            "P_MandB",
            "P_BaoDur_arm",
            "N_SithSoldier01",
            "N_Mandalorian01",
            "N_Mandalorian02",
            "N_Mandalorian03",
            "C_HK50",
        ] {
            assert_eq!(classify_armor_gear_texture(met, &plain), Some(ArmorMaterialClass::MetallicArmor), "{met}");
        }

        // 4. WovenClothRobe (player tunics/robes, companion outfits, TSF/Republic/Onderon/Czerka cloth & leather):
        for clt in [
            "PMBC01",
            "PFBM04",
            "P_AttonBA01",
            "P_KreiaA",
            "P_HandmaidenBA01",
            "P_VisasBB01",
            "P_MiraA01",
            "N_TSFOff01",
            "N_TSFOff_F01",
            "N_TSFCmdr01",
            "N_RepSold01",
            "N_RepSold_F01",
            "N_OndSoldM1",
            "N_CzerkaOff01",
            "N_JediCoun01",
        ] {
            assert_eq!(classify_armor_gear_texture(clt, &plain), Some(ArmorMaterialClass::WovenClothRobe), "{clt}");
        }

        // 5. WeaponGear:
        for wpn in ["W_BlstrPstl_001", "W_Brifle_005", "W_Lghtsbr_001", "W_VbrSwrd_002", "I_Gauntlet01"] {
            assert_eq!(classify_armor_gear_texture(wpn, &plain), Some(ArmorMaterialClass::WeaponGear), "{wpn}");
        }

        // 6. Armor override 4-tier lookup priority (`head__tex` > `template__tex` > `model__tex` > `tex`):
        let mut map = HashMap::new();
        map.insert("n_tsfcmdr01".into(), PathBuf::from("global.png"));
        map.insert("n_repoff__n_tsfcmdr01".into(), PathBuf::from("model.png"));
        map.insert("lt_grenn__n_tsfcmdr01".into(), PathBuf::from("tmpl.png"));
        map.insert("n_dolgrenh__n_tsfcmdr01".into(), PathBuf::from("head.png"));
        assert_eq!(
            resolve_armor_override_in_map(&map, "N_DolGrenH", "lt_grenn", "N_RepOff", "N_TSFCmdr01").map(|(s, _)| s),
            Some("n_dolgrenh__n_tsfcmdr01")
        );
        assert_eq!(
            resolve_armor_override_in_map(&map, "N_TSFCmdrH", "lt_grenn", "N_RepOff", "N_TSFCmdr01").map(|(s, _)| s),
            Some("lt_grenn__n_tsfcmdr01")
        );
        assert_eq!(
            resolve_armor_override_in_map(&map, "N_TSFCmdrH", "other", "N_RepOff", "N_TSFCmdr01").map(|(s, _)| s),
            Some("n_repoff__n_tsfcmdr01")
        );
        assert_eq!(
            resolve_armor_override_in_map(&map, "", "", "other", "N_TSFCmdr01").map(|(s, _)| s),
            Some("n_tsfcmdr01")
        );

        // 7. 2x armor super-resolution preserves alpha, respects bloom-safe caps, and doubles dims <= 512px!
        let mut armor_rgba = vec![0u8; 8 * 8 * 4];
        for (i, px) in armor_rgba.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[240, 235, 230, ((i * 7) % 256) as u8]);
        }
        let (nw, nh, up_met) = upscale_armor_gear_rgba(8, 8, &armor_rgba, ArmorMaterialClass::MetallicArmor, true);
        assert_eq!((nw, nh), (16, 16));
        assert!(up_met.chunks_exact(4).all(|px| px[0] <= 231 && px[1] <= 231 && px[2] <= 231));
        let (cw, ch, up_clt) = upscale_armor_gear_rgba(8, 8, &armor_rgba, ArmorMaterialClass::WovenClothRobe, false);
        assert_eq!((cw, ch), (16, 16));
        assert!(up_clt.chunks_exact(4).all(|px| px[0] <= 226 && px[1] <= 226 && px[2] <= 226));

        // 8. DXT chroma de-blocking reduces 4x4 block purple/green chroma banding on flat charcoal cloth
        //    while keeping a sharp high-contrast faction piping stripe crisp and alpha verbatim!
        let mut dxt = vec![0u8; 8 * 8 * 4];
        for y in 0..8usize {
            for x in 0..8usize {
                let off = (y * 8 + x) * 4;
                if y == 6 {
                    // Sharp bright burnt-orange piping stripe (must stay sharp!)
                    dxt[off..off + 4].copy_from_slice(&[215, 110, 30, 200]);
                } else if x < 4 {
                    // Block 0: charcoal with slight greenish DXT1 tint
                    dxt[off..off + 4].copy_from_slice(&[54, 62, 54, 180]);
                } else {
                    // Block 1: same luma charcoal with slight purplish DXT1 tint
                    dxt[off..off + 4].copy_from_slice(&[62, 54, 64, 180]);
                }
            }
        }
        let cleaned = deblock_dxt_chroma_rgba(8, 8, &dxt);
        // Across the x=3|4 DXT block boundary on flat cloth (y=2), R-G chroma jump must drop noticeably.
        let p_left = &cleaned[(2 * 8 + 3) * 4..(2 * 8 + 3) * 4 + 4];
        let p_right = &cleaned[(2 * 8 + 4) * 4..(2 * 8 + 4) * 4 + 4];
        let seam_chroma_diff = (p_left[0] as i32 - p_right[0] as i32).abs()
            + (p_left[1] as i32 - p_right[1] as i32).abs()
            + (p_left[2] as i32 - p_right[2] as i32).abs();
        assert!(seam_chroma_diff < 16, "DXT chroma seam must soften smoothly: L={p_left:?} R={p_right:?}");
        assert_eq!(p_left[3], 180, "alpha must remain untouched by chroma de-block");
        // High-contrast orange piping stripe at y=6 must stay sharp & vibrant!
        let stripe = &cleaned[(6 * 8 + 2) * 4..(6 * 8 + 2) * 4 + 4];
        assert!(stripe[0] >= 205 && stripe[2] <= 40 && stripe[3] == 200, "piping stripe must stay sharp: {stripe:?}");
    }

    #[test]
    fn telos_dxun_grass_overrides_resolve_strictly_per_atrium_room_without_dantooine_bleed() {
        let mut map = HashMap::new();
        for room in ["203tell", "204telc", "220telf", "221tela"] {
            map.insert(format!("{room}__grass"), PathBuf::from(format!("{room}__grass.png")));
            map.insert(format!("{room}__dan_grss"), PathBuf::from(format!("{room}__dan_grss.png")));
        }
        map.insert("203tell__tel_flwr".into(), PathBuf::from("203tell__tel_flwr.png"));
        for room in ["204telc", "220telf", "221tela"] {
            map.insert(format!("{room}__dan_flwr"), PathBuf::from(format!("{room}__dan_flwr.png")));
        }

        // All 4 Telos Citadel atrium rooms pick up their dedicated Dxun/Onderon dynamic grass atlas.
        for room in ["203tell", "204telc", "220telf", "221tela"] {
            let hit = resolve_override_in_map(&map, room, &format!("grass {room}"), "grass");
            assert_eq!(
                hit.map(|(k, _)| k),
                Some(format!("{room}__grass").as_str()),
                "{room} dynamic grass must resolve its room-scoped Dxun/Onderon override"
            );
            let soil = resolve_override_in_map(&map, room, "Plane01", "DAN_Grss");
            assert_eq!(
                soil.map(|(k, _)| k),
                Some(format!("{room}__dan_grss").as_str()),
                "{room} soil bed must resolve its room-scoped Dxun humus override"
            );
        }

        // Zero bleed onto Dantooine (`601dan`) or unrelated modules!
        assert!(
            resolve_override_in_map(&map, "601dana", "grass 601dana", "grass").is_none(),
            "Dantooine grass must never inherit Telos atrium overrides"
        );
        assert!(
            resolve_override_in_map(&map, "601dana", "Plane01", "DAN_Grss").is_none(),
            "Dantooine soil must never inherit Telos atrium overrides"
        );
    }

    #[test]
    fn telos_surface_cliff_overrides_scope_strictly_to_231tel_and_233tel() {
        // Non-surface modules & crash shuttle interior (`231telf`) must NEVER receive 231tel cliff overrides.
        assert!(resolve_telos_surface_texture_override("204tel", "204telc", "Object02", "tel_rock").is_none());
        assert!(resolve_telos_surface_texture_override("232tel", "232tel01", "Box01", "tel_rock02").is_none());
        assert!(resolve_telos_surface_texture_override("261tel", "261teld", "Object02", "tel_rock").is_none());
        assert!(resolve_telos_surface_texture_override("231tel", "231telf", "Box01", "tel_rock02").is_none());
        // Shallow water overlay (`tel_sand02`) and alpha-seam beach blends (`tel_sand04`/`05`) stay untouched.
        assert!(resolve_telos_surface_texture_override("231tel", "231telD", "Box12", "TEL_sand02").is_none());
        assert!(resolve_telos_surface_texture_override("231tel", "231telD", "Object12", "tel_sand04").is_none());
        assert!(resolve_telos_surface_texture_override("231tel", "231telD", "Box02", "TEL_sand05").is_none());

        // When pack textures exist on disk, `231tel` & `233tel` resolve exact scoped `__` keys.
        if !telos_surface_texture_paths().is_empty() {
            assert_eq!(
                resolve_telos_surface_texture_override("231tel", "231telWE", "Object02", "tel_rock").map(|(k, _)| k),
                Some("231tel_surf__tel_rock")
            );
            assert_eq!(
                resolve_telos_surface_texture_override("231tel", "231telA", "Box01", "tel_rock02").map(|(k, _)| k),
                Some("231tel_surf__cliff_basalt")
            );
            assert_eq!(
                resolve_telos_surface_texture_override("231tel", "231telD", "Cylinder01", "tel_rock02").map(|(k, _)| k),
                Some("231tel_surf__cliff_strata")
            );
            assert_eq!(
                resolve_telos_surface_texture_override("233tel", "233telA", "Object09", "TEL_sand01").map(|(k, _)| k),
                Some("231tel_surf__tel_sand01")
            );
        }
    }
}
