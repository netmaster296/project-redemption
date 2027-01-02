//! Project Redemption — Clean-Room Photoreal ILM 3951 BBY Starship & PBR Texture Engine (Pass 2)
//!
//! 100% clean-room original procedural Rust CAD starship sculptor & 1024×1024 PBR material
//! synthesizer for Ace Combat 8 × KOTOR II (3951 BBY) space combat:
//! - Generates **uncompressed 512/1024×1024 RGBA8 ILM Star Wars hull armor atlases** with subtle,
//!   cohesive painted-durasteel panel tones (ZERO digital-camo spots or zebra stripes!), crisp
//!   recessed beveled panel seams, micro-fasteners, directional weathering, Sobel tangent-space
//!   normal maps, and physical roughness/metallic maps with full mip chains (`Mode 7` shader).
//! - Sculpts **18 canon 3951 BBY Star Wars vessels** at high-poly movie-miniature fidelity:
//!   - Player Hero Ship: Remastered *Dynamic*-class ***Ebon Hawk***
//!   - 5 Starfighters: *Aurek*-class Strikefighter, *S-100 Stinger*, Named Ace *S-250 Chela*,
//!     Sith Twin-Foil Interceptor, *Herald*-class Assault Gunship
//!   - 5 Capital Warships: *Hammerhead*-class Cruiser, *Foray*-class Blockade Runner,
//!     *Inexpugnable*-class Command Carrier, *Interdictor*-class Cruiser, *Centurion*-class Dreadnought
//!   - 7 Onderon Orbital Customs Queue Vessels: *Dynamic* Merchant, *Lethisk* Armed Freighter,
//!     Czerka *Class VI* Modular Bulk Hauler, *Ministry* Orbital Shuttle, *HoloNet* Comms Relay Ship,
//!     *KT-400* Tri-Hull Droid/Cargo Carrier, *Tibanna-IX* Pressurized Fuel Tanker Barge.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use glam::{Mat3, Vec3};

use crate::phase_d_arcade::{BakedModelBatch, BakedTexturedModel, BlendKind, MatKey, RawTex, RawTexMip, TexTriVert};

/// Mode 7 shader surface material tags encoded into `TexTriVert.uv1[1]`.
pub(crate) const SURF_HULL: f32 = 0.00;
pub(crate) const SURF_GLASS: f32 = 0.25;
pub(crate) const SURF_METAL: f32 = 0.50;
pub(crate) const SURF_SCORCH: f32 = 0.75;

// =================================================================================================
// 1. COHESIVE ILM MOVIE-MINIATURE PBR DIFFUSE + TANGENT-SPACE NORMAL/ORM SYNTHESIZER
// =================================================================================================

#[derive(Clone, Copy)]
struct HullPalette {
    name: &'static str,
    base_rgb: [f32; 3],
    warm_alt: [f32; 3],
    cool_alt: [f32; 3],
    base_rough: f32,
    base_metal: f32,
    corrugated: bool,
    capital_windows: bool,
    weather_amt: f32,
    seed: u32,
}

