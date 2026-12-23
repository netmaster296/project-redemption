//! Project Redemption — Expansion Phase D Native 60 FPS `wgpu` 3D Arcade Subsystems:
//!
//! 1. **#9 Galactic NASCAR-Style Banked Oval Swoop Racing (`SwoopRaceState`)**:
//!    - True 3D banked oval/tri-oval speedways across Telos, Dantooine, Onderon, and Nar Shaddaa
//!    - Player's customized 3D Swoop Racer (`SwoopBuild`: live chassis, engines, ion thrusters,
//!      gyro stabilizers, repulsor vanes, and 3D racing livery paint!)
//!    - 3 wheel-to-wheel AI NASCAR rivals with slipstream drafting (`+16..26%` speed surge),
//!      boost/engine-heat redline management, banked cornering physics, and glowing apex boost pads
//! 2. **#12 Native 3D Jedi Starfighter-Style Space Combat (`StarfighterState`)**:
//!    - Free-flight 6-DOF arcade starfighter dogfighting over procedural starfields & nebulae
//!    - 3D Delta-7 Jedi Starfighter vs Sith Interceptors, Raider Fighters & Capital Dreadnoughts
//!    - Twin emerald laser cannons, lock-on proton torpedoes, projected 3D target brackets &
//!      predictive lead pips, plus **Force Reflex** (bullet-time slow-mo), **Force Shield**, and
//!      **Force Shockwave** radial pulse powers!
//!
//! Renders natively on `wgpu` (both live in-window takeover via `RedeemedHook` and standalone
//! `--swoop-race` / `--starfighter` CLI + headless `--screenshot` RX 7900 XTX verification).

use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::OnceLock;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3, Vec4};
use tsl_sim::phase_d::{ArcadeLaunch, StarfighterMission, SwoopBuild, SwoopTrack};
use wgpu::util::DeviceExt;
use winit::keyboard::KeyCode;

// --- Clean-Room Runtime Loader for Real KOTOR II Swoop Bike Models (`v_swoop1` / `v_superbike` / `plc_swpbike1/2`) ---

#[derive(Clone)]
struct BakedBikeVert {
    pos: Vec3,
    norm: Vec3,
    col: [f32; 4],
}

#[derive(Default)]
struct KotorBikeCatalog {
    /// Real KOTOR II `v_swoop1.mdl` (default Ebon Hawk swoop bike)
    v_swoop1: Vec<BakedBikeVert>,
    /// Real KOTOR II `plc_swpbike1.mdl` (rust-red custom interceptor)
    plc_swpbike1: Vec<BakedBikeVert>,
    /// Real KOTOR II `v_superbike.mdl` (55-mesh Corellian Grand Prix superbike!)
    v_superbike: Vec<BakedBikeVert>,
    /// Real KOTOR II `plc_swpbike2.mdl` (gunmetal-blue rival swoop bike)
    plc_swpbike2: Vec<BakedBikeVert>,
}

fn find_kotor_dir_for_arcade() -> Option<PathBuf> {
    for key in ["REDEMPTION_GAME_DIR", "TSL_GAME_DIR"] {
        if let Ok(v) = std::env::var(key) {
            let p = PathBuf::from(v);
            if p.join("chitin.key").is_file() {
                return Some(p);
            }
        }
    }
    crate::steam_install().filter(|g| g.join("chitin.key").is_file())
}

fn bake_kotor_swoop_mdl(
    res: &mut crate::resources::Resources,
    model_name: &str,
    nose_is_pos_y: bool,
    target_len: f32,
) -> Vec<BakedBikeVert> {
    let Some(mdl) = res.model(model_name) else {
        return Vec::new();
    };
    let n_nodes = mdl.nodes.len();
    let mut world = vec![Mat4::IDENTITY; n_nodes];
    let mut computed = vec![false; n_nodes];
    // Compute node world transforms (top-down via parent chains)
    for idx in 0..n_nodes {
        let mut chain = Vec::new();
        let mut cur = idx;
        while !computed[cur] {
            chain.push(cur);
            if let Some(p) = mdl.nodes[cur].parent {
                if p < n_nodes && p != cur {
                    cur = p;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        for &k in chain.iter().rev() {
            let node = &mdl.nodes[k];
            let p = Vec3::from_array(node.position);
            // `tsl_formats::mdl::Quat` is stored in `(w, x, y, z)` order.
            let q = Quat::from_xyzw(
                node.orientation[1],
                node.orientation[2],
                node.orientation[3],
                node.orientation[0],
            );
            let local = Mat4::from_rotation_translation(
                if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY },
                p,
            );
            world[k] = match node.parent {
                Some(par) if par < n_nodes && par != k => world[par] * local,
                _ => local,
            };
            computed[k] = true;
        }
    }

    // Extract all visible mesh triangles in local bike-space (+Z forward, +Y up, +X right)
    let to_bike = |v: Vec3| -> Vec3 {
        if nose_is_pos_y {
            Vec3::new(-v.x, v.z, v.y)
        } else {
            Vec3::new(v.x, v.z, -v.y)
        }
    };

    let mut raw: Vec<BakedBikeVert> = Vec::new();
    for (ni, node) in mdl.nodes.iter().enumerate() {
        let Some(mesh) = node.mesh() else { continue };
        if !mesh.render || mesh.shadow || mesh.background_geometry || mesh.transparency_hint != 0 {
            continue;
        }
        let lower_name = node.name.to_ascii_lowercase();
        let lower_tex = mesh.textures[0].trim().to_ascii_lowercase();
        // Strip additive thruster cones, lens flares, smoke planes, glow cylinders, and placeable
        // walkmesh (`_pwk` / `_wg`) helper meshes so only the solid sculpted KOTOR II bike renders!
        if lower_name.contains("wake")
            || lower_name.contains("shadow")
            || lower_name.contains("emitter")
            || lower_name.contains("thruster")
            || lower_name.contains("downthrust")
            || lower_name.contains("flare")
            || lower_name.contains("glow")
            || lower_name.contains("smoke")
            || lower_name.contains("spark")
            || lower_name.contains("explode")
            || lower_name.contains("_pwk")
            || lower_name.contains("_wg")
            || lower_name.contains("light")
            || lower_name.contains("fx_")
            || lower_tex.contains("lmg_jet")
            || lower_tex.contains("lmg_enginglow")
            || lower_tex.contains("flare")
            || lower_tex.contains("fx_")
        {
            continue;
        }
        let tex_name = mesh.textures[0].trim();
        let sampled_tex: Option<(u32, u32, Vec<u8>)> = if !tex_name.is_empty() && !tex_name.eq_ignore_ascii_case("null") {
            res.texture(tex_name).and_then(|lt| {
                let w = lt.texture.width;
                let h = lt.texture.height;
                lt.texture.rgba(0, 0).ok().map(|rgba| (w, h, rgba))
            })
        } else {
            None
        };
        let xf = world[ni];
        let verts = if !mesh.vertex_data.positions.is_empty() {
            &mesh.vertex_data.positions
        } else {
            &mesh.vertices
        };
        let norms = &mesh.vertex_data.normals;
        let uvs = &mesh.vertex_data.uvs[0];
        let base_diff = [
            mesh.diffuse[0].clamp(0.18, 1.0),
            mesh.diffuse[1].clamp(0.18, 1.0),
            mesh.diffuse[2].clamp(0.18, 1.0),
        ];

        let sample_col = |vi: usize| -> [f32; 4] {
            if let (Some((w, h, rgba)), Some(&[u, v])) = (&sampled_tex, uvs.get(vi))
                && *w > 0
                && *h > 0
            {
                let uf = u.rem_euclid(1.0);
                let vf = v.rem_euclid(1.0);
                let px = ((uf * (*w as f32)) as u32).min(*w - 1);
                let py = ((vf * (*h as f32)) as u32).min(*h - 1);
                let idx = ((py * *w + px) * 4) as usize;
                if idx + 3 < rgba.len() {
                    let sr = (rgba[idx] as f32 / 255.0).powf(2.0);
                    let sg = (rgba[idx + 1] as f32 / 255.0).powf(2.0);
                    let sb = (rgba[idx + 2] as f32 / 255.0).powf(2.0);
                    return [sr.max(0.03), sg.max(0.03), sb.max(0.03), 0.0];
                }
            }
            [base_diff[0] * 0.55, base_diff[1] * 0.55, base_diff[2] * 0.55, 0.0]
        };

        for face in &mesh.faces {
            let [i0, i1, i2] = [face.vertices[0] as usize, face.vertices[1] as usize, face.vertices[2] as usize];
            if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                continue;
            }
            let p0 = to_bike(xf.transform_point3(Vec3::from_array(verts[i0])));
            let p1 = to_bike(xf.transform_point3(Vec3::from_array(verts[i1])));
            let p2 = to_bike(xf.transform_point3(Vec3::from_array(verts[i2])));
            let face_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            let get_n = |vi: usize| -> Vec3 {
                if let Some(&vn) = norms.get(vi) {
                    let n = to_bike(xf.transform_vector3(Vec3::from_array(vn))).normalize_or_zero();
                    if n.length_squared() > 0.1 {
                        return n;
                    }
                }
                if face_n.length_squared() > 0.1 { face_n } else { Vec3::Y }
            };
            raw.push(BakedBikeVert { pos: p0, norm: get_n(i0), col: sample_col(i0) });
            raw.push(BakedBikeVert { pos: p1, norm: get_n(i1), col: sample_col(i1) });
            raw.push(BakedBikeVert { pos: p2, norm: get_n(i2), col: sample_col(i2) });
        }
    }

    if raw.is_empty() {
        return raw;
    }
    let mut bmin = Vec3::splat(f32::MAX);
    let mut bmax = Vec3::splat(f32::MIN);
    for v in &raw {
        bmin = bmin.min(v.pos);
        bmax = bmax.max(v.pos);
    }
    let center = (bmin + bmax) * 0.5;
    let len_z = (bmax.z - bmin.z).max(0.5);
    let scale = target_len / len_z;
    for v in &mut raw {
        v.pos = (v.pos - center) * scale;
    }
    raw
}

fn kotor_bike_catalog() -> &'static KotorBikeCatalog {
    static CATALOG: OnceLock<KotorBikeCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let Some(game) = find_kotor_dir_for_arcade() else {
            return KotorBikeCatalog::default();
        };
        let Ok(mut res) = crate::resources::Resources::new(
            &game,
            None,
            crate::resources::DEFAULT_TEXTURE_PACK,
        ) else {
            return KotorBikeCatalog::default();
        };
        KotorBikeCatalog {
            // `plc_swpbike1` (rust-red Ebon Hawk swoop) and `plc_swpbike2` (gunmetal-blue rival)
            // are complete, solid 3rd-person KOTOR II swoop bike hulls without minigame cockpit/FX
            // planes; scale slightly by chassis tier so upgrades feel tangibly beefier on track!
            v_swoop1: bake_kotor_swoop_mdl(&mut res, "plc_swpbike1", false, 5.1),
            plc_swpbike1: bake_kotor_swoop_mdl(&mut res, "plc_swpbike1", false, 5.4),
            v_superbike: bake_kotor_swoop_mdl(&mut res, "plc_swpbike1", false, 5.7),
            plc_swpbike2: bake_kotor_swoop_mdl(&mut res, "plc_swpbike2", false, 5.2),
        }
    })
}

/// Result emitted once an in-game arcade session ends so `PlaySim` persists credits/XP/globals.
#[derive(Clone, Copy, Debug)]
pub enum ArcadeCompletion {
    Swoop {
        track: SwoopTrack,
        place: u8,
        best_lap_s: f32,
    },
    Starfighter {
        mission: StarfighterMission,
        won: bool,
        score: u32,
    },
}

// --- 3D & 2D GPU Vertex / Uniform Types -------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Vert3D {
    pos: [f32; 3],
    norm: [f32; 3],
    /// `rgb` = linear color; `a` = material ID (`0`=bike/metal, `1`=emissive, `2`=Telos glass deck,
    /// `3`=Citadel ribbed bulkhead, `4`=Telos amber-gold oct gate, `5`=panoramic glass viewport,
    /// `6`=animated boost pad, `7`=hydraulic jump ramp, `8`=crackling plasma mine, `9`=checkered/spire).
    col: [f32; 4],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniforms3D {
    view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    light_dir: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    sky_accent: [f32; 4],
    params: [f32; 4], // x=time, y=mode(0=swoop,1=space), z=reflex_tint, w=track_theme(0=Telos,1=Dan,2=Ond,3=Nar)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Vert2D {
    pos: [f32; 2], // NDC -1..1
    col: [f32; 4],
}

const SHADER_SKY_AND_3D: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0)
    );
    var out: SkyOut;
    let p = pts[vid];
    out.pos = vec4<f32>(p, 0.9999, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let y = clamp(1.0 - in.uv.y, 0.0, 1.0);
    var col = mix(u.sky_horizon.rgb, u.sky_top.rgb, pow(y, 0.62));
    if (u.params.y > 0.5) {
        // Starfighter deep-space starfield + volumetric nebula ribbon
        let neb = sin(in.uv.x * 6.5 + in.uv.y * 3.2 + u.params.x * 0.06) * 0.5 + 0.5;
        let band = exp(-pow((in.uv.y - (0.46 + 0.12 * sin(in.uv.x * 3.1))) * 3.8, 2.0));
        col += u.sky_accent.rgb * band * (0.35 + 0.35 * neb);
        let grid = floor(in.uv * vec2<f32>(320.0, 180.0));
        let h = hash21(grid);
        if (h > 0.992) {
            let tw = 0.65 + 0.35 * sin(u.params.x * 3.5 + h * 90.0);
            col += vec3<f32>(0.92, 0.96, 1.0) * tw * ((h - 0.992) / 0.008);
        }
    } else {
        let theme = u.params.w;
        // Planetary horizon atmospheric bloom
        let hglow = exp(-pow((y - 0.18) * 6.5, 2.0));
        col += u.sky_accent.rgb * hglow * 0.45;
        if (theme < 0.5) {
            // TELOS IV ORBITAL SKYBOX: crisp starfield + glowing curved Telos IV planet + Citadel haze
            let grid = floor(in.uv * vec2<f32>(280.0, 160.0));
            let h = hash21(grid);
            if (h > 0.993 && y > 0.25) {
                let tw = 0.6 + 0.4 * sin(u.params.x * 2.5 + h * 60.0);
                col += vec3<f32>(0.85, 0.94, 1.0) * tw * ((h - 0.993) / 0.007) * smoothstep(0.25, 0.55, y);
            }
            // Telos IV curved orbital planet rising in the upper-right sky
            let pc = vec2<f32>(0.74, 0.34);
            let dp = (in.uv - pc) * vec2<f32>(1.77, 1.0);
            let r = length(dp);
            let rad = 0.30;
            if (r < rad) {
                let nz = sqrt(max(rad * rad - r * r, 0.0)) / rad;
                let pn = normalize(vec3<f32>(dp.x / rad, -dp.y / rad, nz));
                let sun = normalize(vec3<f32>(-0.55, 0.45, 0.70));
                let ndl = max(dot(pn, sun), 0.05);
                let lat = dp.y / rad;
                let lon = dp.x / rad + u.params.x * 0.004;
                let swirl = sin(lat * 18.0 + sin(lon * 9.0) * 1.4) * 0.5 + 0.5;
                let cloud = smoothstep(0.42, 0.82, sin(lon * 14.0 + lat * 11.0) * 0.5 + 0.5) * 0.55;
                let ocean = mix(vec3<f32>(0.04, 0.22, 0.34), vec3<f32>(0.09, 0.38, 0.36), swirl);
                let surf = mix(ocean, vec3<f32>(0.78, 0.90, 0.96), cloud);
                let fres = pow(1.0 - nz, 3.0);
                col = surf * (0.14 + ndl * 0.95) + vec3<f32>(0.22, 0.82, 1.0) * fres * 0.85;
            } else {
                // Soft cyan orbital atmospheric halo around Telos IV
                let halo = exp(-max(r - rad, 0.0) * 18.0) * 0.55;
                col += vec3<f32>(0.18, 0.78, 0.98) * halo;
            }
        } else if (theme > 2.5) {
            // NAR SHADDAA: towering vertical cyberpunk mega-spires + neon window strips
            let bx = floor(in.uv.x * 46.0);
            let bh = 0.18 + hash21(vec2<f32>(bx, 3.0)) * 0.44;
            if (y < bh) {
                let win_x = step(0.35, fract(in.uv.x * 230.0));
                let win_y = step(0.45, fract(y * 95.0));
                let lit = step(0.55, hash21(vec2<f32>(floor(in.uv.x * 230.0), floor(y * 95.0))));
                let spire_c = vec3<f32>(0.04, 0.03, 0.08);
                let neon = mix(vec3<f32>(1.0, 0.58, 0.16), vec3<f32>(0.96, 0.24, 0.62), hash21(vec2<f32>(bx, 7.0)));
                col = mix(spire_c, neon, win_x * win_y * lit * 0.65);
            }
        } else {
            // DANTOOINE / ONDERON: warm sunlit cloud strata + glowing sun disk
            let band = sin(in.uv.x * 9.0 + y * 22.0) * 0.5 + 0.5;
            col += u.sky_accent.rgb * band * exp(-pow((y - 0.34) * 5.0, 2.0)) * 0.24;
            let sd = length((in.uv - vec2<f32>(0.72, 0.28)) * vec2<f32>(1.77, 1.0));
            col += vec3<f32>(1.0, 0.90, 0.62) * exp(-sd * 14.0) * 0.75;
        }
    }
    if (u.params.z > 0.01) {
        col = mix(col, vec3<f32>(0.08, 0.32, 0.45), u.params.z * 0.35);
    }
    return vec4<f32>(col, 1.0);
}

