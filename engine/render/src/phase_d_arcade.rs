//! Project Redemption — Expansion Phase D Native 60 FPS `wgpu` 3D Arcade Subsystems:
//!
//! 1. **#9 Hardcore Podracer-Style Swoop Repulsor Racing (`SwoopRaceState`)**:
//!    - Loads the **REAL retail KOTOR II swoop track rooms** (`211tel`, `371nar`, `510ond`) with
//!      their authentic full-resolution `.tpc` diffuse textures, baked `_lm*` lightmaps, alpha
//!      glass floors/viewports, skybox domes (`211teld`), and `mgf_acpad` accelerator pads —
//!      subdivided and seamlessly curved/banked into a high-speed 1-lap Drag Strip + 26-deg
//!      Banked Orbital Hairpin Turn + Return S-Chicane circuit!
//!    - Renders **FULL-REAL textured KOTOR II swoop bikes with pilot** (`v_supertrike01`,
//!      `v_supertrike02`, `v_supertrike03`, `v_superbike`, `plc_swpbike1`, `plc_swpbike2`) in a
//!      strictly right-handed (`det == +1`) coordinate frame so drifting turns & leans INTO the
//!      corner with blazing triple afterburner plasma plumes, drift sparks, and speed-lines!
//!    - Drives authentic LucasArts KOTOR II `sounds.bif` swoop audio (`mgs_engine_01l..05l`,
//!      `mgs_thrustloop01`, `mgs_godsthrst`, `mgs_hottrst`, `mgs_accelpad`, `mgs_shift_01..05`,
//!      `mgs_hover_07l`, `mgs_wind`, `mgs_bike_dmg`, `cs_swoopcheer`, `mgs_winmatch`).
//! 2. **#12 Native 3D Jedi Starfighter-Style Space Combat (`StarfighterState`)**:
//!    - Free-flight 6-DOF arcade starfighter dogfighting over procedural starfields & nebulae
//!    - Twin emerald laser cannons, lock-on proton torpedoes, projected 3D target brackets, and
//!      Force Reflex / Force Shield / Force Shockwave powers.
//!
//! Zero retail assets are copied into the repository; all KOTOR II models, textures, lightmaps,
//! and sounds are loaded strictly read-only at runtime from the user's retail installation.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::OnceLock;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3, Vec4};
use tsl_sim::phase_d::{ArcadeLaunch, StarfighterMission, SwoopBuild, SwoopTrack};
use wgpu::util::DeviceExt;
use winit::keyboard::KeyCode;

// --- Audio Channel IDs (`Call::Loop2d`) -------------------------------------------------------------

const SWP_CH_ENGINE: u32 = 0x5000_0001;
const SWP_CH_BOOST: u32 = 0x5000_0002;
const SWP_CH_DRIFT: u32 = 0x5000_0003;
const SWP_CH_WIND: u32 = 0x5000_0004;
const SWP_SFX_GROUP: u8 = 12;

fn swoop_track_music(track: SwoopTrack) -> &'static str {
    match track {
        SwoopTrack::TelosOrbital => "mus_bat_200",
        SwoopTrack::NarShaddaaGrandPrix => "mus_bat_300",
        SwoopTrack::OnderonColiseum => "mus_bat_500",
        SwoopTrack::DantooineTriOval => "mus_bat_600",
    }
}

fn start_swoop_music(track: SwoopTrack) {
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(false),
    ));
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(Some(
        swoop_track_music(track).to_string(),
    )));
}

fn stop_swoop_music() {
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(None));
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(true),
    ));
}

fn stop_all_swoop_loops() {
    for ch in [SWP_CH_ENGINE, SWP_CH_BOOST, SWP_CH_DRIFT, SWP_CH_WIND] {
        crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
            channel: ch,
            sound: None,
            group: SWP_SFX_GROUP,
            volume: 0,
            pitch_scale: 1.0,
        });
    }
}

fn play_swoop_oneshot(name: &str, volume: u8) {
    crate::sound_calls::push(crate::sound_calls::Call::OneShot2d {
        sound: name.to_string(),
        group: SWP_SFX_GROUP,
        volume,
    });
}

fn set_swoop_loop(channel: u32, sound: Option<&str>, volume: u8, pitch_scale: f32) {
    crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
        channel,
        sound: sound.map(str::to_string),
        group: SWP_SFX_GROUP,
        volume,
        pitch_scale,
    });
}

// --- Clean-Room Runtime Loader for Real KOTOR II Tracks, Bikes, Pads & Textures ---------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BlendKind {
    Opaque,
    PunchThrough,
    Alpha,
    Additive,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MatKey {
    diffuse: String,
    lightmap: String,
    blend: BlendKind,
}

#[derive(Clone)]
struct RawTexMip {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[derive(Clone)]
struct RawTex {
    mips: Vec<RawTexMip>,
}

#[derive(Clone, Copy)]
struct TexTriVert {
    pos: Vec3,
    norm: Vec3,
    uv0: [f32; 2],
    uv1: [f32; 2],
    tint: [f32; 4],
}

#[derive(Clone)]
struct BakedModelBatch {
    mat: MatKey,
    verts: Vec<TexTriVert>,
}

#[derive(Clone, Default)]
struct BakedTexturedModel {
    batches: Vec<BakedModelBatch>,
    /// Exhaust nozzle positions in Bike Local Space (`-Z` forward, `+X` right, `+Y` up):
    /// `(pos, radius_scale)`.
    nozzles: Vec<(Vec3, f32)>,
}

#[derive(Clone, Default)]
struct TrackAssetBundle {
    /// Warped static real KOTOR II track geometry batches (ready for 1-time GPU upload!).
    track_batches: Vec<BakedModelBatch>,
    /// Optional distant skybox dome meshes (`211teld`: stars, Telos IV planet, orbital shuttles).
    sky_batches: Vec<BakedModelBatch>,
    /// Decoded retail `.tpc`/`.tga` diffuse & lightmap mip chains keyed by lowercase resref.
    textures: HashMap<String, RawTex>,
    /// Real KOTOR II `mgf_acpad` accelerator boost pad model (scaled & oriented in bike-local frame).
    acpad: BakedTexturedModel,
    /// Full-real KOTOR II swoop bikes with built-in rider (`-Z` forward, `+X` right, `+Y` up):
    /// `[0]=v_supertrike01, [1]=v_supertrike02, [2]=v_superbike, [3]=v_supertrike03, [4]=plc_swpbike1, [5]=plc_swpbike2`.
    bikes: Vec<BakedTexturedModel>,
    /// Playable lane half-width matched to the real tunnel inner walls.
    lane_half_w: f32,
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

fn decode_texture_into_cache(
    res: &mut crate::resources::Resources,
    cache: &mut HashMap<String, RawTex>,
    name: &str,
) -> Option<(tsl_formats::txi::Blending, bool)> {
    let key = name.trim().to_ascii_lowercase();
    if key.is_empty() || key == "null" {
        return None;
    }
    let lt = res.texture(&key)?;
    let blending = lt.txi.blending();
    let has_alpha = lt.has_alpha && lt.txi.get("envmaptexture").is_none();
    if !cache.contains_key(&key) {
        let mut mips = Vec::new();
        let levels = lt.texture.levels().max(1);
        let mut w = lt.texture.width;
        let mut h = lt.texture.height;
        for level in 0..levels {
            if let Ok(rgba) = lt.texture.rgba(0, level) {
                if rgba.len() == (w as usize) * (h as usize) * 4 {
                    mips.push(RawTexMip { width: w, height: h, rgba });
                }
            }
            if w == 1 && h == 1 {
                break;
            }
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        if !mips.is_empty() {
            cache.insert(key, RawTex { mips });
        }
    }
    Some((blending, has_alpha))
}

fn compute_mdl_node_world(mdl: &tsl_formats::mdl::Model) -> Vec<Mat4> {
    let n_nodes = mdl.nodes.len();
    let mut world = vec![Mat4::IDENTITY; n_nodes];
    let mut computed = vec![false; n_nodes];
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
    world
}

fn node_alpha(node: &tsl_formats::mdl::Node) -> f32 {
    node.controller(132)
        .and_then(|c| c.values.first().copied())
        .unwrap_or(1.0)
}

fn node_self_illum(node: &tsl_formats::mdl::Node) -> [f32; 3] {
    node.controller(100)
        .filter(|c| c.values.len() >= 3)
        .map(|c| [c.values[0], c.values[1], c.values[2]])
        .unwrap_or([0.0; 3])
}

fn classify_blend(
    node: &tsl_formats::mdl::Node,
    mesh: &tsl_formats::mdl::Mesh,
    tex_info: Option<(tsl_formats::txi::Blending, bool)>,
    diffuse_name: &str,
) -> BlendKind {
    let dl = diffuse_name.to_ascii_lowercase();
    let txi_blend = tex_info.map(|t| t.0);
    let tex_has_alpha = tex_info.is_some_and(|t| t.1);
    if matches!(txi_blend, Some(tsl_formats::txi::Blending::Additive))
        || dl.contains("lmg_jet")
        || dl.contains("acpad_lt")
        || dl.contains("flare")
        || dl.contains("fx_")
    {
        return BlendKind::Additive;
    }
    if matches!(txi_blend, Some(tsl_formats::txi::Blending::PunchThrough)) || dl.contains("_gr0") {
        return BlendKind::PunchThrough;
    }
    if mesh.transparency_hint != 0
        || node_alpha(node) < 0.96
        || (tex_has_alpha && matches!(txi_blend, Some(tsl_formats::txi::Blending::Normal)))
        || dl.contains("_wn0")
        || dl.contains("_gl")
        || dl.contains("glass")
        || dl.contains("windshield")
    {
        return BlendKind::Alpha;
    }
    BlendKind::Opaque
}

/// Converts a KOTOR II vehicle/prop point `(kx, ky, kz)` (Z-up, `-Y` forward, `-X` right) into our
/// true right-handed Bike Local frame (`+X` right, `+Y` up, `-Z` forward; `det == +1`).
#[inline]
fn kotor_to_bike_local(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.z, v.y)
}

fn bake_textured_bike_or_prop(
    res: &mut crate::resources::Resources,
    tex_cache: &mut HashMap<String, RawTex>,
    model_name: &str,
    target_len: f32,
    is_acpad: bool,
) -> BakedTexturedModel {
    let Some(mdl) = res.model(model_name) else {
        return BakedTexturedModel::default();
    };
    let world = compute_mdl_node_world(&mdl);
    let mut groups: HashMap<MatKey, Vec<TexTriVert>> = HashMap::new();
    let mut bmin = Vec3::splat(f32::MAX);
    let mut bmax = Vec3::splat(f32::MIN);
    let mut solid_bmin = Vec3::splat(f32::MAX);
    let mut solid_bmax = Vec3::splat(f32::MIN);
    let mut raw_nozzles: Vec<(Vec3, f32)> = Vec::new();

    for (ni, node) in mdl.nodes.iter().enumerate() {
        let lower_name = node.name.to_ascii_lowercase();
        let xf = world[ni];
        // Capture real rear engine nozzle anchors directly from `v_supertrike*` / `v_superbike`!
        if !is_acpad {
            if lower_name == "g_rear_eng" {
                let p = kotor_to_bike_local(xf.transform_point3(Vec3::ZERO));
                // Seat right inside the big central round turbine nozzle exit!
                raw_nozzles.push((p + Vec3::new(0.0, 0.04, 0.26), 1.48));
            } else if lower_name == "g_l_eng" || lower_name == "g_r_eng" {
                let p = kotor_to_bike_local(xf.transform_point3(Vec3::ZERO));
                // Twin rear nacelle plasma exhaust slits along the aft booms
                raw_nozzles.push((p + Vec3::new(0.0, 0.02, 1.72), 0.80));
            }
        }

        let Some(mesh) = node.mesh() else { continue };
        if !mesh.render || mesh.shadow || mesh.background_geometry {
            continue;
        }
        let lower_tex = mesh.textures[0].trim().to_ascii_lowercase();
        // Strip collision proxies, particle emitters, shield spheres, and static thruster planes
        // (we render dynamic pulsing `LMG_jet01`/`LMG_jet02` plasma jets anchored to the real nozzles!).
        if lower_name.contains("hitbullet")
            || lower_name.contains("hitbump")
            || lower_name.contains("k2_shield")
            || lower_name.contains("rockchnk")
            || lower_name.contains("rockdust")
            || lower_name.contains("emitter")
            || lower_name.contains("chunkyemit")
            || lower_name.contains("dustexplode")
            || lower_name.contains("explode")
            || lower_name.contains("spark")
            || lower_name.contains("wake")
            || lower_name.contains("shadow")
            || lower_name.contains("_pwk")
            || lower_name.contains("_wg")
            || lower_name.contains("flare")
            || lower_name.contains("lookathook")
            || (!is_acpad && (lower_name.contains("thrust") || lower_tex.contains("lmg_jet")))
        {
            continue;
        }
        if lower_tex.is_empty() || lower_tex == "null" {
            continue;
        }
        let tex_info = decode_texture_into_cache(res, tex_cache, &lower_tex);
        let mut blend = classify_blend(node, mesh, tex_info, &lower_tex);
        if is_acpad && (lower_name.contains("acpad_lt") || lower_tex.contains("acpad_lt")) {
            blend = BlendKind::Additive;
        }
        let mat = MatKey {
            diffuse: lower_tex,
            lightmap: String::new(),
            blend,
        };

        let verts = if !mesh.vertex_data.positions.is_empty() {
            &mesh.vertex_data.positions
        } else {
            &mesh.vertices
        };
        let norms = &mesh.vertex_data.normals;
        let uvs = &mesh.vertex_data.uvs[0];
        let tint_mode = match blend {
            BlendKind::Additive => 2.0,
            BlendKind::PunchThrough => 3.0,
            _ => 1.0,
        };
        let alpha_tint = if blend == BlendKind::Alpha {
            node_alpha(node).clamp(0.32, 0.85)
        } else {
            1.0
        };
        let tint = [alpha_tint, alpha_tint, alpha_tint, tint_mode];
        let is_solid = blend == BlendKind::Opaque;
        let entry = groups.entry(mat).or_default();

        for face in &mesh.faces {
            let [i0, i1, i2] = [
                face.vertices[0] as usize,
                face.vertices[1] as usize,
                face.vertices[2] as usize,
            ];
            if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                continue;
            }
            let p0 = kotor_to_bike_local(xf.transform_point3(Vec3::from_array(verts[i0])));
            let p1 = kotor_to_bike_local(xf.transform_point3(Vec3::from_array(verts[i1])));
            let p2 = kotor_to_bike_local(xf.transform_point3(Vec3::from_array(verts[i2])));
            let face_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            let get_n = |vi: usize| -> Vec3 {
                if let Some(&vn) = norms.get(vi) {
                    let n = kotor_to_bike_local(xf.transform_vector3(Vec3::from_array(vn))).normalize_or_zero();
                    if n.length_squared() > 0.1 {
                        return n;
                    }
                }
                if face_n.length_squared() > 0.1 { face_n } else { Vec3::Y }
            };
            let uv_of = |vi: usize| uvs.get(vi).copied().unwrap_or([0.0, 0.0]);
            for &(p, vi) in &[(p0, i0), (p1, i1), (p2, i2)] {
                bmin = bmin.min(p);
                bmax = bmax.max(p);
                if is_solid {
                    solid_bmin = solid_bmin.min(p);
                    solid_bmax = solid_bmax.max(p);
                }
                entry.push(TexTriVert {
                    pos: p,
                    norm: get_n(vi),
                    uv0: uv_of(vi),
                    uv1: [0.0, 0.0],
                    tint,
                });
            }
        }
    }

    if groups.is_empty() {
        return BakedTexturedModel::default();
    }
    let use_min = if solid_bmin.x < 1e20 { solid_bmin } else { bmin };
    let use_max = if solid_bmax.x > -1e20 { solid_bmax } else { bmax };
    let center = Vec3::new(
        (use_min.x + use_max.x) * 0.5,
        use_min.y, // Seat bottom cleanly at y = 0!
        (use_min.z + use_max.z) * 0.5,
    );
    let len_z = (use_max.z - use_min.z).max(0.5);
    let scale = target_len / len_z;

    let mut batches: Vec<BakedModelBatch> = groups
        .into_iter()
        .map(|(mat, mut verts)| {
            for v in &mut verts {
                v.pos = (v.pos - center) * scale;
            }
            BakedModelBatch { mat, verts }
        })
        .collect();
    // Deterministic draw order: Opaque -> PunchThrough -> Alpha -> Additive
    batches.sort_by_key(|b| match b.mat.blend {
        BlendKind::Opaque => 0u8,
        BlendKind::PunchThrough => 1,
        BlendKind::Alpha => 2,
        BlendKind::Additive => 3,
    });

    // Transform captured engine nozzles into the same centered/scaled bike space (dedup close points)
    let mut nozzles = Vec::new();
    for (np, rad) in raw_nozzles {
        let p = (np - center) * scale;
        if !nozzles.iter().any(|(ep, _): &(Vec3, f32)| ep.distance(p) < 0.35) {
            nozzles.push((p, rad));
        }
    }
    if nozzles.is_empty() && !is_acpad {
        let rear_z = (use_max.z - center.z) * scale;
        let mid_y = ((use_max.y - use_min.y) * 0.42) * scale;
        nozzles.push((Vec3::new(0.0, mid_y, rear_z - 0.12), 1.0));
    }