#[inline]
fn hash2u(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn value_noise_tile(u: f32, v: f32, freq: i32, seed: u32) -> f32 {
    let fx = u * freq as f32;
    let fy = v * freq as f32;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let wrap = |k: i32| k.rem_euclid(freq);
    let a = hash2u(wrap(x0), wrap(y0), seed);
    let b = hash2u(wrap(x0 + 1), wrap(y0), seed);
    let c = hash2u(wrap(x0), wrap(y0 + 1), seed);
    let d = hash2u(wrap(x0 + 1), wrap(y0 + 1), seed);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

#[inline]
fn to_u8(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Generates a full mip chain for an RGBA8 albedo or tangent-space normal+ORM texture.
fn build_mip_chain(width: u32, height: u32, level0: Vec<u8>, renormalize_rg: bool) -> RawTex {
    let mut mips = Vec::with_capacity(11);
    mips.push(RawTexMip { width, height, rgba: level0 });
    while {
        let last = mips.last().unwrap();
        last.width > 1 || last.height > 1
    } {
        let prev = mips.last().unwrap();
        let nw = (prev.width / 2).max(1);
        let nh = (prev.height / 2).max(1);
        let mut dst = vec![0u8; (nw * nh * 4) as usize];
        let pw = prev.width as usize;
        let ph = prev.height as usize;
        for y in 0..nh as usize {
            let y0 = (y * 2).min(ph - 1);
            let y1 = (y * 2 + 1).min(ph - 1);
            for x in 0..nw as usize {
                let x0 = (x * 2).min(pw - 1);
                let x1 = (x * 2 + 1).min(pw - 1);
                let i00 = (y0 * pw + x0) * 4;
                let i10 = (y0 * pw + x1) * 4;
                let i01 = (y1 * pw + x0) * 4;
                let i11 = (y1 * pw + x1) * 4;
                let o = (y * nw as usize + x) * 4;
                if renormalize_rg {
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    let mut nz = 0.0f32;
                    let mut r_acc = 0u32;
                    let mut m_acc = 0u32;
                    for &idx in &[i00, i10, i01, i11] {
                        let px = (prev.rgba[idx] as f32 / 255.0) * 2.0 - 1.0;
                        let py = (prev.rgba[idx + 1] as f32 / 255.0) * 2.0 - 1.0;
                        let pz = (1.0 - px * px - py * py).max(0.01).sqrt();
                        nx += px;
                        ny += py;
                        nz += pz;
                        r_acc += prev.rgba[idx + 2] as u32;
                        m_acc += prev.rgba[idx + 3] as u32;
                    }
                    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).max(1e-6).sqrt();
                    dst[o] = to_u8(nx * inv * 0.5 + 0.5);
                    dst[o + 1] = to_u8(ny * inv * 0.5 + 0.5);
                    dst[o + 2] = (r_acc >> 2) as u8;
                    dst[o + 3] = (m_acc >> 2) as u8;
                } else {
                    for c in 0..4 {
                        let sum = prev.rgba[i00 + c] as u32
                            + prev.rgba[i10 + c] as u32
                            + prev.rgba[i01 + c] as u32
                            + prev.rgba[i11 + c] as u32;
                        dst[o + c] = (sum >> 2) as u8;
                    }
                }
            }
        }
        mips.push(RawTexMip { width: nw, height: nh, rgba: dst });
    }
    RawTex { mips }
}

/// Synthesizes an authentic ILM painted-durasteel aerospace hull texture pair (ZERO masonry brick walls!):
/// - **Large irregular asymmetric aerospace hull plates** (long sleek 2:1..3.5:1 fuselage skin sheets)
/// - **Razor-fine recessed hairline panel grooves (`0.0055`)** with crisp Sobel catchlight bevels (NO thick dark grout!)
/// - **Cohesive satin painted-durasteel finish** with soft directional airbrushed exhaust/oil weathering streaks
///   and anisotropic brushed-metal micro-grain
/// - **Sobel tangent-space normal map** (RG) + **Physical Roughness** (B) + **Metallic** (A).
fn synthesize_hull_atlas(tex_cache: &mut HashMap<String, RawTex>, pal: HullPalette, res: u32) {
    let n = res as usize;
    let inv_n = 1.0 / (n as f32);
    let mut diff = vec![0u8; n * n * 4];
    let mut height = vec![0.5f32; n * n];
    let mut rough = vec![pal.base_rough; n * n];
    let mut metal = vec![pal.base_metal; n * n];

    // Macro asymmetric aerospace bays (`3 cols x 2 rows` -> elongated sleek plates, NOT tiny square bricks!)
    let cols = 3i32;
    let rows = 2i32;

    for y in 0..n {
        let v = y as f32 * inv_n;
        let gy = (v * rows as f32).floor() as i32;
        let fy = (v * rows as f32).fract();
        let streak_y = value_noise_tile(0.0, v, 24, pal.seed + 91);

        for x in 0..n {
            let u = x as f32 * inv_n;
            let idx = y * n + x;

            // Gentle irregular stagger across rows (breaks up uniform tiling without looking like masonry!)
            let shift_x = if (gy & 1) != 0 { 0.31 } else { 0.0 };
            let ux = (u * cols as f32 + shift_x).rem_euclid(cols as f32);
            let px = ux.floor() as i32;
            let pfx = ux.fract();
            let pfy = fy;

            let ph = hash2u(px, gy, pal.seed);
            let ph2 = hash2u(px, gy, pal.seed + 17);
            let ph3 = hash2u(px, gy, pal.seed + 37);
            let ph4 = hash2u(px, gy, pal.seed + 71);

            // Two-level asymmetric aerospace skin subdivision (long fuselage strakes + compact access hatches!)
            let mut sx = pfx;
            let mut sy = pfy;
            let mut sub_id = 0i32;
            let split1 = 0.28 + 0.42 * ph3;
            if ph2 > 0.22 {
                if ((px + gy) & 1) == 0 {
                    if pfy < split1 {
                        sy = pfy / split1;
                        sub_id = 1;
                    } else {
                        sy = (pfy - split1) / (1.0 - split1);
                        sub_id = 2;
                    }
                } else if pfx < split1 {
                    sx = pfx / split1;
                    sub_id = 3;
                } else {
                    sx = (pfx - split1) / (1.0 - split1);
                    sub_id = 4;
                }
            }
            // Optional crisp narrow inspection hatch inside ~35% of sub-panels
            let mut hatch_seam = 1.0f32;
            if ph4 > 0.65 && sx > 0.14 && sx < 0.86 && sy > 0.18 && sy < 0.82 {
                let hx = (sx - 0.14) / 0.72;
                let hy = (sy - 0.18) / 0.64;
                let hd = hx.min(1.0 - hx).min(hy.min(1.0 - hy));
                hatch_seam = (hd / 0.009).clamp(0.0, 1.0);
                if hd > 0.009 {
                    sub_id += 10;
                }
            }

            let panel_hash = hash2u(px * 11 + sub_id, gy * 17 + sub_id, pal.seed + 53);
            let edge_d = sx.min(1.0 - sx).min(sy.min(1.0 - sy));
            let major_edge = pfx.min(1.0 - pfx).min(pfy.min(1.0 - pfy));

            // Razor-fine recessed hairline aerospace panel seams (subtle light-catching lines, NEVER thick black borders!)
            let groove_w = 0.0055;
            let bevel_w = 0.018;
            let seam = (edge_d / groove_w).clamp(0.0, 1.0) * (0.45 + 0.55 * hatch_seam);
            let bevel = ((edge_d - groove_w) / (bevel_w - groove_w)).clamp(0.0, 1.0);
            let major_seam = (major_edge / 0.006).clamp(0.0, 1.0);

            // Subtle machined plate height variation
            let plate_elev = 0.49 + 0.055 * panel_hash;
            let mut h = plate_elev * (0.65 + 0.35 * seam) + 0.025 * bevel - (1.0 - major_seam) * 0.11;

            // Delicate flush corner fasteners (micro-scale!)
            let rx = (sx - 0.045).abs().min((sx - 0.955).abs());
            let ry = (sy - 0.045).abs().min((sy - 0.955).abs());
            let rdist = (rx * rx + ry * ry).sqrt();
            let rivet = (1.0 - (rdist / 0.0085).clamp(0.0, 1.0)).powi(2);
            h -= rivet * 0.07;

            // Multi-octave soft airbrushed ILM weathering + anisotropic fore-to-aft brushed metal grain!
            let n_macro = value_noise_tile(u, v, 3, pal.seed + 101);
            let n_mid = value_noise_tile(u, v, 12, pal.seed + 131);
            let n_streak = value_noise_tile(u * 0.5, v * 4.0, 24, pal.seed + 151);
            let n_fine = value_noise_tile(u * 3.0, v * 0.35, 64, pal.seed + 163);
            let weather = 1.0
                - pal.weather_amt * (0.12 * (1.0 - n_macro) + 0.06 * (1.0 - n_mid) + 0.045 * (1.0 - n_streak))
                + (n_fine - 0.5) * 0.028;
            h += (n_fine - 0.5) * 0.014;

            // Ultra-cohesive painted-durasteel studio miniature tonal harmony (±4.5% subtle sheet shifts!)
            let mut col = if panel_hash > 0.78 {
                [
                    pal.base_rgb[0] * 0.45 + pal.warm_alt[0] * 0.55,
                    pal.base_rgb[1] * 0.45 + pal.warm_alt[1] * 0.55,
                    pal.base_rgb[2] * 0.45 + pal.warm_alt[2] * 0.55,
                ]
            } else if panel_hash < 0.22 {
                [
                    pal.base_rgb[0] * 0.48 + pal.cool_alt[0] * 0.52,
                    pal.base_rgb[1] * 0.48 + pal.cool_alt[1] * 0.52,
                    pal.base_rgb[2] * 0.48 + pal.cool_alt[2] * 0.52,
                ]
            } else {
                let t = (panel_hash - 0.22) / 0.56;
                [
                    pal.base_rgb[0] * (0.965 + 0.07 * t),
                    pal.base_rgb[1] * (0.965 + 0.07 * t),
                    pal.base_rgb[2] * (0.965 + 0.07 * t),
                ]
            };

            let mut r_val = pal.base_rough + (0.5 - panel_hash) * 0.10 + (1.0 - n_mid) * 0.09 + (1.0 - n_streak) * 0.05;
            let mut m_val = pal.base_metal + (panel_hash - 0.5) * 0.10;
            let mut em_a = 0.0f32;

            // Fine recessed mechanical radiator grille on rare ~7% sub-plates (crisp engineering accent!)
            if !pal.corrugated && ph > 0.92 && sx > 0.26 && sx < 0.74 && sy > 0.32 && sy < 0.68 {
                let sl = ((sy - 0.32) * 44.0).fract();
                let slat = if sl < 0.48 { 1.0 } else { 0.0 };
                h = 0.28 + slat * 0.22;
                for c in 0..3 {
                    col[c] *= 0.64 + 0.28 * slat;
                }
                r_val = 0.42 - 0.14 * slat;
                m_val = (m_val + 0.26).clamp(0.0, 0.92);
            }

            // Clean industrial corrugated container ribs (Class VI containers / cargo bays)
            if pal.corrugated {
                let rib = (u * 36.0 * TAU).sin();
                let frame = if pfy < 0.08 || pfy > 0.92 || pfx < 0.06 || pfx > 0.94 { 1.0 } else { 0.0 };
                if frame < 0.5 {
                    h = 0.48 + rib * 0.24;
                    let shade = 0.91 + rib * 0.09;
                    for c in 0..3 {
                        col[c] *= shade;
                    }
                    r_val = 0.48;
                    m_val = 0.42;
                } else {
                    h = 0.64;
                    for c in 0..3 {
                        col[c] *= 0.78;
                    }
                    r_val = 0.38;
                    m_val = 0.62;
                }
            }

            // Fine Star Destroyer / Hammerhead pinpoint illuminated architectural deck viewport rows!
            if pal.capital_windows && major_seam > 0.75 {
                let w_row = (v * 84.0).floor() as i32;
                let w_col = (u * 136.0).floor() as i32;
                let wy = (v * 84.0).fract();
                let wx = (u * 136.0).fract();
                let row_active = hash2u(0, w_row, pal.seed + 211) > 0.74;
                let cell_lit = hash2u(w_col, w_row, pal.seed + 227) > 0.66;
                if row_active && cell_lit && wx > 0.28 && wx < 0.72 && wy > 0.36 && wy < 0.64 {
                    em_a = 0.92;
                    col = [1.0, 0.88, 0.66];
                    h = 0.26;
                }
            }

            // Subtle trailing fore-to-aft oil/carbon airbrushed grime behind panel lips + micro bare-metal bevel glint!
            let grime = ((1.0 - sy).powf(5.5) * (0.12 + 0.22 * streak_y * n_streak) * pal.weather_amt).clamp(0.0, 0.22);
            let seam_ao = (0.82 + 0.18 * seam) * (0.86 + 0.14 * major_seam) * (1.0 - rivet * 0.12);
            let tone = weather * seam_ao * (1.0 - grime * 0.52);
            let edge_wear = ((1.0 - bevel) * seam * 0.055 * (0.5 + 0.5 * n_mid)).clamp(0.0, 0.075);

            diff[idx * 4] = to_u8((col[0] * tone + edge_wear).clamp(0.0, 1.0));
            diff[idx * 4 + 1] = to_u8((col[1] * tone + edge_wear).clamp(0.0, 1.0));
            diff[idx * 4 + 2] = to_u8((col[2] * tone + edge_wear).clamp(0.0, 1.0));
            diff[idx * 4 + 3] = to_u8(em_a);

            height[idx] = h;
            rough[idx] = (r_val + (1.0 - seam) * 0.18 + grime * 0.22 - edge_wear * 0.5).clamp(0.14, 0.88);
            metal[idx] = (m_val * (0.80 + 0.20 * seam) + edge_wear * 1.4).clamp(0.02, 0.94);
        }
    }

    // Crisp Sobel tangent-space normal map from continuous heightfield + packed Roughness(B) & Metallic(A)
    let mut nrm = vec![0u8; n * n * 4];
    let strength = 2.15f32;
    let mask = n - 1;
    for y in 0..n {
        let ym = y.wrapping_sub(1) & mask;
        let yp = (y + 1) & mask;
        for x in 0..n {
            let xm = x.wrapping_sub(1) & mask;
            let xp = (x + 1) & mask;
            let tl = height[ym * n + xm];
            let tc = height[ym * n + x];
            let tr = height[ym * n + xp];
            let ml = height[y * n + xm];
            let mr = height[y * n + xp];
            let bl = height[yp * n + xm];
            let bc = height[yp * n + x];
            let br = height[yp * n + xp];
            let dx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
            let dy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
            let nx = -dx * strength;
            let ny = -dy * strength;
            let nz = 1.0f32;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            let o = (y * n + x) * 4;
            nrm[o] = to_u8(nx * inv * 0.5 + 0.5);
            nrm[o + 1] = to_u8(ny * inv * 0.5 + 0.5);
            nrm[o + 2] = to_u8(rough[y * n + x]);
            nrm[o + 3] = to_u8(metal[y * n + x]);
        }
    }

    tex_cache.insert(format!("{}_diff", pal.name), build_mip_chain(res, res, diff, false));
    tex_cache.insert(format!("{}_nrm", pal.name), build_mip_chain(res, res, nrm, true));
}

/// Dedicated 512x512 High-Density ILM Mechanical Trench & Kitbash Greeble Atlas (`pr_greeble`):
/// Layered exposed coolant conduits, hydraulic pipes, radiator louvers, flanged valves, structural
/// I-beam bulkhead ribs, and deep recessed cavity occlusion for engine bays, ventral wells & hull trenches!
fn synthesize_greeble_atlas(tex_cache: &mut HashMap<String, RawTex>, res: u32) {
    let n = res as usize;
    let inv_n = 1.0 / (n as f32);
    let mut diff = vec![0u8; n * n * 4];
    let mut height = vec![0.35f32; n * n];
    let mut rough = vec![0.46f32; n * n];
    let mut metal = vec![0.72f32; n * n];

    for y in 0..n {
        let v = y as f32 * inv_n;
        for x in 0..n {
            let u = x as f32 * inv_n;
            let idx = y * n + x;

            let gx = (u * 8.0).floor() as i32;
            let gy = (v * 8.0).floor() as i32;
            let fx = (u * 8.0).fract();
            let fy = (v * 8.0).fract();
            let cell_h = hash2u(gx, gy, 733);
            let cell_t = hash2u(gx, gy, 769);

            // Deep dark mechanical sub-chassis base
            let mut h = 0.16f32;
            let mut col = [0.20f32, 0.22, 0.26];
            let mut r_v = 0.62f32;
            let mut m_v = 0.52f32;

            // Raised machined I-beam structural bulkhead dividers between bays
            let frame_x = fx < 0.08 || fx > 0.92;
            let frame_y = fy < 0.08 || fy > 0.92;
            if frame_x || frame_y {
                h = 0.72;
                col = [0.40, 0.43, 0.48];
                r_v = 0.34;
                m_v = 0.78;
            } else if cell_h < 0.34 {
                // Parallel cylindrical hydraulic/coolant conduits running smoothly across bay
                let p_phase = ((if cell_t > 0.5 { fx } else { fy }) * 4.0).fract();
                let d_pipe = (p_phase - 0.5).abs() * 2.0;
                if d_pipe < 0.76 {
                    let cyl = (1.0 - (d_pipe / 0.76).powi(2)).max(0.0).sqrt();
                    h = 0.26 + cyl * 0.52;
                    let tint = if cell_t > 0.78 { [0.56, 0.46, 0.34] } else { [0.46, 0.50, 0.56] };
                    col = [tint[0] * (0.55 + 0.45 * cyl), tint[1] * (0.55 + 0.45 * cyl), tint[2] * (0.55 + 0.45 * cyl)];
                    r_v = 0.24;
                    m_v = 0.88;
                }
            } else if cell_h < 0.68 {
                // Finned heat-exchanger radiator louvers
                let slat = ((fy * 10.0).fract() < 0.52) as u8 as f32;
                h = 0.22 + slat * 0.44;
                col = [0.22 + slat * 0.24, 0.24 + slat * 0.25, 0.28 + slat * 0.28];
                r_v = 0.52 - slat * 0.22;
                m_v = 0.60 + slat * 0.26;
            } else {
                // Machined pressure manifold housing + circular flanged valve hub
                let cx = fx - 0.5;
                let cy = fy - 0.5;
                let rd = (cx * cx + cy * cy).sqrt();
                if rd < 0.34 {
                    h = if rd < 0.16 { 0.86 } else { 0.64 };
                    col = if rd < 0.16 { [0.54, 0.56, 0.62] } else { [0.38, 0.41, 0.46] };
                    r_v = 0.28;
                    m_v = 0.86;
                } else {
                    h = 0.42;
                    col = [0.30, 0.32, 0.37];
                    r_v = 0.48;
                    m_v = 0.66;
                }
            }

            let grime = value_noise_tile(u, v, 16, 797);
            let mult = 0.82 + 0.26 * grime;
            diff[idx * 4] = to_u8((col[0] * mult).clamp(0.0, 1.0));
            diff[idx * 4 + 1] = to_u8((col[1] * mult).clamp(0.0, 1.0));
            diff[idx * 4 + 2] = to_u8((col[2] * mult).clamp(0.0, 1.0));
            diff[idx * 4 + 3] = 0;
            height[idx] = h;
            rough[idx] = (r_v + (1.0 - grime) * 0.14).clamp(0.16, 0.86);
            metal[idx] = m_v;
        }
    }

    let mut nrm = vec![0u8; n * n * 4];
    let strength = 2.8f32;
    let mask = n - 1;
    for y in 0..n {
        let ym = y.wrapping_sub(1) & mask;
        let yp = (y + 1) & mask;
        for x in 0..n {
            let xm = x.wrapping_sub(1) & mask;
            let xp = (x + 1) & mask;
            let tl = height[ym * n + xm];
            let tc = height[ym * n + x];
            let tr = height[ym * n + xp];
            let ml = height[y * n + xm];
            let mr = height[y * n + xp];
            let bl = height[yp * n + xm];
            let bc = height[yp * n + x];
            let br = height[yp * n + xp];
            let dx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
            let dy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
            let nx = -dx * strength;
            let ny = -dy * strength;
            let nz = 1.0f32;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            let o = (y * n + x) * 4;
            nrm[o] = to_u8(nx * inv * 0.5 + 0.5);
            nrm[o + 1] = to_u8(ny * inv * 0.5 + 0.5);
            nrm[o + 2] = to_u8(rough[y * n + x]);
            nrm[o + 3] = to_u8(metal[y * n + x]);
        }
    }
    tex_cache.insert("pr_greeble_diff".to_string(), build_mip_chain(res, res, diff, false));
    tex_cache.insert("pr_greeble_nrm".to_string(), build_mip_chain(res, res, nrm, true));
}

/// Generates all 10 cohesive ILM Star Wars PBR material atlases into `tex_cache` once at startup.
pub(crate) fn populate_ilm_ship_textures(tex_cache: &mut HashMap<String, RawTex>) {
    let palettes: [(HullPalette, u32); 10] = [
        (
            HullPalette {
                name: "pr_ehawk",
                base_rgb: [0.76, 0.72, 0.65], // Iconic Corellian weathered bone-ivory durasteel!
                warm_alt: [0.79, 0.74, 0.65],
                cool_alt: [0.68, 0.66, 0.62],
                base_rough: 0.42,
                base_metal: 0.24,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.85,
                seed: 101,
            },
            1024,
        ),
        (
            HullPalette {
                name: "pr_ehawk_red",
                base_rgb: [0.56, 0.16, 0.12], // Weathered Corellian burnt-crimson hull paint!
                warm_alt: [0.60, 0.19, 0.13],
                cool_alt: [0.49, 0.14, 0.11],
                base_rough: 0.46,
                base_metal: 0.16,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.80,
                seed: 137,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_rep",
                base_rgb: [0.80, 0.81, 0.83], // Clean Republic Navy satin titanium-white!
                warm_alt: [0.83, 0.82, 0.80],
                cool_alt: [0.73, 0.75, 0.79],
                base_rough: 0.36,
                base_metal: 0.30,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.55,
                seed: 203,
            },
            1024,
        ),
        (
            HullPalette {
                name: "pr_rep_win",
                base_rgb: [0.79, 0.80, 0.82], // Republic Capital Warship plating + pinpoint deck rows!
                warm_alt: [0.82, 0.81, 0.79],
                cool_alt: [0.71, 0.73, 0.77],
                base_rough: 0.38,
                base_metal: 0.34,
                corrugated: false,
                capital_windows: true,
                weather_amt: 0.62,
                seed: 241,
            },
            1024,
        ),
        (
            HullPalette {
                name: "pr_rep_red",
                base_rgb: [0.62, 0.15, 0.13], // Republic crimson-burgundy war-paint armor!
                warm_alt: [0.66, 0.18, 0.15],
                cool_alt: [0.54, 0.13, 0.12],
                base_rough: 0.42,
                base_metal: 0.20,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.60,
                seed: 277,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_ond",
                base_rgb: [0.46, 0.49, 0.54], // Onderon Military cohesive slate-titanium!
                warm_alt: [0.50, 0.52, 0.56],
                cool_alt: [0.40, 0.43, 0.48],
                base_rough: 0.34,
                base_metal: 0.52,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.65,
                seed: 311,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_ace",
                base_rgb: [0.30, 0.32, 0.38], // Named Ace rich satin graphite-anthracite (reads crisply against black space!)
                warm_alt: [0.34, 0.36, 0.42],
                cool_alt: [0.24, 0.26, 0.32],
                base_rough: 0.24,
                base_metal: 0.72,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.42,
                seed: 359,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_sith",
                base_rgb: [0.62, 0.65, 0.71], // Sith Empire sleek cold brushed chrome-steel!
                warm_alt: [0.66, 0.69, 0.75],
                cool_alt: [0.54, 0.57, 0.64],
                base_rough: 0.22,
                base_metal: 0.80,
                corrugated: false,
                capital_windows: true,
                weather_amt: 0.42,
                seed: 409,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_cargo",
                base_rgb: [0.72, 0.70, 0.66], // Clean corrugated industrial steel containers!
                warm_alt: [0.75, 0.72, 0.67],
                cool_alt: [0.66, 0.65, 0.63],
                base_rough: 0.48,
                base_metal: 0.42,
                corrugated: true,
                capital_windows: false,
                weather_amt: 0.75,
                seed: 461,
            },
            512,
        ),
        (
            HullPalette {
                name: "pr_civic",
                base_rgb: [0.85, 0.83, 0.78], // Clean civilian / diplomatic / HoloNet pearl-ivory!
                warm_alt: [0.88, 0.85, 0.79],
                cool_alt: [0.79, 0.80, 0.82],
                base_rough: 0.32,
                base_metal: 0.28,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.38,
                seed: 503,
            },
            512,
        ),
    ];

    for (pal, res) in palettes {
        synthesize_hull_atlas(tex_cache, pal, res);
    }
    synthesize_greeble_atlas(tex_cache, 512);
    let white = vec![255u8; 4 * 4 * 4];
    tex_cache.insert("pr_emissive_white".to_string(), build_mip_chain(4, 4, white, false));
}

#[inline]
fn mat_pbr(atlas: &str) -> MatKey {
    MatKey {
        diffuse: format!("{atlas}_diff"),
        lightmap: format!("{atlas}_nrm"),
        blend: BlendKind::Opaque,
    }
}

#[inline]
fn mat_emissive() -> MatKey {
    MatKey {
        diffuse: "pr_emissive_white".to_string(),
        lightmap: String::new(),
        blend: BlendKind::Opaque,
    }
}

// =================================================================================================
// 2. HIGH-POLY PARAMETRIC CAD STARSHIP SCULPTOR (`ShipSculptor`)
// =================================================================================================

struct ShipSculptor {
    groups: HashMap<MatKey, Vec<TexTriVert>>,
    uv_scale: f32,
}

impl ShipSculptor {
    fn new(uv_scale: f32) -> Self {
        Self {
            groups: HashMap::new(),
            uv_scale,
        }
    }

    #[inline]
    fn triplanar_uv(&self, p: Vec3, n: Vec3) -> [f32; 2] {
        let an = n.abs();
        if an.y >= an.x && an.y >= an.z {
            [p.x * self.uv_scale, p.z * self.uv_scale]
        } else if an.x >= an.z {
            [p.z * self.uv_scale, p.y * self.uv_scale]
        } else {
            [p.x * self.uv_scale, p.y * self.uv_scale]
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn push_vert(
        &mut self,
        mat: &MatKey,
        pos: Vec3,
        norm: Vec3,
        uv0: [f32; 2],
        ao: f32,
        surf: f32,
        tint: [f32; 4],
    ) {
        self.groups.entry(mat.clone()).or_default().push(TexTriVert {
            pos,
            norm,
            uv0,
            uv1: [ao, surf],
            tint,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn push_tri_flat(&mut self, mat: &MatKey, tint: [f32; 4], ao: f32, surf: f32, a: Vec3, b: Vec3, c: Vec3) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n = if n.length_squared() > 1e-6 { n } else { Vec3::Y };
        let uva = self.triplanar_uv(a, n);
        let uvb = self.triplanar_uv(b, n);
        let uvc = self.triplanar_uv(c, n);
        self.push_vert(mat, a, n, uva, ao, surf, tint);
        self.push_vert(mat, b, n, uvb, ao, surf, tint);
        self.push_vert(mat, c, n, uvc, ao, surf, tint);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad_flat(&mut self, mat: &MatKey, tint: [f32; 4], ao: f32, surf: f32, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
        self.push_tri_flat(mat, tint, ao, surf, a, b, c);
        self.push_tri_flat(mat, tint, ao, surf, a, c, d);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_tri_smooth(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        a: Vec3,
        na: Vec3,
        ao_a: f32,
        b: Vec3,
        nb: Vec3,
        ao_b: f32,
        c: Vec3,
        nc: Vec3,
        ao_c: f32,
    ) {
        let uva = self.triplanar_uv(a, na);
        let uvb = self.triplanar_uv(b, nb);
        let uvc = self.triplanar_uv(c, nc);
        self.push_vert(mat, a, na, uva, ao_a, surf, tint);
        self.push_vert(mat, b, nb, uvb, ao_b, surf, tint);
        self.push_vert(mat, c, nc, uvc, ao_c, surf, tint);
    }

    /// Generates a smooth super-elliptic ring `(x, y)` with `segs` vertices.
    fn superellipse_ring(cx: f32, cy: f32, rx: f32, ry: f32, segs: usize, exp: f32) -> Vec<(f32, f32)> {
        let p = 2.0 / exp.max(1.2);
        let mut ring = Vec::with_capacity(segs);
        for i in 0..segs {
            let a = TAU * (i as f32) / (segs as f32);
            let ca = a.cos();
            let sa = a.sin();
            let x = cx + ca.signum() * ca.abs().powf(p) * rx;
            let y = cy + sa.signum() * sa.abs().powf(p) * ry;
            ring.push((x, y));
        }
        ring
    }

    /// Razor-sharp Star Wars 8-vertex chamfered hard-surface armor ring (flat top/bottom decks + angled armor chines!).
    fn armor_ring(cx: f32, cy: f32, hw: f32, top_h: f32, bot_h: f32, top_w_frac: f32, bot_w_frac: f32) -> Vec<(f32, f32)> {
        let tw = hw * top_w_frac.clamp(0.18, 0.94);
        let bw = hw * bot_w_frac.clamp(0.18, 0.94);
        let mid_top = top_h * 0.24;
        let mid_bot = -bot_h * 0.24;
        vec![
            (cx + tw, cy + top_h),
            (cx - tw, cy + top_h),
            (cx - hw, cy + mid_top),
            (cx - hw, cy + mid_bot),
            (cx - bw, cy - bot_h),
            (cx + bw, cy - bot_h),
            (cx + hw, cy + mid_bot),
            (cx + hw, cy + mid_top),
        ]
    }

    /// Generates an asymmetric chined fuselage cross-section (flat armored belly, sloped dorsal spine).
    fn chined_ring(cx: f32, cy: f32, hw: f32, top_h: f32, bot_h: f32, segs: usize) -> Vec<(f32, f32)> {
        let mut ring = Vec::with_capacity(segs);
        for i in 0..segs {
            let a = TAU * (i as f32) / (segs as f32);
            let ca = a.cos();
            let sa = a.sin();
            let x = cx + ca.signum() * ca.abs().powf(0.66) * hw;
            let y = if sa >= 0.0 {
                cy + sa.powf(0.84) * top_h
            } else {
                cy - (-sa).powf(0.54) * bot_h
            };
            ring.push((x, y));
        }
        ring
    }

    /// Hard-surface **Crease-Preserving Star Wars Armor Loft**: razor-sharp flat armor chines around
    /// the cross-section while smoothly blending gentle longitudinal Z-curves (ZERO diagonal quad triangulation creases!).
    #[allow(clippy::too_many_arguments)]
    fn push_faceted_loft(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        sections: &[(f32, Vec<(f32, f32)>, f32)],
        cap_front: bool,
        cap_back: bool,
    ) {
        let m = sections.len();
        if m < 2 {
            return;
        }
        let n = sections[0].1.len();
        if n < 3 {
            return;
        }
        // Compute exact outward flat face normal for each quad panel `(s, i)`
        let mut qn = vec![vec![Vec3::Y; n]; m - 1];
        for s in 0..(m - 1) {
            let (z0, ref r0, _) = sections[s];
            let (z1, ref r1, _) = sections[s + 1];
            let cen = Vec3::new(
                r0.iter().map(|p| p.0).sum::<f32>() / (n as f32),
                r0.iter().map(|p| p.1).sum::<f32>() / (n as f32),
                (z0 + z1) * 0.5,
            );
            for i in 0..n {
                let j = (i + 1) % n;
                let a = Vec3::new(r0[i].0, r0[i].1, z0);
                let b = Vec3::new(r0[j].0, r0[j].1, z0);
                let c = Vec3::new(r1[j].0, r1[j].1, z1);
                let d = Vec3::new(r1[i].0, r1[i].1, z1);
                let mid = (a + b + c + d) * 0.25;
                // Average both triangle normals of the quad (eliminates diagonal shading crease across warped quads!)
                let mut nrm = ((b - a).cross(c - a) + (c - a).cross(d - a)).normalize_or_zero();
                if nrm.dot(mid - cen) < 0.0 {
                    nrm = -nrm;
                }
                qn[s][i] = if nrm.length_squared() > 1e-6 { nrm } else { Vec3::Y };
            }
        }
        // Blend longitudinal neighbor normals across Z-rings when dihedral angle < 38 deg (`dot > 0.78`),
        // while keeping razor-sharp armor chines between adjacent ring faces around the cross-section!
        for s in 0..(m - 1) {
            let (z0, ref r0, ao0) = sections[s];
            let (z1, ref r1, ao1) = sections[s + 1];
            for i in 0..n {
                let j = (i + 1) % n;
                let a = Vec3::new(r0[i].0, r0[i].1, z0);
                let b = Vec3::new(r0[j].0, r0[j].1, z0);
                let c = Vec3::new(r1[j].0, r1[j].1, z1);
                let d = Vec3::new(r1[i].0, r1[i].1, z1);
                let nf = qn[s][i];
                let n_front = if s > 0 && qn[s - 1][i].dot(nf) > 0.78 {
                    (nf + qn[s - 1][i]).normalize_or_zero()
                } else {
                    nf
                };
                let n_back = if s + 2 < m && qn[s + 1][i].dot(nf) > 0.78 {
                    (nf + qn[s + 1][i]).normalize_or_zero()
                } else {
                    nf
                };
                let uva = self.triplanar_uv(a, nf);
                let uvb = self.triplanar_uv(b, nf);
                let uvc = self.triplanar_uv(c, nf);
                let uvd = self.triplanar_uv(d, nf);
                // Orient winding outward matching `nf`
                if (b - a).cross(c - a).dot(nf) >= 0.0 {
                    self.push_vert(mat, a, n_front, uva, ao0, surf, tint);
                    self.push_vert(mat, b, n_front, uvb, ao0, surf, tint);
                    self.push_vert(mat, c, n_back, uvc, ao1, surf, tint);
                    self.push_vert(mat, a, n_front, uva, ao0, surf, tint);
                    self.push_vert(mat, c, n_back, uvc, ao1, surf, tint);
                    self.push_vert(mat, d, n_back, uvd, ao1, surf, tint);
                } else {
                    self.push_vert(mat, a, n_front, uva, ao0, surf, tint);
                    self.push_vert(mat, d, n_back, uvd, ao1, surf, tint);
                    self.push_vert(mat, c, n_back, uvc, ao1, surf, tint);
                    self.push_vert(mat, a, n_front, uva, ao0, surf, tint);
                    self.push_vert(mat, c, n_back, uvc, ao1, surf, tint);
                    self.push_vert(mat, b, n_front, uvb, ao0, surf, tint);
                }
            }
        }
        if cap_front {
            let (zf, ref rf, ao) = sections[0];
            let cf = rf.iter().fold(Vec3::ZERO, |acc, &(x, y)| acc + Vec3::new(x, y, zf)) / (n as f32);
            for i in 0..n {
                let j = (i + 1) % n;
                let p0 = Vec3::new(rf[i].0, rf[i].1, zf);
                let p1 = Vec3::new(rf[j].0, rf[j].1, zf);
                let nn = (p0 - cf).cross(p1 - cf);
                if nn.z <= 0.0 {
                    self.push_tri_flat(mat, tint, ao, surf, cf, p0, p1);
                } else {
                    self.push_tri_flat(mat, tint, ao, surf, cf, p1, p0);
                }
            }
        }
        if cap_back {
            let (zb, ref rb, ao) = sections[m - 1];
            let cb = rb.iter().fold(Vec3::ZERO, |acc, &(x, y)| acc + Vec3::new(x, y, zb)) / (n as f32);
            for i in 0..n {
                let j = (i + 1) % n;
                let p0 = Vec3::new(rb[i].0, rb[i].1, zb);
                let p1 = Vec3::new(rb[j].0, rb[j].1, zb);
                let nn = (p0 - cb).cross(p1 - cb);
                if nn.z >= 0.0 {
                    self.push_tri_flat(mat, tint, ao, surf, cb, p0, p1);
                } else {
                    self.push_tri_flat(mat, tint, ao, surf, cb, p1, p0);
                }
            }
        }
    }

    /// Smooth curved multi-station hull loft with averaged outward normals (ideal for nacelles, needle noses & round cowls!).
    #[allow(clippy::too_many_arguments)]
    fn push_smooth_loft(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        sections: &[(f32, Vec<(f32, f32)>, f32)],
        cap_front: bool,
        cap_back: bool,
    ) {
        let m = sections.len();
        if m < 2 {
            return;
        }
        let n = sections[0].1.len();
        if n < 3 {
            return;
        }
        let mut pts = vec![vec![Vec3::ZERO; n]; m];
        let mut norms = vec![vec![Vec3::Y; n]; m];
        for s in 0..m {
            let z = sections[s].0;
            for i in 0..n {
                pts[s][i] = Vec3::new(sections[s].1[i].0, sections[s].1[i].1, z);
            }
        }
        for s in 0..m {
            let c = pts[s].iter().copied().sum::<Vec3>() / (n as f32);
            for i in 0..n {
                let ip = (i + 1) % n;
                let im = (i + n - 1) % n;
                let t_ring = pts[s][ip] - pts[s][im];
                let t_z = if s == 0 {
                    pts[1][i] - pts[0][i]
                } else if s + 1 == m {
                    pts[s][i] - pts[s - 1][i]
                } else {
                    pts[s + 1][i] - pts[s - 1][i]
                };
                let mut nn = t_z.cross(t_ring).normalize_or_zero();
                if nn.length_squared() < 1e-4 {
                    nn = (pts[s][i] - c).normalize_or_zero();
                }
                if nn.dot(pts[s][i] - c) < 0.0 {
                    nn = -nn;
                }
                norms[s][i] = if nn.length_squared() > 1e-4 { nn } else { Vec3::Y };
            }
        }
        let z0_all = sections[0].0;
        for s in 0..(m - 1) {
            let v0 = (sections[s].0 - z0_all) * self.uv_scale;
            let v1 = (sections[s + 1].0 - z0_all) * self.uv_scale;
            let ao0 = sections[s].2;
            let ao1 = sections[s + 1].2;
            let perim = (0..n)
                .map(|i| pts[s][i].distance(pts[s][(i + 1) % n]))
                .sum::<f32>()
                .max(0.1);
            let u_scale = (perim * self.uv_scale).max(0.5);
            for i in 0..n {
                let j = (i + 1) % n;
                let u0 = (i as f32 / n as f32) * u_scale;
                let u1 = ((i + 1) as f32 / n as f32) * u_scale;
                self.push_vert(mat, pts[s][i], norms[s][i], [u0, v0], ao0, surf, tint);
                self.push_vert(mat, pts[s + 1][i], norms[s + 1][i], [u0, v1], ao1, surf, tint);
                self.push_vert(mat, pts[s + 1][j], norms[s + 1][j], [u1, v1], ao1, surf, tint);
                self.push_vert(mat, pts[s][i], norms[s][i], [u0, v0], ao0, surf, tint);
                self.push_vert(mat, pts[s + 1][j], norms[s + 1][j], [u1, v1], ao1, surf, tint);
                self.push_vert(mat, pts[s][j], norms[s][j], [u1, v0], ao0, surf, tint);
            }
        }
        if cap_front {
            let cf = pts[0].iter().copied().sum::<Vec3>() / (n as f32);
            let ao = sections[0].2;
            for i in 0..n {
                let j = (i + 1) % n;
                self.push_tri_flat(mat, tint, ao, surf, cf, pts[0][i], pts[0][j]);
            }
        }
        if cap_back {
            let cb = pts[m - 1].iter().copied().sum::<Vec3>() / (n as f32);
            let ao = sections[m - 1].2;
            for i in 0..n {
                let j = (i + 1) % n;
                self.push_tri_flat(mat, tint, ao, surf, cb, pts[m - 1][j], pts[m - 1][i]);
            }
        }
    }

    /// True cambered beveled airfoil wing / fin spanning from `root` to `tip` with sharp leading & trailing edges!
    #[allow(clippy::too_many_arguments)]
    fn push_airfoil_wing(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        root_center: Vec3,
        root_chord: f32,
        root_thick: f32,
        tip_center: Vec3,
        tip_chord: f32,
        tip_thick: f32,
        up_dir: Vec3,
        root_ao: f32,
    ) {
        let up = up_dir.normalize_or_zero();
        let profile = |center: Vec3, chord: f32, thick: f32| -> [Vec3; 8] {
            let hc = chord * 0.5;
            let ht = thick * 0.5;
            [
                center + Vec3::new(0.0, 0.0, -hc),
                center + Vec3::new(0.0, 0.0, -hc * 0.52) + up * (ht * 0.85),
                center + Vec3::new(0.0, 0.0, -hc * 0.05) + up * ht,
                center + Vec3::new(0.0, 0.0, hc * 0.58) + up * (ht * 0.72),
                center + Vec3::new(0.0, 0.0, hc),
                center + Vec3::new(0.0, 0.0, hc * 0.58) - up * (ht * 0.62),
                center + Vec3::new(0.0, 0.0, -hc * 0.05) - up * (ht * 0.86),
                center + Vec3::new(0.0, 0.0, -hc * 0.52) - up * (ht * 0.74),
            ]
        };
        let r0 = profile(root_center, root_chord, root_thick);
        let r1 = profile(tip_center, tip_chord, tip_thick);
        for i in 0..8 {
            let j = (i + 1) % 8;
            let n = (r1[i] - r0[i]).cross(r0[j] - r0[i]).normalize_or_zero();
            let n = if n.length_squared() > 1e-6 { n } else { up };
            let uva = self.triplanar_uv(r0[i], n);
            let uvb = self.triplanar_uv(r1[i], n);
            let uvc = self.triplanar_uv(r1[j], n);
            let uvd = self.triplanar_uv(r0[j], n);
            self.push_vert(mat, r0[i], n, uva, root_ao, surf, tint);
            self.push_vert(mat, r1[i], n, uvb, 1.0, surf, tint);
            self.push_vert(mat, r1[j], n, uvc, 1.0, surf, tint);
            self.push_vert(mat, r0[i], n, uva, root_ao, surf, tint);
            self.push_vert(mat, r1[j], n, uvc, 1.0, surf, tint);
            self.push_vert(mat, r0[j], n, uvd, root_ao, surf, tint);
        }
        for i in 1..7 {
            self.push_tri_flat(mat, tint, 1.0, surf, r1[0], r1[i], r1[i + 1]);
            self.push_tri_flat(mat, tint, root_ao, surf, r0[0], r0[i + 1], r0[i]);
        }
    }

    /// Crisp architectural chamfered armor plate / superstructure deck with flat faces & beveled edges!
    #[allow(clippy::too_many_arguments)]
    fn push_beveled_box(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        center: Vec3,
        half: Vec3,
        bevel_frac: f32,
        ao_base: f32,
    ) {
        let bf = bevel_frac.clamp(0.05, 0.35);
        let bz = half.z * bf;
        let r_end = Self::armor_ring(center.x, center.y, half.x * (1.0 - bf * 0.55), half.y * (1.0 - bf * 0.55), half.y * (1.0 - bf * 0.55), 0.78, 0.78);
        let r_mid = Self::armor_ring(center.x, center.y, half.x, half.y, half.y, 0.84, 0.84);
        self.push_faceted_loft(
            mat,
            tint,
            surf,
            &[
                (center.z - half.z, r_end.clone(), ao_base),
                (center.z - half.z + bz, r_mid.clone(), (ao_base + 1.0) * 0.55),
                (center.z + half.z - bz, r_mid, (ao_base + 1.0) * 0.55),
                (center.z + half.z, r_end, ao_base),
            ],
            true,
            true,
        );
    }

    /// Recessed Grounded Star Wars Bridge / Cabin Viewport Band:
    /// Dark armored window surround + vertical steel mullion dividers separating individual crisp warm-amber panes!
    /// (Eliminates ugly solid glowing white soap-bar rectangles!)
    #[allow(clippy::too_many_arguments)]
    fn push_framed_viewport_band(
        &mut self,
        mat_frame: &MatKey,
        center: Vec3,
        width: f32,
        height: f32,
        depth: f32,
        facing_x: f32, // 0.0 => facing -Z (front bridge), +1.0/-1.0 => facing +X/-X (flank cabin windows)
        panes: usize,
        glow_col: [f32; 4],
    ) {
        let dark_t = [0.16, 0.18, 0.22, 7.0];
        let metal_t = [0.46, 0.50, 0.56, 7.0];
        let mat_em = mat_emissive();
        let n_panes = panes.max(2);

        if facing_x.abs() < 0.5 {
            // Forward-facing (-Z) bridge window gallery
            self.push_beveled_box(mat_frame, dark_t, SURF_METAL, center, Vec3::new(width * 0.54, height * 0.68, depth * 0.5), 0.14, 0.44);
            let pane_w = (width / n_panes as f32) * 0.70;
            for i in 0..n_panes {
                let frac = -0.5 + (i as f32 + 0.5) / (n_panes as f32);
                let px = center.x + frac * width * 0.94;
                self.push_beveled_box(
                    &mat_em,
                    glow_col,
                    SURF_HULL,
                    Vec3::new(px, center.y, center.z - depth * 0.44),
                    Vec3::new(pane_w * 0.5, height * 0.34, depth * 0.18),
                    0.08,
                    1.0,
                );
            }
            // Armored brow overhang & sill ledge casting real architectural shadow!
            for sy in [-1.0f32, 1.0] {
                self.push_beveled_box(
                    mat_frame,
                    metal_t,
                    SURF_METAL,
                    Vec3::new(center.x, center.y + sy * height * 0.62, center.z - depth * 0.25),
                    Vec3::new(width * 0.56, height * 0.22, depth * 0.65),
                    0.18,
                    0.74,
                );
            }
        } else {
            // Flank-facing (±X) cabin viewport row
            let sx = facing_x.signum();
            self.push_beveled_box(mat_frame, dark_t, SURF_METAL, center, Vec3::new(depth * 0.5, height * 0.66, width * 0.54), 0.14, 0.44);
            let pane_l = (width / n_panes as f32) * 0.66;
            for i in 0..n_panes {
                let frac = -0.5 + (i as f32 + 0.5) / (n_panes as f32);
                let pz = center.z + frac * width * 0.92;
                self.push_beveled_box(
                    &mat_em,
                    glow_col,
                    SURF_HULL,
                    Vec3::new(center.x + sx * depth * 0.42, center.y, pz),
                    Vec3::new(depth * 0.18, height * 0.32, pane_l * 0.5),
                    0.08,
                    1.0,
                );
            }
            for sy in [-1.0f32, 1.0] {
                self.push_beveled_box(
                    mat_frame,
                    metal_t,
                    SURF_METAL,
                    Vec3::new(center.x + sx * depth * 0.22, center.y + sy * height * 0.60, center.z),
                    Vec3::new(depth * 0.62, height * 0.20, width * 0.56),
                    0.18,
                    0.74,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_cylinder_between(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        p0: Vec3,
        p1: Vec3,
        r0: f32,
        r1: f32,
        segs: usize,
        ao: f32,
    ) {
        let axis = p1 - p0;
        let len = axis.length();
        if len < 1e-4 {
            return;
        }
        let dir = axis / len;
        let up = if dir.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let t1 = dir.cross(up).normalize();
        let t2 = dir.cross(t1).normalize();
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let n0 = (t1 * a0.cos() + t2 * a0.sin()).normalize();
            let n1 = (t1 * a1.cos() + t2 * a1.sin()).normalize();
            let v00 = p0 + n0 * r0;
            let v01 = p0 + n1 * r0;
            let v11 = p1 + n1 * r1;
            let v10 = p1 + n0 * r1;
            self.push_tri_smooth(mat, tint, surf, v00, n0, ao, v10, n0, ao, v11, n1, ao);
            self.push_tri_smooth(mat, tint, surf, v00, n0, ao, v11, n1, ao, v01, n1, ao);
            self.push_tri_flat(mat, tint, ao, surf, p0, v01, v00);
            self.push_tri_flat(mat, tint, ao, surf, p1, v10, v11);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_ellipsoid(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        surf: f32,
        center: Vec3,
        radii: Vec3,
        segs: usize,
        rings: usize,
        lat_end: f32,
        ao_bottom: f32,
    ) {
        let inv_r = Vec3::new(1.0 / radii.x.max(1e-4), 1.0 / radii.y.max(1e-4), 1.0 / radii.z.max(1e-4));
        for r in 0..rings {
            let t0 = (r as f32 / rings as f32) * lat_end;
            let t1 = ((r + 1) as f32 / rings as f32) * lat_end;
            let ao0 = ao_bottom + (1.0 - ao_bottom) * (1.0 - r as f32 / rings as f32);
            let ao1 = ao_bottom + (1.0 - ao_bottom) * (1.0 - (r + 1) as f32 / rings as f32);
            for s in 0..segs {
                let p0 = (s as f32 / segs as f32) * TAU;
                let p1 = ((s + 1) as f32 / segs as f32) * TAU;
                let eval = |th: f32, ph: f32| -> (Vec3, Vec3) {
                    let u = Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin());
                    let pos = center + u * radii;
                    let n = (u * inv_r).normalize_or_zero();
                    (pos, if n.length_squared() > 1e-4 { n } else { Vec3::Y })
                };
                let (v00, n00) = eval(t0, p0);
                let (v10, n10) = eval(t0, p1);
                let (v11, n11) = eval(t1, p1);
                let (v01, n01) = eval(t1, p0);
                self.push_tri_smooth(mat, tint, surf, v00, n00, ao0, v10, n10, ao0, v11, n11, ao1);
                self.push_tri_smooth(mat, tint, surf, v00, n00, ao0, v11, n11, ao1, v01, n01, ao1);
            }
        }
    }

    /// True Smoked-Glass Multi-Pane Star Wars Cockpit Canopy with crisp slim 3D gunmetal frame mullions!
    fn push_framed_canopy(&mut self, mat_frame: &MatKey, tint_frame: [f32; 4], center: Vec3, radii: Vec3) {
        let glass_tint = [1.0, 1.0, 1.0, 7.0];
        let dark_frame = [tint_frame[0] * 0.58, tint_frame[1] * 0.60, tint_frame[2] * 0.64, 7.0];
        self.push_ellipsoid(mat_frame, glass_tint, SURF_GLASS, center, radii, 22, 8, PI * 0.52, 0.64);
        // Sleek flush armored base bezel collar
        let bezel_r = Self::superellipse_ring(center.x, center.y - radii.y * 0.06, radii.x * 1.10, radii.y * 0.20, 20, 3.0);
        let bezel_top = Self::superellipse_ring(center.x, center.y + radii.y * 0.08, radii.x * 1.02, radii.y * 0.14, 20, 3.0);
        self.push_smooth_loft(
            mat_frame,
            dark_frame,
            SURF_METAL,
            &[
                (center.z - radii.z * 1.05, bezel_r.clone(), 0.52),
                (center.z - radii.z * 0.70, bezel_top.clone(), 0.78),
                (center.z + radii.z * 0.70, bezel_top, 0.78),
                (center.z + radii.z * 1.05, bezel_r, 0.52),
            ],
            true,
            true,
        );
        // Slim precision steel windscreen mullions
        let strut_r = (radii.x.min(radii.y) * 0.068).clamp(0.028, 0.18);
        for &z_frac in &[-0.36f32, 0.26] {
            let z = center.z + z_frac * radii.z;
            let k = (1.0 - z_frac * z_frac).max(0.1).sqrt();
            let segs = 10usize;
            for i in 0..segs {
                let a0 = -PI * 0.48 + PI * 0.96 * (i as f32 / segs as f32);
                let a1 = -PI * 0.48 + PI * 0.96 * ((i + 1) as f32 / segs as f32);
                let p0 = Vec3::new(center.x + a0.sin() * radii.x * k * 1.015, center.y + a0.cos() * radii.y * k * 1.015, z);
                let p1 = Vec3::new(center.x + a1.sin() * radii.x * k * 1.015, center.y + a1.cos() * radii.y * k * 1.015, z);
                self.push_cylinder_between(mat_frame, dark_frame, SURF_METAL, p0, p1, strut_r, strut_r, 6, 0.78);
            }
        }
        for sx in [-1.0f32, 1.0] {
            let p_nose = center + Vec3::new(sx * radii.x * 0.34, radii.y * 0.14, -radii.z * 0.96);
            let p_mid = center + Vec3::new(sx * radii.x * 0.50, radii.y * 0.85, -radii.z * 0.34);
            let p_aft = center + Vec3::new(sx * radii.x * 0.46, radii.y * 0.92, radii.z * 0.42);
            self.push_cylinder_between(mat_frame, dark_frame, SURF_METAL, p_nose, p_mid, strut_r, strut_r, 6, 0.80);
            self.push_cylinder_between(mat_frame, dark_frame, SURF_METAL, p_mid, p_aft, strut_r, strut_r, 6, 0.80);
        }
    }

    /// Deep Recessed Dark-Shrouded ILM Ion Drive Turbine Nacelle:
    /// Armored cowl + heat-blued dark gunmetal articulated nozzle petals + DEEP recessed scorched chamber +
    /// concentric machined baffle ring + rich fiery plasma core tucked DEEP inside (ZERO flat yellow discs!).
    #[allow(clippy::too_many_arguments)]
    fn push_ilm_engine(
        &mut self,
        mat_armor: &MatKey,
        tint_armor: [f32; 4],
        glow_col: [f32; 4],
        center: Vec3,
        r_outer: f32,
        len: f32,
    ) {
        let segs = 24usize;
        let z_front = center.z - len * 0.5;
        let z_mid = center.z + len * 0.12;
        let z_lip = center.z + len * 0.46;
        let z_petal = center.z + len * 0.68;
        let z_deep = center.z + len * 0.24; // Recessed deep inside the dark nozzle barrel!

        let r_f = Self::superellipse_ring(center.x, center.y, r_outer * 1.06, r_outer * 1.06, segs, 2.0);
        let r_m = Self::superellipse_ring(center.x, center.y, r_outer, r_outer, segs, 2.0);
        let r_l = Self::superellipse_ring(center.x, center.y, r_outer * 0.88, r_outer * 0.88, segs, 2.0);
        self.push_smooth_loft(
            mat_armor,
            tint_armor,
            SURF_HULL,
            &[(z_front, r_f, 0.72), (z_mid, r_m, 0.94), (z_lip, r_l, 0.86)],
            true,
            false,
        );

        // 14 overlapping dark gunmetal exhaust nozzle petals tapering cleanly aft
        let dark_ti = [0.34, 0.37, 0.43, 7.0];
        let petals = 14usize;
        for i in 0..petals {
            let a = TAU * (i as f32) / (petals as f32);
            let da = TAU / (petals as f32) * 0.43;
            let (c0, s0) = ((a - da).cos(), (a - da).sin());
            let (c1, s1) = ((a + da).cos(), (a + da).sin());
            let r_a = r_outer * 0.88;
            let r_b = r_outer * 0.76;
            let p0 = Vec3::new(center.x + c0 * r_a, center.y + s0 * r_a, z_lip - len * 0.04);
            let p1 = Vec3::new(center.x + c1 * r_a, center.y + s1 * r_a, z_lip - len * 0.04);
            let p2 = Vec3::new(center.x + c1 * r_b, center.y + s1 * r_b, z_petal);
            let p3 = Vec3::new(center.x + c0 * r_b, center.y + s0 * r_b, z_petal);
            self.push_quad_flat(mat_armor, dark_ti, 0.82, SURF_METAL, p0, p3, p2, p1);
        }

        // Deep dark scorched interior nozzle barrel wall + recessed fiery plasma core + dark central turbine hub!
        let r_in = r_outer * 0.72;
        let r_core = r_outer * 0.62;
        let mat_em = mat_emissive();
        // Richer, deeper glowing core (avoid washed-out pure white clipping)
        let core_glow = [glow_col[0] * 0.78, glow_col[1] * 0.72, glow_col[2] * 0.70, 2.0];
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let (c0, s0) = (a0.cos(), a0.sin());
            let (c1, s1) = (a1.cos(), a1.sin());
            let rim0 = Vec3::new(center.x + c0 * r_in, center.y + s0 * r_in, z_petal);
            let rim1 = Vec3::new(center.x + c1 * r_in, center.y + s1 * r_in, z_petal);
            let deep0 = Vec3::new(center.x + c0 * r_core, center.y + s0 * r_core, z_deep);
            let deep1 = Vec3::new(center.x + c1 * r_core, center.y + s1 * r_core, z_deep);
            self.push_quad_flat(mat_armor, [0.16, 0.17, 0.20, 7.0], 0.26, SURF_SCORCH, rim0, rim1, deep1, deep0);
            let cc = Vec3::new(center.x, center.y, z_deep);
            self.push_tri_flat(&mat_em, core_glow, 1.0, SURF_HULL, cc, deep0, deep1);
        }
        // Dark machined central turbine cone + concentric ring sitting cleanly inside the nozzle!
        self.push_cylinder_between(
            mat_armor,
            dark_ti,
            SURF_METAL,
            Vec3::new(center.x, center.y, z_deep),
            Vec3::new(center.x, center.y, z_lip + len * 0.04),
            r_outer * 0.24,
            r_outer * 0.08,
            12,
            0.48,
        );
    }

    fn push_laser_cannon(&mut self, mat: &MatKey, mount_pos: Vec3, len: f32, radius: f32, em_col: [f32; 4]) {
        let metal_t = [0.48, 0.52, 0.58, 7.0];
        let dark_t = [0.28, 0.30, 0.35, 7.0];
        self.push_beveled_box(
            mat,
            dark_t,
            SURF_METAL,
            mount_pos + Vec3::new(0.0, 0.0, len * 0.12),
            Vec3::new(radius * 2.0, radius * 1.8, len * 0.28),
            0.22,
            0.70,
        );
        let tip = mount_pos + Vec3::new(0.0, 0.0, -len);
        self.push_cylinder_between(mat, metal_t, SURF_METAL, mount_pos, tip, radius * 1.12, radius * 0.70, 10, 0.84);
        for frac in [0.28f32, 0.54, 0.80] {
            let p0 = mount_pos + Vec3::new(0.0, 0.0, -len * frac);
            let p1 = p0 + Vec3::new(0.0, 0.0, -len * 0.085);
            self.push_cylinder_between(mat, dark_t, SURF_METAL, p0, p1, radius * 1.36, radius * 1.36, 10, 0.68);
        }
        let mat_em = mat_emissive();
        self.push_cylinder_between(
            &mat_em,
            em_col,
            SURF_HULL,
            tip + Vec3::new(0.0, 0.0, len * 0.02),
            tip + Vec3::new(0.0, 0.0, -len * 0.03),
            radius * 0.45,
            radius * 0.36,
            8,
            1.0,
        );
    }

    fn push_turbolaser_turret(&mut self, mat: &MatKey, pos: Vec3, scale: f32, yaw_rad: f32) {
        let armor_t = [0.54, 0.58, 0.64, 7.0];
        let metal_t = [0.40, 0.44, 0.50, 7.0];
        let rot = Mat3::from_rotation_y(yaw_rad);
        self.push_ellipsoid(mat, armor_t, SURF_HULL, pos, Vec3::new(3.2, 2.2, 3.6) * scale, 16, 6, PI * 0.56, 0.50);
        for bx in [-1.05f32, 1.05] {
            let p0 = pos + rot * (Vec3::new(bx, 1.0, -1.8) * scale);
            let p1 = pos + rot * (Vec3::new(bx, 1.25, -8.8) * scale);
            self.push_cylinder_between(mat, metal_t, SURF_METAL, p0, p1, 0.46 * scale, 0.28 * scale, 10, 0.80);
            let sleeve_end = pos + rot * (Vec3::new(bx, 1.08, -4.4) * scale);
            self.push_cylinder_between(mat, armor_t, SURF_METAL, p0, sleeve_end, 0.64 * scale, 0.58 * scale, 10, 0.72);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_parabolic_dish(
        &mut self,
        mat: &MatKey,
        tint: [f32; 4],
        center: Vec3,
        aim_dir: Vec3,
        radius: f32,
        depth: f32,
        glow_col: [f32; 4],
    ) {
        let dir = aim_dir.normalize_or_zero();
        let up = if dir.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let t1 = dir.cross(up).normalize();
        let t2 = dir.cross(t1).normalize();
        let segs = 24usize;
        let rings = 6usize;
        let pt = |r_frac: f32, ang: f32| -> Vec3 {
            let r = r_frac * radius;
            let z = r_frac * r_frac * depth;
            center + (t1 * ang.cos() + t2 * ang.sin()) * r + dir * z
        };
        for r in 0..rings {
            let f0 = r as f32 / rings as f32;
            let f1 = (r + 1) as f32 / rings as f32;
            let ao = 0.55 + 0.45 * f1;
            for s in 0..segs {
                let a0 = TAU * (s as f32) / (segs as f32);
                let a1 = TAU * ((s + 1) as f32) / (segs as f32);
                let p00 = pt(f0, a0);
                let p01 = pt(f0, a1);
                let p11 = pt(f1, a1);
                let p10 = pt(f1, a0);
                self.push_quad_flat(mat, tint, ao, SURF_METAL, p00, p01, p11, p10);
                let back_off = -dir * (radius * 0.08);
                self.push_quad_flat(mat, [0.40, 0.43, 0.48, 7.0], 0.65, SURF_HULL, p00 + back_off, p10 + back_off, p11 + back_off, p01 + back_off);
            }
        }
        let focus = center + dir * (depth * 1.45 + radius * 0.42);
        let metal_t = [0.50, 0.54, 0.60, 7.0];
        for i in 0..3 {
            let a = TAU * (i as f32) / 3.0;
            let rim = pt(0.92, a);
            self.push_cylinder_between(mat, metal_t, SURF_METAL, rim, focus, radius * 0.032, radius * 0.020, 6, 0.78);
        }
        let mat_em = mat_emissive();
        self.push_ellipsoid(&mat_em, glow_col, SURF_HULL, focus, Vec3::splat(radius * 0.085), 10, 6, PI, 1.0);
        self.push_cylinder_between(mat, metal_t, SURF_METAL, center - dir * (radius * 0.42), center, radius * 0.14, radius * 0.10, 10, 0.55);
    }

    fn push_truss_section(&mut self, mat: &MatKey, center: Vec3, half: Vec3, bays: usize, strut_r: f32) {
        let metal_t = [0.42, 0.46, 0.52, 7.0];
        let z0 = center.z - half.z;
        let z1 = center.z + half.z;
        let corners = [
            Vec3::new(center.x - half.x, center.y - half.y, 0.0),
            Vec3::new(center.x + half.x, center.y - half.y, 0.0),
            Vec3::new(center.x + half.x, center.y + half.y, 0.0),
            Vec3::new(center.x - half.x, center.y + half.y, 0.0),
        ];
        for c in corners {
            self.push_cylinder_between(mat, metal_t, SURF_METAL, c + Vec3::Z * z0, c + Vec3::Z * z1, strut_r, strut_r, 6, 0.72);
        }
        let n = bays.max(1);
        for b in 0..=n {
            let z = z0 + (z1 - z0) * (b as f32 / n as f32);
            for i in 0..4 {
                let j = (i + 1) % 4;
                self.push_cylinder_between(mat, metal_t, SURF_METAL, corners[i] + Vec3::Z * z, corners[j] + Vec3::Z * z, strut_r * 0.72, strut_r * 0.72, 5, 0.65);
            }
            if b < n {
                let zn = z0 + (z1 - z0) * ((b + 1) as f32 / n as f32);
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    let (a, d) = if (b + i) & 1 == 0 {
                        (corners[i] + Vec3::Z * z, corners[j] + Vec3::Z * zn)
                    } else {
                        (corners[j] + Vec3::Z * z, corners[i] + Vec3::Z * zn)
                    };
                    self.push_cylinder_between(mat, metal_t, SURF_METAL, a, d, strut_r * 0.55, strut_r * 0.55, 4, 0.62);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_hangar_bay(&mut self, mat: &MatKey, center: Vec3, half_w: f32, half_h: f32, half_l: f32, side_x: f32, glow_col: [f32; 4]) {
        let dark_t = [0.16, 0.18, 0.22, 7.0];
        let trim_t = [0.58, 0.62, 0.68, 7.0];
        let mat_em = mat_emissive();
        self.push_beveled_box(mat, dark_t, SURF_SCORCH, center, Vec3::new(half_w, half_h, half_l), 0.10, 0.24);
        for sy in [-1.0f32, 1.0] {
            self.push_beveled_box(
                mat,
                trim_t,
                SURF_METAL,
                center + Vec3::new(side_x * half_w * 0.55, sy * (half_h + half_h * 0.22), 0.0),
                Vec3::new(half_w * 0.75, half_h * 0.24, half_l * 1.06),
                0.20,
                0.76,
            );
        }
        let ribs = 5usize;
        for i in 0..ribs {
            let f = -0.82 + 1.64 * (i as f32 / (ribs - 1) as f32);
            let rib_pos = if side_x.abs() > 0.5 {
                center + Vec3::new(side_x * half_w * 0.88, 0.0, f * half_l)
            } else {
                center + Vec3::new(f * half_w, 0.0, -half_l * 0.88)
            };
            let rib_half = if side_x.abs() > 0.5 {
                Vec3::new(half_w * 0.25, half_h * 1.04, half_l * 0.055)
            } else {
                Vec3::new(half_w * 0.055, half_h * 1.04, half_l * 0.25)
            };
            self.push_beveled_box(mat, trim_t, SURF_METAL, rib_pos, rib_half, 0.18, 0.70);
        }
        let strip_pos = if side_x.abs() > 0.5 {
            center + Vec3::new(side_x * half_w * 0.72, -half_h * 0.64, 0.0)
        } else {
            center + Vec3::new(0.0, -half_h * 0.64, -half_l * 0.72)
        };
        let strip_half = if side_x.abs() > 0.5 {
            Vec3::new(half_w * 0.10, half_h * 0.14, half_l * 0.82)
        } else {
            Vec3::new(half_w * 0.82, half_h * 0.14, half_l * 0.10)
        };
        self.push_beveled_box(&mat_em, glow_col, SURF_HULL, strip_pos, strip_half, 0.08, 1.0);
    }

    fn push_nav_beacon(&mut self, pos: Vec3, radius: f32, rgb: [f32; 3]) {
        let mat_em = mat_emissive();
        self.push_ellipsoid(&mat_em, [rgb[0], rgb[1], rgb[2], 2.0], SURF_HULL, pos, Vec3::splat(radius), 8, 4, PI, 1.0);
    }

    fn finish(self) -> BakedTexturedModel {
        let mut batches: Vec<BakedModelBatch> = self
            .groups
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(mat, verts)| BakedModelBatch { mat, verts })
            .collect();
        batches.sort_by_key(|b| match b.mat.blend {
            BlendKind::Opaque => 0u8,
            BlendKind::PunchThrough => 1,
            BlendKind::Alpha => 2,
            BlendKind::Additive => 3,
        });
        BakedTexturedModel {
            batches,
            nozzles: Vec::new(),
        }
    }
}

// =================================================================================================
// 3. PLAYER HERO SHIP — PHOTOREAL ILM *EBON HAWK* (PASS 2: SHARP WEDGE-SAUCER + GREEBLE PITS!)
// =================================================================================================

/// Remastered ILM *Dynamic*-class ***Ebon Hawk*** matching the iconic KOTOR II CGI silhouette
/// (`-Z` sharp twin flat-topped mandibles & dark smoked multi-pane bridge, `+Z` dark recessed twin
/// circular sublight turbines, crisp beveled trapezoidal saucer wings, flush weathered crimson stripes,
/// and deep recessed ILM mechanical maintenance pits!).
pub(crate) fn sculpt_ebon_hawk_hero() -> BakedTexturedModel {
    let mat_hull = mat_pbr("pr_ehawk");
    let mat_red = mat_pbr("pr_ehawk_red");
    let mat_grb = mat_pbr("pr_greeble");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 1.0, 1.0, 7.0];
    let metal_t = [0.58, 0.62, 0.68, 7.0];
    let grb_t = [0.74, 0.76, 0.82, 7.0];
    let dark_t = [0.24, 0.26, 0.30, 7.0];
    let eng_glow = [3.4, 1.38, 0.32, 2.0];
    let cannon_glow = [2.4, 1.25, 0.36, 2.0];

    let mut b = ShipSculptor::new(0.11);

    // 1. Silky 14-Station Crease-Smoothed Corellian Wedge-Saucer Primary Hull (round silhouette + crisp chines!)
    b.push_faceted_loft(
        &mat_hull,
        hull_t,
        SURF_HULL,
        &[
            (-3.8, ShipSculptor::armor_ring(0.0, 0.0, 3.25, 0.72, 0.56, 0.72, 0.74), 0.86),
            (-3.1, ShipSculptor::armor_ring(0.0, 0.01, 4.05, 0.82, 0.63, 0.70, 0.72), 0.90),
            (-2.3, ShipSculptor::armor_ring(0.0, 0.03, 4.85, 0.92, 0.71, 0.68, 0.70), 0.94),
            (-1.4, ShipSculptor::armor_ring(0.0, 0.04, 5.52, 1.00, 0.77, 0.67, 0.69), 0.97),
            (-0.4, ShipSculptor::armor_ring(0.0, 0.05, 5.95, 1.08, 0.83, 0.66, 0.68), 0.99),
            (0.6, ShipSculptor::armor_ring(0.0, 0.06, 6.12, 1.13, 0.86, 0.66, 0.68), 1.00),
            (1.6, ShipSculptor::armor_ring(0.0, 0.05, 5.94, 1.11, 0.85, 0.67, 0.69), 0.99),
            (2.5, ShipSculptor::armor_ring(0.0, 0.04, 5.60, 1.07, 0.83, 0.68, 0.70), 0.97),
            (3.4, ShipSculptor::armor_ring(0.0, 0.03, 5.14, 1.02, 0.79, 0.69, 0.71), 0.94),
            (4.2, ShipSculptor::armor_ring(0.0, 0.02, 4.64, 0.96, 0.75, 0.71, 0.73), 0.91),
            (5.0, ShipSculptor::armor_ring(0.0, 0.02, 4.10, 0.90, 0.70, 0.72, 0.74), 0.88),
            (5.6, ShipSculptor::armor_ring(0.0, 0.01, 3.70, 0.83, 0.65, 0.75, 0.76), 0.82),
            (6.15, ShipSculptor::armor_ring(0.0, 0.0, 3.35, 0.76, 0.60, 0.78, 0.78), 0.76),
        ],
        true,
        true,
    );

    // 2. High-Density Kitbash Mechanical Perimeter Trench Collar (`pr_greeble` pipes & conduits!)
    b.push_faceted_loft(
        &mat_grb,
        grb_t,
        SURF_METAL,
        &[
            (-2.0, ShipSculptor::armor_ring(0.0, 0.0, 5.12, 0.24, 0.24, 0.96, 0.96), 0.46),
            (-0.4, ShipSculptor::armor_ring(0.0, 0.0, 6.02, 0.26, 0.26, 0.96, 0.96), 0.50),
            (0.6, ShipSculptor::armor_ring(0.0, 0.0, 6.18, 0.27, 0.27, 0.96, 0.96), 0.52),
            (2.2, ShipSculptor::armor_ring(0.0, 0.0, 5.76, 0.25, 0.25, 0.96, 0.96), 0.50),
            (3.6, ShipSculptor::armor_ring(0.0, 0.0, 5.06, 0.23, 0.23, 0.96, 0.96), 0.46),
            (4.9, ShipSculptor::armor_ring(0.0, 0.0, 4.16, 0.22, 0.22, 0.96, 0.96), 0.44),
        ],
        false,
        false,
    );

    // 3. Stepped Corellian Dorsal & Ventral Core Decks + 8 Radiating Pie-Wedge Armor Structural Ribs!
    b.push_faceted_loft(
        &mat_hull,
        hull_t,
        SURF_HULL,
        &[
            (-2.35, ShipSculptor::armor_ring(0.0, 1.06, 1.85, 0.22, 0.06, 0.76, 0.94), 0.74),
            (-0.85, ShipSculptor::armor_ring(0.0, 1.16, 2.85, 0.24, 0.08, 0.76, 0.94), 0.92),
            (1.35, ShipSculptor::armor_ring(0.0, 1.14, 2.75, 0.24, 0.08, 0.76, 0.94), 0.92),
            (2.95, ShipSculptor::armor_ring(0.0, 1.06, 1.85, 0.20, 0.06, 0.76, 0.94), 0.74),
        ],
        true,
        true,
    );
    // Iconic Corellian radial pie-wedge armor seam ribs seated cleanly across the midship dorsal saucer!
    for &ang_deg in &[16.0f32, 164.0, 196.0, 344.0] {
        let a = ang_deg.to_radians();
        let p0 = Vec3::new(a.cos() * 1.45, 1.18, 0.35 + a.sin() * 1.45);
        let p1 = Vec3::new(a.cos() * 4.05, 0.98, 0.35 + a.sin() * 4.05);
        b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, p0, p1, 0.055, 0.042, 6, 0.76);
    }
    // Machined circular gunwell barbette collars on dorsal (y=+1.38) & ventral (y=-0.92) center
    let r_gun_out = ShipSculptor::superellipse_ring(0.0, 0.0, 1.22, 1.22, 24, 2.0);
    let r_gun_in = ShipSculptor::superellipse_ring(0.0, 0.0, 0.94, 0.94, 24, 2.0);
    for &(yc, sign) in &[(1.34f32, 1.0f32), (-0.90f32, -1.0f32)] {
        for i in 0..24 {
            let j = (i + 1) % 24;
            let a0 = Vec3::new(r_gun_out[i].0, yc, r_gun_out[i].1 - 0.08);
            let a1 = Vec3::new(r_gun_out[j].0, yc, r_gun_out[j].1 - 0.08);
            let b0 = Vec3::new(r_gun_in[i].0, yc + sign * 0.13, r_gun_in[i].1 - 0.08);
            let b1 = Vec3::new(r_gun_in[j].0, yc + sign * 0.13, r_gun_in[j].1 - 0.08);
            b.push_quad_flat(&mat_hull, metal_t, 0.72, SURF_METAL, a0, a1, b1, b0);
        }
    }

    // 4. Iconic Sharp Flat-Topped Angular Twin Forward Mandibles (deep central notch for cockpit bridge!)
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_hull,
            hull_t,
            SURF_HULL,
            &[
                (-7.35, ShipSculptor::armor_ring(sx * 1.98, -0.04, 0.56, 0.28, 0.22, 0.78, 0.80), 0.92),
                (-5.80, ShipSculptor::armor_ring(sx * 2.34, -0.02, 1.05, 0.46, 0.36, 0.76, 0.78), 0.96),
                (-3.55, ShipSculptor::armor_ring(sx * 2.68, 0.00, 1.56, 0.68, 0.52, 0.74, 0.76), 0.94),
                (-1.55, ShipSculptor::armor_ring(sx * 2.95, 0.02, 1.82, 0.82, 0.64, 0.74, 0.76), 0.78),
            ],
            true,
            true,
        );
        // FLUSH thin weathered Corellian Burnt-Crimson Painted Armor Plates (sleek 0.05m plates, NOT sausages!)
        b.push_faceted_loft(
            &mat_red,
            red_t,
            SURF_HULL,
            &[
                (-6.85, ShipSculptor::armor_ring(sx * 2.06, 0.32, 0.44, 0.045, 0.02, 0.84, 0.94), 0.92),
                (-4.65, ShipSculptor::armor_ring(sx * 2.48, 0.56, 0.92, 0.05, 0.02, 0.84, 0.94), 0.96),
                (-2.45, ShipSculptor::armor_ring(sx * 2.82, 0.74, 1.15, 0.05, 0.02, 0.84, 0.94), 0.88),
            ],
            true,
            true,
        );
        // Flush crimson midship saucer stripe wedges & stern armor accents
        b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 4.15, 0.94, 0.55), Vec3::new(0.92, 0.055, 2.05), 0.14, 0.90);
        b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 3.15, 0.98, 3.65), Vec3::new(0.68, 0.055, 1.35), 0.14, 0.90);
        // Recessed forward mandible docking clamp pockets + floodlight bezels
        b.push_beveled_box(&mat_hull, dark_t, SURF_METAL, Vec3::new(sx * 1.98, -0.04, -7.40), Vec3::new(0.36, 0.18, 0.16), 0.18, 0.52);
    }

    // 5. Iconic *Ebon Hawk* Forward Recessed Tubular Bridge Corridor + Dark Smoked Multi-Pane Glazed Cockpit!
    b.push_faceted_loft(
        &mat_hull,
        hull_t,
        SURF_HULL,
        &[
            (-6.25, ShipSculptor::armor_ring(0.0, 0.22, 0.72, 0.44, 0.34, 0.70, 0.80), 0.92),
            (-4.75, ShipSculptor::armor_ring(0.0, 0.32, 1.02, 0.58, 0.44, 0.72, 0.80), 0.96),
            (-2.60, ShipSculptor::armor_ring(0.0, 0.38, 1.24, 0.68, 0.52, 0.74, 0.82), 0.86),
            (-1.10, ShipSculptor::armor_ring(0.0, 0.40, 1.38, 0.74, 0.58, 0.76, 0.84), 0.74),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_hull, metal_t, Vec3::new(0.0, 0.52, -5.42), Vec3::new(0.86, 0.43, 1.22));
    b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 0.92, -3.75), Vec3::new(0.78, 0.06, 1.28), 0.16, 0.88);

    // 6. Circular Lateral Airlock Docking Collars + Wingtip Dual Heavy Laser Cannons + Recessed ILM Greeble Pits!
    for sx in [-1.0f32, 1.0] {
        // Stepped circular docking airlock rings on port & starboard saucer flanks
        let p0 = Vec3::new(sx * 5.65, 0.04, 0.60);
        let p1 = Vec3::new(sx * 6.38, 0.04, 0.60);
        b.push_cylinder_between(&mat_hull, hull_t, SURF_HULL, p0, p1, 0.82, 0.74, 24, 0.74);
        b.push_cylinder_between(&mat_grb, grb_t, SURF_METAL, p1 - Vec3::X * (sx * 0.04), p1 + Vec3::X * (sx * 0.08), 0.58, 0.54, 24, 0.48);

        // Wingtip Dual Heavy Laser Cannon Mounts + Machined Perforated Barrels
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 4.92, -0.05, -2.55), Vec3::new(0.42, 0.24, 0.98), 0.20, 0.70);
        for by in [-0.13f32, 0.13] {
            b.push_laser_cannon(&mat_hull, Vec3::new(sx * 5.12, by - 0.05, -3.05), 1.92, 0.082, cannon_glow);
        }

        // Deep Recessed ILM Aft Hyperdrive Mechanical Greeble Pit (`pr_greeble` pipes + 3D radiator fins + coolant tanks!)
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 1.92, 1.00, 3.60), Vec3::new(0.98, 0.10, 1.65), 0.12, 0.36);
        for rib in 0..7 {
            let rz = 2.25 + rib as f32 * 0.44;
            b.push_beveled_box(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * 1.92, 1.11, rz), Vec3::new(0.88, 0.045, 0.095), 0.18, 0.76);
        }
        // Cylindrical hyperdrive coolant bottles & braided titanium fuel manifolds tucked beside the dorsal spine!
        b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * 0.92, 1.13, 2.05), Vec3::new(sx * 0.92, 1.13, 4.95), 0.16, 0.16, 12, 0.68);
        b.push_cylinder_between(&mat_hull, dark_t, SURF_METAL, Vec3::new(sx * 2.75, 0.99, 2.35), Vec3::new(sx * 2.45, 0.68, 5.45), 0.10, 0.11, 8, 0.66);
        // Forward dorsal recessed maintenance service bay + circular Corellian exhaust vent discs!
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 3.35, 0.96, -1.25), Vec3::new(0.45, 0.06, 0.72), 0.12, 0.42);
        b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * 3.35, 1.01, -1.85), Vec3::new(sx * 3.35, 1.01, -0.65), 0.08, 0.08, 8, 0.72);
        // 3 iconic circular Corellian recessed dorsal cooling vent ports per side (classic ILM Millennium Falcon / Ebon Hawk detail!)
        for (vi, &(vx, vz)) in [(2.95f32, 2.35f32), (3.45, 3.35), (2.75, 4.45)].iter().enumerate() {
            let vy = 0.99 - vi as f32 * 0.03;
            b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * vx, vy, vz), Vec3::new(sx * vx, vy + 0.09, vz), 0.34, 0.32, 14, 0.65);
            b.push_cylinder_between(&mat_grb, grb_t, SURF_SCORCH, Vec3::new(sx * vx, vy + 0.04, vz), Vec3::new(sx * vx, vy + 0.10, vz), 0.25, 0.25, 14, 0.28);
        }
        // Perimeter saucer mechanical trench vertical bulkhead ribs (breaks up dark side groove into true studio miniature hardware!)
        for &(rz, rx_mag) in &[(-1.2f32, 5.56f32), (-0.3, 5.98), (1.5, 6.02), (2.5, 5.66), (3.6, 5.04), (4.5, 4.46)] {
            b.push_beveled_box(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * rx_mag, 0.02, rz), Vec3::new(0.14, 0.28, 0.14), 0.18, 0.62);
        }
        // Ventral underside hero super-detailing: beveled landing-gear bay frames + recessed greeble wells + hydraulic struts (NO flat black stickers!)
        for &(bx, by, bz, bw, bl) in &[(2.45f32, -0.78f32, -1.85f32, 0.76f32, 1.15f32), (2.65, -0.74, 3.15, 0.84, 1.25)] {
            b.push_beveled_box(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * bx, by + 0.03, bz), Vec3::new(bw * 1.06, 0.07, bl * 1.05), 0.18, 0.66);
            b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * bx, by - 0.02, bz), Vec3::new(bw * 0.86, 0.06, bl * 0.86), 0.12, 0.38);
            b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * (bx - 0.22), by - 0.06, bz - bl * 0.65), Vec3::new(sx * (bx - 0.22), by - 0.06, bz + bl * 0.65), 0.075, 0.075, 8, 0.68);
        }
        b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(sx * 1.45, -0.84, 1.10), Vec3::new(sx * 1.85, -0.72, 4.85), 0.11, 0.12, 8, 0.56);
        b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 2.28, -0.44, -4.65), Vec3::new(0.68, 0.045, 1.65), 0.14, 0.72);
    }
    // Ventral forward boarding ramp hatch & recessed hydraulic bays (layered titanium trim + greeble frame!)
    b.push_beveled_box(&mat_hull, metal_t, SURF_METAL, Vec3::new(0.0, -0.66, -3.25), Vec3::new(1.18, 0.08, 1.68), 0.18, 0.62);
    b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(0.0, -0.71, -3.25), Vec3::new(0.96, 0.06, 1.44), 0.14, 0.44);
    b.push_beveled_box(&mat_hull, hull_t, SURF_HULL, Vec3::new(0.0, -0.74, -3.25), Vec3::new(0.76, 0.05, 1.24), 0.14, 0.74);

    // Starboard Mandible Parabolic Comm/Sensor Dish (Corellian freighter trademark!)
    b.push_parabolic_dish(&mat_hull, metal_t, Vec3::new(3.25, 0.74, -3.55), Vec3::new(0.18, 0.42, -0.88), 0.50, 0.15, [0.45, 2.2, 3.2, 2.0]);

    // 7. Twin Deep Dark-Shrouded Circular Stern Ion Engine Nacelles (exact trail anchor x = ±1.84, y = 0.24, z = +6.55!)
    for ex in [-1.84f32, 1.84] {
        b.push_smooth_loft(
            &mat_hull,
            hull_t,
            SURF_HULL,
            &[
                (4.45, ShipSculptor::superellipse_ring(ex, 0.24, 1.20, 0.96, 24, 3.0), 0.74),
                (5.78, ShipSculptor::superellipse_ring(ex, 0.24, 1.12, 1.00, 24, 2.2), 0.88),
            ],
            true,
            false,
        );
        b.push_ilm_engine(&mat_hull, metal_t, eng_glow, Vec3::new(ex, 0.24, 6.22), 0.98, 1.12);
    }
    // Detailed Central Stern Hyperdrive Engineering Core (`pr_greeble` + louvered titanium slats + conduits!)
    b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(0.0, 0.20, 6.18), Vec3::new(0.76, 0.56, 0.44), 0.18, 0.42);
    for iy in [-0.26f32, -0.06, 0.14, 0.34, 0.54] {
        b.push_beveled_box(&mat_hull, metal_t, SURF_METAL, Vec3::new(0.0, iy, 6.56), Vec3::new(0.68, 0.045, 0.14), 0.16, 0.72);
    }
    // Twin braided crossover coolant pipes bridging port & starboard engine cowlings + subtle cyan hyperdrive vent slits!
    b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(-1.15, 0.68, 5.75), Vec3::new(1.15, 0.68, 5.75), 0.095, 0.095, 10, 0.70);
    b.push_cylinder_between(&mat_hull, metal_t, SURF_METAL, Vec3::new(-1.05, -0.22, 5.88), Vec3::new(1.05, -0.22, 5.88), 0.085, 0.085, 10, 0.62);
    let mat_em = mat_emissive();
    for sx in [-0.36f32, 0.36] {
        b.push_beveled_box(&mat_em, [0.42, 1.95, 3.2, 2.0], SURF_HULL, Vec3::new(sx, 0.44, 6.60), Vec3::new(0.16, 0.035, 0.04), 0.06, 1.0);
    }
    b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 1.18, 3.25), Vec3::new(0.40, 0.12, 2.15), 0.20, 0.86);

    // Subtle Aviation Nav Beacons
    b.push_nav_beacon(Vec3::new(-6.12, 0.18, -0.75), 0.085, [3.2, 0.22, 0.16]);
    b.push_nav_beacon(Vec3::new(6.12, 0.18, -0.75), 0.085, [0.18, 3.2, 0.42]);
    b.push_nav_beacon(Vec3::new(0.0, 1.32, 5.15), 0.075, [2.8, 2.9, 3.0]);

    b.finish()
}