struct VIn3D {
    @location(0) pos: vec3<f32>,
    @location(1) norm: vec3<f32>,
    @location(2) col: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

struct VOut3D {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) norm: vec3<f32>,
    @location(2) col: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

@vertex
fn vs_3d(in: VIn3D) -> VOut3D {
    var out: VOut3D;
    out.clip = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.norm = in.norm;
    out.col = in.col;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_3d(in: VOut3D) -> @location(0) vec4<f32> {
    let dist = length(in.world_pos - u.cam_pos.xyz);
    let fog_max = select(640.0, 1400.0, u.params.y > 0.5);
    let fog_f = clamp((dist - fog_max * 0.28) / (fog_max * 0.72), 0.0, 0.86);
    let mat = i32(in.col.a + 0.5);
    let t = u.params.x;

    // Mat 1: Unlit emissive (overhead 4-tube fluorescent lamps, plasma exhaust, neon trims, laser bolts)
    if (mat == 1) {
        let em = mix(in.col.rgb, u.sky_horizon.rgb, fog_f * 0.30);
        return vec4<f32>(em, 1.0);
    }

    let n = normalize(in.norm);
    let l = normalize(u.light_dir.xyz);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    let h = normalize(l + v);
    let diff = max(dot(n, l), 0.0);
    let hemi = 0.28 + 0.26 * (n.y * 0.5 + 0.5);
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);

    // Mat 6: Animated Scrolling KOTOR II Boost Pad (pulsing neon forward chevrons!)
    if (mat == 6) {
        let bx = abs(in.uv.x - 0.5) * 2.0;
        let frame = step(0.84, bx) + step(0.92, abs(in.uv.y - 0.5) * 2.0);
        let chev = fract(in.uv.y * 3.5 - bx * 0.62 - t * 4.8);
        let arrow = smoothstep(0.18, 0.34, chev) * (1.0 - smoothstep(0.55, 0.72, chev));
        let core = mix(vec3<f32>(0.04, 0.26, 0.38), vec3<f32>(0.22, 0.96, 1.0), arrow);
        let hot = core + vec3<f32>(0.85, 0.96, 0.55) * arrow * (1.0 - bx) * 0.75;
        let col = select(hot, vec3<f32>(0.24, 0.29, 0.35) * (hemi + diff * 0.7), frame > 0.5);
        return vec4<f32>(mix(col, u.sky_horizon.rgb, fog_f * 0.45), 1.0);
    }

    // Mat 7: Riveted Hydraulic Jump Ramp (hazard caution borders + scrolling launch chevrons!)
    if (mat == 7) {
        let bx = abs(in.uv.x - 0.5) * 2.0;
        let steel = vec3<f32>(0.26, 0.30, 0.34) * (hemi + diff * 0.85);
        if (bx > 0.76) {
            let stripe = step(0.5, fract((in.uv.y * 6.0 + in.uv.x * 2.0)));
            let haz = mix(vec3<f32>(0.10, 0.11, 0.13), vec3<f32>(0.96, 0.72, 0.12), stripe);
            return vec4<f32>(mix(haz * (0.55 + diff * 0.55), u.sky_horizon.rgb, fog_f * 0.5), 1.0);
        }
        let chev = fract(in.uv.y * 4.0 - bx * 0.55 - t * 4.2);
        let glow = smoothstep(0.25, 0.40, chev) * (1.0 - smoothstep(0.58, 0.72, chev));
        let col = mix(steel, vec3<f32>(0.18, 0.98, 0.74), glow * 0.92);
        return vec4<f32>(mix(col, u.sky_horizon.rgb, fog_f * 0.5), 1.0);
    }

    // Mat 8: Crackling Animated Crimson Plasma Barrier Mine!
    if (mat == 8) {
        let wave = sin(in.uv.x * 26.0 + t * 18.0) * 0.5 + 0.5;
        let pulse = 0.75 + 0.25 * sin(t * 24.0 + in.uv.y * 8.0);
        let core_line = exp(-pow((in.uv.y - 0.5) * 5.2, 2.0));
        let plasma = mix(vec3<f32>(0.78, 0.10, 0.08), vec3<f32>(1.0, 0.44, 0.16), wave) * pulse
            + vec3<f32>(1.0, 0.88, 0.72) * core_line * 0.75;
        return vec4<f32>(mix(plasma, u.sky_horizon.rgb, fog_f * 0.35), 1.0);
    }

    // Mat 2: TELOS 211TEL TRANSLUCENT DARK TEAL-GLASS DECK OVER ILLUMINATED SUB-DECK CIRCUIT ABYSS!
    if (mat == 2) {
        let ux = in.uv.x; // 0..1 across width
        let uy = in.uv.y; // world meters / 10 along track
        let edge_curb = step(0.90, abs(ux - 0.5) * 2.0);
        // Dark steel structural cross-girders framing glass floor panes (matching 211tel!)
        let gx = abs(fract(ux * 3.0) - 0.5) * 2.0;
        let gy = abs(fract(uy * 0.65) - 0.5) * 2.0;
        let girder = smoothstep(0.90, 0.96, max(gx, gy));
        // Parallax sub-deck Citadel mechanical grid shining up through dark glass!
        let p_off = vec2<f32>(v.x, v.z) / max(abs(v.y), 0.35) * 0.12;
        let sub_uv = vec2<f32>(ux * 6.0 + p_off.x, uy * 1.30 + p_off.y);
        let cell = floor(sub_uv);
        let sub_grid = smoothstep(0.84, 0.95, max(abs(fract(sub_uv.x) - 0.5) * 2.0, abs(fract(sub_uv.y) - 0.5) * 2.0));
        let pad_lit = step(0.52, hash21(cell)) * (1.0 - sub_grid);
        let sub_col = mix(in.col.rgb * 0.48, vec3<f32>(0.24, 0.48, 0.40), pad_lit * 0.62) * (1.0 - sub_grid * 0.65);
        // Glass specular + longitudinal cool-white overhead tunnel light reflection streak!
        let spec_refl = pow(max(dot(n, h), 0.0), 42.0) * 0.55;
        let center_refl = exp(-pow((ux - 0.5) * 7.0, 2.0)) * (0.20 + 0.14 * sin(uy * 3.14159));
        let glass_col = sub_col + vec3<f32>(0.42, 0.84, 0.92) * (center_refl + rim * 0.28) + vec3<f32>(0.82, 0.95, 1.0) * spec_refl;
        let steel_girder = vec3<f32>(0.18, 0.22, 0.26) * (hemi + diff * 0.75);
        var base = mix(glass_col, steel_girder, girder);
        if (edge_curb > 0.5) {
            // Brushed metallic bevel curb with subtle ribbed tread
            let tread = 0.88 + 0.12 * sin(uy * 18.0);
            base = vec3<f32>(0.44, 0.46, 0.48) * tread * (hemi + diff * 0.82);
        }
        return vec4<f32>(mix(base, u.sky_horizon.rgb, fog_f), 1.0);
    }

    // Mat 3: CITADEL STATION RIBBED DURASTEEL BULKHEAD PANELS (with recessed oval KOTOR II wall pockets!)
    if (mat == 3) {
        let px = fract(in.uv.x * 2.0);
        let py = fract(in.uv.y * 0.5);
        let seam = smoothstep(0.92, 0.98, max(abs(px - 0.5) * 2.0, abs(py - 0.5) * 2.0));
        // Recessed rounded oval structural pocket centered in each bulkhead plate (just like 211tel!)
        let d_oval = length(vec2<f32>((px - 0.5) * 1.45, (py - 0.5) * 2.2));
        let pocket = smoothstep(0.42, 0.36, d_oval);
        let pocket_rim = smoothstep(0.46, 0.41, d_oval) * (1.0 - pocket);
        let grain = 0.95 + 0.05 * sin(in.uv.x * 70.0 + in.uv.y * 14.0);
        var albedo = in.col.rgb * 0.78 * grain;
        albedo = mix(albedo, albedo * 0.78, pocket);
        albedo = mix(albedo, albedo * 0.48, pocket_rim);
        albedo = mix(albedo, albedo * 0.38, seam);
        let spec = pow(max(dot(n, h), 0.0), 26.0) * 0.30;
        let lit = albedo * (hemi * 0.85 + diff * 0.78) + vec3<f32>(0.85, 0.94, 1.0) * spec + u.sky_accent.rgb * rim * 0.16;
        return vec4<f32>(mix(lit, u.sky_horizon.rgb, fog_f), 1.0);
    }

    // Mat 4: ICONIC TELOS AMBER-GOLD OCTAGONAL RING GATES (anodized ochre-gold with miter seams!)
    if (mat == 4) {
        let seam = smoothstep(0.90, 0.97, abs(fract(in.uv.y * 2.0) - 0.5) * 2.0);
        let bevel = smoothstep(0.84, 0.96, abs(in.uv.x - 0.5) * 2.0);
        let grain = 0.94 + 0.06 * sin(in.uv.x * 40.0 + in.uv.y * 28.0);
        var albedo = in.col.rgb * grain;
        albedo = mix(albedo, albedo * 0.62, max(seam, bevel * 0.55));
        let spec = pow(max(dot(n, h), 0.0), 32.0) * 0.40;
        let lit = albedo * (0.48 + diff * 0.72) + vec3<f32>(1.0, 0.90, 0.65) * spec + vec3<f32>(0.98, 0.68, 0.18) * rim * 0.22;
        return vec4<f32>(mix(lit, u.sky_horizon.rgb, fog_f * 0.75), 1.0);
    }

    // Mat 5: PANORAMIC TEAL-TINTED CITADEL GLASS VIEWPORTS & BANKED CATCH-FENCE
    if (mat == 5) {
        let mx = abs(fract(in.uv.x * 2.0) - 0.5) * 2.0;
        let my = abs(fract(in.uv.y * 0.5) - 0.5) * 2.0;
        let mullion = smoothstep(0.88, 0.95, max(mx, my));
        let glint = exp(-pow(fract(in.uv.x * 1.5 + in.uv.y * 0.35) - 0.5, 2.0) * 45.0) * 0.30;
        let sky_tint = mix(in.col.rgb, u.sky_horizon.rgb * 0.72 + u.sky_accent.rgb * 0.22, 0.42);
        let glass = sky_tint + vec3<f32>(0.65, 0.92, 1.0) * (glint + rim * 0.40);
        let frame = vec3<f32>(0.24, 0.28, 0.33) * (hemi + diff * 0.75);
        let col = mix(glass, frame, mullion);
        return vec4<f32>(mix(col, u.sky_horizon.rgb, fog_f * 0.82), 1.0);
    }

    // Mat 9: CHECKERED FINISH GANTRY / ILLUMINATED CITADEL DOCKING SPIRES
    if (mat == 9) {
        let cx = step(0.5, fract(in.uv.x * 10.0));
        let cy = step(0.5, fract(in.uv.y * 2.0));
        let chk = abs(cx - cy);
        let col = mix(vec3<f32>(0.08, 0.10, 0.14), vec3<f32>(0.96, 0.98, 1.0), chk) * (0.65 + diff * 0.5);
        return vec4<f32>(mix(col, u.sky_horizon.rgb, fog_f * 0.55), 1.0);
    }

    // Mat 0 (Default): Real KOTOR II Swoop Bikes & Jedi Starfighters — 2005 metallic clearcoat PBR!
    let spec = pow(max(dot(n, h), 0.0), 42.0) * 0.58;
    let overhead = pow(max(n.y, 0.0), 3.0) * 0.18;
    let lit = in.col.rgb * (hemi + diff * 0.94)
        + vec3<f32>(0.96, 0.98, 1.0) * spec
        + u.sky_accent.rgb * (rim * 0.28 + overhead);
    let final_c = mix(lit, u.sky_horizon.rgb, fog_f);
    return vec4<f32>(final_c, 1.0);
}
"#;

const SHADER_HUD_2D: &str = r#"
struct VIn2D {
    @location(0) pos: vec2<f32>,
    @location(1) col: vec4<f32>,
};
struct VOut2D {
    @builtin(position) clip: vec4<f32>,
    @location(0) col: vec4<f32>,
};
@vertex
fn vs_2d(in: VIn2D) -> VOut2D {
    var out: VOut2D;
    out.clip = vec4<f32>(in.pos, 0.0, 1.0);
    out.col = in.col;
    return out;
}
@fragment
fn fs_2d(in: VOut2D) -> @location(0) vec4<f32> {
    return in.col;
}
"#;

// --- 3D Mesh Primitives Builder ---------------------------------------------------------------------

struct MeshBuilder {
    verts: Vec<Vert3D>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            verts: Vec::with_capacity(8192),
        }
    }

    fn push_tri_uv(&mut self, a: Vec3, b: Vec3, c: Vec3, uva: [f32; 2], uvb: [f32; 2], uvc: [f32; 2], col: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n_arr = if n.length_squared() < 1e-6 {
            [0.0, 1.0, 0.0]
        } else {
            n.to_array()
        };
        self.verts.push(Vert3D { pos: a.to_array(), norm: n_arr, col, uv: uva });
        self.verts.push(Vert3D { pos: b.to_array(), norm: n_arr, col, uv: uvb });
        self.verts.push(Vert3D { pos: c.to_array(), norm: n_arr, col, uv: uvc });
    }

    fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: [f32; 4]) {
        self.push_tri_uv(a, b, c, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], col);
    }

    fn push_quad_uv(
        &mut self,
        a: Vec3,
        b: Vec3,
        c: Vec3,
        d: Vec3,
        uva: [f32; 2],
        uvb: [f32; 2],
        uvc: [f32; 2],
        uvd: [f32; 2],
        col: [f32; 4],
    ) {
        self.push_tri_uv(a, b, c, uva, uvb, uvc, col);
        self.push_tri_uv(a, c, d, uva, uvc, uvd, col);
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: [f32; 4]) {
        self.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], col);
    }

    fn push_box(&mut self, xf: Mat4, half: Vec3, col: [f32; 4]) {
        let p = |x: f32, y: f32, z: f32| xf.transform_point3(Vec3::new(x * half.x, y * half.y, z * half.z));
        let v000 = p(-1.0, -1.0, -1.0);
        let v100 = p(1.0, -1.0, -1.0);
        let v110 = p(1.0, 1.0, -1.0);
        let v010 = p(-1.0, 1.0, -1.0);
        let v001 = p(-1.0, -1.0, 1.0);
        let v101 = p(1.0, -1.0, 1.0);
        let v111 = p(1.0, 1.0, 1.0);
        let v011 = p(-1.0, 1.0, 1.0);
        self.push_quad(v001, v101, v111, v011, col); // +Z
        self.push_quad(v100, v000, v010, v110, col); // -Z
        self.push_quad(v010, v011, v111, v110, col); // +Y
        self.push_quad(v001, v000, v100, v101, col); // -Y
        self.push_quad(v101, v100, v110, v111, col); // +X
        self.push_quad(v000, v001, v011, v010, col); // -X
    }

    fn push_wedge(&mut self, xf: Mat4, w: f32, h: f32, len: f32, col: [f32; 4]) {
        let nose = xf.transform_point3(Vec3::new(0.0, 0.0, len));
        let fl = xf.transform_point3(Vec3::new(-w, -h * 0.4, -len * 0.5));
        let fr = xf.transform_point3(Vec3::new(w, -h * 0.4, -len * 0.5));
        let tl = xf.transform_point3(Vec3::new(-w * 0.45, h, -len * 0.45));
        let tr = xf.transform_point3(Vec3::new(w * 0.45, h, -len * 0.45));
        self.push_tri(nose, tl, tr, col);
        self.push_tri(nose, fl, tl, col);
        self.push_tri(nose, tr, fr, col);
        self.push_tri(nose, fr, fl, col);
        self.push_quad(fl, fr, tr, tl, col);
    }
}

// --- 2D Crisp Vector HUD & Built-in 5x7 Pixel Font Builder -----------------------------------------

struct Hud2D {
    verts: Vec<Vert2D>,
    w: f32,
    h: f32,
}

impl Hud2D {
    fn new(w: u32, h: u32) -> Self {
        Self {
            verts: Vec::with_capacity(4096),
            w: w.max(1) as f32,
            h: h.max(1) as f32,
        }
    }

    fn ndc(&self, x: f32, y: f32) -> [f32; 2] {
        [(x / self.w) * 2.0 - 1.0, 1.0 - (y / self.h) * 2.0]
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        self.verts.push(Vert2D { pos: a, col });
        self.verts.push(Vert2D { pos: b, col });
        self.verts.push(Vert2D { pos: c, col });
        self.verts.push(Vert2D { pos: a, col });
        self.verts.push(Vert2D { pos: c, col });
        self.verts.push(Vert2D { pos: d, col });
    }

    fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, col: [f32; 4]) {
        self.rect(x, y, w, t, col);
        self.rect(x, y + h - t, w, t, col);
        self.rect(x, y, t, h, col);
        self.rect(x + w - t, y, t, h, col);
    }

    fn text(&mut self, x: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        let mut cx = x;
        for ch in s.bytes() {
            let rows = glyph_5x7(ch.to_ascii_uppercase());
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits >> (4 - rx)) & 1 != 0 {
                        self.rect(cx + rx as f32 * scale, y + ry as f32 * scale, scale, scale, col);
                    }
                }
            }
            cx += 6.0 * scale;
        }
    }

    fn text_centered(&mut self, cx: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        let total_w = s.len() as f32 * 6.0 * scale;
        self.text(cx - total_w * 0.5, y, scale, col, s);
    }
}