    BakedTexturedModel { batches, nozzles }
}

/// Parametric 1-lap Hardcore Podracer Swoop Circuit (`CIRCUIT_LENGTH_M = 5000 m`):
/// - `u in [0.00, 0.42]`: Straight vanilla high-speed Drag Strip (`+Z`)
/// - `u in [0.42, 0.74]`: Monumental 180-deg Banked Right-Hand Orbital Turn (`R = 460 m`, up to 26 deg!)
/// - `u in [0.74, 1.02]`: Sweeping Return S-Chicane & Final Finish Chute (`-Z`)
///
/// Strictly Right-Handed: `up = right.cross(fwd)`, so `(right, up, -fwd)` ALWAYS has `det == +1`!
fn sample_circuit_pos(track: SwoopTrack, u_raw: f32) -> Vec3 {
    let u = u_raw.clamp(-0.04, 1.06);
    let turn_r = match track {
        SwoopTrack::TelosOrbital => 460.0f32,
        SwoopTrack::DantooineTriOval => 480.0f32,
        SwoopTrack::OnderonColiseum => 450.0f32,
        SwoopTrack::NarShaddaaGrandPrix => 440.0f32,
    };
    let drag_len = 2100.0f32;
    let chicane_amp = match track {
        SwoopTrack::TelosOrbital => 32.0f32,
        SwoopTrack::DantooineTriOval => 36.0f32,
        SwoopTrack::OnderonColiseum => 40.0f32,
        SwoopTrack::NarShaddaaGrandPrix => 44.0f32,
    };
    if u <= 0.42 {
        let s = u / 0.42;
        let z = s * drag_len;
        let y = 3.5 * (s.clamp(0.0, 1.0) * PI).sin();
        Vec3::new(0.0, y, z)
    } else if u <= 0.74 {
        let s = (u - 0.42) / 0.32;
        // Curves toward `-X` (`+flat_right` when facing `+Z`), i.e. a TRUE RIGHT-HAND 180-deg turn!
        let ang = s * PI;
        let x = -turn_r * (1.0 - ang.cos());
        let z = drag_len + turn_r * ang.sin();
        let y = 30.0 * ang.sin().powf(1.2);
        Vec3::new(x, y, z)
    } else {
        let s = (u - 0.74) / 0.26;
        let z = drag_len - s * 1450.0;
        let s_clamped = s.clamp(0.0, 1.0);
        let x = -2.0 * turn_r + chicane_amp * (s_clamped * TAU).sin() * (s_clamped * PI).sin();
        let y = 8.0 * (s_clamped * PI).sin();
        Vec3::new(x, y, z)
    }
}

/// Returns `(center_pos, fwd, right, up, bank_rad, curv_right)` at circuit progress `u_raw`.
/// `curv_right > 0` means the track is turning RIGHT (outer wall is LEFT `-right`, banked UP!).
fn eval_circuit_frame(track: SwoopTrack, u_raw: f32) -> (Vec3, Vec3, Vec3, Vec3, f32, f32) {
    let du = 0.0022f32;
    let p_prev = sample_circuit_pos(track, u_raw - du);
    let p0 = sample_circuit_pos(track, u_raw);
    let p_next = sample_circuit_pos(track, u_raw + du);
    let fwd_prev = (p0 - p_prev).normalize_or_zero();
    let fwd_next = (p_next - p0).normalize_or_zero();
    let fwd = (p_next - p_prev).normalize_or_zero();
    let fwd = if fwd.length_squared() < 1e-5 { Vec3::Z } else { fwd };

    // Right-hand cross product: facing `+Z` with `+Y` up -> `fwd.cross(Vec3::Y) = (-1, 0, 0) = RIGHT`!
    let flat_right = fwd.cross(Vec3::Y).normalize_or_zero();
    let flat_right = if flat_right.length_squared() < 1e-5 { -Vec3::X } else { flat_right };

    // Signed horizontal curvature directly from tangent turning rate (+ = turning RIGHT, - = turning LEFT)!
    let raw_turn = (fwd_next - fwd_prev).dot(flat_right);
    let curv = (raw_turn * 46.0).clamp(-1.0, 1.0);

    // Smooth progressive banking: outer side tilts UP, inner apex tilts DOWN!
    let bank = if (0.39..=0.77).contains(&u_raw) {
        let s = ((u_raw - 0.39) / 0.38).clamp(0.0, 1.0);
        0.44 * (s * PI).sin().powf(0.85) // Up to 25.2 deg true NASCAR/Podracer banking!
    } else {
        (curv * 0.24).clamp(-0.22, 0.22)
    };

    // For a RIGHT turn (`bank > 0`): `+right` (inner apex) dips `-Y`, `-right` (outer left wall) rises `+Y`!
    let right = (flat_right * bank.cos() - Vec3::Y * bank.sin()).normalize();
    let up = right.cross(fwd).normalize();
    (p0, fwd, right, up, bank, curv)
}

#[inline]
fn lerp_tex_vert(a: TexTriVert, b: TexTriVert) -> TexTriVert {
    TexTriVert {
        pos: (a.pos + b.pos) * 0.5,
        norm: (a.norm + b.norm).normalize_or_zero(),
        uv0: [(a.uv0[0] + b.uv0[0]) * 0.5, (a.uv0[1] + b.uv0[1]) * 0.5],
        uv1: [(a.uv1[0] + b.uv1[0]) * 0.5, (a.uv1[1] + b.uv1[1]) * 0.5],
        tint: a.tint,
    }
}

/// Recursively subdivides any triangle whose KOTOR longitudinal Y span exceeds `max_dy` so long
/// straight tunnel walls, glass floors, light tubes, and windows curve with zero chord artifacts!
fn subdivide_long_tri(v0: TexTriVert, v1: TexTriVert, v2: TexTriVert, max_dy: f32, depth: u8, out: &mut Vec<TexTriVert>) {
    let dy01 = (v0.pos.y - v1.pos.y).abs();
    let dy12 = (v1.pos.y - v2.pos.y).abs();
    let dy20 = (v2.pos.y - v0.pos.y).abs();
    let max_span = dy01.max(dy12).max(dy20);
    if max_span <= max_dy || depth >= 7 {
        out.push(v0);
        out.push(v1);
        out.push(v2);
        return;
    }
    if dy01 >= dy12 && dy01 >= dy20 {
        let m = lerp_tex_vert(v0, v1);
        subdivide_long_tri(v0, m, v2, max_dy, depth + 1, out);
        subdivide_long_tri(m, v1, v2, max_dy, depth + 1, out);
    } else if dy12 >= dy01 && dy12 >= dy20 {
        let m = lerp_tex_vert(v1, v2);
        subdivide_long_tri(v0, v1, m, max_dy, depth + 1, out);
        subdivide_long_tri(v0, m, v2, max_dy, depth + 1, out);
    } else {
        let m = lerp_tex_vert(v2, v0);
        subdivide_long_tri(v0, v1, m, max_dy, depth + 1, out);
        subdivide_long_tri(m, v1, v2, max_dy, depth + 1, out);
    }
}

/// Builds an exact, zero-lag centerline road-surface elevation spline `Vec<(y, z)>` directly
/// from upward-facing drivable track triangles (`|x| <= 10 m`, `norm.z > 0.72`).
/// Guarantees the swoop bike & warped circuit stay flush on top of Onderon's mountain cobblestone
/// viaducts across every hill, crest, and descent with zero magic offset drift!
fn build_geometric_road_spline(
    groups: &HashMap<MatKey, Vec<(TexTriVert, TexTriVert, TexTriVert)>>,
    y_start: f32,
    y_end: f32,
    fallback_z: f32,
) -> Vec<(f32, f32)> {
    const BIN_M: f32 = 40.0;
    let y0 = (y_start - 160.0).min(0.0);
    let y1 = y_end + 160.0;
    let n_bins = (((y1 - y0) / BIN_M).ceil() as usize).max(4);
    let mut bins: Vec<Vec<f32>> = vec![Vec::new(); n_bins];

    for tris in groups.values() {
        for &(v0, v1, v2) in tris {
            let c = (v0.pos + v1.pos + v2.pos) * (1.0 / 3.0);
            if c.x.abs() > 10.0 || c.z < 30.0 || c.z > 460.0 {
                continue;
            }
            let n = (v1.pos - v0.pos).cross(v2.pos - v0.pos).normalize_or_zero();
            if n.z < 0.72 {
                continue;
            }
            let bi = (((c.y - y0) / BIN_M).floor() as isize).clamp(0, n_bins as isize - 1) as usize;
            bins[bi].push(c.z);
        }
    }

    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n_bins);
    for (bi, zs) in bins.iter_mut().enumerate() {
        if zs.is_empty() {
            continue;
        }
        zs.sort_by(f32::total_cmp);
        // Use 35th percentile so drivable road surface wins over any overhead arch cap!
        let idx = (zs.len() * 35) / 100;
        let cy = y0 + (bi as f32 + 0.5) * BIN_M;
        pts.push((cy, zs[idx]));
    }
    if pts.len() < 3 {
        return vec![(y0, fallback_z), (y1, fallback_z)];
    }
    // Two gentle passes of `[0.25, 0.50, 0.25]` smoothing so hill transitions ride silky-smooth!
    for _ in 0..2 {
        let prev = pts.clone();
        for i in 1..(pts.len() - 1) {
            pts[i].1 = prev[i - 1].1 * 0.25 + prev[i].1 * 0.50 + prev[i + 1].1 * 0.25;
        }
    }
    pts
}

fn sample_y_spline(pts: &[(f32, f32)], y: f32, fallback_z: f32) -> f32 {
    if pts.is_empty() {
        return fallback_z;
    }
    if y <= pts[0].0 {
        return pts[0].1;
    }
    let last = pts.len() - 1;
    if y >= pts[last].0 {
        return pts[last].1;
    }
    let idx = pts.partition_point(|&(py, _)| py < y).clamp(1, last);
    let (y0, z0) = pts[idx - 1];
    let (y1, z1) = pts[idx];
    let t = ((y - y0) / (y1 - y0).max(1e-4)).clamp(0.0, 1.0);
    z0 * (1.0 - t) + z1 * t
}

fn build_track_asset_bundle(track: SwoopTrack) -> TrackAssetBundle {
    let Some(game) = find_kotor_dir_for_arcade() else {
        return TrackAssetBundle { lane_half_w: 10.6, ..Default::default() };
    };
    let (module_name, y_start, y_end, fallback_z, fixed_z, lane_half_w, world_tint) = match track {
        SwoopTrack::TelosOrbital => ("211tel", 0.0f32, 6020.0f32, 41.15f32, true, 10.6f32, [1.0, 1.0, 1.0]),
        SwoopTrack::NarShaddaaGrandPrix => ("371nar", 160.0, 5020.0, 17.55, true, 8.6, [1.0, 0.98, 1.04]),
        SwoopTrack::OnderonColiseum => ("510ond", 250.0, 5180.0, 118.0, false, 10.8, [1.04, 1.0, 0.94]),
        SwoopTrack::DantooineTriOval => ("510ond", 250.0, 5180.0, 118.0, false, 10.8, [1.06, 0.98, 0.86]),
    };

    let Ok(mut res) = crate::resources::Resources::new(
        &game,
        Some(module_name),
        crate::resources::DEFAULT_TEXTURE_PACK,
    ) else {
        return TrackAssetBundle { lane_half_w, ..Default::default() };
    };

    let mut tex_cache: HashMap<String, RawTex> = HashMap::new();
    // Pre-cache authentic KOTOR II thruster & boost textures for dynamic exhaust plumes + plasma mines!
    for fx_tex in ["lmg_jet01", "lmg_jet02", "tel_gr04", "tel_stl7", "k2_acpad", "k2_acpad_lt01"] {
        let _ = decode_texture_into_cache(&mut res, &mut tex_cache, fx_tex);
    }

    // 1. Load FULL-REAL textured KOTOR II swoop bikes (with pilot!) + `mgf_acpad` boost pad!
    let bikes = vec![
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "v_supertrike01", 6.0, false),
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "v_supertrike02", 6.2, false),
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "v_superbike", 6.3, false),
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "v_supertrike03", 6.0, false),
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "plc_swpbike1", 5.5, false),
        bake_textured_bike_or_prop(&mut res, &mut tex_cache, "plc_swpbike2", 5.5, false),
    ];
    let acpad = bake_textured_bike_or_prop(&mut res, &mut tex_cache, "mgf_acpad", 12.5, true);

    // 2. Load ALL real retail track rooms from `<module>.lyt`!
    let mut track_groups_raw: HashMap<MatKey, Vec<(TexTriVert, TexTriVert, TexTriVert)>> = HashMap::new();
    let mut sky_groups: HashMap<MatKey, Vec<TexTriVert>> = HashMap::new();

    if let Ok(Some(lyt_bytes)) = res.read(module_name, "lyt")
        && let Ok(layout) = tsl_formats::lyt::Layout::parse(&lyt_bytes)
    {
        for room in &layout.rooms {
            let rname = room.model.as_str().to_ascii_lowercase();
            let is_sky_room = rname == "211teld";
            let Some(mdl) = res.model(&rname) else { continue };
            let world = compute_mdl_node_world(&mdl);
            let room_offset = Vec3::from_array(room.position);

            for (ni, node) in mdl.nodes.iter().enumerate() {
                let Some(mesh) = node.mesh() else { continue };
                let nm = node.name.to_ascii_lowercase();
                if nm.contains("walkmesh") || !mesh.render || mesh.shadow {
                    continue;
                }
                if nm.contains("fallingsmoke") || nm.contains("emitter") {
                    continue;
                }
                // Strip ALL static non-colliding vanilla-minigame lane blockers (floating ramp slabs,
                // half-lane grate walls, and platform edge rails `Plat*`/`SWP_St01_*`/`TEL_Gr08_*`)
                // plus Onderon's start-courtyard centerline statue (`*_statue`).
                if !is_sky_room
                    && (nm.contains("platm")
                        || nm.contains("platl")
                        || nm.contains("platr")
                        || nm.contains("center01")
                        || nm.starts_with("swp_st01_")
                        || nm.starts_with("swp_st02_lh")
                        || nm.starts_with("swp_st02_rh")
                        || nm.starts_with("swp_st02_fh")
                        || nm.starts_with("swp_st02_ch")
                        || nm.starts_with("tel_gr08_lh")
                        || nm.starts_with("tel_gr08_rh")
                        || nm.starts_with("tel_gr08_fh")
                        || nm.starts_with("tel_gr08_ch")
                        || nm.starts_with("swp_gr01_fh")
                        || nm.starts_with("swp_gr01_rh")
                        || nm.contains("statue"))
                {
                    continue;
                }

                let diff_tex = mesh.textures[0].trim().to_ascii_lowercase();
                if diff_tex.is_empty() || diff_tex == "null" {
                    continue;
                }
                // Strip per-room painted skybox wallpaper cards inside Onderon (`510ondm..p::Sky*` / `ond_sky*`)
                // so they never warp into floating curved backdrops alongside the banked mountain road!
                if !is_sky_room && (nm.starts_with("sky") || diff_tex.contains("_sky")) {
                    continue;
                }
                let tex_info = decode_texture_into_cache(&mut res, &mut tex_cache, &diff_tex);
                let lm_raw = mesh.textures[1].trim().to_ascii_lowercase();
                let lm_tex = if !lm_raw.is_empty() && lm_raw != "null" && mesh.lightmapped {
                    let _ = decode_texture_into_cache(&mut res, &mut tex_cache, &lm_raw);
                    lm_raw
                } else {
                    String::new()
                };

                let mut blend = classify_blend(node, mesh, tex_info, &diff_tex);
                if is_sky_room {
                    blend = if diff_tex.contains("plan") { BlendKind::Alpha } else { BlendKind::Opaque };
                }
                let si = node_self_illum(node);
                let is_self_illum = si[0] > 0.35
                    || si[1] > 0.35
                    || si[2] > 0.35
                    || diff_tex.contains("_hl1")
                    || diff_tex.contains("stars")
                    || diff_tex.contains("plan")
                    || is_sky_room;

                let mode_flag = if is_self_illum || blend == BlendKind::Additive {
                    2.0
                } else if blend == BlendKind::PunchThrough {
                    3.0
                } else {
                    0.0
                };
                let alpha_scale = if blend == BlendKind::Alpha {
                    if diff_tex.contains("_wn0") {
                        0.42 // Crisp dark armored Citadel glass so Telos IV & lit skyscrapers pop!
                    } else if diff_tex.contains("glass") || diff_tex.contains("_gl") {
                        0.50
                    } else {
                        node_alpha(node).clamp(0.35, 0.90)
                    }
                } else {
                    1.0
                };
                let mut ring_boost = [1.0f32, 1.0, 1.0];
                if track == SwoopTrack::TelosOrbital && nm.contains("tr02_tube") {
                    // Warm anodized Citadel gold highlight on the real octagonal tunnel frames!
                    ring_boost = [1.42, 1.04, 0.56];
                }
                let tint = [
                    world_tint[0] * alpha_scale * ring_boost[0],
                    world_tint[1] * alpha_scale * ring_boost[1],
                    world_tint[2] * alpha_scale * ring_boost[2],
                    mode_flag,
                ];
                let mat = MatKey {
                    diffuse: diff_tex,
                    lightmap: if is_self_illum { String::new() } else { lm_tex },
                    blend,
                };

                let xf = Mat4::from_translation(room_offset) * world[ni];
                let verts = if !mesh.vertex_data.positions.is_empty() {
                    &mesh.vertex_data.positions
                } else {
                    &mesh.vertices
                };
                let norms = &mesh.vertex_data.normals;
                let uvs0 = &mesh.vertex_data.uvs[0];
                let uvs1 = &mesh.vertex_data.uvs[1];

                for face in &mesh.faces {
                    let [i0, i1, i2] = [
                        face.vertices[0] as usize,
                        face.vertices[1] as usize,
                        face.vertices[2] as usize,
                    ];
                    if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                        continue;
                    }
                    let p0 = xf.transform_point3(Vec3::from_array(verts[i0]));
                    let p1 = xf.transform_point3(Vec3::from_array(verts[i1]));
                    let p2 = xf.transform_point3(Vec3::from_array(verts[i2]));
                    let face_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                    let get_n = |vi: usize| -> Vec3 {
                        if let Some(&vn) = norms.get(vi) {
                            let n = xf.transform_vector3(Vec3::from_array(vn)).normalize_or_zero();
                            if n.length_squared() > 0.1 {
                                return n;
                            }
                        }
                        if face_n.length_squared() > 0.1 { face_n } else { Vec3::Z }
                    };
                    let mk = |p: Vec3, vi: usize| TexTriVert {
                        pos: p,
                        norm: get_n(vi),
                        uv0: uvs0.get(vi).copied().unwrap_or([0.0, 0.0]),
                        uv1: uvs1.get(vi).copied().unwrap_or([0.0, 0.0]),
                        tint,
                    };
                    let (v0, v1, v2) = (mk(p0, i0), mk(p1, i1), mk(p2, i2));
                    if is_sky_room {
                        // Convert KOTOR Z-up skybox into Y-up world skybox centered around origin!
                        let to_sky = |mut tv: TexTriVert| -> TexTriVert {
                            let rel = tv.pos - Vec3::new(0.0, 2600.0, 41.0);
                            tv.pos = Vec3::new(-rel.x, rel.z, rel.y) * 0.18;
                            tv.norm = Vec3::new(-tv.norm.x, tv.norm.z, tv.norm.y).normalize_or_zero();
                            tv
                        };
                        let e = sky_groups.entry(mat.clone()).or_default();
                        e.push(to_sky(v0));
                        e.push(to_sky(v1));
                        e.push(to_sky(v2));
                    } else {
                        track_groups_raw.entry(mat.clone()).or_default().push((v0, v1, v2));
                    }
                }
            }
        }
    }

    // 3. Subdivide long longitudinal triangles & warp EVERY real KOTOR II track room smoothly
    //    onto our 3D banked Podracer circuit (`eval_circuit_frame`)!
    let y_span = (y_end - y_start).max(1.0);
    let floor_spline = if !fixed_z {
        build_geometric_road_spline(&track_groups_raw, y_start, y_end, fallback_z)
    } else {
        Vec::new()
    };

    let warp_vert = |tv: TexTriVert| -> TexTriVert {
        let u = (tv.pos.y - y_start) / y_span;
        let z0 = if fixed_z {
            fallback_z
        } else {
            sample_y_spline(&floor_spline, tv.pos.y, fallback_z)
        };
        let (p, fwd, right, up, _, curv) = eval_circuit_frame(track, u);
        // KOTOR Z-up facing `+Y`: `+X` IS RIGHT, `+Z` IS UP!
        let mut dx = tv.pos.x;
        let dz = tv.pos.z - z0;
        // Soft-compress ultra-far exterior buildings on the INSIDE of the banked turn ONLY (>150 m)
        // so distant skyscrapers curve cleanly without ever crossing the 460 m center of curvature!
        let turning_toward = dx * curv;
        if turning_toward > 150.0 {
            let excess = dx.abs() - 150.0;
            let compressed = 150.0 + 185.0 * (excess / 380.0).tanh();
            dx = dx.signum() * compressed;
        }
        let world_pos = p + right * dx + up * dz;
        let world_norm = (right * tv.norm.x + fwd * tv.norm.y + up * tv.norm.z).normalize_or_zero();
        TexTriVert {
            pos: world_pos,
            norm: if world_norm.length_squared() > 0.1 { world_norm } else { up },
            uv0: tv.uv0,
            uv1: tv.uv1,
            tint: tv.tint,
        }
    };

    let mut track_batches = Vec::with_capacity(track_groups_raw.len());
    let mut sub_buf = Vec::with_capacity(2048);
    for (mat, tris) in track_groups_raw {
        let mut warped = Vec::with_capacity(tris.len() * 6);
        for (v0, v1, v2) in tris {
            sub_buf.clear();
            subdivide_long_tri(v0, v1, v2, 16.0, 0, &mut sub_buf);
            for tv in sub_buf.drain(..) {
                warped.push(warp_vert(tv));
            }
        }
        if !warped.is_empty() {
            track_batches.push(BakedModelBatch { mat, verts: warped });
        }
    }
    track_batches.sort_by_key(|b| match b.mat.blend {
        BlendKind::Opaque => 0u8,
        BlendKind::PunchThrough => 1,
        BlendKind::Alpha => 2,
        BlendKind::Additive => 3,
    });
    let sky_batches: Vec<BakedModelBatch> = sky_groups
        .into_iter()
        .map(|(mat, verts)| BakedModelBatch { mat, verts })
        .collect();

    TrackAssetBundle {
        track_batches,
        sky_batches,
        textures: tex_cache,
        acpad,
        bikes,
        lane_half_w,
    }
}

fn track_asset_bundle(track: SwoopTrack) -> &'static TrackAssetBundle {
    static TELOS: OnceLock<TrackAssetBundle> = OnceLock::new();
    static NAR: OnceLock<TrackAssetBundle> = OnceLock::new();
    static OND: OnceLock<TrackAssetBundle> = OnceLock::new();
    static DAN: OnceLock<TrackAssetBundle> = OnceLock::new();
    match track {
        SwoopTrack::TelosOrbital => TELOS.get_or_init(|| build_track_asset_bundle(track)),
        SwoopTrack::NarShaddaaGrandPrix => NAR.get_or_init(|| build_track_asset_bundle(track)),
        SwoopTrack::OnderonColiseum => OND.get_or_init(|| build_track_asset_bundle(track)),
        SwoopTrack::DantooineTriOval => DAN.get_or_init(|| build_track_asset_bundle(track)),
    }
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

// --- 3D Textured, 3D Untextured & 2D HUD GPU Vertex / Uniform Types ---------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct TexVert3D {
    pos: [f32; 3],
    norm: [f32; 3],
    uv0: [f32; 2],
    uv1: [f32; 2],
    /// `rgb` = tint/alpha scale, `a` = shader mode (`0`=lightmapped track, `1`=lit metal bike/pad,
    /// `2`=unlit/additive emissive, `3`=punch-through grate).
    tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Vert3D {
    pos: [f32; 3],
    norm: [f32; 3],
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
    /// `x=time`, `y=mode(0=swoop,1=space)`, `z=reflex_or_boost(0..1)`, `w=track_theme(0..3)`
    params: [f32; 4],
    /// Live dynamic afterburner light point (`xyz=bike world pos`, `w=intensity 0..2.5`).
    bike_light_pos: [f32; 4],
    /// Live dynamic afterburner light color (`rgb`, `a=unused`).
    bike_light_col: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Vert2D {
    pos: [f32; 2],
    col: [f32; 4],
}

const SHADER_ARCADE_TEXTURED: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
    bike_light_pos: vec4<f32>,
    bike_light_col: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(1) @binding(0) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(1) var lightmap_tex: texture_2d<f32>;
@group(1) @binding(2) var tex_sampler: sampler;

struct VInTex {
    @location(0) pos: vec3<f32>,
    @location(1) norm: vec3<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) uv1: vec2<f32>,
    @location(4) tint: vec4<f32>,
};

struct VOutTex {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) norm: vec3<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) uv1: vec2<f32>,
    @location(4) tint: vec4<f32>,
};

@vertex
fn vs_tex(in: VInTex) -> VOutTex {
    var out: VOutTex;
    out.clip = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.norm = in.norm;
    out.uv0 = in.uv0;
    out.uv1 = in.uv1;
    out.tint = in.tint;
    return out;
}