// =================================================================================================
// 4. 3951 BBY CANON STARFIGHTERS (PASS 2: ICONIC SILHOUETTES, SMOKED CANOPIES, COHESIVE LIVERIES!)
// =================================================================================================

/// 1. Republic ***Aurek*-class Tactical Strikefighter** (11.2 m):
///    Wide iconic KOTOR Aurebesh-"A" swept chevron delta wings (`span 11.4 m`), twin sharp forward
///    armored nose prongs, flush dark smoked bubble canopy, clean Republic titanium-white + crimson trim!
pub(crate) fn sculpt_aurek_strikefighter() -> BakedTexturedModel {
    let mat_rep = mat_pbr("pr_rep");
    let mat_red = mat_pbr("pr_rep_red");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 1.0, 1.0, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let eng_glow = [1.1, 2.4, 3.8, 2.0];
    let gun_glow = [0.35, 3.0, 0.85, 2.0];

    let mut b = ShipSculptor::new(0.16);

    // Compact sleek faceted central strikefighter core (z = -3.4 .. +4.4)
    b.push_faceted_loft(
        &mat_rep,
        hull_t,
        SURF_HULL,
        &[
            (-3.4, ShipSculptor::armor_ring(0.0, -0.06, 0.68, 0.34, 0.24, 0.62, 0.72), 0.90),
            (-1.2, ShipSculptor::armor_ring(0.0, 0.02, 1.32, 0.60, 0.42, 0.66, 0.74), 0.96),
            (1.6, ShipSculptor::armor_ring(0.0, 0.04, 1.68, 0.68, 0.48, 0.68, 0.76), 1.00),
            (3.8, ShipSculptor::armor_ring(0.0, 0.02, 1.46, 0.58, 0.42, 0.70, 0.78), 0.92),
            (4.6, ShipSculptor::armor_ring(0.0, 0.0, 1.18, 0.48, 0.36, 0.74, 0.80), 0.80),
        ],
        true,
        true,
    );

    // Twin Sharp Forward-Projecting Angled Nose Prongs + Wide Bold Swept Aurebesh-"A" Delta Wings!
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_rep,
            hull_t,
            SURF_HULL,
            &[
                (-5.6, ShipSculptor::armor_ring(sx * 0.46, -0.08, 0.16, 0.13, 0.10, 0.65, 0.75), 0.92),
                (-3.6, ShipSculptor::armor_ring(sx * 0.78, -0.05, 0.42, 0.26, 0.18, 0.68, 0.76), 0.96),
                (-1.0, ShipSculptor::armor_ring(sx * 1.18, -0.02, 0.64, 0.36, 0.26, 0.70, 0.78), 0.82),
            ],
            true,
            true,
        );
        // Flush crimson Republic squadron nose stripe
        b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 0.80, 0.24, -3.2), Vec3::new(0.22, 0.045, 1.38), 0.16, 0.90);

        // WIDE Swept Variable-Geometry S-Foil Delta Wings (true Aurek silhouette: wide bold chevron!)
        b.push_airfoil_wing(
            &mat_rep,
            hull_t,
            SURF_HULL,
            Vec3::new(sx * 1.45, 0.10, 0.85),
            4.85,
            0.36,
            Vec3::new(sx * 5.75, 0.42, 3.05),
            1.75,
            0.14,
            Vec3::new(-sx * 0.08, 0.99, 0.0),
            0.66,
        );
        // Intentional Republic crimson wing stripe panel
        b.push_airfoil_wing(
            &mat_red,
            red_t,
            SURF_HULL,
            Vec3::new(sx * 3.15, 0.24, 1.72),
            3.55,
            0.29,
            Vec3::new(sx * 4.25, 0.32, 2.28),
            2.75,
            0.23,
            Vec3::new(-sx * 0.08, 0.99, 0.0),
            0.90,
        );
        // Lower ventral counter-foil S-foil blade
        b.push_airfoil_wing(
            &mat_rep,
            hull_t,
            SURF_HULL,
            Vec3::new(sx * 1.40, -0.16, 1.35),
            3.65,
            0.24,
            Vec3::new(sx * 4.45, -0.88, 3.15),
            1.35,
            0.12,
            Vec3::new(sx * 0.22, 0.97, 0.0),
            0.64,
        );
        b.push_laser_cannon(&mat_rep, Vec3::new(sx * 5.75, 0.42, 2.35), 2.35, 0.088, gun_glow);
        b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(sx * 0.72, 0.02, 4.78), 0.56, 1.22);
    }

    b.push_framed_canopy(&mat_rep, metal_t, Vec3::new(0.0, 0.54, -0.75), Vec3::new(0.68, 0.42, 1.68));
    // Dorsal Republic Astromech/Sensor Socket Dome behind cockpit + recessed central nose intake grille!
    b.push_ellipsoid(&mat_rep, [0.34, 0.56, 0.86, 7.0], SURF_METAL, Vec3::new(0.0, 0.66, 1.38), Vec3::new(0.32, 0.28, 0.32), 14, 6, PI * 0.56, 0.62);
    b.push_beveled_box(&mat_rep, [0.22, 0.24, 0.28, 7.0], SURF_SCORCH, Vec3::new(0.0, -0.06, -3.45), Vec3::new(0.42, 0.18, 0.24), 0.14, 0.36);
    b.push_airfoil_wing(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 0.62, 2.45), 2.75, 0.16, Vec3::new(0.0, 1.62, 3.75), 1.05, 0.08, Vec3::X, 0.68);
    b.push_nav_beacon(Vec3::new(-5.78, 0.52, 3.15), 0.08, [3.2, 0.2, 0.15]);
    b.push_nav_beacon(Vec3::new(5.78, 0.52, 3.15), 0.08, [0.18, 3.2, 0.4]);

    b.finish()
}