fn glyph_5x7(ch: u8) -> [u8; 7] {
    match ch {
        b'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        b'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        b'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        b'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        b'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        b'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        b'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        b'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        b'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        b'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        b'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        b'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        b'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        b'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        b'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        b'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        b'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        b'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        b'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        b'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        b'0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        b'1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        b'3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        b'4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        b'5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        b'6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        b'7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        b'8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        b'9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x1C],
        b':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        b'-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        b'+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        b'/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        b'%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        b'[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        b']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        b'!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        b'|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        _ => [0x00; 7],
    }
}

// --- #9 Podracer-Style 1-Lap Timed Swoop Repulsor Bike Circuit (Drag Strip + Banked Turn) -----------

/// Track obstacle/feature on the 1-lap timed swoop circuit.
#[derive(Clone, Copy, Debug)]
struct TrackObstacle {
    /// Progress along track `u` in `[0.0, 1.0]`.
    u: f32,
    /// Lateral lane offset in `[-9.5, +9.5]` m.
    lane: f32,
    /// Half-width in meters.
    half_w: f32,
    /// `true` = glowing jump ramp kicker (launches bike high + air boost); `false` = jumpable plasma mine/barrier.
    is_ramp: bool,
    /// Prevent double-triggering on consecutive frames.
    triggered: bool,
}

#[derive(Clone, Debug)]
struct SwoopRacer {
    /// Progress along the 1-lap timed circuit (`0.0` = start line, `1.0` = finish gantry).
    u: f32,
    /// Lateral offset from centerline `[-10.5, +10.5]` m.
    lane: f32,
    /// Forward speed along track (m/s).
    speed_mps: f32,
    /// Current transmission gear (`1..=5`) — maintaining Gear 5 is key to beating track records!
    gear: u8,
    /// Normalized tachometer RPM (`0.0..=1.0`, green shift sweet-spot at `0.72..0.95`).
    rpm: f32,
    /// Repulsor hover height above the track deck (`0.0` = nominal hover, `> 0.9` clears mines!).
    height: f32,
    /// Vertical jump velocity (m/s).
    z_vel: f32,
    /// Repulsor suspension bounce visual offset.
    bounce: f32,
    /// Jump cooldown timer (s).
    jump_cd: f32,
    /// Visual banking lean roll (rad).
    roll: f32,
    /// Nose pitch angle (rad, flares upward during jumps and ramps).
    pitch: f32,
    /// Podracer-style lateral drift slip angle (rad, kicks tail sideways while drifting).
    drift_angle: f32,
    /// True while holding drift through a turn.
    drifting: bool,
    /// Accumulated drift turbo meter (`0.0..=1.0`); releasing drift >= 0.35 unleashes Drift Surge!
    drift_charge: f32,
    /// Remaining Drift Exit Surge boost timer (s).
    drift_surge_timer: f32,
    /// Remaining pad/ramp turbo timer (s).
    pad_boost_timer: f32,
    /// 0..100 reactor heat.
    heat: f32,
    overheated: bool,
    boosting: bool,
    /// Temporary rev-bog or obstacle hit stagger timer.
    hit_timer: f32,
    livery: [f32; 3],
    /// Edge-trigger memory for Shift Up & Jump.
    prev_shift_down: bool,
    prev_jump_down: bool,
    /// Ghost pace rival lane/speed parameters (for AI rival racers index 1..).
    ai_base_speed: f32,
}

/// Total physical length of the 1-lap Drag Strip + Banked Turn + Return Chute circuit (meters).
/// Calibrated so stock runs complete in ~43-45 s (beating #3 Teev-On's 0:44.00 with clean shifting)
/// and upgraded shifted + boosted + drifted runs finish in ~35.5-37.5 s (shattering #1 Syla'na's 0:38.00!).
const CIRCUIT_LENGTH_M: f32 = 5000.0;

#[derive(Clone, Debug)]
pub struct SwoopRaceState {
    pub track: SwoopTrack,
    pub build: SwoopBuild,
    /// Player's previously saved personal-best lap time on this track (if any).
    pub prev_best_s: Option<f32>,
    pub elapsed: f32,
    pub finished: bool,
    pub finish_place: u8,
    pub best_lap_s: f32,
    /// Transient HUD banner text + remaining display seconds (e.g. "PERFECT SHIFT!", "DRIFT SURGE!").
    callout_text: &'static str,
    callout_col: [f32; 4],
    callout_timer: f32,
    racers: Vec<SwoopRacer>,      // index 0 = player (Ebon Hawk custom swoop), 1..=2 = alien pace rivals
    boost_pads: Vec<(f32, f32)>,  // (u, lane)
    obstacles: Vec<TrackObstacle>,
}

impl SwoopRaceState {
    pub fn new(track: SwoopTrack, build: SwoopBuild) -> Self {
        Self::new_with_best(track, build, None)
    }

    pub fn new_with_best(track: SwoopTrack, build: SwoopBuild, prev_best_s: Option<f32>) -> Self {
        let mut racers = vec![SwoopRacer {
            u: 0.004,
            lane: 0.0,
            speed_mps: 20.0, // Weighty turbine launch off the starting gantry (~72 km/h)
            gear: 1,
            rpm: 0.35,
            height: 0.0,
            z_vel: 0.0,
            bounce: 0.0,
            jump_cd: 0.0,
            roll: 0.0,
            pitch: 0.0,
            drift_angle: 0.0,
            drifting: false,
            drift_charge: 0.0,
            drift_surge_timer: 0.0,
            pad_boost_timer: 0.0,
            heat: 6.0,
            overheated: false,
            boosting: false,
            hit_timer: 0.0,
            livery: build.livery_rgb(),
            prev_shift_down: false,
            prev_jump_down: false,
            ai_base_speed: 112.0,
        }];
        // Two alien pace rivals on track (pace calibrated to track record so racing feels alive!)
        let rec_speed = CIRCUIT_LENGTH_M / track.target_record_s();
        for (u0, lane, col, mul) in [
            (0.010f32, -3.6f32, [0.95, 0.56, 0.12], 0.94f32),
            (0.015f32, 3.6f32, [0.20, 0.86, 0.96], 1.00f32),
        ] {
            racers.push(SwoopRacer {
                u: u0,
                lane,
                speed_mps: rec_speed * 0.25,
                gear: 1,
                rpm: 0.4,
                height: 0.0,
                z_vel: 0.0,
                bounce: 0.0,
                jump_cd: 0.0,
                roll: 0.0,
                pitch: 0.0,
                drift_angle: 0.0,
                drifting: false,
                drift_charge: 0.0,
                drift_surge_timer: 0.0,
                pad_boost_timer: 0.0,
                heat: 0.0,
                overheated: false,
                boosting: false,
                hit_timer: 0.0,
                livery: col,
                prev_shift_down: false,
                prev_jump_down: false,
                ai_base_speed: rec_speed * mul,
            });
        }

        // Glowing cyan chevron boost pads along the Citadel Hyper-Tunnel, Banked Skyway Turn, and Return Chute!
        let boost_pads = vec![
            (0.040, -2.8),
            (0.095, 3.0),
            (0.150, 0.0),
            (0.205, -3.4),
            (0.265, 2.8),
            (0.325, -1.8),
            (0.385, 2.4),
            // Sweeping Banked Orbital Turn inside apex & exit pads
            (0.470, 4.2),
            (0.545, 4.6),
            (0.625, 4.0),
            (0.700, 2.2),
            // Return Chicane & Finish Chute pads
            (0.765, -3.2),
            (0.830, 2.8),
            (0.895, -2.0),
            (0.950, 0.0),
        ];

        // Jumpable crackling plasma barrier mines & beveled hydraulic Repulsor Jump Ramps!
        let obstacles = vec![
            TrackObstacle { u: 0.072, lane: 0.0, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.128, lane: -3.2, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.180, lane: 0.0, half_w: 3.1, is_ramp: true, triggered: false },   // Hyper-Tunnel Jump Ramp 1
            TrackObstacle { u: 0.240, lane: 2.6, half_w: 3.4, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.300, lane: -2.4, half_w: 3.4, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.360, lane: 0.0, half_w: 3.1, is_ramp: true, triggered: false },   // Tunnel Exit Jump Kicker!
            TrackObstacle { u: 0.445, lane: -1.6, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.515, lane: -2.2, half_w: 3.4, is_ramp: false, triggered: false }, // Banked Turn Hazard
            TrackObstacle { u: 0.590, lane: 0.0, half_w: 3.1, is_ramp: true, triggered: false },   // Orbital Apex Ramp!
            TrackObstacle { u: 0.668, lane: 2.4, half_w: 3.4, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.740, lane: -2.2, half_w: 3.4, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.802, lane: 1.8, half_w: 3.4, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.865, lane: 0.0, half_w: 3.2, is_ramp: true, triggered: false },   // Final Chute Big Jump!
            TrackObstacle { u: 0.925, lane: -2.2, half_w: 3.4, is_ramp: false, triggered: false },
        ];

        Self {
            track,
            build,
            prev_best_s,
            elapsed: 0.0,
            finished: false,
            finish_place: 1,
            best_lap_s: 99.0,
            callout_text: "CITADEL HYPER-TUNNEL LAUNCH! SHIFT IN GREEN ZONE!",
            callout_col: [0.22, 0.96, 1.0, 1.0],
            callout_timer: 2.2,
            racers,
            boost_pads,
            obstacles,
        }
    }

    /// Resets the 1-lap timed race cleanly for instant retry (`R` key after finish).
    pub fn reset(&mut self) {
        let best = match (self.prev_best_s, self.finished) {
            (Some(p), true) if self.best_lap_s > 1.0 => Some(p.min(self.best_lap_s)),
            (None, true) if self.best_lap_s > 1.0 => Some(self.best_lap_s),
            (p, _) => p,
        };
        *self = Self::new_with_best(self.track, self.build, best);
    }

    /// Sector label for HUD display.
    fn sector_name(&self, u: f32) -> &'static str {
        if u < 0.42 {
            "SECTOR 1: CITADEL HYPER-TUNNEL DRAG STRIP"
        } else if u < 0.74 {
            "SECTOR 2: ORBITAL BANKED PODRACER TURN"
        } else {
            "SECTOR 3: FINAL CHICANE & FINISH GANTRY"
        }
    }

    /// 1-Lap Parametric Track Centerline (C1-smooth, 4,400 m full scale):
    /// - `u in [0.00, 0.42]`: 1,850 m Enclosed Citadel Hyper-Tunnel Drag Strip (`+Z`)
    /// - `u in [0.42, 0.74]`: 1,400 m Sweeping 180-deg Banked Orbital Podracer Turn (`R = 285 m`, up to 28 deg!)
    /// - `u in [0.74, 1.00]`: 1,150 m Return Chicane & High-Speed Finish Chute (`-Z`)
    /// Returns `(center_pos, fwd, right, up, bank_rad, curvature_sign)`.
    fn track_frame(&self, u_raw: f32) -> (Vec3, Vec3, Vec3, Vec3, f32, f32) {
        let u = u_raw.clamp(0.0, 1.02);
        let turn_r = match self.track {
            SwoopTrack::TelosOrbital => 285.0f32,
            SwoopTrack::DantooineTriOval => 305.0f32,
            SwoopTrack::OnderonColiseum => 270.0f32,
            SwoopTrack::NarShaddaaGrandPrix => 278.0f32,
        };
        let drag_len = 1850.0f32;
        let chicane_amp = match self.track {
            SwoopTrack::TelosOrbital => 22.0f32,
            SwoopTrack::DantooineTriOval => 26.0f32,
            SwoopTrack::OnderonColiseum => 32.0f32,
            SwoopTrack::NarShaddaaGrandPrix => 36.0f32,
        };

        let sample_pos = |t: f32| -> Vec3 {
            if t <= 0.42 {
                let s = t / 0.42;
                let z = s * drag_len;
                let y = 4.5 * (s * PI).sin();
                Vec3::new(0.0, y, z)
            } else if t <= 0.74 {
                let s = (t - 0.42) / 0.32;
                let ang = PI * (1.0 - s); // PI -> 0 (sweeping right-hand 180 deg turn)
                let x = turn_r * (1.0 - ang.cos());
                let z = drag_len + turn_r * ang.sin();
                // Dramatic Podracer orbital viaduct crest through the banked turn!
                let y = 24.0 * (s * PI).sin().powf(1.2);
                Vec3::new(x, y, z)
            } else {
                let s = (t - 0.74) / 0.26;
                let z = drag_len - s * 1150.0;
                // Smooth C1-matched return chicane (zero lateral slope at s=0)
                let x = 2.0 * turn_r + chicane_amp * (s * TAU).sin() * (s * PI).sin();
                let y = 6.0 * (s * PI).sin();
                Vec3::new(x, y, z)
            }
        };

        let p0 = sample_pos(u);
        let p1 = sample_pos((u + 0.0020).min(1.03));
        let fwd = (p1 - p0).normalize_or_zero();
        let fwd = if fwd.length_squared() < 1e-5 { Vec3::Z } else { fwd };

        // Progressive banking: flat on drag strip, sweeps smoothly up to 28 deg (0.49 rad) in the Podracer turn,
        // and leans gently into the return chicane!
        let (bank, curv) = if u < 0.40 {
            (0.0, 0.0)
        } else if u <= 0.76 {
            let s = ((u - 0.40) / 0.36).clamp(0.0, 1.0);
            let env = (s * PI).sin().powf(0.85);
            (0.49 * env, env)
        } else {
            let s = ((u - 0.76) / 0.24).clamp(0.0, 1.0);
            let ch = -(s * TAU).cos() * (s * PI).sin();
            (0.18 * ch, ch * 0.45)
        };

        let flat_right = fwd.cross(Vec3::Y).normalize_or_zero();
        let flat_right = if flat_right.length_squared() < 1e-5 { Vec3::X } else { flat_right };
        // Right-hand turn banks outer left side UP -> right vector tilts slightly down/inward (`-bank`).
        let right = (flat_right * bank.cos() - Vec3::Y * bank.sin()).normalize();
        let up = right.cross(fwd).normalize();
        (p0, fwd, right, up, bank, curv)
    }

    /// Top speed cap (m/s) for each transmission gear (`1..=5`), scaled by SwoopBuild upgrades!
    /// Calibrated to 4,400 m circuit: stock G5 = 435 km/h (~43-45 s lap), upgraded G5 = ~520 km/h (~35-37 s)!
    fn gear_cap_mps(&self, gear: u8) -> f32 {
        let upgrade_bonus = ((self.build.top_speed_kmh() - 410.0) / 3.6).max(0.0) * 0.72;
        let base_kmh = match gear {
            1 => 170.0,
            2 => 238.0,
            3 => 306.0,
            4 => 372.0,
            _ => 436.0,
        };
        base_kmh / 3.6 + upgrade_bonus * (gear as f32 / 5.0)
    }

    pub fn player_lap(&self) -> u32 {
        1
    }

    pub fn player_place(&self) -> u8 {
        if self.finished {
            return self.finish_place;
        }
        let pu = self.racers[0].u;
        let ahead = self.racers.iter().skip(1).filter(|r| r.u > pu).count();
        (ahead as u8 + 1).min(3)
    }

    pub fn player_speed_kmh(&self) -> f32 {
        self.racers[0].speed_mps * 3.6
    }

    pub fn player_gear(&self) -> u8 {
        self.racers[0].gear
    }

    pub fn player_height(&self) -> f32 {
        self.racers[0].height
    }

    pub fn player_drifting(&self) -> bool {
        self.racers[0].drifting
    }

    pub fn player_heat(&self) -> f32 {
        self.racers[0].heat
    }

    pub fn player_progress(&self) -> f32 {
        self.racers[0].u.clamp(0.0, 1.0)
    }

    fn trigger_callout(&mut self, text: &'static str, col: [f32; 4], secs: f32) {
        self.callout_text = text;
        self.callout_col = col;
        self.callout_timer = secs;
    }

    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>, mouse_shift: bool, mouse_boost: bool) {
        let dt = dt.clamp(0.0, 0.05);
        if self.finished {
            return;
        }
        self.elapsed += dt;
        if self.callout_timer > 0.0 {
            self.callout_timer = (self.callout_timer - dt).max(0.0);
        }

        // Inputs: Steer (A/D), Throttle/Brake (W/S), Jump (Space), Drift (Shift), Shift Up (E/ArrowUp/LMB), Boost (F/X/RMB)
        let steer = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0f32 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 });
        let braking = keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown);
        let throttle: f32 = if braking {
            0.35
        } else if keys.contains(&KeyCode::KeyW) {
            1.0
        } else {
            0.84 // Funky repulsor auto-cruise keeps speed rolling smoothly!
        };
        let want_jump = keys.contains(&KeyCode::Space);
        let want_drift = keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight);
        let want_shift = keys.contains(&KeyCode::KeyE) || keys.contains(&KeyCode::ArrowUp) || mouse_shift;
        let want_boost = keys.contains(&KeyCode::KeyF) || keys.contains(&KeyCode::KeyX) || mouse_boost;

        let (_, _, _, _, _, curv) = self.track_frame(self.racers[0].u);
        let grip = self.build.steering_responsiveness();
        let boost_mps = self.build.boost_bonus_kmh() / 3.6;
        let vane_bonus = 1.0 + (self.build.vanes as f32) * 0.12;
        let gear_caps = [
            self.gear_cap_mps(1),
            self.gear_cap_mps(2),
            self.gear_cap_mps(3),
            self.gear_cap_mps(4),
            self.gear_cap_mps(5),
        ];

        let mut callout: Option<(&'static str, [f32; 4], f32)> = None;

        // --- Player Swoop Repulsor Bike Physics ---
        {
            let p = &mut self.racers[0];
            let shift_pressed = want_shift && !p.prev_shift_down;
            let jump_pressed = want_jump && !p.prev_jump_down;
            p.prev_shift_down = want_shift;
            p.prev_jump_down = want_jump;

            p.jump_cd = (p.jump_cd - dt).max(0.0);
            p.drift_surge_timer = (p.drift_surge_timer - dt).max(0.0);
            p.pad_boost_timer = (p.pad_boost_timer - dt).max(0.0);
            p.hit_timer = (p.hit_timer - dt).max(0.0);

            // 1. Repulsor Jump Physics!
            if jump_pressed && p.height <= 0.08 && p.jump_cd <= 0.0 {
                p.z_vel = 13.5 * (0.94 + vane_bonus * 0.06);
                p.jump_cd = 0.45;
                p.pitch = 0.26;
                callout = Some(("REPULSOR JUMP!", [0.24, 0.94, 1.0, 1.0], 0.8));
            }
            if p.height > 0.0 || p.z_vel != 0.0 {
                p.height += p.z_vel * dt;
                p.z_vel -= 31.0 * dt; // Crisp arcade repulsor gravity
                if p.height <= 0.0 {
                    p.height = 0.0;
                    p.bounce = (-p.z_vel * 0.032).clamp(0.0, 0.35);
                    p.z_vel = 0.0;
                }
            }
            p.bounce *= (1.0 - 11.0 * dt).max(0.0);
            let target_pitch = if p.height > 0.05 {
                (p.z_vel * 0.022).clamp(-0.22, 0.34)
            } else {
                -p.bounce * 0.35
            };
            p.pitch += (target_pitch - p.pitch) * (10.0 * dt).min(1.0);

            // 2. 5-Gear Shifting & Live RPM Tachometer!
            let cur_cap = gear_caps[(p.gear as usize - 1).min(4)];
            let prev_cap = if p.gear > 1 { gear_caps[(p.gear as usize - 2).min(4)] * 0.72 } else { 0.0 };
            let span = (cur_cap - prev_cap).max(18.0);
            p.rpm = ((p.speed_mps - prev_cap) / span).clamp(0.08, 1.04);

            if shift_pressed && p.gear < 5 {
                if p.rpm >= 0.68 {
                    // Clean / Perfect Shift in the green zone!
                    p.gear += 1;
                    let kick = if p.rpm >= 0.76 && p.rpm <= 0.98 { 5.2 } else { 2.4 };
                    p.speed_mps += kick;
                    p.heat = (p.heat - 4.0).max(0.0);
                    callout = Some((
                        if kick > 4.0 { "PERFECT SHIFT! GEAR UP!" } else { "GOOD SHIFT! GEAR UP!" },
                        [0.24, 1.0, 0.42, 1.0],
                        1.0,
                    ));
                } else {
                    // Early shift still engages next gear, just without a launch kick.
                    p.gear += 1;
                    callout = Some(("EARLY SHIFT", [1.0, 0.80, 0.25, 1.0], 0.75));
                }
            }
            // Auto-downshift if speed drops well below current gear's floor so the bike stays responsive!
            while p.gear > 1 && p.speed_mps < gear_caps[(p.gear as usize - 2).min(4)] * 0.62 {
                p.gear -= 1;
            }

            // 3. Funky Repulsor Drift Mechanics (carve the sweeping Podracer turn & charge Drift Surge!)
            let was_drifting = p.drifting;
            p.drifting = want_drift && p.height < 0.25 && (steer.abs() > 0.1 || curv.abs() > 0.15);
            if p.drifting {
                let target_slip = -steer * 0.44 - curv * 0.14;
                p.drift_angle += (target_slip - p.drift_angle) * (8.5 * dt).min(1.0);
                // Build Drift Charge while carving sideways at high speed!
                let charge_rate = (0.58 + curv.abs() * 0.45) * vane_bonus;
                p.drift_charge = (p.drift_charge + charge_rate * dt).min(1.0);
            } else {
                if was_drifting && p.drift_charge >= 0.35 {
                    p.drift_surge_timer = 1.40 + p.drift_charge * 0.90;
                    p.speed_mps += 10.0 + p.drift_charge * 10.0;
                    callout = Some(("DRIFT EXIT SURGE!", [1.0, 0.78, 0.16, 1.0], 1.2));
                }
                p.drift_charge = (p.drift_charge - 1.4 * dt).max(0.0);
                p.drift_angle += (0.0 - p.drift_angle) * (10.0 * dt).min(1.0);
            }

            // 4. Manual Plasma Boost & Reactor Heat Management
            if p.overheated {
                p.heat = (p.heat - 32.0 * dt).max(0.0);
                if p.heat < 32.0 {
                    p.overheated = false;
                }
                p.boosting = false;
            } else if want_boost && !braking {
                p.boosting = true;
                let heat_rate = (26.0 - (self.build.thruster as f32) * 3.5).max(13.0);
                p.heat = (p.heat + heat_rate * dt).min(100.0);
                if p.heat >= 99.5 {
                    p.overheated = true;
                    p.boosting = false;
                    callout = Some(("CORE OVERHEAT! COOLING!", [1.0, 0.24, 0.18, 1.0], 1.3));
                }
            } else {
                p.boosting = false;
                // Rev-limiting in lower gears gently warms the manifold to nudge the player to shift up!
                let rev_heat = if p.gear < 5 && p.rpm > 0.97 { 10.0 } else { -(22.0 + self.build.thruster as f32 * 3.0) };
                p.heat = (p.heat + rev_heat * dt).clamp(0.0, 100.0);
            }

            // 5. Compute Target Speed (Weightier, realistic turbine spool across Gears 1-5!)
            let active_cap = gear_caps[(p.gear as usize - 1).min(4)];
            let mut target_speed = active_cap * throttle;
            if p.boosting {
                target_speed += boost_mps * (0.48 + 0.06 * p.gear as f32);
            }
            if p.drift_surge_timer > 0.0 {
                target_speed += 18.0 * vane_bonus;
            }
            if p.pad_boost_timer > 0.0 {
                target_speed += 22.0;
            }
            if p.overheated {
                target_speed *= 0.78;
            }
            if p.drifting {
                // Slight lateral drag while sliding sideways, rewarded big on Drift Exit Surge!
                target_speed *= 0.94;
            }
            if p.hit_timer > 0.0 {
                target_speed *= 0.72;
            }

            let accel = if target_speed > p.speed_mps {
                // Deliberate, weighty repulsor-turbine spooling so every shift & boost pad matters!
                13.5 + (6 - p.gear) as f32 * 2.6 + if p.boosting || p.pad_boost_timer > 0.0 { 14.0 } else { 0.0 }
            } else {
                26.0
            };
            p.speed_mps += (target_speed - p.speed_mps).clamp(-accel * dt, accel * dt);

            // 6. Lateral Steering + Banked Turn Centrifugal Pull (Drifting counters outward drift!)
            let drift_steer_mul = if p.drifting { 1.48 } else { 1.0 };
            let air_steer_mul = if p.height > 0.1 { 0.65 } else { 1.0 };
            // Outward centrifugal drift on the high-speed right-hand banked turn pushes bike toward outer left (`-lane`)
            // unless the pilot steers right or holds Drift!
            let centrifugal = -curv * (p.speed_mps / 120.0).powf(1.3) * if p.drifting { 2.8 } else { 7.6 };
            p.lane += (steer * 16.5 * grip * drift_steer_mul * air_steer_mul + centrifugal) * dt;

            if p.lane.abs() > 10.4 {
                p.lane = p.lane.clamp(-10.4, 10.4);
                p.speed_mps *= (1.0 - 0.85 * dt).max(0.5);
                if p.gear > 2 && p.speed_mps < active_cap * 0.78 {
                    p.gear -= 1;
                }
            }
            let target_roll = (-steer * if p.drifting { 0.62 } else { 0.44 }).clamp(-0.68, 0.68);
            p.roll += (target_roll - p.roll) * (10.0 * dt).min(1.0);

            // 7. Boost Pads Pickup
            for &(pu, pl) in &self.boost_pads {
                if (p.u - pu).abs() < 0.0055 && (p.lane - pl).abs() < 2.6 && p.height < 1.2 {
                    p.pad_boost_timer = 1.35;
                    p.speed_mps = (p.speed_mps + 12.0).min(gear_caps[4] + boost_mps * 1.15);
                    callout = Some(("BOOST PAD!", [0.16, 0.96, 1.0, 1.0], 0.9));
                }
            }

            // 8. Jump Ramps & Jumpable Plasma Mines!
            for obs in &mut self.obstacles {
                if obs.triggered {
                    continue;
                }
                if (p.u - obs.u).abs() < 0.0045 && (p.lane - obs.lane).abs() < obs.half_w {
                    if obs.is_ramp {
                        obs.triggered = true;
                        p.z_vel = 18.5;
                        p.height = p.height.max(0.2);
                        p.pad_boost_timer = 1.45;
                        p.speed_mps += 10.0;
                        callout = Some(("JUMP RAMP! AIR BOOST!", [0.22, 1.0, 0.85, 1.0], 1.2));
                    } else if p.height >= 0.85 {
                        // Cleanly jumped over the plasma mine!
                        obs.triggered = true;
                        p.speed_mps += 5.0;
                        callout = Some(("CLEAN JUMP OVER HAZARD!", [0.35, 1.0, 0.48, 1.0], 0.9));
                    } else {
                        // Hit mine -> knocks down 1 gear & scrubs speed!
                        obs.triggered = true;
                        p.hit_timer = 0.65;
                        if p.gear > 1 {
                            p.gear -= 1;
                        }
                        p.speed_mps = (p.speed_mps * 0.70).max(24.0);
                        p.bounce = 0.32;
                        callout = Some(("MINE HIT! GEAR DOWN!", [1.0, 0.24, 0.18, 1.0], 1.2));
                    }
                }
            }

            // 9. Advance along the 4,400 m 1-Lap Timed Circuit!
            p.u += (p.speed_mps * dt) / CIRCUIT_LENGTH_M;
            if p.u >= 1.0 {
                p.u = 1.0;
                self.finished = true;
                self.best_lap_s = self.elapsed;
                let beat = self.elapsed <= self.track.target_record_s();
                self.finish_place = if beat { 1 } else { 2 };
            }
        }

        if let Some((txt, col, secs)) = callout {
            self.trigger_callout(txt, col, secs);
        }

        // Update 2 Alien Pace Rivals along the same 1-lap circuit
        for i in 1..self.racers.len() {
            let r = &mut self.racers[i];
            let pace = r.ai_base_speed * (0.75 + 0.30 * (self.elapsed / 5.0).clamp(0.0, 1.0));
            r.speed_mps += (pace - r.speed_mps) * (2.2 * dt).min(1.0);
            r.u = (r.u + (r.speed_mps * dt) / CIRCUIT_LENGTH_M).min(1.0);
            let target_lane = ((self.elapsed * 0.8 + i as f32 * 2.4).sin()) * 4.8;
            let dl = target_lane - r.lane;
            r.lane += dl.clamp(-4.5 * dt, 4.5 * dt);
            r.roll = (-dl * 0.08).clamp(-0.35, 0.35);
            r.boosting = r.u > 0.72;
        }
    }

    fn build_scene(&self, aspect: f32) -> (Uniforms3D, Vec<Vert3D>, Vec<Vert2D>, (u32, u32)) {
        let mut mb = MeshBuilder::new();
        let segs = 220usize;
        let half_w = 12.2f32;
        let (deck_tint, wall_tint, ring_tint, glass_tint, rail_accent) = match self.track {
            // Authentic 2004 KOTOR II `211tel` Citadel Station palette (teal-glass floor, light durasteel
            // oval-ribbed walls, iconic ochre-gold octagonal rings, cyan fluorescent ceiling strips!)
            SwoopTrack::TelosOrbital => (
                [0.10, 0.28, 0.34, 2.0],
                [0.64, 0.68, 0.70, 3.0],
                [0.86, 0.56, 0.14, 4.0],
                [0.12, 0.34, 0.42, 5.0],
                [0.42, 0.92, 1.0, 1.0],
            ),
            SwoopTrack::NarShaddaaGrandPrix => (
                [0.14, 0.12, 0.22, 2.0],
                [0.34, 0.30, 0.38, 3.0],
                [0.92, 0.38, 0.14, 4.0],
                [0.24, 0.12, 0.30, 5.0],
                [1.0, 0.30, 0.62, 1.0],
            ),
            SwoopTrack::OnderonColiseum => (
                [0.22, 0.18, 0.16, 2.0],
                [0.66, 0.56, 0.42, 3.0],
                [0.88, 0.64, 0.20, 4.0],
                [0.28, 0.22, 0.34, 5.0],
                [1.0, 0.72, 0.24, 1.0],
            ),
            SwoopTrack::DantooineTriOval => (
                [0.20, 0.22, 0.18, 2.0],
                [0.62, 0.54, 0.44, 3.0],
                [0.84, 0.58, 0.22, 4.0],
                [0.22, 0.34, 0.40, 5.0],
                [0.98, 0.78, 0.28, 1.0],
            ),
        };

        // 1. Full 2005 KOTOR II Citadel Hyper-Tunnel (`u <= 0.42`) -> Open Banked Orbital Skyway (`0.42..0.74`) -> Finish Tunnel (`0.74..1.0`)!
        for i in 0..segs {
            let u0 = (i as f32) / (segs as f32);
            let u1 = ((i + 1) as f32) / (segs as f32);
            let (p0, fwd0, r0, up0, _, _) = self.track_frame(u0);
            let (p1, _, r1, up1, _, _) = self.track_frame(u1);
            let v0 = u0 * (CIRCUIT_LENGTH_M / 12.0);
            let v1 = u1 * (CIRCUIT_LENGTH_M / 12.0);

            // Translucent teal-glass sub-deck grid floor (Mat 2)!
            mb.push_quad_uv(
                p0 - r0 * half_w,
                p0 + r0 * half_w,
                p1 + r1 * half_w,
                p1 - r1 * half_w,
                [0.0, v0],
                [1.0, v0],
                [1.0, v1],
                [0.0, v1],
                deck_tint,
            );

            // Structural underside bridge girder beam under every deck span (gives true depth on banked turn!)
            let under_col = [0.22, 0.25, 0.29, 3.0];
            for &side in &[-1.0f32, 1.0] {
                let s0 = p0 + r0 * (side * half_w);
                let s1 = p1 + r1 * (side * half_w);
                mb.push_quad_uv(
                    s0,
                    s1,
                    s1 - up1 * 3.2,
                    s0 - up0 * 3.2,
                    [0.0, v0],
                    [0.0, v1],
                    [1.0, v1],
                    [1.0, v0],
                    under_col,
                );
            }

            let in_hyper_tunnel = u0 < 0.42 || u0 >= 0.88;
            if in_hyper_tunnel {
                // --- AUTHENTIC 2004 KOTOR II `211tel` ENCLOSED OCTAGONAL CITADEL TUNNEL ---
                // Cross-section vertices matching `ref_211tel_dragstrip.png`:
                //   floor edge:  (±12.2, 0.0)
                //   bevel sill:  (±15.8, 2.2) -> recessed-oval brushed durasteel lower bulkhead (Mat 3)
                //   viewport:    (±15.8, 9.6) -> panoramic dark teal armored glass side viewports (Mat 5)
                //   upper bevel: (±11.2, 13.8) -> angled brushed durasteel upper ceiling soffit (Mat 3)
                //   roof spine:  (±2.4, 14.0) -> recessed central ceiling truss with 4-tube cyan/white lamps!
                for &side in &[-1.0f32, 1.0] {
                    let c0_0 = p0 + r0 * (side * half_w);
                    let c1_0 = p1 + r1 * (side * half_w);
                    let c0_1 = p0 + r0 * (side * 15.8) + up0 * 2.2;
                    let c1_1 = p1 + r1 * (side * 15.8) + up1 * 2.2;
                    let c0_2 = p0 + r0 * (side * 15.8) + up0 * 9.6;
                    let c1_2 = p1 + r1 * (side * 15.8) + up1 * 9.6;
                    let c0_3 = p0 + r0 * (side * 11.2) + up0 * 13.8;
                    let c1_3 = p1 + r1 * (side * 11.2) + up1 * 13.8;
                    let c0_4 = p0 + r0 * (side * 2.4) + up0 * 14.0;
                    let c1_4 = p1 + r1 * (side * 2.4) + up1 * 14.0;

                    // Lower angled durasteel sill with recessed oval panel pockets
                    mb.push_quad_uv(c0_0, c0_1, c1_1, c1_0, [0.0, v0], [1.0, v0], [1.0, v1], [0.0, v1], wall_tint);
                    // Side panoramic teal armored glass viewport wall
                    mb.push_quad_uv(c0_1, c0_2, c1_2, c1_1, [0.0, v0], [1.0, v0], [1.0, v1], [0.0, v1], glass_tint);
                    // Upper angled durasteel bulkhead soffit
                    mb.push_quad_uv(c0_2, c0_3, c1_3, c1_2, [0.0, v0], [1.0, v0], [1.0, v1], [0.0, v1], wall_tint);
                    // Upper flat ceiling flank (with recessed oval pockets)
                    mb.push_quad_uv(c0_3, c0_4, c1_4, c1_3, [0.0, v0], [1.0, v0], [1.0, v1], [0.0, v1], wall_tint);

                    // Lower glowing cyan-white perimeter floor cove strip (matching 211tel!)
                    mb.push_quad_uv(
                        c0_0 + up0 * 0.14,
                        c0_0 + r0 * (side * 0.42) + up0 * 0.34,
                        c1_0 + r1 * (side * 0.42) + up1 * 0.34,
                        c1_0 + up1 * 0.14,
                        [0.0, v0],
                        [1.0, v0],
                        [1.0, v1],
                        [0.0, v1],
                        rail_accent,
                    );
                }

                // Overhead central recessed ceiling truss spine + blazing 4-tube fluorescent light strips!
                let sp_l0 = p0 - r0 * 2.4 + up0 * 14.0;
                let sp_r0 = p0 + r0 * 2.4 + up0 * 14.0;
                let sp_l1 = p1 - r1 * 2.4 + up1 * 14.0;
                let sp_r1 = p1 + r1 * 2.4 + up1 * 14.0;
                mb.push_quad_uv(
                    sp_l0,
                    sp_r0,
                    sp_r1,
                    sp_l1,
                    [0.0, v0],
                    [1.0, v0],
                    [1.0, v1],
                    [0.0, v1],
                    [0.32, 0.36, 0.40, 3.0],
                );
                if i % 3 != 0 {
                    // Iconic 211tel cool-white/cyan 4-tube fluorescent ceiling lamp banks!
                    for &lx in &[-1.35f32, -0.45, 0.45, 1.35] {
                        mb.push_quad(
                            p0 + r0 * (lx - 0.18) + up0 * 13.72,
                            p0 + r0 * (lx + 0.18) + up0 * 13.72,
                            p1 + r1 * (lx + 0.18) + up1 * 13.72,
                            p1 + r1 * (lx - 0.18) + up1 * 13.72,
                            [0.80, 0.96, 1.0, 1.0],
                        );
                    }
                }

                // ICONIC KOTOR II `211tel` MASSIVE AMBER-GOLD OCTAGONAL RING GATES (with side mounting lugs!)
                if i % 5 == 2 {
                    let rot = Mat4::from_cols(r0.extend(0.0), up0.extend(0.0), fwd0.extend(0.0), Vec4::W);
                    // 8-segment beveled octagonal gold ring hugging the interior of the tunnel!
                    let ring_pts: [(f32, f32); 8] = [
                        (-11.8, 0.65),
                        (-15.0, 2.8),
                        (-15.0, 9.2),
                        (-10.8, 13.1),
                        (10.8, 13.1),
                        (15.0, 9.2),
                        (15.0, 2.8),
                        (11.8, 0.65),
                    ];
                    for k in 0..7 {
                        let (x0, y0) = ring_pts[k];
                        let (x1, y1) = ring_pts[k + 1];
                        let mid = Vec3::new((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0.0);
                        let dx = x1 - x0;
                        let dy = y1 - y0;
                        let seg_len = (dx * dx + dy * dy).sqrt();
                        let ang = dy.atan2(dx);
                        let xf = Mat4::from_translation(p0 + r0 * mid.x + up0 * mid.y)
                            * rot
                            * Mat4::from_rotation_z(ang);
                        mb.push_box(xf, Vec3::new(seg_len * 0.5 + 0.25, 0.62, 0.72), ring_tint);
                    }
                    // Signature horizontal mounting lugs protruding left & right of the gold ring (exact 211tel detail!)
                    for &side in &[-1.0f32, 1.0] {
                        let lug = Mat4::from_translation(p0 + r0 * (side * 15.3) + up0 * 5.8) * rot;
                        mb.push_box(lug, Vec3::new(0.95, 0.85, 0.90), ring_tint);
                    }
                }
            } else {
                // --- OPEN HIGH-BANKED ORBITAL PODRACER SKYWAY VIADUCT (`0.42 <= u < 0.88`) ---
                for &side in &[-1.0f32, 1.0] {
                    let b0 = p0 + r0 * (side * half_w);
                    let b1 = p1 + r1 * (side * half_w);
                    // Lower armored steel barrier wall
                    mb.push_quad_uv(
                        b0,
                        b1,
                        b1 + up1 * 1.65,
                        b0 + up0 * 1.65,
                        [0.0, v0],
                        [0.0, v1],
                        [1.0, v1],
                        [1.0, v0],
                        wall_tint,
                    );
                    // Upper angled transparent teal-glass blast catch-fence (extra tall on outer banked side!)
                    let fence_h = if side < 0.0 { 4.8 } else { 2.6 };
                    let flare = if side < 0.0 { 0.85 } else { 0.35 };
                    mb.push_quad_uv(
                        b0 + up0 * 1.65,
                        b1 + up1 * 1.65,
                        b1 + r1 * (side * flare) + up1 * fence_h,
                        b0 + r0 * (side * flare) + up0 * fence_h,
                        [0.0, v0],
                        [0.0, v1],
                        [1.0, v1],
                        [1.0, v0],
                        glass_tint,
                    );
                    // Glowing apex navigation rail along the top of the catch-fence
                    let trim_col = if side < 0.0 { [1.0, 0.64, 0.16, 1.0] } else { rail_accent };
                    mb.push_quad(
                        b0 + r0 * (side * flare) + up0 * fence_h,
                        b1 + r1 * (side * flare) + up1 * fence_h,
                        b1 + r1 * (side * flare) + up1 * (fence_h + 0.34),
                        b0 + r0 * (side * flare) + up0 * (fence_h + 0.34),
                        trim_col,
                    );
                }

                // Sweeping open-skyway structural rib pylons + distant illuminated Citadel Station docking towers!
                if i % 6 == 0 {
                    let rot = Mat4::from_cols(r0.extend(0.0), up0.extend(0.0), fwd0.extend(0.0), Vec4::W);
                    // Cantilevered golden-steel outer skyway C-arch ribs
                    let rib_l = Mat4::from_translation(p0 - r0 * (half_w + 1.4) + up0 * 4.4) * rot;
                    mb.push_box(rib_l, Vec3::new(0.65, 5.6, 0.85), wall_tint);
                    let cap_l = Mat4::from_translation(p0 - r0 * (half_w - 0.6) + up0 * 9.8) * rot * Mat4::from_rotation_z(-0.22);
                    mb.push_box(cap_l, Vec3::new(2.8, 0.55, 0.85), ring_tint);
                    // Distant monumental Citadel Station orbital spire outside the hairpin turn!
                    if i % 12 == 0 {
                        let outer = p0 - r0 * (half_w + 26.0);
                        mb.push_box(
                            Mat4::from_translation(outer + Vec3::new(0.0, 20.0, 0.0)),
                            Vec3::new(4.2, 48.0, 4.2),
                            [0.24, 0.30, 0.36, 3.0],
                        );
                        mb.push_box(
                            Mat4::from_translation(outer + Vec3::new(0.0, 69.0, 0.0)),
                            Vec3::new(5.2, 1.4, 5.2),
                            [0.24, 0.92, 1.0, 1.0],
                        );
                    }
                }
            }
        }

        // 2. Start Gantry (u = 0.0), Tunnel Breakout Portal (u = 0.42) & Checkered Finish Gantry (u = 1.0)!
        for &(ug, is_finish) in &[(0.0f32, false), (0.42f32, false), (1.0f32, true)] {
            let (p0, fwd, r0, u0, _, _) = self.track_frame(ug);
            let rot = Mat4::from_cols(r0.extend(0.0), u0.extend(0.0), fwd.extend(0.0), Vec4::W);
            for &side in &[-1.0f32, 1.0] {
                let pillar = Mat4::from_translation(p0 + r0 * (side * (half_w + 1.4)) + u0 * 7.0) * rot;
                mb.push_box(pillar, Vec3::new(1.1, 7.2, 1.3), [0.34, 0.38, 0.44, 3.0]);
            }
            let beam = Mat4::from_translation(p0 + u0 * 13.4) * rot;
            mb.push_box(
                beam,
                Vec3::new(half_w + 2.4, 1.45, 1.4),
                if is_finish { [0.95, 0.95, 0.95, 9.0] } else { ring_tint },
            );
            let strip = Mat4::from_translation(p0 + u0 * 11.8) * rot;
            mb.push_box(
                strip,
                Vec3::new(half_w + 1.2, 0.36, 1.52),
                if is_finish { [1.0, 0.88, 0.22, 1.0] } else { [0.22, 0.96, 1.0, 1.0] },
            );
        }

        // 3. Animated Scrolling KOTOR II Cyan-Gold Chevron Boost Pads (Mat 6)!
        for &(pu, pl) in &self.boost_pads {
            let (p0, fwd, r0, u0, _, _) = self.track_frame(pu);
            let center = p0 + r0 * pl + u0 * 0.14;
            let hw = 2.35f32;
            let hl = 6.2f32;
            mb.push_quad_uv(
                center - r0 * hw - fwd * hl,
                center + r0 * hw - fwd * hl,
                center + r0 * hw + fwd * hl,
                center - r0 * hw + fwd * hl,
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [0.0, 1.0],
                [0.12, 0.94, 1.0, 6.0],
            );
        }

        // 4. Riveted Hydraulic Jump Ramps (Mat 7) & Crackling Plasma Barrier Mines (Mat 8)!
        for obs in &self.obstacles {
            let (p0, fwd, r0, u0, _, _) = self.track_frame(obs.u);
            let rot = Mat4::from_cols(r0.extend(0.0), u0.extend(0.0), fwd.extend(0.0), Vec4::W);
            let base = p0 + r0 * obs.lane;
            let hw = obs.half_w * 0.92;
            if obs.is_ramp {
                // Beveled hydraulic steel wedge ramp with hazard trim & scrolling launch chevrons!
                let a = base - r0 * hw - fwd * 4.5 + u0 * 0.08;
                let b = base + r0 * hw - fwd * 4.5 + u0 * 0.08;
                let c = base + r0 * hw + fwd * 4.5 + u0 * 1.95;
                let d = base - r0 * hw + fwd * 4.5 + u0 * 1.95;
                mb.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.20, 0.95, 0.72, 7.0]);
                // Side steel wedge gussets & hydraulic rear struts
                mb.push_tri(a, d, base - r0 * hw + fwd * 4.5 + u0 * 0.05, [0.34, 0.38, 0.42, 3.0]);
                mb.push_tri(b, base + r0 * hw + fwd * 4.5 + u0 * 0.05, c, [0.34, 0.38, 0.42, 3.0]);
                let lip = Mat4::from_translation(base + u0 * 1.98 + fwd * 4.5) * rot;
                mb.push_box(lip, Vec3::new(hw, 0.14, 0.22), [1.0, 0.90, 0.28, 1.0]);
            } else {
                // Crackling crimson plasma energy barrier stretched between armored steel emitter posts!
                let a = base - r0 * hw + u0 * 0.18;
                let b = base + r0 * hw + u0 * 0.18;
                let c = base + r0 * hw + u0 * 1.18;
                let d = base - r0 * hw + u0 * 1.18;
                mb.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [1.0, 0.22, 0.14, 8.0]);
                for &sx in &[-hw, hw] {
                    let post = Mat4::from_translation(base + r0 * sx + u0 * 0.85) * rot;
                    mb.push_box(post, Vec3::new(0.36, 0.88, 0.48), [0.34, 0.38, 0.44, 3.0]);
                    let cap = Mat4::from_translation(base + r0 * sx + u0 * 1.80) * rot;
                    mb.push_box(cap, Vec3::new(0.22, 0.16, 0.22), [1.0, 0.28, 0.14, 1.0]);
                }
            }
        }

        // 5. Real KOTOR II 3D Swoop Racer Bikes (`v_swoop1` / `plc_swpbike1` / `v_superbike` / `plc_swpbike2`)!
        let catalog = kotor_bike_catalog();
        for (idx, r) in self.racers.iter().enumerate() {
            let (p0, fwd, right, up, _, _) = self.track_frame(r.u);
            let hover_y = 1.25 + r.height - r.bounce * 0.45 + (self.elapsed * 9.0 + idx as f32).sin() * 0.04;
            let pos = p0 + right * r.lane + up * hover_y;
            let basis = Mat4::from_cols(right.extend(0.0), up.extend(0.0), fwd.extend(0.0), Vec4::W);
            let xf = Mat4::from_translation(pos)
                * basis
                * Mat4::from_rotation_y(r.drift_angle)
                * Mat4::from_rotation_x(-r.pitch)
                * Mat4::from_rotation_z(r.roll);

            let mesh_verts: &[BakedBikeVert] = if idx == 0 {
                match self.build.chassis {
                    2 if !catalog.v_superbike.is_empty() => &catalog.v_superbike,
                    1 if !catalog.plc_swpbike1.is_empty() => &catalog.plc_swpbike1,
                    _ if !catalog.v_swoop1.is_empty() => &catalog.v_swoop1,
                    _ if !catalog.plc_swpbike1.is_empty() => &catalog.plc_swpbike1,
                    _ => &[],
                }
            } else if idx % 2 == 1 && !catalog.plc_swpbike2.is_empty() {
                &catalog.plc_swpbike2
            } else if !catalog.v_swoop1.is_empty() {
                &catalog.v_swoop1
            } else {
                &[]
            };

            if !mesh_verts.is_empty() {
                // Blend subtle 18% livery paint accent while preserving authentic KOTOR II textures!
                let tint = if idx == 0 && self.build.paint > 0 { 0.22 } else { 0.0 };
                for bv in mesh_verts {
                    let wp = xf.transform_point3(bv.pos);
                    let wn = xf.transform_vector3(bv.norm).normalize_or_zero();
                    let col = if tint > 0.0 {
                        [
                            bv.col[0] * (1.0 - tint) + r.livery[0] * tint,
                            bv.col[1] * (1.0 - tint) + r.livery[1] * tint,
                            bv.col[2] * (1.0 - tint) + r.livery[2] * tint,
                            bv.col[3],
                        ]
                    } else {
                        bv.col
                    };
                    mb.verts.push(Vert3D {
                        pos: wp.to_array(),
                        norm: wn.to_array(),
                        col,
                        uv: [0.0, 0.0],
                    });
                }
            } else {
                // Headless/no-install fallback silhouette (unit tests without game files)
                mb.push_wedge(xf, 0.62, 0.36, 2.25, [r.livery[0], r.livery[1], r.livery[2], 0.0]);
            }

            // Sleek tapered central rear plasma exhaust cone anchored flush to each bike's real tail nozzle!
            let (rear_z, nozzle_y) = if !mesh_verts.is_empty() {
                let min_z = mesh_verts.iter().fold(0.0f32, |acc, v| acc.min(v.pos.z));
                let mut sum_y = 0.0f32;
                let mut cnt = 0u32;
                for v in mesh_verts {
                    if v.pos.z <= min_z + 0.45 {
                        sum_y += v.pos.y;
                        cnt += 1;
                    }
                }
                let ny = if cnt > 0 { (sum_y / cnt as f32).clamp(-0.25, 0.25) } else { 0.0 };
                (min_z, ny)
            } else {
                (-1.15, 0.0)
            };
            let super_burn = r.boosting || r.drift_surge_timer > 0.0 || r.pad_boost_timer > 0.0;
            let plume_len = if super_burn { 1.65 } else { 0.56 + (r.gear as f32) * 0.12 };
            let plume_col = if r.boosting || r.pad_boost_timer > 0.0 {
                [0.24, 0.96, 1.0, 1.0]
            } else if r.drift_surge_timer > 0.0 {
                [1.0, 0.88, 0.28, 1.0]
            } else {
                [1.0, 0.54, 0.16, 1.0]
            };
            // `push_wedge(..., len)` rotated by `PI` spans `[t_z - len, t_z + 0.5 * len]`, so setting
            // `t_z = (rear_z + 0.14) - 0.5 * plume_len` seats the cone base 14 cm inside the real nozzle
            // collar while extending a clean 1.5 * plume_len tapered jet directly behind the tail!
            mb.push_wedge(
                xf * Mat4::from_translation(Vec3::new(0.0, nozzle_y, rear_z + 0.14 - plume_len * 0.5))
                    * Mat4::from_rotation_y(PI),
                if super_burn { 0.20 } else { 0.13 },
                if super_burn { 0.15 } else { 0.10 },
                plume_len,
                plume_col,
            );
            // White-hot inner core spike
            let core_len = plume_len * 0.58;
            mb.push_wedge(
                xf * Mat4::from_translation(Vec3::new(0.0, nozzle_y, rear_z + 0.10 - core_len * 0.5))
                    * Mat4::from_rotation_y(PI),
                if super_burn { 0.09 } else { 0.065 },
                if super_burn { 0.08 } else { 0.055 },
                core_len,
                [0.95, 0.98, 1.0, 1.0],
            );
            if r.drifting {
                for &sx in &[-0.55f32, 0.55] {
                    mb.push_wedge(
                        xf * Mat4::from_translation(Vec3::new(sx, nozzle_y - 0.18, rear_z - 0.35))
                            * Mat4::from_rotation_y(PI),
                        0.05,
                        0.05,
                        0.85,
                        [1.0, 0.78, 0.22, 1.0],
                    );
                }
            }
        }

        // Dynamic Podracer behind-the-bike chase camera (tracks jump height, drift yaw & boost FOV warp!)
        let p = &self.racers[0];
        let (p0, fwd, right, up, _, _) = self.track_frame(p.u);
        let bike_pos = p0 + right * p.lane + up * (1.15 + p.height * 0.85);
        let turbo_on = p.boosting || p.drift_surge_timer > 0.0 || p.pad_boost_timer > 0.0;
        let cam_back = if turbo_on { 7.8 } else { 6.5 };
        let cam_pos = bike_pos - fwd * cam_back + up * (2.55 + p.height * 0.22) + right * (-p.drift_angle * 1.6);
        let cam_target = bike_pos + fwd * 16.0 + up * 0.75;
        let fov_deg: f32 = if turbo_on { 75.0 } else { 63.0 + (p.gear as f32) * 1.4 };
        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.25, 1400.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, up);

        let (sky_top, sky_hor, sky_acc, theme_id) = match self.track {
            SwoopTrack::TelosOrbital => ([0.01, 0.04, 0.09, 1.0], [0.08, 0.22, 0.30, 1.0], [0.22, 0.88, 1.0, 1.0], 0.0),
            SwoopTrack::DantooineTriOval => ([0.14, 0.24, 0.44, 1.0], [0.78, 0.54, 0.28, 1.0], [1.0, 0.72, 0.24, 1.0], 1.0),
            SwoopTrack::OnderonColiseum => ([0.10, 0.06, 0.22, 1.0], [0.46, 0.20, 0.38, 1.0], [1.0, 0.48, 0.20, 1.0], 2.0),
            SwoopTrack::NarShaddaaGrandPrix => ([0.03, 0.02, 0.10, 1.0], [0.20, 0.08, 0.28, 1.0], [1.0, 0.26, 0.58, 1.0], 3.0),
        };

        let uniforms = Uniforms3D {
            view_proj: (proj * view).to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: Vec3::new(0.32, 0.90, 0.28).normalize().extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 0.0, 0.0, theme_id],
        };

        // Crisp 2D Podracer Telemetry HUD (1280x720 virtual space)
        let mut hud = Hud2D::new(1280, 720);
        // Top-center 1-Lap Timed Stopwatch & Track Progress Banner
        hud.rect(260.0, 12.0, 760.0, 72.0, [0.03, 0.05, 0.09, 0.84]);
        hud.rect_outline(260.0, 12.0, 760.0, 72.0, 2.0, [0.18, 0.84, 1.0, 0.90]);
        hud.text_centered(640.0, 18.0, 2.0, [1.0, 0.86, 0.26, 1.0], self.track.display_name());
        let mins = (self.elapsed / 60.0).floor() as u32;
        let secs = self.elapsed % 60.0;
        let rec = self.prev_best_s.map_or(self.track.target_record_s(), |b| b.min(self.track.target_record_s()));
        let rec_tag = if self.prev_best_s.is_some_and(|b| b <= self.track.target_record_s()) { "YOUR #1" } else { "RECORD" };
        let stats = format!(
            "TIME {:01}:{:05.2}   {rec_tag} {}   1 LAP   {:02.0}%",
            mins,
            secs,
            SwoopTrack::format_time(rec),
            self.player_progress() * 100.0
        );
        hud.text_centered(640.0, 40.0, 2.0, [0.88, 0.97, 1.0, 1.0], &stats);
        // Track progress bar with Drag Strip / Banked Turn / Finish Chute divider ticks!
        hud.rect(320.0, 62.0, 640.0, 10.0, [0.10, 0.13, 0.18, 0.95]);
        hud.rect(320.0, 62.0, 640.0 * self.player_progress(), 10.0, [0.18, 0.92, 1.0, 1.0]);
        hud.rect(320.0 + 640.0 * 0.42, 60.0, 3.0, 14.0, [1.0, 0.72, 0.18, 1.0]);
        hud.rect(320.0 + 640.0 * 0.74, 60.0, 3.0, 14.0, [1.0, 0.72, 0.18, 1.0]);
        hud.rect(390.0, 82.0, 500.0, 22.0, [0.02, 0.05, 0.10, 0.80]);
        hud.rect_outline(390.0, 82.0, 500.0, 22.0, 1.0, [0.20, 0.72, 0.92, 0.55]);
        hud.text_centered(640.0, 87.0, 1.6, [0.84, 0.95, 1.0, 1.0], self.sector_name(p.u));

        // Transient Action Callout Banner (PERFECT SHIFT!, DRIFT SURGE!, BOOST PAD!, JUMP RAMP!)
        if self.callout_timer > 0.0 {
            hud.rect(410.0, 112.0, 460.0, 30.0, [0.05, 0.08, 0.14, 0.85]);
            hud.rect_outline(410.0, 112.0, 460.0, 30.0, 2.0, self.callout_col);
            hud.text_centered(640.0, 120.0, 2.0, self.callout_col, self.callout_text);
        }

        // Bottom-right Cockpit Cluster: GEAR 1..5 + RPM Shift Gauge + Speed + Heat + Drift Charge!
        hud.rect(898.0, 520.0, 358.0, 182.0, [0.03, 0.05, 0.09, 0.84]);
        hud.rect_outline(898.0, 520.0, 358.0, 182.0, 2.0, [0.18, 0.84, 1.0, 0.85]);
        let gtxt = format!("G{}", p.gear);
        let gcol = if p.gear == 5 { [0.24, 1.0, 0.48, 1.0] } else { [1.0, 0.84, 0.22, 1.0] };
        hud.text(916.0, 534.0, 4.4, gcol, &gtxt);
        let spd = format!("{:03.0} KM/H", self.player_speed_kmh());
        hud.text(994.0, 540.0, 3.4, [0.22, 0.96, 1.0, 1.0], &spd);

        // RPM Tachometer with glowing green SHIFT SWEET-SPOT!
        let in_shift_zone = p.gear < 5 && p.rpm >= 0.72;
        hud.text(
            916.0,
            584.0,
            1.5,
            if in_shift_zone { [0.24, 1.0, 0.42, 1.0] } else { [0.76, 0.86, 0.94, 1.0] },
            if in_shift_zone { "SHIFT UP NOW! [E / RB / LMB]" } else if p.gear == 5 { "TOP GEAR 5 - PINNED!" } else { "RPM TACHOMETER" },
        );
        hud.rect(916.0, 600.0, 320.0, 16.0, [0.10, 0.12, 0.16, 0.95]);
        // Green sweet-spot background band (72%..96%)
        hud.rect(916.0 + 320.0 * 0.72, 600.0, 320.0 * 0.24, 16.0, [0.12, 0.42, 0.18, 0.90]);
        let rpm_col = if p.rpm > 0.95 {
            [1.0, 0.22, 0.18, 1.0]
        } else if p.rpm >= 0.72 {
            [0.24, 1.0, 0.44, 1.0]
        } else {
            [0.20, 0.88, 1.0, 1.0]
        };
        hud.rect(916.0, 600.0, 320.0 * p.rpm.clamp(0.0, 1.0), 16.0, rpm_col);

        // Drift Charge Bar
        hud.text(916.0, 624.0, 1.4, [1.0, 0.78, 0.22, 1.0], if p.drifting { "DRIFTING - RELEASE FOR SURGE!" } else { "DRIFT CHARGE" });
        hud.rect(916.0, 639.0, 320.0, 12.0, [0.10, 0.12, 0.16, 0.95]);
        hud.rect(916.0, 639.0, 320.0 * p.drift_charge.clamp(0.0, 1.0), 12.0, [1.0, 0.74, 0.18, 1.0]);

        // Engine Heat Bar
        hud.text(916.0, 658.0, 1.4, if p.overheated { [1.0, 0.24, 0.20, 1.0] } else { [0.76, 0.84, 0.92, 1.0] }, if p.overheated { "CORE OVERHEAT!" } else { "BOOST CORE HEAT" });
        hud.rect(916.0, 673.0, 320.0, 12.0, [0.10, 0.12, 0.16, 0.95]);
        let hf = (p.heat / 100.0).clamp(0.0, 1.0);
        let hcol = if p.overheated || hf > 0.80 {
            [1.0, 0.20, 0.18, 1.0]
        } else if hf > 0.50 {
            [1.0, 0.68, 0.16, 1.0]
        } else {
            [0.18, 0.88, 1.0, 1.0]
        };
        hud.rect(916.0, 673.0, 320.0 * hf, 12.0, hcol);

        // Bottom-left Controls Legend
        hud.rect(18.0, 662.0, 856.0, 38.0, [0.03, 0.05, 0.09, 0.80]);
        hud.rect_outline(18.0, 662.0, 856.0, 38.0, 1.5, [0.22, 0.62, 0.80, 0.75]);
        hud.text(30.0, 674.0, 1.65, [0.85, 0.92, 0.98, 1.0], "A/D STEER | E/RB SHIFT | SPACE/A JUMP | SHIFT/LT DRIFT | F/X BOOST | ESC EXIT");

        if self.finished {
            let best_overall = self.prev_best_s.map_or(self.best_lap_s, |p| p.min(self.best_lap_s));
            let beat = best_overall <= self.track.target_record_s();
            let standings = self.track.standings(Some(best_overall), "YOU - THE EXILE");
            hud.rect(270.0, 175.0, 740.0, 340.0, [0.03, 0.05, 0.11, 0.94]);
            hud.rect_outline(270.0, 175.0, 740.0, 340.0, 3.0, if beat { [1.0, 0.84, 0.22, 1.0] } else { [0.22, 0.86, 1.0, 1.0] });
            let hdr = if beat { "NEW #1 TRACK CHAMPION!" } else { "RUN COMPLETE!" };
            hud.text_centered(640.0, 198.0, 3.0, if beat { [1.0, 0.88, 0.26, 1.0] } else { [0.26, 0.94, 1.0, 1.0] }, hdr);
            let tline = format!("YOUR TIME  {}   (CHAMPS MARK  {})", SwoopTrack::format_time(self.best_lap_s), SwoopTrack::format_time(self.track.target_record_s()));
            hud.text_centered(640.0, 240.0, 1.9, [0.92, 0.96, 1.0, 1.0], &tline);
            hud.text_centered(640.0, 274.0, 1.8, [0.55, 0.88, 1.0, 1.0], "PLANETARY LEADERBOARD");
            for (idx, (rank, name, t_s, is_p)) in standings.iter().take(4).enumerate() {
                let ry = 304.0 + (idx as f32) * 34.0;
                if *is_p {
                    hud.rect(310.0, ry - 4.0, 660.0, 28.0, [0.12, 0.26, 0.36, 0.90]);
                    hud.rect_outline(310.0, ry - 4.0, 660.0, 28.0, 1.5, [1.0, 0.84, 0.22, 0.95]);
                }
                let col = if *is_p {
                    [1.0, 0.92, 0.36, 1.0]
                } else {
                    [0.82, 0.88, 0.94, 1.0]
                };
                let row_txt = format!("#{rank}  {:<24}  {}", name.to_uppercase(), SwoopTrack::format_time(*t_s));
                hud.text(332.0, ry + 2.0, 1.9, col, &row_txt);
            }
            hud.text_centered(640.0, 466.0, 1.9, [0.24, 1.0, 0.56, 1.0], "[R] RACE AGAIN   |   [ENTER / ESC] RETURN TO PADDOCK");
        }

        (uniforms, mb.verts, hud.verts, (1280, 720))
    }
}