@fragment
fn fs_tex(in: VOutTex) -> @location(0) vec4<f32> {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lm = textureSample(lightmap_tex, tex_sampler, in.uv1);
    let mode = i32(in.tint.a + 0.5);
    let dist = length(in.world_pos - u.cam_pos.xyz);
    let fog_f = clamp((dist - 220.0) / 880.0, 0.0, 0.72);

    // Mode 2: Unlit / Self-Illum / True Additive Thruster Plasma / Neon Lamps / Skybox
    if (mode == 2) {
        let rgb = tex.rgb * in.tint.rgb;
        return vec4<f32>(mix(rgb, u.sky_horizon.rgb, fog_f * 0.16), clamp(tex.a, 0.0, 1.0));
    }

    // Mode 3: Punch-Through Metal Grating (TEL_Gr04, railings)
    if (mode == 3 && tex.a < 0.42) {
        discard;
    }

    let n = normalize(in.norm);
    let l = normalize(u.light_dir.xyz);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    let h = normalize(l + v);
    let diff = max(dot(n, l), 0.0);
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);

    // Live dynamic afterburner glow pool illuminating tunnel floor & walls beneath the bike!
    let to_bike = u.bike_light_pos.xyz - in.world_pos;
    let bdist = length(to_bike);
    let b_att = u.bike_light_pos.w / (1.0 + bdist * bdist * 0.024);
    let b_ndotl = 0.40 + 0.60 * max(dot(n, normalize(to_bike)), 0.0);
    let bike_bounce = u.bike_light_col.rgb * b_att * b_ndotl * 0.36;

    if (mode == 1) {
        // Dynamic Full-Real KOTOR II Swoop Bikes & `mgf_acpad` Pads:
        // Rich, gritty weathered dark Star Wars metal with tight chrome specular & subtle tail glow!
        let hemi = 0.24 + 0.22 * (n.y * 0.5 + 0.5);
        let spec = pow(max(dot(n, h), 0.0), 46.0) * 0.42;
        let tail_glow = min(bike_bounce * 0.18, vec3<f32>(0.24));
        let key_lit = tex.rgb * in.tint.rgb * (hemi + diff * 0.68)
            + vec3<f32>(0.92, 0.96, 1.0) * spec
            + u.sky_accent.rgb * rim * 0.16
            + tail_glow * tex.rgb;
        let out_rgb = mix(key_lit, u.sky_horizon.rgb, fog_f * 0.55);
        return vec4<f32>(out_rgb, tex.a * clamp(in.tint.r, 0.0, 1.0));
    }

    // Mode 0 / 3: Authentic Retail KOTOR II Lightmapped Track Geometry!
    // Lightmap (`lm.rgb`) carries exact 2004 Obsidian baked shadows + ambient occlusion;
    // gentle directional boost & dynamic afterburner bounce keep the track punchy at 550 km/h!
    let lm_lit = max(lm.rgb, vec3<f32>(0.16)) * (0.94 + diff * 0.24);
    let spec_track = pow(max(dot(n, h), 0.0), 28.0) * 0.14;
    let rgb = tex.rgb * lm_lit * in.tint.rgb + vec3<f32>(0.80, 0.92, 1.0) * spec_track + bike_bounce * tex.rgb;
    let alpha = select(tex.a * clamp(in.tint.r, 0.0, 1.0), 1.0, mode == 3);
    let out_rgb = mix(rgb, u.sky_horizon.rgb, fog_f);
    return vec4<f32>(out_rgb, alpha);
}
"#;

const SHADER_SKY_AND_3D: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
    bike_light_pos: vec4<f32>,
    bike_light_col: vec4<f32>,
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
        let hglow = exp(-pow((y - 0.18) * 6.5, 2.0));
        col += u.sky_accent.rgb * hglow * 0.36;
        if (theme < 0.5) {
            // Telos deep orbital starfield backdrop behind 211teld dome
            let grid = floor(in.uv * vec2<f32>(280.0, 160.0));
            let h = hash21(grid);
            if (h > 0.992 && y > 0.15) {
                let tw = 0.6 + 0.4 * sin(u.params.x * 2.5 + h * 60.0);
                col += vec3<f32>(0.85, 0.94, 1.0) * tw * ((h - 0.992) / 0.008);
            }
        } else if (theme > 2.5) {
            // Nar Shaddaa towering vertical mega-spires + neon window strips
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
            let band = sin(in.uv.x * 9.0 + y * 22.0) * 0.5 + 0.5;
            col += u.sky_accent.rgb * band * exp(-pow((y - 0.34) * 5.0, 2.0)) * 0.24;
            let sd = length((in.uv - vec2<f32>(0.72, 0.28)) * vec2<f32>(1.77, 1.0));
            col += vec3<f32>(1.0, 0.90, 0.62) * exp(-sd * 14.0) * 0.75;
        }
    }
    if (u.params.y > 0.5 && u.params.z > 0.01) {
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
    let fog_max = select(700.0, 1400.0, u.params.y > 0.5);
    let fog_f = clamp((dist - fog_max * 0.28) / (fog_max * 0.72), 0.0, 0.84);
    let mat = i32(in.col.a + 0.5);
    let t = u.params.x;

    // Mat 1: Unlit emissive (plasma exhaust core, laser bolts, spark streaks, caution strobes)
    if (mat == 1) {
        let em = mix(in.col.rgb, u.sky_horizon.rgb, fog_f * 0.25);
        return vec4<f32>(em, 1.0);
    }

    let n = normalize(in.norm);
    let l = normalize(u.light_dir.xyz);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    let h = normalize(l + v);
    let diff = max(dot(n, l), 0.0);
    let hemi = 0.30 + 0.26 * (n.y * 0.5 + 0.5);
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);

    // Mat 6: Animated Scrolling Cyan-Gold Boost Chevron Overlay
    if (mat == 6) {
        let bx = abs(in.uv.x - 0.5) * 2.0;
        let chev = fract(in.uv.y * 4.0 - bx * 0.65 - t * 5.6);
        let arrow = smoothstep(0.18, 0.34, chev) * (1.0 - smoothstep(0.54, 0.72, chev));
        let hot = mix(vec3<f32>(0.06, 0.32, 0.46), vec3<f32>(0.24, 0.98, 1.0), arrow)
            + vec3<f32>(0.90, 0.98, 0.65) * arrow * (1.0 - bx) * 0.85;
        return vec4<f32>(mix(hot, u.sky_horizon.rgb, fog_f * 0.35), 1.0);
    }

    // Mat 7: Riveted Hydraulic Jump Ramp (hazard caution stripes + scrolling neon launch chevrons)
    if (mat == 7) {
        let bx = abs(in.uv.x - 0.5) * 2.0;
        let steel = vec3<f32>(0.24, 0.28, 0.32) * (hemi + diff * 0.85);
        if (bx > 0.76) {
            let stripe = step(0.5, fract(in.uv.y * 6.5 + in.uv.x * 2.0));
            let haz = mix(vec3<f32>(0.08, 0.09, 0.11), vec3<f32>(0.98, 0.72, 0.10), stripe);
            return vec4<f32>(mix(haz * (0.62 + diff * 0.50), u.sky_horizon.rgb, fog_f * 0.45), 1.0);
        }
        let chev = fract(in.uv.y * 4.5 - bx * 0.55 - t * 4.8);
        let glow = smoothstep(0.24, 0.40, chev) * (1.0 - smoothstep(0.58, 0.72, chev));
        let col = mix(steel, vec3<f32>(0.18, 1.0, 0.78), glow * 0.95);
        return vec4<f32>(mix(col, u.sky_horizon.rgb, fog_f * 0.45), 1.0);
    }

    // Mat 8: Crackling High-Voltage Crimson Plasma Barrier Mine!
    if (mat == 8) {
        let wave = sin(in.uv.x * 28.0 + t * 22.0) * 0.5 + 0.5;
        let arc = sin(in.uv.x * 52.0 - t * 34.0 + in.uv.y * 12.0) * 0.5 + 0.5;
        let core_line = exp(-pow((in.uv.y - 0.5) * 5.0, 2.0));
        let plasma = mix(vec3<f32>(0.85, 0.08, 0.06), vec3<f32>(1.0, 0.46, 0.14), wave * 0.65 + arc * 0.35)
            + vec3<f32>(1.0, 0.92, 0.78) * core_line * (0.80 + 0.20 * arc);
        return vec4<f32>(mix(plasma, u.sky_horizon.rgb, fog_f * 0.30), 1.0);
    }

    // Mat 9: Volumetric Additive Shock-Diamond Afterburner Plasma Jet!
    // `uv.x` = 0..1 across width (0.5 = blazing white-hot core), `uv.y` = 0..1 along length (0 = nozzle throat, 1 = tail tip).
    if (mat == 9) {
        let radial = 1.0 - abs(in.uv.x - 0.5) * 2.0;
        let core_w = pow(clamp(radial, 0.0, 1.0), 1.65);
        let len_fade = pow(clamp(1.0 - in.uv.y, 0.0, 1.0), 1.15) * smoothstep(0.0, 0.08, in.uv.y);
        // Supersonic Mach shock-diamonds pulsing down the exhaust cone!
        let shock = 0.72 + 0.28 * sin(in.uv.y * 26.0 - t * 48.0);
        let core_hot = pow(clamp(radial, 0.0, 1.0), 4.2) * pow(clamp(1.0 - in.uv.y * 1.15, 0.0, 1.0), 1.4);
        let flame = in.col.rgb * (core_w * len_fade * shock * 1.45)
            + vec3<f32>(1.0, 0.98, 0.95) * (core_hot * 1.55);
        return vec4<f32>(flame, 1.0);
    }

    // Mat 10: Volumetric Additive Glowing Core Disc / Boost Ring / High-Speed Drift Spark!
    if (mat == 10) {
        let rx = abs(in.uv.x - 0.5) * 2.0;
        let ry = abs(in.uv.y - 0.5) * 2.0;
        let falloff = pow(clamp(1.0 - length(vec2<f32>(rx, ry)), 0.0, 1.0), 1.8);
        return vec4<f32>(in.col.rgb * falloff * 1.65, 1.0);
    }

    let spec = pow(max(dot(n, h), 0.0), 42.0) * 0.55;
    let lit = in.col.rgb * (hemi + diff * 0.92) + vec3<f32>(0.96, 0.98, 1.0) * spec + u.sky_accent.rgb * rim * 0.25;
    return vec4<f32>(mix(lit, u.sky_horizon.rgb, fog_f), 1.0);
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
        Self { verts: Vec::with_capacity(4096) }
    }

    fn push_tri_uv(&mut self, a: Vec3, b: Vec3, c: Vec3, uva: [f32; 2], uvb: [f32; 2], uvc: [f32; 2], col: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n_arr = if n.length_squared() < 1e-6 { [0.0, 1.0, 0.0] } else { n.to_array() };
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
        self.push_quad(v001, v101, v111, v011, col);
        self.push_quad(v100, v000, v010, v110, col);
        self.push_quad(v010, v011, v111, v110, col);
        self.push_quad(v001, v000, v100, v101, col);
        self.push_quad(v101, v100, v110, v111, col);
        self.push_quad(v000, v001, v011, v010, col);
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

/// Dynamic textured/additive quad/cone emitter for blazing afterburner plasma jets, drift sparks & speed-lines.
struct DynamicTexBatches {
    batches: HashMap<MatKey, Vec<TexVert3D>>,
}

impl DynamicTexBatches {
    fn new() -> Self {
        Self { batches: HashMap::new() }
    }

    fn append_model(&mut self, model: &BakedTexturedModel, xf: Mat4, livery: Option<[f32; 3]>, livery_amt: f32) {
        for batch in &model.batches {
            let dst = self.batches.entry(batch.mat.clone()).or_default();
            dst.reserve(batch.verts.len());
            for v in &batch.verts {
                let wp = xf.transform_point3(v.pos);
                let wn = xf.transform_vector3(v.norm).normalize_or_zero();
                let mut tint = v.tint;
                if let Some(liv) = livery
                    && livery_amt > 0.0
                    && batch.mat.blend == BlendKind::Opaque
                {
                    tint[0] = tint[0] * (1.0 - livery_amt) + (0.45 + liv[0] * 0.85) * livery_amt;
                    tint[1] = tint[1] * (1.0 - livery_amt) + (0.45 + liv[1] * 0.85) * livery_amt;
                    tint[2] = tint[2] * (1.0 - livery_amt) + (0.45 + liv[2] * 0.85) * livery_amt;
                }
                dst.push(TexVert3D {
                    pos: wp.to_array(),
                    norm: if wn.length_squared() > 0.1 { wn.to_array() } else { [0.0, 1.0, 0.0] },
                    uv0: v.uv0,
                    uv1: v.uv1,
                    tint,
                });
            }
        }
    }

    fn into_sorted(self) -> Vec<(MatKey, Vec<TexVert3D>)> {
        let mut out: Vec<_> = self.batches.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        out.sort_by_key(|(m, _)| match m.blend {
            BlendKind::Opaque => 0u8,
            BlendKind::PunchThrough => 1,
            BlendKind::Alpha => 2,
            BlendKind::Additive => 3,
        });
        out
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

    fn quad_px(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), col0: [f32; 4], col1: [f32; 4]) {
        let a = self.ndc(p0.0, p0.1);
        let b = self.ndc(p1.0, p1.1);
        let c = self.ndc(p2.0, p2.1);
        let d = self.ndc(p3.0, p3.1);
        self.verts.push(Vert2D { pos: a, col: col0 });
        self.verts.push(Vert2D { pos: b, col: col0 });
        self.verts.push(Vert2D { pos: c, col: col1 });
        self.verts.push(Vert2D { pos: a, col: col0 });
        self.verts.push(Vert2D { pos: c, col: col1 });
        self.verts.push(Vert2D { pos: d, col: col1 });
    }

    fn line_px(&mut self, a: (f32, f32), b: (f32, f32), half_w: f32, col: [f32; 4]) {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            return;
        }
        let nx = (-dy / len) * half_w;
        let ny = (dx / len) * half_w;
        self.quad_px(
            (a.0 - nx, a.1 - ny),
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            col,
            col,
        );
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
        b'(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        b')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        b'\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        b'&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        _ => [0x00; 7],
    }
}

// --- #9 Podracer-Style 1-Lap Timed Swoop Repulsor Bike Circuit --------------------------------------

#[derive(Clone, Copy, Debug)]
struct TrackObstacle {
    u: f32,
    lane: f32,
    half_w: f32,
    is_ramp: bool,
    triggered: bool,
}

#[derive(Clone, Debug)]
struct SwoopRacer {
    name: &'static str,
    u: f32,
    lane: f32,
    speed_mps: f32,
    gear: u8,
    rpm: f32,
    height: f32,
    z_vel: f32,
    bounce: f32,
    jump_cd: f32,
    /// Visual banking lean roll (`+` = leans RIGHT, `-` = leans LEFT).
    roll: f32,
    /// Visual nose pitch (`+` = nose pitches UP on jumps/ramps).
    pitch: f32,
    /// Visual powerslide yaw (`+` = nose turns RIGHT into right turn, tail swings LEFT; `-` = nose turns LEFT).
    drift_angle: f32,
    drifting: bool,
    drift_charge: f32,
    /// Active drift charge tier (`0`=none, `1`=cyan >=0.35, `2`=gold >=0.70, `3`=violet >=0.95).
    drift_tier: u8,
    drift_surge_timer: f32,
    /// Surge tier (`1`=cyan, `2`=gold, `3`=violet hyper-drift overdrive).
    drift_surge_tier: u8,
    pad_boost_timer: f32,
    heat: f32,
    overheated: bool,
    boosting: bool,
    hit_timer: f32,
    scrape_timer: f32,
    livery: [f32; 3],
    prev_shift_down: bool,
    prev_jump_down: bool,
    prev_boosting: bool,
    ai_base_speed: f32,
}

/// 1-lap physical distance (meters): calibrated so stock clean shifting completes in ~40..45 s
/// and upgraded shifted + boosted + drifted runs smash Syla'na's 38.00 s record (~32..37 s)!
const CIRCUIT_LENGTH_M: f32 = 5000.0;

#[derive(Clone, Debug)]
pub struct SwoopRaceState {
    pub track: SwoopTrack,
    pub build: SwoopBuild,
    pub prev_best_s: Option<f32>,
    pub elapsed: f32,
    pub finished: bool,
    pub finish_place: u8,
    pub best_lap_s: f32,
    /// 3-2-1-GO starting-grid countdown (seconds remaining; `0.0` = live racing).
    pub countdown_s: f32,
    countdown_stage: u8,
    /// Engine revving meter (`0.0..=1.0`) during countdown; green zone (`0.68..=0.92`) triggers Turbo Launch!
    launch_rev: f32,
    go_flash_t: f32,
    /// Live slipstream drafting state behind an AI rival.
    pub drafting: bool,
    draft_meter: f32,
    draft_target_idx: Option<usize>,
    prev_place: u8,
    overtake_cd: f32,
    callout_text: &'static str,
    callout_col: [f32; 4],
    callout_timer: f32,
    /// Camera shake trauma (`0.0..=1.0`, decays rapidly) for visceral boost/shift/impact punch!
    cam_shake: f32,
    /// Visual boost shock-ring expansion timer (`0.0..=0.55`).
    boost_ring_t: f32,
    /// Rate-limit timer for wall-scrape metallic sparks SFX.
    scrape_sfx_cd: f32,
    launch_sfx_played: bool,
    racers: Vec<SwoopRacer>,
    boost_pads: Vec<(f32, f32)>,
    obstacles: Vec<TrackObstacle>,
}

impl SwoopRaceState {
    pub fn new(track: SwoopTrack, build: SwoopBuild) -> Self {
        Self::new_with_best(track, build, None)
    }

    pub fn new_with_best(track: SwoopTrack, build: SwoopBuild, prev_best_s: Option<f32>) -> Self {
        Self::new_internal(track, build, prev_best_s, 0.0)
    }

    /// Launches a full standalone-arcade race with the 3-2-1-GO starting grid & Turbo Launch window!
    pub fn new_live(track: SwoopTrack, build: SwoopBuild, prev_best_s: Option<f32>) -> Self {
        Self::new_internal(track, build, prev_best_s, 2.55)
    }

    pub fn skip_countdown(&mut self) {
        self.countdown_s = 0.0;
        self.countdown_stage = 0;
        self.go_flash_t = 0.0;
    }

    fn new_internal(track: SwoopTrack, build: SwoopBuild, prev_best_s: Option<f32>, countdown_s: f32) -> Self {
        let names = track.racer_names();
        let mut racers = vec![SwoopRacer {
            name: "EXILE",
            u: 0.008,
            lane: 0.0,
            speed_mps: if countdown_s > 0.0 { 0.0 } else { 22.0 },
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
            drift_tier: 0,
            drift_surge_timer: 0.0,
            drift_surge_tier: 0,
            pad_boost_timer: 0.0,
            heat: 6.0,
            overheated: false,
            boosting: false,
            hit_timer: 0.0,
            scrape_timer: 0.0,
            livery: build.livery_rgb(),
            prev_shift_down: false,
            prev_jump_down: false,
            prev_boosting: false,
            ai_base_speed: 112.0,
        }];
        let rec_speed = CIRCUIT_LENGTH_M / track.target_record_s();
        for (rname, u0, lane, col, mul) in [
            (names[1], 0.013f32, -4.4f32, [0.95, 0.56, 0.12], 0.94f32),
            (names[2], 0.019f32, 4.4f32, [0.20, 0.86, 0.96], 1.00f32),
        ] {
            racers.push(SwoopRacer {
                name: rname,
                u: u0,
                lane,
                speed_mps: if countdown_s > 0.0 { 0.0 } else { rec_speed * 0.25 },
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
                drift_tier: 0,
                drift_surge_timer: 0.0,
                drift_surge_tier: 0,
                pad_boost_timer: 0.0,
                heat: 0.0,
                overheated: false,
                boosting: false,
                hit_timer: 0.0,
                scrape_timer: 0.0,
                livery: col,
                prev_shift_down: false,
                prev_jump_down: false,
                prev_boosting: false,
                ai_base_speed: rec_speed * mul,
            });
        }

        // Real `mgf_acpad` accelerator pads distributed along the drag strip, inside apex of the
        // banked orbital turn, and final chicane!
        let boost_pads = vec![
            (0.036, -2.6),
            (0.088, 2.8),
            (0.142, 0.0),
            (0.198, -3.2),
            (0.256, 2.8),
            (0.318, -1.6),
            (0.378, 2.2),
            // Inside apex pads along the 26-deg banked right-hand orbital hairpin (+lane = inner right apex!)
            (0.465, 3.8),
            (0.540, 4.4),
            (0.620, 4.0),
            (0.695, 2.2),
            // Return S-chicane & Finish Chute pads
            (0.762, -3.0),
            (0.828, 2.8),
            (0.892, -2.0),
            (0.948, 0.0),
        ];

        // Jumpable crackling plasma barrier mines & beveled hydraulic Repulsor Jump Ramps!
        let obstacles = vec![
            TrackObstacle { u: 0.068, lane: 0.0, half_w: 3.1, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.122, lane: -3.0, half_w: 3.1, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.174, lane: 0.0, half_w: 3.0, is_ramp: true, triggered: false },
            TrackObstacle { u: 0.232, lane: 2.6, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.292, lane: -2.4, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.354, lane: 0.0, half_w: 3.0, is_ramp: true, triggered: false },
            TrackObstacle { u: 0.440, lane: -1.6, half_w: 3.1, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.510, lane: -2.2, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.585, lane: 0.0, half_w: 3.0, is_ramp: true, triggered: false },
            TrackObstacle { u: 0.662, lane: 2.2, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.736, lane: -2.0, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.800, lane: 1.8, half_w: 3.2, is_ramp: false, triggered: false },
            TrackObstacle { u: 0.862, lane: 0.0, half_w: 3.1, is_ramp: true, triggered: false },
            TrackObstacle { u: 0.922, lane: -2.2, half_w: 3.2, is_ramp: false, triggered: false },
        ];

        Self {
            track,
            build,
            prev_best_s,
            elapsed: 0.0,
            finished: false,
            finish_place: 1,
            best_lap_s: 99.0,
            countdown_s,
            countdown_stage: if countdown_s > 0.0 { 4 } else { 0 },
            launch_rev: 0.20,
            go_flash_t: 0.0,
            drafting: false,
            draft_meter: 0.0,
            draft_target_idx: None,
            prev_place: 3,
            overtake_cd: 0.0,
            callout_text: "TURBINES ARMED! SHIFT IN GREEN ZONE & FIRE BOOST!",
            callout_col: [0.22, 0.96, 1.0, 1.0],
            callout_timer: if countdown_s > 0.0 { 0.0 } else { 2.2 },
            cam_shake: 0.25,
            boost_ring_t: 0.0,
            scrape_sfx_cd: 0.0,
            launch_sfx_played: countdown_s > 0.0,
            racers,
            boost_pads,
            obstacles,
        }
    }