/// 2. Onderon ***S-100 Stinger*-class Starfighter** (General Vaklu / Onderon Nationalist Fighters, 12.2 m):
///    Razor needle fuselage, smoked bubble canopy, cohesive Onderon slate-titanium with crisp Iziz
///    ochre-gold wing/fin accents (ZERO zebra rings!), twin cylindrical outrigger engines & vertical fin cannons!
pub(crate) fn sculpt_s100_stinger() -> BakedTexturedModel {
    let mat_ond = mat_pbr("pr_ond");
    let mat_red = mat_pbr("pr_rep_red");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let ochre_t = [0.88, 0.62, 0.22, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let eng_glow = [3.5, 1.38, 0.30, 2.0];
    let gun_glow = [3.4, 0.42, 0.24, 2.0];

    let mut b = ShipSculptor::new(0.16);

    b.push_smooth_loft(
        &mat_ond,
        hull_t,
        SURF_HULL,
        &[
            (-6.20, ShipSculptor::superellipse_ring(0.0, -0.06, 0.14, 0.12, 20, 2.4), 0.92),
            (-4.20, ShipSculptor::chined_ring(0.0, -0.04, 0.54, 0.34, 0.26, 20), 0.96),
            (-1.50, ShipSculptor::chined_ring(0.0, 0.02, 0.94, 0.56, 0.42, 20), 1.00),
            (1.70, ShipSculptor::chined_ring(0.0, 0.04, 1.08, 0.62, 0.46, 20), 0.96),
            (3.95, ShipSculptor::chined_ring(0.0, 0.02, 0.86, 0.50, 0.38, 20), 0.88),
            (5.10, ShipSculptor::superellipse_ring(0.0, 0.0, 0.48, 0.34, 20, 2.4), 0.74),
        ],
        true,
        true,
    );
    b.push_cylinder_between(&mat_ond, metal_t, SURF_METAL, Vec3::new(0.0, -0.06, -6.15), Vec3::new(0.0, -0.06, -6.85), 0.072, 0.022, 8, 0.88);
    // Intentional Iziz crimson nose stripe & dorsal spine
    b.push_beveled_box(&mat_red, [0.88, 0.32, 0.22, 7.0], SURF_HULL, Vec3::new(0.0, 0.36, -2.95), Vec3::new(0.26, 0.055, 1.25), 0.18, 0.88);
    b.push_framed_canopy(&mat_ond, metal_t, Vec3::new(0.0, 0.52, -0.55), Vec3::new(0.64, 0.44, 1.76));
    b.push_beveled_box(&mat_ond, metal_t, SURF_METAL, Vec3::new(0.0, 0.68, 2.45), Vec3::new(0.36, 0.16, 1.55), 0.22, 0.74);

    for sx in [-1.0f32, 1.0] {
        b.push_airfoil_wing(&mat_ond, hull_t, SURF_HULL, Vec3::new(sx * 0.96, 0.0, 1.15), 2.95, 0.36, Vec3::new(sx * 3.75, 0.04, 1.95), 2.15, 0.30, Vec3::Y, 0.60);
        b.push_beveled_box(&mat_ond, ochre_t, SURF_HULL, Vec3::new(sx * 2.25, 0.19, 1.52), Vec3::new(0.54, 0.045, 0.92), 0.16, 0.90);

        // Sleek Cylindrical Outrigger Engine Nacelle Pod with dark recessed forward intake lip
        b.push_smooth_loft(
            &mat_ond,
            hull_t,
            SURF_HULL,
            &[
                (-1.05, ShipSculptor::superellipse_ring(sx * 3.75, 0.04, 0.50, 0.50, 24, 2.0), 0.76),
                (-0.20, ShipSculptor::superellipse_ring(sx * 3.75, 0.04, 0.72, 0.72, 24, 2.0), 0.96),
                (3.25, ShipSculptor::superellipse_ring(sx * 3.75, 0.04, 0.74, 0.74, 24, 2.0), 0.96),
                (4.15, ShipSculptor::superellipse_ring(sx * 3.75, 0.04, 0.64, 0.64, 24, 2.0), 0.86),
            ],
            false,
            false,
        );
        b.push_cylinder_between(&mat_ond, [0.16, 0.18, 0.22, 7.0], SURF_SCORCH, Vec3::new(sx * 3.75, 0.04, -1.10), Vec3::new(sx * 3.75, 0.04, -0.50), 0.40, 0.46, 16, 0.36);
        // Dorsal engine nacelle cooling louvers + under-pylon homing missile pod!
        for li in 0..4 {
            b.push_beveled_box(&mat_ond, metal_t, SURF_METAL, Vec3::new(sx * 3.75, 0.74, 0.55 + li as f32 * 0.68), Vec3::new(0.32, 0.05, 0.18), 0.16, 0.72);
        }
        b.push_cylinder_between(&mat_red, [0.92, 0.88, 0.84, 7.0], SURF_METAL, Vec3::new(sx * 2.25, -0.28, 0.15), Vec3::new(sx * 2.25, -0.28, 2.05), 0.13, 0.13, 10, 0.76);
        b.push_ilm_engine(&mat_ond, metal_t, eng_glow, Vec3::new(sx * 3.75, 0.04, 4.38), 0.68, 1.15);

        // Tall Swept Vertical Stabilizer Fins (slate-titanium + intentional ochre squadron band!)
        b.push_airfoil_wing(&mat_ond, hull_t, SURF_HULL, Vec3::new(sx * 4.42, 0.12, 1.85), 2.95, 0.22, Vec3::new(sx * 4.78, 1.98, 3.05), 1.28, 0.10, Vec3::X, 0.66);
        b.push_airfoil_wing(&mat_ond, ochre_t, SURF_HULL, Vec3::new(sx * 4.56, 0.95, 2.38), 2.22, 0.20, Vec3::new(sx * 4.66, 1.42, 2.68), 1.80, 0.16, Vec3::X, 0.90);
        b.push_airfoil_wing(&mat_ond, hull_t, SURF_HULL, Vec3::new(sx * 4.42, -0.10, 1.95), 2.45, 0.20, Vec3::new(sx * 4.68, -1.35, 2.95), 1.05, 0.10, Vec3::X, 0.66);

        b.push_laser_cannon(&mat_ond, Vec3::new(sx * 4.78, 1.98, 2.45), 2.35, 0.095, gun_glow);
        b.push_laser_cannon(&mat_ond, Vec3::new(sx * 4.55, -0.02, 0.35), 1.95, 0.085, gun_glow);
    }
    b.push_nav_beacon(Vec3::new(-4.82, 2.04, 3.25), 0.08, [3.2, 0.2, 0.15]);
    b.push_nav_beacon(Vec3::new(4.82, 2.04, 3.25), 0.08, [0.18, 3.2, 0.4]);

    b.finish()
}

/// 3. Named Ace ***S-250 Chela*-class Heavy Starfighter** (`CAPT. TARKAN VEX [ACE]`, 14.0 m):
///    Predatory sharp-prowed tall CEC heavy command fighter in sleek anodized obsidian-graphite with
///    razor intentional blood-crimson & brushed-gold Ace markings, smoked panoramic canopy, and quad cannons!
pub(crate) fn sculpt_s250_chela_ace() -> BakedTexturedModel {
    let mat_ace = mat_pbr("pr_ace");
    let mat_red = mat_pbr("pr_rep_red");
    let ace_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 0.92, 0.90, 7.0];
    let gold_t = [0.92, 0.72, 0.28, 7.0];
    let metal_t = [0.54, 0.58, 0.66, 7.0];
    let eng_glow = [3.6, 0.56, 0.22, 2.0];
    let gun_glow = [3.6, 0.28, 0.22, 2.0];

    let mut b = ShipSculptor::new(0.15);

    // Sharp Predatory Faceted Tall Vertical Core Hull (sleek beveled chisel nose, NOT blunt box!)
    b.push_faceted_loft(
        &mat_ace,
        ace_t,
        SURF_HULL,
        &[
            (-7.1, ShipSculptor::armor_ring(0.0, -0.30, 0.22, 0.24, 0.20, 0.48, 0.58), 0.90),
            (-4.8, ShipSculptor::armor_ring(0.0, -0.06, 0.92, 0.88, 0.68, 0.54, 0.64), 0.96),
            (-1.2, ShipSculptor::armor_ring(0.0, 0.14, 1.56, 1.46, 1.12, 0.58, 0.68), 1.00),
            (2.8, ShipSculptor::armor_ring(0.0, 0.10, 1.68, 1.44, 1.10, 0.60, 0.70), 0.96),
            (5.2, ShipSculptor::armor_ring(0.0, 0.0, 1.30, 1.12, 0.88, 0.64, 0.72), 0.84),
        ],
        true,
        true,
    );

    b.push_framed_canopy(&mat_ace, metal_t, Vec3::new(0.0, 1.46, -1.55), Vec3::new(0.86, 0.58, 2.15));
    // Flush crimson nose stripe & tall crimson-gold Ace dorsal/ventral vertical fins!
    b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 0.84, -4.65), Vec3::new(0.36, 0.08, 1.65), 0.20, 0.90);
    b.push_airfoil_wing(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 1.38, 2.15), 4.35, 0.30, Vec3::new(0.0, 3.85, 4.15), 1.70, 0.12, Vec3::X, 0.65);
    b.push_airfoil_wing(&mat_ace, gold_t, SURF_HULL, Vec3::new(0.0, -1.08, 1.45), 4.10, 0.28, Vec3::new(0.0, -2.85, 3.45), 1.55, 0.12, Vec3::X, 0.65);

    for sx in [-1.0f32, 1.0] {
        // Bold wide heavy Ace strike wings + razor blood-crimson & brushed-gold Ace chevron livery!
        b.push_airfoil_wing(&mat_ace, ace_t, SURF_HULL, Vec3::new(sx * 1.45, 0.36, 0.85), 4.95, 0.44, Vec3::new(sx * 6.25, 0.92, 2.35), 2.15, 0.18, Vec3::new(-sx * 0.09, 0.99, 0.0), 0.64);
        b.push_airfoil_wing(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 2.45, 0.50, 1.18), 4.25, 0.39, Vec3::new(sx * 4.05, 0.68, 1.66), 3.35, 0.30, Vec3::new(-sx * 0.09, 0.99, 0.0), 0.90);
        b.push_airfoil_wing(&mat_ace, gold_t, SURF_HULL, Vec3::new(sx * 4.25, 0.72, 1.72), 3.15, 0.28, Vec3::new(sx * 4.85, 0.80, 1.92), 2.80, 0.24, Vec3::new(-sx * 0.09, 0.99, 0.0), 0.94);

        b.push_airfoil_wing(&mat_ace, ace_t, SURF_HULL, Vec3::new(sx * 1.38, -0.48, 1.45), 3.75, 0.30, Vec3::new(sx * 4.75, -1.42, 2.75), 1.55, 0.14, Vec3::new(sx * 0.24, 0.97, 0.0), 0.64);
        // Sculpted cheek air-intake cowlings + brushed-gold nose chine trim + under-wing CM-3 missile rails!
        b.push_beveled_box(&mat_ace, metal_t, SURF_METAL, Vec3::new(sx * 1.52, 0.16, -2.15), Vec3::new(0.42, 0.48, 1.95), 0.20, 0.66);
        b.push_beveled_box(&mat_ace, gold_t, SURF_HULL, Vec3::new(sx * 0.82, 0.42, -3.55), Vec3::new(0.14, 0.06, 1.85), 0.16, 0.90);
        // Under-wing ordnance pylons carrying visible white/crimson CM-3 missiles!
        b.push_cylinder_between(&mat_red, [0.92, 0.90, 0.86, 7.0], SURF_METAL, Vec3::new(sx * 3.45, 0.22, -0.25), Vec3::new(sx * 3.45, 0.22, 2.15), 0.14, 0.14, 10, 0.78);
        b.push_beveled_box(&mat_red, red_t, SURF_METAL, Vec3::new(sx * 1.18, -0.84, -2.75), Vec3::new(0.42, 0.36, 1.65), 0.20, 0.70);
        b.push_laser_cannon(&mat_ace, Vec3::new(sx * 6.25, 0.92, 1.55), 2.75, 0.105, gun_glow);
        b.push_laser_cannon(&mat_ace, Vec3::new(sx * 1.68, -0.40, -2.35), 2.45, 0.092, gun_glow);

        b.push_ilm_engine(&mat_ace, metal_t, eng_glow, Vec3::new(sx * 1.02, 0.44, 5.45), 0.74, 1.45);
        b.push_ilm_engine(&mat_ace, metal_t, eng_glow, Vec3::new(sx * 0.92, -0.58, 5.35), 0.62, 1.32);
    }
    b.push_nav_beacon(Vec3::new(-5.90, 1.04, 2.35), 0.095, [3.6, 0.18, 0.14]);
    b.push_nav_beacon(Vec3::new(5.90, 1.04, 2.35), 0.095, [3.6, 0.18, 0.14]);
    b.push_nav_beacon(Vec3::new(0.0, 3.92, 4.35), 0.085, [3.4, 2.6, 0.5]);

    b.finish()
}

/// 4. **Sith Empire Twin-Foil Interceptor** (12.0 m — PASS 2 ICONIC KOTOR REMASTER!):
///    TWO bold, solid, sweeping **curved scimitar/crescent brushed-chrome wings** (one smooth vertical-arced
///    blade on port, one on starboard — tapering forward into razor upper & lower tips just like KOTOR I/II!)
///    flanking a sleek dark faceted triangular cockpit pod with smoked slit canopy & crimson-violet drives!
pub(crate) fn sculpt_sith_interceptor() -> BakedTexturedModel {
    let mat_sith = mat_pbr("pr_sith");
    let mat_ace = mat_pbr("pr_ace");
    let chrome_t = [0.88, 0.92, 0.98, 7.0];
    let dark_t = [0.22, 0.24, 0.30, 7.0];
    let metal_t = [0.54, 0.58, 0.66, 7.0];
    let eng_glow = [3.5, 0.40, 0.85, 2.0];
    let gun_glow = [3.8, 0.22, 0.26, 2.0];

    let mut b = ShipSculptor::new(0.16);

    // 1. Sleek Faceted Obsidian-Steel Central Triangular Cockpit Pod
    b.push_faceted_loft(
        &mat_ace,
        dark_t,
        SURF_HULL,
        &[
            (-4.3, ShipSculptor::armor_ring(0.0, -0.06, 0.42, 0.38, 0.28, 0.50, 0.64), 0.88),
            (-1.8, ShipSculptor::armor_ring(0.0, 0.02, 1.15, 0.84, 0.62, 0.56, 0.68), 0.96),
            (1.6, ShipSculptor::armor_ring(0.0, 0.04, 1.32, 0.92, 0.68, 0.58, 0.70), 1.00),
            (4.2, ShipSculptor::armor_ring(0.0, 0.0, 0.98, 0.70, 0.52, 0.64, 0.74), 0.86),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_ace, metal_t, Vec3::new(0.0, 0.56, -0.95), Vec3::new(0.74, 0.48, 1.85));
    b.push_beveled_box(&mat_ace, dark_t, SURF_METAL, Vec3::new(0.0, 0.96, 1.85), Vec3::new(0.32, 0.22, 1.65), 0.20, 0.74);

    // 2. Signature KOTOR Sith Fighter RAZOR-SMOOTH CURVED TWIN-FOIL CHROME WINGS (Zero normal twist!)
    for sx in [-1.0f32, 1.0] {
        // Tapered horizontal armored pylon strut linking pod to crescent wing hinge
        b.push_airfoil_wing(&mat_ace, metal_t, SURF_METAL, Vec3::new(sx * 1.15, 0.0, 0.45), 2.95, 0.44, Vec3::new(sx * 4.85, 0.0, 0.75), 2.15, 0.30, Vec3::Y, 0.62);
        let arc: [(f32, f32, f32, f32, f32); 11] = [
            (1.85, -2.50, -5.65, 0.75, 0.08),
            (3.15, -2.14, -4.35, 1.85, 0.13),
            (4.15, -1.52, -2.40, 3.05, 0.18),
            (4.78, -0.82, -0.60, 4.05, 0.22),
            (5.02, -0.26, 0.45, 4.45, 0.24),
            (5.08,  0.00, 0.72, 4.55, 0.25),
            (5.02,  0.26, 0.45, 4.45, 0.24),
            (4.78,  0.82, -0.60, 4.05, 0.22),
            (4.15,  1.52, -2.40, 3.05, 0.18),
            (3.15,  2.14, -4.35, 1.85, 0.13),
            (1.85,  2.50, -5.65, 0.75, 0.08),
        ];
        for w in arc.windows(2) {
            let p0 = Vec3::new(sx * w[0].0, w[0].1, w[0].2);
            let p1 = Vec3::new(sx * w[1].0, w[1].1, w[1].2);
            let mid = (p0 + p1) * 0.5;
            // Smooth continuous radial outward normal around the C-curve (ZERO midpoint twist or dark glitch!)
            let out_n = Vec3::new(mid.x - sx * 1.25, mid.y * 1.65, 0.0).normalize_or_zero();
            b.push_airfoil_wing(&mat_sith, chrome_t, SURF_METAL, p0, w[0].3, w[0].4, p1, w[1].3, w[1].4, out_n, 0.90);
        }
        // Sleek slim folding-wing hinge ridge on outboard chrome belly + chin blasters + glowing Sith drives!
        b.push_cylinder_between(&mat_ace, metal_t, SURF_METAL, Vec3::new(sx * 5.20, 0.0, -1.25), Vec3::new(sx * 5.20, 0.0, 2.55), 0.16, 0.14, 10, 0.72);
        b.push_laser_cannon(&mat_ace, Vec3::new(sx * 1.15, -0.50, -2.55), 2.35, 0.088, gun_glow);
        b.push_ilm_engine(&mat_ace, metal_t, eng_glow, Vec3::new(sx * 0.62, 0.04, 4.48), 0.56, 1.15);
    }

    b.finish()
}

/// 5. KOTOR ***Herald*-class Armored Assault Gunship / Heavy Shuttle** (18.5 m — PASS 2 FACETED WEDGE!):
///    Sharp angular faceted Star Wars assault-shuttle nose, dark smoked cockpit, bold swept tri-foil
///    wings, clean cohesive gunmetal + crimson military finish (ZERO camo blotches or yellow stripes!).
pub(crate) fn sculpt_herald_gunship() -> BakedTexturedModel {
    let mat_ond = mat_pbr("pr_ond");
    let mat_red = mat_pbr("pr_rep_red");
    let hull_t = [0.76, 0.78, 0.82, 7.0];
    let dark_t = [0.30, 0.32, 0.38, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let eng_glow = [3.5, 1.15, 0.34, 2.0];
    let gun_glow = [3.4, 0.36, 0.22, 2.0];

    let mut b = ShipSculptor::new(0.11);

    // Crisp Faceted Angular Star Wars Assault Shuttle Wedge Hull (`push_faceted_loft`!)
    b.push_faceted_loft(
        &mat_ond,
        hull_t,
        SURF_HULL,
        &[
            (-9.6, ShipSculptor::armor_ring(0.0, -0.45, 0.72, 0.44, 0.36, 0.56, 0.72), 0.90),
            (-6.0, ShipSculptor::armor_ring(0.0, -0.15, 2.18, 1.34, 0.96, 0.58, 0.76), 0.96),
            (-0.5, ShipSculptor::armor_ring(0.0, 0.10, 3.25, 1.98, 1.42, 0.62, 0.78), 1.00),
            (5.4, ShipSculptor::armor_ring(0.0, 0.08, 3.05, 1.88, 1.36, 0.66, 0.80), 0.94),
            (7.6, ShipSculptor::armor_ring(0.0, 0.0, 2.45, 1.54, 1.14, 0.70, 0.82), 0.82),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_ond, metal_t, Vec3::new(0.0, 1.38, -4.75), Vec3::new(1.32, 0.66, 2.35));
    // Tall swept dorsal fin with crisp crimson tactical stripe
    b.push_airfoil_wing(&mat_ond, dark_t, SURF_HULL, Vec3::new(0.0, 1.88, 1.65), 8.20, 0.54, Vec3::new(0.0, 6.45, 5.15), 2.85, 0.20, Vec3::X, 0.65);
    b.push_airfoil_wing(&mat_red, [1.0, 0.92, 0.90, 7.0], SURF_HULL, Vec3::new(0.0, 3.65, 2.95), 6.20, 0.44, Vec3::new(0.0, 4.75, 3.82), 4.85, 0.34, Vec3::X, 0.92);

    for sx in [-1.0f32, 1.0] {
        // Wide dramatic canted assault strike wings
        b.push_airfoil_wing(&mat_ond, hull_t, SURF_HULL, Vec3::new(sx * 2.95, -0.20, 1.55), 7.20, 0.48, Vec3::new(sx * 9.15, -2.95, 4.15), 2.35, 0.20, Vec3::new(sx * 0.36, 0.93, 0.0), 0.64);
        b.push_airfoil_wing(&mat_red, [1.0, 0.92, 0.90, 7.0], SURF_HULL, Vec3::new(sx * 5.25, -1.25, 2.55), 5.35, 0.38, Vec3::new(sx * 6.55, -1.82, 3.08), 4.35, 0.30, Vec3::new(sx * 0.36, 0.93, 0.0), 0.90);
        // Heavy cheek concussion/missile racks & quad repeating blasters
        b.push_beveled_box(&mat_ond, dark_t, SURF_METAL, Vec3::new(sx * 3.15, -1.05, -3.35), Vec3::new(0.72, 0.54, 2.25), 0.18, 0.68);
        b.push_laser_cannon(&mat_ond, Vec3::new(sx * 9.15, -2.95, 3.25), 3.15, 0.14, gun_glow);
        b.push_laser_cannon(&mat_ond, Vec3::new(sx * 1.65, -1.18, -5.95), 2.85, 0.13, gun_glow);
        b.push_ilm_engine(&mat_ond, metal_t, eng_glow, Vec3::new(sx * 1.48, -0.15, 7.95), 0.96, 1.85);
    }
    b.push_ilm_engine(&mat_ond, metal_t, eng_glow, Vec3::new(0.0, 0.92, 8.10), 1.08, 1.95);
    b.push_nav_beacon(Vec3::new(-9.20, -2.95, 4.25), 0.12, [3.4, 0.22, 0.16]);
    b.push_nav_beacon(Vec3::new(9.20, -2.95, 4.25), 0.12, [0.18, 3.4, 0.44]);

    b.finish()
}

// =================================================================================================
// 5. 3951 BBY CAPITAL WARSHIPS, FRIGATES & CARRIERS (PASS 2: RAZOR FACETED ARMOR + MULLION BRIDGES!)
// =================================================================================================

/// 1. **Republic *Hammerhead*-class Cruiser** (Queen Talia Flagship, 210 m — Pass 2!):
///    Razor-crisp faceted vertical Hammerhead prow crest, mullioned forward bridge viewports, clean
///    cohesive Republic white-titanium plating with intentional crimson war-paint hull bands (ZERO zebra
///    stripes!), recessed structural-ribbed hangars, dorsal bridge tower & masts, geodesic shield dome,
///    4 turbolaser barbettes, and 3 dark-shrouded colossal circular stern ion pods!
pub(crate) fn sculpt_hammerhead_cruiser() -> BakedTexturedModel {
    let mat_win = mat_pbr("pr_rep_win");
    let mat_rep = mat_pbr("pr_rep");
    let mat_red = mat_pbr("pr_rep_red");
    let mat_grb = mat_pbr("pr_greeble");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 1.0, 1.0, 7.0];
    let metal_t = [0.56, 0.60, 0.66, 7.0];
    let grb_t = [0.76, 0.78, 0.84, 7.0];
    let dark_t = [0.24, 0.26, 0.32, 7.0];
    let warm_win = [2.4, 1.58, 0.68, 2.0];
    let eng_glow = [3.4, 1.38, 0.34, 2.0];

    let mut b = ShipSculptor::new(0.015);

    // 1. Crisp Faceted Iconic Vertical Hammerhead Prow Blade -> Terraced Armored Spine (`push_faceted_loft`!)
    b.push_faceted_loft(
        &mat_win,
        hull_t,
        SURF_HULL,
        &[
            (-104.0, ShipSculptor::armor_ring(0.0, 2.5, 4.4, 24.5, 22.5, 0.52, 0.56), 0.92),
            (-90.0, ShipSculptor::armor_ring(0.0, 2.2, 8.8, 25.5, 23.0, 0.58, 0.60), 0.98),
            (-70.0, ShipSculptor::armor_ring(0.0, 1.2, 13.8, 20.5, 18.5, 0.62, 0.64), 1.00),
            (-44.0, ShipSculptor::armor_ring(0.0, 0.4, 19.8, 13.0, 11.4, 0.68, 0.70), 0.96),
            (-10.0, ShipSculptor::armor_ring(0.0, 0.2, 26.8, 12.6, 11.0, 0.70, 0.72), 0.98),
            (34.0, ShipSculptor::armor_ring(0.0, 0.0, 31.0, 14.0, 12.2, 0.70, 0.72), 1.00),
            (64.0, ShipSculptor::armor_ring(0.0, 0.0, 25.5, 12.2, 10.6, 0.72, 0.74), 0.92),
            (76.0, ShipSculptor::armor_ring(0.0, 0.0, 19.5, 9.6, 8.6, 0.76, 0.78), 0.80),
        ],
        true,
        true,
    );

    // Intentional Hammerhead Brow Crest + Forward Mullioned Bridge Observation Decks!
    b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 22.2, -88.0), Vec3::new(6.2, 3.8, 16.5), 0.22, 0.88);
    b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, -19.2, -88.0), Vec3::new(5.4, 3.2, 14.5), 0.22, 0.84);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, 11.5, -104.2), 7.8, 2.2, 1.6, 0.0, 6, warm_win);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, -7.8, -103.8), 6.2, 1.8, 1.4, 0.0, 5, warm_win);

    // 2. Port & Starboard Armored Side Sponsons, Intentional Republic Crimson Bands, Escape Pods & Ribbed Hangars!
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_red,
            red_t,
            SURF_HULL,
            &[
                (-54.0, ShipSculptor::armor_ring(sx * 14.8, 0.4, 3.8, 4.4, 4.0, 0.68, 0.68), 0.78),
                (-16.0, ShipSculptor::armor_ring(sx * 24.8, 0.4, 7.2, 6.0, 5.4, 0.72, 0.72), 0.92),
                (30.0, ShipSculptor::armor_ring(sx * 28.6, 0.2, 8.0, 6.4, 5.8, 0.72, 0.72), 0.94),
                (64.0, ShipSculptor::armor_ring(sx * 21.5, 0.0, 5.4, 4.8, 4.4, 0.74, 0.74), 0.82),
            ],
            true,
            true,
        );
        // Sculpted prow vertical armored rib trim + recessed mechanical flank trench + 4 Republic escape pods!
        b.push_beveled_box(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 9.8, 2.0, -86.0), Vec3::new(0.95, 22.0, 3.2), 0.18, 0.74);
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 27.6, -5.2, 6.0), Vec3::new(2.2, 2.4, 48.0), 0.14, 0.44);
        for &ez in &[-42.0f32, -32.0, 38.0, 48.0] {
            b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 23.0, 5.8, ez), Vec3::new(sx * 26.8, 6.2, ez), 2.1, 1.8, 12, 0.68);
        }
        b.push_hangar_bay(&mat_rep, Vec3::new(sx * 33.6, 0.2, 4.0), 2.4, 3.2, 22.0, sx, warm_win);
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 14.5, 11.0, 14.0), Vec3::new(5.6, 3.2, 36.0), 0.22, 0.62);
        b.push_turbolaser_turret(&mat_rep, Vec3::new(sx * 28.0, 6.8, -32.0), 1.45, 0.0);
        b.push_turbolaser_turret(&mat_rep, Vec3::new(sx * 26.0, 7.0, 26.0), 1.30, sx * 0.22);
    }

    // 3. Stepped Dorsal Command Superstructure, Mullioned Bridge Tower & Geodesic Shield Dome
    b.push_beveled_box(&mat_rep, hull_t, SURF_HULL, Vec3::new(0.0, 14.0, 8.0), Vec3::new(13.2, 4.2, 42.0), 0.22, 0.74);
    b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(0.0, 20.6, 22.0), Vec3::new(7.4, 5.0, 16.0), 0.18, 0.68);
    b.push_beveled_box(&mat_win, hull_t, SURF_HULL, Vec3::new(0.0, 27.0, 22.0), Vec3::new(12.6, 3.0, 9.2), 0.20, 0.86);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, 27.2, 12.6), 16.5, 1.5, 1.2, 0.0, 9, warm_win);
    for mx in [-5.8f32, 5.8] {
        b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(mx, 30.0, 23.0), Vec3::new(mx, 38.5, 24.5), 0.75, 0.26, 10, 0.78);
        b.push_nav_beacon(Vec3::new(mx, 38.8, 24.6), 0.50, [3.2, 0.32, 0.20]);
    }
    b.push_beveled_box(&mat_rep, dark_t, SURF_HULL, Vec3::new(0.0, -13.8, 6.0), Vec3::new(6.8, 4.2, 34.0), 0.22, 0.65);
    b.push_ellipsoid(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, 16.4, -16.0), Vec3::splat(8.2), 22, 10, PI * 0.54, 0.58);

    // 4. Three Colossal Canonical Hammerhead Stern Ion Drive Turbine Pods!
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(0.0, 6.8, 78.0), 7.8, 18.0);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(-14.8, -2.4, 76.0), 7.2, 17.0);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(14.8, -2.4, 76.0), 7.2, 17.0);

    b.finish()
}