// --- #12 Native 3D Jedi Starfighter Space Combat Simulation -----------------------------------------

#[derive(Clone, Debug)]
struct EnemyFighter {
    pos: Vec3,
    vel: Vec3,
    hp: f32,
    max_hp: f32,
    fire_cd: f32,
    is_capital: bool,
    orbit_phase: f32,
}

#[derive(Clone, Debug)]
struct SpaceBolt {
    pos: Vec3,
    vel: Vec3,
    ttl: f32,
    from_player: bool,
    torpedo: bool,
}

#[derive(Clone, Debug)]
pub struct StarfighterState {
    pub mission: StarfighterMission,
    pub elapsed: f32,
    pub player_pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub speed: f32,
    pub hull: f32,
    pub shield: f32,
    pub force: f32,
    pub score: u32,
    pub reflex_timer: f32,
    pub shield_boost_timer: f32,
    pub shockwave_radius: f32,
    pub fire_cd: f32,
    pub torp_cd: f32,
    pub enemies: Vec<EnemyFighter>,
    pub bolts: Vec<SpaceBolt>,
    pub asteroids: Vec<(Vec3, f32)>,
    pub finished: bool,
    pub won: bool,
}

impl StarfighterState {
    pub fn new(mission: StarfighterMission) -> Self {
        let count = mission.enemy_count();
        let mut enemies = Vec::with_capacity(count + 1);
        // Capital Cruiser / IGBC Dreadnought anchor ahead in the sector!
        enemies.push(EnemyFighter {
            pos: Vec3::new(0.0, 18.0, -240.0),
            vel: Vec3::ZERO,
            hp: 420.0,
            max_hp: 420.0,
            fire_cd: 1.6,
            is_capital: true,
            orbit_phase: 0.0,
        });
        for i in 0..count {
            let a = (i as f32 / count as f32) * TAU;
            let ring_r = 45.0 + (i % 4) as f32 * 28.0;
            let z = -95.0 - (i as f32) * 14.0;
            enemies.push(EnemyFighter {
                pos: Vec3::new(a.cos() * ring_r, a.sin() * 26.0 + 4.0, z),
                vel: Vec3::new(-a.sin() * 24.0, 0.0, 10.0),
                hp: 45.0,
                max_hp: 45.0,
                fire_cd: 1.4 + (i % 5) as f32 * 0.45,
                is_capital: false,
                orbit_phase: a,
            });
        }
        let mut asteroids = Vec::new();
        for i in 0..26 {
            let fi = i as f32;
            let ax = (fi * 73.1).sin() * 190.0;
            let ay = (fi * 41.7).cos() * 85.0;
            let az = -45.0 - (i as f32) * 18.0;
            let rad = 4.5 + (i % 5) as f32 * 2.4;
            asteroids.push((Vec3::new(ax, ay, az), rad));
        }
        Self {
            mission,
            elapsed: 0.0,
            player_pos: Vec3::new(0.0, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            speed: 52.0,
            hull: 100.0,
            shield: 100.0,
            force: 100.0,
            score: 0,
            reflex_timer: 0.0,
            shield_boost_timer: 0.0,
            shockwave_radius: 0.0,
            fire_cd: 0.0,
            torp_cd: 0.0,
            enemies,
            bolts: Vec::new(),
            asteroids,
            finished: false,
            won: false,
        }
    }

    pub fn forward(&self) -> Vec3 {
        let q = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        (q * Vec3::NEG_Z).normalize()
    }

    pub fn right(&self) -> Vec3 {
        let q = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        (q * Vec3::X).normalize()
    }

    pub fn up(&self) -> Vec3 {
        let q = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        (q * Vec3::Y).normalize()
    }

    pub fn trigger_force_reflex(&mut self) -> bool {
        if self.force >= 35.0 && self.reflex_timer <= 0.1 {
            self.force -= 35.0;
            self.reflex_timer = 5.5;
            return true;
        }
        false
    }

    pub fn trigger_force_shield(&mut self) -> bool {
        if self.force >= 30.0 {
            self.force -= 30.0;
            self.shield = (self.shield + 55.0).min(100.0);
            self.shield_boost_timer = 4.5;
            return true;
        }
        false
    }

    pub fn trigger_force_shockwave(&mut self) -> bool {
        if self.force >= 45.0 {
            self.force -= 45.0;
            self.shockwave_radius = 1.0;
            let ppos = self.player_pos;
            for e in &mut self.enemies {
                if e.pos.distance(ppos) < 115.0 {
                    e.hp -= if e.is_capital { 75.0 } else { 80.0 };
                }
            }
            // Clear nearby incoming hostile bolts!
            self.bolts.retain(|b| b.from_player || b.pos.distance(ppos) > 110.0);
            return true;
        }
        false
    }

    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>, mouse_fire: bool) {
        let dt = dt.clamp(0.0, 0.05);
        if self.finished {
            return;
        }
        self.elapsed += dt;

        // Force Powers hotkeys (1=Reflex, 2=Shield, 3=Shockwave)
        if keys.contains(&KeyCode::Digit1) {
            let _ = self.trigger_force_reflex();
        }
        if keys.contains(&KeyCode::Digit2) {
            let _ = self.trigger_force_shield();
        }
        if keys.contains(&KeyCode::Digit3) {
            let _ = self.trigger_force_shockwave();
        }

        self.reflex_timer = (self.reflex_timer - dt).max(0.0);
        self.shield_boost_timer = (self.shield_boost_timer - dt).max(0.0);
        if self.shockwave_radius > 0.0 {
            self.shockwave_radius += 180.0 * dt;
            if self.shockwave_radius > 135.0 {
                self.shockwave_radius = 0.0;
            }
        }
        self.force = (self.force + 7.5 * dt).min(100.0);
        self.shield = (self.shield + 2.8 * dt).min(100.0);

        let enemy_dt = if self.reflex_timer > 0.0 { dt * 0.35 } else { dt };

        // 6-DOF arcade fighter steering
        let yaw_in = (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0 } else { 0.0 });
        let pitch_in = (if keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) { 1.0 } else { 0.0 });
        let roll_in = (if keys.contains(&KeyCode::KeyQ) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyE) { 1.0 } else { 0.0 });

        self.yaw += yaw_in * 1.55 * dt;
        self.pitch = (self.pitch + pitch_in * 1.25 * dt).clamp(-1.05, 1.05);
        let target_roll = yaw_in * 0.55 + roll_in * 1.15;
        self.roll += (target_roll - self.roll) * (8.0 * dt).min(1.0);

        let boost = keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight);
        let target_spd = if boost { 94.0 } else { 54.0 };
        self.speed += (target_spd - self.speed) * (4.5 * dt).min(1.0);

        let fwd = self.forward();
        let right = self.right();
        let up = self.up();
        self.player_pos += fwd * (self.speed * dt);
        // Soft arena tether keeps action intense around the capital ship battlezone
        if self.player_pos.length() > 380.0 {
            self.player_pos = self.player_pos.normalize() * 380.0;
        }

        // Twin Laser Cannons (`Space` / Left Mouse) & Lock-On Proton Torpedo (`KeyX`)
        self.fire_cd = (self.fire_cd - dt).max(0.0);
        self.torp_cd = (self.torp_cd - dt).max(0.0);
        if (keys.contains(&KeyCode::Space) || mouse_fire) && self.fire_cd <= 0.0 {
            self.fire_cd = if self.reflex_timer > 0.0 { 0.09 } else { 0.14 };
            for &side in &[-1.6f32, 1.6] {
                self.bolts.push(SpaceBolt {
                    pos: self.player_pos + right * side + fwd * 2.4 - up * 0.2,
                    vel: fwd * 285.0,
                    ttl: 2.2,
                    from_player: true,
                    torpedo: false,
                });
            }
        }
        if keys.contains(&KeyCode::KeyX) && self.torp_cd <= 0.0 {
            self.torp_cd = 2.4;
            let aim = self
                .nearest_enemy_in_cone()
                .map(|idx| (self.enemies[idx].pos - self.player_pos).normalize())
                .unwrap_or(fwd);
            self.bolts.push(SpaceBolt {
                pos: self.player_pos + fwd * 3.0 - up * 0.4,
                vel: aim * 210.0,
                ttl: 3.4,
                from_player: true,
                torpedo: true,
            });
        }

        // Update enemies & enemy blaster fire
        let ppos = self.player_pos;
        for e in &mut self.enemies {
            if !e.is_capital {
                e.orbit_phase += 0.55 * enemy_dt;
                let desired = ppos + Vec3::new(e.orbit_phase.cos() * 82.0, (e.orbit_phase * 1.4).sin() * 24.0, e.orbit_phase.sin() * 82.0 - 40.0);
                let steer_v = (desired - e.pos).normalize_or_zero() * 36.0;
                e.vel = e.vel.lerp(steer_v, (1.8 * enemy_dt).min(1.0));
                e.pos += e.vel * enemy_dt;
            }
            e.fire_cd -= enemy_dt;
            if e.fire_cd <= 0.0 && e.pos.distance(ppos) < 260.0 {
                e.fire_cd = if e.is_capital { 1.35 } else { 2.2 };
                let dir = (ppos - e.pos).normalize_or_zero();
                self.bolts.push(SpaceBolt {
                    pos: e.pos + dir * 4.0,
                    vel: dir * 135.0,
                    ttl: 2.6,
                    from_player: false,
                    torpedo: false,
                });
            }
        }

        // Update bolts & hit detection
        let mut hits_taken = 0.0f32;
        for b in &mut self.bolts {
            b.pos += b.vel * if b.from_player { dt } else { enemy_dt };
            b.ttl -= dt;
            if b.from_player {
                for e in &mut self.enemies {
                    let hit_r = if e.is_capital { 24.0 } else { 6.2 };
                    if e.hp > 0.0 && b.pos.distance(e.pos) < hit_r {
                        e.hp -= if b.torpedo { 95.0 } else { 18.0 };
                        b.ttl = 0.0;
                        break;
                    }
                }
            } else if b.pos.distance(ppos) < 4.5 {
                b.ttl = 0.0;
                if self.shield_boost_timer <= 0.0 {
                    hits_taken += 8.0;
                }
            }
        }
        self.bolts.retain(|b| b.ttl > 0.0);

        if hits_taken > 0.0 {
            let abs_sh = self.shield.min(hits_taken);
            self.shield -= abs_sh;
            self.hull = (self.hull - (hits_taken - abs_sh)).max(0.0);
        }

        let before = self.enemies.len();
        self.enemies.retain(|e| e.hp > 0.0);
        let killed = before.saturating_sub(self.enemies.len()) as u32;
        self.score += killed * 250;

        if self.enemies.is_empty() {
            self.finished = true;
            self.won = true;
            self.score += 1000;
        } else if self.hull <= 0.0 {
            self.finished = true;
            self.won = false;
        }
    }

    fn nearest_enemy_in_cone(&self) -> Option<usize> {
        let fwd = self.forward();
        self.enemies
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let d = e.pos - self.player_pos;
                let dist = d.length();
                let dot = d.normalize_or_zero().dot(fwd);
                (dot > 0.55 && dist < 340.0).then_some((i, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn build_scene(&self, aspect: f32) -> (Uniforms3D, Vec<Vert3D>, Vec<Vert2D>, (u32, u32)) {
        let mut mb = MeshBuilder::new();
        let fwd = self.forward();
        let right = self.right();
        let up = self.up();

        // 1. Player's 3D Delta-7 Jedi Starfighter!
        let p_basis = Mat4::from_cols(right.extend(0.0), up.extend(0.0), (-fwd).extend(0.0), Vec4::W);
        let p_xf = Mat4::from_translation(self.player_pos) * p_basis * Mat4::from_rotation_z(self.roll);
        // Note: `push_wedge` points toward +Z in local space, while fighter forward is -Z -> rotate Y by PI
        let ship_xf = p_xf * Mat4::from_rotation_y(PI);
        mb.push_wedge(ship_xf, 1.95, 0.42, 3.1, [0.88, 0.90, 0.94, 0.0]);
        mb.push_wedge(
            ship_xf * Mat4::from_translation(Vec3::new(0.0, 0.14, -0.15)),
            0.78,
            0.34,
            2.3,
            [0.82, 0.14, 0.16, 0.0],
        );
        // Cockpit canopy + twin sapphire ion thrusters
        mb.push_box(
            ship_xf * Mat4::from_translation(Vec3::new(0.0, 0.36, -0.55)),
            Vec3::new(0.32, 0.20, 0.72),
            [0.10, 0.24, 0.36, 0.0],
        );
        for &sx in &[-0.52f32, 0.52] {
            mb.push_box(
                ship_xf * Mat4::from_translation(Vec3::new(sx, 0.0, -1.72)),
                Vec3::new(0.20, 0.16, 0.45),
                [0.24, 0.88, 1.0, 1.0],
            );
        }

        // Active Force Shield shimmering dome or expanding Force Shockwave ring
        if self.shield_boost_timer > 0.0 {
            mb.push_box(ship_xf, Vec3::new(2.5, 0.95, 3.6), [0.22, 0.72, 1.0, 1.0]);
        }
        if self.shockwave_radius > 0.5 {
            let r = self.shockwave_radius;
            for k in 0..24 {
                let a0 = TAU * k as f32 / 24.0;
                let a1 = TAU * (k + 1) as f32 / 24.0;
                let v0 = self.player_pos + Vec3::new(a0.cos() * r, 0.0, a0.sin() * r);
                let v1 = self.player_pos + Vec3::new(a1.cos() * r, 0.0, a1.sin() * r);
                mb.push_quad(v0, v1, v1 + Vec3::Y * 2.2, v0 + Vec3::Y * 2.2, [0.28, 0.92, 1.0, 1.0]);
            }
        }

        // 2. Drifting 3D Asteroids
        for &(apos, rad) in &self.asteroids {
            let xf = Mat4::from_translation(apos) * Mat4::from_rotation_y(self.elapsed * 0.12 + rad);
            mb.push_box(xf, Vec3::splat(rad * 0.78), [0.30, 0.28, 0.26, 0.0]);
        }

        // 3. Enemy Sith Interceptors & Massive Capital Cruiser / Dreadnought!
        for e in &self.enemies {
            if e.is_capital {
                let cxf = Mat4::from_translation(e.pos);
                // Monumental Sith Interdictor / Harrower-style twin-prow capital ship!
                mb.push_wedge(cxf, 28.0, 9.5, 62.0, [0.16, 0.17, 0.22, 0.0]);
                mb.push_box(
                    cxf * Mat4::from_translation(Vec3::new(0.0, 11.5, -14.0)),
                    Vec3::new(11.0, 4.5, 9.0),
                    [0.20, 0.22, 0.28, 0.0],
                );
                // Glowing crimson command bridge & triple engine bank
                mb.push_box(
                    cxf * Mat4::from_translation(Vec3::new(0.0, 12.2, -4.8)),
                    Vec3::new(7.5, 1.2, 0.8),
                    [1.0, 0.22, 0.26, 1.0],
                );
                for &ex in &[-14.0f32, 0.0, 14.0] {
                    mb.push_box(
                        cxf * Mat4::from_translation(Vec3::new(ex, 0.0, -32.0)),
                        Vec3::new(3.6, 3.2, 1.5),
                        [0.95, 0.34, 0.14, 1.0],
                    );
                }
            } else {
                let efwd = e.vel.normalize_or_zero();
                let look = if efwd.length_squared() > 0.1 {
                    Mat4::look_to_rh(Vec3::ZERO, efwd, Vec3::Y).inverse()
                } else {
                    Mat4::IDENTITY
                };
                let exf = Mat4::from_translation(e.pos) * look * Mat4::from_rotation_y(PI);
                // Sleek obsidian & crimson Sith Interceptor!
                mb.push_wedge(exf, 2.6, 0.65, 3.4, [0.12, 0.13, 0.18, 0.0]);
                for &sx in &[-2.4f32, 2.4] {
                    mb.push_box(
                        exf * Mat4::from_translation(Vec3::new(sx, 0.0, -0.3)),
                        Vec3::new(0.16, 1.35, 2.1),
                        [0.22, 0.24, 0.30, 0.0],
                    );
                }
                mb.push_box(
                    exf * Mat4::from_translation(Vec3::new(0.0, 0.15, -1.9)),
                    Vec3::new(0.45, 0.35, 0.45),
                    [1.0, 0.20, 0.22, 1.0],
                );
            }
        }

        // 4. Blazing 3D Laser Bolts & Proton Torpedoes!
        for b in &self.bolts {
            let bdir = b.vel.normalize_or_zero();
            let rot = Mat4::look_to_rh(Vec3::ZERO, bdir, Vec3::Y).inverse();
            let bxf = Mat4::from_translation(b.pos) * rot;
            let (sz, col) = if b.torpedo {
                (Vec3::new(0.38, 0.38, 2.8), [0.35, 0.92, 1.0, 1.0])
            } else if b.from_player {
                (Vec3::new(0.16, 0.16, 3.8), [0.22, 1.0, 0.42, 1.0])
            } else {
                (Vec3::new(0.18, 0.18, 3.6), [1.0, 0.18, 0.20, 1.0])
            };
            mb.push_box(bxf, sz, col);
        }

        // 3rd-person Jedi Starfighter arcade chase camera
        let cam_pos = self.player_pos - fwd * 11.5 + up * 3.1;
        let cam_target = self.player_pos + fwd * 42.0;
        let proj = Mat4::perspective_rh(62.0f32.to_radians(), aspect, 0.4, 1800.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, up);
        let vp = proj * view;

        let (sky_top, sky_hor, sky_acc) = match self.mission {
            StarfighterMission::PeragusDebris => ([0.02, 0.015, 0.04, 1.0], [0.08, 0.04, 0.03, 1.0], [0.95, 0.42, 0.16, 1.0]),
            StarfighterMission::NarShaddaaConvoy => ([0.015, 0.03, 0.05, 1.0], [0.04, 0.10, 0.08, 1.0], [0.24, 0.92, 0.62, 1.0]),
            StarfighterMission::OnderonBlockade => ([0.01, 0.02, 0.06, 1.0], [0.05, 0.12, 0.24, 1.0], [0.28, 0.72, 1.0, 1.0]),
            StarfighterMission::UnknownRegionsVanguard => ([0.02, 0.01, 0.06, 1.0], [0.12, 0.03, 0.18, 1.0], [0.84, 0.22, 1.0, 1.0]),
        };

        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: Vec3::new(0.5, 0.75, 0.42).normalize().extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 1.0, if self.reflex_timer > 0.0 { 1.0 } else { 0.0 }, 0.0],
        };

        // Crisp 2D Jedi Starfighter Tactical HUD (1280x720 virtual space)
        let mut hud = Hud2D::new(1280, 720);
        // Center targeting reticle
        hud.rect_outline(622.0, 342.0, 36.0, 36.0, 2.0, [0.22, 0.96, 1.0, 0.85]);
        hud.rect(638.0, 358.0, 4.0, 4.0, [1.0, 0.86, 0.24, 1.0]);

        // Projected 3D Target Brackets & Predictive Lead Pips over visible enemies!
        for e in &self.enemies {
            let clip = vp * e.pos.extend(1.0);
            if clip.w > 1.0 {
                let nx = clip.x / clip.w;
                let ny = clip.y / clip.w;
                if nx.abs() < 0.95 && ny.abs() < 0.95 {
                    let sx = (nx * 0.5 + 0.5) * 1280.0;
                    let sy = (0.5 - ny * 0.5) * 720.0;
                    let bsz = if e.is_capital { 44.0 } else { 24.0 };
                    let bcol = if e.is_capital {
                        [1.0, 0.62, 0.14, 0.95]
                    } else {
                        [1.0, 0.22, 0.24, 0.92]
                    };
                    hud.rect_outline(sx - bsz * 0.5, sy - bsz * 0.5, bsz, bsz, 2.0, bcol);
                    // Predictive lead pip (+)
                    let t_hit = (e.pos.distance(self.player_pos) / 285.0).min(1.5);
                    let lead = vp * (e.pos + e.vel * t_hit).extend(1.0);
                    if lead.w > 1.0 {
                        let lx = ((lead.x / lead.w) * 0.5 + 0.5) * 1280.0;
                        let ly = (0.5 - (lead.y / lead.w) * 0.5) * 720.0;
                        hud.rect(lx - 5.0, ly - 1.0, 10.0, 2.0, [0.24, 1.0, 0.55, 0.95]);
                        hud.rect(lx - 1.0, ly - 5.0, 2.0, 10.0, [0.24, 1.0, 0.55, 0.95]);
                    }
                }
            }
        }

        // Top-center Mission Banner
        hud.rect(310.0, 14.0, 660.0, 56.0, [0.02, 0.04, 0.08, 0.80]);
        hud.rect_outline(310.0, 14.0, 660.0, 56.0, 2.0, [0.22, 0.86, 1.0, 0.90]);
        hud.text_centered(640.0, 22.0, 2.1, [0.30, 0.94, 1.0, 1.0], self.mission.display_name());
        let st = format!("HOSTILES: {:02}   SCORE: {:05}", self.enemies.len(), self.score);
        hud.text_centered(640.0, 46.0, 2.0, [1.0, 0.88, 0.30, 1.0], &st);

        if self.reflex_timer > 0.0 {
            hud.rect(470.0, 82.0, 340.0, 28.0, [0.06, 0.22, 0.32, 0.85]);
            hud.rect_outline(470.0, 82.0, 340.0, 28.0, 2.0, [0.32, 0.98, 1.0, 1.0]);
            hud.text_centered(640.0, 89.0, 2.0, [0.85, 1.0, 1.0, 1.0], "FORCE REFLEX ACTIVE");
        }

        // Bottom-left Hull / Shield / Force Bars + Force Power Badges
        hud.rect(22.0, 558.0, 332.0, 140.0, [0.02, 0.04, 0.08, 0.84]);
        hud.rect_outline(22.0, 558.0, 332.0, 140.0, 2.0, [0.22, 0.82, 1.0, 0.85]);
        let bars = [
            ("HULL", self.hull, [0.20, 0.92, 0.44, 1.0], 572.0),
            ("SHIELD", self.shield, [0.20, 0.84, 1.0, 1.0], 600.0),
            ("FORCE", self.force, [0.76, 0.38, 1.0, 1.0], 628.0),
        ];
        for (lbl, val, col, y) in bars {
            hud.text(34.0, y, 1.6, [0.88, 0.94, 1.0, 1.0], lbl);
            hud.rect(112.0, y, 224.0, 14.0, [0.10, 0.12, 0.18, 0.95]);
            hud.rect(112.0, y, 224.0 * (val / 100.0).clamp(0.0, 1.0), 14.0, col);
        }
        hud.text(34.0, 662.0, 1.5, [1.0, 0.84, 0.28, 1.0], "[1]REFLEX  [2]SHIELD  [3]WAVE");

        // Bottom-right Controls Bar
        hud.rect(650.0, 662.0, 606.0, 36.0, [0.02, 0.04, 0.08, 0.78]);
        hud.rect_outline(650.0, 662.0, 606.0, 36.0, 1.5, [0.22, 0.62, 0.80, 0.75]);
        hud.text(664.0, 673.0, 1.7, [0.85, 0.92, 0.98, 1.0], "WASD FLY | SPACE LASER | X TORP | Q/E ROLL | ESC EXIT");

        if self.finished {
            hud.rect(360.0, 270.0, 560.0, 150.0, [0.03, 0.05, 0.10, 0.92]);
            hud.rect_outline(360.0, 270.0, 560.0, 150.0, 3.0, [0.24, 0.94, 1.0, 1.0]);
            let msg = if self.won { "SECTOR CLEARED! VICTORY!" } else { "HULL CRITICAL! RETREATING" };
            hud.text_centered(640.0, 300.0, 2.8, [1.0, 0.88, 0.28, 1.0], msg);
            hud.text_centered(640.0, 355.0, 2.0, [0.85, 0.96, 1.0, 1.0], "PRESS ENTER OR ESC TO RETURN TO SHIP");
        }

        (uniforms, mb.verts, hud.verts, (1280, 720))
    }
}