    pub fn reset(&mut self) {
        let best = match (self.prev_best_s, self.finished) {
            (Some(p), true) if self.best_lap_s > 1.0 => Some(p.min(self.best_lap_s)),
            (None, true) if self.best_lap_s > 1.0 => Some(self.best_lap_s),
            (p, _) => p,
        };
        *self = Self::new_live(self.track, self.build, best);
    }

    fn sector_name(&self, u: f32) -> &'static str {
        match self.track {
            SwoopTrack::TelosOrbital => {
                if u < 0.42 {
                    "SECTOR 1: CITADEL HYPER-TUNNEL DRAG STRIP"
                } else if u < 0.74 {
                    "SECTOR 2: 26-DEG BANKED ORBITAL HAIRPIN"
                } else {
                    "SECTOR 3: RETURN S-CHICANE & FINISH GATE"
                }
            }
            SwoopTrack::NarShaddaaGrandPrix => {
                if u < 0.42 {
                    "SECTOR 1: SMUGGLER UNDERCITY DRAG RUN"
                } else if u < 0.74 {
                    "SECTOR 2: NEON SPICE-PORT BANKED TURN"
                } else {
                    "SECTOR 3: EXCHANGE CARGO CHICANE & FINISH"
                }
            }
            SwoopTrack::OnderonColiseum => {
                if u < 0.42 {
                    "SECTOR 1: IZIZ ROYAL BOULEVARD SPRINT"
                } else if u < 0.74 {
                    "SECTOR 2: HIGH-ALTITUDE SKYWAY HAIRPIN"
                } else {
                    "SECTOR 3: CITADEL ARCH CHICANE & FINISH"
                }
            }
            SwoopTrack::DantooineTriOval => {
                if u < 0.42 {
                    "SECTOR 1: KHOONDA PLAINS LAUNCH STRIP"
                } else if u < 0.74 {
                    "SECTOR 2: CANYON RIM BANKED SWEEP"
                } else {
                    "SECTOR 3: HIGHLAND S-CHICANE & FINISH"
                }
            }
        }
    }

    fn track_frame(&self, u_raw: f32) -> (Vec3, Vec3, Vec3, Vec3, f32, f32) {
        eval_circuit_frame(self.track, u_raw)
    }

    /// True right-handed (`det == +1`) world transform for a swoop bike at progress `u`.
    /// Local `-Z` = bike nose (forward), `+X` = right, `+Y` = up.
    fn bike_world_transform(&self, r: &SwoopRacer, idx: usize) -> Mat4 {
        let (p0, fwd, right, up, _, _) = self.track_frame(r.u);
        let hover_y = 0.85 + r.height - r.bounce * 0.40 + (self.elapsed * 10.5 + idx as f32).sin() * 0.045;
        let pos = p0 + right * r.lane + up * hover_y;
        // Right-handed basis: `col0=right, col1=up, col2=-fwd` -> `col0 x col1 = right x up = -fwd` (`det == +1`)!
        let basis = Mat4::from_cols(right.extend(0.0), up.extend(0.0), (-fwd).extend(0.0), Vec4::W);
        // - `from_rotation_y(-drift_angle)`: `drift_angle > 0` turns nose (`-Z`) RIGHT (`+right`), tail kicks LEFT!
        // - `from_rotation_x(+pitch)`: `pitch > 0` flares nose (`-Z`) UP (`+up`)!
        // - `from_rotation_z(-roll)`: `roll > 0` leans top (`+Y`) RIGHT (`+right`)!
        Mat4::from_translation(pos)
            * basis
            * Mat4::from_rotation_y(-r.drift_angle)
            * Mat4::from_rotation_x(r.pitch)
            * Mat4::from_rotation_z(-r.roll)
    }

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
            // Wind down loops cleanly on finish screen
            set_swoop_loop(SWP_CH_BOOST, None, 0, 1.0);
            set_swoop_loop(SWP_CH_DRIFT, None, 0, 1.0);
            set_swoop_loop(SWP_CH_WIND, None, 0, 1.0);
            set_swoop_loop(SWP_CH_ENGINE, Some("mgs_idel_01l"), 48, 0.95);
            return;
        }

        // --- 3-2-1-GO Starting Grid Countdown + Skill-Based Turbo Launch! ---
        if self.countdown_s > 0.0 {
            let holding_gas = keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp);
            if holding_gas {
                self.launch_rev = (self.launch_rev + 0.86 * dt).min(1.0);
            } else {
                self.launch_rev = (self.launch_rev - 0.72 * dt).max(0.08);
            }
            self.racers[0].rpm = self.launch_rev;
            self.countdown_s = (self.countdown_s - dt).max(0.0);

            let stage = if self.countdown_s > 1.65 {
                3u8
            } else if self.countdown_s > 0.82 {
                2u8
            } else if self.countdown_s > 0.0 {
                1u8
            } else {
                0u8
            };
            if stage < self.countdown_stage {
                self.countdown_stage = stage;
                if stage >= 1 {
                    play_swoop_oneshot("mgs_s1", 118);
                } else {
                    // GREEN LIGHTS — LAUNCH!
                    self.go_flash_t = 0.75;
                    self.launch_sfx_played = true;
                    play_swoop_oneshot("mgs_go", 127);
                    let p = &mut self.racers[0];
                    if (0.68..=0.93).contains(&self.launch_rev) {
                        // PERFECT GREEN-ZONE TURBO LAUNCH!
                        p.gear = 2;
                        p.speed_mps = 56.0;
                        p.pad_boost_timer = 1.25;
                        p.heat = 12.0;
                        self.cam_shake = 0.65;
                        self.boost_ring_t = 0.01;
                        play_swoop_oneshot("mgs_godsthrst", 127);
                        play_swoop_oneshot("mgs_pwruplong", 115);
                        self.trigger_callout("TURBO LAUNCH!! PERFECT REV!", [0.24, 1.0, 0.56, 1.0], 1.5);
                    } else if self.launch_rev > 0.93 {
                        p.gear = 1;
                        p.speed_mps = 16.0;
                        p.heat = 28.0;
                        self.cam_shake = 0.40;
                        play_swoop_oneshot("mgs_turbdwn01", 112);
                        self.trigger_callout("OVER-REV WHEELSPIN!", [1.0, 0.42, 0.18, 1.0], 1.2);
                    } else {
                        p.gear = 1;
                        p.speed_mps = 24.0 + self.launch_rev * 18.0;
                        play_swoop_oneshot("mgs_pwrup", 98);
                        self.trigger_callout("GO! SHIFT IN GREEN ZONE!", [0.22, 0.96, 1.0, 1.0], 1.2);
                    }
                    for r in self.racers.iter_mut().skip(1) {
                        r.speed_mps = r.ai_base_speed * 0.25;
                    }
                }
            }

            let idle_pitch = 0.85 + self.launch_rev * 0.56;
            let idle_vol = (66.0 + self.launch_rev * 42.0).round() as u8;
            set_swoop_loop(SWP_CH_ENGINE, Some("mgs_idel_01l"), idle_vol, idle_pitch);
            set_swoop_loop(SWP_CH_BOOST, None, 0, 1.0);
            set_swoop_loop(SWP_CH_DRIFT, None, 0, 1.0);
            set_swoop_loop(SWP_CH_WIND, None, 0, 1.0);
            return;
        }

        if !self.launch_sfx_played {
            self.launch_sfx_played = true;
            play_swoop_oneshot("mgs_go", 118);
            play_swoop_oneshot("mgs_pwrup", 96);
        }
        self.elapsed += dt;
        self.go_flash_t = (self.go_flash_t - dt).max(0.0);
        self.overtake_cd = (self.overtake_cd - dt).max(0.0);
        if self.callout_timer > 0.0 {
            self.callout_timer = (self.callout_timer - dt).max(0.0);
        }
        self.cam_shake = (self.cam_shake - 2.4 * dt).max(0.0);
        if self.boost_ring_t > 0.0 {
            self.boost_ring_t = (self.boost_ring_t + dt).min(0.60);
            if self.boost_ring_t >= 0.58 {
                self.boost_ring_t = 0.0;
            }
        }
        self.scrape_sfx_cd = (self.scrape_sfx_cd - dt).max(0.0);

        let steer = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0f32 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 });
        let braking = keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown);
        let throttle: f32 = if braking {
            0.35
        } else if keys.contains(&KeyCode::KeyW) {
            1.0
        } else {
            0.84
        };
        let want_jump = keys.contains(&KeyCode::Space);
        let want_drift = keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight);
        let want_shift = keys.contains(&KeyCode::KeyE) || keys.contains(&KeyCode::ArrowUp) || mouse_shift;
        let want_boost = keys.contains(&KeyCode::KeyF) || keys.contains(&KeyCode::KeyX) || mouse_boost;

        let (_, _, _, _, _, curv) = self.track_frame(self.racers[0].u);
        let grip = self.build.steering_responsiveness();
        let boost_mps = self.build.boost_bonus_kmh() / 3.6;
        let vane_bonus = 1.0 + (self.build.vanes as f32) * 0.12;
        let draft_bonus_pct = self.build.draft_bonus_pct();
        let lane_limit = track_asset_bundle(self.track).lane_half_w.clamp(8.5, 11.4);
        let gear_caps = [
            self.gear_cap_mps(1),
            self.gear_cap_mps(2),
            self.gear_cap_mps(3),
            self.gear_cap_mps(4),
            self.gear_cap_mps(5),
        ];

        // --- Slipstream Drafting Detection behind AI Rivals ---
        let mut draft_target: Option<usize> = None;
        if self.racers[0].height < 0.85 {
            let pu = self.racers[0].u;
            let pl = self.racers[0].lane;
            let mut best_dist = f32::MAX;
            for (idx, r) in self.racers.iter().enumerate().skip(1) {
                let dm = (r.u - pu) * CIRCUIT_LENGTH_M;
                let dl = (r.lane - pl).abs();
                if (6.0..=62.0).contains(&dm) && dl < 3.0 && dm < best_dist {
                    best_dist = dm;
                    draft_target = Some(idx);
                }
            }
        }
        self.drafting = draft_target.is_some();
        self.draft_target_idx = draft_target;
        if self.drafting {
            self.draft_meter = (self.draft_meter + 1.45 * dt).min(1.0);
        } else {
            self.draft_meter = (self.draft_meter - 2.2 * dt).max(0.0);
        }
        let draft_pull_factor = if self.drafting {
            draft_bonus_pct * (0.45 + 0.55 * self.draft_meter)
        } else {
            0.0
        };

        let mut callout: Option<(&'static str, [f32; 4], f32)> = None;
        let mut add_shake = 0.0f32;
        let mut trigger_boost_ring = false;
        let mut played_scrape = false;
        let mut finish_won = false;

        // --- Player Swoop Repulsor Bike Physics + Authentic KOTOR II Audio Events ---
        {
            let p = &mut self.racers[0];
            let shift_pressed = want_shift && !p.prev_shift_down;
            let jump_pressed = want_jump && !p.prev_jump_down;
            p.prev_shift_down = want_shift;
            p.prev_jump_down = want_jump;

            p.jump_cd = (p.jump_cd - dt).max(0.0);
            p.drift_surge_timer = (p.drift_surge_timer - dt).max(0.0);
            if p.drift_surge_timer <= 0.0 {
                p.drift_surge_tier = 0;
            }
            p.pad_boost_timer = (p.pad_boost_timer - dt).max(0.0);
            p.hit_timer = (p.hit_timer - dt).max(0.0);
            p.scrape_timer = (p.scrape_timer - dt).max(0.0);

            // 1. Repulsor Jump Physics!
            if jump_pressed && p.height <= 0.08 && p.jump_cd <= 0.0 {
                p.z_vel = 13.8 * (0.94 + vane_bonus * 0.06);
                p.jump_cd = 0.45;
                p.pitch = 0.28;
                add_shake = add_shake.max(0.18);
                play_swoop_oneshot("mgs_pwrup_03", 96);
                callout = Some(("REPULSOR JUMP!", [0.24, 0.94, 1.0, 1.0], 0.8));
            }
            if p.height > 0.0 || p.z_vel != 0.0 {
                p.height += p.z_vel * dt;
                p.z_vel -= 31.0 * dt;
                if p.height <= 0.0 {
                    p.height = 0.0;
                    p.bounce = (-p.z_vel * 0.032).clamp(0.0, 0.35);
                    if p.z_vel < -8.0 {
                        add_shake = add_shake.max(0.26);
                    }
                    p.z_vel = 0.0;
                }
            }
            p.bounce *= (1.0 - 11.0 * dt).max(0.0);
            let target_pitch = if p.height > 0.05 {
                (p.z_vel * 0.022).clamp(-0.22, 0.34)
            } else {
                -p.bounce * 0.35 + if p.boosting { 0.045 } else { 0.0 }
            };
            p.pitch += (target_pitch - p.pitch) * (10.0 * dt).min(1.0);

            // 2. 5-Gear Shifting & Live RPM Tachometer + Authentic LucasArts Shift SFX!
            let cur_cap = gear_caps[(p.gear as usize - 1).min(4)];
            let prev_cap = if p.gear > 1 { gear_caps[(p.gear as usize - 2).min(4)] * 0.72 } else { 0.0 };
            let span = (cur_cap - prev_cap).max(18.0);
            p.rpm = ((p.speed_mps - prev_cap) / span).clamp(0.08, 1.04);

            if shift_pressed && p.gear < 5 {
                p.gear += 1;
                let shift_sfx = match p.gear {
                    2 => "mgs_shift_02",
                    3 => "mgs_shift_03",
                    4 => "mgs_shift_04",
                    _ => "mgs_shift_05",
                };
                play_swoop_oneshot(shift_sfx, 118);
                if p.rpm >= 0.68 {
                    let kick = if p.rpm >= 0.76 && p.rpm <= 0.98 { 5.4 } else { 2.5 };
                    p.speed_mps += kick;
                    p.heat = (p.heat - 4.0).max(0.0);
                    add_shake = add_shake.max(if kick > 4.0 { 0.36 } else { 0.20 });
                    if kick > 4.0 {
                        play_swoop_oneshot("mgs_pwrup", 88);
                        trigger_boost_ring = true;
                    }
                    callout = Some((
                        if kick > 4.0 { "PERFECT SHIFT! TURBINE SURGE!" } else { "GOOD SHIFT! GEAR UP!" },
                        [0.24, 1.0, 0.42, 1.0],
                        1.0,
                    ));
                } else {
                    callout = Some(("EARLY SHIFT", [1.0, 0.80, 0.25, 1.0], 0.75));
                }
            }
            while p.gear > 1 && p.speed_mps < gear_caps[(p.gear as usize - 2).min(4)] * 0.62 {
                p.gear -= 1;
            }

            // 3. FIXED 3-Tier Powerslide Repulsor Drift (Cyan -> Gold -> Violet Hyper-Drift Overdrive!)
            let was_drifting = p.drifting;
            p.drifting = want_drift && p.height < 0.25 && (steer.abs() > 0.1 || curv.abs() > 0.15);
            if p.drifting {
                if !was_drifting {
                    play_swoop_oneshot("mgs_startturn", 104);
                }
                // `steer = +1.0` (D / Right) -> `target_slip > 0` -> nose turns RIGHT INTO THE CORNER!
                // `steer = -1.0` (A / Left)  -> `target_slip < 0` -> nose turns LEFT INTO THE CORNER!
                let drift_dir = if steer.abs() > 0.1 { steer } else { curv.signum() };
                let target_slip = (drift_dir * 0.42 + curv * 0.14).clamp(-0.56, 0.56);
                p.drift_angle += (target_slip - p.drift_angle) * (9.5 * dt).min(1.0);
                let charge_rate = (0.58 + curv.abs() * 0.45) * vane_bonus;
                let prev_tier = p.drift_tier;
                p.drift_charge = (p.drift_charge + charge_rate * dt).min(1.0);
                p.drift_tier = if p.drift_charge >= 0.95 {
                    3
                } else if p.drift_charge >= 0.70 {
                    2
                } else if p.drift_charge >= 0.35 {
                    1
                } else {
                    0
                };
                if p.drift_tier > prev_tier {
                    play_swoop_oneshot("mgs_pwrup_03", 86 + p.drift_tier * 12);
                }
            } else {
                if was_drifting && p.drift_tier >= 1 {
                    let tier = p.drift_tier;
                    p.drift_surge_tier = tier;
                    match tier {
                        3 => {
                            p.drift_surge_timer = 2.45;
                            p.speed_mps += 24.0;
                            p.heat = (p.heat - 12.0).max(0.0);
                            add_shake = add_shake.max(0.68);
                            trigger_boost_ring = true;
                            play_swoop_oneshot("mgs_godsthrst", 127);
                            play_swoop_oneshot("mgs_colenthrst", 124);
                            callout = Some(("HYPER-DRIFT OVERDRIVE!!", [0.84, 0.36, 1.0, 1.0], 1.5));
                        }
                        2 => {
                            p.drift_surge_timer = 1.85;
                            p.speed_mps += 16.0;
                            add_shake = add_shake.max(0.50);
                            trigger_boost_ring = true;
                            play_swoop_oneshot("mgs_hottrst", 124);
                            play_swoop_oneshot("mgs_pwrup", 108);
                            callout = Some(("SUPER DRIFT SURGE!", [1.0, 0.80, 0.18, 1.0], 1.25));
                        }
                        _ => {
                            p.drift_surge_timer = 1.35;
                            p.speed_mps += 10.5;
                            add_shake = add_shake.max(0.36);
                            trigger_boost_ring = true;
                            play_swoop_oneshot("mgs_basethrust03", 116);
                            play_swoop_oneshot("mgs_pwrup_03", 102);
                            callout = Some(("DRIFT BOOST!", [0.24, 0.96, 1.0, 1.0], 1.05));
                        }
                    }
                }
                p.drift_charge = (p.drift_charge - 1.4 * dt).max(0.0);
                p.drift_tier = if p.drift_charge >= 0.95 {
                    3
                } else if p.drift_charge >= 0.70 {
                    2
                } else if p.drift_charge >= 0.35 {
                    1
                } else {
                    0
                };
                // Even without holding Shift, subtle steering yaw makes the bike carve naturally!
                let steer_yaw = steer * 0.11;
                p.drift_angle += (steer_yaw - p.drift_angle) * (10.5 * dt).min(1.0);
            }

            // 4. Manual Plasma Boost & Reactor Heat Management + Explosive Afterburner SFX!
            if p.overheated {
                p.heat = (p.heat - 32.0 * dt).max(0.0);
                if p.heat < 32.0 {
                    p.overheated = false;
                }
                p.boosting = false;
            } else if want_boost && !braking {
                p.boosting = true;
                if !p.prev_boosting {
                    // Explosive LucasArts afterburner ignition blast!
                    play_swoop_oneshot("mgs_godsthrst", 127);
                    play_swoop_oneshot("mgs_pwruplong", 112);
                    add_shake = add_shake.max(0.48);
                    trigger_boost_ring = true;
                }
                let heat_rate = (26.0 - (self.build.thruster as f32) * 3.5).max(13.0);
                p.heat = (p.heat + heat_rate * dt).min(100.0);
                if p.heat >= 99.5 {
                    p.overheated = true;
                    p.boosting = false;
                    add_shake = add_shake.max(0.55);
                    play_swoop_oneshot("mgs_warnbust", 126);
                    play_swoop_oneshot("mgs_pwrdown", 112);
                    callout = Some(("CORE OVERHEAT! VENTING!", [1.0, 0.24, 0.18, 1.0], 1.3));
                }
            } else {
                p.boosting = false;
                let rev_heat = if p.gear < 5 && p.rpm > 0.97 { 10.0 } else { -(22.0 + self.build.thruster as f32 * 3.0) };
                p.heat = (p.heat + rev_heat * dt).clamp(0.0, 100.0);
            }
            if draft_pull_factor > 0.0 {
                // Slipstream airflow cools the plasma core slightly while pulling you forward!
                p.heat = (p.heat - 4.0 * dt).max(0.0);
            }
            p.prev_boosting = p.boosting;

            // 5. Compute Target Speed (Gears + Boost + 3-Tier Drift + Pads + Slipstream Draft!)
            let active_cap = gear_caps[(p.gear as usize - 1).min(4)];
            let mut target_speed = active_cap * throttle;
            if draft_pull_factor > 0.0 {
                target_speed += active_cap * draft_pull_factor;
            }
            if p.boosting {
                target_speed += boost_mps * (0.48 + 0.06 * p.gear as f32);
            }
            if p.drift_surge_timer > 0.0 {
                let tier_bonus = match p.drift_surge_tier {
                    3 => 26.0,
                    2 => 18.0,
                    _ => 12.5,
                };
                target_speed += tier_bonus * vane_bonus;
            }
            if p.pad_boost_timer > 0.0 {
                target_speed += 22.0;
            }
            if p.overheated {
                target_speed *= 0.78;
            }
            if p.drifting {
                target_speed *= 0.95;
            }
            if p.hit_timer > 0.0 {
                target_speed *= 0.72;
            }

            let accel = if target_speed > p.speed_mps {
                13.5 + (6 - p.gear) as f32 * 2.6 + if p.boosting || p.pad_boost_timer > 0.0 || p.drift_surge_timer > 0.0 { 15.0 } else { 0.0 }
            } else {
                26.0
            };
            p.speed_mps += (target_speed - p.speed_mps).clamp(-accel * dt, accel * dt);

            // 6. Lateral Steering + True Outward Centrifugal Pull on Banked Turns!
            let drift_steer_mul = if p.drifting { 1.52 } else { 1.0 };
            let air_steer_mul = if p.height > 0.1 { 0.65 } else { 1.0 };
            // When curving RIGHT (`curv > 0`), centrifugal pull pushes OUTWARD toward LEFT (`-lane`)!
            let centrifugal = -curv * (p.speed_mps / 120.0).powf(1.3) * if p.drifting { 2.6 } else { 7.6 };
            p.lane += (steer * 16.8 * grip * drift_steer_mul * air_steer_mul + centrifugal) * dt;

            if p.lane.abs() > lane_limit {
                p.lane = p.lane.clamp(-lane_limit, lane_limit);
                p.speed_mps *= (1.0 - 0.85 * dt).max(0.5);
                p.scrape_timer = 0.22;
                add_shake = add_shake.max(0.28);
                played_scrape = true;
                if p.gear > 2 && p.speed_mps < active_cap * 0.78 {
                    p.gear -= 1;
                }
            }
            // Positive `roll` leans bike RIGHT when steering RIGHT (`steer = +1.0`)!
            let target_roll = (steer * if p.drifting { 0.64 } else { 0.44 }).clamp(-0.70, 0.70);
            p.roll += (target_roll - p.roll) * (10.5 * dt).min(1.0);

            // 7. Real `mgf_acpad` Boost Pads Pickup + Authentic `mgs_accelpad` SFX!
            for &(pu, pl) in &self.boost_pads {
                if (p.u - pu).abs() < 0.0055 && (p.lane - pl).abs() < 2.8 && p.height < 1.3 {
                    let fresh = p.pad_boost_timer < 0.85;
                    p.pad_boost_timer = 1.40;
                    p.speed_mps = (p.speed_mps + 12.0).min(gear_caps[4] + boost_mps * 1.15);
                    if fresh {
                        play_swoop_oneshot("mgs_accelpad", 127);
                        play_swoop_oneshot("mgs_pwrup", 104);
                        add_shake = add_shake.max(0.42);
                        trigger_boost_ring = true;
                    }
                    callout = Some(("ACCELERATOR PAD SURGE!", [0.16, 0.98, 1.0, 1.0], 0.9));
                }
            }

            // 8. Hydraulic Jump Ramps & Crackling Plasma Mines!
            for obs in &mut self.obstacles {
                if obs.triggered {
                    continue;
                }
                if (p.u - obs.u).abs() < 0.0045 && (p.lane - obs.lane).abs() < obs.half_w {
                    if obs.is_ramp {
                        obs.triggered = true;
                        p.z_vel = 19.0;
                        p.height = p.height.max(0.2);
                        p.pad_boost_timer = 1.50;
                        p.speed_mps += 10.5;
                        add_shake = add_shake.max(0.44);
                        trigger_boost_ring = true;
                        play_swoop_oneshot("mgs_colenthrst", 124);
                        play_swoop_oneshot("mgs_pwrup", 108);
                        callout = Some(("JUMP RAMP! AIR AFTERBURNER!", [0.22, 1.0, 0.85, 1.0], 1.2));
                    } else if p.height >= 0.85 {
                        obs.triggered = true;
                        p.speed_mps += 5.0;
                        play_swoop_oneshot("mgs_pwrup_03", 92);
                        callout = Some(("CLEAN JUMP OVER PLASMA MINE!", [0.35, 1.0, 0.48, 1.0], 0.9));
                    } else {
                        obs.triggered = true;
                        p.hit_timer = 0.65;
                        if p.gear > 1 {
                            p.gear -= 1;
                        }
                        p.speed_mps = (p.speed_mps * 0.70).max(24.0);
                        p.bounce = 0.34;
                        add_shake = add_shake.max(0.85);
                        play_swoop_oneshot("mgs_bike_dmg", 127);
                        play_swoop_oneshot("mgs_turbdwn01", 118);
                        callout = Some(("PLASMA MINE HIT! GEAR DOWN!", [1.0, 0.24, 0.18, 1.0], 1.2));
                    }
                }
            }

            // 9. Advance along the 5,000 m Circuit!
            p.u += (p.speed_mps * dt) / CIRCUIT_LENGTH_M;
            if p.u >= 1.0 {
                p.u = 1.0;
                self.finished = true;
                self.best_lap_s = self.elapsed;
                let beat = self.elapsed <= self.track.target_record_s();
                self.finish_place = if beat { 1 } else { 2 };
                finish_won = beat;
            }
        }

        // Update 2 Alien Pace Rivals BEFORE checking overtake rank transitions!
        for i in 1..self.racers.len() {
            let r = &mut self.racers[i];
            let pace = r.ai_base_speed * (0.75 + 0.30 * (self.elapsed / 5.0).clamp(0.0, 1.0));
            r.speed_mps += (pace - r.speed_mps) * (2.2 * dt).min(1.0);
            r.u = (r.u + (r.speed_mps * dt) / CIRCUIT_LENGTH_M).min(1.0);
            let target_lane = ((self.elapsed * 0.8 + i as f32 * 2.4).sin()) * 4.5;
            let dl = target_lane - r.lane;
            r.lane += dl.clamp(-4.5 * dt, 4.5 * dt);
            r.roll = (dl * 0.08).clamp(-0.35, 0.35);
            r.drift_angle = (dl * 0.04).clamp(-0.18, 0.18);
            r.boosting = r.u > 0.70 || ((self.elapsed + i as f32) % 4.0) < 1.2;
        }

        // Detect live wheel-to-wheel Overtakes!
        let cur_place = self.player_place();
        if !self.finished && self.elapsed > 1.2 && cur_place < self.prev_place && self.overtake_cd <= 0.0 {
            self.overtake_cd = 1.4;
            if cur_place == 1 {
                play_swoop_oneshot("cs_swoopcheer", 104);
                play_swoop_oneshot("mgs_pwrup_03", 106);
                callout = callout.or(Some(("OVERTAKE! YOU HOLD P1 LEAD!", [1.0, 0.88, 0.24, 1.0], 1.4)));
            } else {
                play_swoop_oneshot("mgs_pwrup_03", 98);
                callout = callout.or(Some(("CLEAN OVERTAKE! UP TO P2!", [0.28, 1.0, 0.62, 1.0], 1.1)));
            }
        }
        self.prev_place = cur_place;

        if played_scrape && self.scrape_sfx_cd <= 0.0 {
            self.scrape_sfx_cd = 0.35;
            play_swoop_oneshot("mgs_bike_dmg", 86);
        }
        if trigger_boost_ring {
            self.boost_ring_t = 0.01;
        }
        self.cam_shake = self.cam_shake.max(add_shake).min(1.0);
        if let Some((txt, col, secs)) = callout {
            self.trigger_callout(txt, col, secs);
        }

        if self.finished {
            if finish_won {
                play_swoop_oneshot("cs_swoopcheer", 124);
                play_swoop_oneshot("mgs_winmatch", 118);
            } else {
                play_swoop_oneshot("cs_swoopboo", 104);
                play_swoop_oneshot("mgs_loseset", 108);
            }
        }

        // Update Live Continuous 2D LucasArts Swoop Audio Loops (Engine / Afterburner / Drift / Wind)!
        {
            let p = &self.racers[0];
            let eng_sfx = match p.gear {
                1 => "mgs_engine_01l",
                2 => "mgs_engine_02l",
                3 => "mgs_engine_03l",
                4 => "mgs_engine_04l",
                _ => "mgs_engine_05l",
            };
            let eng_pitch = (0.84 + p.rpm * 0.40 + if p.boosting { 0.10 } else { 0.0 }).clamp(0.75, 1.42);
            set_swoop_loop(SWP_CH_ENGINE, Some(eng_sfx), 96, eng_pitch);

            let turbo_on = p.boosting || p.pad_boost_timer > 0.0 || p.drift_surge_timer > 0.0;
            if turbo_on {
                let b_pitch = (0.98 + (p.gear as f32) * 0.045 + if p.drift_surge_tier == 3 { 0.12 } else { 0.0 }).clamp(0.95, 1.38);
                set_swoop_loop(SWP_CH_BOOST, Some("mgs_thrustloop01"), 122, b_pitch);
            } else {
                set_swoop_loop(SWP_CH_BOOST, None, 0, 1.0);
            }

            if p.drifting {
                let d_vol = (76.0 + p.drift_charge * 44.0).round() as u8;
                let d_pitch = 0.94 + p.drift_charge * 0.42;
                set_swoop_loop(SWP_CH_DRIFT, Some("mgs_hover_07l"), d_vol, d_pitch);
            } else {
                set_swoop_loop(SWP_CH_DRIFT, None, 0, 1.0);
            }

            let speed_kmh = p.speed_mps * 3.6;
            if speed_kmh > 240.0 || self.drafting {
                let w_norm = ((speed_kmh - 240.0) / 340.0).clamp(0.0, 1.0);
                let draft_w = if self.drafting { 28.0 * self.draft_meter } else { 0.0 };
                let w_vol = (30.0 + w_norm * 70.0 + if turbo_on { 18.0 } else { 0.0 } + draft_w).min(124.0) as u8;
                set_swoop_loop(SWP_CH_WIND, Some("mgs_wind"), w_vol, 0.92 + w_norm * 0.32 + if self.drafting { 0.14 } else { 0.0 });
            } else {
                set_swoop_loop(SWP_CH_WIND, None, 0, 1.0);
            }
        }
    }

    fn build_scene(
        &self,
        aspect: f32,
    ) -> (Uniforms3D, Vec<(MatKey, Vec<TexVert3D>)>, Vec<Vert3D>, Vec<Vert3D>, Vec<Vert2D>, (u32, u32)) {
        let bundle = track_asset_bundle(self.track);
        let mut dyn_tex = DynamicTexBatches::new();
        let mut mb = MeshBuilder::new();
        let mut add_fx = MeshBuilder::new(); // Volumetric additive plasma flames, shock-diamonds, pad rings & drift sparks!
        let has_retail_track = !bundle.track_batches.is_empty();

        // Fallback procedural tunnel ONLY when running offline tests without retail KOTOR II files!
        if !has_retail_track {
            let segs = 120usize;
            let hw = 12.0f32;
            for i in 0..segs {
                let u0 = i as f32 / segs as f32;
                let u1 = (i + 1) as f32 / segs as f32;
                let (p0, _, r0, up0, _, _) = self.track_frame(u0);
                let (p1, _, r1, up1, _, _) = self.track_frame(u1);
                mb.push_quad(p0 - r0 * hw, p0 + r0 * hw, p1 + r1 * hw, p1 - r1 * hw, [0.16, 0.30, 0.36, 0.0]);
                for &s in &[-1.0f32, 1.0] {
                    mb.push_quad(
                        p0 + r0 * (s * hw),
                        p1 + r1 * (s * hw),
                        p1 + r1 * (s * hw) + up1 * 4.0,
                        p0 + r0 * (s * hw) + up0 * 4.0,
                        [0.45, 0.48, 0.52, 0.0],
                    );
                }
            }
        }

        // 1. Real KOTOR II `mgf_acpad` Accelerator Boost Pads + Animated Scrolling Cyan Chevron Core!
        let p_u = self.racers[0].u;
        for &(pu, pl) in &self.boost_pads {
            if (pu - p_u).abs() > 0.28 {
                continue;
            }
            let (p0, fwd, r0, u0, _, _) = self.track_frame(pu);
            let basis = Mat4::from_cols(r0.extend(0.0), u0.extend(0.0), (-fwd).extend(0.0), Vec4::W);
            let pad_xf = Mat4::from_translation(p0 + r0 * pl + u0 * 0.06) * basis;
            if !bundle.acpad.batches.is_empty() {
                dyn_tex.append_model(&bundle.acpad, pad_xf, None, 0.0);
            }
            // Crisp scrolling energy chevron ribbon recessed right inside the pad deck!
            let center = p0 + r0 * pl + u0 * 0.24;
            let hw = 1.65f32;
            let hl = 5.4f32;
            mb.push_quad_uv(
                center - r0 * hw - fwd * hl,
                center + r0 * hw - fwd * hl,
                center + r0 * hw + fwd * hl,
                center - r0 * hw + fwd * hl,
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [0.0, 1.0],
                [0.12, 0.96, 1.0, 6.0],
            );
            // Rising additive cyan energy pulse discs above every `mgf_acpad` (just like KOTOR II!)
            for k in 0..3 {
                let ph = (self.elapsed * 2.4 + k as f32 * 0.333).fract();
                let rc = center + u0 * (0.35 + ph * 2.2) + fwd * ((ph - 0.5) * 4.5);
                let sz = 1.65 * (1.0 - ph * 0.38);
                let fade = (1.0 - ph) * 0.85;
                add_fx.push_quad_uv(
                    rc - r0 * sz - fwd * sz,
                    rc + r0 * sz - fwd * sz,
                    rc + r0 * sz + fwd * sz,
                    rc - r0 * sz + fwd * sz,
                    [0.0, 0.0],
                    [1.0, 0.0],
                    [1.0, 1.0],
                    [0.0, 1.0],
                    [0.16 * fade, 0.88 * fade, 1.0 * fade, 10.0],
                );
            }
        }

        // 2. Riveted Hydraulic Jump Ramps (Mat 7) & Crackling High-Voltage Plasma Barrier Mines (Mat 8)!
        for obs in &self.obstacles {
            if (obs.u - p_u).abs() > 0.28 {
                continue;
            }
            let (p0, fwd, r0, u0, _, _) = self.track_frame(obs.u);
            let rot = Mat4::from_cols(r0.extend(0.0), u0.extend(0.0), (-fwd).extend(0.0), Vec4::W);
            let base = p0 + r0 * obs.lane;
            let hw = obs.half_w * 0.94;
            if obs.is_ramp {
                let a = base - r0 * hw - fwd * 4.8 + u0 * 0.08;
                let b = base + r0 * hw - fwd * 4.8 + u0 * 0.08;
                let c = base + r0 * hw + fwd * 4.8 + u0 * 2.15;
                let d = base - r0 * hw + fwd * 4.8 + u0 * 2.15;
                mb.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.20, 0.98, 0.76, 7.0]);
                mb.push_tri(a, d, base - r0 * hw + fwd * 4.8 + u0 * 0.05, [0.28, 0.32, 0.36, 0.0]);
                mb.push_tri(b, base + r0 * hw + fwd * 4.8 + u0 * 0.05, c, [0.28, 0.32, 0.36, 0.0]);
                // Back support girder & blazing cyan/gold launch lip!
                mb.push_quad(
                    base - r0 * hw + fwd * 4.8 + u0 * 0.05,
                    base + r0 * hw + fwd * 4.8 + u0 * 0.05,
                    c,
                    d,
                    [0.22, 0.26, 0.30, 0.0],
                );
                let lip = Mat4::from_translation(base + u0 * 2.18 + fwd * 4.8) * rot;
                mb.push_box(lip, Vec3::new(hw, 0.16, 0.24), [1.0, 0.90, 0.24, 1.0]);
            } else {
                // Double-sided crackling plasma barrier stretched between armored industrial pylons!
                let a = base - r0 * hw + u0 * 0.22;
                let b = base + r0 * hw + u0 * 0.22;
                let c = base + r0 * hw + u0 * 1.32;
                let d = base - r0 * hw + u0 * 1.32;
                mb.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [1.0, 0.20, 0.12, 8.0]);
                for &sx in &[-hw, hw] {
                    let post = Mat4::from_translation(base + r0 * sx + u0 * 0.95) * rot;
                    mb.push_box(post, Vec3::new(0.42, 0.96, 0.56), [0.26, 0.30, 0.36, 0.0]);
                    let cap = Mat4::from_translation(base + r0 * sx + u0 * 2.02) * rot;
                    mb.push_box(cap, Vec3::new(0.28, 0.20, 0.28), [1.0, 0.22, 0.12, 1.0]);
                }
            }
        }

        // 3. FULL-REAL TEXTURED KOTOR II SWOOP BIKES WITH PILOT + BLAZING TRIPLE AFTERBURNERS & SPARKS!
        for (idx, r) in self.racers.iter().enumerate() {
            let xf = self.bike_world_transform(r, idx);
            let bike_model: Option<&BakedTexturedModel> = if !bundle.bikes.is_empty() {
                let bi = if idx == 0 {
                    match self.build.chassis {
                        2 => 2, // v_superbike (Corellian Grand Prix!)
                        1 => 1, // v_supertrike02 (Aratech 74-Z Interceptor!)
                        _ => 0, // v_supertrike01 (Iconic KOTOR II Telos Super-Swoop with pilot!)
                    }
                } else if idx % 2 == 1 {
                    3 // v_supertrike03 (Rival armored swoop!)
                } else {
                    2 // v_superbike (Champion rival!)
                };
                bundle.bikes.get(bi).filter(|m| !m.batches.is_empty()).or_else(|| bundle.bikes.first())
            } else {
                None
            };

            let livery_amt = if idx == 0 && self.build.paint > 0 { 0.30 } else { 0.0 };
            if let Some(bm) = bike_model
                && !bm.batches.is_empty()
            {
                dyn_tex.append_model(bm, xf, Some(r.livery), livery_amt);

                // VOLUMETRIC SHOCK-DIAMOND TRIPLE AFTERBURNER PLASMA JETS!
                // Anchored directly inside the real central jet bell & twin rear nacelle exits!
                let super_burn = r.boosting || r.drift_surge_timer > 0.0 || r.pad_boost_timer > 0.0;
                let pulse = 0.90 + 0.16 * (self.elapsed * 48.0 + idx as f32).sin();
                let rev_scale = if idx == 0 && self.countdown_s > 0.0 {
                    0.75 + self.launch_rev * 1.45
                } else {
                    1.0
                };
                let base_len = (if super_burn {
                    if r.drift_surge_tier == 3 { 5.4 } else { 4.8 }
                } else {
                    1.65 + (r.gear as f32) * 0.30
                }) * rev_scale;
                let flame_col = if r.drift_surge_timer > 0.0 && r.drift_surge_tier == 3 {
                    [1.15, 0.30, 1.55] // Electric Violet HYPER-DRIFT Overdrive plasma!
                } else if r.boosting || r.pad_boost_timer > 0.0 {
                    [0.18, 0.82, 1.35] // Blinding electric ion-cyan afterburner!
                } else if r.drift_surge_timer > 0.0 {
                    [1.35, 0.72, 0.12] // Blazing solar-gold drift afterburner!
                } else {
                    [1.30, 0.42, 0.08] // Roaring molten jet turbine orange!
                };
                for &(nozzle, nrad) in &bm.nozzles {
                    let len = base_len * nrad * pulse;
                    let rad = (if super_burn { 0.48 } else { 0.32 }) * nrad;
                    // 1. Blinding white-hot throat glow disc seated right inside the engine nozzle bell!
                    let disc_r = rad * 1.15;
                    let d0 = xf.transform_point3(nozzle + Vec3::new(-disc_r, -disc_r, 0.04));
                    let d1 = xf.transform_point3(nozzle + Vec3::new(disc_r, -disc_r, 0.04));
                    let d2 = xf.transform_point3(nozzle + Vec3::new(disc_r, disc_r, 0.04));
                    let d3 = xf.transform_point3(nozzle + Vec3::new(-disc_r, disc_r, 0.04));
                    add_fx.push_quad_uv(
                        d0, d1, d2, d3,
                        [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0],
                        [flame_col[0] * 1.1, flame_col[1] * 1.1, flame_col[2] * 1.1, 10.0],
                    );
                    // 2. Four crossed volumetric shock-diamond plasma ribbons shooting straight aft (+Z)!
                    for &ang in &[0.0f32, PI * 0.25, PI * 0.50, PI * 0.75] {
                        let (s, c) = ang.sin_cos();
                        let side = Vec3::new(c * rad, s * rad, 0.0);
                        let tip = side * 0.14;
                        let q0 = xf.transform_point3(nozzle - side);
                        let q1 = xf.transform_point3(nozzle + side);
                        let q2 = xf.transform_point3(nozzle + tip + Vec3::new(0.0, 0.0, len));
                        let q3 = xf.transform_point3(nozzle - tip + Vec3::new(0.0, 0.0, len));
                        add_fx.push_quad_uv(
                            q0, q1, q2, q3,
                            [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0],
                            [flame_col[0], flame_col[1], flame_col[2], 9.0],
                        );
                    }
                }
            } else {
                // Offline unit-test fallback silhouette (`-Z` forward!)
                mb.push_wedge(
                    xf * Mat4::from_rotation_y(PI),
                    0.75,
                    0.42,
                    2.6,
                    [r.livery[0], r.livery[1], r.livery[2], 0.0],
                );
            }

            // Razor-thin Volumetric Additive 3-Tier Drift (Cyan/Gold/Violet) & Separate Wall-Scrape Sparks!
            if r.drifting {
                let spark_side = -r.drift_angle.signum() * 1.32;
                let spark_cnt = 12 + (r.drift_tier as usize) * 3;
                for s in 0..spark_cnt {
                    let phase = (self.elapsed * 21.0 + s as f32 * 0.59).fract();
                    let spread_x = ((s as f32 * 37.3 + self.elapsed * 7.0).sin()) * 0.72;
                    let spread_y = ((s as f32 * 53.7 + self.elapsed * 11.0).cos()).abs() * 0.42;
                    let origin = Vec3::new(
                        spark_side + spread_x * phase,
                        0.18 + spread_y * phase,
                        1.10 + phase * 2.1,
                    );
                    let fade = (1.0 - phase).powf(1.25);
                    let scol = match r.drift_tier {
                        3 => {
                            if s % 2 == 0 {
                                [1.75 * fade, 0.42 * fade, 2.2 * fade, 9.0]
                            } else {
                                [1.10 * fade, 0.85 * fade, 2.2 * fade, 9.0]
                            }
                        }
                        2 => {
                            if s % 2 == 0 {
                                [1.95 * fade, 1.35 * fade, 0.28 * fade, 9.0]
                            } else {
                                [1.75 * fade, 0.75 * fade, 0.14 * fade, 9.0]
                            }
                        }
                        1 => {
                            if s % 2 == 0 {
                                [0.35 * fade, 1.55 * fade, 2.0 * fade, 9.0]
                            } else {
                                [0.95 * fade, 1.75 * fade, 2.0 * fade, 9.0]
                            }
                        }
                        _ => [1.5 * fade, 0.95 * fade, 0.35 * fade, 9.0],
                    };
                    let slen = 0.70 + phase * 1.25;
                    let sw = 0.048 * (1.0 - phase * 0.35);
                    for &ang in &[0.0f32, PI * 0.5] {
                        let (sa, ca) = ang.sin_cos();
                        let side = Vec3::new(ca * sw, sa * sw, 0.0);
                        let p0 = xf.transform_point3(origin - side);
                        let p1 = xf.transform_point3(origin + side);
                        let p2 = xf.transform_point3(origin + side * 0.2 + Vec3::new(spread_x * 0.25, 0.0, slen));
                        let p3 = xf.transform_point3(origin - side * 0.2 + Vec3::new(spread_x * 0.25, 0.0, slen));
                        add_fx.push_quad_uv(p0, p1, p2, p3, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], scol);
                    }
                }
            }
            if r.scrape_timer > 0.0 {
                let spark_side = r.lane.signum() * 1.55;
                for s in 0..10 {
                    let phase = (self.elapsed * 24.0 + s as f32 * 0.67).fract();
                    let spread_x = ((s as f32 * 41.3 + self.elapsed * 9.0).sin()) * 0.55;
                    let spread_y = ((s as f32 * 59.1 + self.elapsed * 13.0).cos()).abs() * 0.48;
                    let origin = Vec3::new(
                        spark_side + spread_x * phase,
                        0.28 + spread_y * phase,
                        0.95 + phase * 1.8,
                    );
                    let fade = (1.0 - phase).powf(1.3);
                    let scol = if s % 2 == 0 {
                        [1.8 * fade, 1.15 * fade, 0.28 * fade, 9.0]
                    } else {
                        [1.6 * fade, 0.55 * fade, 0.14 * fade, 9.0]
                    };
                    let slen = 0.60 + phase * 1.05;
                    let sw = 0.038 * (1.0 - phase * 0.4);
                    for &ang in &[0.0f32, PI * 0.5] {
                        let (sa, ca) = ang.sin_cos();
                        let side = Vec3::new(ca * sw, sa * sw, 0.0);
                        let p0 = xf.transform_point3(origin - side);
                        let p1 = xf.transform_point3(origin + side);
                        let p2 = xf.transform_point3(origin + side * 0.2 + Vec3::new(spread_x * 0.25, 0.0, slen));
                        let p3 = xf.transform_point3(origin - side * 0.2 + Vec3::new(spread_x * 0.25, 0.0, slen));
                        add_fx.push_quad_uv(p0, p1, p2, p3, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], scol);
                    }
                }
            }
        }

        // Twin Volumetric Cyan Slipstream Aero-Ribbons pulling from targeted rival's wake into the player!
        if self.drafting
            && let Some(tidx) = self.draft_target_idx
            && let Some(rival) = self.racers.get(tidx)
        {
            let p_xf = self.bike_world_transform(&self.racers[0], 0);
            let r_xf = self.bike_world_transform(rival, tidx);
            let glow = 0.45 + 0.55 * self.draft_meter;
            for &sx in &[-1.15f32, 1.15] {
                let start = r_xf.transform_point3(Vec3::new(sx, 0.65, 2.8));
                let end = p_xf.transform_point3(Vec3::new(sx * 0.68, 0.55, -2.4));
                let w = 0.14;
                let up_v = Vec3::Y * w;
                add_fx.push_quad_uv(
                    start - up_v,
                    start + up_v,
                    end + up_v,
                    end - up_v,
                    [0.0, 0.0],
                    [1.0, 0.0],
                    [1.0, 1.0],
                    [0.0, 1.0],
                    [0.24 * glow, 0.92 * glow, 1.35 * glow, 9.0],
                );
            }
        }

        // Aggressive Hardcore Chase Camera (low, tight, commanding Podracer framing!)
        let p = &self.racers[0];
        let (p0, fwd, right, up, _, _) = self.track_frame(p.u);
        let bike_pos = p0 + right * p.lane + up * (1.08 + p.height * 0.82);
        let turbo_on = p.boosting || p.drift_surge_timer > 0.0 || p.pad_boost_timer > 0.0;
        let speed_ratio = ((self.player_speed_kmh() - 120.0) / 480.0).clamp(0.0, 1.0);
        let vib = if turbo_on { 0.032 } else { 0.008 * speed_ratio };
        let shake_amp = self.cam_shake * 0.18 + vib;
        let shake_vec = right * ((self.elapsed * 58.0).sin() * shake_amp)
            + up * ((self.elapsed * 71.0 + 1.3).cos() * shake_amp * 0.75);

        let cam_back = if turbo_on { 6.5 } else { 5.5 + speed_ratio * 0.45 };
        // Camera swings smoothly outside the tail during a powerslide so the sideways drift silhouette pops!
        let cam_pos = bike_pos - fwd * cam_back + up * (1.88 + p.height * 0.18) + right * (-p.drift_angle * 1.9) + shake_vec;
        let cam_target = bike_pos + fwd * 28.0 + up * 0.68 + right * (p.drift_angle * 2.4);
        let cam_up = (up + right * (p.roll * 0.13)).normalize();
        let fov_deg: f32 = if turbo_on { 76.0 } else { 62.0 + speed_ratio * 8.0 };
        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.25, 2200.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, cam_up);

        let (sky_top, sky_hor, sky_acc, theme_id) = match self.track {
            SwoopTrack::TelosOrbital => ([0.01, 0.03, 0.07, 1.0], [0.06, 0.16, 0.24, 1.0], [0.22, 0.88, 1.0, 1.0], 0.0),
            SwoopTrack::DantooineTriOval => ([0.14, 0.24, 0.44, 1.0], [0.76, 0.54, 0.30, 1.0], [1.0, 0.74, 0.26, 1.0], 1.0),
            SwoopTrack::OnderonColiseum => ([0.12, 0.08, 0.22, 1.0], [0.68, 0.44, 0.34, 1.0], [1.0, 0.62, 0.24, 1.0], 2.0),
            SwoopTrack::NarShaddaaGrandPrix => ([0.02, 0.02, 0.08, 1.0], [0.16, 0.07, 0.24, 1.0], [1.0, 0.28, 0.62, 1.0], 3.0),
        };

        let bike_light_pos = (bike_pos - fwd * 1.8 + up * 0.4)
            .extend(if turbo_on { 2.4 } else { 0.85 + (p.gear as f32) * 0.12 })
            .to_array();
        let bike_light_col = if p.drift_surge_timer > 0.0 && p.drift_surge_tier == 3 {
            [0.82, 0.34, 1.0, 1.0]
        } else if p.boosting || p.pad_boost_timer > 0.0 {
            [0.24, 0.94, 1.0, 1.0]
        } else if p.drift_surge_timer > 0.0 {
            [1.0, 0.78, 0.22, 1.0]
        } else {
            [1.0, 0.50, 0.18, 1.0]
        };

        let vp = proj * view;
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: Vec3::new(0.32, 0.90, 0.28).normalize().extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 0.0, if turbo_on { 1.0 } else { 0.0 }, theme_id],
            bike_light_pos,
            bike_light_col,
        };

        // --- Sleek Standalone-Game Racing HUD + 3D Rival Tags + Holographic Minimap (1280x720) ---
        let mut hud = Hud2D::new(1280, 720);

        // 1. 3D Projected Overhead Rival Name & Distance Tags!
        if !self.finished {
            for (idx, r) in self.racers.iter().enumerate().skip(1) {
                let dm = (r.u - p.u) * CIRCUIT_LENGTH_M;
                if dm < 4.0 || dm > 280.0 {
                    continue;
                }
                let r_xf = self.bike_world_transform(r, idx);
                let tag_world = r_xf.transform_point3(Vec3::new(0.0, 2.75, 0.0));
                let clip = vp * tag_world.extend(1.0);
                if clip.w > 1.0 {
                    let nx = clip.x / clip.w;
                    let ny = clip.y / clip.w;
                    if nx.abs() < 0.92 && ny.abs() < 0.88 {
                        let sx = (nx * 0.5 + 0.5) * 1280.0;
                        let sy = (0.5 - ny * 0.5) * 720.0;
                        let is_draft = self.draft_target_idx == Some(idx);
                        let label = if is_draft {
                            format!("DRAFT! {} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        } else {
                            format!("{} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        };
                        let bw = (label.len() as f32 * 6.0 * 1.3 + 16.0).max(96.0);
                        let bx = sx - bw * 0.5;
                        let by = (sy - 26.0).max(104.0);
                        let border = if is_draft {
                            [0.24, 1.0, 1.0, 0.98]
                        } else if idx == 2 {
                            [1.0, 0.84, 0.24, 0.90]
                        } else {
                            [1.0, 0.58, 0.22, 0.88]
                        };
                        hud.rect(bx, by, bw, 20.0, [0.02, 0.04, 0.09, 0.80]);
                        hud.rect_outline(bx, by, bw, 20.0, 1.5, border);
                        hud.text_centered(sx, by + 5.5, 1.3, border, &label);
                        // Tiny chevron tick pointing straight down at the rival bike!
                        hud.rect(sx - 2.0, by + 20.0, 4.0, 5.0, border);
                    }
                }
            }
        }

        // 2. Razor-thin Radial Hyperspace Speed-Lines strictly around the outer viewport perimeter!
        let streak_strength = ((self.player_speed_kmh() - 280.0) / 280.0).clamp(0.0, 1.0)
            + if turbo_on { 0.45 } else { 0.0 }
            + if self.drafting { 0.22 * self.draft_meter } else { 0.0 };
        if streak_strength > 0.10 && !self.finished && self.countdown_s <= 0.0 {
            let n_lines = if turbo_on { 26 } else { 14 };
            let alpha_base = (streak_strength * 0.26).min(0.36);
            let streak_col = if p.drift_surge_timer > 0.0 && p.drift_surge_tier == 3 {
                [0.86, 0.46, 1.0, alpha_base]
            } else if p.boosting || p.pad_boost_timer > 0.0 {
                [0.45, 0.96, 1.0, alpha_base]
            } else if p.drift_surge_timer > 0.0 {
                [1.0, 0.84, 0.35, alpha_base]
            } else {
                [0.88, 0.96, 1.0, alpha_base * 0.65]
            };
            for i in 0..n_lines {
                let fi = i as f32;
                let ang = (fi / n_lines as f32) * TAU + (fi * 17.3).sin() * 0.10;
                let cycle = (self.elapsed * (3.6 + (i % 5) as f32 * 0.55) + fi * 0.37).fract();
                let r_inner = 420.0 + cycle * 210.0;
                let r_outer = r_inner + 90.0 + streak_strength * 130.0;
                let dir = (ang.cos(), ang.sin() * 0.60);
                let perp = (-dir.1, dir.0);
                let w_in = 0.45;
                let w_out = 1.45 + streak_strength * 0.65;
                let cx = 640.0;
                let cy = 360.0;
                let p0 = (cx + dir.0 * r_inner - perp.0 * w_in, cy + dir.1 * r_inner - perp.1 * w_in);
                let p1 = (cx + dir.0 * r_inner + perp.0 * w_in, cy + dir.1 * r_inner + perp.1 * w_in);
                let p2 = (cx + dir.0 * r_outer + perp.0 * w_out, cy + dir.1 * r_outer + perp.1 * w_out);
                let p3 = (cx + dir.0 * r_outer - perp.0 * w_out, cy + dir.1 * r_outer - perp.1 * w_out);
                hud.quad_px(p0, p1, p2, p3, [streak_col[0], streak_col[1], streak_col[2], 0.0], streak_col);
            }
        }

        // 3. Top-Left Live Position Badge (`P1/3`) + Record Split Pace Delta (`-1.24S` / `+0.62S`)!
        let place = self.player_place();
        let rec = self.prev_best_s.map_or(self.track.target_record_s(), |b| b.min(self.track.target_record_s()));
        hud.rect(18.0, 10.0, 240.0, 88.0, [0.02, 0.04, 0.08, 0.82]);
        let pos_border = if self.drafting {
            [0.24, 1.0, 1.0, 0.98]
        } else if place == 1 {
            [1.0, 0.84, 0.24, 0.92]
        } else {
            [0.20, 0.78, 0.96, 0.85]
        };
        hud.rect_outline(18.0, 10.0, 240.0, 88.0, 2.0, pos_border);
        let pcol = match place {
            1 => [1.0, 0.88, 0.26, 1.0],
            2 => [0.34, 0.94, 1.0, 1.0],
            _ => [1.0, 0.62, 0.24, 1.0],
        };
        hud.text(32.0, 20.0, 4.4, pcol, &format!("P{place}"));
        hud.text(90.0, 34.0, 2.1, [0.70, 0.82, 0.90, 0.95], "/3");
        if p.u > 0.035 && self.countdown_s <= 0.0 {
            let delta = self.elapsed - rec * p.u;
            let (dtxt, dcol) = if delta <= 0.0 {
                (format!("{:+.2}S", delta), [0.24, 1.0, 0.48, 1.0])
            } else {
                (format!("+{:.2}S", delta), [1.0, 0.42, 0.24, 1.0])
            };
            hud.text(134.0, 22.0, 2.1, dcol, &dtxt);
            hud.text(134.0, 44.0, 1.3, [0.74, 0.86, 0.94, 0.92], "VS RECORD");
        } else {
            hud.text(134.0, 26.0, 1.5, [0.78, 0.90, 0.98, 0.95], "1-LAP TIMED");
            hud.text(134.0, 44.0, 1.3, [1.0, 0.84, 0.28, 0.95], "GRID LAUNCH");
        }
        let sub_status = if self.drafting {
            ("SLIPSTREAM DRAFT!!", [0.24, 1.0, 1.0, 1.0])
        } else {
            let ch = match self.build.chassis {
                1 => "ARATECH 74-Z",
                2 => "ZEPHYR-G GP",
                _ => "MOBQUET FLARE-S",
            };
            (ch, [0.76, 0.86, 0.94, 0.92])
        };
        hud.text(32.0, 72.0, 1.45, sub_status.1, sub_status.0);

        // 4. Top-Center 1-Lap Timed Stopwatch & Track Progress Banner
        hud.rect(280.0, 10.0, 720.0, 68.0, [0.02, 0.04, 0.08, 0.80]);
        hud.rect_outline(
            280.0,
            10.0,
            720.0,
            68.0,
            2.0,
            if turbo_on { [0.24, 1.0, 1.0, 0.96] } else { [0.18, 0.78, 0.98, 0.85] },
        );
        hud.text_centered(640.0, 16.0, 1.9, [1.0, 0.86, 0.26, 1.0], self.track.display_name());
        let mins = (self.elapsed / 60.0).floor() as u32;
        let secs = self.elapsed % 60.0;
        let rec_tag = if self.prev_best_s.is_some_and(|b| b <= self.track.target_record_s()) { "YOUR #1" } else { "RECORD" };
        let stats = format!(
            "TIME {:01}:{:05.2}   {rec_tag} {}   {:02.0}%",
            mins,
            secs,
            SwoopTrack::format_time(rec),
            self.player_progress() * 100.0
        );
        hud.text_centered(640.0, 37.0, 2.0, [0.90, 0.98, 1.0, 1.0], &stats);
        hud.rect(320.0, 58.0, 640.0, 9.0, [0.08, 0.11, 0.16, 0.95]);
        hud.rect(320.0, 58.0, 640.0 * self.player_progress(), 9.0, if turbo_on { [0.28, 1.0, 0.92, 1.0] } else { [0.18, 0.90, 1.0, 1.0] });
        hud.rect(320.0 + 640.0 * 0.42, 56.0, 3.0, 13.0, [1.0, 0.72, 0.18, 1.0]);
        hud.rect(320.0 + 640.0 * 0.74, 56.0, 3.0, 13.0, [1.0, 0.72, 0.18, 1.0]);
        hud.rect(410.0, 79.0, 460.0, 20.0, [0.02, 0.04, 0.09, 0.76]);
        hud.text_centered(640.0, 83.0, 1.5, [0.80, 0.94, 1.0, 1.0], self.sector_name(p.u));

        // 5. Center 3-2-1-GO Starting Tree & Turbo Launch Rev Meter (during countdown or GO flash!)
        if self.countdown_s > 0.0 || self.go_flash_t > 0.0 {
            let is_go = self.countdown_s <= 0.0;
            let lit_lights = if is_go {
                3u8
            } else if self.countdown_s > 1.65 {
                1
            } else if self.countdown_s > 0.82 {
                2
            } else {
                3
            };
            hud.rect(450.0, 134.0, 380.0, 134.0, [0.02, 0.04, 0.09, 0.88]);
            hud.rect_outline(
                450.0,
                134.0,
                380.0,
                134.0,
                2.5,
                if is_go { [0.24, 1.0, 0.46, 1.0] } else { [1.0, 0.74, 0.20, 0.95] },
            );
            for li in 0..3u8 {
                let lx = 516.0 + (li as f32) * 96.0;
                let ly = 150.0;
                let col = if is_go {
                    [0.24, 1.0, 0.46, 1.0]
                } else if li < lit_lights {
                    if li == 2 { [1.0, 0.78, 0.16, 1.0] } else { [1.0, 0.20, 0.18, 1.0] }
                } else {
                    [0.14, 0.16, 0.22, 0.92]
                };
                hud.rect(lx, ly, 56.0, 26.0, col);
                hud.rect_outline(lx, ly, 56.0, 26.0, 2.0, [0.85, 0.92, 0.98, 0.65]);
            }
            let big_txt = if is_go {
                "GO!! FULL BURN!!"
            } else if self.countdown_s > 1.65 {
                "3 - ARM TURBINES"
            } else if self.countdown_s > 0.82 {
                "2 - REV TO GREEN ZONE!"
            } else {
                "1 - READY TO LAUNCH!"
            };
            hud.text_centered(
                640.0,
                186.0,
                1.9,
                if is_go { [0.28, 1.0, 0.54, 1.0] } else { [1.0, 0.88, 0.26, 1.0] },
                big_txt,
            );
            if !is_go {
                // Turbo Launch Rev Sweet-Spot Bar!
                hud.rect(480.0, 214.0, 320.0, 18.0, [0.08, 0.10, 0.16, 0.95]);
                hud.rect(480.0 + 320.0 * 0.68, 214.0, 320.0 * 0.25, 18.0, [0.12, 0.48, 0.20, 0.92]);
                let rev_c = if self.launch_rev > 0.93 {
                    [1.0, 0.22, 0.18, 1.0]
                } else if self.launch_rev >= 0.68 {
                    [0.24, 1.0, 0.48, 1.0]
                } else {
                    [0.22, 0.88, 1.0, 1.0]
                };
                hud.rect(480.0, 214.0, 320.0 * self.launch_rev.clamp(0.0, 1.0), 18.0, rev_c);
                hud.text_centered(640.0, 240.0, 1.25, [0.76, 0.92, 1.0, 0.96], "HOLD [W / RT] IN GREEN ZONE FOR TURBO LAUNCH!");
            }
        } else if self.callout_timer > 0.0 {
            // Action Callout Banner
            hud.rect(400.0, 106.0, 480.0, 28.0, [0.04, 0.07, 0.13, 0.86]);
            hud.rect_outline(400.0, 106.0, 480.0, 28.0, 2.0, self.callout_col);
            hud.text_centered(640.0, 113.0, 1.9, self.callout_col, self.callout_text);
        }

        // 6. Bottom-Left Holographic 2D Circuit Minimap (Drag Strip -> 180-deg Hairpin -> S-Chicane!)
        if !self.finished {
            let (mx, my, mw, mh) = (18.0f32, 492.0f32, 168.0f32, 164.0f32);
            hud.rect(mx, my, mw, mh, [0.02, 0.04, 0.09, 0.80]);
            hud.rect_outline(mx, my, mw, mh, 1.5, [0.20, 0.76, 0.96, 0.80]);
            hud.text(mx + 10.0, my + 7.0, 1.35, [0.68, 0.92, 1.0, 0.95], "CIRCUIT MAP");
            let samples = 48usize;
            let mut pts_xz = Vec::with_capacity(samples + 1);
            let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
            let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
            for i in 0..=samples {
                let u = i as f32 / samples as f32;
                let v = sample_circuit_pos(self.track, u);
                // Flip X so RIGHT turn curves visually RIGHT on the top-down radar!
                let rx = -v.x;
                let rz = v.z;
                min_x = min_x.min(rx);
                max_x = max_x.max(rx);
                min_z = min_z.min(rz);
                max_z = max_z.max(rz);
                pts_xz.push((rx, rz, u));
            }
            let span_x = (max_x - min_x).max(1.0);
            let span_z = (max_z - min_z).max(1.0);
            let inner_w = mw - 30.0;
            let inner_h = mh - 38.0;
            let scale = (inner_w / span_x).min(inner_h / span_z);
            let ox = mx + mw * 0.5 - ((min_x + max_x) * 0.5) * scale;
            let oy = my + 24.0 + inner_h * 0.5 + ((min_z + max_z) * 0.5) * scale;
            let map_pt = |x: f32, z: f32| -> (f32, f32) { (ox + x * scale, oy - z * scale) };

            for i in 0..samples {
                let a = map_pt(pts_xz[i].0, pts_xz[i].1);
                let b = map_pt(pts_xz[i + 1].0, pts_xz[i + 1].1);
                let seg_u = pts_xz[i].2;
                let line_col = if (0.42..=0.74).contains(&seg_u) {
                    [1.0, 0.78, 0.22, 0.92] // Highlighted gold banked hairpin!
                } else {
                    [0.24, 0.86, 1.0, 0.88]
                };
                hud.line_px(a, b, 3.0, [0.05, 0.14, 0.20, 0.90]);
                hud.line_px(a, b, 1.4, line_col);
            }
            // Start & Finish ticks
            let sp = map_pt(pts_xz[0].0, pts_xz[0].1);
            hud.rect(sp.0 - 5.0, sp.1 - 2.0, 10.0, 4.0, [0.24, 1.0, 0.48, 1.0]);
            let fp = map_pt(pts_xz[samples].0, pts_xz[samples].1);
            hud.rect(fp.0 - 5.0, fp.1 - 2.0, 10.0, 4.0, [1.0, 0.92, 0.30, 1.0]);

            // Rival dots
            for (idx, r) in self.racers.iter().enumerate().skip(1) {
                let v = sample_circuit_pos(self.track, r.u);
                let rp = map_pt(-v.x, v.z);
                let rc = if idx == 2 { [1.0, 0.82, 0.22, 1.0] } else { [1.0, 0.48, 0.16, 1.0] };
                hud.rect(rp.0 - 3.5, rp.1 - 3.5, 7.0, 7.0, rc);
            }
            // Player live glowing marker on top!
            let pv = sample_circuit_pos(self.track, p.u);
            let pp = map_pt(-pv.x, pv.z);
            hud.rect(pp.0 - 5.0, pp.1 - 5.0, 10.0, 10.0, [1.0, 1.0, 1.0, 1.0]);
            hud.rect(pp.0 - 3.5, pp.1 - 3.5, 7.0, 7.0, [0.16, 0.98, 1.0, 1.0]);
        }

        // 7. Bottom-right Cockpit Cluster: GEAR + SPEED + Segmented RPM Tach + 3-Tier Drift + Boost Core Heat!
        hud.rect(898.0, 520.0, 358.0, 182.0, [0.02, 0.04, 0.08, 0.84]);
        hud.rect_outline(
            898.0,
            520.0,
            358.0,
            182.0,
            2.0,
            if p.drift_surge_tier == 3 {
                [0.84, 0.38, 1.0, 1.0]
            } else if turbo_on {
                [0.26, 1.0, 0.96, 1.0]
            } else {
                [0.18, 0.82, 1.0, 0.85]
            },
        );
        let gtxt = format!("G{}", p.gear);
        let gcol = if p.gear == 5 { [0.24, 1.0, 0.48, 1.0] } else { [1.0, 0.84, 0.22, 1.0] };
        hud.text(916.0, 534.0, 4.4, gcol, &gtxt);
        let spd = format!("{:03.0} KM/H", self.player_speed_kmh());
        hud.text(994.0, 540.0, 3.4, if turbo_on { [0.36, 1.0, 0.92, 1.0] } else { [0.22, 0.94, 1.0, 1.0] }, &spd);

        let in_shift_zone = p.gear < 5 && p.rpm >= 0.72 && self.countdown_s <= 0.0;
        hud.text(
            916.0,
            584.0,
            1.5,
            if in_shift_zone { [0.24, 1.0, 0.42, 1.0] } else if turbo_on { [0.26, 1.0, 0.96, 1.0] } else { [0.76, 0.86, 0.94, 1.0] },
            if in_shift_zone {
                "SHIFT UP NOW! [E / RB / LMB]"
            } else if p.drift_surge_tier == 3 {
                "HYPER-DRIFT OVERDRIVE!!"
            } else if turbo_on {
                "AFTERBURNER ENGAGED!"
            } else if p.gear == 5 {
                "TOP GEAR 5 - FULL BURN!"
            } else {
                "RPM TACHOMETER"
            },
        );
        hud.rect(916.0, 600.0, 320.0, 16.0, [0.08, 0.10, 0.15, 0.95]);
        hud.rect(916.0 + 320.0 * 0.72, 600.0, 320.0 * 0.24, 16.0, [0.12, 0.42, 0.18, 0.90]);
        let rpm_col = if p.rpm > 0.95 {
            [1.0, 0.22, 0.18, 1.0]
        } else if p.rpm >= 0.72 {
            [0.24, 1.0, 0.44, 1.0]
        } else {
            [0.20, 0.88, 1.0, 1.0]
        };
        hud.rect(916.0, 600.0, 320.0 * p.rpm.clamp(0.0, 1.0), 16.0, rpm_col);

        let (drift_lbl, drift_col) = match p.drift_tier {
            3 => ("TIER 3 HYPER-DRIFT READY!!", [0.84, 0.40, 1.0, 1.0]),
            2 => ("TIER 2 GOLD DRIFT SURGE!", [1.0, 0.80, 0.20, 1.0]),
            1 => ("TIER 1 CYAN DRIFT BOOST!", [0.24, 0.96, 1.0, 1.0]),
            _ => (
                if p.drifting { "POWERSLIDE - CHARGING TIER 1.." } else { "3-TIER DRIFT CHARGE" },
                [0.86, 0.78, 0.42, 1.0],
            ),
        };
        hud.text(916.0, 624.0, 1.4, drift_col, drift_lbl);
        hud.rect(916.0, 639.0, 320.0, 12.0, [0.08, 0.10, 0.15, 0.95]);
        hud.rect(916.0, 639.0, 320.0 * p.drift_charge.clamp(0.0, 1.0), 12.0, drift_col);
        // Tick notches at Tier 1 (0.35), Tier 2 (0.70), and Tier 3 (0.95)!
        for &tk in &[0.35f32, 0.70, 0.95] {
            hud.rect(916.0 + 320.0 * tk, 638.0, 2.0, 14.0, [0.95, 0.98, 1.0, 0.75]);
        }

        hud.text(
            916.0,
            658.0,
            1.4,
            if p.overheated { [1.0, 0.24, 0.20, 1.0] } else { [0.76, 0.84, 0.92, 1.0] },
            if p.overheated { "CORE OVERHEAT!" } else { "AFTERBURNER CORE HEAT" },
        );
        hud.rect(916.0, 673.0, 320.0, 12.0, [0.08, 0.10, 0.15, 0.95]);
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
        hud.rect(18.0, 664.0, 856.0, 36.0, [0.02, 0.04, 0.08, 0.78]);
        hud.rect_outline(18.0, 664.0, 856.0, 36.0, 1.5, [0.22, 0.62, 0.80, 0.72]);
        hud.text(30.0, 675.0, 1.65, [0.85, 0.92, 0.98, 1.0], "A/D STEER | E/RB SHIFT | SPACE/A JUMP | SHIFT/LT DRIFT | F/X/RMB BOOST | ESC EXIT");

        if self.finished {
            let already_champ = self.prev_best_s.is_some_and(|pb| pb <= self.track.target_record_s());
            let new_pb = self.prev_best_s.is_none_or(|pb| self.best_lap_s < pb);
            let best_overall = self.prev_best_s.map_or(self.best_lap_s, |pb| pb.min(self.best_lap_s));
            let beat = best_overall <= self.track.target_record_s();
            let standings = self.track.standings(Some(best_overall), "YOU - THE EXILE");
            hud.rect(270.0, 175.0, 740.0, 340.0, [0.03, 0.05, 0.11, 0.94]);
            hud.rect_outline(270.0, 175.0, 740.0, 340.0, 3.0, if beat { [1.0, 0.84, 0.22, 1.0] } else { [0.22, 0.86, 1.0, 1.0] });
            let hdr = if beat && !already_champ {
                "NEW #1 TRACK CHAMPION!"
            } else if beat && new_pb {
                "NEW PERSONAL BEST! (#1 RECORD)"
            } else if beat {
                "RUN COMPLETE (#1 RECORD HELD)"
            } else {
                "RUN COMPLETE!"
            };
            hud.text_centered(640.0, 198.0, 2.8, if beat { [1.0, 0.88, 0.26, 1.0] } else { [0.26, 0.94, 1.0, 1.0] }, hdr);
            let tline = format!("YOUR TIME  {}   (CHAMPS MARK  {})", SwoopTrack::format_time(self.best_lap_s), SwoopTrack::format_time(self.track.target_record_s()));
            hud.text_centered(640.0, 240.0, 1.9, [0.92, 0.96, 1.0, 1.0], &tline);
            hud.text_centered(640.0, 274.0, 1.8, [0.55, 0.88, 1.0, 1.0], "PLANETARY LEADERBOARD");
            for (idx, (rank, name, t_s, is_p)) in standings.iter().take(4).enumerate() {
                let ry = 304.0 + (idx as f32) * 34.0;
                if *is_p {
                    hud.rect(310.0, ry - 4.0, 660.0, 28.0, [0.12, 0.26, 0.36, 0.90]);
                    hud.rect_outline(310.0, ry - 4.0, 660.0, 28.0, 1.5, [1.0, 0.84, 0.22, 0.95]);
                }
                let col = if *is_p { [1.0, 0.92, 0.36, 1.0] } else { [0.82, 0.88, 0.94, 1.0] };
                let row_txt = format!("#{rank}  {:<24}  {}", name.to_uppercase(), SwoopTrack::format_time(*t_s));
                hud.text(332.0, ry + 2.0, 1.9, col, &row_txt);
            }
            hud.text_centered(640.0, 466.0, 1.9, [0.24, 1.0, 0.56, 1.0], "[R] RACE AGAIN   |   [ENTER / ESC] RETURN TO PADDOCK");
        }

        (uniforms, dyn_tex.into_sorted(), mb.verts, add_fx.verts, hud.verts, (1280, 720))
    }
}

// --- #12 Native 3D Jedi Starfighter Space Combat Simulation -----------------------------------------

#[derive(Clone, Debug)]
pub struct EnemyFighter {
    pos: Vec3,
    vel: Vec3,
    hp: f32,
    _max_hp: f32,
    fire_cd: f32,
    is_capital: bool,
    orbit_phase: f32,
}

#[derive(Clone, Debug)]
pub struct SpaceBolt {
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
        enemies.push(EnemyFighter {
            pos: Vec3::new(0.0, 18.0, -240.0),
            vel: Vec3::ZERO,
            hp: 420.0,
            _max_hp: 420.0,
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
                _max_hp: 45.0,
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
            player_pos: Vec3::ZERO,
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
        if self.player_pos.length() > 380.0 {
            self.player_pos = self.player_pos.normalize() * 380.0;
        }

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

        let p_basis = Mat4::from_cols(right.extend(0.0), up.extend(0.0), (-fwd).extend(0.0), Vec4::W);
        let p_xf = Mat4::from_translation(self.player_pos) * p_basis * Mat4::from_rotation_z(self.roll);
        let ship_xf = p_xf * Mat4::from_rotation_y(PI);
        mb.push_wedge(ship_xf, 1.95, 0.42, 3.1, [0.88, 0.90, 0.94, 0.0]);
        mb.push_wedge(
            ship_xf * Mat4::from_translation(Vec3::new(0.0, 0.14, -0.15)),
            0.78,
            0.34,
            2.3,
            [0.82, 0.14, 0.16, 0.0],
        );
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

        for &(apos, rad) in &self.asteroids {
            let xf = Mat4::from_translation(apos) * Mat4::from_rotation_y(self.elapsed * 0.12 + rad);
            mb.push_box(xf, Vec3::splat(rad * 0.78), [0.30, 0.28, 0.26, 0.0]);
        }

        for e in &self.enemies {
            if e.is_capital {
                let cxf = Mat4::from_translation(e.pos);
                mb.push_wedge(cxf, 28.0, 9.5, 62.0, [0.16, 0.17, 0.22, 0.0]);
                mb.push_box(
                    cxf * Mat4::from_translation(Vec3::new(0.0, 11.5, -14.0)),
                    Vec3::new(11.0, 4.5, 9.0),
                    [0.20, 0.22, 0.28, 0.0],
                );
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
            bike_light_pos: [0.0; 4],
            bike_light_col: [0.0; 4],
        };

        let mut hud = Hud2D::new(1280, 720);
        hud.rect_outline(622.0, 342.0, 36.0, 36.0, 2.0, [0.22, 0.96, 1.0, 0.85]);
        hud.rect(638.0, 358.0, 4.0, 4.0, [1.0, 0.86, 0.24, 1.0]);

        for e in &self.enemies {
            let clip = vp * e.pos.extend(1.0);
            if clip.w > 1.0 {
                let nx = clip.x / clip.w;
                let ny = clip.y / clip.w;
                if nx.abs() < 0.95 && ny.abs() < 0.95 {
                    let sx = (nx * 0.5 + 0.5) * 1280.0;
                    let sy = (0.5 - ny * 0.5) * 720.0;
                    let bsz = if e.is_capital { 44.0 } else { 24.0 };
                    let bcol = if e.is_capital { [1.0, 0.62, 0.14, 0.95] } else { [1.0, 0.22, 0.24, 0.92] };
                    hud.rect_outline(sx - bsz * 0.5, sy - bsz * 0.5, bsz, bsz, 2.0, bcol);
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

// --- Native `wgpu` Textured + Lightmapped + Additive Renderer & Arcade Controller -------------------

enum ActiveArcade {
    Swoop(SwoopRaceState),
    Starfighter(StarfighterState),
}

struct GpuStaticBatch {
    blend: BlendKind,
    mat_bg: wgpu::BindGroup,
    vb: wgpu::Buffer,
    count: u32,
}

struct GpuTrackCache {
    track: SwoopTrack,
    static_batches: Vec<GpuStaticBatch>,
    sky_batches: Vec<GpuStaticBatch>,
    mat_groups: HashMap<MatKey, wgpu::BindGroup>,
}

struct ArcadeGpu {
    format: wgpu::TextureFormat,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    sky_uniform_buf: wgpu::Buffer,
    sky_uniform_bg: wgpu::BindGroup,
    mat_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white_view: wgpu::TextureView,
    sky_pipe: wgpu::RenderPipeline,
    mesh_pipe: wgpu::RenderPipeline,
    mesh_add_pipe: wgpu::RenderPipeline,
    tex_opaque_pipe: wgpu::RenderPipeline,
    tex_alpha_pipe: wgpu::RenderPipeline,
    tex_add_pipe: wgpu::RenderPipeline,
    hud_pipe: wgpu::RenderPipeline,
    depth_size: (u32, u32),
    depth_view: wgpu::TextureView,
    track_cache: Option<GpuTrackCache>,
}

impl ArcadeGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let shader_3d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_arcade_3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SKY_AND_3D.into()),
        });
        let shader_tex = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_arcade_tex"),
            source: wgpu::ShaderSource::Wgsl(SHADER_ARCADE_TEXTURED.into()),
        });
        let shader_2d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_arcade_2d"),
            source: wgpu::ShaderSource::Wgsl(SHADER_HUD_2D.into()),
        });

        let make_ubuf = |lbl| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(lbl),
                size: std::mem::size_of::<Uniforms3D>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniform_buf = make_ubuf("phase_d_uniforms");
        let sky_uniform_buf = make_ubuf("phase_d_sky_uniforms");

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
        let make_ubg = |lbl, buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(lbl),
                layout: &bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
            })
        };
        let uniform_bg = make_ubg("phase_d_bg", &uniform_buf);
        let sky_uniform_bg = make_ubg("phase_d_sky_bg", &sky_uniform_buf);

        let mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_mat_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("phase_d_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        let white_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("phase_d_white"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if format.is_srgb() { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &white_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let white_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let layout_3d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_3d_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let layout_tex = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_tex_layout"),
            bind_group_layouts: &[&bgl, &mat_bgl],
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
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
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

        let mesh_add_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_mesh_add"),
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
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let tex_vbl = [wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TexVert3D>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 32, shader_location: 3 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 4 },
            ],
        }];

        let make_tex_pipe = |lbl, blend: Option<wgpu::BlendState>, depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(lbl),
                layout: Some(&layout_tex),
                vertex: wgpu::VertexState {
                    module: &shader_tex,
                    entry_point: Some("vs_tex"),
                    compilation_options: Default::default(),
                    buffers: &tex_vbl,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader_tex,
                    entry_point: Some("fs_tex"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: depth_write,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };

        let tex_opaque_pipe = make_tex_pipe("phase_d_tex_opaque", None, true);
        let tex_alpha_pipe = make_tex_pipe("phase_d_tex_alpha", Some(wgpu::BlendState::ALPHA_BLENDING), false);
        let tex_add_pipe = make_tex_pipe(
            "phase_d_tex_add",
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
            false,
        );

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
            sky_uniform_buf,
            sky_uniform_bg,
            mat_bgl,
            sampler,
            white_view,
            sky_pipe,
            mesh_pipe,
            mesh_add_pipe,
            tex_opaque_pipe,
            tex_alpha_pipe,
            tex_add_pipe,
            hud_pipe,
            depth_size: size,
            depth_view,
            track_cache: None,
        }
    }

    fn upload_raw_tex(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tex_format: wgpu::TextureFormat,
        raw: &RawTex,
        label: &str,
    ) -> wgpu::TextureView {
        let base = &raw.mips[0];
        let mip_count = raw.mips.len() as u32;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: base.width.max(1),
                height: base.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tex_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, m) in raw.mips.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &m.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(m.width * 4),
                    rows_per_image: Some(m.height),
                },
                wgpu::Extent3d { width: m.width, height: m.height, depth_or_array_layers: 1 },
            );
        }
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn ensure_track_cache(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, track: SwoopTrack) {
        if self.track_cache.as_ref().is_some_and(|c| c.track == track) {
            return;
        }
        let bundle = track_asset_bundle(track);
        let tex_fmt = if self.format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let mut views: HashMap<String, wgpu::TextureView> = HashMap::with_capacity(bundle.textures.len());
        for (name, raw) in &bundle.textures {
            views.insert(name.clone(), Self::upload_raw_tex(device, queue, tex_fmt, raw, name));
        }

        let mut mat_groups: HashMap<MatKey, wgpu::BindGroup> = HashMap::new();
        let mut get_or_make_bg = |mat: &MatKey| -> wgpu::BindGroup {
            let dv = views.get(&mat.diffuse).unwrap_or(&self.white_view);
            let lv = if mat.lightmap.is_empty() {
                &self.white_view
            } else {
                views.get(&mat.lightmap).unwrap_or(&self.white_view)
            };
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&mat.diffuse),
                layout: &self.mat_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(dv) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(lv) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            })
        };

        // Pre-populate bind groups for all bike, pad & dynamic thruster materials!
        for bm in &bundle.bikes {
            for b in &bm.batches {
                mat_groups.entry(b.mat.clone()).or_insert_with(|| get_or_make_bg(&b.mat));
            }
        }
        for b in &bundle.acpad.batches {
            mat_groups.entry(b.mat.clone()).or_insert_with(|| get_or_make_bg(&b.mat));
        }
        for fx in ["lmg_jet01", "lmg_jet02"] {
            let k = MatKey { diffuse: fx.to_string(), lightmap: String::new(), blend: BlendKind::Additive };
            mat_groups.entry(k.clone()).or_insert_with(|| get_or_make_bg(&k));
        }

        let upload_batches = |src: &[BakedModelBatch], get_bg: &mut dyn FnMut(&MatKey) -> wgpu::BindGroup| -> Vec<GpuStaticBatch> {
            src.iter()
                .filter(|b| !b.verts.is_empty())
                .map(|b| {
                    let gpu_v: Vec<TexVert3D> = b
                        .verts
                        .iter()
                        .map(|v| TexVert3D {
                            pos: v.pos.to_array(),
                            norm: v.norm.to_array(),
                            uv0: v.uv0,
                            uv1: v.uv1,
                            tint: v.tint,
                        })
                        .collect();
                    let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("phase_d_static_track_vb"),
                        contents: bytemuck::cast_slice(&gpu_v),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    GpuStaticBatch {
                        blend: b.mat.blend,
                        mat_bg: get_bg(&b.mat),
                        vb,
                        count: gpu_v.len() as u32,
                    }
                })
                .collect()
        };

        let static_batches = upload_batches(&bundle.track_batches, &mut get_or_make_bg);
        let sky_batches = upload_batches(&bundle.sky_batches, &mut get_or_make_bg);

        self.track_cache = Some(GpuTrackCache {
            track,
            static_batches,
            sky_batches,
            mat_groups,
        });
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

    fn pipe_for(&self, blend: BlendKind) -> &wgpu::RenderPipeline {
        match blend {
            BlendKind::Opaque | BlendKind::PunchThrough => &self.tex_opaque_pipe,
            BlendKind::Alpha => &self.tex_alpha_pipe,
            BlendKind::Additive => &self.tex_add_pipe,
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

impl Drop for PhaseDArcadeHost {
    fn drop(&mut self) {
        if matches!(self.active, Some(ActiveArcade::Swoop(_))) {
            stop_all_swoop_loops();
            stop_swoop_music();
        }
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
        stop_all_swoop_loops();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.pending_completion = None;
        self.active = Some(match req {
            ArcadeLaunch::Swoop { track, build, best_cs } => {
                start_swoop_music(track);
                ActiveArcade::Swoop(SwoopRaceState::new_live(
                    track,
                    build,
                    (best_cs > 0).then(|| best_cs as f32 / 100.0),
                ))
            }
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

    pub fn on_pad(&mut self, frame: &crate::gamepad::PadFrame) -> bool {
        use crate::gamepad::button as b;
        if !self.is_active() {
            return false;
        }
        let has = |bit: u32| (frame.buttons & (1u32 << bit)) != 0;
        let set_key = |keys: &mut HashSet<KeyCode>, k: KeyCode, on: bool| {
            if on { keys.insert(k); } else { keys.remove(&k); }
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
        let was_swoop = matches!(self.active, Some(ActiveArcade::Swoop(_)));
        stop_all_swoop_loops();
        if was_swoop {
            stop_swoop_music();
        }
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
        let (swoop_track, uniforms, dyn_tex_batches, verts_3d, verts_add, verts_2d) = match mode {
            ActiveArcade::Swoop(s) => {
                let (u, dtb, v3, va, v2, _) = s.build_scene(aspect);
                (Some(s.track), u, dtb, v3, va, v2)
            }
            ActiveArcade::Starfighter(s) => {
                let (u, v3, v2, _) = s.build_scene(aspect);
                (None, u, Vec::new(), v3, Vec::new(), v2)
            }
        };

        if self.gpu.as_ref().is_none_or(|g| g.format != format) {
            self.gpu = Some(ArcadeGpu::new(device, queue, format, size));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.ensure_depth(device, size);
        if let Some(tr) = swoop_track {
            gpu.ensure_track_cache(device, queue, tr);
        }

        queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
        // Camera-anchored skybox uniform (shifts world view to camera origin so 211teld surrounds 360 deg!)
        let mut sky_u = uniforms;
        let vp = Mat4::from_cols_array_2d(&uniforms.view_proj);
        let cam_t = Mat4::from_translation(Vec3::new(uniforms.cam_pos[0], uniforms.cam_pos[1], uniforms.cam_pos[2]));
        sky_u.view_proj = (vp * cam_t).to_cols_array_2d();
        queue.write_buffer(&gpu.sky_uniform_buf, 0, bytemuck::bytes_of(&sky_u));

        let dyn_gpu_bufs: Vec<(MatKey, wgpu::Buffer, u32)> = dyn_tex_batches
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(mk, v)| {
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("phase_d_dyn_tex_vb"),
                    contents: bytemuck::cast_slice(&v),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (mk, vb, v.len() as u32)
            })
            .collect();

        let vb3d = (!verts_3d.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("phase_d_vb3d"),
                contents: bytemuck::cast_slice(&verts_3d),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let vb_add = (!verts_add.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("phase_d_vb_add"),
                contents: bytemuck::cast_slice(&verts_add),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let vb2d = (!verts_2d.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("phase_d_vb2d"),
                contents: bytemuck::cast_slice(&verts_2d),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("phase_d_arcade_enc"),
        });

        // Pass 1: Atmospheric Sky Gradient / Starfield Backdrop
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

        // Pass 2: 3D Depth-Buffered World (Skybox Dome -> Opaque Retail Track & Bikes -> Ramps/Mines -> Alpha Glass -> Additive Afterburners!)
        {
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

            if let (Some(_), Some(tc)) = (swoop_track, gpu.track_cache.as_ref()) {
                // 2a. Camera-anchored retail skybox dome (`211teld`: stars, giant Telos IV planet, orbital shuttles)
                for sb in &tc.sky_batches {
                    rp.set_pipeline(gpu.pipe_for(sb.blend));
                    rp.set_bind_group(0, &gpu.sky_uniform_bg, &[]);
                    rp.set_bind_group(1, &sb.mat_bg, &[]);
                    rp.set_vertex_buffer(0, sb.vb.slice(..));
                    rp.draw(0..sb.count, 0..1);
                }

                // 2b. Opaque & Punch-Through static curved retail track rooms!
                for b in &tc.static_batches {
                    if !matches!(b.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    rp.set_pipeline(&gpu.tex_opaque_pipe);
                    rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                    rp.set_bind_group(1, &b.mat_bg, &[]);
                    rp.set_vertex_buffer(0, b.vb.slice(..));
                    rp.draw(0..b.count, 0..1);
                }

                // 2c. Opaque & Punch-Through dynamic full-real swoop bikes & `mgf_acpad` boost pads!
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if !matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = tc.mat_groups.get(mk) {
                        rp.set_pipeline(&gpu.tex_opaque_pipe);
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }

            // 2d. Untextured 3D geometry (Jump Ramps, Plasma Mines, Sparks, Boost Shock-Ring, Starfighter)
            if let Some(vb) = &vb3d {
                rp.set_pipeline(&gpu.mesh_pipe);
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.draw(0..verts_3d.len() as u32, 0..1);
            }

            if let (Some(_), Some(tc)) = (swoop_track, gpu.track_cache.as_ref()) {
                // 2e. Alpha-Blended & Additive static track meshes (translucent glass floor, side viewports, neon glows!)
                for b in &tc.static_batches {
                    if matches!(b.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    rp.set_pipeline(gpu.pipe_for(b.blend));
                    rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                    rp.set_bind_group(1, &b.mat_bg, &[]);
                    rp.set_vertex_buffer(0, b.vb.slice(..));
                    rp.draw(0..b.count, 0..1);
                }

                // 2f. Alpha & Additive dynamic bike canopies & `mgf_acpad` glows!
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = tc.mat_groups.get(mk) {
                        rp.set_pipeline(gpu.pipe_for(mk.blend));
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }

            // 2g. Volumetric Additive Shock-Diamond Afterburners, Boost Pad Rings & Drift Sparks!
            if let Some(vba) = &vb_add {
                rp.set_pipeline(&gpu.mesh_add_pipe);
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.set_vertex_buffer(0, vba.slice(..));
                rp.draw(0..verts_add.len() as u32, 0..1);
            }
        }

        // Pass 3: Crisp 2D Cockpit HUD + Hyperspace Radial Speed-Lines
        if let Some(vb) = &vb2d {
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
            rp.set_vertex_buffer(0, vb.slice(..));
            rp.draw(0..verts_2d.len() as u32, 0..1);
        }

        queue.submit(std::iter::once(enc.finish()));
    }
}

/// Renders one standalone headless RX 7900 XTX PNG screenshot of either Phase D 3D arcade mode.
/// Optional env vars `REDEMPTION_SWOOP_SHOT_U` (`0.0..1.0`) and `REDEMPTION_SWOOP_SHOT_DRIFT` (`1`/`-1`)
/// allow capturing exact banked-turn & mid-drift QA angles!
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

    // Match live window swapchain (`Rgba8Unorm`) so offline screenshots have identical gamma!
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("phase_d_shot"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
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
    if let Some(ActiveArcade::Swoop(s)) = host.active.as_mut() {
        let show_countdown = std::env::var("REDEMPTION_SWOOP_SHOT_COUNTDOWN").is_ok_and(|v| v.trim() == "1");
        if !show_countdown {
            s.skip_countdown();
        }
        if let Ok(c_str) = std::env::var("REDEMPTION_SWOOP_SHOT_CHASSIS")
            && let Ok(c_val) = c_str.parse::<u8>()
        {
            s.build.chassis = c_val.min(2);
        }
        if let Ok(u_str) = std::env::var("REDEMPTION_SWOOP_SHOT_U")
            && let Ok(u_val) = u_str.parse::<f32>()
        {
            let u_clamped = u_val.clamp(0.01, 0.96);
            s.racers[0].u = u_clamped;
            s.racers[0].gear = 4;
            s.racers[0].speed_mps = 128.0;
            // Place rival #1 just ahead so 3D overhead tag & wheel-to-wheel scale show in action shots!
            if let Some(r2) = s.racers.get_mut(2) {
                r2.u = (u_clamped + 0.0085).min(0.98);
                r2.lane = 1.6;
                r2.speed_mps = 122.0;
            }
        }
        host.keys.insert(KeyCode::KeyW);
        if !show_countdown {
            host.keys.insert(KeyCode::KeyF); // Active plasma afterburner!
        }
        if let Ok(d_str) = std::env::var("REDEMPTION_SWOOP_SHOT_DRIFT") {
            host.keys.insert(KeyCode::ShiftLeft);
            if d_str.trim() == "-1" {
                host.keys.insert(KeyCode::KeyA);
            } else {
                host.keys.insert(KeyCode::KeyD);
            }
        }
        let steps = if show_countdown { 24 } else { 40 };
        for i in 0..steps {
            if !show_countdown && (i == 15 || i == 30) {
                host.keys.insert(KeyCode::KeyE);
            } else {
                host.keys.remove(&KeyCode::KeyE);
            }
            host.step(1.0 / 30.0);
        }
    } else {
        host.keys.insert(KeyCode::Space);
        host.keys.insert(KeyCode::Digit1);
        for _ in 0..42 {
            host.step(1.0 / 30.0);
        }
    }
    host.draw(&device, &queue, &view, format, size);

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
        wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));
    let slice = read_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
    let _ = device.poll(wgpu::PollType::Wait);
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| format!("map_async failed: {e}"))?;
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
    println!("wrote {} ({}x{}) on {}", out_path.display(), size.0, size.1, adapter_name);
    Ok(())
}

/// Runs a live interactive 60 FPS window for standalone `--swoop-race` or `--starfighter` CLI mode!
pub fn run_standalone_window(req: ArcadeLaunch, size: (u32, u32)) -> Result<(), String> {
    use std::sync::Arc;
    use std::time::Instant;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, WindowEvent};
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
                .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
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
                WindowEvent::MouseInput { state, button, .. } => {
                    self.host.on_mouse_button_kind(button, state == ElementState::Pressed);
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
    fn swoop_drift_turns_and_leans_into_the_corner_in_right_handed_basis() {
        let mut race = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        race.racers[0].u = 0.20;
        race.racers[0].height = 0.0;

        // 1. Drift RIGHT (D + Shift) -> nose (-Z in bike local) MUST point toward +right AND top (+Y) MUST lean +right!
        let mut rkeys = HashSet::new();
        rkeys.insert(KeyCode::KeyW);
        rkeys.insert(KeyCode::KeyD);
        rkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..24 {
            race.step(1.0 / 30.0, &rkeys, false, false);
        }
        assert!(race.player_drifting());
        let (_, _, right, _, _, _) = race.track_frame(race.racers[0].u);
        let xf_r = race.bike_world_transform(&race.racers[0], 0);
        assert!(xf_r.determinant() > 0.99, "bike transform must be strictly right-handed (det=+1), got {}", xf_r.determinant());
        let nose_r = xf_r.transform_vector3(Vec3::NEG_Z).normalize();
        let top_r = xf_r.transform_vector3(Vec3::Y).normalize();
        assert!(nose_r.dot(right) > 0.25, "right drift must yaw nose INTO the right turn, dot={}", nose_r.dot(right));
        assert!(top_r.dot(right) > 0.25, "right drift must lean bike RIGHT, dot={}", top_r.dot(right));

        // 2. Drift LEFT (A + Shift) -> nose MUST point toward -right AND top MUST lean -right!
        let mut lkeys = HashSet::new();
        lkeys.insert(KeyCode::KeyW);
        lkeys.insert(KeyCode::KeyA);
        lkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..36 {
            race.step(1.0 / 30.0, &lkeys, false, false);
        }
        let (_, _, right_l, _, _, _) = race.track_frame(race.racers[0].u);
        let xf_l = race.bike_world_transform(&race.racers[0], 0);
        let nose_l = xf_l.transform_vector3(Vec3::NEG_Z).normalize();
        let top_l = xf_l.transform_vector3(Vec3::Y).normalize();
        assert!(nose_l.dot(right_l) < -0.25, "left drift must yaw nose INTO the left turn, dot={}", nose_l.dot(right_l));
        assert!(top_l.dot(right_l) < -0.25, "left drift must lean bike LEFT, dot={}", top_l.dot(right_l));

        // 3. Banked Hairpin (u=0.58) is a RIGHT turn -> OUTER LEFT (-right) must bank HIGHER than INNER RIGHT (+right)!
        let (p_turn, _, r_turn, _, bank, curv) = eval_circuit_frame(SwoopTrack::TelosOrbital, 0.58);
        assert!(curv > 0.3, "hairpin must curve RIGHT (+curv), got {curv}");
        assert!(bank > 0.3, "hairpin must bank positively, got {bank}");
        let outer_left = p_turn - r_turn * 10.0;
        let inner_right = p_turn + r_turn * 10.0;
        assert!(
            outer_left.y > inner_right.y + 4.0,
            "outer left wall ({:.2}) must sit higher than inner right apex ({:.2})",
            outer_left.y,
            inner_right.y
        );
    }

    #[test]
    fn swoop_podracer_drag_strip_turn_jump_drift_and_gears() {
        let build = SwoopBuild { chassis: 2, engine: 3, thruster: 2, gyro: 2, vanes: 3, paint: 1 };
        let mut race = SwoopRaceState::new(SwoopTrack::TelosOrbital, build);
        let start_u = race.player_progress();
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        keys.insert(KeyCode::KeyF);
        for step_i in 0..75 {
            if step_i % 18 == 10 { keys.insert(KeyCode::KeyE); } else { keys.remove(&KeyCode::KeyE); }
            if step_i == 22 { keys.insert(KeyCode::Space); } else { keys.remove(&KeyCode::Space); }
            race.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(race.player_progress() > start_u + 0.03);
        assert!(race.player_gear() >= 2);
        assert!(race.player_speed_kmh() > 210.0);
        assert!(race.player_heat() > 15.0);

        race.racers[0].u = 0.52;
        race.racers[0].height = 0.0;
        let mut dkeys = HashSet::new();
        dkeys.insert(KeyCode::KeyW);
        dkeys.insert(KeyCode::KeyD);
        dkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..20 {
            race.step(1.0 / 30.0, &dkeys, false, false);
        }
        assert!(race.player_drifting());

        let (_, dtb, v3, va, v2, _) = race.build_scene(16.0 / 9.0);
        let total_3d = v3.len() + va.len() + dtb.iter().map(|(_, v)| v.len()).sum::<usize>();
        assert!(total_3d > 200, "must emit rich 3D swoop scene geometry (got {total_3d})");
        assert!(v2.len() > 100);
    }

    #[test]
    fn swoop_lap_pacing_is_35_to_46_seconds_not_13_seconds() {
        let mut stock = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        stock.boost_pads.clear();
        stock.obstacles.clear();
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        let dt = 1.0 / 60.0;
        for _ in 0..3600 {
            if stock.finished { break; }
            if stock.player_gear() < 5 && stock.racers[0].rpm >= 0.85 { keys.insert(KeyCode::KeyE); } else { keys.remove(&KeyCode::KeyE); }
            if stock.racers[0].lane < -0.5 { keys.insert(KeyCode::KeyD); } else { keys.remove(&KeyCode::KeyD); }
            stock.step(dt, &keys, false, false);
        }
        assert!(stock.finished);
        assert!((37.5..=47.0).contains(&stock.elapsed), "stock lap got {:.2}s", stock.elapsed);

        let mut pro = SwoopRaceState::new(
            SwoopTrack::TelosOrbital,
            SwoopBuild { chassis: 2, engine: 3, thruster: 3, gyro: 3, vanes: 2, paint: 2 },
        );
        pro.boost_pads.clear();
        pro.obstacles.clear();
        let mut pkeys = HashSet::new();
        pkeys.insert(KeyCode::KeyW);
        for _ in 0..3600 {
            if pro.finished { break; }
            if pro.player_gear() < 5 && pro.racers[0].rpm >= 0.84 { pkeys.insert(KeyCode::KeyE); } else { pkeys.remove(&KeyCode::KeyE); }
            if pro.racers[0].lane < -0.5 { pkeys.insert(KeyCode::KeyD); } else { pkeys.remove(&KeyCode::KeyD); }
            if pro.player_gear() >= 3 && pro.player_heat() < 75.0 { pkeys.insert(KeyCode::KeyF); } else { pkeys.remove(&KeyCode::KeyF); }
            pro.step(dt, &pkeys, false, false);
        }
        assert!(pro.finished);
        assert!(pro.elapsed < SwoopTrack::TelosOrbital.target_record_s(), "pro lap ({:.2}s) must beat 38.0s record", pro.elapsed);
        assert!(pro.elapsed >= 26.0, "pro lap got {:.2}s", pro.elapsed);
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
        for _ in 0..30 { sf.step(1.0 / 30.0, &keys, false); }
        assert!(!sf.bolts.is_empty());
        let (_, v3, v2, _) = sf.build_scene(16.0 / 9.0);
        assert!(v3.len() > 1000);
        assert!(v2.len() > 100);
    }

    #[test]
    fn swoop_host_launches_and_early_esc_forfeit_never_sets_record() {
        let mut host = PhaseDArcadeHost::new();
        assert!(!host.is_active());
        host.launch(ArcadeLaunch::Swoop { track: SwoopTrack::TelosOrbital, build: SwoopBuild::default(), best_cs: 0 });
        assert!(host.is_active());
        assert!(host.on_key(KeyCode::KeyW, true));
        assert!(host.on_mouse_button_kind(winit::event::MouseButton::Left, true));
        assert!(host.on_mouse_button_kind(winit::event::MouseButton::Right, true));
        for _ in 0..10 { host.step(1.0 / 30.0); }
        assert!(host.on_key(KeyCode::Escape, true));
        assert!(!host.is_active());
        let done = host.take_completion().expect("Escape must yield a completion payload");
        match done {
            ArcadeCompletion::Swoop { place, best_lap_s, .. } => {
                assert_eq!(place, 4);
                assert!(best_lap_s >= 900.0);
            }
            other => panic!("expected Swoop completion, got {other:?}"),
        }
    }

    #[test]
    fn swoop_countdown_turbo_launch_slipstream_and_three_tier_hyper_drift() {
        // 1. 3-2-1-GO Grid Countdown with green-zone Turbo Launch!
        let mut live = SwoopRaceState::new_live(SwoopTrack::TelosOrbital, SwoopBuild::default(), None);
        assert!(live.countdown_s > 2.0);
        let mut keys = HashSet::new();
        // Hold W selectively so launch_rev sits squarely in the green zone (0.68..=0.93) on GO!
        for _ in 0..90 {
            if live.countdown_s <= 0.0 {
                break;
            }
            if live.launch_rev < 0.78 {
                keys.insert(KeyCode::KeyW);
            } else {
                keys.remove(&KeyCode::KeyW);
            }
            live.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(live.countdown_s, 0.0, "countdown must expire cleanly");
        assert_eq!(live.player_gear(), 2, "green-zone launch must snap straight into Gear 2");
        assert!(live.player_speed_kmh() > 190.0, "turbo launch must kick speed above 190 km/h");

        // 2. Slipstream Drafting behind a rival!
        let mut draft_race = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        draft_race.racers[0].u = 0.20;
        draft_race.racers[0].lane = 0.0;
        draft_race.racers[0].speed_mps = 85.0;
        draft_race.racers[2].u = 0.20 + 28.0 / CIRCUIT_LENGTH_M;
        draft_race.racers[2].lane = 0.2;
        let mut wkeys = HashSet::new();
        wkeys.insert(KeyCode::KeyW);
        for _ in 0..8 {
            draft_race.step(1.0 / 30.0, &wkeys, false, false);
        }
        assert!(draft_race.drafting, "tucking directly behind a rival within 62 m must engage slipstream draft");

        // 3. 3-Tier Drift Charge -> Tier 3 Electric Violet Hyper-Drift Overdrive!
        let mut dr = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        dr.racers[0].u = 0.50; // Inside the 26-deg banked right hairpin
        dr.racers[0].speed_mps = 100.0;
        let mut dkeys = HashSet::new();
        dkeys.insert(KeyCode::KeyW);
        dkeys.insert(KeyCode::KeyD);
        dkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..45 {
            dr.step(1.0 / 30.0, &dkeys, false, false);
        }
        assert_eq!(dr.racers[0].drift_tier, 3, "holding powerslide around hairpin must charge Tier 3 Hyper-Drift");
        // Release Shift to fire Tier 3 Overdrive!
        dkeys.remove(&KeyCode::ShiftLeft);
        dr.step(1.0 / 30.0, &dkeys, false, false);
        assert_eq!(dr.racers[0].drift_surge_tier, 3);
        assert!(dr.racers[0].drift_surge_timer > 2.0);
    }
}