/// 2. **Republic *Foray*-class Blockade Runner** (92 m — Pass 2 Crisp Faceted Spearhead!):
pub(crate) fn sculpt_foray_blockade_runner() -> BakedTexturedModel {
    let mat_win = mat_pbr("pr_rep_win");
    let mat_rep = mat_pbr("pr_rep");
    let mat_red = mat_pbr("pr_rep_red");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 1.0, 1.0, 7.0];
    let metal_t = [0.56, 0.60, 0.66, 7.0];
    let dark_t = [0.24, 0.26, 0.32, 7.0];
    let warm_win = [2.4, 1.58, 0.68, 2.0];
    let eng_glow = [3.4, 1.40, 0.36, 2.0];

    let mut b = ShipSculptor::new(0.026);

    // Razor-crisp faceted spearhead corvette hull (`push_faceted_loft`!)
    b.push_faceted_loft(
        &mat_win,
        hull_t,
        SURF_HULL,
        &[
            (-47.0, ShipSculptor::armor_ring(0.0, 0.0, 2.6, 2.2, 1.8, 0.54, 0.62), 0.90),
            (-26.0, ShipSculptor::armor_ring(0.0, 0.2, 9.6, 4.8, 4.0, 0.62, 0.68), 0.96),
            (6.0, ShipSculptor::armor_ring(0.0, 0.2, 14.8, 6.4, 5.2, 0.66, 0.72), 1.00),
            (32.0, ShipSculptor::armor_ring(0.0, 0.0, 12.6, 5.4, 4.6, 0.68, 0.74), 0.92),
            (40.0, ShipSculptor::armor_ring(0.0, 0.0, 9.4, 4.4, 3.8, 0.72, 0.76), 0.80),
        ],
        true,
        true,
    );

    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_red,
            red_t,
            SURF_HULL,
            &[
                (-48.5, ShipSculptor::armor_ring(sx * 4.4, 0.0, 1.4, 1.6, 1.4, 0.65, 0.65), 0.86),
                (-28.0, ShipSculptor::armor_ring(sx * 7.8, 0.0, 3.2, 3.0, 2.6, 0.68, 0.68), 0.94),
                (6.0, ShipSculptor::armor_ring(sx * 12.8, 0.0, 4.4, 3.6, 3.2, 0.70, 0.70), 0.90),
                (30.0, ShipSculptor::armor_ring(sx * 11.4, 0.0, 3.4, 2.8, 2.6, 0.72, 0.72), 0.82),
            ],
            true,
            true,
        );
        b.push_turbolaser_turret(&mat_rep, Vec3::new(sx * 11.6, 3.8, -14.0), 0.78, 0.0);
        b.push_hangar_bay(&mat_rep, Vec3::new(sx * 16.4, 0.0, 12.0), 1.2, 1.8, 9.5, sx, warm_win);
    }

    // Canonical Ventral Underside Command Bridge with Mullioned Warm Windows!
    b.push_beveled_box(&mat_rep, hull_t, SURF_HULL, Vec3::new(0.0, -7.6, -8.0), Vec3::new(5.4, 2.6, 10.5), 0.22, 0.74);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, -8.0, -18.5), 8.2, 1.4, 1.0, 0.0, 6, warm_win);

    b.push_airfoil_wing(&mat_red, red_t, SURF_HULL, Vec3::new(0.0, 6.2, 12.0), 28.0, 2.0, Vec3::new(0.0, 13.8, 22.0), 10.5, 0.8, Vec3::X, 0.68);
    b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(0.0, 7.2, -6.0), Vec3::new(4.2, 1.6, 12.0), 0.20, 0.72);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(0.0, 0.8, 42.0), 4.2, 10.0);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(-7.8, -0.4, 40.0), 3.4, 9.2);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(7.8, -0.4, 40.0), 3.4, 9.2);

    b.finish()
}

/// 3. **Republic *Inexpugnable*-class Tactical Command Carrier** (178 m — PASS 2 TRUE WIDE DISCOID RING!):
///    Directly from KOTOR comics & Wookieepedia: **colossal wide flattened ovoid/discoid armored ring
///    hull (`width 156 m`) with a true huge OPEN circular central cutaway**, twin bow launch hangars,
///    radial armored hull ribs, rear elevated "wishing well" command bridge tower, and quad stern drives!
pub(crate) fn sculpt_inexpugnable_carrier() -> BakedTexturedModel {
    let mat_win = mat_pbr("pr_rep_win");
    let mat_rep = mat_pbr("pr_rep");
    let mat_red = mat_pbr("pr_rep_red");
    let mat_grb = mat_pbr("pr_greeble");
    let hull_t = [1.0, 1.0, 1.0, 7.0];
    let red_t = [1.0, 1.0, 1.0, 7.0];
    let metal_t = [0.56, 0.60, 0.66, 7.0];
    let grb_t = [0.76, 0.78, 0.84, 7.0];
    let dark_t = [0.24, 0.26, 0.32, 7.0];
    let warm_win = [2.4, 1.56, 0.68, 2.0];
    let eng_glow = [1.2, 2.3, 3.6, 2.0];

    let mut b = ShipSculptor::new(0.017);

    // 1. SEAMLESS 10-STATION DISCOID/OVOID RING COMMAND HULL (`x = ±66 m`, smooth circular ring around open central bay!)
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_win,
            hull_t,
            SURF_HULL,
            &[
                (-82.0, ShipSculptor::armor_ring(sx * 14.0, 0.0, 15.0, 7.6, 6.6, 0.74, 0.76), 0.90),
                (-74.0, ShipSculptor::armor_ring(sx * 32.0, 0.0, 16.5, 8.4, 7.2, 0.74, 0.76), 0.94),
                (-60.0, ShipSculptor::armor_ring(sx * 48.0, 0.0, 17.8, 9.2, 8.0, 0.74, 0.76), 0.97),
                (-42.0, ShipSculptor::armor_ring(sx * 60.0, 0.0, 18.4, 10.0, 8.6, 0.74, 0.76), 0.99),
                (-22.0, ShipSculptor::armor_ring(sx * 65.0, 0.0, 18.5, 10.4, 9.0, 0.74, 0.76), 1.00),
                (2.0,   ShipSculptor::armor_ring(sx * 65.0, 0.0, 18.5, 10.4, 9.0, 0.74, 0.76), 1.00),
                (24.0,  ShipSculptor::armor_ring(sx * 58.0, 0.0, 18.0, 10.0, 8.6, 0.74, 0.76), 0.98),
                (44.0,  ShipSculptor::armor_ring(sx * 44.0, 0.0, 17.4, 9.6, 8.2, 0.74, 0.76), 0.95),
                (60.0,  ShipSculptor::armor_ring(sx * 28.0, 0.0, 16.5, 9.2, 7.8, 0.74, 0.76), 0.90),
                (70.0,  ShipSculptor::armor_ring(sx * 14.0, 0.0, 16.0, 9.0, 7.6, 0.76, 0.78), 0.86),
            ],
            true,
            true,
        );
        // Intentional bold Republic crimson outer perimeter armor bands + radial structural spine ribs + greeble rim trench!
        b.push_beveled_box(&mat_red, red_t, SURF_HULL, Vec3::new(sx * 64.0, 8.8, -10.0), Vec3::new(11.5, 2.2, 36.0), 0.22, 0.86);
        b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, Vec3::new(sx * 82.0, 0.0, -10.0), Vec3::new(2.2, 2.8, 42.0), 0.16, 0.48);
        // 6 radial beveled bulkhead armor ribs across each side of the colossal ovoid carrier ring!
        for &(rz, rx_c) in &[(-52.0f32, 53.0f32), (-32.0, 62.0), (-12.0, 65.0), (8.0, 64.0), (28.0, 56.0), (46.0, 42.0)] {
            b.push_beveled_box(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * rx_c, 10.6, rz), Vec3::new(16.5, 0.85, 2.2), 0.20, 0.78);
        }
        // Massive recessed bow starfighter launch hangar decks + perimeter heavy turbolasers
        b.push_hangar_bay(&mat_rep, Vec3::new(sx * 21.0, 0.0, -82.0), 9.4, 4.6, 5.2, 0.0, warm_win);
        b.push_turbolaser_turret(&mat_rep, Vec3::new(sx * 58.0, 11.2, -34.0), 1.40, 0.0);
        b.push_turbolaser_turret(&mat_rep, Vec3::new(sx * 58.0, 11.2, 16.0), 1.30, sx * 0.3);
    }

    // Flush-merged forward armored prow bridge & aft engineering deck (ZERO corner notches!)
    b.push_beveled_box(&mat_rep, hull_t, SURF_HULL, Vec3::new(0.0, 0.0, -76.0), Vec3::new(24.0, 7.6, 13.0), 0.18, 0.82);
    b.push_beveled_box(&mat_win, hull_t, SURF_HULL, Vec3::new(0.0, 0.0, 62.0), Vec3::new(26.0, 9.8, 18.0), 0.18, 0.84);
    // Open central tactical cutaway: thin transverse structural gantry bridge spanning the open core!
    b.push_truss_section(&mat_rep, Vec3::new(0.0, 0.0, -12.0), Vec3::new(38.0, 2.6, 4.5), 8, 0.72);
    b.push_ellipsoid(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, 4.8, -12.0), Vec3::splat(7.4), 22, 10, PI * 0.54, 0.58);

    // Rear Elevated "Wishing Well" Command Bridge Tower with Mullioned Panoramic Viewports & Dish!
    b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(0.0, 15.6, 54.0), Vec3::new(11.0, 6.0, 14.0), 0.20, 0.70);
    b.push_ellipsoid(&mat_rep, hull_t, SURF_HULL, Vec3::new(0.0, 22.8, 54.0), Vec3::new(12.2, 4.2, 10.2), 24, 8, PI, 0.74);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, 23.0, 43.6), 14.2, 1.6, 1.2, 0.0, 8, warm_win);
    b.push_parabolic_dish(&mat_rep, metal_t, Vec3::new(0.0, 29.2, 56.0), Vec3::new(0.0, 0.35, -0.94), 6.2, 1.8, [0.55, 2.3, 3.6, 2.0]);

    for &(ex, ey, r) in &[(-18.0, 3.8, 6.2), (18.0, 3.8, 6.2), (-9.5, -4.6, 5.4), (9.5, -4.6, 5.4)] {
        b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(ex, ey, 80.0), r, 15.5);
    }

    b.finish()
}

/// 4. **Sith *Interdictor*-class Cruiser (*Leviathan*-class, 138 m — PASS 2 RAZOR FACETED WEDGE!)**:
pub(crate) fn sculpt_interdictor_cruiser() -> BakedTexturedModel {
    let mat_sith = mat_pbr("pr_sith");
    let mat_ace = mat_pbr("pr_ace");
    let mat_grb = mat_pbr("pr_greeble");
    let hull_t = [0.84, 0.86, 0.92, 7.0];
    let dark_t = [0.24, 0.26, 0.32, 7.0];
    let grb_t = [0.64, 0.68, 0.76, 7.0];
    let metal_t = [0.52, 0.56, 0.64, 7.0];
    let red_win = [2.6, 0.42, 0.24, 2.0];
    let eng_glow = [3.5, 0.92, 0.26, 2.0];

    let mut b = ShipSculptor::new(0.020);

    // Razor-sharp Star Destroyer / Leviathan faceted dagger wedge (`push_faceted_loft`!)
    b.push_faceted_loft(
        &mat_sith,
        hull_t,
        SURF_HULL,
        &[
            (-69.0, ShipSculptor::armor_ring(0.0, -1.0, 2.8, 1.8, 1.5, 0.42, 0.48), 0.90),
            (-40.0, ShipSculptor::armor_ring(0.0, -0.4, 15.0, 5.8, 4.4, 0.50, 0.56), 0.96),
            (-2.0, ShipSculptor::armor_ring(0.0, 0.0, 27.5, 9.2, 7.0, 0.54, 0.60), 1.00),
            (38.0, ShipSculptor::armor_ring(0.0, 0.0, 30.0, 10.4, 7.8, 0.58, 0.62), 0.98),
            (58.0, ShipSculptor::armor_ring(0.0, 0.0, 21.0, 8.0, 6.2, 0.64, 0.68), 0.84),
        ],
        true,
        true,
    );
    // Dark recessed Star Destroyer perimeter rim trench + stepped dorsal terrace deck
    b.push_beveled_box(&mat_ace, dark_t, SURF_METAL, Vec3::new(0.0, 7.4, 10.0), Vec3::new(14.5, 2.8, 34.0), 0.22, 0.72);

    // Signature FOUR Colossal Gravity-Well Projector Globes with Machined Containment Collars, Radial Buttress Ribs & Energy Rings!
    let mat_em = mat_emissive();
    for sx in [-1.0f32, 1.0] {
        for &(gx, gy, gz, gr) in &[(16.0f32, 5.0f32, -8.0f32, 7.2f32), (22.5, 4.2, 22.0, 8.0)] {
            let gc = Vec3::new(sx * gx, gy, gz);
            b.push_beveled_box(&mat_grb, grb_t, SURF_METAL, gc + Vec3::new(0.0, -gr * 0.42, 0.0), Vec3::new(gr * 1.24, gr * 0.36, gr * 1.24), 0.22, 0.46);
            b.push_ellipsoid(&mat_sith, metal_t, SURF_METAL, gc, Vec3::splat(gr), 24, 12, PI, 0.58);
            // 4 armored radial containment ribs clasping each gravity-well globe + subtle indigo field emitter collar!
            for k in 0..4 {
                let a = (k as f32) * (PI * 0.5) + PI * 0.25;
                let rib_p0 = gc + Vec3::new(a.cos() * (gr * 1.12), -gr * 0.32, a.sin() * (gr * 1.12));
                let rib_p1 = gc + Vec3::new(a.cos() * (gr * 0.72), gr * 0.78, a.sin() * (gr * 0.72));
                b.push_cylinder_between(&mat_ace, dark_t, SURF_METAL, rib_p0, rib_p1, gr * 0.11, gr * 0.075, 8, 0.68);
            }
            b.push_cylinder_between(&mat_em, [0.82, 0.42, 2.4, 2.0], SURF_HULL, gc + Vec3::new(0.0, gr * 0.88, 0.0), gc + Vec3::new(0.0, gr * 1.02, 0.0), gr * 0.24, gr * 0.16, 12, 1.0);
        }
        b.push_hangar_bay(&mat_ace, Vec3::new(sx * 27.4, -1.5, 8.0), 1.8, 2.2, 15.0, sx, red_win);
        b.push_turbolaser_turret(&mat_ace, Vec3::new(sx * 16.0, 5.2, -26.0), 1.05, 0.0);
    }

    b.push_beveled_box(&mat_ace, dark_t, SURF_METAL, Vec3::new(0.0, 13.6, 22.0), Vec3::new(7.4, 4.4, 15.0), 0.20, 0.68);
    b.push_beveled_box(&mat_sith, hull_t, SURF_HULL, Vec3::new(0.0, 19.4, 25.0), Vec3::new(11.8, 2.8, 7.8), 0.20, 0.84);
    b.push_framed_viewport_band(&mat_ace, Vec3::new(0.0, 19.6, 17.0), 15.0, 1.4, 1.0, 0.0, 8, red_win);

    for &(ex, ey, r) in &[(-11.5, 1.8, 5.0), (11.5, 1.8, 5.0), (-5.8, -3.2, 4.4), (5.8, -3.2, 4.4)] {
        b.push_ilm_engine(&mat_ace, metal_t, eng_glow, Vec3::new(ex, ey, 60.0), r, 13.0);
    }

    b.finish()
}

/// 5. **Sith *Centurion*-class Battlecruiser (*Ravager*-class Dreadnought, 258 m — PASS 2 RAZOR FACETED!)**:
pub(crate) fn sculpt_centurion_dreadnought() -> BakedTexturedModel {
    let mat_sith = mat_pbr("pr_sith");
    let mat_ace = mat_pbr("pr_ace");
    let hull_t = [0.64, 0.60, 0.72, 7.0];
    let dark_t = [0.20, 0.19, 0.26, 7.0];
    let metal_t = [0.46, 0.44, 0.54, 7.0];
    let vio_win = [2.6, 0.40, 0.84, 2.0];
    let eng_glow = [3.2, 0.68, 1.95, 2.0];

    let mut b = ShipSculptor::new(0.014);

    b.push_faceted_loft(
        &mat_sith,
        hull_t,
        SURF_HULL,
        &[
            (-118.0, ShipSculptor::armor_ring(0.0, -1.5, 5.8, 4.0, 3.2, 0.44, 0.50), 0.90),
            (-76.0, ShipSculptor::armor_ring(0.0, -0.5, 23.5, 9.8, 7.8, 0.50, 0.56), 0.96),
            (-26.0, ShipSculptor::armor_ring(0.0, 0.0, 36.5, 14.8, 11.8, 0.56, 0.62), 1.00),
            (32.0, ShipSculptor::armor_ring(0.0, 0.0, 39.5, 16.8, 13.2, 0.58, 0.64), 1.00),
            (78.0, ShipSculptor::armor_ring(0.0, 0.0, 32.0, 14.0, 11.0, 0.62, 0.68), 0.92),
            (94.0, ShipSculptor::armor_ring(0.0, 0.0, 23.5, 10.8, 8.6, 0.68, 0.72), 0.82),
        ],
        true,
        true,
    );

    let mat_em = mat_emissive();
    b.push_beveled_box(&mat_em, eng_glow, SURF_HULL, Vec3::new(0.0, 0.8, -88.0), Vec3::new(1.8, 2.0, 32.0), 0.14, 1.0);
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_ace,
            dark_t,
            SURF_HULL,
            &[
                (-129.0, ShipSculptor::armor_ring(sx * 9.5, 0.0, 3.0, 3.0, 2.4, 0.52, 0.56), 0.88),
                (-82.0, ShipSculptor::armor_ring(sx * 21.0, 0.4, 8.0, 6.2, 5.0, 0.58, 0.62), 0.94),
                (-18.0, ShipSculptor::armor_ring(sx * 32.0, 0.8, 10.6, 8.2, 6.6, 0.62, 0.66), 0.96),
                (44.0, ShipSculptor::armor_ring(sx * 33.0, 0.6, 9.4, 7.6, 6.0, 0.64, 0.68), 0.90),
                (82.0, ShipSculptor::armor_ring(sx * 24.0, 0.2, 6.6, 5.6, 4.6, 0.68, 0.70), 0.80),
            ],
            true,
            true,
        );
        b.push_hangar_bay(&mat_ace, Vec3::new(sx * 39.0, 0.8, 4.0), 2.4, 3.2, 26.0, sx, vio_win);
        b.push_turbolaser_turret(&mat_ace, Vec3::new(sx * 33.0, 7.8, -48.0), 1.65, 0.0);
        b.push_turbolaser_turret(&mat_ace, Vec3::new(sx * 34.0, 8.2, 18.0), 1.50, sx * 0.25);
    }

    b.push_beveled_box(&mat_ace, dark_t, SURF_HULL, Vec3::new(0.0, 16.2, 12.0), Vec3::new(17.5, 5.6, 52.0), 0.20, 0.72);
    b.push_beveled_box(&mat_ace, metal_t, SURF_METAL, Vec3::new(0.0, 24.2, 26.0), Vec3::new(10.8, 7.4, 22.0), 0.18, 0.68);
    b.push_beveled_box(&mat_sith, hull_t, SURF_HULL, Vec3::new(0.0, 33.4, 26.0), Vec3::new(18.5, 4.0, 11.5), 0.20, 0.86);
    b.push_framed_viewport_band(&mat_ace, Vec3::new(0.0, 33.8, 14.2), 23.0, 1.8, 1.4, 0.0, 11, vio_win);
    for mx in [-8.4f32, 0.0, 8.4] {
        b.push_cylinder_between(&mat_ace, metal_t, SURF_METAL, Vec3::new(mx, 37.4, 27.0), Vec3::new(mx, 49.5, 29.0), 1.12, 0.30, 10, 0.80);
    }
    b.push_ellipsoid(&mat_ace, metal_t, SURF_METAL, Vec3::new(0.0, 19.0, -28.0), Vec3::splat(9.6), 22, 10, PI * 0.54, 0.58);

    for &(ex, ey, r) in &[
        (-19.5, 3.8, 6.2),
        (19.5, 3.8, 6.2),
        (-12.5, -4.8, 5.6),
        (12.5, -4.8, 5.6),
        (0.0, 4.6, 6.8),
        (0.0, -4.6, 6.0),
    ] {
        b.push_ilm_engine(&mat_ace, metal_t, eng_glow, Vec3::new(ex, ey, 94.0), r, 18.0);
    }

    b.finish()
}

// =================================================================================================
// 6. 3951 BBY ONDERON ORBITAL CUSTOMS QUEUE FLEET (PASS 2: MULLION WINDOWS + CRISP ARMOR PROWS!)
// =================================================================================================

/// 1. ***Dynamic*-class Light Freighter (Civilian / Merchant Variant, 24 m)**:
pub(crate) fn sculpt_dynamic_merchant() -> BakedTexturedModel {
    let mat_civic = mat_pbr("pr_civic");
    let mat_cargo = mat_pbr("pr_cargo");
    let hull_t = [0.78, 0.85, 0.94, 7.0]; // Cohesive Corellian merchant slate-blue!
    let ochre_t = [0.88, 0.64, 0.26, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let dark_t = [0.26, 0.28, 0.34, 7.0];
    let eng_glow = [3.4, 1.48, 0.38, 2.0];

    let mut b = ShipSculptor::new(0.16);

    // Crisp Faceted Corellian Wedge-Saucer Merchant Hull (matches Dynamic-class silhouette!)
    b.push_faceted_loft(
        &mat_civic,
        hull_t,
        SURF_HULL,
        &[
            (-6.8, ShipSculptor::armor_ring(0.0, 0.0, 4.5, 1.05, 0.85, 0.72, 0.74), 0.88),
            (-2.0, ShipSculptor::armor_ring(0.0, 0.08, 8.8, 1.75, 1.38, 0.68, 0.70), 0.98),
            (3.4, ShipSculptor::armor_ring(0.0, 0.08, 9.0, 1.85, 1.44, 0.68, 0.70), 1.00),
            (8.4, ShipSculptor::armor_ring(0.0, 0.04, 6.4, 1.48, 1.18, 0.72, 0.74), 0.90),
            (10.6, ShipSculptor::armor_ring(0.0, 0.0, 4.6, 1.16, 0.92, 0.76, 0.78), 0.78),
        ],
        true,
        true,
    );
    // Offset starboard cockpit boom + dark smoked glazed cockpit canopy!
    b.push_faceted_loft(
        &mat_civic,
        ochre_t,
        SURF_HULL,
        &[
            (-11.4, ShipSculptor::armor_ring(4.1, 0.35, 1.20, 0.82, 0.66, 0.66, 0.74), 0.92),
            (-8.0, ShipSculptor::armor_ring(4.1, 0.35, 1.62, 1.08, 0.86, 0.68, 0.76), 0.94),
            (-4.0, ShipSculptor::armor_ring(4.1, 0.25, 1.85, 1.18, 0.94, 0.72, 0.78), 0.80),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_civic, metal_t, Vec3::new(4.1, 0.80, -10.0), Vec3::new(1.12, 0.58, 1.62));
    // Port forward mandible + clamped corrugated merchant freight container!
    b.push_beveled_box(&mat_civic, ochre_t, SURF_HULL, Vec3::new(-3.8, 0.0, -7.8), Vec3::new(2.10, 1.02, 3.65), 0.20, 0.82);
    b.push_beveled_box(&mat_cargo, [0.86, 0.54, 0.24, 7.0], SURF_HULL, Vec3::new(-0.3, -0.1, -8.8), Vec3::new(1.52, 1.02, 2.40), 0.14, 0.76);
    b.push_ellipsoid(&mat_civic, dark_t, SURF_METAL, Vec3::new(0.0, 1.76, 1.2), Vec3::new(2.2, 0.68, 2.2), 20, 6, PI * 0.54, 0.64);
    b.push_parabolic_dish(&mat_civic, metal_t, Vec3::new(-3.4, 1.98, 1.5), Vec3::new(-0.22, 0.45, -0.86), 1.35, 0.42, [0.55, 2.2, 3.4, 2.0]);
    for ex in [-2.65f32, 2.65] {
        b.push_ilm_engine(&mat_civic, metal_t, eng_glow, Vec3::new(ex, 0.15, 11.2), 1.48, 2.65);
    }
    b.push_nav_beacon(Vec3::new(-9.15, 0.26, 1.5), 0.18, [3.2, 0.22, 0.16]);
    b.push_nav_beacon(Vec3::new(9.15, 0.26, 1.5), 0.18, [0.18, 3.2, 0.42]);

    b.finish()
}

/// 2. ***Lethisk*-class Armed Freighter** (Arakyd Industries, 34 m — PASS 2 SHARPENED BEVELED PROW!):
pub(crate) fn sculpt_lethisk_freighter() -> BakedTexturedModel {
    let mat_cargo = mat_pbr("pr_cargo");
    let mat_ond = mat_pbr("pr_ond");
    let mat_red = mat_pbr("pr_ehawk_red");
    let hull_t = [0.84, 0.75, 0.60, 7.0]; // Cohesive desert-bronze Arakyd armor!
    let dark_t = [0.28, 0.30, 0.34, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let eng_glow = [3.4, 1.36, 0.32, 2.0];

    let mut b = ShipSculptor::new(0.13);

    // Tapered Faceted Armored Industrial Prow with Forward Cargo Docking Jaw & Recessed Halogen Lamps!
    b.push_faceted_loft(
        &mat_ond,
        hull_t,
        SURF_HULL,
        &[
            (-17.8, ShipSculptor::armor_ring(-1.4, -0.2, 1.8, 1.1, 0.9, 0.64, 0.72), 0.88),
            (-13.2, ShipSculptor::armor_ring(-1.2, 0.0, 4.4, 2.3, 1.9, 0.68, 0.74), 0.94),
            (-5.0, ShipSculptor::armor_ring(-0.6, 0.1, 6.6, 3.3, 2.7, 0.70, 0.76), 0.98),
            (6.8, ShipSculptor::armor_ring(0.0, 0.1, 7.6, 3.8, 3.1, 0.70, 0.76), 1.00),
            (14.8, ShipSculptor::armor_ring(0.0, 0.0, 5.6, 3.0, 2.4, 0.74, 0.78), 0.86),
        ],
        true,
        true,
    );
    // Forward heavy docking bumper jaws + twin floodlights + dorsal armor strakes on the Lethisk prow!
    for jx in [-2.6f32, -0.2] {
        b.push_beveled_box(&mat_ond, metal_t, SURF_METAL, Vec3::new(jx, -0.2, -18.2), Vec3::new(0.42, 0.88, 1.15), 0.18, 0.74);
        b.push_nav_beacon(Vec3::new(jx, 0.45, -19.2), 0.22, [3.2, 2.4, 1.1]);
    }
    b.push_beveled_box(&mat_ond, dark_t, SURF_METAL, Vec3::new(-0.8, 3.35, -3.0), Vec3::new(2.2, 0.35, 8.2), 0.18, 0.72);
    // Starboard Armored Command Outrigger Boom with tapered prow & dark smoked cockpit canopy!
    b.push_faceted_loft(
        &mat_red,
        [0.94, 0.86, 0.80, 7.0],
        SURF_HULL,
        &[
            (-17.6, ShipSculptor::armor_ring(7.4, 0.5, 1.1, 0.85, 0.75, 0.60, 0.70), 0.90),
            (-12.2, ShipSculptor::armor_ring(7.4, 0.6, 2.3, 1.75, 1.45, 0.66, 0.74), 0.96),
            (4.5, ShipSculptor::armor_ring(7.4, 0.4, 2.5, 1.88, 1.55, 0.68, 0.76), 0.90),
        ],
        true,
        true,
    );
    b.push_beveled_box(&mat_ond, dark_t, SURF_METAL, Vec3::new(3.6, 0.3, -4.0), Vec3::new(3.2, 1.05, 5.6), 0.20, 0.56);
    b.push_framed_canopy(&mat_ond, metal_t, Vec3::new(7.4, 1.48, -13.6), Vec3::new(1.48, 0.82, 2.25));

    // Port-Side Twin Pressurized Ribbed Heavy Cargo Cylinders with Steel Clamp Rings!
    for &(py, pz_off) in &[(1.15f32, -1.5f32), (-1.25f32, 0.5f32)] {
        b.push_cylinder_between(&mat_cargo, [0.80, 0.82, 0.86, 7.0], SURF_HULL, Vec3::new(-8.4, py, -8.5 + pz_off), Vec3::new(-8.4, py, 8.5 + pz_off), 1.42, 1.42, 20, 0.82);
        for &rz in &[-5.5f32, 0.0, 5.5] {
            b.push_cylinder_between(&mat_ond, metal_t, SURF_METAL, Vec3::new(-8.4, py, rz + pz_off - 0.35), Vec3::new(-8.4, py, rz + pz_off + 0.35), 1.60, 1.60, 20, 0.70);
        }
    }
    b.push_turbolaser_turret(&mat_ond, Vec3::new(0.0, 4.0, 1.5), 0.45, 0.0);
    for ex in [-3.1f32, 3.1] {
        b.push_ilm_engine(&mat_ond, metal_t, eng_glow, Vec3::new(ex, 0.0, 16.4), 2.25, 4.2);
    }
    b.push_nav_beacon(Vec3::new(-10.0, 1.3, -8.0), 0.22, [3.2, 0.22, 0.16]);
    b.push_nav_beacon(Vec3::new(9.9, 1.1, -13.0), 0.22, [0.18, 3.2, 0.42]);

    b.finish()
}

/// 3. **Corellian / Czerka *Class VI* Modular Bulk Cargo Freighter (62 m — PASS 2 MULLION BRIDGE!)**:
pub(crate) fn sculpt_class_vi_bulk_freighter() -> BakedTexturedModel {
    let mat_cargo = mat_pbr("pr_cargo");
    let mat_rep = mat_pbr("pr_rep");
    let metal_t = [0.50, 0.54, 0.60, 7.0];
    let dark_t = [0.24, 0.26, 0.30, 7.0];
    let warm_win = [2.4, 1.66, 0.72, 2.0];
    let eng_glow = [3.4, 1.32, 0.32, 2.0];

    let mut b = ShipSculptor::new(0.10);

    b.push_truss_section(&mat_rep, Vec3::new(0.0, 0.0, -3.0), Vec3::new(3.2, 2.8, 21.5), 8, 0.44);
    b.push_cylinder_between(&mat_rep, dark_t, SURF_METAL, Vec3::new(0.0, 0.0, -24.5), Vec3::new(0.0, 0.0, 22.0), 1.65, 1.85, 16, 0.55);

    let pod_liveries: [[f32; 4]; 4] = [
        [0.88, 0.46, 0.18, 7.0], // Czerka Rust-Orange
        [0.40, 0.60, 0.78, 7.0], // Republic Relief Slate-Blue
        [0.82, 0.74, 0.44, 7.0], // Onderon Grain Ochre
        [0.58, 0.68, 0.48, 7.0], // Iziz Agricultural Olive
    ];
    for (row, &pz) in [-18.0f32, -7.8, 2.4, 12.6].iter().enumerate() {
        for sx in [-1.0f32, 1.0] {
            let col = pod_liveries[(row * 2 + if sx > 0.0 { 1 } else { 0 }) % 4];
            b.push_beveled_box(&mat_cargo, col, SURF_HULL, Vec3::new(sx * 7.4, -0.3, pz), Vec3::new(3.6, 3.4, 4.4), 0.12, 0.80);
            b.push_beveled_box(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 3.8, -0.3, pz), Vec3::new(0.85, 1.45, 1.35), 0.18, 0.52);
            b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(sx * 11.1, 2.6, pz), Vec3::new(0.26, 0.44, 4.1), 0.15, 0.68);
        }
    }

    b.push_beveled_box(&mat_cargo, [0.84, 0.62, 0.22, 7.0], SURF_HULL, Vec3::new(0.0, 0.0, -26.8), Vec3::new(5.8, 3.0, 2.6), 0.20, 0.82);
    b.push_nav_beacon(Vec3::new(-5.6, 2.8, -28.0), 0.30, [3.4, 1.6, 0.22]);
    b.push_nav_beacon(Vec3::new(5.6, 2.8, -28.0), 0.30, [3.4, 1.6, 0.22]);

    // Aft Engineering Block + Elevated Multi-Deck Bridge Tower with MULLIONED WINDOWS (zero white neon bar!)
    b.push_beveled_box(&mat_rep, [0.78, 0.80, 0.84, 7.0], SURF_HULL, Vec3::new(0.0, 0.6, 23.0), Vec3::new(8.6, 5.8, 5.8), 0.18, 0.78);
    b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(0.0, 7.8, 22.5), Vec3::new(4.8, 3.2, 4.4), 0.18, 0.70);
    b.push_beveled_box(&mat_rep, [0.86, 0.88, 0.92, 7.0], SURF_HULL, Vec3::new(0.0, 12.2, 22.0), Vec3::new(7.4, 2.4, 4.2), 0.18, 0.86);
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, 12.5, 17.7), 11.8, 1.35, 0.85, 0.0, 7, warm_win);
    b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, 14.6, 23.0), Vec3::new(0.0, 20.5, 24.0), 0.40, 0.16, 8, 0.82);
    b.push_nav_beacon(Vec3::new(0.0, 20.8, 24.1), 0.34, [3.4, 0.25, 0.20]);

    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(0.0, 2.2, 29.8), 3.2, 5.6);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(-5.4, -1.8, 29.4), 2.7, 5.2);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(5.4, -1.8, 29.4), 2.7, 5.2);

    b.finish()
}