// --- Native `wgpu` Renderer & Unified Phase D Arcade Controller -------------------------------------

enum ActiveArcade {
    Swoop(SwoopRaceState),
    Starfighter(StarfighterState),
}

struct ArcadeGpu {
    format: wgpu::TextureFormat,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    sky_pipe: wgpu::RenderPipeline,
    mesh_pipe: wgpu::RenderPipeline,
    hud_pipe: wgpu::RenderPipeline,
    depth_size: (u32, u32),
    depth_view: wgpu::TextureView,
}

impl ArcadeGpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let shader_3d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_arcade_3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SKY_AND_3D.into()),
        });
        let shader_2d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_arcade_2d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_HUD_2D.into()),
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("phase_d_uniforms"),
            size: std::mem::size_of::<Uniforms3D>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("phase_d_bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let layout_3d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_3d_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let sky_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_sky"),
            layout: Some(&layout_3d),
            vertex: wgpu::VertexState {
                module: &shader_3d,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader_3d,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let mesh_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_mesh"),
            layout: Some(&layout_3d),
            vertex: wgpu::VertexState {
                module: &shader_3d,
                entry_point: Some("vs_3d"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vert3D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 40, shader_location: 3 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader_3d,
                entry_point: Some("fs_3d"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let layout_2d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_2d_layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let hud_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_hud"),
            layout: Some(&layout_2d),
            vertex: wgpu::VertexState {
                module: &shader_2d,
                entry_point: Some("vs_2d"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vert2D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 8, shader_location: 1 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader_2d,
                entry_point: Some("fs_2d"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let depth_view = Self::make_depth(device, size);
        Self {
            format,
            uniform_buf,
            uniform_bg,
            sky_pipe,
            mesh_pipe,
            hud_pipe,
            depth_size: size,
            depth_view,
        }
    }

    fn make_depth(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("phase_d_depth"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn ensure_depth(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.depth_size != size {
            self.depth_size = size;
            self.depth_view = Self::make_depth(device, size);
        }
    }
}

/// Live Phase D 3D Arcade Host (owns active Swoop Race or Jedi Starfighter session + GPU state).
pub struct PhaseDArcadeHost {
    active: Option<ActiveArcade>,
    keys: HashSet<KeyCode>,
    mouse_fire: bool,
    mouse_boost: bool,
    gpu: Option<ArcadeGpu>,
    pending_completion: Option<ArcadeCompletion>,
}

impl Default for PhaseDArcadeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PhaseDArcadeHost {
    pub fn new() -> Self {
        Self {
            active: None,
            keys: HashSet::new(),
            mouse_fire: false,
            mouse_boost: false,
            gpu: None,
            pending_completion: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn launch(&mut self, req: ArcadeLaunch) {
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.pending_completion = None;
        self.active = Some(match req {
            ArcadeLaunch::Swoop { track, build, best_cs } => ActiveArcade::Swoop(
                SwoopRaceState::new_with_best(track, build, (best_cs > 0).then(|| best_cs as f32 / 100.0)),
            ),
            ArcadeLaunch::Starfighter { mission } => ActiveArcade::Starfighter(StarfighterState::new(mission)),
        });
    }

    pub fn take_completion(&mut self) -> Option<ArcadeCompletion> {
        self.pending_completion.take()
    }

    pub fn on_key(&mut self, key: KeyCode, pressed: bool) -> bool {
        if !self.is_active() {
            return false;
        }
        if pressed {
            self.keys.insert(key);
            if key == KeyCode::KeyR && self.is_finished() {
                if let Some(ActiveArcade::Swoop(s)) = self.active.as_mut() {
                    s.reset();
                    return true;
                }
            }
            if key == KeyCode::Escape || (key == KeyCode::Enter && self.is_finished()) {
                self.finish_and_exit();
                return true;
            }
        } else {
            self.keys.remove(&key);
        }
        true
    }

    pub fn on_mouse_button(&mut self, down: bool) -> bool {
        if !self.is_active() {
            return false;
        }
        self.mouse_fire = down;
        true
    }

    pub fn on_mouse_button_kind(&mut self, button: winit::event::MouseButton, down: bool) -> bool {
        if !self.is_active() {
            return false;
        }
        match button {
            winit::event::MouseButton::Left => self.mouse_fire = down,
            winit::event::MouseButton::Right => self.mouse_boost = down,
            _ => {}
        }
        true
    }

    /// Maps native Xbox Series X|S / PlayStation controllers (`PadFrame`) to Swoop NASCAR &
    /// Jedi Starfighter controls so console & PC gamepad play feels effortless!
    pub fn on_pad(&mut self, frame: &crate::gamepad::PadFrame) -> bool {
        use crate::gamepad::button as b;
        if !self.is_active() {
            return false;
        }
        let has = |bit: u32| (frame.buttons & (1u32 << bit)) != 0;
        let set_key = |keys: &mut HashSet<KeyCode>, k: KeyCode, on: bool| {
            if on {
                keys.insert(k);
            } else {
                keys.remove(&k);
            }
        };
        let lx = frame.left.0;
        let ly = frame.left.1;
        let (lt, rt) = frame.triggers;

        match &self.active {
            Some(ActiveArcade::Swoop(_)) => {
                set_key(&mut self.keys, KeyCode::KeyA, lx < -0.25);
                set_key(&mut self.keys, KeyCode::KeyD, lx > 0.25);
                set_key(&mut self.keys, KeyCode::KeyW, rt > 0.20 || ly > 0.25);
                set_key(&mut self.keys, KeyCode::KeyS, ly < -0.35);
                // LT = Repulsor Drift | A = Jump | RB/Y = Shift Gear Up | X/B = Manual Boost!
                set_key(&mut self.keys, KeyCode::ShiftLeft, lt > 0.25);
                set_key(&mut self.keys, KeyCode::Space, has(b::A));
                set_key(&mut self.keys, KeyCode::KeyE, has(b::RIGHT_SHOULDER) || has(b::Y));
                set_key(&mut self.keys, KeyCode::KeyF, has(b::X) || has(b::B));
            }
            Some(ActiveArcade::Starfighter(_)) => {
                set_key(&mut self.keys, KeyCode::KeyA, lx < -0.22);
                set_key(&mut self.keys, KeyCode::KeyD, lx > 0.22);
                set_key(&mut self.keys, KeyCode::KeyW, ly > 0.22);
                set_key(&mut self.keys, KeyCode::KeyS, ly < -0.22);
                set_key(&mut self.keys, KeyCode::KeyQ, has(b::LEFT_SHOULDER));
                set_key(&mut self.keys, KeyCode::KeyE, has(b::RIGHT_SHOULDER));
                set_key(&mut self.keys, KeyCode::Space, rt > 0.20);
                set_key(&mut self.keys, KeyCode::KeyX, lt > 0.25 || has(b::X));
                set_key(&mut self.keys, KeyCode::Digit1, has(b::A));
                set_key(&mut self.keys, KeyCode::Digit2, has(b::B));
                set_key(&mut self.keys, KeyCode::Digit3, has(b::Y));
            }
            None => {}
        }

        if has(b::START) {
            self.finish_and_exit();
        }
        true
    }

    fn is_finished(&self) -> bool {
        match &self.active {
            Some(ActiveArcade::Swoop(s)) => s.finished,
            Some(ActiveArcade::Starfighter(s)) => s.finished,
            None => false,
        }
    }

    fn finish_and_exit(&mut self) {
        if let Some(mode) = self.active.take() {
            self.pending_completion = Some(match mode {
                ActiveArcade::Swoop(s) => ArcadeCompletion::Swoop {
                    track: s.track,
                    place: if s.finished { s.finish_place } else { 4 },
                    best_lap_s: if s.finished { s.best_lap_s } else { 999.0 },
                },
                ActiveArcade::Starfighter(s) => ArcadeCompletion::Starfighter {
                    mission: s.mission,
                    won: s.won,
                    score: s.score,
                },
            });
        }
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
    }

    pub fn step(&mut self, dt: f32) {
        match &mut self.active {
            Some(ActiveArcade::Swoop(s)) => s.step(dt, &self.keys, self.mouse_fire, self.mouse_boost),
            Some(ActiveArcade::Starfighter(s)) => s.step(dt, &self.keys, self.mouse_fire),
            None => {}
        }
    }

    /// Renders the active 3D Swoop NASCAR or Jedi Starfighter scene + 2D HUD straight to `target`.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) {
        let Some(mode) = &self.active else {
            return;
        };
        let aspect = (size.0.max(1) as f32) / (size.1.max(1) as f32);
        let (uniforms, verts_3d, verts_2d, _) = match mode {
            ActiveArcade::Swoop(s) => s.build_scene(aspect),
            ActiveArcade::Starfighter(s) => s.build_scene(aspect),
        };

        if self.gpu.as_ref().is_none_or(|g| g.format != format) {
            self.gpu = Some(ArcadeGpu::new(device, format, size));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.ensure_depth(device, size);
        queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        let vb3d = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("phase_d_vb3d"),
            contents: bytemuck::cast_slice(&verts_3d),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let vb2d = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("phase_d_vb2d"),
            contents: bytemuck::cast_slice(&verts_2d),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("phase_d_arcade_enc"),
        });

        // Pass 1: Atmospheric Skybox / Starfield Nebula
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("phase_d_sky_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&gpu.sky_pipe);
            rp.set_bind_group(0, &gpu.uniform_bg, &[]);
            rp.draw(0..3, 0..1);
        }

        // Pass 2: Depth-Buffered 3D World Meshes
        if !verts_3d.is_empty() {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("phase_d_3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&gpu.mesh_pipe);
            rp.set_bind_group(0, &gpu.uniform_bg, &[]);
            rp.set_vertex_buffer(0, vb3d.slice(..));
            rp.draw(0..verts_3d.len() as u32, 0..1);
        }

        // Pass 3: Crisp 2D Cockpit / Speedometer HUD Overlay
        if !verts_2d.is_empty() {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("phase_d_hud_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&gpu.hud_pipe);
            rp.set_vertex_buffer(0, vb2d.slice(..));
            rp.draw(0..verts_2d.len() as u32, 0..1);
        }

        queue.submit(std::iter::once(enc.finish()));
    }
}

/// Renders one standalone headless RX 7900 XTX PNG screenshot of either Phase D 3D arcade mode
/// (e.g. `redemption --swoop-race narshaddaa --screenshot out.png` or `--starfighter unknown --screenshot out.png`)!
pub fn render_standalone_screenshot(
    req: ArcadeLaunch,
    size: (u32, u32),
    out_path: &std::path::Path,
) -> Result<(), String> {
    let instance = crate::gpu::preferred_wgpu_instance();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .map_err(|e| format!("wgpu adapter unavailable: {e}"))?;
    let adapter_name = adapter.get_info().name;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("wgpu device unavailable: {e}"))?;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("phase_d_shot"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut host = PhaseDArcadeHost::new();
    host.launch(req);
    // Simulate 1.4 seconds of live action (boost/lasers active!) so the beauty frame pops!
    host.keys.insert(KeyCode::Space);
    if matches!(req, ArcadeLaunch::Starfighter { .. }) {
        host.keys.insert(KeyCode::Digit1);
    }
    for _ in 0..42 {
        host.step(1.0 / 30.0);
    }
    host.draw(&device, &queue, &view, format, size);

    // Readback RGBA pixels -> PNG
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let bpr = (size.0 * 4).div_ceil(align) * align;
    let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("phase_d_readback"),
        size: (bpr * size.1) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bpr),
                rows_per_image: Some(size.1),
            },
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(enc.finish()));
    let slice = read_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::Wait);
    rx.recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("map_async failed: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut pixels = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for row in 0..size.1 as usize {
        let off = row * bpr as usize;
        pixels.extend_from_slice(&mapped[off..off + (size.0 as usize * 4)]);
    }
    drop(mapped);
    read_buf.unmap();

    let f = std::fs::File::create(out_path).map_err(|e| format!("{}: {e}", out_path.display()))?;
    let mut enc_png = png::Encoder::new(std::io::BufWriter::new(f), size.0, size.1);
    enc_png.set_color(png::ColorType::Rgba);
    enc_png.set_depth(png::BitDepth::Eight);
    let mut writer = enc_png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())?;
    println!(
        "wrote {} ({}x{}) on {}",
        out_path.display(),
        size.0,
        size.1,
        adapter_name
    );
    Ok(())
}

/// Runs a live interactive 60 FPS window for standalone `--swoop-race` or `--starfighter` CLI mode!
pub fn run_standalone_window(req: ArcadeLaunch, size: (u32, u32)) -> Result<(), String> {
    use std::sync::Arc;
    use std::time::Instant;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, MouseButton, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::PhysicalKey;
    use winit::window::{Window, WindowAttributes, WindowId};

    struct App {
        req: ArcadeLaunch,
        size: (u32, u32),
        window: Option<Arc<Window>>,
        surface: Option<wgpu::Surface<'static>>,
        device: Option<wgpu::Device>,
        queue: Option<wgpu::Queue>,
        config: Option<wgpu::SurfaceConfiguration>,
        host: PhaseDArcadeHost,
        last: Instant,
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let title = match self.req {
                ArcadeLaunch::Swoop { track, .. } => format!("Project Redemption — {}", track.display_name()),
                ArcadeLaunch::Starfighter { mission } => format!("Project Redemption — {}", mission.display_name()),
            };
            let attrs = WindowAttributes::default()
                .with_title(title)
                .with_inner_size(winit::dpi::LogicalSize::new(self.size.0, self.size.1));
            let win = Arc::new(event_loop.create_window(attrs).expect("create arcade window"));
            let inst = crate::gpu::preferred_wgpu_instance();
            let surf = inst.create_surface(win.clone()).expect("create surface");
            let adapter = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surf),
                force_fallback_adapter: false,
            }))
            .expect("wgpu adapter");
            let (dev, q) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("wgpu device");
            let caps = surf.get_capabilities(&adapter);
            let fmt = caps
                .formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or(caps.formats[0]);
            let phys = win.inner_size();
            let cfg = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: fmt,
                width: phys.width.max(1),
                height: phys.height.max(1),
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            };
            surf.configure(&dev, &cfg);
            self.window = Some(win);
            self.surface = Some(surf);
            self.device = Some(dev);
            self.queue = Some(q);
            self.config = Some(cfg);
            self.host.launch(self.req);
            self.last = Instant::now();
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CloseRequested => event_loop.exit(),
                WindowEvent::Resized(ns) => {
                    if let (Some(dev), Some(surf), Some(cfg)) = (&self.device, &self.surface, &mut self.config)
                        && ns.width > 0
                        && ns.height > 0
                    {
                        cfg.width = ns.width;
                        cfg.height = ns.height;
                        surf.configure(dev, cfg);
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        self.host.on_key(code, event.state == ElementState::Pressed);
                        if !self.host.is_active() {
                            event_loop.exit();
                        }
                    }
                }
                WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                    self.host.on_mouse_button(state == ElementState::Pressed);
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let dt = (now - self.last).as_secs_f32().min(0.05);
                    self.last = now;
                    self.host.step(dt);
                    if let (Some(surf), Some(dev), Some(q), Some(cfg)) =
                        (&self.surface, &self.device, &self.queue, &self.config)
                    {
                        if let Ok(frame) = surf.get_current_texture() {
                            let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                            self.host.draw(dev, q, &view, cfg.format, (cfg.width, cfg.height));
                            frame.present();
                        }
                    }
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                _ => {}
            }
        }
    }

    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        req,
        size,
        window: None,
        surface: None,
        device: None,
        queue: None,
        config: None,
        host: PhaseDArcadeHost::new(),
        last: Instant::now(),
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swoop_podracer_drag_strip_turn_jump_drift_and_gears() {
        let build = SwoopBuild {
            chassis: 2,
            engine: 3,
            thruster: 2,
            gyro: 2,
            vanes: 3,
            paint: 1,
        };
        let mut race = SwoopRaceState::new(SwoopTrack::TelosOrbital, build);
        let start_u = race.player_progress();
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        keys.insert(KeyCode::KeyF); // Manual plasma boost
        for step_i in 0..75 {
            // Shift cleanly into higher gears every 18 ticks!
            if step_i % 18 == 10 {
                keys.insert(KeyCode::KeyE);
            } else {
                keys.remove(&KeyCode::KeyE);
            }
            if step_i == 22 {
                keys.insert(KeyCode::Space); // Repulsor Jump!
            } else {
                keys.remove(&KeyCode::Space);
            }
            race.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(race.player_progress() > start_u + 0.03, "swoop must accelerate smoothly down Citadel tunnel");
        assert!(race.player_gear() >= 2, "shifting must climb gears (got G{})", race.player_gear());
        assert!(race.player_speed_kmh() > 210.0, "upgraded boosted swoop must pull cleanly past 210 km/h after 2.5s");
        assert!(race.player_heat() > 15.0, "manual boost must raise core heat");

        // Test Repulsor Drift into the sweeping banked turn!
        race.racers[0].u = 0.52;
        race.racers[0].height = 0.0;
        let mut dkeys = HashSet::new();
        dkeys.insert(KeyCode::KeyW);
        dkeys.insert(KeyCode::KeyD);
        dkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..20 {
            race.step(1.0 / 30.0, &dkeys, false, false);
        }
        assert!(race.player_drifting(), "holding Shift + Steer must drift through the banked turn");

        let (_, v3, v2, _) = race.build_scene(16.0 / 9.0);
        assert!(v3.len() > 2500, "drag strip + banked turn + jump ramps + bikes must emit rich 3D geometry");
        assert!(v2.len() > 100, "tachometer & stopwatch HUD must emit 2D vertices");
    }

    #[test]
    fn swoop_lap_pacing_is_35_to_46_seconds_not_13_seconds() {
        // Stock bike clean-shifted cruise -> ~40..47 s realistic lap!
        let mut stock = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        stock.boost_pads.clear();
        stock.obstacles.clear();
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        let dt = 1.0 / 60.0;
        for _ in 0..3600 {
            if stock.finished {
                break;
            }
            if stock.player_gear() < 5 && stock.racers[0].rpm >= 0.85 {
                keys.insert(KeyCode::KeyE);
            } else {
                keys.remove(&KeyCode::KeyE);
            }
            if stock.racers[0].lane < -0.5 {
                keys.insert(KeyCode::KeyD);
            } else {
                keys.remove(&KeyCode::KeyD);
            }
            stock.step(dt, &keys, false, false);
        }
        assert!(stock.finished, "stock swoop run must finish 1 lap within 60s");
        assert!(
            (37.5..=47.0).contains(&stock.elapsed),
            "stock Telos swoop lap must feel authentic (~39-46s, not 13s!), got {:.2}s",
            stock.elapsed
        );

        // Upgraded champion bike (Tier 3 engine/thruster + clean shifts + boost) -> beats 38.0s record!
        let mut pro = SwoopRaceState::new(
            SwoopTrack::TelosOrbital,
            SwoopBuild { chassis: 2, engine: 3, thruster: 3, gyro: 3, vanes: 2, paint: 2 },
        );
        pro.boost_pads.clear();
        pro.obstacles.clear();
        let mut pkeys = HashSet::new();
        pkeys.insert(KeyCode::KeyW);
        for _ in 0..3600 {
            if pro.finished {
                break;
            }
            if pro.player_gear() < 5 && pro.racers[0].rpm >= 0.84 {
                pkeys.insert(KeyCode::KeyE);
            } else {
                pkeys.remove(&KeyCode::KeyE);
            }
            if pro.racers[0].lane < -0.5 {
                pkeys.insert(KeyCode::KeyD);
            } else {
                pkeys.remove(&KeyCode::KeyD);
            }
            if pro.player_gear() >= 3 && pro.player_heat() < 75.0 {
                pkeys.insert(KeyCode::KeyF);
            } else {
                pkeys.remove(&KeyCode::KeyF);
            }
            pro.step(dt, &pkeys, false, false);
        }
        assert!(pro.finished, "upgraded swoop run must finish 1 lap");
        assert!(
            pro.elapsed < SwoopTrack::TelosOrbital.racer_times_s()[0],
            "upgraded boosted Telos run ({:.2}s) must be able to beat Syla'na's 38.00s record!",
            pro.elapsed
        );
        assert!(
            pro.elapsed >= 26.0,
            "upgraded Telos run must still be realistic (>=26s), got {:.2}s",
            pro.elapsed
        );
    }

    #[test]
    fn jedi_starfighter_force_powers_and_combat_loop() {
        let mut sf = StarfighterState::new(StarfighterMission::UnknownRegionsVanguard);
        assert!(sf.trigger_force_reflex());
        assert!(sf.reflex_timer > 4.0);
        assert!(sf.trigger_force_shield());
        assert!(sf.shield_boost_timer > 3.0);

        let mut keys = HashSet::new();
        keys.insert(KeyCode::Space);
        keys.insert(KeyCode::KeyX);
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false);
        }
        assert!(!sf.bolts.is_empty(), "twin lasers and proton torpedo must fire");

        let (_, v3, v2, _) = sf.build_scene(16.0 / 9.0);
        assert!(v3.len() > 1000, "starfighter + enemies + capital dreadnought must emit 3D geometry");
        assert!(v2.len() > 100, "cockpit tactical HUD must emit 2D vertices");
    }

    #[test]
    fn swoop_host_launches_and_early_esc_forfeit_never_sets_record() {
        let mut host = PhaseDArcadeHost::new();
        assert!(!host.is_active());
        host.launch(ArcadeLaunch::Swoop {
            track: SwoopTrack::TelosOrbital,
            build: SwoopBuild::default(),
            best_cs: 0,
        });
        assert!(host.is_active(), "host must activate immediately upon Hit the Track");
        // Verify keyboard + LMB shift + RMB boost all drive the host without RedeemedPlaytest.
        assert!(host.on_key(KeyCode::KeyW, true));
        assert!(host.on_mouse_button_kind(winit::event::MouseButton::Left, true));
        assert!(host.on_mouse_button_kind(winit::event::MouseButton::Right, true));
        for _ in 0..10 {
            host.step(1.0 / 30.0);
        }
        // Pressing Escape early must cleanly exit without softlocking AND must NOT claim a sub-38s record!
        assert!(host.on_key(KeyCode::Escape, true));
        assert!(!host.is_active(), "Escape must exit active swoop race");
        let done = host.take_completion().expect("Escape must yield a completion payload");
        match done {
            ArcadeCompletion::Swoop { place, best_lap_s, .. } => {
                assert_eq!(place, 4, "forfeited lap must never register a podium finish");
                assert!(best_lap_s >= 900.0, "forfeited lap must never register a fake world record (got {best_lap_s})");
            }
            other => panic!("expected Swoop completion, got {other:?}"),
        }
    }
}