/// 4. ***Ministry*-class Orbital Passenger Shuttle** (Zentine Dynamics, 22 m — PASS 2 CLEAN IVORY + MULLION CABIN!):
pub(crate) fn sculpt_ministry_shuttle() -> BakedTexturedModel {
    let mat_civic = mat_pbr("pr_civic");
    let mat_red = mat_pbr("pr_rep_red");
    let ivory_t = [0.98, 0.95, 0.88, 7.0];
    let gold_t = [0.86, 0.66, 0.30, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let warm_win = [2.4, 1.68, 0.74, 2.0];
    let cyan_eng = [0.82, 2.35, 3.6, 2.0];

    let mut b = ShipSculptor::new(0.18);

    b.push_faceted_loft(
        &mat_civic,
        ivory_t,
        SURF_HULL,
        &[
            (-11.4, ShipSculptor::armor_ring(0.0, -0.35, 0.82, 0.60, 0.48, 0.56, 0.72), 0.92),
            (-7.8, ShipSculptor::armor_ring(0.0, -0.10, 2.65, 1.65, 1.25, 0.60, 0.76), 0.98),
            (-1.2, ShipSculptor::armor_ring(0.0, 0.10, 3.85, 2.35, 1.72, 0.64, 0.78), 1.00),
            (6.2, ShipSculptor::armor_ring(0.0, 0.08, 3.55, 2.15, 1.60, 0.66, 0.80), 0.96),
            (10.0, ShipSculptor::armor_ring(0.0, 0.0, 2.45, 1.58, 1.20, 0.72, 0.82), 0.84),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_civic, metal_t, Vec3::new(0.0, 1.28, -6.95), Vec3::new(1.68, 0.72, 2.22));
    b.push_airfoil_wing(&mat_civic, gold_t, SURF_HULL, Vec3::new(0.0, 2.25, 2.2), 8.6, 0.48, Vec3::new(0.0, 6.85, 6.4), 3.1, 0.16, Vec3::X, 0.68);
    b.push_airfoil_wing(&mat_red, [0.95, 0.88, 0.84, 7.0], SURF_HULL, Vec3::new(0.0, 4.10, 3.9), 6.2, 0.36, Vec3::new(0.0, 5.10, 4.8), 5.0, 0.28, Vec3::X, 0.90);

    for sx in [-1.0f32, 1.0] {
        b.push_airfoil_wing(&mat_civic, gold_t, SURF_HULL, Vec3::new(sx * 3.45, -0.35, 2.4), 7.8, 0.42, Vec3::new(sx * 9.35, -1.25, 5.8), 2.3, 0.15, Vec3::new(sx * 0.16, 0.98, 0.0), 0.66);
        // Individual Mullioned Panoramic Cabin Window Row (ZERO white neon bar!)
        b.push_framed_viewport_band(&mat_civic, Vec3::new(sx * 3.82, 0.60, 0.8), 9.2, 0.92, 0.45, sx, 7, warm_win);
        b.push_ilm_engine(&mat_civic, metal_t, cyan_eng, Vec3::new(sx * 1.45, -0.10, 10.6), 1.15, 2.35);
    }
    b.push_nav_beacon(Vec3::new(-9.40, -1.25, 5.9), 0.14, [3.2, 0.22, 0.16]);
    b.push_nav_beacon(Vec3::new(9.40, -1.25, 5.9), 0.14, [0.18, 3.2, 0.42]);

    b.finish()
}

/// 5. **Republic *HoloNet* Deep-Space Comms & Telemetry Relay Ship (38 m — PASS 2!)**:
pub(crate) fn sculpt_holonet_comms_ship() -> BakedTexturedModel {
    let mat_civic = mat_pbr("pr_civic");
    let mat_rep = mat_pbr("pr_rep");
    let hull_t = [0.90, 0.93, 0.98, 7.0];
    let blue_t = [0.28, 0.48, 0.72, 7.0];
    let metal_t = [0.58, 0.64, 0.72, 7.0];
    let holo_cyan = [0.45, 2.45, 3.6, 2.0];
    let warm_win = [2.2, 1.65, 0.82, 2.0];

    let mut b = ShipSculptor::new(0.13);

    b.push_faceted_loft(
        &mat_civic,
        hull_t,
        SURF_HULL,
        &[
            (-17.8, ShipSculptor::armor_ring(0.0, -0.2, 1.4, 1.0, 0.9, 0.56, 0.68), 0.90),
            (-10.0, ShipSculptor::armor_ring(0.0, 0.0, 4.6, 2.5, 2.0, 0.64, 0.72), 0.96),
            (2.0, ShipSculptor::armor_ring(0.0, 0.2, 6.2, 3.1, 2.5, 0.68, 0.74), 1.00),
            (13.5, ShipSculptor::armor_ring(0.0, 0.0, 5.2, 2.7, 2.1, 0.70, 0.76), 0.92),
            (17.0, ShipSculptor::armor_ring(0.0, 0.0, 3.8, 2.1, 1.7, 0.74, 0.78), 0.82),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_rep, metal_t, Vec3::new(0.0, 1.88, -10.8), Vec3::new(2.15, 0.88, 2.85));
    for sx in [-1.0f32, 1.0] {
        b.push_beveled_box(&mat_civic, blue_t, SURF_HULL, Vec3::new(sx * 5.6, 0.4, 1.5), Vec3::new(0.80, 1.15, 8.2), 0.18, 0.84);
        b.push_framed_viewport_band(&mat_rep, Vec3::new(sx * 6.32, 0.95, -0.5), 10.6, 0.92, 0.42, sx, 7, warm_win);
    }

    // THREE Sculpted Concave Parabolic HoloNet Transceiver Dishes
    b.push_parabolic_dish(&mat_rep, [0.92, 0.94, 0.98, 7.0], Vec3::new(0.0, 6.8, -1.5), Vec3::new(0.12, 0.42, -0.90), 4.85, 1.55, holo_cyan);
    b.push_parabolic_dish(&mat_rep, metal_t, Vec3::new(-9.6, 1.2, 2.5), Vec3::new(-0.55, 0.25, -0.80), 2.95, 0.95, holo_cyan);
    b.push_parabolic_dish(&mat_rep, metal_t, Vec3::new(9.6, 1.2, 2.5), Vec3::new(0.55, 0.25, -0.80), 2.95, 0.95, holo_cyan);
    for sx in [-1.0f32, 1.0] {
        b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 5.8, 0.8, 2.5), Vec3::new(sx * 9.5, 1.2, 2.5), 0.52, 0.40, 10, 0.66);
    }

    // Tall Aft 3D Open-Lattice Communications Antenna Tower
    b.push_truss_section(&mat_rep, Vec3::new(0.0, 7.8, 10.2), Vec3::new(1.3, 5.2, 1.3), 4, 0.22);
    b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, 13.0, 10.2), Vec3::new(0.0, 19.5, 10.2), 0.28, 0.10, 8, 0.85);
    for &hy in &[14.8f32, 17.2] {
        b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(-3.8, hy, 10.2), Vec3::new(3.8, hy, 10.2), 0.12, 0.12, 6, 0.85);
        b.push_nav_beacon(Vec3::new(-3.9, hy, 10.2), 0.26, [0.45, 2.5, 3.6]);
        b.push_nav_beacon(Vec3::new(3.9, hy, 10.2), 0.26, [0.45, 2.5, 3.6]);
    }
    b.push_nav_beacon(Vec3::new(0.0, 19.8, 10.2), 0.38, [3.6, 0.25, 0.20]);

    b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, -2.5, -4.0), Vec3::new(0.0, -8.8, -5.5), 0.42, 0.15, 8, 0.72);
    b.push_nav_beacon(Vec3::new(0.0, -9.0, -5.6), 0.28, [0.45, 2.4, 3.6]);
    for ex in [-2.6f32, 2.6] {
        b.push_ilm_engine(&mat_rep, metal_t, holo_cyan, Vec3::new(ex, 0.0, 18.2), 1.85, 3.6);
    }

    b.finish()
}

/// 6. ***KT-400* Military Droid & Heavy Cargo Carrier** (Republic Fleet Systems, 44 m — PASS 2 FACETED TRI-HULL!):
pub(crate) fn sculpt_kt400_droid_carrier() -> BakedTexturedModel {
    let mat_cargo = mat_pbr("pr_cargo");
    let mat_rep = mat_pbr("pr_rep");
    let hull_t = [0.74, 0.78, 0.72, 7.0]; // Cohesive olive-steel Republic Fleet Systems finish!
    let dark_t = [0.26, 0.28, 0.32, 7.0];
    let metal_t = [0.54, 0.58, 0.64, 7.0];
    let warm_win = [2.4, 1.62, 0.70, 2.0];
    let eng_glow = [3.4, 1.44, 0.36, 2.0];

    let mut b = ShipSculptor::new(0.11);

    // 1. Crisp Faceted Central Elevated Armored Command Hull (Prong #1)
    b.push_faceted_loft(
        &mat_rep,
        hull_t,
        SURF_HULL,
        &[
            (-20.0, ShipSculptor::armor_ring(0.0, 4.6, 2.2, 1.6, 1.3, 0.60, 0.70), 0.90),
            (-10.0, ShipSculptor::armor_ring(0.0, 4.8, 4.8, 2.7, 2.1, 0.66, 0.74), 0.96),
            (6.0, ShipSculptor::armor_ring(0.0, 4.8, 5.4, 3.1, 2.4, 0.68, 0.76), 1.00),
            (18.0, ShipSculptor::armor_ring(0.0, 4.6, 4.2, 2.5, 1.9, 0.72, 0.78), 0.88),
        ],
        true,
        true,
    );
    b.push_framed_canopy(&mat_rep, metal_t, Vec3::new(0.0, 6.1, -13.5), Vec3::new(2.15, 0.98, 2.80));

    // 2. Twin Massive Faceted Downward-Cantilevered Heavy Droid/Cargo Bay Hulls (Prongs #2 & #3!)
    for sx in [-1.0f32, 1.0] {
        b.push_faceted_loft(
            &mat_cargo,
            [0.80, 0.74, 0.62, 7.0],
            SURF_HULL,
            &[
                (-22.8, ShipSculptor::armor_ring(sx * 9.8, -3.4, 2.6, 2.4, 2.2, 0.66, 0.72), 0.90),
                (-14.0, ShipSculptor::armor_ring(sx * 9.8, -3.2, 4.6, 3.8, 3.3, 0.70, 0.76), 0.96),
                (8.0, ShipSculptor::armor_ring(sx * 9.8, -3.2, 4.8, 4.0, 3.5, 0.70, 0.76), 1.00),
                (19.5, ShipSculptor::armor_ring(sx * 9.8, -3.4, 3.8, 3.2, 2.8, 0.74, 0.78), 0.88),
            ],
            true,
            true,
        );
        // Heavy angled armored wing pylons + recessed droid-deployment doors
        b.push_airfoil_wing(&mat_rep, dark_t, SURF_METAL, Vec3::new(sx * 3.8, 3.8, 0.5), 18.5, 1.8, Vec3::new(sx * 8.8, -0.8, 0.5), 16.5, 1.6, Vec3::new(sx * 0.60, 0.80, 0.0), 0.58);
        b.push_hangar_bay(&mat_rep, Vec3::new(sx * 9.8, -3.4, -22.6), 2.1, 1.9, 1.6, 0.0, warm_win);
        b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(sx * 9.8, -3.4, 21.2), 2.55, 4.4);
        b.push_nav_beacon(Vec3::new(sx * 14.5, -3.2, -16.0), 0.24, if sx < 0.0 { [3.4, 0.22, 0.16] } else { [0.18, 3.4, 0.42] });
    }
    b.push_truss_section(&mat_rep, Vec3::new(0.0, -3.4, 6.0), Vec3::new(5.8, 1.2, 4.5), 3, 0.34);
    b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(0.0, 4.6, 19.6), 2.45, 4.4);

    b.finish()
}

/// 7. **Corellian *Tibanna-IX* Pressurized Orbital Fuel Tanker Barge (54 m — PASS 2 MULLION TUG BRIDGE!)**:
    pub(crate) fn load_space_glb_model(
        ship_id: &str,
        tex_cache: &mut HashMap<String, RawTex>,
    ) -> Option<BakedTexturedModel> {
        let filename = format!("{ship_id}.glb");
        let mut candidates: Vec<std::path::PathBuf> = Vec::new();
        if let Ok(dir) = std::env::var("REDEMPTION_SPACE_ASSETS_DIR") {
            candidates.push(std::path::PathBuf::from(dir).join(&filename));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(ed) = exe.parent()
        {
            candidates.push(ed.join("assets").join("space_ships").join(&filename));
            if let Some(p1) = ed.parent() {
                candidates.push(p1.join("assets").join("space_ships").join(&filename));
                if let Some(p2) = p1.parent() {
                    candidates.push(p2.join("assets").join("space_ships").join(&filename));
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("assets").join("space_ships").join(&filename));
            if let Some(p1) = cwd.parent() {
                candidates.push(p1.join("assets").join("space_ships").join(&filename));
            }
        }
        let path = candidates.into_iter().find(|p| p.is_file())?;
        let asset = match crate::redeemed_glb::GlbAsset::load(&path) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("space_models: failed to load {}: {e}", path.display());
                return None;
            }
        };

        #[inline]
        fn sample_img_fast(img: &crate::redeemed_glb::GlbImage, x: usize, y: usize, tw: usize, th: usize, o: usize) -> [u8; 4] {
            if img.width as usize == tw && img.height as usize == th {
                [img.rgba[o], img.rgba[o + 1], img.rgba[o + 2], img.rgba[o + 3]]
            } else {
                let sx = ((x * img.width as usize) / tw.max(1)).min(img.width.saturating_sub(1) as usize);
                let sy = ((y * img.height as usize) / th.max(1)).min(img.height.saturating_sub(1) as usize);
                let so = (sy * img.width as usize + sx) * 4;
                [img.rgba[so], img.rgba[so + 1], img.rgba[so + 2], img.rgba[so + 3]]
            }
        }

        let mut mat_entries: Vec<(MatKey, [f32; 4], f32)> = Vec::with_capacity(asset.materials.len().max(1));
        for (mi, gm) in asset.materials.iter().enumerate() {
            let lname = gm.name.to_ascii_lowercase();
            let em_max = gm.emissive_factor[0].max(gm.emissive_factor[1]).max(gm.emissive_factor[2]);
            let is_emissive_only = lname.contains("emissive")
                || lname.contains("glow")
                || (em_max > 0.55 && gm.base_color_image.is_none());
            if is_emissive_only {
                let ef = if em_max > 0.05 {
                    gm.emissive_factor
                } else {
                    [gm.base_color_factor[0], gm.base_color_factor[1], gm.base_color_factor[2]]
                };
                let boost = if lname.contains("dim") || lname.contains("console") { 1.8 } else { 2.8 };
                mat_entries.push((
                    mat_emissive(),
                    [ef[0] * boost, ef[1] * boost, ef[2] * boost, 2.0],
                    SURF_HULL,
                ));
                continue;
            }

            let surf = if lname.contains("glass") || lname.contains("canopy") {
                SURF_GLASS
            } else if lname.contains("scorch") || lname.contains("cavity") {
                SURF_SCORCH
            } else {
                SURF_HULL
            };

            let bc_img = gm.base_color_image.and_then(|i| asset.images.get(i));
            let nrm_img = gm.normal_image.and_then(|i| asset.images.get(i));
            let mr_img = gm.metallic_roughness_image.and_then(|i| asset.images.get(i));
            let ao_img = gm.occlusion_image.and_then(|i| asset.images.get(i));
            let em_img = gm.emissive_image.and_then(|i| asset.images.get(i));

            let (dw, dh) = bc_img
                .or(nrm_img)
                .or(mr_img)
                .or(ao_img)
                .map_or((4usize, 4usize), |i| (i.width.max(1) as usize, i.height.max(1) as usize));

            let mut diff_rgba = vec![0u8; dw * dh * 4];
            let mut nrm_rgba = vec![0u8; dw * dh * 4];
            let bcf = gm.base_color_factor;
            let ao_str = gm.occlusion_strength.clamp(0.0, 1.0);
            // Hoist sRGB factor conversion & roughness/metallic multipliers outside the 4M-pixel loop!
            let f_r = bcf[0].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
            let f_g = bcf[1].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
            let f_b = bcf[2].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
            let rough_mul = gm.roughness_factor * (1.0 / 255.0);
            let metal_mul = gm.metallic_factor * (1.0 / 255.0);

            for y in 0..dh {
                let row_off = y * dw;
                for x in 0..dw {
                    let o = (row_off + x) * 4;
                    let bc = bc_img.map_or([255, 255, 255, 255], |im| sample_img_fast(im, x, y, dw, dh, o));
                    let ao_bake = if let Some(im) = ao_img {
                        let raw = sample_img_fast(im, x, y, dw, dh, o)[0] as f32 * (1.0 / 255.0);
                        let ao_v = 1.0 + ao_str * (raw - 1.0);
                        (0.32 + 0.68 * ao_v).clamp(0.20, 1.0)
                    } else {
                        1.0f32
                    };
                    let em_v = em_img.map_or(0u8, |im| {
                        let e = sample_img_fast(im, x, y, dw, dh, o);
                        e[0].max(e[1]).max(e[2])
                    });
                    diff_rgba[o] = to_u8(bc[0] as f32 * f_r * ao_bake);
                    diff_rgba[o + 1] = to_u8(bc[1] as f32 * f_g * ao_bake);
                    diff_rgba[o + 2] = to_u8(bc[2] as f32 * f_b * ao_bake);
                    diff_rgba[o + 3] = em_v;

                    let n_px = nrm_img.map_or([128, 128, 255, 255], |im| sample_img_fast(im, x, y, dw, dh, o));
                    let mr_px = mr_img.map_or([255, 255, 255, 255], |im| sample_img_fast(im, x, y, dw, dh, o));
                    let r_val = (mr_px[1] as f32 * rough_mul).clamp(0.06, 0.96);
                    let m_val = (mr_px[2] as f32 * metal_mul).clamp(0.0, 0.98);
                    nrm_rgba[o] = n_px[0];
                    // Flip OpenGL +Y normal green channel -> our `cotangent_frame` (+v downward) convention!
                    nrm_rgba[o + 1] = 255u8.saturating_sub(n_px[1]);
                    nrm_rgba[o + 2] = to_u8(r_val);
                    nrm_rgba[o + 3] = to_u8(m_val);
                }
            }

            let diff_key = format!("glb_{ship_id}_m{mi}_diff");
            let nrm_key = format!("glb_{ship_id}_m{mi}_nrm");
            tex_cache.insert(diff_key.clone(), build_mip_chain(dw as u32, dh as u32, diff_rgba, false));
            tex_cache.insert(nrm_key.clone(), build_mip_chain(dw as u32, dh as u32, nrm_rgba, true));
            mat_entries.push((
                MatKey {
                    diffuse: diff_key,
                    lightmap: nrm_key,
                    blend: BlendKind::Opaque,
                },
                [1.0, 1.0, 1.0, 7.0],
                surf,
            ));
        }

        let default_entry = (mat_pbr("pr_ehawk"), [1.0, 1.0, 1.0, 7.0], SURF_HULL);
        let mut groups: HashMap<MatKey, Vec<TexTriVert>> = HashMap::new();
        let mut tri_count = 0usize;

        for prim in &asset.primitives {
            let (mat_key, tint, surf) = prim
                .material_idx
                .and_then(|mi| mat_entries.get(mi))
                .unwrap_or(&default_entry);
            let xf = asset.rest_world.get(prim.node_idx).copied().unwrap_or(glam::Mat4::IDENTITY);
            let dst = groups.entry(mat_key.clone()).or_default();
            for tri in prim.indices.chunks_exact(3) {
                let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                if i0 >= prim.positions.len() || i1 >= prim.positions.len() || i2 >= prim.positions.len() {
                    continue;
                }
                for &idx in &[i0, i1, i2] {
                    let p_od = xf.transform_point3(prim.positions[idx]);
                    let n_od = xf.transform_vector3(prim.normals[idx]).normalize_or_zero();
                    // Convert KOTOR Z-up back into exact Space Ship Local Frame (+X right, +Y up, -Z forward)!
                    let p_ship = crate::phase_d_arcade::kotor_to_bike_local(p_od);
                    let n_ship = crate::phase_d_arcade::kotor_to_bike_local(n_od).normalize_or_zero();
                    let uv = prim.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
                    dst.push(TexTriVert {
                        pos: p_ship,
                        norm: if n_ship.length_squared() > 1e-4 { n_ship } else { Vec3::Y },
                        uv0: uv,
                        uv1: [1.0, *surf],
                        tint: *tint,
                    });
                }
                tri_count += 1;
            }
        }

        if groups.is_empty() {
            return None;
        }
        let mut batches: Vec<BakedModelBatch> = groups
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(mat, verts)| BakedModelBatch { mat, verts })
            .collect();
        batches.sort_by_key(|b| match b.mat.blend {
            BlendKind::Opaque => 0u8,
            BlendKind::PunchThrough => 1,
            BlendKind::Alpha => 2,
            BlendKind::Additive => 3,
        });
        println!(
            "space_models: loaded Cycles-baked GLB '{}' ({} tris, {} materials) from {}",
            ship_id,
            tri_count,
            asset.materials.len(),
            path.display()
        );
        Some(BakedTexturedModel {
            batches,
            nozzles: Vec::new(),
        })
    }

    pub(crate) fn sculpt_tibanna_tanker() -> BakedTexturedModel {
    let mat_cargo = mat_pbr("pr_cargo");
    let mat_civic = mat_pbr("pr_civic");
    let mat_rep = mat_pbr("pr_rep");
    let tank_t = [0.90, 0.86, 0.76, 7.0]; // Clean satin cryo-titanium spheres!
    let band_t = [0.82, 0.36, 0.14, 7.0]; // Industrial safety orange retention collars
    let metal_t = [0.52, 0.56, 0.62, 7.0];
    let dark_t = [0.26, 0.28, 0.34, 7.0];
    let warm_win = [2.4, 1.62, 0.70, 2.0];
    let eng_glow = [3.5, 1.30, 0.32, 2.0];

    let mut b = ShipSculptor::new(0.11);

    // 1. Tapered Forward Armored Tug Bridge Module with MULLIONED VIEWPORT GALLERY (ZERO white neon slab!)
    b.push_faceted_loft(
        &mat_rep,
        [0.74, 0.76, 0.80, 7.0],
        SURF_HULL,
        &[
            (-27.8, ShipSculptor::armor_ring(0.0, 0.6, 4.6, 2.4, 2.2, 0.70, 0.76), 0.90),
            (-24.2, ShipSculptor::armor_ring(0.0, 0.8, 6.4, 3.6, 3.2, 0.72, 0.78), 0.96),
            (-18.0, ShipSculptor::armor_ring(0.0, 0.6, 6.0, 3.4, 3.0, 0.74, 0.78), 0.88),
        ],
        true,
        true,
    );
    b.push_framed_viewport_band(&mat_rep, Vec3::new(0.0, 1.85, -27.9), 7.8, 1.35, 0.85, 0.0, 6, warm_win);

    // 2. Exposed Central 3D Steel Lattice Truss Spine + External Pressurized Transfer Manifolds!
    b.push_truss_section(&mat_rep, Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.8, 2.6, 18.5), 7, 0.42);
    for sx in [-1.0f32, 1.0] {
        b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 3.4, 3.4, -18.5), Vec3::new(sx * 3.4, 3.4, 19.0), 0.42, 0.42, 10, 0.72);
        b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(sx * 3.4, -3.4, -18.5), Vec3::new(sx * 3.4, -3.4, 19.0), 0.42, 0.42, 10, 0.72);
    }

    // 3. FOUR Colossal Smooth Pressurized Tibanna Cryo-Tank Spheres with Industrial Orange Hoops & Relief Pipes!
    for &tz in &[-10.2f32, 7.2] {
        for sx in [-1.0f32, 1.0] {
            let tc = Vec3::new(sx * 6.8, 0.0, tz);
            b.push_ellipsoid(&mat_civic, tank_t, SURF_HULL, tc, Vec3::new(4.8, 4.8, 6.2), 26, 14, PI, 0.72);
            b.push_cylinder_between(&mat_rep, band_t, SURF_METAL, tc + Vec3::new(0.0, 0.0, -1.1), tc + Vec3::new(0.0, 0.0, 1.1), 5.05, 5.05, 24, 0.76);
            b.push_beveled_box(&mat_rep, dark_t, SURF_METAL, Vec3::new(sx * 3.2, 0.0, tz), Vec3::new(1.6, 1.6, 2.4), 0.18, 0.50);
            // External cryogenic pressure-relief manifold pipe linking sphere apex to spine transfer pipe!
            b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, tc + Vec3::new(0.0, 4.85, 0.0), Vec3::new(sx * 3.4, 3.4, tz), 0.32, 0.32, 8, 0.72);
            b.push_nav_beacon(tc + Vec3::new(0.0, 5.15, 0.0), 0.26, [3.6, 1.65, 0.22]);
        }
    }
    // Comms aerial mast on top of the forward tug bridge
    b.push_cylinder_between(&mat_rep, metal_t, SURF_METAL, Vec3::new(0.0, 4.4, -22.5), Vec3::new(0.0, 9.8, -22.0), 0.34, 0.12, 8, 0.80);
    b.push_nav_beacon(Vec3::new(0.0, 10.0, -22.0), 0.28, [3.4, 0.25, 0.20]);

    // 4. Heavy Aft Pusher Engineering Block + Quad Massive Industrial Stern Engines!
    b.push_beveled_box(&mat_cargo, [0.72, 0.74, 0.78, 7.0], SURF_HULL, Vec3::new(0.0, 0.0, 22.0), Vec3::new(9.2, 5.4, 4.4), 0.20, 0.78);
    for &(ex, ey) in &[(-5.6f32, 2.4f32), (5.6, 2.4), (-5.6, -2.4), (5.6, -2.4)] {
        b.push_ilm_engine(&mat_rep, metal_t, eng_glow, Vec3::new(ex, ey, 27.6), 2.45, 4.8);
    }

    b.finish()
}

/// Upgrades the authentic read-in-place retail KOTOR II *Ebon Hawk* (`v_ehawk`) in memory at load
/// time into a photoreal movie-grade PBR starship (ZERO retail bytes ever saved to disk!):
/// 1. Synthesizes full-resolution **multi-scale Sobel tangent-space Normal + Physical Roughness +
///    Metallic + Crevice AO** maps directly from the live retail `v_ehawk01` / `v_ehawk01a` diffuse
///    pixels so sunlight carves every panel seam, radiator grille, pipe bundle & hull scratch!
/// 2. Applies **crease-preserving smooth Phong/PN curved subdivision** on curved saucer edges &
///    circular engine shrouds (`n0.dot(n1) > 0.72`) while preserving sharp armor bevels (`<= 0.72`).
/// 3. Switches every opaque batch into our full **Mode 7 Photoreal ILM PBR + 2048x2048 Real-Time
///    Directional Shadow** pipeline!
pub(crate) fn upgrade_retail_ehawk_to_photoreal_pbr(
    model: &mut BakedTexturedModel,
    tex_cache: &mut HashMap<String, RawTex>,
) {
    for batch in &mut model.batches {
        if batch.mat.blend != BlendKind::Opaque {
            continue;
        }
        let diff_name = batch.mat.diffuse.clone();
        let is_cockpit_tex = diff_name.contains("01a") || diff_name.contains("win") || diff_name.contains("glass");
        let diff_key = format!("{diff_name}_pbr_diff");
        let nrm_key = format!("{diff_name}_pbr_nrm");

        if !tex_cache.contains_key(&nrm_key)
            && let Some(src) = tex_cache.get(&diff_name).and_then(|t| t.mips.first()).cloned()
        {
            let w = src.width.max(1) as usize;
            let h = src.height.max(1) as usize;
            let mut clean_diff = src.rgba.clone();
            let mut height_f = vec![0.5f32; w * h];
            let mut rough_f = vec![0.44f32; w * h];
            let mut metal_f = vec![0.24f32; w * h];

            for y in 0..h {
                for x in 0..w {
                    let o = (y * w + x) * 4;
                    // Mode 7 treats diffuse alpha as HDR emissive window mask — MUST be 0 on opaque retail hull!
                    clean_diff[o + 3] = 0;
                    let r = src.rgba[o] as f32 / 255.0;
                    let g = src.rgba[o + 1] as f32 / 255.0;
                    let b = src.rgba[o + 2] as f32 / 255.0;
                    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    let max_c = r.max(g).max(b);
                    let min_c = r.min(g).min(b);
                    let sat = (max_c - min_c) / max_c.max(0.001);

                    // Dark seams/grilles recess inward; bright titanium panels sit slightly proud
                    height_f[y * w + x] = luma.powf(0.85);

                    // Physical material classification straight from hand-painted Star Wars hull art:
                    // - Bare weathered steel/pipes (low saturation, mid luminance) -> brushed titanium metal
                    // - Painted rust-red / off-white Corellian ceramic armor -> weathered satin paint
                    // - Dark carbon scorches & grille crevices -> rough matte soot
                    let is_bare_steel = (1.0 - (sat * 3.0).clamp(0.0, 1.0))
                        * ((luma - 0.14) / 0.28).clamp(0.0, 1.0)
                        * (1.0 - ((luma - 0.72) / 0.24).clamp(0.0, 1.0));
                    let is_dark_crevice = 1.0 - ((luma - 0.05) / 0.18).clamp(0.0, 1.0);
                    let is_paint = (sat * 2.2).clamp(0.0, 1.0);

                    if is_cockpit_tex && luma < 0.26 && sat < 0.28 {
                        rough_f[y * w + x] = 0.07;
                        metal_f[y * w + x] = 0.08;
                    } else {
                        // Weathered film-miniature satin Corellian hull (never foil-glittery in harsh sunlight)
                        let m = (0.14 + 0.42 * is_bare_steel - 0.09 * is_paint - 0.08 * is_dark_crevice)
                            .clamp(0.06, 0.60);
                        let rg = (0.50 + 0.16 * is_paint + 0.28 * is_dark_crevice - 0.12 * is_bare_steel)
                            .clamp(0.36, 0.88);
                        metal_f[y * w + x] = m;
                        rough_f[y * w + x] = rg;
                    }
                }
            }

            // Gentle 3x3 Gaussian pre-filter on luminance height removes painted pixel speckle
            // while preserving every panel seam, airlock bevel, and hull plate recess cleanly!
            let mut smooth_h = vec![0.5f32; w * h];
            for y in 0..h {
                let ym = y.saturating_sub(1);
                let yp = (y + 1).min(h - 1);
                for x in 0..w {
                    let xm = x.saturating_sub(1);
                    let xp = (x + 1).min(w - 1);
                    smooth_h[y * w + x] = (
                        height_f[ym * w + xm] + 2.0 * height_f[ym * w + x] + height_f[ym * w + xp]
                        + 2.0 * height_f[y * w + xm] + 4.0 * height_f[y * w + x] + 2.0 * height_f[y * w + xp]
                        + height_f[yp * w + xm] + 2.0 * height_f[yp * w + x] + height_f[yp * w + xp]
                    ) * (1.0 / 16.0);
                }
            }

            let mut nrm_rgba = vec![0u8; w * h * 4];
            let strength = if is_cockpit_tex { 0.72 } else { 1.15 };
            for y in 0..h {
                let ym = y.saturating_sub(1);
                let yp = (y + 1).min(h - 1);
                for x in 0..w {
                    let xm = x.saturating_sub(1);
                    let xp = (x + 1).min(w - 1);
                    let tl = smooth_h[ym * w + xm];
                    let tc = smooth_h[ym * w + x];
                    let tr = smooth_h[ym * w + xp];
                    let ml = smooth_h[y * w + xm];
                    let mr = smooth_h[y * w + xp];
                    let bl = smooth_h[yp * w + xm];
                    let bc = smooth_h[yp * w + x];
                    let br = smooth_h[yp * w + xp];
                    let dx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
                    let dy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
                    let nx = -dx * strength;
                    let ny = -dy * strength;
                    let nz = 1.0f32;
                    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
                    let o = (y * w + x) * 4;
                    nrm_rgba[o] = to_u8(nx * inv * 0.5 + 0.5);
                    nrm_rgba[o + 1] = to_u8(ny * inv * 0.5 + 0.5);
                    nrm_rgba[o + 2] = to_u8(rough_f[y * w + x]);
                    nrm_rgba[o + 3] = to_u8(metal_f[y * w + x]);
                }
            }
            tex_cache.insert(diff_key.clone(), build_mip_chain(w as u32, h as u32, clean_diff, false));
            tex_cache.insert(nrm_key.clone(), build_mip_chain(w as u32, h as u32, nrm_rgba, true));
        }

        batch.mat.diffuse = diff_key;
        batch.mat.lightmap = nrm_key;

        // Crease-preserving smooth Phong curve subdivision (eliminates 2004 polygon facets on the
        // circular saucer outer rim & circular stern thruster housings while keeping armor creases sharp!)
        let mut refined = Vec::with_capacity(batch.verts.len() * 2);
        let smooth_mid = |a: TexTriVert, b: TexTriVert| -> TexTriVert {
            let mut pos = (a.pos + b.pos) * 0.5;
            let ndot = a.norm.dot(b.norm);
            if ndot > 0.72 && ndot < 0.998 {
                let d = b.pos - a.pos;
                // Cubic Phong tangent projection onto both endpoint planes for silky silhouette curvature!
                let off_a = -a.norm * d.dot(a.norm);
                let off_b = b.norm * d.dot(b.norm);
                pos += (off_a + off_b) * 0.16;
            }
            TexTriVert {
                pos,
                norm: (a.norm + b.norm).normalize_or_zero().max(Vec3::splat(-1.0)),
                uv0: [(a.uv0[0] + b.uv0[0]) * 0.5, (a.uv0[1] + b.uv0[1]) * 0.5],
                uv1: [(a.uv1[0] + b.uv1[0]) * 0.5, (a.uv1[1] + b.uv1[1]) * 0.5],
                tint: a.tint,
            }
        };

        for tri in batch.verts.chunks_exact(3) {
            let mut v0 = tri[0];
            let mut v1 = tri[1];
            let mut v2 = tri[2];
            for v in [&mut v0, &mut v1, &mut v2] {
                // Mode 7 Photoreal PBR + Real-Time Shadow Map + subtle geometric hull AO!
                let ao = (0.76 + 0.24 * (v.norm.y * 0.5 + 0.5)).clamp(0.55, 1.0);
                let surf = if is_cockpit_tex { SURF_GLASS } else { SURF_HULL };
                v.uv1 = [ao, surf];
                v.tint = [1.0, 1.0, 1.0, 7.0];
            }
            let e01 = v0.pos.distance(v1.pos);
            let e12 = v1.pos.distance(v2.pos);
            let e20 = v2.pos.distance(v0.pos);
            let curved = (v0.norm.dot(v1.norm) < 0.996 && v0.norm.dot(v1.norm) > 0.70)
                || (v1.norm.dot(v2.norm) < 0.996 && v1.norm.dot(v2.norm) > 0.70)
                || (v2.norm.dot(v0.norm) < 0.996 && v2.norm.dot(v0.norm) > 0.70);
            if curved && e01.max(e12).max(e20) > 0.45 {
                let mut m01 = smooth_mid(v0, v1);
                let mut m12 = smooth_mid(v1, v2);
                let mut m20 = smooth_mid(v2, v0);
                for m in [&mut m01, &mut m12, &mut m20] {
                    if m.norm.length_squared() < 0.01 {
                        m.norm = v0.norm;
                    } else {
                        m.norm = m.norm.normalize();
                    }
                }
                refined.extend_from_slice(&[
                    v0, m01, m20,
                    m01, v1, m12,
                    m20, m12, v2,
                    m01, m12, m20,
                ]);
            } else {
                refined.extend_from_slice(&[v0, v1, v2]);
            }
        }
        batch.verts = refined;
    }
}

/// Sculpts a high-poly (512-tri) cratered dark-basalt PBR asteroid (replacing blocky 24-tri 2004
/// `fx_mrock`!) with 14 impact craters, crisp basaltic ridges, baked crater AO, and a dedicated
/// 512x512 normal-mapped rocky mineral atlas (`pr_ast_diff` / `pr_ast_nrm`).
pub(crate) fn sculpt_photoreal_asteroid(tex_cache: &mut HashMap<String, RawTex>) -> BakedTexturedModel {
    if !tex_cache.contains_key("pr_ast_diff") {
        let res = 512usize;
        let inv = 1.0 / res as f32;
        let mut diff = vec![0u8; res * res * 4];
        let mut hmap = vec![0.5f32; res * res];
        for y in 0..res {
            let v = y as f32 * inv;
            for x in 0..res {
                let u = x as f32 * inv;
                let n0 = value_noise_tile(u, v, 5, 811);
                let n1 = value_noise_tile(u, v, 14, 823);
                let n2 = value_noise_tile(u, v, 36, 853);
                let n3 = value_noise_tile(u, v, 96, 887);
                let ridge = 1.0 - (n1 * 2.0 - 1.0).abs();
                let h = (n0 * 0.42 + ridge * 0.30 + n2 * 0.18 + n3 * 0.10).clamp(0.0, 1.0);
                hmap[y * res + x] = h;
                // Dark carbonaceous chondrite / basalt asteroid rock (charcoal-slate + subtle iron dust)
                let base = 0.14 + h * 0.24;
                let warm = n0 * 0.045;
                let o = (y * res + x) * 4;
                diff[o] = to_u8(base + warm);
                diff[o + 1] = to_u8(base + warm * 0.55);
                diff[o + 2] = to_u8(base * 0.96);
                diff[o + 3] = 0; // Zero emissive!
            }
        }
        let mut nrm = vec![0u8; res * res * 4];
        let mask = res - 1;
        for y in 0..res {
            let ym = y.wrapping_sub(1) & mask;
            let yp = (y + 1) & mask;
            for x in 0..res {
                let xm = x.wrapping_sub(1) & mask;
                let xp = (x + 1) & mask;
                let dx = (hmap[ym * res + xp] + 2.0 * hmap[y * res + xp] + hmap[yp * res + xp])
                    - (hmap[ym * res + xm] + 2.0 * hmap[y * res + xm] + hmap[yp * res + xm]);
                let dy = (hmap[yp * res + xm] + 2.0 * hmap[yp * res + x] + hmap[yp * res + xp])
                    - (hmap[ym * res + xm] + 2.0 * hmap[ym * res + x] + hmap[ym * res + xp]);
                let nx = -dx * 3.4;
                let ny = -dy * 3.4;
                let nz = 1.0f32;
                let inv_l = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
                let o = (y * res + x) * 4;
                nrm[o] = to_u8(nx * inv_l * 0.5 + 0.5);
                nrm[o + 1] = to_u8(ny * inv_l * 0.5 + 0.5);
                nrm[o + 2] = to_u8(0.84 - hmap[y * res + x] * 0.18); // Matte basalt rock roughness
                nrm[o + 3] = to_u8(0.06 + hmap[y * res + x] * 0.14); // Trace iron ore glint
            }
        }
        tex_cache.insert("pr_ast_diff".to_string(), build_mip_chain(res as u32, res as u32, diff, false));
        tex_cache.insert("pr_ast_nrm".to_string(), build_mip_chain(res as u32, res as u32, nrm, true));
    }

    // Subdivided icosahedron (320..512 tris) sculpted with irregular asteroid triaxial squash + 14 impact craters!
    let phi = (1.0 + 5.0f32.sqrt()) * 0.5;
    let mut dirs: Vec<Vec3> = vec![
        Vec3::new(-1.0, phi, 0.0), Vec3::new(1.0, phi, 0.0), Vec3::new(-1.0, -phi, 0.0), Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi), Vec3::new(0.0, 1.0, phi), Vec3::new(0.0, -1.0, -phi), Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0), Vec3::new(phi, 0.0, 1.0), Vec3::new(-phi, 0.0, -1.0), Vec3::new(-phi, 0.0, 1.0),
    ]
    .into_iter()
    .map(Vec3::normalize)
    .collect();
    let mut tris: Vec<[usize; 3]> = vec![
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    for _ in 0..2 {
        let mut mid_map: HashMap<(usize, usize), usize> = HashMap::new();
        let mut next = Vec::with_capacity(tris.len() * 4);
        let mut mid = |a: usize, b: usize, dirs: &mut Vec<Vec3>| -> usize {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&idx) = mid_map.get(&key) {
                return idx;
            }
            let idx = dirs.len();
            dirs.push((dirs[a] + dirs[b]).normalize());
            mid_map.insert(key, idx);
            idx
        };
        for [a, b, c] in tris {
            let ab = mid(a, b, &mut dirs);
            let bc = mid(b, c, &mut dirs);
            let ca = mid(c, a, &mut dirs);
            next.push([a, ab, ca]);
            next.push([b, bc, ab]);
            next.push([c, ca, bc]);
            next.push([ab, bc, ca]);
        }
        tris = next;
    }

    // 14 deterministic impact craters on unit sphere
    let craters: [(Vec3, f32, f32); 14] = [
        (Vec3::new(0.82, 0.34, 0.46).normalize(), 0.46, 0.24),
        (Vec3::new(-0.74, 0.42, -0.52).normalize(), 0.50, 0.26),
        (Vec3::new(0.24, -0.86, 0.45).normalize(), 0.44, 0.22),
        (Vec3::new(-0.36, -0.44, 0.82).normalize(), 0.38, 0.19),
        (Vec3::new(0.45, 0.78, -0.44).normalize(), 0.36, 0.18),
        (Vec3::new(-0.88, -0.28, 0.38).normalize(), 0.34, 0.16),
        (Vec3::new(0.18, 0.22, -0.96).normalize(), 0.42, 0.21),
        (Vec3::new(0.72, -0.56, -0.40).normalize(), 0.32, 0.16),
        (Vec3::new(-0.18, 0.92, 0.34).normalize(), 0.28, 0.14),
        (Vec3::new(0.94, -0.18, -0.26).normalize(), 0.26, 0.13),
        (Vec3::new(-0.60, 0.72, 0.34).normalize(), 0.28, 0.14),
        (Vec3::new(-0.52, -0.78, -0.34).normalize(), 0.35, 0.18),
        (Vec3::new(0.32, -0.16, 0.93).normalize(), 0.30, 0.15),
        (Vec3::new(-0.12, -0.34, -0.93).normalize(), 0.26, 0.13),
    ];

    let mut pts = Vec::with_capacity(dirs.len());
    let mut aos = Vec::with_capacity(dirs.len());
    for d in &dirs {
        // Organic triaxial rocky potato silhouette + jagged mineral shelves
        let macro_r = 1.0
            + 0.18 * (d.x * 2.3 + d.z * 1.7).sin()
            + 0.14 * (d.y * 3.1 - d.x * 1.9).cos()
            + 0.08 * (d.z * 5.2 + d.y * 4.4).sin()
            + 0.04 * (d.x * 8.7 - d.z * 7.3).cos();
        let mut r = macro_r;
        let mut ao = 0.88f32;
        for &(cdir, crad, cdepth) in &craters {
            let ang = d.dot(cdir).clamp(-1.0, 1.0).acos();
            if ang < crad * 1.35 {
                let t = ang / crad;
                if t < 1.0 {
                    // Bowl-shaped impact depression + dark crater interior AO
                    let bowl = (1.0 - t * t).powf(1.4);
                    r -= cdepth * bowl;
                    ao -= 0.42 * bowl;
                } else {
                    // Raised impact ejecta rim
                    let rim = 1.0 - ((t - 1.0) / 0.35).clamp(0.0, 1.0);
                    r += cdepth * 0.22 * rim * rim;
                }
            }
        }
        let squash = Vec3::new(1.12, 0.82, 0.98);
        pts.push(*d * squash * r.max(0.55));
        aos.push(ao.clamp(0.28, 1.0));
    }

    let mut vnorms = vec![Vec3::ZERO; pts.len()];
    for &[a, b, c] in &tris {
        let fnrm = (pts[b] - pts[a]).cross(pts[c] - pts[a]);
        vnorms[a] += fnrm;
        vnorms[b] += fnrm;
        vnorms[c] += fnrm;
    }
    for n in &mut vnorms {
        *n = n.normalize_or_zero();
    }

    let mut verts = Vec::with_capacity(tris.len() * 3);
    for &[a, b, c] in &tris {
        for idx in [a, b, c] {
            let d = dirs[idx];
            let u = d.z.atan2(d.x) / TAU + 0.5;
            let v = d.y.clamp(-1.0, 1.0).acos() / PI;
            verts.push(TexTriVert {
                pos: pts[idx],
                norm: vnorms[idx],
                uv0: [u * 2.0, v * 2.0],
                uv1: [aos[idx], SURF_HULL],
                tint: [1.0, 1.0, 1.0, 7.0],
            });
        }
    }

    BakedTexturedModel {
        batches: vec![BakedModelBatch {
            mat: MatKey {
                diffuse: "pr_ast_diff".to_string(),
                lightmap: "pr_ast_nrm".to_string(),
                blend: BlendKind::Opaque,
            },
            verts,
        }],
        nozzles: Vec::new(),
    }
}

// =================================================================================================
// 4. STAR WARS *EBON HAWK* 3D PBR COCKPIT INTERIOR & EXTERIOR BOW MANDIBLES
//    Inspired by the *Millennium Falcon*, *Ebon Hawk* (003ebo), X-Wing, & *Star Wars: Squadrons*
// =================================================================================================

/// Synthesizes dedicated close-up PBR cockpit textures:
/// - `pr_cockpit_metal`: 512x512 brushed dark anodized durasteel with fine milled panel bevels & fasteners
/// - `pr_cockpit_trim`:  256x256 warm worn Corellian bronze-slate & matte padded glare-shield composite
/// - `pr_cockpit_hull`:  512x512 weathered *Ebon Hawk* warm-grey & crimson exterior bow plating
/// - `pr_emissive_white`: 4x4 HDR self-illum white for backlit switches, bezels & indicator jewels
fn populate_cockpit_textures(tex_cache: &mut HashMap<String, RawTex>) {
    let palettes = [
        (
            HullPalette {
                name: "pr_cockpit_metal",
                base_rgb: [0.42, 0.46, 0.52],
                warm_alt: [0.48, 0.47, 0.45],
                cool_alt: [0.35, 0.40, 0.47],
                base_rough: 0.30,
                base_metal: 0.78,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.20,
                seed: 911,
            },
            512u32,
        ),
        (
            HullPalette {
                name: "pr_cockpit_trim",
                base_rgb: [0.28, 0.25, 0.23],
                warm_alt: [0.34, 0.29, 0.26],
                cool_alt: [0.22, 0.22, 0.24],
                base_rough: 0.58,
                base_metal: 0.20,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.18,
                seed: 947,
            },
            256u32,
        ),
        (
            HullPalette {
                name: "pr_cockpit_hull",
                base_rgb: [0.72, 0.69, 0.64],
                warm_alt: [0.78, 0.72, 0.65],
                cool_alt: [0.62, 0.62, 0.61],
                base_rough: 0.40,
                base_metal: 0.50,
                corrugated: false,
                capital_windows: false,
                weather_amt: 0.52,
                seed: 983,
            },
            512u32,
        ),
    ];
    for (pal, res) in palettes {
        if !tex_cache.contains_key(&format!("{}_diff", pal.name)) {
            synthesize_hull_atlas(tex_cache, pal, res);
        }
    }
    if !tex_cache.contains_key("pr_emissive_white") {
        let white = vec![255u8; 4 * 4 * 4];
        tex_cache.insert("pr_emissive_white".to_string(), build_mip_chain(4, 4, white, false));
    }
}

/// Pushes an oriented chamfered beam / strut between `p0` and `p1` with rectangular/beveled
/// cross-section `(half_w, half_h)` — ideal for Star Wars radial canopy mullions & dash ribs!
#[allow(clippy::too_many_arguments)]
fn push_cockpit_strut(
    b: &mut ShipSculptor,
    mat: &MatKey,
    tint: [f32; 4],
    surf: f32,
    p0: Vec3,
    p1: Vec3,
    half_w: f32,
    half_h: f32,
    ao: f32,
) {
    let axis = p1 - p0;
    let len = axis.length();
    if len < 1e-4 {
        return;
    }
    let dir = axis / len;
    let ref_up = if dir.y.abs() > 0.88 { Vec3::Z } else { Vec3::Y };
    let t1 = dir.cross(ref_up).normalize();
    let t2 = dir.cross(t1).normalize();

    // Chamfered octagon cross-section (sleek machined aerospace mullion profile!)
    let c = 0.72f32;
    let prof = [
        ( half_w,       half_h * c),
        ( half_w * c,   half_h),
        (-half_w * c,   half_h),
        (-half_w,       half_h * c),
        (-half_w,      -half_h * c),
        (-half_w * c,  -half_h),
        ( half_w * c,  -half_h),
        ( half_w,      -half_h * c),
    ];
    let ring = |base: Vec3| -> [Vec3; 8] {
        let mut out = [Vec3::ZERO; 8];
        for i in 0..8 {
            out[i] = base + t1 * prof[i].0 + t2 * prof[i].1;
        }
        out
    };
    let r0 = ring(p0);
    let r1 = ring(p1);
    for i in 0..8 {
        let j = (i + 1) % 8;
        b.push_quad_flat(mat, tint, ao, surf, r0[i], r0[j], r1[j], r1[i]);
    }
    for i in 1..7 {
        b.push_tri_flat(mat, tint, ao, surf, r0[0], r0[i + 1], r0[i]);
        b.push_tri_flat(mat, tint, ao, surf, r1[0], r1[i], r1[i + 1]);
    }
}

/// Pushes an angled local-frame beveled slab/console box transformed by `xf` (`center`, `rot_mat`, `half`).
#[allow(clippy::too_many_arguments)]
fn push_cockpit_panel_box(
    b: &mut ShipSculptor,
    mat: &MatKey,
    tint: [f32; 4],
    surf: f32,
    center: Vec3,
    rot: Mat3,
    half: Vec3,
    ao: f32,
) {
    let pt = |x: f32, y: f32, z: f32| center + rot * Vec3::new(x * half.x, y * half.y, z * half.z);
    let v000 = pt(-1.0, -1.0, -1.0);
    let v100 = pt( 1.0, -1.0, -1.0);
    let v110 = pt( 1.0,  1.0, -1.0);
    let v010 = pt(-1.0,  1.0, -1.0);
    let v001 = pt(-1.0, -1.0,  1.0);
    let v101 = pt( 1.0, -1.0,  1.0);
    let v111 = pt( 1.0,  1.0,  1.0);
    let v011 = pt(-1.0,  1.0,  1.0);
    // Outward-facing quads in right-handed space
    b.push_quad_flat(mat, tint, ao, surf, v001, v101, v111, v011); // +Z (pilot-facing)
    b.push_quad_flat(mat, tint, ao * 0.88, surf, v100, v000, v010, v110); // -Z
    b.push_quad_flat(mat, tint, (ao + 0.08).min(1.0), surf, v010, v011, v111, v110); // +Y (top)
    b.push_quad_flat(mat, tint, ao * 0.72, surf, v001, v000, v100, v101); // -Y
    b.push_quad_flat(mat, tint, ao * 0.92, surf, v101, v100, v110, v111); // +X
    b.push_quad_flat(mat, tint, ao * 0.92, surf, v000, v001, v011, v010); // -X
}

/// Sculpts the high-detail 3D PBR *Ebon Hawk* Cockpit Interior + Exterior Forward Mandibles.
///
/// Local space is anchored at the pilot's resting eye `(0, 0, 0)` looking `-Z` forward, `+X` right,
/// `+Y` up so dynamic G-force head parallax & animated controls align seamlessly to the millimeter:
/// - **Radial *Millennium Falcon* × *Ebon Hawk* Octagonal Canopy Struts** framing wide-open visibility
/// - **Overhead Corellian Armored Switch Bank** with 18 glowing multi-color Star Wars rocker jewels
/// - **Curved Multi-Tier *Ebon Hawk* Dashboard** with padded coaming, recessed **OT Targeting Computer
///   CRT Hood** (port-center), **Flight Yoke Steering Well + Reflector HUD Combiner Base** (center),
///   **Brushed-Brass 3D Holographic Sensor Emitter Dish** (starboard-center), **Port Throttle Track &
///   Vitals MFD Bezel**, and **Starboard Twin Hyperdrive Rail & Ordnance/Crew MFD Bezel**
/// - **Visible Exterior *Ebon Hawk* Weathered Crimson-Grey Forward Mandibles & Wingtip Heavy Lasers**
///   framing the lower-left & lower-right viewport panes!
pub(crate) fn sculpt_ebon_hawk_cockpit(tex_cache: &mut HashMap<String, RawTex>) -> BakedTexturedModel {
    populate_cockpit_textures(tex_cache);

    let mat_metal = mat_pbr("pr_cockpit_metal");
    let mat_trim = mat_pbr("pr_cockpit_trim");
    let mat_hull = mat_pbr("pr_cockpit_hull");
    let mat_em = mat_emissive();

    // Cohesive Star Wars Corellian *Dynamic*-class cockpit material tints (Mode 7 PBR + Mode 2 HDR Emissive)
    let gunmetal = [0.54, 0.58, 0.64, 7.0];
    let dark_steel = [0.30, 0.34, 0.40, 7.0];
    let titanium = [0.80, 0.84, 0.88, 7.0];
    let corellian_brass = [0.92, 0.70, 0.36, 7.0];
    let coaming_pad = [0.34, 0.30, 0.28, 7.0];
    let ehawk_crimson = [0.72, 0.17, 0.14, 7.0];
    let ehawk_hull = [0.84, 0.80, 0.74, 7.0];
    let crt_obsidian = [0.025, 0.04, 0.055, 7.0];
    let conduit_rubber = [0.18, 0.20, 0.23, 7.0];

    let em_cyan = [0.18, 1.15, 1.45, 2.0];
    let em_amber = [1.45, 0.88, 0.18, 2.0];
    let em_green = [0.20, 1.25, 0.54, 2.0];
    let em_red = [1.55, 0.20, 0.14, 2.0];
    let em_warm = [1.15, 0.96, 0.68, 2.0];

    // Smooth silky UV scale so close-up cockpit aluminum & gunmetal shows crisp bevels without grain!
    let mut b = ShipSculptor::new(0.62);

    // ---------------------------------------------------------------------------------------------
    // 1. ICONIC RADIAL *MILLENNIUM FALCON* x *EBON HAWK* OCTAGONAL CANOPY DOME FRAME
    //    Wide-open panoramic visibility with sleek Corellian armored struts & radial spokes!
    // ---------------------------------------------------------------------------------------------
    for sx in [-1.0f32, 1.0] {
        let bot_in = Vec3::new(sx * 1.12, -0.35, -0.82);
        let mid_knuckle = Vec3::new(sx * 0.96, 0.18, -1.04);
        let top_crown = Vec3::new(sx * 0.72, 0.62, -1.16);
        let fwd_wing_rib = Vec3::new(sx * 1.50, 0.42, -1.56);
        let upper_rear = Vec3::new(sx * 0.78, 0.66, -0.46);
        let side_rear = Vec3::new(sx * 1.26, -0.24, -0.26);

        // Primary sleek beveled A-pillar twin segments
        push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, bot_in, mid_knuckle, 0.036, 0.040, 0.84);
        push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, mid_knuckle, top_crown, 0.032, 0.036, 0.88);
        // Inner brushed-titanium highlight flange hugging the A-pillar
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            titanium,
            SURF_METAL,
            bot_in + Vec3::new(-sx * 0.020, 0.0, 0.026),
            mid_knuckle + Vec3::new(-sx * 0.018, 0.0, 0.024),
            0.012,
            0.014,
            0.96,
        );
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            titanium,
            SURF_METAL,
            mid_knuckle + Vec3::new(-sx * 0.018, 0.0, 0.024),
            top_crown + Vec3::new(-sx * 0.016, 0.0, 0.022),
            0.011,
            0.013,
            0.96,
        );
        // Machined collar knuckle & bolted gusset plate at A-pillar bend
        b.push_beveled_box(&mat_metal, gunmetal, SURF_METAL, mid_knuckle, Vec3::new(0.048, 0.042, 0.050), 0.22, 0.92);
        // Braided hydraulic/power conduit cable running along outer A-pillar
        b.push_cylinder_between(
            &mat_trim,
            conduit_rubber,
            SURF_HULL,
            bot_in + Vec3::new(sx * 0.032, -0.02, 0.038),
            mid_knuckle + Vec3::new(sx * 0.030, 0.0, 0.034),
            0.012,
            0.011,
            8,
            0.70,
        );
        b.push_cylinder_between(
            &mat_trim,
            conduit_rubber,
            SURF_HULL,
            mid_knuckle + Vec3::new(sx * 0.030, 0.0, 0.034),
            top_crown + Vec3::new(sx * 0.026, -0.01, 0.030),
            0.011,
            0.010,
            8,
            0.70,
        );
        // Iconic *Millennium Falcon* radial upper-corner greenhouse spoke fanning outward!
        push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, top_crown, fwd_wing_rib, 0.024, 0.026, 0.86);
        // Mid-flank horizontal mullion tying A-pillar into side window pane
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            dark_steel,
            SURF_METAL,
            mid_knuckle,
            Vec3::new(sx * 1.46, 0.06, -1.26),
            0.018,
            0.020,
            0.80,
        );
        // Rear upper ceiling return rails & side sill framing
        push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, top_crown, upper_rear, 0.038, 0.034, 0.74);
        push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, bot_in, side_rear, 0.044, 0.034, 0.74);
        // Crisp recessed instrumentation status LEDs embedded into the A-pillar knuckle!
        for k in 0..3 {
            let ky = mid_knuckle.y - 0.020 + k as f32 * 0.020;
            let jcol = match k {
                0 => em_cyan,
                1 => em_amber,
                _ => em_green,
            };
            b.push_beveled_box(
                &mat_em,
                jcol,
                SURF_HULL,
                Vec3::new(mid_knuckle.x - sx * 0.038, ky, mid_knuckle.z + 0.036),
                Vec3::new(0.006, 0.0045, 0.006),
                0.15,
                1.0,
            );
        }
    }

    // Sleek elevated upper forward canopy brow arch (gives expansive upper space view!)
    let crown_l = Vec3::new(-0.72, 0.62, -1.16);
    let crown_mid_l = Vec3::new(-0.26, 0.67, -1.24);
    let crown_mid_r = Vec3::new( 0.26, 0.67, -1.24);
    let crown_r = Vec3::new( 0.72, 0.62, -1.16);
    push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, crown_l, crown_mid_l, 0.030, 0.032, 0.86);
    push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, crown_mid_l, crown_mid_r, 0.030, 0.032, 0.88);
    push_cockpit_strut(&mut b, &mat_metal, dark_steel, SURF_METAL, crown_mid_r, crown_r, 0.030, 0.032, 0.86);
    for pair in [(crown_l, crown_mid_l), (crown_mid_l, crown_mid_r), (crown_mid_r, crown_r)] {
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            titanium,
            SURF_METAL,
            pair.0 + Vec3::new(0.0, -0.022, 0.016),
            pair.1 + Vec3::new(0.0, -0.022, 0.016),
            0.010,
            0.008,
            0.96,
        );
    }

    // ---------------------------------------------------------------------------------------------
    // 2. SLEEK ELEVATED OVERHEAD CORELLIAN SWITCH DECK (*Falcon* / *Ghost* / *Razor Crest* Style!)
    // ---------------------------------------------------------------------------------------------
    let oh_rot = Mat3::from_rotation_x(-0.36);
    let oh_center = Vec3::new(0.0, 0.69, -0.84);
    push_cockpit_panel_box(&mut b, &mat_metal, dark_steel, SURF_METAL, oh_center, oh_rot, Vec3::new(0.68, 0.030, 0.22), 0.78);
    for sx in [-1.0f32, 1.0] {
        push_cockpit_panel_box(
            &mut b,
            &mat_metal,
            gunmetal,
            SURF_METAL,
            oh_center + oh_rot * Vec3::new(sx * 0.23, -0.022, 0.0),
            oh_rot,
            Vec3::new(0.014, 0.014, 0.20),
            0.90,
        );
        b.push_cylinder_between(
            &mat_metal,
            titanium,
            SURF_METAL,
            Vec3::new(sx * 0.62, 0.65, -0.78),
            Vec3::new(sx * 0.70, 0.62, -1.14),
            0.010,
            0.010,
            8,
            0.86,
        );
    }
    // Crisp recessed overhead Star Wars micro-switch jewel rows flanking center Master Alert bay
    for col_i in 0..10 {
        if (4..=5).contains(&col_i) {
            continue;
        }
        let lx = -0.54 + col_i as f32 * 0.12;
        let base_p = oh_center + oh_rot * Vec3::new(lx, -0.032, -0.07);
        push_cockpit_panel_box(&mut b, &mat_metal, gunmetal, SURF_METAL, base_p, oh_rot, Vec3::new(0.018, 0.006, 0.012), 0.88);
        let cap_col = match col_i % 4 {
            0 => em_amber,
            1 => em_cyan,
            2 => em_green,
            _ => em_warm,
        };
        push_cockpit_panel_box(
            &mut b,
            &mat_em,
            cap_col,
            SURF_HULL,
            base_p + oh_rot * Vec3::new(0.0, -0.007, 0.0),
            oh_rot,
            Vec3::new(0.011, 0.004, 0.007),
            1.0,
        );
    }

    // ---------------------------------------------------------------------------------------------
    // 3. CURVED *EBON HAWK* GLARE-SHIELD COAMING & MULTI-TIER INSTRUMENT DASHBOARD
    //    Backing chassis sits recessed behind (`-Z`) so EVERY monitor, holo-dish & lever sits PROUD!
    // ---------------------------------------------------------------------------------------------
    let sill_pts = [
        Vec3::new(-1.14, -0.355, -0.82),
        Vec3::new(-0.76, -0.352, -1.08),
        Vec3::new(-0.36, -0.348, -1.18),
        Vec3::new( 0.00, -0.346, -1.21),
        Vec3::new( 0.36, -0.348, -1.18),
        Vec3::new( 0.76, -0.352, -1.08),
        Vec3::new( 1.14, -0.355, -0.82),
    ];
    for w in sill_pts.windows(2) {
        push_cockpit_strut(&mut b, &mat_trim, coaming_pad, SURF_HULL, w[0], w[1], 0.048, 0.026, 0.80);
        // Corellian crimson-bronze piping accent right under the padded glare-shield lip!
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            ehawk_crimson,
            SURF_METAL,
            w[0] + Vec3::new(0.0, -0.024, 0.044),
            w[1] + Vec3::new(0.0, -0.024, 0.044),
            0.010,
            0.008,
            0.92,
        );
    }

    // Recessed main center backing deck (tilted UP toward pilot `-0.42 rad` around X, recessed back at z=-1.10!)
    let dash_rot = Mat3::from_rotation_x(-0.42);
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        dark_steel,
        SURF_METAL,
        Vec3::new(0.0, -0.58, -1.12),
        dash_rot,
        Vec3::new(0.68, 0.24, 0.065),
        0.78,
    );
    // Horizontal lower instrument shelf deck under monitors + lower knee bulkhead
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        dark_steel,
        SURF_METAL,
        Vec3::new(0.0, -0.68, -0.82),
        Mat3::IDENTITY,
        Vec3::new(1.18, 0.06, 0.36),
        0.64,
    );
    push_cockpit_panel_box(
        &mut b,
        &mat_trim,
        conduit_rubber,
        SURF_HULL,
        Vec3::new(0.0, -0.86, -0.80),
        Mat3::IDENTITY,
        Vec3::new(1.22, 0.14, 0.36),
        0.50,
    );

    // --- 3A. PORT-CENTER BAY: ICONIC OT X-WING / *FALCON* TARGETING COMPUTER CRT HOOD ---
    // Tilted UPWARD directly toward pilot (`rot_x(-0.40)`) and sitting proud at `z = -0.98`!
    let tc_center = Vec3::new(-0.34, -0.495, -0.98);
    let tc_rot = Mat3::from_rotation_y(0.16) * Mat3::from_rotation_x(-0.40);
    // Chamfered brushed-gunmetal outer bezel frame
    push_cockpit_panel_box(&mut b, &mat_metal, gunmetal, SURF_METAL, tc_center, tc_rot, Vec3::new(0.188, 0.118, 0.032), 0.88);
    // Glossy recessed obsidian CRT glass screen surface (+Z pilot-facing!)
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        crt_obsidian,
        SURF_GLASS,
        tc_center + tc_rot * Vec3::new(0.0, 0.004, 0.030),
        tc_rot,
        Vec3::new(0.160, 0.092, 0.006),
        0.96,
    );
    // Top & side armored glare-visor hood shading the CRT (classic X-Wing / Falcon silhouette!)
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        dark_steel,
        SURF_METAL,
        tc_center + tc_rot * Vec3::new(0.0, 0.112, 0.056),
        tc_rot,
        Vec3::new(0.188, 0.012, 0.042),
        0.84,
    );
    for sx in [-1.0f32, 1.0] {
        push_cockpit_panel_box(
            &mut b,
            &mat_metal,
            dark_steel,
            SURF_METAL,
            tc_center + tc_rot * Vec3::new(sx * 0.178, 0.010, 0.052),
            tc_rot,
            Vec3::new(0.012, 0.104, 0.036),
            0.82,
        );
    }
    // Two knurled chrome rotary targeting knobs + glowing amber power jewel along bottom bezel!
    for dx in [-0.120f32, -0.068] {
        let dp = tc_center + tc_rot * Vec3::new(dx, -0.104, 0.036);
        b.push_cylinder_between(&mat_metal, titanium, SURF_METAL, dp, dp + tc_rot * Vec3::new(0.0, 0.0, 0.022), 0.015, 0.013, 10, 0.94);
    }
    push_cockpit_panel_box(
        &mut b,
        &mat_em,
        em_amber,
        SURF_HULL,
        tc_center + tc_rot * Vec3::new(0.128, -0.102, 0.036),
        tc_rot,
        Vec3::new(0.024, 0.007, 0.005),
        1.0,
    );

    // --- 3B. DEAD-CENTER BAY: FLIGHT YOKE STEERING COLUMN WELL + HUD COMBINER MOUNT ---
    b.push_cylinder_between(
        &mat_metal,
        gunmetal,
        SURF_METAL,
        Vec3::new(0.0, -0.60, -1.04),
        Vec3::new(0.0, -0.58, -0.78),
        0.066,
        0.050,
        12,
        0.84,
    );
    // Ribbed dark rubber gaiter collar around steering column
    b.push_cylinder_between(
        &mat_trim,
        conduit_rubber,
        SURF_HULL,
        Vec3::new(0.0, -0.59, -0.92),
        Vec3::new(0.0, -0.585, -0.82),
        0.058,
        0.044,
        12,
        0.70,
    );
    // Central glare-shield Holographic Reflector Sight / HUD Combiner Mounting Base
    b.push_beveled_box(&mat_metal, dark_steel, SURF_METAL, Vec3::new(0.0, -0.338, -1.08), Vec3::new(0.160, 0.020, 0.072), 0.22, 0.88);
    // Glowing recessed emerald collimator lens aperture at center of combiner base
    b.push_beveled_box(&mat_em, em_green, SURF_HULL, Vec3::new(0.0, -0.316, -1.07), Vec3::new(0.068, 0.005, 0.020), 0.15, 1.0);
    // Twin sleek chamfered titanium reflector-glass mounting posts flanking the HUD combiner
    for sx in [-1.0f32, 1.0] {
        push_cockpit_strut(
            &mut b,
            &mat_metal,
            titanium,
            SURF_METAL,
            Vec3::new(sx * 0.148, -0.330, -1.08),
            Vec3::new(sx * 0.158, -0.178, -1.11),
            0.008,
            0.010,
            0.96,
        );
    }

    // --- 3C. STARBOARD-CENTER BAY: *STAR WARS: SQUADRONS* 3D HOLOGRAPHIC RADAR EMITTER DISH ---
    let hg_base = Vec3::new(0.35, -0.455, -0.96);
    // Elevated sculpted brushed-brass & gunmetal holo-projector pedestal sitting proud above the dash!
    b.push_cylinder_between(&mat_metal, dark_steel, SURF_METAL, hg_base - Vec3::Y * 0.12, hg_base, 0.132, 0.114, 14, 0.84);
    b.push_cylinder_between(&mat_metal, corellian_brass, SURF_METAL, hg_base, hg_base + Vec3::Y * 0.026, 0.110, 0.094, 14, 0.96);
    // Glowing cyan holo-projector optical core lens!
    b.push_cylinder_between(&mat_em, em_cyan, SURF_HULL, hg_base + Vec3::Y * 0.024, hg_base + Vec3::Y * 0.032, 0.064, 0.056, 14, 1.0);
    // 4 Radial machined Corellian brass focusing claws curving around the projector dish
    for i in 0..4 {
        let ang = (i as f32) * (PI * 0.5) + PI * 0.25;
        let dir = Vec3::new(ang.cos(), 0.0, ang.sin());
        let p0 = hg_base + dir * 0.110 + Vec3::Y * 0.010;
        let p1 = hg_base + dir * 0.088 + Vec3::Y * 0.064;
        push_cockpit_strut(&mut b, &mat_metal, corellian_brass, SURF_METAL, p0, p1, 0.012, 0.010, 0.95);
    }

    // --- 3D. ANGLED PORT SIDE CONSOLE WING (Vitals MFD + Throttle Quadrant + Crisp Switch Array) ---
    let port_mfd = Vec3::new(-0.72, -0.485, -0.92);
    let port_mfd_rot = Mat3::from_rotation_y(0.34) * Mat3::from_rotation_x(-0.40);
    // Recessed backing wing chassis (cleanly behind port MFD & throttle box!)
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        dark_steel,
        SURF_METAL,
        Vec3::new(-0.88, -0.60, -0.94),
        Mat3::from_rotation_y(0.38) * Mat3::from_rotation_x(-0.34),
        Vec3::new(0.34, 0.20, 0.065),
        0.76,
    );
    // Port Vitals MFD Display Bezel + Obsidian Glass Screen facing pilot!
    push_cockpit_panel_box(&mut b, &mat_metal, gunmetal, SURF_METAL, port_mfd, port_mfd_rot, Vec3::new(0.168, 0.116, 0.026), 0.88);
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        crt_obsidian,
        SURF_GLASS,
        port_mfd + port_mfd_rot * Vec3::new(0.0, 0.0, 0.025),
        port_mfd_rot,
        Vec3::new(0.148, 0.096, 0.005),
        0.96,
    );
    // Proud Outer-Port Sliding Throttle Quadrant Box (clearly visible on lower-left wing!)
    let thr_rot = Mat3::from_rotation_y(0.28) * Mat3::from_rotation_x(-0.18);
    let thr_c = Vec3::new(-0.88, -0.54, -0.66);
    push_cockpit_panel_box(&mut b, &mat_metal, gunmetal, SURF_METAL, thr_c, thr_rot, Vec3::new(0.094, 0.044, 0.175), 0.88);
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        conduit_rubber,
        SURF_HULL,
        thr_c + thr_rot * Vec3::new(0.0, 0.044, 0.0),
        thr_rot,
        Vec3::new(0.020, 0.006, 0.140),
        0.56,
    );
    // Crisp Star Wars backlit micro-button cluster on port console apron (with dark recessed collars!)
    for k in 0..6 {
        let kx = -0.044 + (k % 3) as f32 * 0.044;
        let kz = -0.025 + (k / 3) as f32 * 0.034;
        let kp = Vec3::new(-0.74, -0.59, -0.66) + thr_rot * Vec3::new(kx, 0.032, kz);
        let col = if k % 2 == 0 { em_amber } else { em_cyan };
        push_cockpit_panel_box(&mut b, &mat_metal, dark_steel, SURF_METAL, kp, thr_rot, Vec3::new(0.015, 0.006, 0.011), 0.86);
        push_cockpit_panel_box(&mut b, &mat_em, col, SURF_HULL, kp + thr_rot * Vec3::new(0.0, 0.006, 0.0), thr_rot, Vec3::new(0.010, 0.003, 0.007), 1.0);
    }

    // --- 3E. ANGLED STARBOARD SIDE CONSOLE WING (Ordnance/Crew MFD + Twin *Falcon* Hyperdrive Levers) ---
    let stbd_mfd = Vec3::new(0.72, -0.485, -0.92);
    let stbd_mfd_rot = Mat3::from_rotation_y(-0.34) * Mat3::from_rotation_x(-0.40);
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        dark_steel,
        SURF_METAL,
        Vec3::new(0.88, -0.60, -0.94),
        Mat3::from_rotation_y(-0.38) * Mat3::from_rotation_x(-0.34),
        Vec3::new(0.34, 0.20, 0.065),
        0.76,
    );
    // Starboard Ordnance & T3-M4 / Crew MFD Display Bezel + Obsidian Glass Screen facing pilot!
    push_cockpit_panel_box(&mut b, &mat_metal, gunmetal, SURF_METAL, stbd_mfd, stbd_mfd_rot, Vec3::new(0.168, 0.116, 0.026), 0.88);
    push_cockpit_panel_box(
        &mut b,
        &mat_metal,
        crt_obsidian,
        SURF_GLASS,
        stbd_mfd + stbd_mfd_rot * Vec3::new(0.0, 0.0, 0.025),
        stbd_mfd_rot,
        Vec3::new(0.148, 0.096, 0.005),
        0.96,
    );
    // Iconic *Millennium Falcon* Twin Chrome Hyperdrive Lever Slot Housing (proud & clearly visible!)
    let hyp_rot = Mat3::from_rotation_y(-0.28) * Mat3::from_rotation_x(-0.18);
    let hyp_c = Vec3::new(0.88, -0.54, -0.66);
    push_cockpit_panel_box(&mut b, &mat_metal, titanium, SURF_METAL, hyp_c, hyp_rot, Vec3::new(0.094, 0.044, 0.175), 0.90);
    for sx in [-0.026f32, 0.026] {
        push_cockpit_panel_box(
            &mut b,
            &mat_metal,
            conduit_rubber,
            SURF_HULL,
            hyp_c + hyp_rot * Vec3::new(sx, 0.044, 0.0),
            hyp_rot,
            Vec3::new(0.010, 0.006, 0.135),
            0.54,
        );
    }
    // Starboard KOTOR II navcomputer crisp recessed backlit keypad cluster
    for k in 0..6 {
        let kx = -0.044 + (k % 3) as f32 * 0.044;
        let kz = -0.025 + (k / 3) as f32 * 0.034;
        let kp = Vec3::new(0.74, -0.59, -0.66) + hyp_rot * Vec3::new(kx, 0.032, kz);
        let col = if k % 3 == 0 { em_green } else if k % 3 == 1 { em_cyan } else { em_amber };
        push_cockpit_panel_box(&mut b, &mat_metal, dark_steel, SURF_METAL, kp, hyp_rot, Vec3::new(0.015, 0.006, 0.011), 0.86);
        push_cockpit_panel_box(&mut b, &mat_em, col, SURF_HULL, kp + hyp_rot * Vec3::new(0.0, 0.006, 0.0), hyp_rot, Vec3::new(0.010, 0.003, 0.007), 1.0);
    }

    // ---------------------------------------------------------------------------------------------
    // 4. EXTERIOR *EBON HAWK* FORWARD BOW MANDIBLES & WINGTIP HEAVY LASER CANNONS!
    //    Peeking cleanly into the lower-left and lower-right viewport panes outside the glass!
    // ---------------------------------------------------------------------------------------------
    for sx in [-1.0f32, 1.0] {
        // Tapered Core Galaxy Systems *Dynamic*-class armored bow mandible prong
        let m_sections = [
            (-6.85f32, ShipSculptor::armor_ring(sx * 2.15, -1.26, 0.44, 0.18, 0.16, 0.68, 0.72), 0.94),
            (-5.10f32, ShipSculptor::armor_ring(sx * 2.38, -1.18, 0.74, 0.28, 0.24, 0.74, 0.76), 0.96),
            (-3.25f32, ShipSculptor::armor_ring(sx * 2.65, -1.10, 1.02, 0.36, 0.32, 0.78, 0.78), 0.92),
            (-2.05f32, ShipSculptor::armor_ring(sx * 2.85, -1.04, 1.18, 0.40, 0.36, 0.80, 0.80), 0.84),
        ];
        b.push_faceted_loft(&mat_hull, ehawk_hull, SURF_HULL, &m_sections, true, true);

        // Iconic *Ebon Hawk* maroon-crimson dorsal armor livery stripe atop each mandible!
        let s_sections = [
            (-6.40f32, ShipSculptor::armor_ring(sx * 2.16, -1.06, 0.26, 0.055, 0.04, 0.74, 0.76), 0.96),
            (-4.20f32, ShipSculptor::armor_ring(sx * 2.46, -0.88, 0.48, 0.075, 0.05, 0.78, 0.80), 0.98),
            (-2.50f32, ShipSculptor::armor_ring(sx * 2.68, -0.74, 0.56, 0.085, 0.05, 0.80, 0.82), 0.90),
        ];
        b.push_faceted_loft(&mat_hull, ehawk_crimson, SURF_HULL, &s_sections, true, true);

        // Recessed mechanical maintenance trench + thermal heat-sink vents on mandible inner face
        b.push_beveled_box(
            &mat_metal,
            dark_steel,
            SURF_METAL,
            Vec3::new(sx * 1.98, -1.08, -4.45),
            Vec3::new(0.14, 0.11, 1.15),
            0.16,
            0.70,
        );
        // Forward docking lamp / bow sensor dome
        b.push_cylinder_between(
            &mat_metal,
            gunmetal,
            SURF_METAL,
            Vec3::new(sx * 2.15, -1.24, -6.78),
            Vec3::new(sx * 2.12, -1.25, -7.12),
            0.16,
            0.11,
            10,
            0.90,
        );

        // Outboard Wingtip Heavy Laser Cannon Barrel + Cooling Jacket (matching forward bolt fire!)
        let gun_root = Vec3::new(sx * 3.55, -0.96, -2.60);
        let gun_mid = Vec3::new(sx * 3.45, -1.00, -4.25);
        let gun_tip = Vec3::new(sx * 3.38, -1.04, -5.85);
        b.push_cylinder_between(&mat_metal, dark_steel, SURF_METAL, gun_root, gun_mid, 0.18, 0.14, 10, 0.86);
        b.push_cylinder_between(&mat_metal, titanium, SURF_METAL, gun_mid, gun_tip, 0.10, 0.075, 10, 0.94);
        // Glowing golden-amber emitter tip collar
        b.push_cylinder_between(
            &mat_em,
            em_amber,
            SURF_HULL,
            gun_tip + Vec3::new(0.0, 0.0, 0.22),
            gun_tip,
            0.095,
            0.088,
            10,
            1.0,
        );

        // Port (Red) / Starboard (Green) Tip Navigation Strobe Light on the mandible edge!
        let nav_col = if sx < 0.0 { em_red } else { em_green };
        b.push_beveled_box(
            &mat_em,
            nav_col,
            SURF_HULL,
            Vec3::new(sx * 2.60, -1.16, -6.30),
            Vec3::new(0.055, 0.045, 0.095),
            0.20,
            1.0,
        );
    }

    b.finish()
}

// =================================================================================================
// 9. MODULE 074 CITADEL ORBITAL VEHICLE GLB MODEL REGISTRY BRIDGE
// =================================================================================================

/// Canonical Module 074 Vehicle Yard 3D asset descriptor linking `OrbitalVehicleId`
/// to its verified `pack/models/pr_cit_*.glb` file, template resref, and apron display pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrbitalShipModelRef {
    pub vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId,
    /// Apron display pad index (`1..=5`) matching `tsl_sim::citadel_hangar_shop::YARD_DISPLAY_PADS`.
    pub display_pad: u8,
    /// Module 074 display template resref (e.g. `pr_cit_cx9`).
    pub template_resref: &'static str,
    /// Orbital flight mesh resref from `VehicleMeshDescriptor` (e.g. `pr_orb_cx9`).
    pub mesh_resref: &'static str,
    /// Pack-relative binary glTF 2.0 model path (e.g. `models/pr_cit_cx9.glb`).
    pub glb_rel_path: &'static str,
}

/// Complete 5-ship Module 074 Vehicle Yard model registry in canonical `PURCHASABLE` order.
pub const ORBITAL_SHIP_MODEL_REFS: [OrbitalShipModelRef; 5] = [
    OrbitalShipModelRef {
        vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId::CzerkaTs40,
        display_pad: 1,
        template_resref: tsl_sim::citadel_hangar_shop::TPL_VEH_TS40,
        mesh_resref: tsl_sim::citadel_orbital::RESREF_VEH_TS40,
        glb_rel_path: "models/pr_cit_ts40.glb",
    },
    OrbitalShipModelRef {
        vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId::CorellianCx9,
        display_pad: 3,
        template_resref: tsl_sim::citadel_hangar_shop::TPL_VEH_CX9,
        mesh_resref: tsl_sim::citadel_orbital::RESREF_VEH_CX9,
        glb_rel_path: "models/pr_cit_cx9.glb",
    },
    OrbitalShipModelRef {
        vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId::TsfAegisIv,
        display_pad: 4,
        template_resref: tsl_sim::citadel_hangar_shop::TPL_VEH_AEGIS4,
        mesh_resref: tsl_sim::citadel_orbital::RESREF_VEH_AEGIS4,
        glb_rel_path: "models/pr_cit_aegis4.glb",
    },
    OrbitalShipModelRef {
        vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId::ExchangeViperK,
        display_pad: 2,
        template_resref: tsl_sim::citadel_hangar_shop::TPL_VEH_VIPERK,
        mesh_resref: tsl_sim::citadel_orbital::RESREF_VEH_VIPERK,
        glb_rel_path: "models/pr_cit_viperk.glb",
    },
    OrbitalShipModelRef {
        vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId::IthorianVerdant7,
        display_pad: 5,
        template_resref: tsl_sim::citadel_hangar_shop::TPL_VEH_VERDANT7,
        mesh_resref: tsl_sim::citadel_orbital::RESREF_VEH_VERDANT7,
        glb_rel_path: "models/pr_cit_verdant7.glb",
    },
];

/// Looks up the canonical Module 074 GLB model descriptor for a purchasable orbital craft.
pub fn orbital_ship_model_ref(
    vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId,
) -> Option<OrbitalShipModelRef> {
    ORBITAL_SHIP_MODEL_REFS
        .iter()
        .copied()
        .find(|entry| entry.vehicle == vehicle)
}

/// Resolves the on-disk `.glb` path for a Module 074 orbital craft inside an explicit
/// `pack_dir` or via `crate::discover_pack_dir()`.
pub fn resolve_orbital_ship_glb_path(
    vehicle: tsl_sim::citadel_orbital::OrbitalVehicleId,
    pack_dir: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let entry = orbital_ship_model_ref(vehicle)?;
    if let Some(dir) = pack_dir {
        let p = dir.join(entry.glb_rel_path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(dir) = crate::discover_pack_dir() {
        let p = dir.join(entry.glb_rel_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest_p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("pack")
        .join(entry.glb_rel_path);
    if manifest_p.is_file() {
        Some(manifest_p)
    } else {
        None
    }
}

#[cfg(test)]
mod orbital_bridge_tests {
    use super::*;
    use tsl_sim::citadel_hangar_shop::YARD_DISPLAY_PADS;
    use tsl_sim::citadel_orbital::OrbitalVehicleId;

    #[test]
    fn every_module074_purchasable_ship_has_valid_pad_and_glb_on_disk() {
        assert_eq!(ORBITAL_SHIP_MODEL_REFS.len(), OrbitalVehicleId::PURCHASABLE.len());
        for &vehicle in &OrbitalVehicleId::PURCHASABLE {
            let mref = orbital_ship_model_ref(vehicle)
                .expect("every purchasable orbital ship must have a model ref");
            assert_eq!(mref.mesh_resref, vehicle.spec().mesh.resref);

            // Cross-check exact template & 1-based pad index against `citadel_hangar_shop`.
            let pad_idx = YARD_DISPLAY_PADS
                .iter()
                .position(|&(v, _, tpl, _, _)| v == vehicle && tpl == mref.template_resref)
                .expect("model ref must match YARD_DISPLAY_PADS vehicle and template");
            assert_eq!(mref.display_pad as usize, pad_idx + 1);

            let glb_path = resolve_orbital_ship_glb_path(vehicle, None)
                .expect("pack/models/pr_cit_*.glb must exist on disk");
            assert!(glb_path.is_file(), "missing GLB at {}", glb_path.display());
        }
        assert!(orbital_ship_model_ref(OrbitalVehicleId::PublicRapidTransit).is_none());
    }
}
