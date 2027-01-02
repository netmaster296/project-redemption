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
use tsl_sim::phase_d::{
    ArcadeLaunch, StarfighterMission, SwoopBoardRow, SwoopBuild, SwoopLeaderboardSnapshot,
    SwoopLeague, SwoopRunOutcome, SwoopTrack,
};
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
pub(crate) enum BlendKind {
    Opaque,
    PunchThrough,
    Alpha,
    Additive,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MatKey {
    pub diffuse: String,
    pub lightmap: String,
    pub blend: BlendKind,
}

#[derive(Clone)]
pub(crate) struct RawTexMip {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct RawTex {
    pub mips: Vec<RawTexMip>,
}

#[derive(Clone, Copy)]
pub(crate) struct TexTriVert {
    pub pos: Vec3,
    pub norm: Vec3,
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub tint: [f32; 4],
}

#[derive(Clone)]
pub(crate) struct BakedModelBatch {
    pub mat: MatKey,
    pub verts: Vec<TexTriVert>,
}

#[derive(Clone, Default)]
pub(crate) struct BakedTexturedModel {
    pub batches: Vec<BakedModelBatch>,
    /// Exhaust nozzle positions in Bike Local Space (`-Z` forward, `+X` right, `+Y` up):
    /// `(pos, radius_scale)`.
    pub nozzles: Vec<(Vec3, f32)>,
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

pub(crate) fn find_kotor_dir_for_arcade() -> Option<PathBuf> {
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

pub(crate) fn decode_texture_into_cache(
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

pub(crate) fn compute_mdl_node_world(mdl: &tsl_formats::mdl::Model) -> Vec<Mat4> {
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

pub(crate) fn node_alpha(node: &tsl_formats::mdl::Node) -> f32 {
    node.controller(132)
        .and_then(|c| c.values.first().copied())
        .unwrap_or(1.0)
}

pub(crate) fn node_self_illum(node: &tsl_formats::mdl::Node) -> [f32; 3] {
    node.controller(100)
        .filter(|c| c.values.len() >= 3)
        .map(|c| [c.values[0], c.values[1], c.values[2]])
        .unwrap_or([0.0; 3])
}

pub(crate) fn classify_blend(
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

/// Converts a KOTOR II vehicle/prop point `(kx, ky, kz)` (Z-up, `+Y` forward, `+X` right) into
/// our true right-handed Bike Local frame (`+X` right, `+Y` up, `-Z` forward; `det == +1`).
#[inline]
pub(crate) fn kotor_to_bike_local(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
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
        // In KOTOR II world space, `+Y` is forward (forks/windshield) and `-Y` is rear exhaust,
        // so after `kotor_to_bike_local` (`(x, z, -y)`), `+Z` points directly out the rear bells!
        if !is_acpad {
            if lower_name == "g_rear_eng" {
                let p = kotor_to_bike_local(xf.transform_point3(Vec3::ZERO));
                // Seat right inside the central rear turbine nozzle exit (`Y = -1.22`)!
                raw_nozzles.push((p + Vec3::new(0.0, 0.0, 0.22), 1.32));
            } else if lower_name == "g_l_eng" || lower_name == "g_r_eng" {
                let p = kotor_to_bike_local(xf.transform_point3(Vec3::ZERO));
                // Twin side turbine exhaust bells (`X = ±1.24, Y = -0.26`)!
                raw_nozzles.push((p + Vec3::new(0.0, 0.0, 0.26), 1.05));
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
        let y = 30.0 * ang.sin().max(0.0).powf(1.2);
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
        0.44 * (s * PI).sin().max(0.0).powf(0.85) // Up to 25.2 deg true NASCAR/Podracer banking!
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
        league: SwoopLeague,
        place: u8,
        best_lap_s: f32,
    },
    Starfighter {
        mission: StarfighterMission,
        won: bool,
        score: u32,
        final_loadout: tsl_sim::phase_d::SpaceLoadout,
        restock_spent: u32,
        loot_credits: u32,
        fighter_loot_drops: u8,
        neutral_loot_drops: u8,
        ace_killed: bool,
        escaped_to_dxun: bool,
        dark_side_points: u16,
        ambush_resolution: tsl_sim::telos_ambush::AmbushResolution,
        contraband_pods: u8,
        frigates_disarmed: u8,
        campaign_segment: Option<tsl_sim::phase_d::SpaceTurretSegment>,
    },
    Citadel(tsl_sim::citadel_orbital::CitadelMissionResult),
}

// --- 3D Textured, 3D Untextured & 2D HUD GPU Vertex / Uniform Types ---------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct TexVert3D {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    /// `rgb` = tint/alpha scale, `a` = shader mode (`0`=lightmapped track, `1`=lit metal bike/pad,
    /// `2`=unlit/additive emissive, `3`=punch-through grate).
    pub tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vert3D {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    pub col: [f32; 4],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Uniforms3D {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub light_view_proj: [[f32; 4]; 4],
    pub cam_pos: [f32; 4],
    pub light_dir: [f32; 4],
    pub sky_top: [f32; 4],
    pub sky_horizon: [f32; 4],
    pub sky_accent: [f32; 4],
    /// `x=time`, `y=mode(0=swoop,1=space)`, `z=reflex_or_boost(0..1)`, `w=track_or_space_theme(0..3)`
    pub params: [f32; 4],
    /// Live dynamic afterburner light point (`xyz=ship/bike world pos`, `w=intensity 0..3.5`).
    pub bike_light_pos: [f32; 4],
    /// Live dynamic afterburner light color (`rgb`, `a=unused`).
    pub bike_light_col: [f32; 4],
    /// Planetary bounce fill light (`xyz=linear color`, `w=intensity`) for cinema 3-point space lighting.
    pub planet_light: [f32; 4],
    /// Canonical system star linear color (`rgb`) + shadow normal-offset bias scale (`w`: `0.0`=off, `>0.0`=on).
    pub sun_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct SpaceInstanceRaw {
    pub m0: [f32; 4],
    pub m1: [f32; 4],
    pub m2: [f32; 4],
    pub m3: [f32; 4],
}

impl SpaceInstanceRaw {
    #[inline]
    pub(crate) fn from_mat4(m: Mat4) -> Self {
        let cols = m.to_cols_array_2d();
        Self { m0: cols[0], m1: cols[1], m2: cols[2], m3: cols[3] }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vert2D {
    pub pos: [f32; 2],
    pub col: [f32; 4],
    pub uv: [f32; 2],
}

const SHADER_SHADOW_DEPTH: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
    bike_light_pos: vec4<f32>,
    bike_light_col: vec4<f32>,
    planet_light: vec4<f32>,
    sun_color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs_shadow_tex(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return u.light_view_proj * vec4<f32>(pos, 1.0);
}

@vertex
fn vs_shadow_tex_inst(
    @location(0) pos: vec3<f32>,
    @location(5) m0: vec4<f32>,
    @location(6) m1: vec4<f32>,
    @location(7) m2: vec4<f32>,
    @location(8) m3: vec4<f32>,
) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(m0, m1, m2, m3);
    let wpos = (model * vec4<f32>(pos, 1.0)).xyz;
    return u.light_view_proj * vec4<f32>(wpos, 1.0);
}

@vertex
fn vs_shadow_mesh(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return u.light_view_proj * vec4<f32>(pos, 1.0);
}
"#;

const SHADER_ARCADE_TEXTURED: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
    bike_light_pos: vec4<f32>,
    bike_light_col: vec4<f32>,
    planet_light: vec4<f32>,
    sun_color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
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

struct VInInst {
    @location(5) m0: vec4<f32>,
    @location(6) m1: vec4<f32>,
    @location(7) m2: vec4<f32>,
    @location(8) m3: vec4<f32>,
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

@vertex
fn vs_tex_inst(in: VInTex, inst: VInInst) -> VOutTex {
    let model = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
    let wpos = (model * vec4<f32>(in.pos, 1.0)).xyz;
    let wnorm = normalize((model * vec4<f32>(in.norm, 0.0)).xyz);
    var out: VOutTex;
    out.clip = u.view_proj * vec4<f32>(wpos, 1.0);
    out.world_pos = wpos;
    out.norm = wnorm;
    out.uv0 = in.uv0;
    out.uv1 = in.uv1;
    out.tint = in.tint;
    return out;
}

fn ggx_spec(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, f0: vec3<f32>, rough: f32) -> vec3<f32> {
    let h = normalize(l + v);
    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, v), 0.001);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);
    let a = rough * rough;
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / (3.14159265 * denom * denom + 0.0001);
    let k = (rough + 1.0) * (rough + 1.0) * 0.125;
    let gv = ndv / (ndv * (1.0 - k) + k);
    let gl = ndl / (ndl * (1.0 - k) + k);
    let fres = f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - vdh, 0.0, 1.0), 5.0);
    return (d * gv * gl * fres) / (4.0 * ndv * ndl + 0.001) * ndl;
}

fn hash31_tex(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.1031);
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn cotangent_frame(
    n: vec3<f32>,
    dp1: vec3<f32>,
    dp2: vec3<f32>,
    duv1: vec2<f32>,
    duv2: vec2<f32>,
) -> mat3x3<f32> {
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let max_len = max(dot(t, t), dot(b, b));
    if (max_len < 1e-10) {
        let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9);
        let tt = normalize(cross(up, n));
        let bb = normalize(cross(n, tt));
        return mat3x3<f32>(tt, bb, n);
    }
    let invmax = inverseSqrt(max_len);
    return mat3x3<f32>(t * invmax, b * invmax, n);
}

fn space_env_refl(r: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let sun_c = max(u.sun_color.rgb, vec3<f32>(0.65, 0.62, 0.56));
    let sun_spot = pow(max(dot(r, l), 0.0), 260.0) * sun_c * 5.2;
    let sun_halo = pow(max(dot(r, l), 0.0), 28.0) * sun_c * 0.36;
    let p_dir = normalize(vec3<f32>(-0.62, 0.26, -0.74));
    let planet_band = smoothstep(0.05, 0.72, dot(r, p_dir)) * u.planet_light.rgb * u.planet_light.w * 0.36;
    let rim_band = pow(1.0 - abs(r.y), 4.0) * (u.sky_accent.rgb * 0.24 + vec3<f32>(0.05, 0.08, 0.14));
    let zenith = mix(vec3<f32>(0.015, 0.022, 0.040), u.sky_horizon.rgb * 0.16 + vec3<f32>(0.04, 0.06, 0.10), clamp(r.y * 0.5 + 0.5, 0.0, 1.0));
    return sun_spot + sun_halo + planet_band + rim_band + zenith;
}

fn sample_space_shadow(world_pos: vec3<f32>, n: vec3<f32>, l: vec3<f32>) -> f32 {
    let bias_scale = u.sun_color.w;
    if (bias_scale <= 0.0001) {
        return 1.0;
    }
    let ndl = max(dot(n, l), 0.0);
    let n_bias = bias_scale * mix(2.2, 0.55, ndl);
    let sp = u.light_view_proj * vec4<f32>(world_pos + n * n_bias, 1.0);
    let ndc = sp.xyz / max(sp.w, 1e-5);
    let edge = max(abs(ndc.x), abs(ndc.y));
    if (edge >= 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let texel = 1.0 / 2048.0;
    let depth = ndc.z - 0.00045;
    var acc = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            acc += textureSampleCompareLevel(
                shadow_tex,
                shadow_sampler,
                uv + vec2<f32>(f32(dx), f32(dy)) * texel,
                depth,
            );
        }
    }
    let sh = acc * (1.0 / 9.0);
    let fade = 1.0 - smoothstep(0.84, 0.99, edge);
    return mix(1.0, sh, fade);
}

@fragment
fn fs_tex(in: VOutTex) -> @location(0) vec4<f32> {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lm = textureSample(lightmap_tex, tex_sampler, in.uv1);
    let nrm_orm = textureSample(lightmap_tex, tex_sampler, in.uv0);
    // Compute all screen-space derivatives in uniform control flow BEFORE any per-fragment
    // branches or `discard` so strict WebGPU/WGSL uniformity validation passes cleanly.
    let uv_fw_all = max(length(fwidth(in.uv0)), 0.0005);
    let dpx_w = dpdx(in.world_pos);
    let dpy_w = dpdy(in.world_pos);
    let dpx_uv = dpdx(in.uv0);
    let dpy_uv = dpdy(in.uv0);
    let n_pre = normalize(in.norm);
    let n_fw_all = length(fwidth(n_pre));
    let mode = i32(in.tint.a + 0.5);
    let is_space = u.params.y > 0.5;
    let dist = length(in.world_pos - u.cam_pos.xyz);
    let fog_f = select(clamp((dist - 220.0) / 880.0, 0.0, 0.72), 0.0, is_space);

    // Mode 2: Unlit / Self-Illum / HDR Emissive Hull Windows, Hangars, Reactor Vents, Thrusters
    if (mode == 2) {
        if (is_space) {
            let em_lin = pow(max(tex.rgb, vec3<f32>(0.0001)), vec3<f32>(2.0)) * in.tint.rgb;
            return vec4<f32>(em_lin, clamp(tex.a, 0.0, 1.0));
        }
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

    // === PHOTOREAL CINEMA SPACE SHADING (Linear HDR -> Bloom + Anamorphic + ACES Filmic!) ===
    if (is_space) {
        let albedo_lin = pow(max(tex.rgb, vec3<f32>(0.0001)), vec3<f32>(2.2)) * in.tint.rgb;

        // Mode 4: Cinema-Grade Orbital Planet (Smooth Analytical Sphere + Solar Terminator + Cloud Deck + Crisp City Webs!)
        // `in.tint.b` encodes `1.0` = inhabited/primary hero planet, `0.0` = barren/jungle moon (no city lights!).
        if (mode == 4) {
            let ndl = dot(n, l);
            let day = smoothstep(-0.10, 0.28, ndl);
            let term = exp(-pow((ndl - 0.02) * 6.0, 2.0));
            let fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
            let rim_sun = smoothstep(-0.24, 0.42, ndl);
            let spec_ocean = pow(max(dot(n, h), 0.0), 56.0) * day * 0.20;
            let theme = u.params.w;
            let is_primary = in.tint.b > 0.5;

            // Subtle procedural 3D atmospheric cloud streaks & surface micro-relief (eliminates flat billiard-ball look!)
            let c1 = hash31_tex(floor(n * vec3<f32>(14.0, 28.0, 14.0)));
            let c2 = hash31_tex(floor(n * vec3<f32>(32.0, 64.0, 32.0)));
            let surf_var = 0.88 + 0.24 * (c1 * 0.6 + c2 * 0.4);
            let cloud_band = smoothstep(0.56, 0.88, c1 * 0.55 + c2 * 0.45) * select(0.28, 0.20, is_primary);
            let base_p = mix(albedo_lin * surf_var, vec3<f32>(0.76, 0.80, 0.86), cloud_band * select(0.55, 0.0, theme < 0.5 || theme > 2.5));

            var pcol = base_p * (0.012 + day * 1.18)
                + u.sky_accent.rgb * (fres * rim_sun * 1.10 + fres * 0.04)
                + vec3<f32>(1.0, 0.46, 0.14) * term * 0.14 * base_p
                + vec3<f32>(0.85, 0.93, 1.0) * spec_ocean;

            // Only the hottest white-yellow magma core on Peragus II glows in HDR (keeps dark charred rock rich!)
            if (theme < 0.5 && is_primary) {
                let hot_core = smoothstep(0.84, 0.97, tex.r) * smoothstep(0.56, 0.88, tex.g);
                let ember = smoothstep(0.66, 0.88, tex.r - tex.b * 0.8) * (1.0 - smoothstep(0.40, 0.72, tex.g));
                pcol += vec3<f32>(2.2, 0.88, 0.22) * hot_core * 1.05
                    + vec3<f32>(1.2, 0.24, 0.04) * ember * 0.40;
            } else if (theme > 2.5 && is_primary) {
                // Dark brooding Malachor V with tight electric-violet seismic cracks
                let rift = smoothstep(0.68, 0.92, tex.b - tex.g * 0.65);
                pcol = pcol * 0.52 + vec3<f32>(1.15, 0.26, 1.75) * rift;
            } else if (is_primary) {
                // Ultra-fine sub-pixel orbital city-light filaments on night-side (ZERO chunky yellow squares!)
                let night = smoothstep(0.00, -0.28, ndl);
                let macro_c = hash31_tex(floor(n * 34.0));
                let mid_c = hash31_tex(floor(n * 110.0));
                let micro_c = hash31_tex(floor(n * 480.0));
                let cluster = smoothstep(0.72, 0.92, macro_c) * smoothstep(0.62, 0.90, mid_c) * smoothstep(0.76, 0.96, micro_c);
                let city_col = select(vec3<f32>(1.25, 0.74, 0.26), vec3<f32>(0.42, 1.15, 0.98), theme < 1.5);
                pcol += city_col * cluster * night * select(0.85, 1.45, theme < 1.5);
            }
            return vec4<f32>(pcol, 1.0);
        }

        // Mode 5: ILM Feature-Film Sculpted Capital Warship Hull PBR
        // UV-locked (zero texture swimming!) multi-scale durasteel armor plate seams, per-plate brushed
        // titanium luminance variation, clean fwidth-filtered panel bevels, AND pinpoint deck windows!
        if (mode == 5) {
            let uv_fw = max(uv_fw_all, 0.0006);
            let p_uv = in.uv0 * 4.2;
            let tile_id = floor(p_uv);
            let tile_f = fract(p_uv);
            let seam_w = clamp(uv_fw * 6.5, 0.022, 0.14);
            let seam1 = smoothstep(0.0, seam_w, min(min(tile_f.x, 1.0 - tile_f.x), min(tile_f.y, 1.0 - tile_f.y)));
            let detail_fade = 1.0 - smoothstep(0.015, 0.055, uv_fw);
            let plate_var = mix(1.0, 0.84 + 0.30 * hash31_tex(vec3<f32>(tile_id, 3.0)), detail_fade);
            let seam_ao = mix(1.0, 0.64 + 0.36 * seam1, detail_fade);
            let hull_alb = albedo_lin * plate_var * seam_ao;

            // Smooth bilinear finite-difference bump (zero pixel glitter!)
            let tap_eps = max(0.004, uv_fw * 1.4);
            let h0 = dot(tex.rgb, vec3<f32>(0.30, 0.59, 0.11));
            let hr = dot(textureSampleLevel(diffuse_tex, tex_sampler, in.uv0 + vec2<f32>(tap_eps, 0.0), 0.0).rgb, vec3<f32>(0.30, 0.59, 0.11));
            let hu = dot(textureSampleLevel(diffuse_tex, tex_sampler, in.uv0 + vec2<f32>(0.0, tap_eps), 0.0).rgb, vec3<f32>(0.30, 0.59, 0.11));
            let t_dir = normalize(dpx_w - n * dot(dpx_w, n) + vec3<f32>(1e-5, 0.0, 0.0));
            let b_dir = normalize(cross(n, t_dir));
            let nb = normalize(n - (t_dir * clamp((hr - h0) * 1.8, -0.30, 0.30) + b_dir * clamp((hu - h0) * 1.8, -0.30, 0.30)) * (0.10 * detail_fade));

            let luma = dot(hull_alb, vec3<f32>(0.2126, 0.7152, 0.0722));
            let metallic = clamp(0.42 + 0.28 * hash31_tex(vec3<f32>(tile_id, 11.0)), 0.28, 0.74);
            let rough = clamp(0.30 + (1.0 - seam_ao) * 0.34 + (1.0 - luma) * 0.22, 0.24, 0.72);
            let f0 = mix(vec3<f32>(0.04), hull_alb, metallic);
            let kd = (1.0 - metallic) * hull_alb / 3.14159265;

            let sun_col = vec3<f32>(1.0, 0.96, 0.90) * 2.95;
            let ndl_sun = max(dot(nb, l), 0.0);
            let direct_sun = (kd * ndl_sun + ggx_spec(nb, v, l, f0, rough)) * sun_col;

            let p_dir = normalize(vec3<f32>(-0.62, 0.26, -0.74));
            let ndl_p = max(dot(nb, p_dir), 0.0) * 0.72 + 0.28 * (0.5 + 0.5 * dot(nb, p_dir));
            let planet_fill = (kd * ndl_p + ggx_spec(nb, v, p_dir, f0, clamp(rough + 0.16, 0.26, 0.86)) * 0.55)
                * u.planet_light.rgb * u.planet_light.w * 1.18;

            let rim_dir = normalize(-l * 0.7 + vec3<f32>(0.0, 0.7, 0.2));
            let back_spec = ggx_spec(nb, v, rim_dir, f0, clamp(rough + 0.12, 0.24, 0.80)) * u.sky_accent.rgb * 0.72;
            let ambient = hull_alb * (vec3<f32>(0.045, 0.056, 0.080) + u.sky_accent.rgb * 0.045);
            let fres_rim = pow(1.0 - max(dot(nb, v), 0.0), 3.6) * 0.30 * (u.sky_accent.rgb * 0.65 + vec3<f32>(0.45));

            // Monumental Star Destroyer / Hammerhead pinpoint illuminated deck window rows along hull flanks!
            let wall_mask = smoothstep(0.42, 0.82, 1.0 - abs(n.y));
            let win_u = in.uv0 * vec2<f32>(20.0, 28.0);
            let win_cell = floor(win_u);
            let win_f = fract(win_u);
            let win_h = hash31_tex(vec3<f32>(win_cell, 5.0));
            let win_row = hash31_tex(vec3<f32>(0.0, win_cell.y, 9.0));
            let win_box = step(0.30, win_f.x) * step(win_f.x, 0.70) * step(0.38, win_f.y) * step(win_f.y, 0.62);
            let win_lit = wall_mask * win_box * step(0.58, win_row) * step(0.74, win_h);
            let win_col = select(vec3<f32>(2.0, 1.38, 0.64), vec3<f32>(1.95, 0.46, 0.34), u.params.w > 2.5);

            return vec4<f32>(direct_sun + planet_fill + back_spec + ambient + fres_rim + win_col * win_lit, 1.0);
        }

        // Mode 6: ILM Hero Starship / Fighter / Freighter Photoreal Movie-Miniature PBR (Pass 2)!
        // Zero DXT sparkle/glitter: uses smooth bilinear multi-tap height gradients + fwidth-filtered
        // architectural hull panel grooves, realistic satin Corellian ceramic armor vs. brushed titanium
        // engine hardware vs. glossy dark canopy glass, subtle crevice AO, planetary bounce, & engine glow!
        if (mode == 6) {
            let luma_raw = dot(tex.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
            let max_c = max(albedo_lin.r, max(albedo_lin.g, albedo_lin.b));
            let min_c = min(albedo_lin.r, min(albedo_lin.g, albedo_lin.b));
            let sat = (max_c - min_c) / max(max_c, 0.001);

            // Anti-aliased architectural hull panel grid (fwidth-filtered -> ZERO shimmer or foil noise!)
            let uv_fw = max(uv_fw_all, 0.0008);
            let panel_uv = in.uv0 * 6.0;
            let p_id = floor(panel_uv);
            let p_f = fract(panel_uv);
            let edge_d = min(min(p_f.x, 1.0 - p_f.x), min(p_f.y, 1.0 - p_f.y));
            let seam_w = clamp(uv_fw * 7.5, 0.018, 0.14);
            let p_seam = smoothstep(0.0, seam_w, edge_d);
            // Distance-faded secondary panel tint (subtle, realistic studio-miniature weathering!)
            let detail_fade = 1.0 - smoothstep(0.012, 0.045, uv_fw);
            let plate_tone = mix(1.0, 0.93 + 0.13 * hash31_tex(vec3<f32>(p_id, 7.0)), detail_fade);
            let crevice_ao = mix(1.0, 0.84 + 0.16 * p_seam, detail_fade) * (0.82 + 0.18 * smoothstep(0.05, 0.34, luma_raw));

            // Smooth bilinear finite-difference bump from texture (avoids DXT 4x4 block sparkle!)
            let tap_eps = max(0.0035, uv_fw * 1.4);
            let tx_r = textureSampleLevel(diffuse_tex, tex_sampler, in.uv0 + vec2<f32>(tap_eps, 0.0), 0.0).rgb;
            let tx_u = textureSampleLevel(diffuse_tex, tex_sampler, in.uv0 + vec2<f32>(0.0, tap_eps), 0.0).rgb;
            let hr = dot(tx_r, vec3<f32>(0.30, 0.59, 0.11));
            let hu = dot(tx_u, vec3<f32>(0.30, 0.59, 0.11));
            let dh_u = clamp((hr - luma_raw) * 2.2, -0.35, 0.35);
            let dh_v = clamp((hu - luma_raw) * 2.2, -0.35, 0.35);
            let t_dir = normalize(dpx_w - n * dot(dpx_w, n) + vec3<f32>(1e-5, 0.0, 0.0));
            let b_dir = normalize(cross(n, t_dir));
            let bump_amp = 0.11 * detail_fade;
            let nb = normalize(n - (t_dir * dh_u + b_dir * dh_v) * bump_amp);

            // Physical material separation:
            // - Dark neutral glass canopies -> sleek clearcoat gloss (`rough = 0.10`)
            // - Bare gunmetal / titanium frames & rings -> brushed satin metal (`metallic = 0.62, rough = 0.28`)
            // - Weathered painted Corellian armor (off-white / crimson stripes) -> filmic matte-satin ceramic (`metallic = 0.12, rough = 0.42`)
            let is_glass = (1.0 - smoothstep(0.04, 0.14, luma_raw)) * (1.0 - smoothstep(0.14, 0.34, sat));
            let hull_alb = albedo_lin * plate_tone * crevice_ao;
            let bare_metal = clamp((1.0 - sat * 1.75) * smoothstep(0.14, 0.42, luma_raw) * (1.0 - smoothstep(0.68, 0.92, luma_raw)) * 0.64, 0.10, 0.68);
            let metallic = mix(bare_metal, 0.06, is_glass);
            let rough_hull = clamp(0.36 + sat * 0.12 + (1.0 - luma_raw) * 0.16 + (1.0 - p_seam) * 0.12 * detail_fade, 0.26, 0.64);
            let rough = mix(rough_hull, 0.10, is_glass);
            let f0 = mix(mix(vec3<f32>(0.04), hull_alb, metallic), vec3<f32>(0.09, 0.11, 0.14), is_glass);
            let kd = (1.0 - metallic) * hull_alb / 3.14159265;

            // 1. Crisp ILM Cinema Solar Key Light + Controlled Satin GGX Specular
            let sun_col = vec3<f32>(1.0, 0.96, 0.90) * 2.68;
            let ndl_sun = max(dot(nb, l), 0.0);
            let direct_sun = (kd * ndl_sun + ggx_spec(nb, v, l, f0, rough) * 0.92) * sun_col;

            // 2. Underside Planetary Atmospheric Bounce Fill (ILM Star Wars signature!)
            let p_dir = normalize(vec3<f32>(-0.62, 0.26, -0.74));
            let ndl_p = max(dot(nb, p_dir), 0.0) * 0.74 + 0.26 * (0.5 + 0.5 * dot(nb, p_dir));
            let planet_fill = (kd * ndl_p + ggx_spec(nb, v, p_dir, f0, clamp(rough + 0.14, 0.30, 0.86)) * 0.42)
                * u.planet_light.rgb * u.planet_light.w * 1.15;

            // 3. Cool Space Rim Backlight + Clean Grazing Fresnel Silhouette Separation
            let rim_dir = normalize(-l * 0.72 + vec3<f32>(0.0, 0.68, 0.24));
            let back_spec = ggx_spec(nb, v, rim_dir, f0, clamp(rough + 0.08, 0.28, 0.80)) * u.sky_accent.rgb * 0.58;
            let ambient = hull_alb * (vec3<f32>(0.040, 0.050, 0.072) + u.sky_accent.rgb * 0.042) * (0.64 + 0.36 * (nb.y * 0.5 + 0.5));
            let fres_rim = pow(1.0 - max(dot(nb, v), 0.0), 3.8) * (0.16 + 0.22 * metallic + 0.36 * is_glass) * (u.sky_accent.rgb * 0.60 + vec3<f32>(0.44));

            // 4. Live Dynamic HDR Engine & Afterburner Warm Amber Bounce on Aft Hull Cowlings!
            let to_eng = u.bike_light_pos.xyz - in.world_pos;
            let edist = length(to_eng);
            let e_att = u.bike_light_pos.w / (1.0 + edist * edist * 0.017);
            let e_dir = normalize(to_eng);
            let e_ndl = max(dot(nb, e_dir), 0.0) * 0.76 + 0.24;
            let eng_bounce = (kd * e_ndl + ggx_spec(nb, v, e_dir, f0, rough) * 0.72) * u.bike_light_col.rgb * e_att * 1.18;

            return vec4<f32>(direct_sun + planet_fill + back_spec + ambient + fres_rim + eng_bounce, 1.0);
        }

        // Mode 7: True 1024x1024 Normal-Mapped + Roughness + Metallic + Baked-AO ILM Movie-Miniature PBR!
        // `diffuse_tex` (binding 0): RGB = uncompressed 1024x1024 Star Wars hull albedo, A = recessed emissive window mask
        // `lightmap_tex` (binding 1, sampled at uv0): RG = tangent-space normal XY, B = roughness, A = metallic
        // `in.uv1.x`: baked geometric contact AO (0.18..1.0)
        // `in.uv1.y`: surface class (0.0=hull armor, 0.25=clearcoat canopy glass, 0.50=machined titanium, 0.75=scorched bay)
        if (mode == 7) {
            let baked_ao = clamp(in.uv1.x, 0.16, 1.0);
            let surf = in.uv1.y;
            let is_glass = smoothstep(0.14, 0.22, surf) * (1.0 - smoothstep(0.28, 0.38, surf));
            let is_metal = smoothstep(0.40, 0.48, surf) * (1.0 - smoothstep(0.54, 0.64, surf));
            let is_scorch = smoothstep(0.66, 0.74, surf);

            // Exact screen-space cotangent-frame tangent-space normal mapping (zero seam artifacts!)
            let tbn = cotangent_frame(n, dpx_w, dpy_w, dpx_uv, dpy_uv);
            let tn_xy = (nrm_orm.rg * 2.0 - vec2<f32>(1.0)) * mix(1.0, 0.12, is_glass);
            let tn_z = sqrt(max(1.0 - dot(tn_xy, tn_xy), 0.04));
            let nb = normalize(tbn * vec3<f32>(tn_xy, tn_z));

            // Physical albedo, roughness & metallic from 1024/2048/4096px PBR map
            // `bike_light_col.w > 2.5`: full interior module / character room PBR (0..30m, Boarding & Quest Endings!)
            // `bike_light_col.w > 1.5`: Ebon Hawk close-up cockpit PBR (`dist < 4.4m` cabin + `< 10m` bow mandibles)
            let in_interior_room = u.bike_light_col.w > 2.5;
            let in_cockpit_mode = u.bike_light_col.w > 1.5;
            let cockpit_interior = select(
                select(0.0, 1.0 - smoothstep(2.6, 4.4, dist), in_cockpit_mode),
                1.0,
                in_interior_room,
            );
            let cockpit_near = select(
                select(0.0, 1.0 - smoothstep(6.2, 10.0, dist), in_cockpit_mode),
                1.0,
                in_interior_room,
            );

            let raw_luma = dot(albedo_lin, vec3<f32>(0.2126, 0.7152, 0.0722));
            // Exterior ships use 35mm miniature desaturation; close-up cockpit preserves full Cycles PBR chroma!
            var hull_alb = mix(mix(vec3<f32>(raw_luma), albedo_lin, 0.84), albedo_lin, cockpit_near);
            var rough = mix(clamp(nrm_orm.b, 0.14, 0.90), clamp(nrm_orm.b, 0.06, 0.96), cockpit_interior);
            var metallic = mix(clamp(nrm_orm.a, 0.02, 0.94), clamp(nrm_orm.a, 0.0, 0.98), cockpit_interior);

            // Infinite-resolution UV-locked ILM surface patina for exterior ships ONLY
            // (suppressed in close-up cockpit so 2K-4K Cycles-baked leather, metal, & hands stay razor-clean!)
            let uv_fw = uv_fw_all;
            let micro_fade = (1.0 - smoothstep(0.008, 0.032, uv_fw)) * (1.0 - cockpit_near);
            let geom_curv = clamp(n_fw_all * 2.8, 0.0, 1.0) * (1.0 - is_glass) * (1.0 - is_scorch) * (1.0 - cockpit_near);
            let grime_macro = hash31_tex(vec3<f32>(floor(in.uv0 * vec2<f32>(18.0, 18.0)), 3.0));
            let streak_oil = hash31_tex(vec3<f32>(floor(in.uv0 * vec2<f32>(64.0, 10.0)), 11.0));
            let micro_grain = hash31_tex(vec3<f32>(floor(in.uv0 * vec2<f32>(128.0, 128.0)), 17.0));
            let patina = mix(1.0, 0.86 + 0.16 * grime_macro + 0.09 * (streak_oil - 0.5) + 0.07 * (micro_grain - 0.5), micro_fade);
            hull_alb = hull_alb * mix(patina, 1.0, is_glass);
            hull_alb = mix(hull_alb, max(hull_alb * 1.24, vec3<f32>(0.46, 0.48, 0.52)), geom_curv * 0.28);
            rough = clamp(rough + (streak_oil - 0.5) * 0.14 * micro_fade + (0.5 - grime_macro) * 0.10 * micro_fade - geom_curv * 0.18, 0.06, 0.96);
            metallic = clamp(metallic + geom_curv * 0.28, 0.0, 0.98);

            // True Smoked Obsidian-Sapphire Star Wars Optical Canopy Glass (dark head-on, razor sun glint on curves!)
            hull_alb = mix(hull_alb, vec3<f32>(0.004, 0.007, 0.014), is_glass);
            rough = mix(rough, 0.035, is_glass);
            metallic = mix(metallic, 0.02, is_glass);

            // Machined brushed titanium / gunmetal cannons, manifolds, nozzle petals & dish frames
            hull_alb = mix(hull_alb, hull_alb * vec3<f32>(0.88, 0.91, 0.96), is_metal);
            rough = mix(rough, clamp(rough * 0.54, 0.14, 0.30), is_metal);
            metallic = mix(metallic, 0.86, is_metal);

            // Recessed carbon exhaust / dark mechanical trench interiors
            hull_alb = mix(hull_alb, hull_alb * 0.22, is_scorch);
            rough = mix(rough, 0.84, is_scorch);
            metallic = mix(metallic, 0.22, is_scorch);

            let f0 = mix(mix(vec3<f32>(0.04), hull_alb, metallic), vec3<f32>(0.056, 0.068, 0.088), is_glass);
            let kd = (1.0 - metallic) * hull_alb / 3.14159265;
            let ndv = max(dot(nb, v), 0.001);

            // Real 2048x2048 Directional Vacuum Sun Shadow Map (disabled inside cockpit cabin to avoid coarse self-shadow acne!)
            let sun_vis = mix(sample_space_shadow(in.world_pos, n, l), 1.0, cockpit_interior);

            // 1. Blazing High-Contrast Canonical System Star Key Light (sweeps dynamically across cockpit struts & dash!)
            let sun_col = max(u.sun_color.rgb, vec3<f32>(0.88, 0.84, 0.78)) * 4.35;
            let ndl_sun = max(dot(nb, l), 0.0);
            let sun_intake = smoothstep(-0.30, 0.28, dot(n, l) * 0.65 + max(l.y, 0.0) * 0.45);
            let cockpit_sun_scale = mix(1.0, mix(0.24, 0.76, sun_intake), cockpit_interior);
            // Soft organic light wrap on non-metallic skin/leather/linen inside the cockpit
            let sss_mask = cockpit_interior * (1.0 - metallic) * (1.0 - is_glass) * smoothstep(0.28, 0.72, rough);
            let wrap_sun = clamp((dot(nb, l) + 0.38) / 1.38, 0.0, 1.0);
            let sss_fill = kd * wrap_sun * vec3<f32>(1.08, 0.90, 0.78) * 0.16 * sss_mask * sun_col * cockpit_sun_scale;
            let direct_sun = (kd * ndl_sun + ggx_spec(nb, v, l, f0, rough)) * sun_col * sun_vis * cockpit_sun_scale + sss_fill;

            // 2. Underside Planetary Atmospheric Bounce Fill
            let p_dir = normalize(vec3<f32>(-0.60, 0.28, -0.75));
            let ndl_p = max(dot(nb, p_dir), 0.0) * 0.82 + 0.18 * (0.5 + 0.5 * dot(nb, p_dir));
            let planet_fill = (kd * ndl_p + ggx_spec(nb, v, p_dir, f0, clamp(rough + 0.14, 0.22, 0.86)) * 0.28)
                * u.planet_light.rgb * u.planet_light.w * mix(0.26, 0.44, cockpit_interior);

            // 3. Rim Kicker + Crisp Metallic/Clearcoat Specular Environment Reflections
            let rim_dir = normalize(-l * 0.72 + vec3<f32>(0.0, 0.68, 0.26));
            let back_spec = ggx_spec(nb, v, rim_dir, f0, clamp(rough + 0.08, 0.20, 0.80)) * (u.sky_accent.rgb * 0.34 + vec3<f32>(0.12));
            let r_vec = reflect(-v, nb);
            let env_col = space_env_refl(r_vec, l) * mix(0.16, 1.0, sun_vis);
            let fres_schlick = f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - ndv, 0.0, 1.0), 4.8);
            let env_strength = mix(
                mix(0.18 * (1.0 - rough * 0.78), 1.35, is_glass) + metallic * 0.48 * (1.0 - rough * 0.56),
                mix(0.26 * (1.0 - rough * 0.72), 1.35, is_glass) + metallic * 0.68 * (1.0 - rough * 0.52),
                cockpit_interior,
            );
            let env_refl = env_col * fres_schlick * env_strength;

            // 4. Space Vacuum Ambient (exterior) vs Rich Warm-Cool Multi-Bounce Corellian Cabin GI (interior!)
            let hemi_up = 0.48 + 0.52 * (nb.y * 0.5 + 0.5);
            let space_amb = hull_alb * (vec3<f32>(0.008, 0.011, 0.017) + u.sky_accent.rgb * 0.009) * hemi_up;
            let cabin_hemi_col = mix(vec3<f32>(0.054, 0.045, 0.038), vec3<f32>(0.068, 0.084, 0.114), nb.y * 0.5 + 0.5);
            let cabin_amb = hull_alb * (cabin_hemi_col + u.planet_light.rgb * u.planet_light.w * 0.036);
            let ambient = mix(space_amb, cabin_amb, cockpit_interior);
            let cockpit_interior_glass = is_glass * pow(ndv, 2.2) * vec3<f32>(0.065, 0.032, 0.010);

            // 5. Primary Dynamic HDR Point Light (Engine Bounce outside; Warm Cabin Key inside Cockpit / Interior Module!)
            let to_eng = u.bike_light_pos.xyz - in.world_pos;
            let edist = length(to_eng);
            let e_falloff = select(mix(0.022, 0.58, cockpit_interior), 0.032, in_interior_room);
            let e_att = u.bike_light_pos.w / (1.0 + edist * edist * e_falloff);
            let e_dir = normalize(to_eng);
            let e_ndl = max(dot(nb, e_dir), 0.0) * 0.78 + 0.22;
            let eng_bounce = (kd * e_ndl + ggx_spec(nb, v, e_dir, f0, rough) * mix(0.62, 0.85, cockpit_interior))
                * u.bike_light_col.rgb * e_att * mix(0.86, 1.18, cockpit_interior);

            // 5b. Secondary Cool Cyan-Teal Right Co-Pilot Holo / Interior Rim Accent Bounce!
            var holo_bounce = vec3<f32>(0.0);
            if (cockpit_interior > 0.001) {
                let holo_pos = vec3<f32>(u.sky_top.w, u.sky_horizon.w, u.sky_accent.w);
                let to_h = holo_pos - in.world_pos;
                let hdist = length(to_h);
                let h_falloff = select(0.92, 0.048, in_interior_room);
                let h_att = 1.08 / (1.0 + hdist * hdist * h_falloff);
                let h_dir = normalize(to_h);
                let h_ndl = max(dot(nb, h_dir), 0.0) * 0.80 + 0.20;
                holo_bounce = (kd * h_ndl + ggx_spec(nb, v, h_dir, f0, clamp(rough, 0.10, 0.92)) * 0.72)
                    * vec3<f32>(0.24, 0.82, 1.08) * h_att * cockpit_interior;
            }

            // 6. Texture-Baked HDR Emissive Hull Windows / Color-Preserving Cockpit Instruments (`diffuse.a > 0.08`)
            let win_mask = smoothstep(0.08, 0.85, tex.a) * (1.0 - is_glass) * (1.0 - is_scorch);
            let ext_win_col = select(vec3<f32>(2.05, 1.42, 0.68), vec3<f32>(1.95, 0.44, 0.30), u.params.w > 2.5);
            let cockpit_em_col = max(albedo_lin * 3.4, vec3<f32>(0.32, 0.26, 0.16));
            let emissive = mix(ext_win_col, cockpit_em_col, cockpit_interior) * win_mask * 1.15;

            let shaded = (direct_sun + planet_fill + back_spec + ambient + eng_bounce + holo_bounce) * (0.12 + 0.88 * baked_ao)
                + env_refl * (0.38 + 0.62 * baked_ao)
                + cockpit_interior_glass
                + emissive;
            return vec4<f32>(shaded, 1.0);
        }

        // Mode 1 / 0 / 3 in Space: Cook-Torrance GGX PBR Starship & Asteroid Material!
        // Derive physical roughness & metallic response from texture micro-luminance & chroma
        let luma = dot(albedo_lin, vec3<f32>(0.2126, 0.7152, 0.0722));
        let max_c = max(albedo_lin.r, max(albedo_lin.g, albedo_lin.b));
        let min_c = min(albedo_lin.r, min(albedo_lin.g, albedo_lin.b));
        let sat = (max_c - min_c) / max(max_c, 0.001);
        // Low-saturation steel/durasteel reads metallic with brushed sheen; painted/rocky plates read satin-matte
        let metallic = clamp((1.0 - sat * 1.45) * smoothstep(0.04, 0.42, luma) * 0.72, 0.08, 0.76);
        let rough = clamp(0.28 + (1.0 - luma) * 0.34 + sat * 0.14, 0.22, 0.78);
        let f0 = mix(vec3<f32>(0.04), albedo_lin, metallic);
        let kd = (1.0 - metallic) * albedo_lin / 3.14159265;

        // 1. Direct Cinema Solar Key Light
        let sun_col = vec3<f32>(1.0, 0.96, 0.90) * 2.55;
        let ndl_sun = max(dot(n, l), 0.0);
        let direct_sun = (kd * ndl_sun + ggx_spec(n, v, l, f0, rough)) * sun_col;

        // 2. Planetary Atmospheric Bounce Fill Light (classic ILM Star Wars underside planet bounce!)
        let p_dir = normalize(vec3<f32>(-0.62, 0.26, -0.74));
        let ndl_p = max(dot(n, p_dir), 0.0) * 0.72 + 0.28 * (0.5 + 0.5 * dot(n, p_dir));
        let planet_fill = (kd * ndl_p + ggx_spec(n, v, p_dir, f0, clamp(rough + 0.18, 0.3, 0.92)) * 0.45)
            * u.planet_light.rgb * u.planet_light.w;

        // 3. Cool Space Rim Backlight & Subtle Deep-Space Hemisphere Ambient
        let rim_dir = normalize(-l * 0.75 + vec3<f32>(0.0, 0.65, 0.25));
        let back_spec = ggx_spec(n, v, rim_dir, f0, clamp(rough + 0.10, 0.28, 0.85)) * u.sky_accent.rgb * 0.55;
        let ambient = albedo_lin * (vec3<f32>(0.032, 0.042, 0.062) + u.sky_accent.rgb * 0.035) * (0.65 + 0.35 * (n.y * 0.5 + 0.5));
        let fres_rim = pow(1.0 - max(dot(n, v), 0.0), 4.0) * (0.14 + 0.22 * metallic) * (u.sky_accent.rgb * 0.6 + vec3<f32>(0.45));

        // 4. Live Dynamic HDR Engine & Afterburner Bounce Light on Hull Aft Panels!
        let to_eng = u.bike_light_pos.xyz - in.world_pos;
        let edist = length(to_eng);
        let e_att = u.bike_light_pos.w / (1.0 + edist * edist * 0.018);
        let e_dir = normalize(to_eng);
        let e_ndl = max(dot(n, e_dir), 0.0) * 0.75 + 0.25;
        let eng_bounce = (kd * e_ndl + ggx_spec(n, v, e_dir, f0, rough) * 0.8) * u.bike_light_col.rgb * e_att * 1.15;

        let hdr_rgb = direct_sun + planet_fill + back_spec + ambient + fres_rim + eng_bounce;
        let alpha = select(tex.a * clamp(in.tint.r, 0.0, 1.0), 1.0, mode == 3);
        return vec4<f32>(hdr_rgb, alpha);
    }

    // === SWOOP RACING SHADING (Unchanged Authentic Lightmapped KOTOR II Track & Bikes) ===
    let to_bike = u.bike_light_pos.xyz - in.world_pos;
    let bdist = length(to_bike);
    let b_att = u.bike_light_pos.w / (1.0 + bdist * bdist * 0.024);
    let b_ndotl = 0.40 + 0.60 * max(dot(n, normalize(to_bike)), 0.0);
    let bike_bounce = u.bike_light_col.rgb * b_att * b_ndotl * 0.36;

    if (mode == 1) {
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
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    light_dir: vec4<f32>,
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_accent: vec4<f32>,
    params: vec4<f32>,
    bike_light_pos: vec4<f32>,
    bike_light_col: vec4<f32>,
    planet_light: vec4<f32>,
    sun_color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) ndc: vec2<f32>,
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
    out.ndc = p;
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn hash33(p3: vec3<f32>) -> vec3<f32> {
    var p = fract(p3 * vec3<f32>(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}

fn noise3(x: vec3<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let s = f * f * (3.0 - 2.0 * f);
    let n000 = hash33(i + vec3<f32>(0.0, 0.0, 0.0)).x;
    let n100 = hash33(i + vec3<f32>(1.0, 0.0, 0.0)).x;
    let n010 = hash33(i + vec3<f32>(0.0, 1.0, 0.0)).x;
    let n110 = hash33(i + vec3<f32>(1.0, 1.0, 0.0)).x;
    let n001 = hash33(i + vec3<f32>(0.0, 0.0, 1.0)).x;
    let n101 = hash33(i + vec3<f32>(1.0, 0.0, 1.0)).x;
    let n011 = hash33(i + vec3<f32>(0.0, 1.0, 1.0)).x;
    let n111 = hash33(i + vec3<f32>(1.0, 1.0, 1.0)).x;
    let nx00 = mix(n000, n100, s.x);
    let nx10 = mix(n010, n110, s.x);
    let nx01 = mix(n001, n101, s.x);
    let nx11 = mix(n011, n111, s.x);
    return mix(mix(nx00, nx10, s.y), mix(nx01, nx11, s.y), s.z);
}

fn fbm3(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var acc = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i++) {
        acc += amp * noise3(p);
        p = p * 2.07 + vec3<f32>(13.1, -7.4, 5.8);
        amp *= 0.5;
    }
    return acc;
}

fn star_layer_3d(rd: vec3<f32>, scale: f32, density: f32, bright_mult: f32, t: f32) -> vec3<f32> {
    let p = rd * scale;
    let cell = floor(p);
    let f = fract(p);
    let h = hash33(cell);
    if (h.z < density) {
        return vec3<f32>(0.0);
    }
    let center = vec3<f32>(0.18) + h * 0.64;
    let d = length(f - center);
    let core = exp(-d * d * 56.0);
    let halo = exp(-d * 10.5) * 0.16;
    let tw = 0.82 + 0.18 * sin(t * (1.8 + h.x * 3.0) + h.y * 62.8);
    // Realistic O/B/A/G/K blackbody star color temperatures
    var scol = vec3<f32>(0.96, 0.98, 1.0);
    if (h.x < 0.22) {
        scol = vec3<f32>(0.62, 0.80, 1.0);
    } else if (h.x > 0.78) {
        scol = vec3<f32>(1.0, 0.82, 0.56);
    } else if (h.x > 0.64) {
        scol = vec3<f32>(1.0, 0.92, 0.78);
    }
    let rank = (h.z - density) / max(1.0 - density, 0.001);
    let lum = (0.35 + pow(rank, 2.2) * 3.2) * bright_mult * tw;
    return scol * (core + halo) * lum;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    if (u.params.y > 0.5) {
        // === PHOTOREAL 3D RAY-CAST DEEP-SPACE GALAXY, VOLUMETRIC NEBULA & SOLAR CORONA ===
        let far_w = u.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
        let rd = normalize(far_w.xyz / far_w.w - u.cam_pos.xyz);

        // Deep cinema void base
        var col = u.sky_top.rgb * 0.35;

        // Inclined Galactic Plane + 4-Octave Volumetric Cosmic Nebula & Interstellar Dust Lanes
        let gal_y = dot(rd, normalize(vec3<f32>(0.24, 0.86, 0.44)));
        let gal_band = exp(-gal_y * gal_y * 6.5);
        let n_main = fbm3(rd * 3.1 + vec3<f32>(1.4, 0.7, -2.1));
        let n_fine = fbm3(rd * 7.8 + vec3<f32>(-4.2, 2.5, 3.3));
        let dust_lane = smoothstep(0.44, 0.72, n_fine) * exp(-gal_y * gal_y * 22.0);
        let neb_core = pow(clamp(n_main * 1.15 - 0.18, 0.0, 1.0), 1.9) * gal_band;
        let warm_neb = vec3<f32>(0.95, 0.58, 0.30) * 0.065;
        let acc_neb = u.sky_accent.rgb * 0.14;
        col += mix(warm_neb, acc_neb, clamp(n_fine * 1.1, 0.0, 1.0)) * neb_core * (1.0 - dust_lane * 0.78);
        col += u.sky_horizon.rgb * pow(clamp(n_main, 0.0, 1.0), 2.4) * 0.22;

        // 3-Tier Razor-Sharp World-Space 3D Pinpoint Starfield (velvety deep space with jewel-like stars!)
        let t = u.params.x;
        col += star_layer_3d(rd, 95.0,  0.974, 1.35, t);
        col += star_layer_3d(rd, 210.0, 0.964, 0.68, t);
        col += star_layer_3d(rd, 410.0, 0.952, 0.34, t) * (0.40 + 0.95 * gal_band);

        // Blazing Canonical System Star (Crisp Photosphere Disc + Tight Coronal Rays — Deep Velvety Space Contrast!)
        // Fly straight UP into the star (Ace Combat 7 Mihaly style!) and break back onto your pursuers!
        let sun_dir = normalize(u.light_dir.xyz);
        let sun_c = max(u.sun_color.rgb, vec3<f32>(1.0, 0.94, 0.82));
        let sdot = clamp(dot(rd, sun_dir), -1.0, 1.0);
        let s_ang = acos(sdot);
        let disc_r = 0.024;
        // Sharp limb-darkened incandescent solar photosphere disc (tight HDR so bloom never milks out deep space!)
        let disc_t = clamp(s_ang / disc_r, 0.0, 1.0);
        let limb = sqrt(max(1.0 - disc_t * disc_t, 0.0));
        let disc_mask = 1.0 - smoothstep(disc_r * 0.86, disc_r * 1.14, s_ang);
        let photosphere = mix(sun_c * 3.8, vec3<f32>(1.0, 0.99, 0.96) * 11.5, pow(limb, 0.55)) * disc_mask;
        // Crisp radiating coronal plasma streamers tightly hugging the star
        let s_up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun_dir.y) > 0.9);
        let s_right = normalize(cross(s_up_ref, sun_dir));
        let s_up = normalize(cross(sun_dir, s_right));
        let rel = rd - sun_dir * sdot;
        let rx = dot(rel, s_right);
        let ry = dot(rel, s_up);
        let phi = atan2(ry, rx);
        let ray_n = fbm3(vec3<f32>(cos(phi) * 3.8, sin(phi) * 3.8, t * 0.08));
        let ray_fine = 0.5 + 0.5 * sin(phi * 12.0 + ray_n * 5.0 - t * 0.25);
        let corona_rays = exp(-s_ang * 25.0) * (0.35 + 1.05 * ray_n * ray_fine) * 1.15;
        let inner_corona = exp(-s_ang * 48.0) * 2.15;
        let tight_halo = pow(max(sdot, 0.0), 48.0) * 0.28 + pow(max(sdot, 0.0), 16.0) * 0.045;
        let corona_tint = mix(sun_c, vec3<f32>(1.0, 0.72, 0.36), 0.38);
        col += photosphere
            + mix(vec3<f32>(1.0, 0.97, 0.92), sun_c, 0.38) * inner_corona
            + corona_tint * (corona_rays + tight_halo);

        if (u.params.z > 0.01) {
            col = mix(col, vec3<f32>(0.02, 0.12, 0.22), u.params.z * 0.30);
        }
        return vec4<f32>(col, 1.0);
    }

    let y = clamp(1.0 - in.uv.y, 0.0, 1.0);
    var col = mix(u.sky_horizon.rgb, u.sky_top.rgb, pow(y, 0.62));
    let theme = u.params.w;
    let hglow = exp(-pow((y - 0.18) * 6.5, 2.0));
    col += u.sky_accent.rgb * hglow * 0.36;
    if (theme < 0.5) {
        let grid = floor(in.uv * vec2<f32>(280.0, 160.0));
        let h = hash21(grid);
        if (h > 0.992 && y > 0.15) {
            let tw = 0.6 + 0.4 * sin(u.params.x * 2.5 + h * 60.0);
            col += vec3<f32>(0.85, 0.94, 1.0) * tw * ((h - 0.992) / 0.008);
        }
    } else if (theme > 2.5) {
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
    let is_space = u.params.y > 0.5;
    let dist = length(in.world_pos - u.cam_pos.xyz);
    let fog_max = select(700.0, 4800.0, is_space);
    let fog_f = select(clamp((dist - fog_max * 0.28) / (fog_max * 0.72), 0.0, 0.84), 0.0, is_space);
    let mat = i32(in.col.a + 0.5);
    let t = u.params.x;

    // Mat 1: Unlit HDR Emissive (laser bolts, missile cores, sparks, emitter tips)
    if (mat == 1) {
        if (is_space) {
            return vec4<f32>(in.col.rgb * 2.15, 1.0);
        }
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

    // Mat 7: Riveted Hydraulic Jump Ramp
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

    // Mat 8: Crackling High-Voltage Crimson Plasma Barrier Mine
    if (mat == 8) {
        let wave = sin(in.uv.x * 28.0 + t * 22.0) * 0.5 + 0.5;
        let arc = sin(in.uv.x * 52.0 - t * 34.0 + in.uv.y * 12.0) * 0.5 + 0.5;
        let core_line = exp(-pow((in.uv.y - 0.5) * 5.0, 2.0));
        let plasma = mix(vec3<f32>(0.85, 0.08, 0.06), vec3<f32>(1.0, 0.46, 0.14), wave * 0.65 + arc * 0.35)
            + vec3<f32>(1.0, 0.92, 0.78) * core_line * (0.80 + 0.20 * arc);
        return vec4<f32>(mix(plasma, u.sky_horizon.rgb, fog_f * 0.30), 1.0);
    }

    // Mat 9: Volumetric Additive Shock-Diamond Afterburner Plasma Jet!
    if (mat == 9) {
        let radial = 1.0 - abs(in.uv.x - 0.5) * 2.0;
        let core_w = pow(clamp(radial, 0.0, 1.0), 1.70);
        let len_fade = pow(clamp(1.0 - in.uv.y, 0.0, 1.0), 1.25) * smoothstep(0.0, 0.08, in.uv.y);
        let shock = 0.72 + 0.28 * sin(in.uv.y * 26.0 - t * 48.0);
        let core_hot = pow(clamp(radial, 0.0, 1.0), 4.4) * pow(clamp(1.0 - in.uv.y * 1.15, 0.0, 1.0), 1.45);
        let hdr_m = select(1.0, 1.35, is_space);
        let flame = in.col.rgb * (core_w * len_fade * shock * 1.45 * hdr_m)
            + vec3<f32>(1.0, 0.95, 0.86) * (core_hot * 1.45 * hdr_m);
        return vec4<f32>(flame, 1.0);
    }

    // Mat 10: Volumetric Additive Glowing Core Disc / RCS Air Mist / Explosion Fireball!
    if (mat == 10) {
        let rx = abs(in.uv.x - 0.5) * 2.0;
        let ry = abs(in.uv.y - 0.5) * 2.0;
        let falloff = pow(clamp(1.0 - length(vec2<f32>(rx, ry)), 0.0, 1.0), 2.0);
        let hdr_m = select(1.65, 1.85, is_space);
        return vec4<f32>(in.col.rgb * falloff * hdr_m, 1.0);
    }

    if (is_space) {
        // PBR Brushed Titanium / Durasteel Metallic Shading + Real Directional Sun Shadows!
        let base_lin = pow(max(in.col.rgb, vec3<f32>(0.0001)), vec3<f32>(2.2));
        let p_dir = normalize(vec3<f32>(-0.62, 0.26, -0.74));
        let ndl_p = max(dot(n, p_dir), 0.0) * 0.7 + 0.3;
        let spec_k = pow(max(dot(n, h), 0.0), 64.0) * 1.15;
        let fres = pow(1.0 - max(dot(n, v), 0.0), 3.5);
        var sun_vis = 1.0;
        if (u.sun_color.w > 0.0001) {
            let sp = u.light_view_proj * vec4<f32>(in.world_pos + n * u.sun_color.w, 1.0);
            let ndc = sp.xyz / max(sp.w, 1e-5);
            let edge = max(abs(ndc.x), abs(ndc.y));
            if (edge < 0.99 && ndc.z > 0.0 && ndc.z < 1.0) {
                let suv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
                let sh = textureSampleCompareLevel(shadow_tex, shadow_sampler, suv, ndc.z - 0.0005);
                sun_vis = mix(1.0, sh, 1.0 - smoothstep(0.84, 0.99, edge));
            }
        }
        let sun_c = max(u.sun_color.rgb, vec3<f32>(0.9, 0.86, 0.80));
        let in_room_3d = u.bike_light_col.w > 2.5;
        let in_cockpit_3d = select(select(0.0, 1.0 - smoothstep(2.6, 4.4, dist), u.bike_light_col.w > 1.5), 1.0, in_room_3d);
        sun_vis = mix(sun_vis, 1.0, in_cockpit_3d);
        var cabin_fill = vec3<f32>(0.0);
        if (in_cockpit_3d > 0.001) {
            let to_k = u.bike_light_pos.xyz - in.world_pos;
            let kd_l = length(to_k);
            let k_fall = select(0.60, 0.032, in_room_3d);
            let k_att = u.bike_light_pos.w / (1.0 + kd_l * kd_l * k_fall);
            let k_dir = normalize(to_k);
            let k_ndl = max(dot(n, k_dir), 0.0) * 0.78 + 0.22;
            let k_spec = pow(max(dot(n, normalize(k_dir + v)), 0.0), 56.0) * 0.75;
            let to_h = vec3<f32>(u.sky_top.w, u.sky_horizon.w, u.sky_accent.w) - in.world_pos;
            let hd_l = length(to_h);
            let h_fall = select(0.90, 0.048, in_room_3d);
            let h_att = 1.0 / (1.0 + hd_l * hd_l * h_fall);
            let h_ndl = max(dot(n, normalize(to_h)), 0.0) * 0.78 + 0.22;
            cabin_fill = (base_lin * (k_ndl * u.bike_light_col.rgb * k_att + h_ndl * vec3<f32>(0.24, 0.82, 1.08) * h_att)
                + mix(vec3<f32>(0.7), base_lin, 0.5) * k_spec * u.bike_light_col.rgb * k_att) * in_cockpit_3d;
        }
        let lit = base_lin * (vec3<f32>(0.035, 0.045, 0.065) + sun_c * diff * 2.5 * sun_vis + u.planet_light.rgb * u.planet_light.w * ndl_p * 0.50)
            + mix(vec3<f32>(0.7), base_lin, 0.5) * spec_k * sun_vis
            + u.sky_accent.rgb * fres * 0.30
            + cabin_fill;
        return vec4<f32>(lit, 1.0);
    }

    let spec = pow(max(dot(n, h), 0.0), 42.0) * 0.55;
    let lit = in.col.rgb * (hemi + diff * 0.92) + vec3<f32>(0.96, 0.98, 1.0) * spec + u.sky_accent.rgb * rim * 0.25;
    return vec4<f32>(mix(lit, u.sky_horizon.rgb, fog_f), 1.0);
}
"#;

const SHADER_SPACE_POST: &str = r#"
struct PostParams {
    texel: vec2<f32>,
    /// `dir_or_flag.x` / `.y`: blur direction for blur passes; in composite: `x = is_srgb (0 or 1)`, `y = time`
    dir_or_flag: vec2<f32>,
    /// `xy` = system star UV `(0..1)`, `z` = Mihaly sun-facing intensity `(0..1)`, `w` = aspect ratio `w/h`
    sun_screen: vec4<f32>,
    /// `rgb` = system star tint for optical flare & glare veil, `a` = star glare active flag
    sun_tint: vec4<f32>,
};
@group(0) @binding(0) var src_a: texture_2d<f32>;
@group(0) @binding(1) var src_b: texture_2d<f32>;
@group(0) @binding(2) var src_c: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<uniform> pp: PostParams;

struct POut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) vid: u32) -> POut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0)
    );
    var out: POut;
    let p = pts[vid];
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_bloom_extract(in: POut) -> @location(0) vec4<f32> {
    // 4-tap box downsample + soft-knee HDR luminance threshold
    let o = pp.texel * 0.5;
    let c = (textureSample(src_a, samp, in.uv + vec2<f32>(-o.x, -o.y)).rgb
           + textureSample(src_a, samp, in.uv + vec2<f32>( o.x, -o.y)).rgb
           + textureSample(src_a, samp, in.uv + vec2<f32>(-o.x,  o.y)).rgb
           + textureSample(src_a, samp, in.uv + vec2<f32>( o.x,  o.y)).rgb) * 0.25;
    let lum = max(c.r, max(c.g, c.b));
    let thresh = 1.55;
    let knee = 0.36;
    let soft = clamp(lum - thresh + knee, 0.0, 2.0 * knee);
    let contrib = max(lum - thresh, (soft * soft) / (4.0 * knee + 0.0001)) / max(lum, 0.0001);
    return vec4<f32>(c * clamp(contrib, 0.0, 3.0), 1.0);
}

@fragment
fn fs_bloom_blur(in: POut) -> @location(0) vec4<f32> {
    let step_uv = pp.texel * pp.dir_or_flag;
    var acc = textureSample(src_a, samp, in.uv).rgb * 0.227027;
    acc += (textureSample(src_a, samp, in.uv + step_uv * 1.3846).rgb + textureSample(src_a, samp, in.uv - step_uv * 1.3846).rgb) * 0.316216;
    acc += (textureSample(src_a, samp, in.uv + step_uv * 3.2308).rgb + textureSample(src_a, samp, in.uv - step_uv * 3.2308).rgb) * 0.070270;
    return vec4<f32>(acc, 1.0);
}

@fragment
fn fs_anamorphic_blur(in: POut) -> @location(0) vec4<f32> {
    // Wide Star Wars 35mm horizontal anamorphic lens streak!
    let step_x = vec2<f32>(pp.texel.x * 2.8, 0.0);
    var acc = textureSample(src_a, samp, in.uv).rgb * 0.16;
    for (var i = 1; i <= 6; i++) {
        let fi = f32(i);
        let w = exp(-fi * 0.34) * 0.14;
        acc += (textureSample(src_a, samp, in.uv + step_x * fi).rgb + textureSample(src_a, samp, in.uv - step_x * fi).rgb) * w;
    }
    // Subtle optical anamorphic sapphire-warm lens chromatic tint
    return vec4<f32>(acc * vec3<f32>(0.92, 0.96, 1.12), 1.0);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + vec3<f32>(0.03))) / (x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14)), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_composite_aces(in: POut) -> @location(0) vec4<f32> {
    let scene = textureSample(src_a, samp, in.uv).rgb;
    let bloom = textureSample(src_b, samp, in.uv).rgb;
    let anam  = textureSample(src_c, samp, in.uv).rgb;
    // Tight photographic halation (ZERO milky haze over deep black space!)
    var hdr = scene + bloom * 0.22 + anam * 0.11;

    // === ACE COMBAT 7 "MIHALY SUN CLIMB" OPTICAL SOLAR FLARE, ANAMORPHIC STREAK & TIGHT GLARE ===
    let sun_vis = pp.sun_screen.z * pp.sun_tint.a;
    if (sun_vis > 0.01) {
        let s_uv = pp.sun_screen.xy;
        let asp = max(pp.sun_screen.w, 1.0);
        let d = (in.uv - s_uv) * vec2<f32>(asp, 1.0);
        let r = length(d);
        let tint = max(pp.sun_tint.rgb, vec3<f32>(1.0, 0.90, 0.72));

        // 1. Razor-crisp 35mm horizontal sapphire-gold anamorphic star streak (NEVER a milky white bar!)
        let glare_vis = pow(clamp(sun_vis, 0.0, 1.0), 1.60);
        let anam_y = exp(-abs(in.uv.y - s_uv.y) * 230.0);
        let anam_x = exp(-abs(in.uv.x - s_uv.x) * 4.8);
        let streak = mix(tint, vec3<f32>(0.52, 0.80, 1.0), 0.48) * anam_y * anam_x * glare_vis * 0.50;

        // 2. Crisp 4-point cinema cross-diffraction star spikes tightly centered on the solar disc
        let diag1 = exp(-abs(d.x + d.y) * 92.0) * exp(-r * 9.0);
        let diag2 = exp(-abs(d.x - d.y) * 92.0) * exp(-r * 9.0);
        let spikes = tint * (diag1 + diag2) * glare_vis * 0.26;

        // 3. Subtle multi-element optical cinema aperture lens-flare ghosts along sun <-> center axis!
        let axis = vec2<f32>(0.5, 0.5) - s_uv;
        let g1_p = s_uv + axis * 0.62;
        let g2_p = s_uv + axis * 1.38;
        let g3_p = s_uv + axis * 1.82;
        let g1_r = length((in.uv - g1_p) * vec2<f32>(asp, 1.0));
        let g2_r = length((in.uv - g2_p) * vec2<f32>(asp, 1.0));
        let g3_r = length((in.uv - g3_p) * vec2<f32>(asp, 1.0));
        let ghost1 = smoothstep(0.048, 0.014, g1_r) * vec3<f32>(1.0, 0.72, 0.34) * 0.08;
        let ghost2 = exp(-pow((g2_r - 0.078) * 44.0, 2.0)) * vec3<f32>(0.36, 0.78, 1.0) * 0.12;
        let ghost3 = smoothstep(0.036, 0.010, g3_r) * vec3<f32>(1.0, 0.46, 0.24) * 0.10;

        // 4. Focused Mihaly Sun-Climb golden aureole when flying dead-on into the star (preserves velvety deep space!)
        let mihaly = smoothstep(0.76, 0.98, sun_vis);
        let direct_wash = mihaly * exp(-r * 5.2) * mix(tint, vec3<f32>(1.0, 0.80, 0.44), 0.35) * 0.26;
        hdr += streak + spikes + (ghost1 + ghost2 + ghost3) * glare_vis + direct_wash;
    }

    // Cinema exposure + ACES Filmic Tone Mapping + deep 35mm shadow toe (ZERO milky grey blacks!)
    var col = aces_filmic(hdr * 1.12);
    col = pow(col, vec3<f32>(1.06));
    // Gentle 35mm optical vignette
    let centered = (in.uv - vec2<f32>(0.5)) * vec2<f32>(1.28, 1.0);
    let vig = 1.0 - dot(centered, centered) * 0.22;
    col *= clamp(vig, 0.74, 1.0);
    // Whisper-subtle organic 35mm film grain
    let g = fract(sin(dot(in.uv * 1920.0, vec2<f32>(12.9898, 78.233)) + pp.dir_or_flag.y * 7.1) * 43758.5453) - 0.5;
    col = clamp(col + vec3<f32>(g * 0.007), vec3<f32>(0.0), vec3<f32>(1.0));
    if (pp.dir_or_flag.x < 0.5) {
        col = pow(col, vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(col, 1.0);
}
"#;

const SHADER_HUD_2D: &str = r#"
@group(0) @binding(0) var hud_font_tex: texture_2d<f32>;
@group(0) @binding(1) var hud_font_samp: sampler;
struct VIn2D {
    @location(0) pos: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) uv: vec2<f32>,
};
struct VOut2D {
    @builtin(position) clip: vec4<f32>,
    @location(0) col: vec4<f32>,
    @location(1) uv: vec2<f32>,
};
@vertex
fn vs_2d(in: VIn2D) -> VOut2D {
    var out: VOut2D;
    out.clip = vec4<f32>(in.pos, 0.0, 1.0);
    out.col = in.col;
    out.uv = in.uv;
    return out;
}
@fragment
fn fs_2d(in: VOut2D) -> @location(0) vec4<f32> {
    let texel = textureSample(hud_font_tex, hud_font_samp, clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    if (in.uv.x < -0.5) {
        return in.col;
    }
    return vec4<f32>(in.col.rgb * texel.rgb, in.col.a * texel.a);
}
"#;

// --- 3D Mesh Primitives Builder ---------------------------------------------------------------------

pub(crate) struct MeshBuilder {
    pub verts: Vec<Vert3D>,
}

impl MeshBuilder {
    pub(crate) fn new() -> Self {
        Self { verts: Vec::with_capacity(4096) }
    }

    pub(crate) fn push_tri_uv(&mut self, a: Vec3, b: Vec3, c: Vec3, uva: [f32; 2], uvb: [f32; 2], uvc: [f32; 2], col: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n_arr = if n.length_squared() < 1e-6 { [0.0, 1.0, 0.0] } else { n.to_array() };
        self.verts.push(Vert3D { pos: a.to_array(), norm: n_arr, col, uv: uva });
        self.verts.push(Vert3D { pos: b.to_array(), norm: n_arr, col, uv: uvb });
        self.verts.push(Vert3D { pos: c.to_array(), norm: n_arr, col, uv: uvc });
    }

    pub(crate) fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: [f32; 4]) {
        self.push_tri_uv(a, b, c, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], col);
    }

    pub(crate) fn push_quad_uv(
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

    pub(crate) fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: [f32; 4]) {
        self.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], col);
    }

    pub(crate) fn push_box(&mut self, xf: Mat4, half: Vec3, col: [f32; 4]) {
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

    pub(crate) fn push_wedge(&mut self, xf: Mat4, w: f32, h: f32, len: f32, col: [f32; 4]) {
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

    /// Smooth tapered cylinder/frustum along local Z (`z0..z1`) with smooth radial normals (ZERO blocky cubes!).
    pub(crate) fn push_frustum_z(
        &mut self,
        xf: Mat4,
        z0: f32,
        r0: f32,
        z1: f32,
        r1: f32,
        segs: usize,
        col: [f32; 4],
    ) {
        let segs = segs.max(5);
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let (c0, s0) = (a0.cos(), a0.sin());
            let (c1, s1) = (a1.cos(), a1.sin());
            let p00 = xf.transform_point3(Vec3::new(c0 * r0, s0 * r0, z0));
            let p10 = xf.transform_point3(Vec3::new(c1 * r0, s1 * r0, z0));
            let p11 = xf.transform_point3(Vec3::new(c1 * r1, s1 * r1, z1));
            let p01 = xf.transform_point3(Vec3::new(c0 * r1, s0 * r1, z1));
            let n0 = xf.transform_vector3(Vec3::new(c0, s0, 0.0)).normalize_or_zero().to_array();
            let n1 = xf.transform_vector3(Vec3::new(c1, s1, 0.0)).normalize_or_zero().to_array();
            let u0 = i as f32 / segs as f32;
            let u1 = (i + 1) as f32 / segs as f32;
            self.verts.push(Vert3D { pos: p00.to_array(), norm: n0, col, uv: [u0, 0.0] });
            self.verts.push(Vert3D { pos: p10.to_array(), norm: n1, col, uv: [u1, 0.0] });
            self.verts.push(Vert3D { pos: p11.to_array(), norm: n1, col, uv: [u1, 1.0] });
            self.verts.push(Vert3D { pos: p00.to_array(), norm: n0, col, uv: [u0, 0.0] });
            self.verts.push(Vert3D { pos: p11.to_array(), norm: n1, col, uv: [u1, 1.0] });
            self.verts.push(Vert3D { pos: p01.to_array(), norm: n0, col, uv: [u0, 1.0] });
        }
    }

    /// Smooth conical nosecone/tip along local Z (`z_base -> z_tip`) with smooth radial normals.
    pub(crate) fn push_cone_z(
        &mut self,
        xf: Mat4,
        z_base: f32,
        r_base: f32,
        z_tip: f32,
        segs: usize,
        col: [f32; 4],
    ) {
        let segs = segs.max(5);
        let tip = xf.transform_point3(Vec3::new(0.0, 0.0, z_tip));
        let tip_n = xf.transform_vector3(Vec3::new(0.0, 0.0, (z_tip - z_base).signum())).normalize_or_zero().to_array();
        for i in 0..segs {
            let a0 = TAU * (i as f32) / (segs as f32);
            let a1 = TAU * ((i + 1) as f32) / (segs as f32);
            let p0 = xf.transform_point3(Vec3::new(a0.cos() * r_base, a0.sin() * r_base, z_base));
            let p1 = xf.transform_point3(Vec3::new(a1.cos() * r_base, a1.sin() * r_base, z_base));
            let n0 = xf.transform_vector3(Vec3::new(a0.cos(), a0.sin(), 0.35 * (z_tip - z_base).signum())).normalize_or_zero().to_array();
            let n1 = xf.transform_vector3(Vec3::new(a1.cos(), a1.sin(), 0.35 * (z_tip - z_base).signum())).normalize_or_zero().to_array();
            self.verts.push(Vert3D { pos: p0.to_array(), norm: n0, col, uv: [0.0, 0.0] });
            self.verts.push(Vert3D { pos: p1.to_array(), norm: n1, col, uv: [1.0, 0.0] });
            self.verts.push(Vert3D { pos: tip.to_array(), norm: tip_n, col, uv: [0.5, 1.0] });
        }
    }
}

/// Dynamic textured/additive quad/cone emitter for blazing afterburner plasma jets, drift sparks & speed-lines.
pub(crate) struct DynamicTexBatches {
    batches: HashMap<MatKey, Vec<TexVert3D>>,
}

impl DynamicTexBatches {
    pub(crate) fn new() -> Self {
        Self { batches: HashMap::new() }
    }

    pub(crate) fn append_model(&mut self, model: &BakedTexturedModel, xf: Mat4, livery: Option<[f32; 3]>, livery_amt: f32) {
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

    pub(crate) fn into_sorted(self) -> Vec<(MatKey, Vec<TexVert3D>)> {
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

// --- 2D Crisp KOTOR II Proportional Font (`fnt_d16x16b`) & Star Wars HUD Builder -------------------

#[derive(Clone)]
struct KotorArcadeFont {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    ul: Vec<[f32; 2]>,
    lr: Vec<[f32; 2]>,
    font_height: f32,
}

fn extract_arcade_glyph_cells(txi: &tsl_formats::txi::Txi) -> Option<(Vec<[f32; 2]>, Vec<[f32; 2]>, f32)> {
    let list = |key: &str| -> Option<Vec<[f32; 2]>> {
        let rows = &txi.lists.iter().find(|(k, _)| k == key)?.1;
        Some(rows.iter().map(|r| [r.first().copied().unwrap_or(0.0), r.get(1).copied().unwrap_or(0.0)]).collect())
    };
    let ul = list("upperleftcoords")?;
    let lr = list("lowerrightcoords")?;
    if ul.len() < 128 || lr.len() < 128 {
        return None;
    }
    let fh = txi
        .fields
        .iter()
        .rev()
        .find(|(k, _)| k == "fontheight")
        .and_then(|(_, v)| v.split_whitespace().next()?.parse::<f32>().ok())
        .unwrap_or(0.16)
        * 100.0;
    Some((ul, lr, fh.max(8.0)))
}

fn kotor_arcade_font() -> Option<&'static KotorArcadeFont> {
    static FONT: std::sync::OnceLock<Option<KotorArcadeFont>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let game = find_kotor_dir_for_arcade()?;
        let mut res = crate::resources::Resources::new(
            &game,
            None,
            crate::resources::DEFAULT_TEXTURE_PACK,
        )
        .ok()?;
        for name in ["fnt_d16x16b", "dialogfont16x16b", "fnt_d16x16", "dialogfont16x16"] {
            let Some(loaded) = res.texture(name) else { continue };
            let cells = extract_arcade_glyph_cells(&loaded.txi).or_else(|| {
                let tpc = tsl_formats::ResType::from_extension("tpc")?;
                let data = res.resman.read(name, tpc).ok().flatten()?;
                let text = tsl_formats::texture::Texture::parse("tpc", &data).ok()?.txi?;
                extract_arcade_glyph_cells(&tsl_formats::txi::Txi::parse(&text))
            });
            let Some((ul, lr, font_height)) = cells else { continue };
            let Ok(rgba) = loaded.texture.rgba(0, 0) else { continue };
            return Some(KotorArcadeFont {
                width: loaded.texture.width,
                height: loaded.texture.height,
                rgba,
                ul,
                lr,
                font_height,
            });
        }
        None
    })
    .as_ref()
}

pub(crate) struct Hud2D {
    pub verts: Vec<Vert2D>,
    w: f32,
    h: f32,
}

impl Hud2D {
    pub(crate) fn new(w: u32, h: u32) -> Self {
        Self {
            verts: Vec::with_capacity(4096),
            w: w.max(1) as f32,
            h: h.max(1) as f32,
        }
    }

    fn ndc(&self, x: f32, y: f32) -> [f32; 2] {
        [(x / self.w) * 2.0 - 1.0, 1.0 - (y / self.h) * 2.0]
    }

    pub(crate) fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let uv = [-1.0, -1.0];
        self.verts.push(Vert2D { pos: a, col, uv });
        self.verts.push(Vert2D { pos: b, col, uv });
        self.verts.push(Vert2D { pos: c, col, uv });
        self.verts.push(Vert2D { pos: a, col, uv });
        self.verts.push(Vert2D { pos: c, col, uv });
        self.verts.push(Vert2D { pos: d, col, uv });
    }

    pub(crate) fn quad_px(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), col0: [f32; 4], col1: [f32; 4]) {
        let a = self.ndc(p0.0, p0.1);
        let b = self.ndc(p1.0, p1.1);
        let c = self.ndc(p2.0, p2.1);
        let d = self.ndc(p3.0, p3.1);
        let uv = [-1.0, -1.0];
        self.verts.push(Vert2D { pos: a, col: col0, uv });
        self.verts.push(Vert2D { pos: b, col: col0, uv });
        self.verts.push(Vert2D { pos: c, col: col1, uv });
        self.verts.push(Vert2D { pos: a, col: col0, uv });
        self.verts.push(Vert2D { pos: c, col: col1, uv });
        self.verts.push(Vert2D { pos: d, col: col1, uv });
    }

    fn push_font_quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], col: [f32; 4]) {
        let a = self.ndc(x, y);
        let b = self.ndc(x + w, y);
        let c = self.ndc(x + w, y + h);
        let d = self.ndc(x, y + h);
        let [u0, v0, u1, v1] = uv;
        self.verts.push(Vert2D { pos: a, col, uv: [u0, v0] });
        self.verts.push(Vert2D { pos: b, col, uv: [u1, v0] });
        self.verts.push(Vert2D { pos: c, col, uv: [u1, v1] });
        self.verts.push(Vert2D { pos: a, col, uv: [u0, v0] });
        self.verts.push(Vert2D { pos: c, col, uv: [u1, v1] });
        self.verts.push(Vert2D { pos: d, col, uv: [u0, v1] });
    }

    pub(crate) fn line_px(&mut self, a: (f32, f32), b: (f32, f32), half_w: f32, col: [f32; 4]) {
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

    pub(crate) fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, col: [f32; 4]) {
        self.rect(x, y, w, t, col);
        self.rect(x, y + h - t, w, t, col);
        self.rect(x, y, t, h, col);
        self.rect(x + w - t, y, t, h, col);
    }

    /// Fills a convex polygon in pixel space with a smooth vertical top-to-bottom color gradient.
    pub(crate) fn poly_grad(&mut self, pts: &[(f32, f32)], y_top: f32, y_bot: f32, col_top: [f32; 4], col_bot: [f32; 4]) {
        if pts.len() < 3 {
            return;
        }
        let inv_h = 1.0 / (y_bot - y_top).max(1.0);
        let c_at = |y: f32| -> [f32; 4] {
            let t = ((y - y_top) * inv_h).clamp(0.0, 1.0);
            [
                col_top[0] + (col_bot[0] - col_top[0]) * t,
                col_top[1] + (col_bot[1] - col_top[1]) * t,
                col_top[2] + (col_bot[2] - col_top[2]) * t,
                col_top[3] + (col_bot[3] - col_top[3]) * t,
            ]
        };
        let p0 = self.ndc(pts[0].0, pts[0].1);
        let c0 = c_at(pts[0].1);
        let uv = [-1.0, -1.0];
        for i in 1..(pts.len() - 1) {
            let p1 = self.ndc(pts[i].0, pts[i].1);
            let p2 = self.ndc(pts[i + 1].0, pts[i + 1].1);
            self.verts.push(Vert2D { pos: p0, col: c0, uv });
            self.verts.push(Vert2D { pos: p1, col: c_at(pts[i].1), uv });
            self.verts.push(Vert2D { pos: p2, col: c_at(pts[i + 1].1), uv });
        }
    }

    /// Strokes a closed polyline outline in pixel space.
    pub(crate) fn poly_outline(&mut self, pts: &[(f32, f32)], half_w: f32, col: [f32; 4]) {
        if pts.len() < 2 {
            return;
        }
        for i in 0..pts.len() {
            self.line_px(pts[i], pts[(i + 1) % pts.len()], half_w, col);
        }
    }

    /// Strokes a smooth elliptical/circular arc from angle `a0` to `a1` (radians, 0 = +X, +PI/2 = +Y down).
    pub(crate) fn arc_px(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        a0: f32,
        a1: f32,
        segs: usize,
        half_w: f32,
        col: [f32; 4],
    ) {
        let n = segs.max(2);
        for i in 0..n {
            let t0 = a0 + (a1 - a0) * (i as f32 / n as f32);
            let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / n as f32);
            self.line_px(
                (cx + t0.cos() * rx, cy + t0.sin() * ry),
                (cx + t1.cos() * rx, cy + t1.sin() * ry),
                half_w,
                col,
            );
        }
    }

    /// Draws subtle decorative Aurebesh-inspired angular Star Wars micro-glyphs for UI ornamentation.
    pub(crate) fn aurebesh_strip(&mut self, x: f32, y: f32, h: f32, col: [f32; 4], count: usize, seed: usize) {
        let w = h * 0.85;
        let hw = (h * 0.085).clamp(0.45, 0.85);
        for i in 0..count {
            let gx = x + i as f32 * (w + h * 0.35);
            let k = (seed + i * 7) % 6;
            match k {
                0 => {
                    self.line_px((gx, y + h), (gx + w * 0.5, y), hw, col);
                    self.line_px((gx + w * 0.5, y), (gx + w, y + h), hw, col);
                    self.line_px((gx + w * 0.25, y + h * 0.65), (gx + w, y + h * 0.65), hw, col);
                }
                1 => {
                    self.line_px((gx, y), (gx + w, y), hw, col);
                    self.line_px((gx + w * 0.2, y), (gx + w * 0.2, y + h), hw, col);
                    self.line_px((gx + w * 0.2, y + h), (gx + w, y + h * 0.55), hw, col);
                }
                2 => {
                    self.line_px((gx, y + h * 0.2), (gx + w, y + h * 0.2), hw, col);
                    self.line_px((gx + w, y + h * 0.2), (gx + w * 0.4, y + h), hw, col);
                    self.line_px((gx, y + h), (gx + w, y + h), hw, col);
                }
                3 => {
                    self.line_px((gx, y), (gx, y + h), hw, col);
                    self.line_px((gx, y), (gx + w, y + h * 0.35), hw, col);
                    self.line_px((gx + w * 0.35, y + h * 0.55), (gx + w, y + h), hw, col);
                }
                4 => {
                    self.line_px((gx + w * 0.15, y), (gx + w, y), hw, col);
                    self.line_px((gx + w, y), (gx + w * 0.75, y + h), hw, col);
                    self.line_px((gx, y + h * 0.5), (gx + w * 0.85, y + h * 0.5), hw, col);
                }
                _ => {
                    self.line_px((gx, y), (gx + w, y + h * 0.5), hw, col);
                    self.line_px((gx + w, y + h * 0.5), (gx, y + h), hw, col);
                    self.line_px((gx + w * 0.85, y), (gx + w * 0.85, y + h), hw, col);
                }
            }
        }
    }

    /// Measures the exact rendered pixel width of `s` at `scale` using KOTOR II's proportional
    /// `fnt_d16x16b` atlas when available (or vector fallback in headless tests).
    pub(crate) fn measure_text_px(&self, scale: f32, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        if let Some(fd) = kotor_arcade_font() {
            let height = (11.6 * scale).clamp(9.4, 42.0);
            let f_scale = height / fd.font_height;
            let tracking = 0.55 * scale;
            let mut w = 0.0f32;
            for b in s.bytes() {
                if b == b' ' {
                    w += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let gw = (fd.lr[idx][0] - fd.ul[idx][0]).abs() * fd.width as f32 * f_scale;
                    w += gw.max(height * 0.28) + tracking;
                } else {
                    w += height * 0.42 + tracking;
                }
            }
            return (w - tracking).max(0.0);
        }
        (s.len() as f32 * 6.0 - 1.2) * scale
    }

    /// Renders crisp authentic KOTOR II proportional anti-aliased bitmap font (`fnt_d16x16b`) with
    /// soft dark drop shadow (falling back cleanly to geometric vector strokes when headless).
    pub(crate) fn text(&mut self, x: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        if let Some(fd) = kotor_arcade_font() {
            let height = (11.6 * scale).clamp(9.4, 42.0);
            let f_scale = height / fd.font_height;
            let tracking = 0.55 * scale;
            let y_top = y - 1.9 * scale;
            let sh_off = (1.15 * scale).clamp(0.9, 2.2);
            let sh_col = [0.006, 0.014, 0.024, (col[3] * 0.86).clamp(0.0, 0.92)];

            let mut pen = x;
            for b in s.bytes() {
                if b == b' ' {
                    pen += height * 0.34 + tracking;
                    continue;
                }
                let idx = b as usize;
                if idx < fd.ul.len() && idx < fd.lr.len() {
                    let ul = fd.ul[idx];
                    let lr = fd.lr[idx];
                    let gw = (lr[0] - ul[0]).abs() * fd.width as f32 * f_scale;
                    let gh = (ul[1] - lr[1]).abs() * fd.height as f32 * f_scale;
                    let draw_h = if gh > 1.0 { gh } else { height };
                    let uv = [ul[0], ul[1], lr[0], lr[1]];
                    self.push_font_quad(pen + sh_off, y_top + sh_off, gw, draw_h, uv, sh_col);
                    self.push_font_quad(pen, y_top, gw, draw_h, uv, col);
                    pen += gw.max(height * 0.28) + tracking;
                } else {
                    pen += height * 0.42 + tracking;
                }
            }
            return;
        }

        let adv = 6.0 * scale;
        let cw = 4.6 * scale;
        let ch = 6.8 * scale;
        let hw = (0.48 * scale).clamp(0.55, 1.75);
        let sh_off = (0.95 * scale).clamp(0.8, 2.0);
        let sh_col = [0.008, 0.018, 0.028, (col[3] * 0.80).clamp(0.0, 0.88)];

        let mut cx = x;
        for ch_b in s.bytes() {
            let c = ch_b.to_ascii_uppercase();
            if c != b' ' {
                let segs = kotor_vector_glyph(c);
                for &(x0, y0, x1, y1) in segs {
                    self.line_px(
                        (cx + x0 * cw + sh_off, y + y0 * ch + sh_off),
                        (cx + x1 * cw + sh_off, y + y1 * ch + sh_off),
                        hw * 1.15,
                        sh_col,
                    );
                }
                for &(x0, y0, x1, y1) in segs {
                    self.line_px(
                        (cx + x0 * cw, y + y0 * ch),
                        (cx + x1 * cw, y + y1 * ch),
                        hw,
                        col,
                    );
                }
            }
            cx += adv;
        }
    }

    pub(crate) fn text_centered(&mut self, cx: f32, y: f32, scale: f32, col: [f32; 4], s: &str) {
        let total_w = self.measure_text_px(scale, s);
        self.text(cx - total_w * 0.5, y, scale, col, s);
    }

    pub(crate) fn text_centered_fit(
        &mut self,
        cx: f32,
        y: f32,
        max_w: f32,
        base_scale: f32,
        col: [f32; 4],
        s: &str,
    ) {
        let raw_w = self.measure_text_px(base_scale, s);
        let scale = if raw_w > max_w && raw_w > 1.0 {
            (base_scale * (max_w / raw_w)).max(0.85)
        } else {
            base_scale
        };
        self.text_centered(cx, y, scale, col, s);
    }
}

/// Chamfered geometric Star Wars / KOTOR II (`Eurostile` / Old Republic Datapad) normalized vector glyphs.
/// Coordinates are `(x0, y0, x1, y1)` in `[0.0..=1.0]`.
fn kotor_vector_glyph(ch: u8) -> &'static [(f32, f32, f32, f32)] {
    match ch {
        b'A' => &[(0.0, 1.0, 0.0, 0.22), (0.0, 0.22, 0.22, 0.0), (0.22, 0.0, 0.78, 0.0), (0.78, 0.0, 1.0, 0.22), (1.0, 0.22, 1.0, 1.0), (0.0, 0.56, 1.0, 0.56)],
        b'B' => &[(0.0, 0.0, 0.0, 1.0), (0.0, 0.0, 0.78, 0.0), (0.78, 0.0, 0.96, 0.16), (0.96, 0.16, 0.96, 0.36), (0.96, 0.36, 0.78, 0.48), (0.0, 0.48, 0.80, 0.48), (0.80, 0.48, 1.0, 0.62), (1.0, 0.62, 1.0, 0.84), (1.0, 0.84, 0.80, 1.0), (0.80, 1.0, 0.0, 1.0)],
        b'C' => &[(1.0, 0.16, 0.82, 0.0), (0.82, 0.0, 0.18, 0.0), (0.18, 0.0, 0.0, 0.18), (0.0, 0.18, 0.0, 0.82), (0.0, 0.82, 0.18, 1.0), (0.18, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.84)],
        b'D' => &[(0.0, 0.0, 0.0, 1.0), (0.0, 0.0, 0.72, 0.0), (0.72, 0.0, 1.0, 0.24), (1.0, 0.24, 1.0, 0.76), (1.0, 0.76, 0.72, 1.0), (0.72, 1.0, 0.0, 1.0)],
        b'E' => &[(1.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (0.0, 1.0, 1.0, 1.0), (0.0, 0.50, 0.82, 0.50)],
        b'F' => &[(1.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 1.0), (0.0, 0.50, 0.82, 0.50)],
        b'G' => &[(1.0, 0.16, 0.82, 0.0), (0.82, 0.0, 0.18, 0.0), (0.18, 0.0, 0.0, 0.18), (0.0, 0.18, 0.0, 0.82), (0.0, 0.82, 0.18, 1.0), (0.18, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.84), (1.0, 0.84, 1.0, 0.52), (1.0, 0.52, 0.52, 0.52)],
        b'H' => &[(0.0, 0.0, 0.0, 1.0), (1.0, 0.0, 1.0, 1.0), (0.0, 0.50, 1.0, 0.50)],
        b'I' => &[(0.20, 0.0, 0.80, 0.0), (0.50, 0.0, 0.50, 1.0), (0.20, 1.0, 0.80, 1.0)],
        b'J' => &[(0.28, 0.0, 1.0, 0.0), (0.86, 0.0, 0.86, 0.82), (0.86, 0.82, 0.68, 1.0), (0.68, 1.0, 0.18, 1.0), (0.18, 1.0, 0.0, 0.80)],
        b'K' => &[(0.0, 0.0, 0.0, 1.0), (1.0, 0.0, 0.06, 0.52), (0.32, 0.40, 1.0, 1.0)],
        b'L' => &[(0.0, 0.0, 0.0, 1.0), (0.0, 1.0, 1.0, 1.0)],
        b'M' => &[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.50, 0.54), (0.50, 0.54, 1.0, 0.0), (1.0, 0.0, 1.0, 1.0)],
        b'N' => &[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0)],
        b'O' => &[(0.18, 0.0, 0.82, 0.0), (0.82, 0.0, 1.0, 0.18), (1.0, 0.18, 1.0, 0.82), (1.0, 0.82, 0.82, 1.0), (0.82, 1.0, 0.18, 1.0), (0.18, 1.0, 0.0, 0.82), (0.0, 0.82, 0.0, 0.18), (0.0, 0.18, 0.18, 0.0)],
        b'P' => &[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.80, 0.0), (0.80, 0.0, 1.0, 0.16), (1.0, 0.16, 1.0, 0.40), (1.0, 0.40, 0.80, 0.54), (0.80, 0.54, 0.0, 0.54)],
        b'Q' => &[(0.18, 0.0, 0.82, 0.0), (0.82, 0.0, 1.0, 0.18), (1.0, 0.18, 1.0, 0.80), (1.0, 0.80, 0.80, 1.0), (0.80, 1.0, 0.18, 1.0), (0.18, 1.0, 0.0, 0.82), (0.0, 0.82, 0.0, 0.18), (0.0, 0.18, 0.18, 0.0), (0.62, 0.68, 1.02, 1.04)],
        b'R' => &[(0.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.80, 0.0), (0.80, 0.0, 1.0, 0.16), (1.0, 0.16, 1.0, 0.38), (1.0, 0.38, 0.80, 0.52), (0.80, 0.52, 0.0, 0.52), (0.56, 0.52, 1.0, 1.0)],
        b'S' => &[(1.0, 0.14, 0.84, 0.0), (0.84, 0.0, 0.16, 0.0), (0.16, 0.0, 0.0, 0.14), (0.0, 0.14, 0.0, 0.38), (0.0, 0.38, 0.16, 0.49), (0.16, 0.49, 0.84, 0.49), (0.84, 0.49, 1.0, 0.62), (1.0, 0.62, 1.0, 0.86), (1.0, 0.86, 0.84, 1.0), (0.84, 1.0, 0.16, 1.0), (0.16, 1.0, 0.0, 0.86)],
        b'T' => &[(0.0, 0.0, 1.0, 0.0), (0.50, 0.0, 0.50, 1.0)],
        b'U' => &[(0.0, 0.0, 0.0, 0.82), (0.0, 0.82, 0.18, 1.0), (0.18, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.82), (1.0, 0.82, 1.0, 0.0)],
        b'V' => &[(0.0, 0.0, 0.50, 1.0), (0.50, 1.0, 1.0, 0.0)],
        b'W' => &[(0.0, 0.0, 0.16, 1.0), (0.16, 1.0, 0.50, 0.46), (0.50, 0.46, 0.84, 1.0), (0.84, 1.0, 1.0, 0.0)],
        b'X' => &[(0.0, 0.0, 1.0, 1.0), (1.0, 0.0, 0.0, 1.0)],
        b'Y' => &[(0.0, 0.0, 0.50, 0.50), (1.0, 0.0, 0.50, 0.50), (0.50, 0.50, 0.50, 1.0)],
        b'Z' => &[(0.0, 0.0, 1.0, 0.0), (1.0, 0.0, 0.0, 1.0), (0.0, 1.0, 1.0, 1.0)],
        b'0' => &[(0.18, 0.0, 0.82, 0.0), (0.82, 0.0, 1.0, 0.18), (1.0, 0.18, 1.0, 0.82), (1.0, 0.82, 0.82, 1.0), (0.82, 1.0, 0.18, 1.0), (0.18, 1.0, 0.0, 0.82), (0.0, 0.82, 0.0, 0.18), (0.0, 0.18, 0.18, 0.0), (0.18, 0.82, 0.82, 0.18)],
        b'1' => &[(0.22, 0.20, 0.54, 0.0), (0.54, 0.0, 0.54, 1.0), (0.20, 1.0, 0.88, 1.0)],
        b'2' => &[(0.0, 0.16, 0.18, 0.0), (0.18, 0.0, 0.82, 0.0), (0.82, 0.0, 1.0, 0.16), (1.0, 0.16, 1.0, 0.38), (1.0, 0.38, 0.0, 0.94), (0.0, 0.94, 0.0, 1.0), (0.0, 1.0, 1.0, 1.0)],
        b'3' => &[(0.0, 0.14, 0.18, 0.0), (0.18, 0.0, 0.84, 0.0), (0.84, 0.0, 1.0, 0.16), (1.0, 0.16, 1.0, 0.36), (1.0, 0.36, 0.82, 0.49), (0.34, 0.49, 0.82, 0.49), (0.82, 0.49, 1.0, 0.62), (1.0, 0.62, 1.0, 0.84), (1.0, 0.84, 0.84, 1.0), (0.84, 1.0, 0.18, 1.0), (0.18, 1.0, 0.0, 0.86)],
        b'4' => &[(0.74, 1.0, 0.74, 0.0), (0.74, 0.0, 0.0, 0.64), (0.0, 0.64, 1.0, 0.64)],
        b'5' => &[(1.0, 0.0, 0.04, 0.0), (0.04, 0.0, 0.04, 0.46), (0.04, 0.46, 0.82, 0.46), (0.82, 0.46, 1.0, 0.60), (1.0, 0.60, 1.0, 0.84), (1.0, 0.84, 0.82, 1.0), (0.82, 1.0, 0.16, 1.0), (0.16, 1.0, 0.0, 0.86)],
        b'6' => &[(0.96, 0.14, 0.80, 0.0), (0.80, 0.0, 0.18, 0.0), (0.18, 0.0, 0.0, 0.18), (0.0, 0.18, 0.0, 0.84), (0.0, 0.84, 0.18, 1.0), (0.18, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.84), (1.0, 0.84, 1.0, 0.60), (1.0, 0.60, 0.82, 0.48), (0.82, 0.48, 0.0, 0.48)],
        b'7' => &[(0.0, 0.0, 1.0, 0.0), (1.0, 0.0, 0.34, 1.0)],
        b'8' => &[(0.18, 0.0, 0.82, 0.0), (0.82, 0.0, 1.0, 0.16), (1.0, 0.16, 1.0, 0.36), (1.0, 0.36, 0.82, 0.49), (0.82, 0.49, 0.18, 0.49), (0.18, 0.49, 0.0, 0.36), (0.0, 0.36, 0.0, 0.16), (0.0, 0.16, 0.18, 0.0), (0.18, 0.49, 0.0, 0.62), (0.0, 0.62, 0.0, 0.84), (0.0, 0.84, 0.18, 1.0), (0.18, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.84), (1.0, 0.84, 1.0, 0.62), (1.0, 0.62, 0.82, 0.49)],
        b'9' => &[(0.04, 0.86, 0.20, 1.0), (0.20, 1.0, 0.82, 1.0), (0.82, 1.0, 1.0, 0.82), (1.0, 0.82, 1.0, 0.16), (1.0, 0.16, 0.82, 0.0), (0.82, 0.0, 0.18, 0.0), (0.18, 0.0, 0.0, 0.16), (0.0, 0.16, 0.0, 0.40), (0.0, 0.40, 0.18, 0.52), (0.18, 0.52, 1.0, 0.52)],
        b':' => &[(0.50, 0.22, 0.50, 0.34), (0.50, 0.68, 0.50, 0.80)],
        b'.' => &[(0.44, 0.86, 0.56, 0.98)],
        b',' => &[(0.54, 0.82, 0.38, 1.06)],
        b'-' => &[(0.12, 0.50, 0.88, 0.50)],
        b'+' => &[(0.12, 0.50, 0.88, 0.50), (0.50, 0.22, 0.50, 0.78)],
        b'/' => &[(0.14, 1.0, 0.86, 0.0)],
        b'%' => &[(0.10, 0.98, 0.90, 0.02), (0.10, 0.08, 0.30, 0.08), (0.30, 0.08, 0.30, 0.28), (0.30, 0.28, 0.10, 0.28), (0.10, 0.28, 0.10, 0.08), (0.70, 0.72, 0.90, 0.72), (0.90, 0.72, 0.90, 0.92), (0.90, 0.92, 0.70, 0.92), (0.70, 0.92, 0.70, 0.72)],
        b'[' => &[(0.74, 0.0, 0.28, 0.0), (0.28, 0.0, 0.28, 1.0), (0.28, 1.0, 0.74, 1.0)],
        b']' => &[(0.26, 0.0, 0.72, 0.0), (0.72, 0.0, 0.72, 1.0), (0.72, 1.0, 0.26, 1.0)],
        b'!' => &[(0.50, 0.0, 0.50, 0.68), (0.50, 0.88, 0.50, 1.0)],
        b'|' => &[(0.50, 0.0, 0.50, 1.0)],
        b'#' => &[(0.26, 0.0, 0.26, 1.0), (0.74, 0.0, 0.74, 1.0), (0.04, 0.32, 0.96, 0.32), (0.04, 0.68, 0.96, 0.68)],
        b'(' => &[(0.72, 0.0, 0.36, 0.24), (0.36, 0.24, 0.36, 0.76), (0.36, 0.76, 0.72, 1.0)],
        b')' => &[(0.28, 0.0, 0.64, 0.24), (0.64, 0.24, 0.64, 0.76), (0.64, 0.76, 0.28, 1.0)],
        b'\'' => &[(0.50, 0.0, 0.44, 0.28)],
        b'&' => &[(0.96, 1.0, 0.14, 0.26), (0.14, 0.26, 0.34, 0.0), (0.34, 0.0, 0.68, 0.0), (0.68, 0.0, 0.76, 0.22), (0.76, 0.22, 0.06, 0.64), (0.06, 0.64, 0.18, 1.0), (0.18, 1.0, 0.68, 1.0), (0.68, 1.0, 1.0, 0.56)],
        b'?' => &[(0.08, 0.18, 0.24, 0.0), (0.24, 0.0, 0.82, 0.0), (0.82, 0.0, 0.96, 0.18), (0.96, 0.18, 0.96, 0.38), (0.96, 0.38, 0.50, 0.56), (0.50, 0.56, 0.50, 0.72), (0.50, 0.88, 0.50, 1.0)],
        _ => &[],
    }
}

// --- #9 Podracer-Style 1-Lap Timed Swoop Repulsor Bike Circuit --------------------------------------

#[derive(Clone, Copy, Debug)]
struct TrackObstacle {
    u: f32,
    base_lane: f32,
    lane: f32,
    half_w: f32,
    is_ramp: bool,
    /// Full-width low plasma hurdle (Master/Apex: MUST repulsor-jump over it!).
    is_hurdle: bool,
    /// Dynamic lateral sweep amplitude & frequency (rad/s) for Master/Apex moving plasma sweepers!
    move_amp: f32,
    move_freq: f32,
    move_phase: f32,
    triggered: bool,
}

impl TrackObstacle {
    fn static_obs(u: f32, lane: f32, half_w: f32, is_ramp: bool) -> Self {
        Self {
            u,
            base_lane: lane,
            lane,
            half_w,
            is_ramp,
            is_hurdle: false,
            move_amp: 0.0,
            move_freq: 0.0,
            move_phase: 0.0,
            triggered: false,
        }
    }

    fn sweeper(u: f32, base_lane: f32, half_w: f32, amp: f32, freq: f32, phase: f32) -> Self {
        Self {
            u,
            base_lane,
            lane: base_lane,
            half_w,
            is_ramp: false,
            is_hurdle: false,
            move_amp: amp,
            move_freq: freq,
            move_phase: phase,
            triggered: false,
        }
    }

    fn hurdle(u: f32) -> Self {
        Self {
            u,
            base_lane: 0.0,
            lane: 0.0,
            half_w: 10.4,
            is_ramp: false,
            is_hurdle: true,
            move_amp: 0.0,
            move_freq: 0.0,
            move_phase: 0.0,
            triggered: false,
        }
    }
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
/// and upgraded shifted + boosted + drifted runs smash the 38.00 s Telos record (~32..37 s)!
const CIRCUIT_LENGTH_M: f32 = 5000.0;

/// Pure-ASCII comma-grouped credits formatter for Swoop HUD & Reclaim Bounty strips.
fn format_credits_ascii(credits: u32) -> String {
    let digits = credits.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Truncates an ASCII HUD label cleanly without ever splitting or overflowing its box.
fn truncate_ascii(s: &str, max_chars: usize) -> String {
    let clean: String = s
        .chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect();
    if clean.len() <= max_chars {
        clean
    } else if max_chars <= 2 {
        clean[..max_chars].to_string()
    } else {
        format!("{}..", &clean[..max_chars - 2])
    }
}

/// Portable HUD view-model for Entry #69 Living Leaderboards, Rival Reclaim Bounties, and
/// HoloNet Upset banners (shared between `build_scene` rendering and headless unit tests).
#[derive(Clone, Debug)]
pub(crate) struct SwoopHudLivingSummary {
    pub(crate) bounty_active_live: bool,
    pub(crate) show_upset_banner: bool,
    pub(crate) upset_banner_text: Option<String>,
    pub(crate) top_right_title: String,
    pub(crate) top_right_badge: String,
    pub(crate) top_right_footer: String,
    pub(crate) finish_header: String,
    pub(crate) finish_wire_strip: String,
    pub(crate) reclaimed_bounty: bool,
    pub(crate) rows: Vec<SwoopBoardRow>,
    pub(crate) highlighted_lap_cs: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct SwoopRaceState {
    pub track: SwoopTrack,
    pub league: SwoopLeague,
    pub build: SwoopBuild,
    pub prev_best_s: Option<f32>,
    pub master_unlocked: bool,
    pub apex_unlocked: bool,
    pub leaderboard: SwoopLeaderboardSnapshot,
    pub last_run_outcome: Option<SwoopRunOutcome>,
    last_finished_lap_s: Option<f32>,
    pre_race_target_s: f32,
    pre_race_bounty_active: bool,
    pre_race_rival_name: &'static str,
    pre_race_comeback_tier: u8,
    pre_race_bounty_credits: u32,
    /// Seconds remaining for the opening HoloNet Upset Banner once racing begins.
    holonet_banner_timer: f32,
    pub elapsed: f32,
    pub finished: bool,
    pub finish_place: u8,
    pub best_lap_s: f32,
    /// Post-run skill & style rating counters (`S+` / `S` / `A` / `B` / `C`).
    pub perfect_shifts: u32,
    pub hyper_drifts: u32,
    pub clean_jumps: u32,
    pub hits_taken: u32,
    pub top_speed_kmh: f32,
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
    pub paused: bool,
    racers: Vec<SwoopRacer>,
    /// `(u, lane, triggered)`: each accelerator pad fires its surge once per lap.
    boost_pads: Vec<(f32, f32, bool)>,
    obstacles: Vec<TrackObstacle>,
}

/// Dedicated Swoop gamepad state merged cleanly with keyboard inputs (never wipes `PhaseDArcadeHost::keys`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SwoopPadInput {
    pub active: bool,
    pub steer: f32,
    pub throttle: bool,
    pub brake: bool,
    pub drift: bool,
    pub jump: bool,
    pub shift: bool,
    pub boost: bool,
}

impl SwoopRaceState {
    pub fn new(track: SwoopTrack, build: SwoopBuild) -> Self {
        Self::new_with_best(track, build, None)
    }

    pub fn new_with_best(track: SwoopTrack, build: SwoopBuild, prev_best_s: Option<f32>) -> Self {
        let board = SwoopLeaderboardSnapshot::default_for_track(track, prev_best_s);
        Self::new_internal(
            track,
            SwoopLeague::Standard,
            build,
            prev_best_s,
            0.0,
            false,
            false,
            board,
        )
    }

    pub fn new_league(track: SwoopTrack, league: SwoopLeague, build: SwoopBuild) -> Self {
        let board = SwoopLeaderboardSnapshot::default_for_track(track, None);
        Self::new_internal(track, league, build, None, 0.0, true, true, board)
    }

    /// Launches a full standalone-arcade race with the 3-2-1-GO starting grid & Turbo Launch window!
    pub fn new_live(
        track: SwoopTrack,
        league: SwoopLeague,
        build: SwoopBuild,
        prev_best_s: Option<f32>,
        master_unlocked: bool,
        apex_unlocked: bool,
    ) -> Self {
        let board = SwoopLeaderboardSnapshot::default_for_track(track, prev_best_s);
        Self::new_live_with_board(
            track,
            league,
            build,
            prev_best_s,
            master_unlocked,
            apex_unlocked,
            board,
        )
    }

    /// Launches a full 3-2-1-GO race wired to the live Entry #69 `SwoopLeaderboardSnapshot`
    /// (Top-4 player runs, canon KOTOR II pros, active Rival Comeback target & HoloNet upset).
    pub fn new_live_with_board(
        track: SwoopTrack,
        league: SwoopLeague,
        build: SwoopBuild,
        prev_best_s: Option<f32>,
        master_unlocked: bool,
        apex_unlocked: bool,
        leaderboard: SwoopLeaderboardSnapshot,
    ) -> Self {
        let effective_best = leaderboard.player_runs_s.first().copied().or(prev_best_s);
        Self::new_internal(
            track,
            league,
            build,
            effective_best,
            2.55,
            master_unlocked,
            apex_unlocked,
            leaderboard,
        )
    }

    pub fn skip_countdown(&mut self) {
        self.countdown_s = 0.0;
        self.countdown_stage = 0;
        self.go_flash_t = 0.0;
    }

    fn target_record_s(&self) -> f32 {
        self.pre_race_target_s
    }

    pub(crate) fn living_hud_summary(&self) -> SwoopHudLivingSummary {
        let (board_view, outcome_view) = if self.finished {
            if let Some(out) = self.last_run_outcome {
                (self.leaderboard.clone(), Some(out))
            } else if self.best_lap_s > 1.0 && self.best_lap_s < 250.0 {
                let mut cloned = self.leaderboard.clone();
                let out = cloned.apply_local_run(self.best_lap_s, self.league);
                (cloned, Some(out))
            } else {
                (self.leaderboard.clone(), None)
            }
        } else {
            (self.leaderboard.clone(), None)
        };

        let rows = board_view.rows(&board_view.player_name);
        let bounty_active_live =
            self.league == SwoopLeague::Standard && board_view.rival_reclaim_active;
        let show_upset_banner = !self.finished
            && bounty_active_live
            && (self.countdown_s > 0.0 || self.holonet_banner_timer > 0.0);

        let upset_banner_text = if bounty_active_live {
            let raw = board_view.upset_headline.clone().unwrap_or_else(|| {
                let mark = board_view
                    .rival_reclaim_time_s
                    .unwrap_or(self.pre_race_target_s);
                format!(
                    "[TRACK RECORD BROKEN] {} reclaimed #1 on {} -- beat {} for {} cr!",
                    board_view.rival_reclaim_name,
                    self.track.short_name(),
                    SwoopTrack::format_time(mark),
                    format_credits_ascii(board_view.reclaim_bounty_credits),
                )
            });
            Some(raw.to_ascii_uppercase())
        } else {
            None
        };

        let top_right_title = if bounty_active_live {
            format!("RIVAL BOUNTY T{}/3", board_view.comeback_tier.clamp(1, 3))
        } else {
            match self.league {
                SwoopLeague::Standard => "LIVING STANDINGS".to_string(),
                SwoopLeague::Master => "MASTER BOARD".to_string(),
                SwoopLeague::Apex => "APEX BOARD".to_string(),
            }
        };

        let top_right_badge = if bounty_active_live {
            format!("{} CR", format_credits_ascii(board_view.reclaim_bounty_credits))
        } else {
            format!("{}/4 RUNS", board_view.player_runs_s.len().min(4))
        };

        let top_right_footer = if bounty_active_live {
            format!(
                "BEAT {} -> +{} CR",
                truncate_ascii(&board_view.rival_reclaim_name.to_ascii_uppercase(), 11),
                format_credits_ascii(board_view.reclaim_bounty_credits),
            )
        } else if let Some(pb) = board_view.player_runs_s.first() {
            format!("YOUR PB: {}", SwoopTrack::format_time(*pb))
        } else {
            format!("TARGET: {}", SwoopTrack::format_time(self.pre_race_target_s))
        };

        let beat = self.best_lap_s <= self.pre_race_target_s;
        let reclaimed_bounty = outcome_view.is_some_and(|o| o.reclaimed_comeback_bounty);
        let reclaimed_cr = outcome_view.map_or(0, |o| o.reclaim_credits_awarded);
        let already_champ = self
            .prev_best_s
            .is_some_and(|pb| pb <= self.track.target_record_s());
        let new_pb = outcome_view.is_some_and(|o| o.new_personal_best);
        let entered_top4 = outcome_view.is_some_and(|o| o.entered_top4);

        let finish_header = match self.league {
            SwoopLeague::Apex => {
                if beat {
                    "APEX OVERDRIVE LEGEND CLEARED!!".to_string()
                } else {
                    "APEX OVERDRIVE COMPLETE".to_string()
                }
            }
            SwoopLeague::Master => {
                if beat {
                    "MASTER CLASS GAUNTLET CONQUERED!".to_string()
                } else {
                    "MASTER CLASS RUN COMPLETE".to_string()
                }
            }
            SwoopLeague::Standard => {
                if reclaimed_bounty {
                    format!(
                        "#1 RECLAIMED FROM {}! +{} CR PURSE!",
                        self.pre_race_rival_name.to_ascii_uppercase(),
                        format_credits_ascii(reclaimed_cr),
                    )
                } else if self.pre_race_bounty_active {
                    format!(
                        "RIVAL {} STILL HOLDS #1 ({})",
                        self.pre_race_rival_name.to_ascii_uppercase(),
                        SwoopTrack::format_time(self.pre_race_target_s),
                    )
                } else if beat && !already_champ {
                    "NEW #1 TRACK CHAMPION! MASTER UNLOCKED!".to_string()
                } else if beat && new_pb {
                    "NEW PERSONAL BEST! (#1 RECORD UPDATED)".to_string()
                } else if beat {
                    "RUN COMPLETE (#1 RECORD HELD)".to_string()
                } else if new_pb {
                    "NEW PERSONAL BEST! TOP-4 BOARD UPDATED".to_string()
                } else if entered_top4 {
                    "RUN COMPLETE - TOP-4 BOARD UPDATED".to_string()
                } else {
                    "RUN COMPLETE!".to_string()
                }
            }
        };

        let finish_wire_strip = match self.league {
            SwoopLeague::Standard => {
                if reclaimed_bounty {
                    format!(
                        "HOLONET WIRE: {} RECLAIMS #1 OVER {} ON {} (+{} CR)",
                        board_view.player_name.to_ascii_uppercase(),
                        self.pre_race_rival_name.to_ascii_uppercase(),
                        self.track.short_name().to_ascii_uppercase(),
                        format_credits_ascii(reclaimed_cr),
                    )
                } else if bounty_active_live {
                    format!(
                        "RIVAL BOUNTY ACTIVE [TIER {}/3]: BEAT {} ({}) FOR {} CR",
                        self.pre_race_comeback_tier.clamp(1, 3),
                        self.pre_race_rival_name.to_ascii_uppercase(),
                        SwoopTrack::format_time(self.pre_race_target_s),
                        format_credits_ascii(self.pre_race_bounty_credits),
                    )
                } else {
                    format!(
                        "LIVING BOARD: {} CANON PROS + {}/4 PERSONAL RUNS LOGGED",
                        self.track.canon_racer_names().len(),
                        board_view.player_runs_s.len().min(4),
                    )
                }
            }
            SwoopLeague::Master => {
                "MASTER CLASS RUN - STANDARD LIVING BOARD & RECLAIM BOUNTIES UNCHANGED".to_string()
            }
            SwoopLeague::Apex => {
                "APEX OVERDRIVE RUN - STANDARD LIVING BOARD & RECLAIM BOUNTIES UNCHANGED"
                    .to_string()
            }
        };

        let highlighted_lap_cs = if self.finished && entered_top4 {
            self.last_finished_lap_s
                .or((self.best_lap_s > 1.0 && self.best_lap_s < 250.0).then_some(self.best_lap_s))
                .map(|t| (t.clamp(0.0, 255.99) * 100.0).round() as u32)
        } else {
            None
        };

        SwoopHudLivingSummary {
            bounty_active_live,
            show_upset_banner,
            upset_banner_text,
            top_right_title,
            top_right_badge,
            top_right_footer,
            finish_header,
            finish_wire_strip,
            reclaimed_bounty,
            rows,
            highlighted_lap_cs,
        }
    }

    pub fn skill_grade(&self) -> (&'static str, [f32; 4]) {
        let par = self.target_record_s();
        if self.best_lap_s <= par
            && self.hits_taken == 0
            && (self.perfect_shifts >= 3 || self.hyper_drifts >= 1)
        {
            ("S+ LEGENDARY ACE", [1.0, 0.88, 0.24, 1.0])
        } else if self.best_lap_s <= par {
            ("S  ELITE ACE", [0.28, 1.0, 0.92, 1.0])
        } else if self.best_lap_s <= par + 2.5 {
            ("A  PRO RACER", [0.34, 1.0, 0.48, 1.0])
        } else if self.best_lap_s <= par + 6.0 {
            ("B  CONTENDER", [1.0, 0.72, 0.24, 1.0])
        } else {
            ("C  ROOKIE RUN", [0.76, 0.84, 0.92, 1.0])
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new_internal(
        track: SwoopTrack,
        league: SwoopLeague,
        build: SwoopBuild,
        prev_best_s: Option<f32>,
        countdown_s: f32,
        master_unlocked: bool,
        apex_unlocked: bool,
        leaderboard: SwoopLeaderboardSnapshot,
    ) -> Self {
        let pre_race_bounty_active =
            league == SwoopLeague::Standard && leaderboard.rival_reclaim_active;
        let pre_race_target_s = leaderboard.active_record_s(league);
        let pre_race_rival_name = leaderboard.rival_reclaim_name;
        let pre_race_comeback_tier = leaderboard.comeback_tier;
        let pre_race_bounty_credits = if pre_race_bounty_active {
            leaderboard.reclaim_bounty_credits
        } else {
            0
        };

        let canon = track.canon_racer_names();
        let (r1_name, r2_name) = match league {
            SwoopLeague::Standard => {
                if pre_race_bounty_active {
                    let challenger = leaderboard.rival_reclaim_name;
                    let wing = if canon[2].eq_ignore_ascii_case(challenger) {
                        canon[1]
                    } else {
                        canon[2]
                    };
                    (wing, challenger)
                } else {
                    (canon[1], canon[2])
                }
            }
            SwoopLeague::Master => ("[ACE] KHOR-VEX", "[MASTER] ZHAR-KESS"),
            SwoopLeague::Apex => ("[APEX] PHANTOM-01", "[APEX] GHOST-ZERO"),
        };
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
        let rec_speed = CIRCUIT_LENGTH_M / pre_race_target_s;
        let (r1_mul, r2_mul) = match league {
            SwoopLeague::Standard => (0.94f32, 1.00f32),
            SwoopLeague::Master => (0.96, 1.00),
            SwoopLeague::Apex => (0.97, 1.00),
        };
        for (rname, u0, lane, col, mul) in [
            (r1_name, 0.013f32, -4.4f32, [0.95, 0.56, 0.12], r1_mul),
            (r2_name, 0.019f32, 4.4f32, [0.20, 0.86, 0.96], r2_mul),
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
            (0.036, -2.6, false),
            (0.088, 2.8, false),
            (0.142, 0.0, false),
            (0.198, -3.2, false),
            (0.256, 2.8, false),
            (0.318, -1.6, false),
            (0.378, 2.2, false),
            // Inside apex pads along the 26-deg banked right-hand orbital hairpin (+lane = inner right apex!)
            (0.465, 3.8, false),
            (0.540, 4.4, false),
            (0.620, 4.0, false),
            (0.695, 2.2, false),
            // Return S-chicane & Finish Chute pads
            (0.762, -3.0, false),
            (0.828, 2.8, false),
            (0.892, -2.0, false),
            (0.948, 0.0, false),
        ];

        // Standard: 14 classic mines & jump ramps.
        // Master: 20 hazards with moving crimson plasma sweepers + 3 full-width JUMP HURDLES!
        // Apex: 24 no-limits hazards with fast sweeping plasma barriers + 5 full-width JUMP HURDLES!
        let obstacles = match league {
            SwoopLeague::Standard => vec![
                TrackObstacle::static_obs(0.068, 0.0, 3.1, false),
                TrackObstacle::static_obs(0.122, -3.0, 3.1, false),
                TrackObstacle::static_obs(0.174, 0.0, 3.0, true),
                TrackObstacle::static_obs(0.232, 2.6, 3.2, false),
                TrackObstacle::static_obs(0.292, -2.4, 3.2, false),
                TrackObstacle::static_obs(0.354, 0.0, 3.0, true),
                TrackObstacle::static_obs(0.440, -1.6, 3.1, false),
                TrackObstacle::static_obs(0.510, -2.2, 3.2, false),
                TrackObstacle::static_obs(0.585, 0.0, 3.0, true),
                TrackObstacle::static_obs(0.662, 2.2, 3.2, false),
                TrackObstacle::static_obs(0.736, -2.0, 3.2, false),
                TrackObstacle::static_obs(0.800, 1.8, 3.2, false),
                TrackObstacle::static_obs(0.862, 0.0, 3.1, true),
                TrackObstacle::static_obs(0.922, -2.2, 3.2, false),
            ],
            SwoopLeague::Master => vec![
                TrackObstacle::sweeper(0.064, 0.0, 3.4, 5.2, 2.1, 0.0),
                TrackObstacle::static_obs(0.104, -3.2, 3.3, false),
                TrackObstacle::hurdle(0.148),
                TrackObstacle::static_obs(0.184, 0.0, 3.2, true),
                TrackObstacle::sweeper(0.224, 0.0, 3.5, 5.6, 2.4, 1.1),
                TrackObstacle::static_obs(0.268, 3.0, 3.3, false),
                TrackObstacle::sweeper(0.312, 0.0, 3.5, 5.4, 2.2, 2.3),
                TrackObstacle::static_obs(0.356, 0.0, 3.2, true),
                TrackObstacle::hurdle(0.402),
                TrackObstacle::sweeper(0.448, 0.0, 3.4, 4.8, 2.0, 0.6),
                TrackObstacle::static_obs(0.495, -2.8, 3.4, false),
                TrackObstacle::sweeper(0.542, 0.0, 3.5, 5.0, 2.3, 1.9),
                TrackObstacle::static_obs(0.586, 0.0, 3.2, true),
                TrackObstacle::static_obs(0.634, 2.6, 3.4, false),
                TrackObstacle::sweeper(0.684, 0.0, 3.5, 5.2, 2.5, 0.4),
                TrackObstacle::hurdle(0.736),
                TrackObstacle::sweeper(0.788, 0.0, 3.6, 5.6, 2.4, 2.7),
                TrackObstacle::static_obs(0.842, 0.0, 3.2, true),
                TrackObstacle::sweeper(0.892, 0.0, 3.5, 5.5, 2.6, 1.5),
                TrackObstacle::static_obs(0.938, 2.2, 3.4, false),
            ],
            SwoopLeague::Apex => vec![
                TrackObstacle::sweeper(0.056, 0.0, 3.6, 5.8, 3.1, 0.0),
                TrackObstacle::hurdle(0.094),
                TrackObstacle::sweeper(0.132, 0.0, 3.7, 6.0, 3.4, 1.4),
                TrackObstacle::static_obs(0.172, 0.0, 3.3, true),
                TrackObstacle::sweeper(0.206, 0.0, 3.7, 6.0, 3.6, 2.6),
                TrackObstacle::sweeper(0.246, 0.0, 3.6, 5.8, 3.2, 0.5),
                TrackObstacle::hurdle(0.288),
                TrackObstacle::sweeper(0.326, 0.0, 3.8, 6.2, 3.5, 1.8),
                TrackObstacle::static_obs(0.362, 0.0, 3.3, true),
                TrackObstacle::sweeper(0.398, 0.0, 3.7, 5.8, 3.4, 2.9),
                TrackObstacle::hurdle(0.440),
                TrackObstacle::sweeper(0.482, 0.0, 3.6, 5.4, 3.2, 0.7),
                TrackObstacle::sweeper(0.524, 0.0, 3.6, 5.4, 3.5, 2.2),
                TrackObstacle::static_obs(0.568, 0.0, 3.3, true),
                TrackObstacle::sweeper(0.612, 0.0, 3.7, 5.6, 3.6, 1.1),
                TrackObstacle::hurdle(0.658),
                TrackObstacle::sweeper(0.704, 0.0, 3.8, 5.8, 3.4, 2.5),
                TrackObstacle::sweeper(0.748, 0.0, 3.7, 6.0, 3.7, 0.3),
                TrackObstacle::static_obs(0.790, 0.0, 3.3, true),
                TrackObstacle::sweeper(0.830, 0.0, 3.8, 6.0, 3.8, 1.7),
                TrackObstacle::hurdle(0.872),
                TrackObstacle::sweeper(0.908, 0.0, 3.8, 6.2, 3.6, 2.9),
                TrackObstacle::static_obs(0.936, -2.8, 3.4, false),
                TrackObstacle::sweeper(0.960, 0.0, 3.6, 5.6, 3.5, 0.9),
            ],
        };

        Self {
            track,
            league,
            build,
            prev_best_s,
            master_unlocked,
            apex_unlocked,
            leaderboard,
            last_run_outcome: None,
            last_finished_lap_s: None,
            pre_race_target_s,
            pre_race_bounty_active,
            pre_race_rival_name,
            pre_race_comeback_tier,
            pre_race_bounty_credits,
            holonet_banner_timer: if pre_race_bounty_active { 5.5 } else { 0.0 },
            elapsed: 0.0,
            finished: false,
            finish_place: 1,
            best_lap_s: 99.0,
            perfect_shifts: 0,
            hyper_drifts: 0,
            clean_jumps: 0,
            hits_taken: 0,
            top_speed_kmh: 0.0,
            countdown_s,
            countdown_stage: if countdown_s > 0.0 { 4 } else { 0 },
            launch_rev: 0.20,
            go_flash_t: 0.0,
            drafting: false,
            draft_meter: 0.0,
            draft_target_idx: None,
            prev_place: 3,
            overtake_cd: 0.0,
            callout_text: if pre_race_bounty_active {
                "RIVAL UPSET! BEAT #1 TO RECLAIM CROWN & BOUNTY!"
            } else {
                match league {
                    SwoopLeague::Standard => "TURBINES ARMED! SHIFT IN GREEN ZONE & FIRE BOOST!",
                    SwoopLeague::Master => {
                        "MASTER CLASS! GEAR 6 UNLOCKED - DODGE MOVING PLASMA GATES!"
                    }
                    SwoopLeague::Apex => {
                        "APEX OVERDRIVE! NO LIMITERS - 900+ KM/H LEGEND GAUNTLET!"
                    }
                }
            },
            callout_col: if pre_race_bounty_active {
                [1.0, 0.72, 0.20, 1.0]
            } else {
                match league {
                    SwoopLeague::Standard => [0.22, 0.96, 1.0, 1.0],
                    SwoopLeague::Master => [1.0, 0.84, 0.24, 1.0],
                    SwoopLeague::Apex => [0.92, 0.36, 1.0, 1.0],
                }
            },
            callout_timer: if countdown_s > 0.0 { 0.0 } else { 2.2 },
            cam_shake: 0.25,
            boost_ring_t: 0.0,
            scrape_sfx_cd: 0.0,
            launch_sfx_played: countdown_s > 0.0,
            paused: false,
            racers,
            boost_pads,
            obstacles,
        }
    }

    pub fn reset(&mut self) {
        self.reset_with_league(self.league);
    }

    pub fn reset_with_league(&mut self, next_league: SwoopLeague) {
        if self.finished
            && self.last_run_outcome.is_none()
            && self.best_lap_s > 1.0
            && self.best_lap_s < 250.0
        {
            let outcome = self.leaderboard.apply_local_run(self.best_lap_s, self.league);
            self.last_run_outcome = Some(outcome);
        }
        let best = self
            .leaderboard
            .player_runs_s
            .first()
            .copied()
            .or(self.prev_best_s);
        let beat_now = self.finished && self.best_lap_s <= self.target_record_s();
        let master_ok = self.master_unlocked || (self.league == SwoopLeague::Standard && beat_now);
        let apex_ok = self.apex_unlocked || (self.league == SwoopLeague::Master && beat_now);
        let next_board = self.leaderboard.clone();
        *self = Self::new_live_with_board(
            self.track,
            next_league,
            self.build,
            best,
            master_ok,
            apex_ok,
            next_board,
        );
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
        let base_kmh = match (self.league, gear) {
            (SwoopLeague::Standard, 1) => 170.0,
            (SwoopLeague::Standard, 2) => 238.0,
            (SwoopLeague::Standard, 3) => 306.0,
            (SwoopLeague::Standard, 4) => 372.0,
            (SwoopLeague::Standard, _) => 436.0,
            (SwoopLeague::Master, 1) => 190.0,
            (SwoopLeague::Master, 2) => 272.0,
            (SwoopLeague::Master, 3) => 356.0,
            (SwoopLeague::Master, 4) => 440.0,
            (SwoopLeague::Master, 5) => 520.0,
            (SwoopLeague::Master, _) => 605.0,
            (SwoopLeague::Apex, 1) => 210.0,
            (SwoopLeague::Apex, 2) => 305.0,
            (SwoopLeague::Apex, 3) => 405.0,
            (SwoopLeague::Apex, 4) => 510.0,
            (SwoopLeague::Apex, 5) => 615.0,
            (SwoopLeague::Apex, _) => 725.0,
        };
        let max_g = self.league.max_gear() as f32;
        base_kmh / 3.6 + upgrade_bonus * (gear as f32 / max_g)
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
        self.step_with_pad(dt, keys, mouse_shift, mouse_boost, SwoopPadInput::default());
    }

    pub fn step_with_pad(
        &mut self,
        dt: f32,
        keys: &HashSet<KeyCode>,
        mouse_shift: bool,
        mouse_boost: bool,
        pad: SwoopPadInput,
    ) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        if self.paused && !self.finished {
            set_swoop_loop(SWP_CH_BOOST, None, 0, 1.0);
            set_swoop_loop(SWP_CH_DRIFT, None, 0, 1.0);
            set_swoop_loop(SWP_CH_WIND, None, 0, 1.0);
            set_swoop_loop(SWP_CH_ENGINE, Some("mgs_idel_01l"), 36, 0.88);
            return;
        }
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
            let holding_gas = keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) || (pad.active && pad.throttle);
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
        self.holonet_banner_timer = (self.holonet_banner_timer - dt).max(0.0);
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

        let kb_steer = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0f32 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 });
        let steer = if kb_steer.abs() > 0.01 {
            kb_steer
        } else if pad.active {
            pad.steer.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let braking = keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) || (pad.active && pad.brake);
        let throttle: f32 = if braking {
            0.35
        } else if keys.contains(&KeyCode::KeyW) || (pad.active && pad.throttle) {
            1.0
        } else {
            0.84
        };
        let want_jump = keys.contains(&KeyCode::Space) || (pad.active && pad.jump);
        let want_drift = keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight) || (pad.active && pad.drift);
        let want_shift = keys.contains(&KeyCode::KeyE) || keys.contains(&KeyCode::ArrowUp) || mouse_shift || (pad.active && pad.shift);
        let want_boost = keys.contains(&KeyCode::KeyF) || keys.contains(&KeyCode::KeyX) || mouse_boost || (pad.active && pad.boost);

        let (_, _, _, _, _, curv) = self.track_frame(self.racers[0].u);
        let grip = self.build.steering_responsiveness();
        let boost_mps = self.build.boost_bonus_kmh() / 3.6;
        let vane_bonus = 1.0 + (self.build.vanes as f32) * 0.12;
        let draft_bonus_pct = self.build.draft_bonus_pct();
        let lane_limit = track_asset_bundle(self.track).lane_half_w.clamp(8.5, 11.4);
        let max_gear = self.league.max_gear();
        let gear_caps = [
            self.gear_cap_mps(1),
            self.gear_cap_mps(2),
            self.gear_cap_mps(3),
            self.gear_cap_mps(4),
            self.gear_cap_mps(5),
            self.gear_cap_mps(6),
        ];
        // Animate Master / Apex dynamic sweeping plasma gates smoothly across the tunnel lanes!
        for obs in &mut self.obstacles {
            if obs.move_amp > 0.01 {
                let sweep = (self.elapsed * obs.move_freq + obs.move_phase).sin() * obs.move_amp;
                let max_c = (lane_limit - obs.half_w * 0.55).max(2.0);
                obs.lane = (obs.base_lane + sweep).clamp(-max_c, max_c);
            }
        }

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

        let mut add_perf_shift = 0u32;
        let mut add_hyper_drift = 0u32;
        let mut add_clean_jump = 0u32;
        let mut add_hit = 0u32;
        let heat_league_mul = match self.league {
            SwoopLeague::Standard => 1.0f32,
            SwoopLeague::Master => 1.26,
            SwoopLeague::Apex => 1.42,
        };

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

            // 2. 5-Gear (Standard) / 6-Gear Overdrive (Master & Apex) Shifting & Live RPM!
            let cur_cap = gear_caps[(p.gear as usize - 1).min(5)];
            let prev_cap = if p.gear > 1 { gear_caps[(p.gear as usize - 2).min(5)] * 0.72 } else { 0.0 };
            let span = (cur_cap - prev_cap).max(18.0);
            p.rpm = ((p.speed_mps - prev_cap) / span).clamp(0.08, 1.04);

            if shift_pressed && p.gear < max_gear {
                p.gear += 1;
                let shift_sfx = match p.gear {
                    2 => "mgs_shift_02",
                    3 => "mgs_shift_03",
                    4 => "mgs_shift_04",
                    _ => "mgs_shift_05",
                };
                play_swoop_oneshot(shift_sfx, 118);
                if p.gear == 6 {
                    play_swoop_oneshot("mgs_pwruplong", 118);
                }
                if p.rpm >= 0.68 {
                    let is_perfect = p.rpm >= 0.76 && p.rpm <= 0.98;
                    let kick = if is_perfect { 5.4 } else { 2.5 };
                    p.speed_mps += kick;
                    p.heat = (p.heat - if is_perfect { 6.0 } else { 3.0 }).max(0.0);
                    add_shake = add_shake.max(if is_perfect { 0.36 } else { 0.20 });
                    if is_perfect {
                        add_perf_shift += 1;
                        play_swoop_oneshot("mgs_pwrup", 88);
                        trigger_boost_ring = true;
                    }
                    callout = Some((
                        if p.gear == 6 {
                            "GEAR 6 HYPER-OVERDRIVE ENGAGED!!"
                        } else if is_perfect {
                            "PERFECT SHIFT! TURBINE SURGE!"
                        } else {
                            "GOOD SHIFT! GEAR UP!"
                        },
                        if p.gear == 6 { [0.92, 0.38, 1.0, 1.0] } else { [0.24, 1.0, 0.42, 1.0] },
                        1.05,
                    ));
                } else {
                    callout = Some(("EARLY SHIFT", [1.0, 0.80, 0.25, 1.0], 0.75));
                }
            }
            while p.gear > 1 && p.speed_mps < gear_caps[(p.gear as usize - 2).min(5)] * 0.62 {
                p.gear -= 1;
            }

            // 3. FIXED 3-Tier Powerslide Repulsor Drift (Cyan -> Gold -> Violet Hyper-Drift Overdrive!)
            let was_drifting = p.drifting;
            p.drifting = want_drift && p.height < 0.25 && (steer.abs() > 0.1 || curv.abs() > 0.15);
            if p.drifting {
                if !was_drifting {
                    play_swoop_oneshot("mgs_startturn", 104);
                }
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
                            add_hyper_drift += 1;
                            p.drift_surge_timer = 2.45;
                            p.speed_mps += 24.0;
                            p.heat = (p.heat - 18.0).max(0.0);
                            add_shake = add_shake.max(0.68);
                            trigger_boost_ring = true;
                            play_swoop_oneshot("mgs_godsthrst", 127);
                            play_swoop_oneshot("mgs_colenthrst", 124);
                            callout = Some(("HYPER-DRIFT OVERDRIVE!! CORE VENTED!", [0.84, 0.36, 1.0, 1.0], 1.5));
                        }
                        2 => {
                            add_hyper_drift += 1;
                            p.drift_surge_timer = 1.85;
                            p.speed_mps += 16.0;
                            p.heat = (p.heat - 10.0).max(0.0);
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
                    // Consume drift charge immediately on release so rapid Shift-tapping cannot
                    // re-trigger Tier-3 Hyper-Drift surges every other frame.
                    p.drift_charge = 0.0;
                    p.drift_tier = 0;
                    let top_cap = gear_caps[(max_gear as usize - 1).min(5)];
                    let max_overdrive_cap = top_cap + boost_mps * 1.25 + 32.0 * vane_bonus;
                    p.speed_mps = p.speed_mps.min(max_overdrive_cap);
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
                    play_swoop_oneshot("mgs_godsthrst", 127);
                    play_swoop_oneshot("mgs_pwruplong", 112);
                    add_shake = add_shake.max(0.48);
                    trigger_boost_ring = true;
                }
                let heat_rate = ((26.0 - (self.build.thruster as f32) * 3.5).max(13.0)) * heat_league_mul;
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
                let rev_heat = if p.gear < max_gear && p.rpm > 0.97 { 10.0 * heat_league_mul } else { -(22.0 + self.build.thruster as f32 * 3.0) };
                p.heat = (p.heat + rev_heat * dt).clamp(0.0, 100.0);
                if p.heat >= 99.5 {
                    p.overheated = true;
                    add_shake = add_shake.max(0.55);
                    play_swoop_oneshot("mgs_warnbust", 126);
                    play_swoop_oneshot("mgs_pwrdown", 112);
                    callout = Some(("REDLINE OVERHEAT! SHIFT UP!", [1.0, 0.24, 0.18, 1.0], 1.3));
                }
            }
            if draft_pull_factor > 0.0 {
                p.heat = (p.heat - 4.0 * dt).max(0.0);
            }
            p.prev_boosting = p.boosting;

            // 5. Compute Target Speed (Gears 1-5/6 + Boost + 3-Tier Drift + Pads + Slipstream Draft!)
            let active_cap = gear_caps[(p.gear as usize - 1).min(5)];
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

            let accel_mul = match self.league {
                SwoopLeague::Standard => 1.0f32,
                SwoopLeague::Master => 1.24,
                SwoopLeague::Apex => 1.48,
            };
            let accel = if target_speed > p.speed_mps {
                (13.5 + (max_gear.saturating_add(1).saturating_sub(p.gear)) as f32 * 2.6
                    + if p.boosting || p.pad_boost_timer > 0.0 || p.drift_surge_timer > 0.0 { 15.0 } else { 0.0 })
                    * accel_mul
            } else {
                26.0
            };
            p.speed_mps += (target_speed - p.speed_mps).clamp(-accel * dt, accel * dt);

            // 6. Lateral Steering + True Outward Centrifugal Pull on Banked Turns!
            let drift_steer_mul = if p.drifting { 1.52 } else { 1.0 };
            let air_steer_mul = if p.height > 0.1 { 0.65 } else { 1.0 };
            let centrifugal = -curv * (p.speed_mps.max(0.0) / 120.0).powf(1.3) * if p.drifting { 2.6 } else { 7.6 };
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
            let target_roll = (steer * if p.drifting { 0.64 } else { 0.44 }).clamp(-0.70, 0.70);
            p.roll += (target_roll - p.roll) * (10.5 * dt).min(1.0);

            let prev_u = p.u;
            let next_u = p.u + (p.speed_mps.max(0.0) * dt) / CIRCUIT_LENGTH_M;

            // 7. Real `mgf_acpad` Boost Pads Pickup (single-trigger swept segment, frame-rate independent!)
            let top_cap = gear_caps[(max_gear as usize - 1).min(5)];
            let pad_half_u = 5.4 / CIRCUIT_LENGTH_M;
            for pad in &mut self.boost_pads {
                if pad.2 {
                    continue;
                }
                let (pu, pl) = (pad.0, pad.1);
                if prev_u <= pu + pad_half_u && next_u >= pu - pad_half_u && (p.lane - pl).abs() < 2.8 && p.height < 1.3 {
                    pad.2 = true;
                    p.pad_boost_timer = 1.40;
                    p.speed_mps = (p.speed_mps + 12.0).min(top_cap + boost_mps * 1.15).max(p.speed_mps);
                    play_swoop_oneshot("mgs_accelpad", 127);
                    play_swoop_oneshot("mgs_pwrup", 104);
                    add_shake = add_shake.max(0.42);
                    trigger_boost_ring = true;
                    callout = Some(("ACCELERATOR PAD SURGE!", [0.16, 0.98, 1.0, 1.0], 0.9));
                }
            }

            // 8. Hydraulic Jump Ramps, Crackling Plasma Mines, Sweeping Gates & Jump Hurdles!
            for obs in &mut self.obstacles {
                if obs.triggered {
                    continue;
                }
                let half_u = if obs.is_ramp { 0.0011 } else { 0.0005 };
                if prev_u <= obs.u + half_u && next_u >= obs.u - half_u && (p.lane - obs.lane).abs() < obs.half_w {
                    if obs.is_ramp {
                        obs.triggered = true;
                        add_clean_jump += 1;
                        p.z_vel = 19.0;
                        p.height = p.height.max(0.2);
                        p.pad_boost_timer = 1.50;
                        p.speed_mps = (p.speed_mps + 10.5).min(top_cap + boost_mps * 1.25 + 32.0 * vane_bonus);
                        add_shake = add_shake.max(0.44);
                        trigger_boost_ring = true;
                        play_swoop_oneshot("mgs_colenthrst", 124);
                        play_swoop_oneshot("mgs_pwrup", 108);
                        callout = Some(("JUMP RAMP! AIR AFTERBURNER!", [0.22, 1.0, 0.85, 1.0], 1.2));
                    } else if p.height >= 0.85 {
                        obs.triggered = true;
                        add_clean_jump += 1;
                        p.speed_mps = (p.speed_mps + if obs.is_hurdle { 9.0 } else { 5.0 }).min(top_cap + boost_mps * 1.25 + 32.0 * vane_bonus);
                        p.heat = (p.heat - 8.0).max(0.0);
                        play_swoop_oneshot("mgs_pwrup_03", 98);
                        callout = Some((
                            if obs.is_hurdle { "HURDLE CLEARED! +SPEED & COOLING!" } else { "CLEAN JUMP OVER PLASMA MINE!" },
                            [0.35, 1.0, 0.48, 1.0],
                            0.95,
                        ));
                    } else {
                        obs.triggered = true;
                        add_hit += 1;
                        p.hit_timer = 0.65;
                        if p.gear > 1 {
                            p.gear -= 1;
                        }
                        p.speed_mps = (p.speed_mps * 0.70).max(24.0);
                        p.bounce = 0.34;
                        add_shake = add_shake.max(0.85);
                        play_swoop_oneshot("mgs_bike_dmg", 127);
                        play_swoop_oneshot("mgs_turbdwn01", 118);
                        callout = Some((
                            if obs.is_hurdle { "HURDLE HIT! JUMP FULL-WIDTH WALLS!" } else { "PLASMA MINE HIT! GEAR DOWN!" },
                            [1.0, 0.24, 0.18, 1.0],
                            1.2,
                        ));
                    }
                }
            }

            // 9. Advance along the 5,000 m Circuit!
            let max_overdrive_cap = top_cap + boost_mps * 1.25 + 32.0 * vane_bonus;
            p.speed_mps = p.speed_mps.min(max_overdrive_cap);
            p.u = next_u;
            if p.u >= 1.0 {
                p.u = 1.0;
                self.finished = true;
                self.best_lap_s = self.elapsed;
                self.last_finished_lap_s = Some(self.elapsed);
                let outcome = self.leaderboard.apply_local_run(self.elapsed, self.league);
                finish_won = outcome.beat_active_record;
                self.last_run_outcome = Some(outcome);
            }
        }
        if self.finished {
            let rivals_finished = self.racers.iter().skip(1).filter(|r| r.u >= 1.0).count() as u8;
            self.finish_place = if finish_won { 1 } else { (1 + rivals_finished).clamp(2, 3) };
        }
        self.perfect_shifts += add_perf_shift;
        self.hyper_drifts += add_hyper_drift;
        self.clean_jumps += add_clean_jump;
        self.hits_taken += add_hit;
        self.top_speed_kmh = self.top_speed_kmh.max(self.racers[0].speed_mps * 3.6);

        // Update 2 Alien Pace Rivals BEFORE checking overtake rank transitions!
        for i in 1..self.racers.len() {
            let r = &mut self.racers[i];
            let pace = r.ai_base_speed * (0.72 + 0.28 * (self.elapsed / 5.0).clamp(0.0, 1.0));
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
                if self
                    .last_run_outcome
                    .is_some_and(|o| o.reclaimed_comeback_bounty)
                {
                    play_swoop_oneshot("mgs_pwruplong", 122);
                }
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
        for &(pu, pl, _) in &self.boost_pads {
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
                // Moving Master/Apex sweepers also draw a floor slide rail & blazing violet-gold pylon beacons;
                // Full-width low Jump Hurdles span the entire tunnel at jump height (`0.22..1.05 m`)!
                let top_h = if obs.is_hurdle { 1.02 } else { 1.32 };
                let a = base - r0 * hw + u0 * 0.22;
                let b = base + r0 * hw + u0 * 0.22;
                let c = base + r0 * hw + u0 * top_h;
                let d = base - r0 * hw + u0 * top_h;
                mb.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [1.0, 0.20, 0.12, 8.0]);
                if obs.move_amp > 0.01 {
                    // Glowing floor guide rail showing the sweeper's full lateral travel!
                    let rail_xf = Mat4::from_translation(p0 + r0 * obs.base_lane + u0 * 0.12) * rot;
                    mb.push_box(rail_xf, Vec3::new(obs.move_amp + hw * 0.65, 0.08, 0.24), [0.35, 0.14, 0.42, 0.0]);
                }
                let beacon_col = if obs.is_hurdle {
                    [1.0, 0.86, 0.18, 1.0] // High-visibility amber-gold JUMP HURDLE beacons!
                } else if obs.move_amp > 0.01 {
                    [0.92, 0.30, 1.0, 1.0] // Electric violet MOVING SWEEPER beacons!
                } else {
                    [1.0, 0.22, 0.12, 1.0]
                };
                for &sx in &[-hw, hw] {
                    let post = Mat4::from_translation(base + r0 * sx + u0 * 0.95) * rot;
                    mb.push_box(post, Vec3::new(0.42, 0.96, 0.56), [0.26, 0.30, 0.36, 0.0]);
                    let cap = Mat4::from_translation(base + r0 * sx + u0 * 2.02) * rot;
                    mb.push_box(cap, Vec3::new(0.32, 0.24, 0.32), beacon_col);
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
                    if r.drift_surge_tier == 3 { 4.7 } else { 4.1 }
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
                    let rad = (if super_burn { 0.36 } else { 0.28 }) * nrad;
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
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: Vec3::new(0.32, 0.90, 0.28).normalize().extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 0.0, if turbo_on { 1.0 } else { 0.0 }, theme_id],
            bike_light_pos,
            bike_light_col,
            planet_light: [0.0; 4],
            sun_color: [1.0, 0.96, 0.90, 0.0],
        };

        // --- Sleek Standalone-Game Racing HUD + 3D Rival Tags + Living Leaderboard (1280x720) ---
        let mut hud = Hud2D::new(1280, 720);
        let living = self.living_hud_summary();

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
                        let is_bounty_target = idx == 2 && self.pre_race_bounty_active;
                        let label = if is_draft && is_bounty_target {
                            format!("DRAFT! [BOUNTY] {} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        } else if is_bounty_target {
                            format!("[BOUNTY] {} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        } else if is_draft {
                            format!("DRAFT! {} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        } else {
                            format!("{} {:02.0}M", r.name.to_ascii_uppercase(), dm)
                        };
                        let bw = (hud.measure_text_px(1.3, &label) + 18.0).max(96.0);
                        let bx = sx - bw * 0.5;
                        let by = (sy - 26.0).max(134.0);
                        let border = if is_draft {
                            [0.24, 1.0, 1.0, 0.98]
                        } else if is_bounty_target {
                            [1.0, 0.40, 0.16, 0.98]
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

        // 3. Top-Left Live Position Badge (`P1/3`) + Record / Bounty Split Pace Delta!
        let place = self.player_place();
        let par_s = self.target_record_s();
        let rec = if self.league == SwoopLeague::Standard {
            if self.pre_race_bounty_active {
                par_s
            } else {
                self.prev_best_s.map_or(par_s, |b| b.min(par_s))
            }
        } else {
            par_s
        };
        hud.rect(18.0, 10.0, 240.0, 88.0, [0.02, 0.04, 0.08, 0.82]);
        let pos_border = if self.drafting {
            [0.24, 1.0, 1.0, 0.98]
        } else if self.pre_race_bounty_active {
            [1.0, 0.48, 0.18, 0.96]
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
            hud.text(
                134.0,
                44.0,
                1.3,
                if self.pre_race_bounty_active {
                    [1.0, 0.74, 0.26, 0.96]
                } else {
                    [0.74, 0.86, 0.94, 0.92]
                },
                if self.pre_race_bounty_active {
                    "VS BOUNTY"
                } else {
                    "VS RECORD"
                },
            );
        } else {
            hud.text(134.0, 26.0, 1.5, [0.78, 0.90, 0.98, 0.95], "1-LAP TIMED");
            hud.text(
                134.0,
                44.0,
                1.3,
                if self.pre_race_bounty_active {
                    [1.0, 0.56, 0.20, 0.98]
                } else {
                    [1.0, 0.84, 0.28, 0.95]
                },
                if self.pre_race_bounty_active {
                    "RECLAIM RUN"
                } else {
                    "GRID LAUNCH"
                },
            );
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
        let league_col = match self.league {
            SwoopLeague::Standard => [1.0, 0.86, 0.26, 1.0],
            SwoopLeague::Master => [1.0, 0.78, 0.18, 1.0],
            SwoopLeague::Apex => [0.92, 0.42, 1.0, 1.0],
        };
        hud.rect(280.0, 10.0, 720.0, 68.0, [0.02, 0.04, 0.08, 0.80]);
        hud.rect_outline(
            280.0,
            10.0,
            720.0,
            68.0,
            2.0,
            if self.league == SwoopLeague::Apex {
                [0.90, 0.36, 1.0, 0.96]
            } else if self.league == SwoopLeague::Master {
                [1.0, 0.80, 0.20, 0.96]
            } else if self.pre_race_bounty_active {
                [1.0, 0.56, 0.16, 0.96]
            } else if turbo_on {
                [0.24, 1.0, 1.0, 0.96]
            } else {
                [0.18, 0.78, 0.98, 0.85]
            },
        );
        let title_line = match self.league {
            SwoopLeague::Standard => self.track.display_name().to_string(),
            SwoopLeague::Master => format!("{}  [MASTER]", self.track.display_name()),
            SwoopLeague::Apex => format!("{}  [APEX]", self.track.display_name()),
        };
        hud.text_centered(640.0, 16.0, 1.85, league_col, &title_line);
        let mins = (self.elapsed / 60.0).floor() as u32;
        let secs = self.elapsed % 60.0;
        let rec_tag = match self.league {
            SwoopLeague::Master => "MASTER PAR",
            SwoopLeague::Apex => "APEX PAR",
            SwoopLeague::Standard => {
                if self.pre_race_bounty_active {
                    "RECLAIM #1"
                } else if self.prev_best_s.is_some_and(|b| b <= self.track.target_record_s()) {
                    "YOUR #1"
                } else {
                    "RECORD"
                }
            }
        };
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

        // 4b. Top-Right Compact Living Standings & Rival Reclaim Bounty Card (`1018..1262, y: 10..138`)
        if !self.finished {
            let (rx, ry, rw, rh) = (1018.0f32, 10.0f32, 244.0f32, 128.0f32);
            let card_border = if living.bounty_active_live {
                [1.0, 0.44, 0.18, 0.96]
            } else {
                [0.20, 0.78, 0.96, 0.84]
            };
            hud.rect(rx, ry, rw, rh, [0.02, 0.04, 0.08, 0.82]);
            hud.rect_outline(rx, ry, rw, rh, 2.0, card_border);
            hud.text(
                rx + 9.0,
                ry + 7.0,
                1.22,
                if living.bounty_active_live {
                    [1.0, 0.62, 0.22, 1.0]
                } else {
                    [0.44, 0.92, 1.0, 1.0]
                },
                &living.top_right_title,
            );
            let badge_w = hud.measure_text_px(1.18, &living.top_right_badge);
            hud.text(
                rx + rw - badge_w - 9.0,
                ry + 7.0,
                1.18,
                if living.bounty_active_live {
                    [1.0, 0.90, 0.28, 1.0]
                } else {
                    [0.68, 0.84, 0.94, 0.95]
                },
                &living.top_right_badge,
            );
            hud.rect(rx + 8.0, ry + 24.0, rw - 16.0, 1.0, [0.24, 0.56, 0.72, 0.60]);

            for (idx, row) in living.rows.iter().take(4).enumerate() {
                let row_y = ry + 31.0 + (idx as f32) * 20.0;
                if row.is_comeback_rival {
                    hud.rect(rx + 6.0, row_y - 3.0, rw - 12.0, 17.0, [0.28, 0.08, 0.05, 0.85]);
                } else if row.is_player {
                    hud.rect(rx + 6.0, row_y - 3.0, rw - 12.0, 17.0, [0.08, 0.20, 0.28, 0.82]);
                }
                let row_col = if row.is_comeback_rival {
                    [1.0, 0.52, 0.22, 1.0]
                } else if row.is_player && row.run_slot == Some(1) {
                    [1.0, 0.90, 0.30, 1.0]
                } else if row.is_player {
                    [0.36, 0.94, 1.0, 1.0]
                } else {
                    [0.82, 0.88, 0.94, 0.94]
                };
                let short_name = truncate_ascii(&row.name.to_ascii_uppercase(), 12);
                let left_txt = format!("#{} {}", row.rank, short_name);
                let time_txt = SwoopTrack::format_time(row.time_s);
                let time_w = hud.measure_text_px(1.16, &time_txt);
                hud.text(rx + 9.0, row_y, 1.16, row_col, &left_txt);
                hud.text(rx + rw - time_w - 9.0, row_y, 1.16, row_col, &time_txt);
            }

            hud.rect(rx + 8.0, ry + 109.0, rw - 16.0, 1.0, [0.24, 0.56, 0.72, 0.45]);
            hud.text_centered_fit(
                rx + rw * 0.5,
                ry + 114.0,
                rw - 16.0,
                1.14,
                if living.bounty_active_live {
                    [1.0, 0.86, 0.26, 1.0]
                } else {
                    [0.64, 0.86, 0.96, 0.95]
                },
                &living.top_right_footer,
            );
        }

        // 4c. HoloNet Upset Alert Banner (cleanly centered between Top-Left & Top-Right cards!)
        if living.show_upset_banner
            && let Some(headline) = living.upset_banner_text.as_deref()
        {
            hud.rect(274.0, 103.0, 732.0, 26.0, [0.18, 0.04, 0.03, 0.90]);
            hud.rect_outline(274.0, 103.0, 732.0, 26.0, 2.0, [1.0, 0.48, 0.16, 0.98]);
            hud.text_centered_fit(640.0, 110.0, 710.0, 1.24, [1.0, 0.86, 0.34, 1.0], headline);
        }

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
            // Action Callout Banner (shifts cleanly below the HoloNet Upset Banner while both show!)
            let cy = if living.show_upset_banner { 134.0 } else { 106.0 };
            hud.rect(360.0, cy, 560.0, 28.0, [0.04, 0.07, 0.13, 0.86]);
            hud.rect_outline(360.0, cy, 560.0, 28.0, 2.0, self.callout_col);
            hud.text_centered_fit(640.0, cy + 7.0, 540.0, 1.85, self.callout_col, self.callout_text);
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
        let max_g = self.league.max_gear();
        let gtxt = format!("G{}", p.gear);
        let gcol = if p.gear >= 6 {
            [0.92, 0.38, 1.0, 1.0]
        } else if p.gear == max_g {
            [0.24, 1.0, 0.48, 1.0]
        } else {
            [1.0, 0.84, 0.22, 1.0]
        };
        hud.text(916.0, 534.0, 4.4, gcol, &gtxt);
        let spd = format!("{:03.0} KM/H", self.player_speed_kmh());
        hud.text(994.0, 540.0, 3.4, if turbo_on { [0.36, 1.0, 0.92, 1.0] } else { [0.22, 0.94, 1.0, 1.0] }, &spd);

        let in_shift_zone = p.gear < max_g && p.rpm >= 0.72 && self.countdown_s <= 0.0;
        hud.text(
            916.0,
            584.0,
            1.5,
            if in_shift_zone { [0.24, 1.0, 0.42, 1.0] } else if p.gear >= 6 { [0.92, 0.42, 1.0, 1.0] } else if turbo_on { [0.26, 1.0, 0.96, 1.0] } else { [0.76, 0.86, 0.94, 1.0] },
            if in_shift_zone {
                if p.gear == 5 { "SHIFT TO GEAR 6 OVERDRIVE! [E/RB]" } else { "SHIFT UP NOW! [E / RB / LMB]" }
            } else if p.drift_surge_tier == 3 {
                "HYPER-DRIFT OVERDRIVE!!"
            } else if p.gear >= 6 {
                "GEAR 6 HYPER-OVERDRIVE!!"
            } else if turbo_on {
                "AFTERBURNER ENGAGED!"
            } else if p.gear == max_g {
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
            let par = self.target_record_s();
            let beat = self.best_lap_s <= par;
            let (grade_txt, grade_col) = self.skill_grade();
            let modal_border = if living.reclaimed_bounty {
                [0.26, 1.0, 0.56, 1.0]
            } else if self.league == SwoopLeague::Apex && beat {
                [0.92, 0.40, 1.0, 1.0]
            } else if beat {
                [1.0, 0.84, 0.22, 1.0]
            } else if living.bounty_active_live {
                [1.0, 0.46, 0.18, 0.98]
            } else {
                [0.22, 0.86, 1.0, 1.0]
            };
            hud.rect(184.0, 102.0, 912.0, 514.0, [0.025, 0.045, 0.10, 0.95]);
            hud.rect_outline(184.0, 102.0, 912.0, 514.0, 3.0, modal_border);

            let hdr_col = if living.reclaimed_bounty || beat {
                [1.0, 0.88, 0.26, 1.0]
            } else if living.bounty_active_live {
                [1.0, 0.54, 0.22, 1.0]
            } else {
                [0.26, 0.94, 1.0, 1.0]
            };
            hud.text_centered_fit(640.0, 112.0, 876.0, 2.15, hdr_col, &living.finish_header);
            let tline = format!(
                "YOUR TIME  {}   ({}  TARGET {})",
                SwoopTrack::format_time(self.best_lap_s),
                self.league.badge(),
                SwoopTrack::format_time(par),
            );
            hud.text_centered_fit(640.0, 141.0, 860.0, 1.60, [0.92, 0.96, 1.0, 1.0], &tline);

            // Skill Grade & Run Telemetry Strip
            hud.rect(214.0, 165.0, 852.0, 44.0, [0.06, 0.09, 0.16, 0.92]);
            hud.rect_outline(214.0, 165.0, 852.0, 44.0, 1.5, grade_col);
            hud.text_centered(640.0, 171.0, 1.85, grade_col, &format!("RANK: {grade_txt}"));
            let skill_line = format!(
                "TOP {:03.0} KM/H | PERF SHIFTS {} | HYPER DRIFTS {} | JUMPS {} | HITS {}",
                self.top_speed_kmh, self.perfect_shifts, self.hyper_drifts, self.clean_jumps, self.hits_taken
            );
            hud.text_centered_fit(640.0, 193.0, 828.0, 1.28, [0.80, 0.92, 1.0, 1.0], &skill_line);

            // HoloNet Wire / Rival Reclaim Bounty Status Strip
            let (wire_bg, wire_border, wire_col) = if living.reclaimed_bounty {
                ([0.05, 0.22, 0.12, 0.92], [0.28, 1.0, 0.56, 0.98], [0.50, 1.0, 0.68, 1.0])
            } else if living.bounty_active_live {
                ([0.22, 0.07, 0.05, 0.92], [1.0, 0.44, 0.18, 0.96], [1.0, 0.80, 0.34, 1.0])
            } else {
                ([0.04, 0.10, 0.17, 0.90], [0.22, 0.72, 0.92, 0.80], [0.74, 0.92, 1.0, 1.0])
            };
            hud.rect(214.0, 215.0, 852.0, 27.0, wire_bg);
            hud.rect_outline(214.0, 215.0, 852.0, 27.0, 1.5, wire_border);
            hud.text_centered_fit(640.0, 222.0, 830.0, 1.26, wire_col, &living.finish_wire_strip);

            // Living Planetary Leaderboard (Canon KOTOR II Pros + Up to 4 Player Runs = up to 7 rows!)
            hud.text_centered(
                640.0,
                250.0,
                1.52,
                [0.55, 0.88, 1.0, 1.0],
                "LIVING PLANETARY LEADERBOARD (CANON PROS + TOP 4 RUNS)",
            );
            hud.text(226.0, 270.0, 1.12, [0.56, 0.72, 0.84, 0.92], "POS");
            hud.text(286.0, 270.0, 1.12, [0.56, 0.72, 0.84, 0.92], "RACER");
            hud.text(666.0, 270.0, 1.12, [0.56, 0.72, 0.84, 0.92], "CLASS");
            hud.text(856.0, 270.0, 1.12, [0.56, 0.72, 0.84, 0.92], "TIME");
            hud.text(968.0, 270.0, 1.12, [0.56, 0.72, 0.84, 0.92], "GAP");

            let lead_time_s = living.rows.first().map_or(self.best_lap_s, |r| r.time_s);
            let mut latest_marked = false;
            for (idx, row) in living.rows.iter().take(7).enumerate() {
                let ry = 288.0 + (idx as f32) * 34.0;
                let row_cs = (row.time_s.clamp(0.0, 255.99) * 100.0).round() as u32;
                let is_latest_run = !latest_marked
                    && row.is_player
                    && living.highlighted_lap_cs.is_some_and(|cs| cs == row_cs);
                if is_latest_run {
                    latest_marked = true;
                }

                if is_latest_run {
                    hud.rect(214.0, ry - 3.0, 852.0, 28.0, [0.14, 0.28, 0.36, 0.92]);
                    hud.rect_outline(214.0, ry - 3.0, 852.0, 28.0, 1.8, [1.0, 0.88, 0.26, 0.98]);
                } else if row.is_comeback_rival {
                    hud.rect(214.0, ry - 3.0, 852.0, 28.0, [0.24, 0.07, 0.05, 0.88]);
                    hud.rect_outline(214.0, ry - 3.0, 852.0, 28.0, 1.5, [1.0, 0.44, 0.18, 0.95]);
                } else if row.is_player {
                    hud.rect(214.0, ry - 3.0, 852.0, 28.0, [0.07, 0.18, 0.26, 0.84]);
                    hud.rect_outline(214.0, ry - 3.0, 852.0, 28.0, 1.2, [0.28, 0.84, 0.98, 0.85]);
                } else {
                    hud.rect(214.0, ry - 3.0, 852.0, 28.0, [0.05, 0.08, 0.13, 0.72]);
                }

                let row_col = if is_latest_run {
                    [1.0, 0.94, 0.36, 1.0]
                } else if row.is_comeback_rival {
                    [1.0, 0.54, 0.24, 1.0]
                } else if row.is_player {
                    [0.42, 0.96, 1.0, 1.0]
                } else {
                    [0.84, 0.90, 0.95, 0.96]
                };

                let (tag_txt, tag_col) = if is_latest_run {
                    ("[NEW RUN]".to_string(), [1.0, 0.92, 0.28, 1.0])
                } else if row.is_player && row.run_slot == Some(1) {
                    ("[YOUR PB]".to_string(), [0.40, 1.0, 0.84, 1.0])
                } else if row.is_player {
                    (
                        format!("[YOUR #{}]", row.run_slot.unwrap_or(2)),
                        [0.34, 0.90, 1.0, 1.0],
                    )
                } else if row.is_comeback_rival {
                    ("[RIVAL #1]".to_string(), [1.0, 0.44, 0.18, 1.0])
                } else {
                    ("[CANON PRO]".to_string(), [0.66, 0.78, 0.88, 0.92])
                };

                let gap_txt = if idx == 0 {
                    "LEAD".to_string()
                } else {
                    format!("+{:.2}S", (row.time_s - lead_time_s).max(0.0))
                };
                let gap_col = if idx == 0 {
                    [1.0, 0.88, 0.28, 1.0]
                } else {
                    [0.72, 0.82, 0.90, 0.92]
                };

                hud.text(226.0, ry + 3.0, 1.50, row_col, &format!("#{}", row.rank));
                hud.text(
                    286.0,
                    ry + 3.0,
                    1.48,
                    row_col,
                    &truncate_ascii(&row.name.to_ascii_uppercase(), 24),
                );
                hud.text(666.0, ry + 4.0, 1.32, tag_col, &tag_txt);
                hud.text(
                    856.0,
                    ry + 3.0,
                    1.50,
                    row_col,
                    &SwoopTrack::format_time(row.time_s),
                );
                hud.text(968.0, ry + 4.0, 1.35, gap_col, &gap_txt);
            }

            let can_master = self.master_unlocked || (self.league == SwoopLeague::Standard && beat);
            let can_apex = self.apex_unlocked || (self.league == SwoopLeague::Master && beat);
            if can_master || can_apex {
                let mut hot = String::from("[R] REMATCH");
                if can_master {
                    hot.push_str("  |  [M] MASTER CLASS");
                }
                if can_apex {
                    hot.push_str("  |  [X] APEX OVERDRIVE");
                }
                hud.text_centered(640.0, 540.0, 1.62, [1.0, 0.86, 0.28, 1.0], &hot);
                hud.text_centered(
                    640.0,
                    572.0,
                    1.62,
                    [0.24, 1.0, 0.56, 1.0],
                    "[ENTER / ESC] RETURN TO PADDOCK",
                );
            } else {
                hud.text_centered(
                    640.0,
                    556.0,
                    1.78,
                    [0.24, 1.0, 0.56, 1.0],
                    "[R] RACE AGAIN   |   [ENTER / ESC] RETURN TO PADDOCK",
                );
            }
        } else if self.paused {
            hud.rect(360.0, 240.0, 560.0, 210.0, [0.03, 0.05, 0.11, 0.92]);
            hud.rect_outline(360.0, 240.0, 560.0, 210.0, 2.5, [0.24, 0.92, 1.0, 1.0]);
            hud.text_centered(640.0, 272.0, 2.5, [0.26, 0.96, 1.0, 1.0], "RACE PAUSED");
            hud.text_centered(640.0, 324.0, 1.7, [0.92, 0.96, 1.0, 1.0], "[P / START / A] RESUME   |   [R / Y] RESTART");
            hud.text_centered(640.0, 366.0, 1.7, [1.0, 0.44, 0.32, 1.0], "[ESC / B] FORFEIT & RETURN TO PADDOCK");
        }

        (uniforms, dyn_tex.into_sorted(), mb.verts, add_fx.verts, hud.verts, (1280, 720))
    }
}

// --- #12 Native 3D Ace Combat 8 × KOTOR II Space Flight (`space_combat.rs`) ------------------------

pub use crate::space_combat::StarfighterState;

// --- Native `wgpu` Textured + Lightmapped + Additive Renderer & Arcade Controller -------------------

struct BoardingSession {
    state: Box<crate::space_boarding::BoardingState>,
    sortie: Option<crate::space_combat::SortieOutcomeSummary>,
    pending_starfighter: Option<ArcadeCompletion>,
    chain_to_ending: bool,
}

struct QuestEndingSession {
    state: crate::space_quests::SpaceQuestEndingState,
    boarding: Option<crate::space_boarding::BoardingResult>,
    pending_starfighter: Option<ArcadeCompletion>,
}

enum ActiveArcade {
    Swoop(SwoopRaceState),
    Starfighter(StarfighterState),
    Citadel(crate::citadel_flight::CitadelFlightState),
    Boarding(BoardingSession),
    QuestEnding(QuestEndingSession),
}

struct GpuBoardingCache {
    views: HashMap<String, wgpu::TextureView>,
    mat_groups: HashMap<MatKey, wgpu::BindGroup>,
}

struct GpuStaticBatch {
    blend: BlendKind,
    mat_bg: wgpu::BindGroup,
    vb: wgpu::Buffer,
    count: u32,
}

struct GpuSpaceBatch {
    blend: BlendKind,
    is_planet: bool,
    mat_bg: wgpu::BindGroup,
    vb: wgpu::Buffer,
    count: u32,
}

struct GpuSpaceCache {
    models: HashMap<crate::space_combat::SpaceModelId, Vec<GpuSpaceBatch>>,
    views: HashMap<String, wgpu::TextureView>,
}

struct GpuTrackCache {
    track: SwoopTrack,
    static_batches: Vec<GpuStaticBatch>,
    sky_batches: Vec<GpuStaticBatch>,
    mat_groups: HashMap<MatKey, wgpu::BindGroup>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct PostParams {
    texel: [f32; 2],
    dir_or_flag: [f32; 2],
    sun_screen: [f32; 4],
    sun_tint: [f32; 4],
}

const SPACE_SHADOW_SIZE: u32 = 2048;
const SPACE_MSAA_SAMPLES: u32 = 4;

struct SpaceHdrTargets {
    size: (u32, u32),
    hdr_msaa_view: wgpu::TextureView,
    depth_msaa_view: wgpu::TextureView,
    hdr_view: wgpu::TextureView,
    bloom_a_view: wgpu::TextureView,
    bloom_b_view: wgpu::TextureView,
    anam_view: wgpu::TextureView,
    bg_extract: wgpu::BindGroup,
    bg_blur_h: wgpu::BindGroup,
    bg_blur_v: wgpu::BindGroup,
    bg_anam: wgpu::BindGroup,
    bg_composite: wgpu::BindGroup,
}

struct ArcadeGpu {
    format: wgpu::TextureFormat,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    shadow_uniform_bg: wgpu::BindGroup,
    sky_uniform_buf: wgpu::Buffer,
    sky_uniform_bg: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    shadow_tex_pipe: wgpu::RenderPipeline,
    shadow_tex_inst_pipe: wgpu::RenderPipeline,
    shadow_mesh_pipe: wgpu::RenderPipeline,
    mat_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    clamp_sampler: wgpu::Sampler,
    white_view: wgpu::TextureView,
    sky_pipe: wgpu::RenderPipeline,
    mesh_pipe: wgpu::RenderPipeline,
    mesh_add_pipe: wgpu::RenderPipeline,
    tex_opaque_pipe: wgpu::RenderPipeline,
    tex_alpha_pipe: wgpu::RenderPipeline,
    tex_add_pipe: wgpu::RenderPipeline,
    // Dedicated Linear HDR (`Rgba16Float`) pipelines + GPU Instanced Starship Cache + Multi-Pass Bloom/ACES!
    space_sky_pipe: wgpu::RenderPipeline,
    space_mesh_pipe: wgpu::RenderPipeline,
    space_mesh_add_pipe: wgpu::RenderPipeline,
    space_tex_opaque_pipe: wgpu::RenderPipeline,
    space_tex_alpha_pipe: wgpu::RenderPipeline,
    space_tex_add_pipe: wgpu::RenderPipeline,
    space_tex_inst_opaque_pipe: wgpu::RenderPipeline,
    space_tex_inst_alpha_pipe: wgpu::RenderPipeline,
    space_tex_inst_add_pipe: wgpu::RenderPipeline,
    post_bgl: wgpu::BindGroupLayout,
    post_extract_buf: wgpu::Buffer,
    post_blur_h_buf: wgpu::Buffer,
    post_blur_v_buf: wgpu::Buffer,
    post_anam_buf: wgpu::Buffer,
    post_comp_buf: wgpu::Buffer,
    bloom_extract_pipe: wgpu::RenderPipeline,
    bloom_blur_pipe: wgpu::RenderPipeline,
    anamorphic_pipe: wgpu::RenderPipeline,
    composite_aces_pipe: wgpu::RenderPipeline,
    space_hdr: SpaceHdrTargets,
    hud_pipe: wgpu::RenderPipeline,
    hud_font_bg: wgpu::BindGroup,
    depth_size: (u32, u32),
    depth_view: wgpu::TextureView,
    track_cache: Option<GpuTrackCache>,
    space_cache: Option<GpuSpaceCache>,
    boarding_cache: Option<GpuBoardingCache>,
}

impl ArcadeGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let shader_shadow = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_shadow_depth"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SHADOW_DEPTH.into()),
        });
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
        let shader_post = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("phase_d_space_post"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SPACE_POST.into()),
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

        // Real 2048x2048 Directional Sun Shadow Map (`Depth32Float`) + Comparison PCF Sampler!
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("phase_d_space_shadow_map"),
            size: wgpu::Extent3d {
                width: SPACE_SHADOW_SIZE,
                height: SPACE_SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("phase_d_shadow_cmp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_shadow_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let shadow_uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("phase_d_shadow_ubg"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }],
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let make_ubg = |lbl, buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(lbl),
                layout: &bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
                ],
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
        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("phase_d_post_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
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

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_shadow_layout"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let shadow_tex_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_shadow_tex"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader_shadow,
                entry_point: Some("vs_shadow_tex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TexVert3D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.8, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let inst_vbl = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SpaceInstanceRaw>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 6 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 7 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 8 },
            ],
        };
        let shadow_tex_inst_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_shadow_tex_inst"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader_shadow,
                entry_point: Some("vs_shadow_tex_inst"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<TexVert3D>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        }],
                    },
                    inst_vbl.clone(),
                ],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.8, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let shadow_mesh_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("phase_d_shadow_mesh"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shader_shadow,
                entry_point: Some("vs_shadow_mesh"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vert3D>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.8, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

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

        let make_sky_pipe = |lbl, target_fmt, samples: u32, with_depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(lbl),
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
                        format: target_fmt,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: with_depth.then_some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };
        let hdr_fmt = wgpu::TextureFormat::Rgba16Float;
        let sky_pipe = make_sky_pipe("phase_d_sky", format, 1, false);
        let space_sky_pipe = make_sky_pipe("phase_d_space_sky_hdr", hdr_fmt, SPACE_MSAA_SAMPLES, true);

        let make_mesh_pipe = |lbl, target_fmt, additive: bool, samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(lbl),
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
                        format: target_fmt,
                        blend: additive.then_some(wgpu::BlendState {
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
                    depth_write_enabled: !additive,
                    depth_compare: if additive {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Less
                    },
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };
        let mesh_pipe = make_mesh_pipe("phase_d_mesh", format, false, 1);
        let mesh_add_pipe = make_mesh_pipe("phase_d_mesh_add", format, true, 1);
        let space_mesh_pipe = make_mesh_pipe("phase_d_space_mesh_hdr", hdr_fmt, false, SPACE_MSAA_SAMPLES);
        let space_mesh_add_pipe = make_mesh_pipe("phase_d_space_mesh_add_hdr", hdr_fmt, true, SPACE_MSAA_SAMPLES);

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

        let make_tex_pipe = |lbl, target_fmt, blend: Option<wgpu::BlendState>, depth_write: bool, samples: u32| {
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
                        format: target_fmt,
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
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };

        let tex_inst_vbl = [tex_vbl[0].clone(), inst_vbl];
        let make_tex_inst_pipe = |lbl, target_fmt, blend: Option<wgpu::BlendState>, depth_write: bool, samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(lbl),
                layout: Some(&layout_tex),
                vertex: wgpu::VertexState {
                    module: &shader_tex,
                    entry_point: Some("vs_tex_inst"),
                    compilation_options: Default::default(),
                    buffers: &tex_inst_vbl,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader_tex,
                    entry_point: Some("fs_tex"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_fmt,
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
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };

        let add_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let tex_opaque_pipe = make_tex_pipe("phase_d_tex_opaque", format, None, true, 1);
        let tex_alpha_pipe = make_tex_pipe("phase_d_tex_alpha", format, Some(wgpu::BlendState::ALPHA_BLENDING), false, 1);
        let tex_add_pipe = make_tex_pipe("phase_d_tex_add", format, Some(add_blend), false, 1);
        let space_tex_opaque_pipe = make_tex_pipe("phase_d_space_tex_opaque_hdr", hdr_fmt, None, true, SPACE_MSAA_SAMPLES);
        let space_tex_alpha_pipe = make_tex_pipe("phase_d_space_tex_alpha_hdr", hdr_fmt, Some(wgpu::BlendState::ALPHA_BLENDING), false, SPACE_MSAA_SAMPLES);
        let space_tex_add_pipe = make_tex_pipe("phase_d_space_tex_add_hdr", hdr_fmt, Some(add_blend), false, SPACE_MSAA_SAMPLES);
        let space_tex_inst_opaque_pipe = make_tex_inst_pipe("phase_d_space_tex_inst_opaque_hdr", hdr_fmt, None, true, SPACE_MSAA_SAMPLES);
        let space_tex_inst_alpha_pipe = make_tex_inst_pipe("phase_d_space_tex_inst_alpha_hdr", hdr_fmt, Some(wgpu::BlendState::ALPHA_BLENDING), false, SPACE_MSAA_SAMPLES);
        let space_tex_inst_add_pipe = make_tex_inst_pipe("phase_d_space_tex_inst_add_hdr", hdr_fmt, Some(add_blend), false, SPACE_MSAA_SAMPLES);

        // HDR Bloom + Anamorphic Glare + ACES Filmic Post-Process Pipelines
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_post_bgl"),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_post_layout"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });
        let make_post_pipe = |lbl, entry, target_fmt| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(lbl),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState {
                    module: &shader_post,
                    entry_point: Some("vs_post"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader_post,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_fmt,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let bloom_extract_pipe = make_post_pipe("phase_d_bloom_extract", "fs_bloom_extract", hdr_fmt);
        let bloom_blur_pipe = make_post_pipe("phase_d_bloom_blur", "fs_bloom_blur", hdr_fmt);
        let anamorphic_pipe = make_post_pipe("phase_d_anamorphic", "fs_anamorphic_blur", hdr_fmt);
        let composite_aces_pipe = make_post_pipe("phase_d_composite_aces", "fs_composite_aces", format);

        let make_pbuf = |lbl| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(lbl),
                size: std::mem::size_of::<PostParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let post_extract_buf = make_pbuf("phase_d_post_extract");
        let post_blur_h_buf = make_pbuf("phase_d_post_blur_h");
        let post_blur_v_buf = make_pbuf("phase_d_post_blur_v");
        let post_anam_buf = make_pbuf("phase_d_post_anam");
        let post_comp_buf = make_pbuf("phase_d_post_comp");

        let space_hdr = Self::make_space_hdr_targets(
            device,
            size,
            &post_bgl,
            &clamp_sampler,
            &post_extract_buf,
            &post_blur_h_buf,
            &post_blur_v_buf,
            &post_anam_buf,
            &post_comp_buf,
        );

        let hud_font_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("phase_d_hud_font_bgl"),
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let hud_font_view = if let Some(fd) = kotor_arcade_font() {
            let f_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("phase_d_kotor_font_atlas"),
                size: wgpu::Extent3d { width: fd.width, height: fd.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &f_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &fd.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(fd.width * 4),
                    rows_per_image: Some(fd.height),
                },
                wgpu::Extent3d { width: fd.width, height: fd.height, depth_or_array_layers: 1 },
            );
            f_tex.create_view(&wgpu::TextureViewDescriptor::default())
        } else {
            white_view.clone()
        };
        let hud_font_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("phase_d_hud_font_bg"),
            layout: &hud_font_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&hud_font_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&clamp_sampler) },
            ],
        });

        let layout_2d = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("phase_d_2d_layout"),
            bind_group_layouts: &[&hud_font_bgl],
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
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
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
            shadow_uniform_bg,
            sky_uniform_buf,
            sky_uniform_bg,
            shadow_view,
            shadow_tex_pipe,
            shadow_tex_inst_pipe,
            shadow_mesh_pipe,
            mat_bgl,
            sampler,
            clamp_sampler,
            white_view,
            sky_pipe,
            mesh_pipe,
            mesh_add_pipe,
            tex_opaque_pipe,
            tex_alpha_pipe,
            tex_add_pipe,
            space_sky_pipe,
            space_mesh_pipe,
            space_mesh_add_pipe,
            space_tex_opaque_pipe,
            space_tex_alpha_pipe,
            space_tex_add_pipe,
            space_tex_inst_opaque_pipe,
            space_tex_inst_alpha_pipe,
            space_tex_inst_add_pipe,
            post_bgl,
            post_extract_buf,
            post_blur_h_buf,
            post_blur_v_buf,
            post_anam_buf,
            post_comp_buf,
            bloom_extract_pipe,
            bloom_blur_pipe,
            anamorphic_pipe,
            composite_aces_pipe,
            space_hdr,
            hud_pipe,
            hud_font_bg,
            depth_size: size,
            depth_view,
            track_cache: None,
            space_cache: None,
            boarding_cache: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_space_hdr_targets(
        device: &wgpu::Device,
        size: (u32, u32),
        post_bgl: &wgpu::BindGroupLayout,
        samp: &wgpu::Sampler,
        extract_buf: &wgpu::Buffer,
        blur_h_buf: &wgpu::Buffer,
        blur_v_buf: &wgpu::Buffer,
        anam_buf: &wgpu::Buffer,
        comp_buf: &wgpu::Buffer,
    ) -> SpaceHdrTargets {
        let mk_tex = |lbl, w: u32, h: u32| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(lbl),
                    size: wgpu::Extent3d {
                        width: w.max(1),
                        height: h.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let hw = (size.0 / 2).max(1);
        let hh = (size.1 / 2).max(1);
        let hdr_msaa_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("space_hdr_msaa_color"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: SPACE_MSAA_SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let depth_msaa_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("space_hdr_msaa_depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: SPACE_MSAA_SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let hdr_view = mk_tex("space_hdr_color", size.0, size.1);
        let bloom_a_view = mk_tex("space_bloom_a", hw, hh);
        let bloom_b_view = mk_tex("space_bloom_b", hw, hh);
        let anam_view = mk_tex("space_anam", hw, hh);

        let mk_bg = |lbl, a: &wgpu::TextureView, b: &wgpu::TextureView, c: &wgpu::TextureView, buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(lbl),
                layout: post_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(b) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(c) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(samp) },
                    wgpu::BindGroupEntry { binding: 4, resource: buf.as_entire_binding() },
                ],
            })
        };
        let bg_extract = mk_bg("post_bg_extract", &hdr_view, &hdr_view, &hdr_view, extract_buf);
        let bg_blur_h = mk_bg("post_bg_blur_h", &bloom_a_view, &bloom_a_view, &bloom_a_view, blur_h_buf);
        let bg_blur_v = mk_bg("post_bg_blur_v", &bloom_b_view, &bloom_b_view, &bloom_b_view, blur_v_buf);
        let bg_anam = mk_bg("post_bg_anam", &bloom_a_view, &bloom_a_view, &bloom_a_view, anam_buf);
        let bg_composite = mk_bg("post_bg_comp", &hdr_view, &bloom_a_view, &anam_view, comp_buf);
        SpaceHdrTargets {
            size,
            hdr_msaa_view,
            depth_msaa_view,
            hdr_view,
            bloom_a_view,
            bloom_b_view,
            anam_view,
            bg_extract,
            bg_blur_h,
            bg_blur_v,
            bg_anam,
            bg_composite,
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

    fn ensure_space_cache(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        needed: &[crate::space_combat::SpaceModelId],
    ) -> Option<(u64, usize, usize)> {
        let cache = self.space_cache.get_or_insert_with(|| GpuSpaceCache {
            models: HashMap::new(),
            views: HashMap::new(),
        });
        let missing: Vec<crate::space_combat::SpaceModelId> = needed
            .iter()
            .copied()
            .filter(|id| !cache.models.contains_key(id))
            .collect();
        if missing.is_empty() {
            return None;
        }
        let subset = crate::space_combat::load_space_models_subset(&missing);
        // Always upload raw sRGB bytes as Rgba8Unorm so fs_tex performs single-pass linear PBR decode consistently!
        let tex_fmt = wgpu::TextureFormat::Rgba8Unorm;
        let tex_count = subset.textures.len();
        for (name, raw) in &subset.textures {
            if !cache.views.contains_key(name) {
                cache
                    .views
                    .insert(name.clone(), Self::upload_raw_tex(device, queue, tex_fmt, raw, name));
            }
        }
        let mut uploaded_models = 0usize;
        for id in missing {
            let mut gpu_batches = Vec::new();
            if let Some(model) = subset.models.get(&id) {
                gpu_batches.reserve(model.batches.len());
                for b in &model.batches {
                    if b.verts.is_empty() {
                        continue;
                    }
                    let dv = cache.views.get(&b.mat.diffuse).unwrap_or(&self.white_view);
                    let lv = if b.mat.lightmap.is_empty() {
                        &self.white_view
                    } else {
                        cache.views.get(&b.mat.lightmap).unwrap_or(&self.white_view)
                    };
                    let mat_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(&b.mat.diffuse),
                        layout: &self.mat_bgl,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(dv) },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(lv) },
                            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        ],
                    });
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
                        label: Some("phase_d_static_space_vb"),
                        contents: bytemuck::cast_slice(&gpu_v),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    gpu_batches.push(GpuSpaceBatch {
                        blend: b.mat.blend,
                        is_planet: b.mat.diffuse.starts_with("planet_") || id.is_planet(),
                        mat_bg,
                        vb,
                        count: gpu_v.len() as u32,
                    });
                }
            }
            cache.models.insert(id, gpu_batches);
            uploaded_models += 1;
        }
        Some((subset.elapsed_ms, uploaded_models, tex_count))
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
        if self.space_hdr.size != size {
            self.space_hdr = Self::make_space_hdr_targets(
                device,
                size,
                &self.post_bgl,
                &self.clamp_sampler,
                &self.post_extract_buf,
                &self.post_blur_h_buf,
                &self.post_blur_v_buf,
                &self.post_anam_buf,
                &self.post_comp_buf,
            );
        }
    }

    fn pipe_for(&self, blend: BlendKind) -> &wgpu::RenderPipeline {
        match blend {
            BlendKind::Opaque | BlendKind::PunchThrough => &self.tex_opaque_pipe,
            BlendKind::Alpha => &self.tex_alpha_pipe,
            BlendKind::Additive => &self.tex_add_pipe,
        }
    }

    fn ensure_boarding_cache(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        textures: &HashMap<String, RawTex>,
        batches: &[(MatKey, Vec<TexVert3D>)],
    ) {
        let cache = self.boarding_cache.get_or_insert_with(|| GpuBoardingCache {
            views: HashMap::new(),
            mat_groups: HashMap::new(),
        });
        // Upload interior GLB PBR textures as Rgba8Unorm so fs_tex linearizes them once in space HDR mode.
        let tex_fmt = wgpu::TextureFormat::Rgba8Unorm;
        for (name, raw) in textures {
            if !cache.views.contains_key(name) {
                cache
                    .views
                    .insert(name.clone(), Self::upload_raw_tex(device, queue, tex_fmt, raw, name));
            }
        }
        for (mk, _) in batches {
            if !cache.mat_groups.contains_key(mk) {
                let dv = cache.views.get(&mk.diffuse).unwrap_or(&self.white_view);
                let lv = if mk.lightmap.is_empty() {
                    &self.white_view
                } else {
                    cache.views.get(&mk.lightmap).unwrap_or(&self.white_view)
                };
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(&mk.diffuse),
                    layout: &self.mat_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(dv) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(lv) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                });
                cache.mat_groups.insert(mk.clone(), bg);
            }
        }
    }

    fn space_tex_pipe_for(&self, blend: BlendKind) -> &wgpu::RenderPipeline {
        match blend {
            BlendKind::Opaque | BlendKind::PunchThrough => &self.space_tex_opaque_pipe,
            BlendKind::Alpha => &self.space_tex_alpha_pipe,
            BlendKind::Additive => &self.space_tex_add_pipe,
        }
    }

    fn space_inst_pipe_for(&self, blend: BlendKind) -> &wgpu::RenderPipeline {
        match blend {
            BlendKind::Opaque | BlendKind::PunchThrough => &self.space_tex_inst_opaque_pipe,
            BlendKind::Alpha => &self.space_tex_inst_alpha_pipe,
            BlendKind::Additive => &self.space_tex_inst_add_pipe,
        }
    }
}

/// Live Phase D 3D Arcade Host (owns active Swoop Race or Jedi Starfighter session + GPU state).
pub struct PhaseDArcadeHost {
    active: Option<ActiveArcade>,
    keys: HashSet<KeyCode>,
    mouse_fire: bool,
    mouse_boost: bool,
    pad_prev_buttons: u32,
    pad_prev_hat: Option<u16>,
    pad_y_down: bool,
    pad_y_hold_s: f32,
    pad_tab_pulse: bool,
    pad_l3_down: bool,
    pad_r3_down: bool,
    pad_both_sticks_latched: bool,
    pad_fa_pulse: bool,
    pad_cam_pulse: bool,
    pad_debrief_ready: bool,
    pad_flight: crate::space_combat::FlightPadInput,
    pad_swoop: SwoopPadInput,
    gpu: Option<ArcadeGpu>,
    last_starfighter_camera: Option<crate::space_combat::SpaceCameraMode>,
    pending_completions: std::collections::VecDeque<ArcadeCompletion>,
}

impl Default for PhaseDArcadeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PhaseDArcadeHost {
    fn drop(&mut self) {
        match self.active {
            Some(ActiveArcade::Swoop(_)) => {
                stop_all_swoop_loops();
                stop_swoop_music();
            }
            Some(ActiveArcade::Starfighter(_)) => {
                crate::space_combat::stop_all_space_loops();
                crate::space_combat::stop_space_music();
            }
            Some(ActiveArcade::Citadel(ref mut c)) => {
                c.stop_audio();
                crate::citadel_flight::stop_all_citadel_loops();
                crate::citadel_flight::stop_citadel_music();
            }
            Some(ActiveArcade::Boarding(_)) | Some(ActiveArcade::QuestEnding(_)) => {
                crate::space_voice::stop_hk47();
            }
            None => {}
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
            pad_prev_buttons: 0,
            pad_prev_hat: None,
            pad_y_down: false,
            pad_y_hold_s: 0.0,
            pad_tab_pulse: false,
            pad_l3_down: false,
            pad_r3_down: false,
            pad_both_sticks_latched: false,
            pad_fa_pulse: false,
            pad_cam_pulse: false,
            pad_debrief_ready: false,
            pad_flight: crate::space_combat::FlightPadInput::default(),
            pad_swoop: SwoopPadInput::default(),
            gpu: None,
            last_starfighter_camera: None,
            pending_completions: std::collections::VecDeque::new(),
        }
    }

    /// Configures gauntlet progress display and optionally carries over the player's last
    /// starfighter camera mode (e.g. Cockpit View) across back-to-back gauntlet missions.
    pub fn set_starfighter_gauntlet_context(
        &mut self,
        progress: Option<(usize, usize)>,
        carry_camera: bool,
    ) {
        if let Some(ActiveArcade::Starfighter(sf)) = self.active.as_mut() {
            sf.gauntlet_progress = progress;
            if carry_camera && let Some(cam) = self.last_starfighter_camera {
                sf.camera_mode = cam;
            }
        }
    }

    fn reset_pad_latches(&mut self) {
        self.pad_prev_buttons = 0;
        self.pad_prev_hat = None;
        self.pad_y_down = false;
        self.pad_y_hold_s = 0.0;
        self.pad_tab_pulse = false;
        self.pad_l3_down = false;
        self.pad_r3_down = false;
        self.pad_both_sticks_latched = false;
        self.pad_fa_pulse = false;
        self.pad_cam_pulse = false;
        self.pad_debrief_ready = false;
        self.pad_flight = crate::space_combat::FlightPadInput::default();
        self.pad_swoop = SwoopPadInput::default();
    }

    fn clear_active_stick_latches(&mut self) {
        self.pad_y_down = false;
        self.pad_y_hold_s = 0.0;
        self.pad_tab_pulse = false;
        self.pad_l3_down = false;
        self.pad_r3_down = false;
        self.pad_both_sticks_latched = false;
        self.pad_fa_pulse = false;
        self.pad_cam_pulse = false;
    }

    /// Clears held keyboard/mouse/gamepad state when the OS window loses focus so throttle,
    /// boost, drift, or blasters never stick pressed across Alt-Tab.
    pub fn on_focus_lost(&mut self) {
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
    }

    pub fn take_rumble(&mut self) -> Option<(f32, f32, u32)> {
        if let Some(ActiveArcade::Starfighter(sf)) = self.active.as_mut() {
            return sf.take_rumble();
        }
        None
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn launch(&mut self, req: ArcadeLaunch) {
        stop_all_swoop_loops();
        crate::space_combat::stop_all_space_loops();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
        self.pending_completions.clear();
        self.active = Some(match req {
            ArcadeLaunch::Swoop { track, league, build, best_cs, master_unlocked, apex_unlocked } => {
                start_swoop_music(track);
                let prev_best = (best_cs > 0).then(|| best_cs as f32 / 100.0);
                let board = tsl_sim::phase_d::take_pending_swoop_board()
                    .filter(|b| b.track == track)
                    .unwrap_or_else(|| {
                        SwoopLeaderboardSnapshot::default_for_track(track, prev_best)
                    });
                ActiveArcade::Swoop(SwoopRaceState::new_live_with_board(
                    track,
                    league,
                    build,
                    prev_best,
                    master_unlocked,
                    apex_unlocked,
                    board,
                ))
            }
            ArcadeLaunch::Starfighter { mission, loadout, campaign_segment } => {
                let mut sf = StarfighterState::new_live(mission, loadout, campaign_segment);
                let (umbilical_installed, _) = crate::space_quests::arcade_rpg_context();
                sf.set_umbilical_installed(umbilical_installed);
                ActiveArcade::Starfighter(sf)
            }
        });
    }

    /// Launches a live Citadel Station Local Orbital Flight session (`citadel_flight.rs`) inside
    /// the unified 3D arcade host (6-DoF flight, Swoop HUD, gridded orbital traffic, TSF patrols,
    /// Exchange smuggling, and module docking).
    pub fn launch_citadel(
        &mut self,
        kind: tsl_sim::citadel_orbital::CitadelMissionKind,
        orbital_state: tsl_sim::citadel_orbital::CitadelOrbitalState,
        origin: Option<tsl_sim::citadel_orbital::CitadelModuleId>,
    ) {
        stop_all_swoop_loops();
        crate::space_combat::stop_all_space_loops();
        crate::citadel_flight::stop_all_citadel_loops();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
        self.pending_completions.clear();
        let mut flight =
            crate::citadel_flight::CitadelFlightState::new(kind, orbital_state, origin);
        flight.enable_live_audio();
        self.active = Some(ActiveArcade::Citadel(flight));
    }

    /// Launches directly into the Pirate Cargo Freighter interior boarding module (used by `--space-board`).
    pub(crate) fn launch_boarding(
        &mut self,
        mission: StarfighterMission,
        has_force_sight: bool,
        chain_to_ending: bool,
    ) {
        stop_all_swoop_loops();
        crate::space_combat::stop_all_space_loops();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
        self.pending_completions.clear();
        self.active = Some(ActiveArcade::Boarding(BoardingSession {
            state: Box::new(crate::space_boarding::BoardingState::new(mission, has_force_sight)),
            sortie: None,
            pending_starfighter: None,
            chain_to_ending,
        }));
    }

    /// Launches directly into a mission's post-sortie questgiver ending dialogue scene (used by `--space-quest`).
    pub(crate) fn launch_quest_ending(
        &mut self,
        mission: StarfighterMission,
        sortie: crate::space_combat::SortieOutcomeSummary,
        boarding: Option<crate::space_boarding::BoardingResult>,
    ) {
        stop_all_swoop_loops();
        crate::space_combat::stop_all_space_loops();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
        self.pending_completions.clear();
        let dlg = crate::space_quests::ending_dialogue_for(mission, &sortie, boarding.as_ref());
        self.active = Some(ActiveArcade::QuestEnding(QuestEndingSession {
            state: dlg,
            boarding,
            pending_starfighter: None,
        }));
    }

    pub fn take_completion(&mut self) -> Option<ArcadeCompletion> {
        self.pending_completions.pop_front()
    }

    pub fn on_key(&mut self, key: KeyCode, pressed: bool) -> bool {
        if !self.is_active() {
            return false;
        }
        if pressed {
            if let Some(ActiveArcade::Boarding(b)) = self.active.as_mut() {
                self.keys.insert(key);
                b.state.handle_key_pressed(key);
                if b.state.is_finished() {
                    self.advance_after_boarding();
                }
                return true;
            }
            if let Some(ActiveArcade::QuestEnding(q)) = self.active.as_mut() {
                q.state.handle_key_pressed(key);
                if q.state.is_finished() {
                    self.advance_after_quest_ending();
                }
                return true;
            }
            if let Some(ActiveArcade::Starfighter(sf)) = self.active.as_mut() {
                match sf.phase {
                    crate::space_combat::CombatPhase::Outro => {
                        if matches!(key, KeyCode::Enter | KeyCode::Space | KeyCode::Escape) {
                            let _ = sf.skip_outro_to_debrief();
                        }
                        return true;
                    }
                    crate::space_combat::CombatPhase::FadeOut => {
                        return true;
                    }
                    crate::space_combat::CombatPhase::Debrief => {
                        // Dispatch Debrief keys ONLY here (without inserting into `self.keys`) so
                        // `StarfighterState::step` never double-triggers the same keypress.
                        if sf.handle_debrief_key(key) {
                            if sf.want_redeploy {
                                let settled = ArcadeCompletion::Starfighter {
                                    mission: sf.mission,
                                    won: sf.won,
                                    score: sf.score,
                                    final_loadout: sf.loadout,
                                    restock_spent: sf.restock_spent,
                                    loot_credits: sf.loot_credits,
                                    fighter_loot_drops: sf.fighter_loot_drops,
                                    neutral_loot_drops: sf.neutral_loot_drops,
                                    ace_killed: sf.ace_killed,
                                    escaped_to_dxun: sf.escaped_to_dxun,
                                    dark_side_points: sf.dark_side_points,
                                    ambush_resolution: sf.ambush_resolution,
                                    contraband_pods: sf.contraband_collected,
                                    frigates_disarmed: sf.disarmed_frigates_count(),
                                    campaign_segment: sf.campaign_segment,
                                };
                                self.pending_completions.push_back(settled);
                                sf.restock_spent = 0;
                                sf.redeploy_with_current_loadout();
                            }
                            return true;
                        }
                        if key == KeyCode::Escape || key == KeyCode::Enter {
                            sf.begin_exit_fade();
                            return true;
                        }
                        return true;
                    }
                    crate::space_combat::CombatPhase::Active if sf.paused => {
                        match key {
                            KeyCode::Escape | KeyCode::Enter => {
                                sf.paused = false;
                                return true;
                            }
                            KeyCode::KeyR => {
                                sf.restart_from_initial_loadout();
                                return true;
                            }
                            KeyCode::KeyZ => {
                                sf.toggle_flight_assist();
                                return true;
                            }
                            KeyCode::KeyV => {
                                sf.camera_mode = sf.camera_mode.next();
                                return true;
                            }
                            KeyCode::KeyM => {
                                sf.radar_zoom = sf.radar_zoom.next();
                                return true;
                            }
                            KeyCode::KeyQ => {
                                sf.begin_exit_fade();
                                return true;
                            }
                            KeyCode::KeyJ if sf.can_trigger_light_flee() => {
                                sf.paused = false;
                                let _ = sf.trigger_light_side_flee();
                                return true;
                            }
                            KeyCode::KeyK if sf.can_trigger_undivided_board() => {
                                sf.paused = false;
                                let _ = sf.trigger_undivided_board();
                                return true;
                            }
                            KeyCode::KeyK if sf.can_trigger_optional_board() => {
                                sf.paused = false;
                                let _ = sf.trigger_optional_board();
                                return true;
                            }
                            _ => return true,
                        }
                    }
                    crate::space_combat::CombatPhase::Active => {
                        if key == KeyCode::Escape {
                            sf.paused = true;
                            return true;
                        }
                    }
                }
            } else {
                if self.is_finished() {
                    if let Some(ActiveArcade::Swoop(s)) = self.active.as_mut() {
                        let beat_now = s.best_lap_s <= s.target_record_s();
                        let finish_payload = ArcadeCompletion::Swoop {
                            track: s.track,
                            league: s.league,
                            place: s.finish_place,
                            best_lap_s: s.best_lap_s,
                        };
                        if key == KeyCode::KeyR {
                            self.pending_completions.push_back(finish_payload);
                            s.reset();
                            return true;
                        }
                        if key == KeyCode::KeyM && (s.master_unlocked || (s.league == SwoopLeague::Standard && beat_now)) {
                            self.pending_completions.push_back(finish_payload);
                            s.reset_with_league(SwoopLeague::Master);
                            return true;
                        }
                        if key == KeyCode::KeyX && (s.apex_unlocked || (s.league == SwoopLeague::Master && beat_now)) {
                            self.pending_completions.push_back(finish_payload);
                            s.reset_with_league(SwoopLeague::Apex);
                            return true;
                        }
                    }
                } else if let Some(ActiveArcade::Swoop(s)) = self.active.as_mut() {
                    if key == KeyCode::KeyP {
                        s.paused = !s.paused;
                        return true;
                    }
                    if s.paused && key == KeyCode::KeyR {
                        s.reset();
                        return true;
                    }
                } else if let Some(ActiveArcade::Citadel(c)) = self.active.as_mut() {
                    if c.phase != crate::citadel_flight::CitadelFlightPhase::Active {
                        if key == KeyCode::Escape || key == KeyCode::Enter {
                            self.finish_and_exit();
                            return true;
                        }
                    } else if key == KeyCode::Escape {
                        if c.request_abort_or_confirm() {
                            self.finish_and_exit();
                        }
                        return true;
                    }
                }
                if key == KeyCode::Escape || (key == KeyCode::Enter && self.is_finished()) {
                    self.finish_and_exit();
                    return true;
                }
            }
            self.keys.insert(key);
        } else {
            self.keys.remove(&key);
        }
        true
    }

    pub fn on_cursor_moved(&mut self, x: f32, y: f32, size: (u32, u32)) -> bool {
        if let Some(ActiveArcade::Starfighter(sf)) = self.active.as_mut() {
            let w = size.0.max(1) as f32;
            let h = size.1.max(1) as f32;
            let nx = (x / w) * 2.0 - 1.0;
            let ny = (y / h) * 2.0 - 1.0;
            sf.set_viewport_aspect(w / h);
            sf.set_cursor_ndc(nx, ny);
            return true;
        }
        false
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
            winit::event::MouseButton::Middle => {
                if down {
                    self.keys.insert(KeyCode::KeyF);
                } else {
                    self.keys.remove(&KeyCode::KeyF);
                }
            }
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
        let just = |bit: u32| {
            let mask = 1u32 << bit;
            (frame.buttons & mask) != 0 && (self.pad_prev_buttons & mask) == 0
        };
        let hat_just = |deg: u16| frame.hat == Some(deg) && self.pad_prev_hat != Some(deg);
        let smooth_axis = |v: f32, dz: f32| -> f32 {
            let av = v.abs();
            if av <= dz {
                0.0
            } else {
                let norm = ((av - dz) / (1.0 - dz)).clamp(0.0, 1.0);
                v.signum() * norm.powf(1.30)
            }
        };
        let lx = frame.left.0;
        let ly = frame.left.1;
        let (lt, rt) = frame.triggers;

        let mut want_exit = false;
        let mut clear_sticks = false;
        let mut swoop_finish_push: Option<ArcadeCompletion> = None;

        match &mut self.active {
            Some(ActiveArcade::Swoop(s)) => {
                if s.finished {
                    self.pad_swoop = SwoopPadInput::default();
                    let beat_now = s.best_lap_s <= s.target_record_s();
                    let finish_payload = ArcadeCompletion::Swoop {
                        track: s.track,
                        league: s.league,
                        place: s.finish_place,
                        best_lap_s: s.best_lap_s,
                    };
                    if just(b::X) {
                        swoop_finish_push = Some(finish_payload);
                        s.reset();
                    } else if just(b::Y) && (s.master_unlocked || (s.league == SwoopLeague::Standard && beat_now)) {
                        swoop_finish_push = Some(finish_payload);
                        s.reset_with_league(SwoopLeague::Master);
                    } else if just(b::RIGHT_SHOULDER) && (s.apex_unlocked || (s.league == SwoopLeague::Master && beat_now)) {
                        swoop_finish_push = Some(finish_payload);
                        s.reset_with_league(SwoopLeague::Apex);
                    } else if just(b::A) || just(b::START) {
                        want_exit = true;
                    }
                } else if s.paused {
                    self.pad_swoop = SwoopPadInput::default();
                    if just(b::START) || just(b::A) {
                        s.paused = false;
                    } else if just(b::Y) {
                        s.reset();
                    } else if just(b::B) {
                        want_exit = true;
                    }
                } else if just(b::START) {
                    s.paused = true;
                    self.pad_swoop = SwoopPadInput::default();
                } else {
                    self.pad_swoop = SwoopPadInput {
                        active: true,
                        steer: smooth_axis(lx, 0.18),
                        throttle: rt > 0.20 || ly > 0.25,
                        brake: ly < -0.35,
                        drift: lt > 0.25,
                        jump: has(b::A),
                        shift: has(b::RIGHT_SHOULDER) || has(b::Y),
                        boost: has(b::X) || has(b::B),
                    };
                }
            }
            Some(ActiveArcade::Starfighter(sf)) => {
                if sf.phase == crate::space_combat::CombatPhase::Outro {
                    clear_sticks = true;
                    // Require fresh press after entering Outro so holding `A` for blasters on the
                    // final kill never skips the live 3D cinematic fly-out!
                    if !self.pad_debrief_ready {
                        if !has(b::A) && !has(b::START) {
                            self.pad_debrief_ready = true;
                        }
                    } else if (just(b::A) || just(b::START)) && sf.skip_outro_to_debrief() {
                        // Reset latch so the same press never skips Debrief either!
                        self.pad_debrief_ready = false;
                    }
                    self.pad_flight = crate::space_combat::FlightPadInput { active: true, ..Default::default() };
                    sf.set_pad_input(self.pad_flight);
                } else if sf.phase == crate::space_combat::CombatPhase::FadeOut {
                    clear_sticks = true;
                    self.pad_flight = crate::space_combat::FlightPadInput { active: true, ..Default::default() };
                    sf.set_pad_input(self.pad_flight);
                } else if sf.phase == crate::space_combat::CombatPhase::Debrief {
                    clear_sticks = true;
                    // Debrief & Ordnance Restock Controller Controls (requires fresh press after entering Debrief
                    // so holding `A` for blasters on the final kill never skips the Debrief screen!).
                    if !self.pad_debrief_ready {
                        if !has(b::A) && !has(b::START) {
                            self.pad_debrief_ready = true;
                        }
                    } else {
                        if just(b::X) {
                            let _ = sf.handle_debrief_key(KeyCode::KeyR);
                        }
                        if hat_just(0) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit1);
                        } else if hat_just(90) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit2);
                        } else if hat_just(180) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit3);
                        } else if hat_just(270) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit4);
                        }
                        if just(b::RIGHT_SHOULDER) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit5);
                        }
                        if just(b::LEFT_SHOULDER) {
                            let _ = sf.handle_debrief_key(KeyCode::Digit6);
                        }
                        if just(b::Y) {
                            if sf.handle_debrief_key(KeyCode::KeyN) && sf.want_redeploy {
                                swoop_finish_push = Some(ArcadeCompletion::Starfighter {
                                    mission: sf.mission,
                                    won: sf.won,
                                    score: sf.score,
                                    final_loadout: sf.loadout,
                                    restock_spent: sf.restock_spent,
                                    loot_credits: sf.loot_credits,
                                    fighter_loot_drops: sf.fighter_loot_drops,
                                    neutral_loot_drops: sf.neutral_loot_drops,
                                    ace_killed: sf.ace_killed,
                                    escaped_to_dxun: sf.escaped_to_dxun,
                                    dark_side_points: sf.dark_side_points,
                                    ambush_resolution: sf.ambush_resolution,
                                    contraband_pods: sf.contraband_collected,
                                    frigates_disarmed: sf.disarmed_frigates_count(),
                                    campaign_segment: sf.campaign_segment,
                                });
                                sf.restock_spent = 0;
                                sf.redeploy_with_current_loadout();
                                self.pad_debrief_ready = false;
                            }
                        }
                        if just(b::A) || just(b::START) {
                            sf.begin_exit_fade();
                        }
                    }
                    self.pad_flight = crate::space_combat::FlightPadInput { active: true, ..Default::default() };
                    sf.set_pad_input(self.pad_flight);
                } else if sf.paused {
                    clear_sticks = true;
                    // Tactical Pause Menu Controller Controls (`START` / `A` resumes; NEVER insta-crashes/exits!)
                    if just(b::START) || just(b::A) {
                        sf.paused = false;
                    } else if just(b::Y) {
                        sf.restart_from_initial_loadout();
                    } else if hat_just(0) {
                        sf.toggle_flight_assist();
                    } else if just(b::X) {
                        sf.camera_mode = sf.camera_mode.next();
                    } else if just(b::BACK) {
                        sf.radar_zoom = sf.radar_zoom.next();
                    } else if just(b::B) {
                        sf.begin_exit_fade();
                    } else if just(b::RIGHT_SHOULDER) && sf.can_trigger_light_flee() {
                        sf.paused = false;
                        let _ = sf.trigger_light_side_flee();
                    } else if just(b::LEFT_SHOULDER) && sf.can_trigger_undivided_board() {
                        sf.paused = false;
                        let _ = sf.trigger_undivided_board();
                    } else if just(b::LEFT_SHOULDER) && sf.can_trigger_optional_board() {
                        sf.paused = false;
                        let _ = sf.trigger_optional_board();
                    }
                    self.pad_flight = crate::space_combat::FlightPadInput { active: true, ..Default::default() };
                    sf.set_pad_input(self.pad_flight);
                } else {
                    self.pad_debrief_ready = false;
                    if just(b::START) {
                        // Pressing START opens the Tactical Pause Menu instead of abruptly closing the game!
                        clear_sticks = true;
                        sf.paused = true;
                        self.pad_flight = crate::space_combat::FlightPadInput { active: true, ..Default::default() };
                        sf.set_pad_input(self.pad_flight);
                    } else {
                        // === EXACT USER-SPECIFIED SPACE COMBAT CONTROLLER MAPPING (Full Analog + Zero Keyboard Clobber!) ===
                        // Left Stick X = Roll (`+lx` rolls RIGHT); Left Stick Y = Pitch (pull back `ly < 0` pitches UP `+1.0`!)
                        // LT = Yaw Left (`+1.0`), RT = Yaw Right (`-1.0`)
                        // RB = Throttle, LB = Brake, RB + LB together (braking during throttle) = SHARP HIGH-G TURN!
                        // A = Blasters (swiveling turrets + wingtip heavy lasers)
                        // B = Special Weapon / Guided Missile Launch
                        // X = Switch Weapon (`CM-3` -> `Proton Torp` -> `4x Cluster`)
                        // Y = Switch Target (tap < 0.28s) / Target-Tracking Camera (hold >= 0.28s)
                        // L3 + R3 together = Deploy Flares (`R3` alone = Switch Camera)
                        // D-Pad Up = Toggle Flight Assist (`FA ON/OFF`)!
                        // Select / View (`BACK`) = Cycle 3-Level Tactical Radar (`NEAR` / `MID` / `FULL MAP`)!
                        let roll = smooth_axis(lx, 0.14);
                        let pitch = -smooth_axis(ly, 0.14);
                        let lt_s = if lt > 0.08 { ((lt - 0.08) / 0.92).clamp(0.0, 1.0) } else { 0.0 };
                        let rt_s = if rt > 0.08 { ((rt - 0.08) / 0.92).clamp(0.0, 1.0) } else { 0.0 };
                        let yaw = (lt_s - rt_s).clamp(-1.0, 1.0);

                        // Y: Tap (< 0.34s) = Switch Target; Hold (>= 0.34s) = Target-Tracking Camera!
                        let y_now = has(b::Y);
                        if y_now {
                            self.pad_y_down = true;
                        } else if self.pad_y_down {
                            if self.pad_y_hold_s < 0.34 {
                                self.pad_tab_pulse = true;
                            }
                            self.pad_y_down = false;
                            self.pad_y_hold_s = 0.0;
                        }

                        // L3 + R3 together = Flares (Chaff & Sensor Decoys)!
                        // L3 alone release = Force Battle Precognition (Slow-Mo Time Dilation!);
                        // R3 alone release = Switch Camera; Flight Assist is mapped cleanly to D-Pad Up!
                        let l3 = has(b::LEFT_STICK);
                        let r3 = has(b::RIGHT_STICK);
                        let flares_combo = l3 && r3;
                        let mut flare_edge = false;
                        let mut l3_reflex_edge = false;
                        if flares_combo && !self.pad_both_sticks_latched {
                            self.pad_both_sticks_latched = true;
                            flare_edge = true;
                        }
                        if !l3 && self.pad_l3_down && !self.pad_both_sticks_latched {
                            l3_reflex_edge = true;
                        }
                        if !r3 && self.pad_r3_down && !self.pad_both_sticks_latched {
                            self.pad_cam_pulse = true;
                        }
                        if !l3 && !r3 {
                            self.pad_both_sticks_latched = false;
                        }
                        self.pad_l3_down = l3;
                        self.pad_r3_down = r3;

                        // Merge edge pulses safely in case multiple `on_pad` polls happen before one `step()`
                        let f = &mut self.pad_flight;
                        f.active = true;
                        f.roll = roll;
                        f.pitch = pitch;
                        f.yaw = yaw;
                        f.turret_x = smooth_axis(frame.right.0, 0.16);
                        f.turret_y = smooth_axis(frame.right.1, 0.16);
                        f.throttle = has(b::RIGHT_SHOULDER);
                        f.brake = has(b::LEFT_SHOULDER);
                        f.fire_blasters = has(b::A);
                        f.launch_spw |= just(b::B);
                        f.switch_weapon |= just(b::X);
                        f.deploy_flares |= flare_edge;
                        // Select / View button (Razer Wolverine & Xbox `BACK`) cycles 3-level Tactical Radar Zoom!
                        f.cycle_radar |= just(b::BACK);
                        // D-Pad Up = Flight Assist ON/OFF!
                        // D-Pad Down = Stealth Baffles (when undetected / cloaked / out of sensor range),
                        //              otherwise Force Barrier Shield during active detected combat!
                        // L3 alone / D-Pad Left = Force Slow-Mo Reflex; D-Pad Right = Force Repulse!
                        f.toggle_fa |= hat_just(0);
                        f.force_reflex |= l3_reflex_edge || hat_just(270);
                        if hat_just(180) {
                            if !sf.player_detected || sf.stealth_active || sf.can_engage_stealth() {
                                f.toggle_stealth = true;
                            } else {
                                f.force_shield = true;
                            }
                        }
                        f.force_shockwave |= hat_just(90);
                    }
                }
            }
            Some(ActiveArcade::Citadel(c)) => {
                if c.phase != crate::citadel_flight::CitadelFlightPhase::Active {
                    if just(b::A) || just(b::B) || just(b::START) {
                        want_exit = true;
                    }
                } else {
                    if just(b::START) && c.request_abort_or_confirm() {
                        want_exit = true;
                    }
                    if !want_exit {
                        let in_dock_corridor = c.mission
                            == tsl_sim::citadel_orbital::CitadelMissionKind::FreeRoamDiscovery
                            && c.docking_candidate.is_some();
                        if in_dock_corridor && just(b::A) {
                            c.request_pad_dock();
                        }
                        if hat_just(90) {
                            c.toggle_hover_dock_assist();
                        }
                        if hat_just(270) {
                            c.cycle_nav_target();
                        }
                        let mut pad = crate::space_combat::FlightPadInput::default();
                        pad.active = true;
                        pad.yaw = smooth_axis(lx, 0.16);
                        pad.pitch = smooth_axis(ly, 0.16);
                        pad.roll = smooth_axis(frame.right.0, 0.16);
                        pad.throttle = rt > 0.20 || has(b::RIGHT_SHOULDER);
                        pad.brake = lt > 0.20 || has(b::LEFT_SHOULDER);
                        pad.fire_blasters = has(b::A) && !in_dock_corridor;
                        pad.launch_spw = just(b::B);
                        pad.deploy_flares = just(b::X);
                        pad.switch_target = just(b::Y);
                        pad.cycle_radar = just(b::BACK);
                        pad.toggle_fa = hat_just(0);
                        pad.switch_cam = hat_just(180);
                        c.set_pad_input(pad);
                    }
                }
            }
            Some(ActiveArcade::Boarding(b)) => {
                b.state.handle_pad(frame, self.pad_prev_buttons, self.pad_prev_hat);
                if b.state.is_finished() {
                    want_exit = true;
                }
            }
            Some(ActiveArcade::QuestEnding(q)) => {
                q.state.handle_pad(frame, self.pad_prev_buttons, self.pad_prev_hat);
                if q.state.is_finished() {
                    want_exit = true;
                }
            }
            None => {}
        }

        self.pad_prev_buttons = frame.buttons;
        self.pad_prev_hat = frame.hat;
        if let Some(done) = swoop_finish_push {
            self.pending_completions.push_back(done);
        }
        if clear_sticks {
            self.clear_active_stick_latches();
        }
        if want_exit {
            match self.active {
                Some(ActiveArcade::Boarding(_)) => self.advance_after_boarding(),
                Some(ActiveArcade::QuestEnding(_)) => self.advance_after_quest_ending(),
                _ => self.finish_and_exit(),
            }
        }
        true
    }

    fn is_finished(&self) -> bool {
        match &self.active {
            Some(ActiveArcade::Swoop(s)) => s.finished,
            Some(ActiveArcade::Starfighter(s)) => s.finished,
            Some(ActiveArcade::Citadel(c)) => {
                c.phase != crate::citadel_flight::CitadelFlightPhase::Active
            }
            Some(ActiveArcade::Boarding(b)) => b.state.is_finished(),
            Some(ActiveArcade::QuestEnding(q)) => q.state.is_finished(),
            None => false,
        }
    }

    fn build_starfighter_completion(s: &StarfighterState) -> ArcadeCompletion {
        ArcadeCompletion::Starfighter {
            mission: s.mission,
            won: s.won,
            score: s.score,
            final_loadout: s.loadout,
            restock_spent: s.restock_spent,
            loot_credits: s.loot_credits,
            fighter_loot_drops: s.fighter_loot_drops,
            neutral_loot_drops: s.neutral_loot_drops,
            ace_killed: s.ace_killed,
            escaped_to_dxun: s.escaped_to_dxun,
            dark_side_points: s.dark_side_points,
            ambush_resolution: s.ambush_resolution,
            contraband_pods: s.contraband_collected,
            frigates_disarmed: s.disarmed_frigates_count(),
            campaign_segment: s.campaign_segment,
        }
    }

    /// Concludes a finished Starfighter sortie, seamlessly handing off into the Pirate Cargo
    /// Freighter boarding interior (when docked via Flexible Umbilical) or the mission's
    /// post-sortie questgiver ending dialogue (on victory), or exiting straight back on defeat/abort.
    fn complete_starfighter_sortie(&mut self) {
        crate::space_combat::stop_all_space_loops();
        crate::space_combat::stop_space_music();
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();

        let Some(ActiveArcade::Starfighter(s)) = self.active.take() else {
            return;
        };
        self.last_starfighter_camera = Some(s.camera_mode);
        let sf_completion = Self::build_starfighter_completion(&s);
        let handoff = s.post_sortie_handoff();

        match handoff {
            crate::space_combat::PostSortieHandoff::BoardingModule { mission, sortie, .. } => {
                let (_, has_force_sight) = crate::space_quests::arcade_rpg_context();
                self.active = Some(ActiveArcade::Boarding(BoardingSession {
                    state: Box::new(crate::space_boarding::BoardingState::new(mission, has_force_sight)),
                    sortie: Some(sortie),
                    pending_starfighter: Some(sf_completion),
                    chain_to_ending: true,
                }));
            }
            crate::space_combat::PostSortieHandoff::QuestgiverEnding { mission, sortie } => {
                let dlg = crate::space_quests::ending_dialogue_for(mission, &sortie, None);
                self.active = Some(ActiveArcade::QuestEnding(QuestEndingSession {
                    state: dlg,
                    boarding: None,
                    pending_starfighter: Some(sf_completion),
                }));
            }
            crate::space_combat::PostSortieHandoff::DebriefOnly => {
                self.pending_completions.push_back(sf_completion);
                self.gpu = None;
            }
        }
    }

    fn advance_after_boarding(&mut self) {
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();

        let Some(ActiveArcade::Boarding(b)) = self.active.take() else {
            return;
        };
        let mission = b.state.mission;
        let boarding_res = b.state.result().cloned();

        if b.chain_to_ending {
            let sortie = b
                .sortie
                .unwrap_or_else(|| crate::space_quests::sample_sortie_summary(mission));
            let dlg = crate::space_quests::ending_dialogue_for(mission, &sortie, boarding_res.as_ref());
            self.active = Some(ActiveArcade::QuestEnding(QuestEndingSession {
                state: dlg,
                boarding: boarding_res,
                pending_starfighter: b.pending_starfighter,
            }));
        } else {
            if boarding_res.is_some() {
                crate::space_quests::push_pending_rpg_resolution(mission, boarding_res, None);
            }
            if let Some(sf_c) = b.pending_starfighter {
                self.pending_completions.push_back(sf_c);
            }
            self.gpu = None;
        }
    }

    fn advance_after_quest_ending(&mut self) {
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();

        let Some(ActiveArcade::QuestEnding(q)) = self.active.take() else {
            return;
        };
        let mission = q.state.mission;
        let chosen = q.state.chosen_outcome().cloned();
        if chosen.is_some() || q.boarding.is_some() {
            crate::space_quests::push_pending_rpg_resolution(mission, q.boarding, chosen);
        }
        if let Some(sf_c) = q.pending_starfighter {
            self.pending_completions.push_back(sf_c);
        }
        self.gpu = None;
    }

    fn finish_and_exit(&mut self) {
        let was_swoop = matches!(self.active, Some(ActiveArcade::Swoop(_)));
        let was_space = matches!(self.active, Some(ActiveArcade::Starfighter(_)));
        let was_citadel = matches!(self.active, Some(ActiveArcade::Citadel(_)));
        stop_all_swoop_loops();
        crate::space_combat::stop_all_space_loops();
        crate::citadel_flight::stop_all_citadel_loops();
        if was_swoop {
            stop_swoop_music();
        }
        if was_space {
            crate::space_combat::stop_space_music();
        }
        if was_citadel {
            crate::citadel_flight::stop_citadel_music();
        }
        if let Some(mode) = self.active.take() {
            match mode {
                ActiveArcade::Swoop(s) => {
                    self.pending_completions.push_back(ArcadeCompletion::Swoop {
                        track: s.track,
                        league: s.league,
                        place: if s.finished { s.finish_place } else { 4 },
                        best_lap_s: if s.finished { s.best_lap_s } else { 999.0 },
                    });
                }
                ActiveArcade::Starfighter(s) => {
                    self.last_starfighter_camera = Some(s.camera_mode);
                    self.pending_completions.push_back(Self::build_starfighter_completion(&s));
                }
                ActiveArcade::Citadel(mut c) => {
                    c.stop_audio();
                    self.pending_completions
                        .push_back(ArcadeCompletion::Citadel(c.build_mission_result()));
                }
                ActiveArcade::Boarding(b) => {
                    if let Some(res) = b.state.result().cloned() {
                        crate::space_quests::push_pending_rpg_resolution(b.state.mission, Some(res), None);
                    }
                    if let Some(sf_c) = b.pending_starfighter {
                        self.pending_completions.push_back(sf_c);
                    }
                }
                ActiveArcade::QuestEnding(q) => {
                    let chosen = q.state.chosen_outcome().cloned();
                    if chosen.is_some() || q.boarding.is_some() {
                        crate::space_quests::push_pending_rpg_resolution(q.state.mission, q.boarding, chosen);
                    }
                    if let Some(sf_c) = q.pending_starfighter {
                        self.pending_completions.push_back(sf_c);
                    }
                }
            }
        }
        self.keys.clear();
        self.mouse_fire = false;
        self.mouse_boost = false;
        self.reset_pad_latches();
        // Release dedicated arcade HDR/shadow/starship/track GPU caches when returning to the RPG.
        self.gpu = None;
    }

    pub fn step(&mut self, dt: f32) {
        let mut trigger_starfighter_handoff = false;
        let mut trigger_boarding_done = false;
        let mut trigger_quest_done = false;
        match &mut self.active {
            Some(ActiveArcade::Swoop(s)) => {
                s.step_with_pad(dt, &self.keys, self.mouse_fire, self.mouse_boost, self.pad_swoop);
            }
            Some(ActiveArcade::Starfighter(s)) => {
                if self.pad_y_down {
                    self.pad_y_hold_s += dt.clamp(0.0, 0.05);
                }
                self.pad_flight.track_cam = self.pad_y_down && self.pad_y_hold_s >= 0.34;
                self.pad_flight.switch_target |= std::mem::take(&mut self.pad_tab_pulse);
                self.pad_flight.toggle_fa |= std::mem::take(&mut self.pad_fa_pulse);
                self.pad_flight.switch_cam |= std::mem::take(&mut self.pad_cam_pulse);
                s.set_pad_input(self.pad_flight);
                // Clear consumed one-shot pulses from host accumulator after delivering to StarfighterState
                self.pad_flight.launch_spw = false;
                self.pad_flight.switch_weapon = false;
                self.pad_flight.deploy_flares = false;
                self.pad_flight.switch_target = false;
                self.pad_flight.toggle_fa = false;
                self.pad_flight.switch_cam = false;
                self.pad_flight.cycle_radar = false;
                self.pad_flight.turret_focus = false;
                self.pad_flight.turret_pd = false;
                self.pad_flight.wing_attack = false;
                self.pad_flight.wing_cover = false;
                self.pad_flight.force_reflex = false;
                self.pad_flight.force_shield = false;
                self.pad_flight.force_shockwave = false;
                self.pad_flight.toggle_stealth = false;
                s.step(dt, &self.keys, self.mouse_fire, self.mouse_boost);
                if s.ready_to_exit() {
                    trigger_starfighter_handoff = true;
                }
            }
            Some(ActiveArcade::Citadel(c)) => {
                c.step(dt, &self.keys, self.mouse_fire, self.mouse_boost);
            }
            Some(ActiveArcade::Boarding(b)) => {
                b.state.step(dt, &self.keys);
                if b.state.is_finished() {
                    trigger_boarding_done = true;
                }
            }
            Some(ActiveArcade::QuestEnding(q)) => {
                q.state.step(dt);
                if q.state.is_finished() {
                    trigger_quest_done = true;
                }
            }
            None => {}
        }
        if trigger_starfighter_handoff {
            self.complete_starfighter_sortie();
        } else if trigger_boarding_done {
            self.advance_after_boarding();
        } else if trigger_quest_done {
            self.advance_after_quest_ending();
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
        if self.active.is_none() {
            return;
        }
        let aspect = (size.0.max(1) as f32) / (size.1.max(1) as f32);
        let is_starfighter = matches!(self.active, Some(ActiveArcade::Starfighter(_)));
        let (swoop_track, uniforms, dyn_tex_batches, space_instances, space_needed, verts_3d, verts_add, verts_2d) = match self.active.as_mut().unwrap() {
            ActiveArcade::Swoop(s) => {
                let (u, dtb, v3, va, v2, _) = s.build_scene(aspect);
                (Some(s.track), u, dtb, Vec::new(), Vec::new(), v3, va, v2)
            }
            ActiveArcade::Starfighter(s) => {
                s.set_viewport_aspect(aspect);
                let (u, inst, v3, va, v2, _) = s.build_scene(aspect);
                let mut needed = s.required_model_ids();
                for &(id, _) in &inst {
                    if !needed.contains(&id) {
                        needed.push(id);
                    }
                }
                (None, u, Vec::new(), inst, needed, v3, va, v2)
            }
            ActiveArcade::Citadel(c) => {
                let (u, v3, va, v2, _) = c.build_scene(aspect);
                (None, u, Vec::new(), Vec::new(), Vec::new(), v3, va, v2)
            }
            ActiveArcade::Boarding(b) => {
                let (u, tb, v3, va, v2) = b.state.build_scene(aspect, size);
                (None, u, tb, Vec::new(), Vec::new(), v3, va, v2)
            }
            ActiveArcade::QuestEnding(q) => {
                let (u, tb, v3, va, v2) = q.state.build_scene(aspect, size);
                (None, u, tb, Vec::new(), Vec::new(), v3, va, v2)
            }
        };

        if self.gpu.as_ref().is_none_or(|g| g.format != format) {
            self.gpu = Some(ArcadeGpu::new(device, queue, format, size));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.ensure_depth(device, size);
        let mut space_load_stats = None;
        if let Some(tr) = swoop_track {
            gpu.ensure_track_cache(device, queue, tr);
        } else if let Some(ActiveArcade::Boarding(b)) = self.active.as_ref() {
            if !dyn_tex_batches.is_empty() {
                gpu.ensure_boarding_cache(device, queue, b.state.interior_textures(), &dyn_tex_batches);
            }
        } else if let Some(ActiveArcade::QuestEnding(q)) = self.active.as_ref() {
            if !dyn_tex_batches.is_empty() {
                gpu.ensure_boarding_cache(device, queue, q.state.scene_textures(), &dyn_tex_batches);
            }
        } else if !space_needed.is_empty() {
            space_load_stats = gpu.ensure_space_cache(device, queue, &space_needed);
        }
        if let (Some((load_ms, model_cnt, tex_cnt)), Some(ActiveArcade::Starfighter(s))) =
            (space_load_stats, self.active.as_mut())
        {
            s.record_asset_load(load_ms, model_cnt, tex_cnt);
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

        // Group GPU-instanced space models by SpaceModelId -> 1 tiny instance buffer for ALL 28+ starships!
        let mut space_inst_ranges: Vec<(crate::space_combat::SpaceModelId, std::ops::Range<u32>)> = Vec::new();
        let space_inst_buf: Option<wgpu::Buffer> = if !space_instances.is_empty() {
            let mut grouped: HashMap<crate::space_combat::SpaceModelId, Vec<SpaceInstanceRaw>> = HashMap::new();
            for (id, mat) in space_instances {
                grouped.entry(id).or_default().push(SpaceInstanceRaw::from_mat4(mat));
            }
            let mut flat: Vec<SpaceInstanceRaw> = Vec::with_capacity(grouped.values().map(Vec::len).sum());
            for (id, list) in grouped {
                let start = flat.len() as u32;
                flat.extend_from_slice(&list);
                let end = flat.len() as u32;
                space_inst_ranges.push((id, start..end));
            }
            Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("phase_d_space_inst_vb"),
                contents: bytemuck::cast_slice(&flat),
                usage: wgpu::BufferUsages::VERTEX,
            }))
        } else {
            None
        };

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
        let is_space = swoop_track.is_none();
        if is_space {
            let full_texel = [1.0 / (size.0.max(1) as f32), 1.0 / (size.1.max(1) as f32)];
            let half_texel = [1.0 / ((size.0 / 2).max(1) as f32), 1.0 / ((size.1 / 2).max(1) as f32)];
            // Project canonical system star into screen UV for Mihaly Sun-Climb optical flare & glare!
            let cam_p = Vec3::new(uniforms.cam_pos[0], uniforms.cam_pos[1], uniforms.cam_pos[2]);
            let sun_d = Vec3::new(uniforms.light_dir[0], uniforms.light_dir[1], uniforms.light_dir[2]).normalize_or_zero();
            let clip_s = vp * (cam_p + sun_d * 1800.0).extend(1.0);
            let inv_vp = Mat4::from_cols_array_2d(&uniforms.inv_view_proj);
            let center_far = inv_vp * Vec4::new(0.0, 0.0, 1.0, 1.0);
            let cam_fwd = (center_far.truncate() / center_far.w - cam_p).normalize_or_zero();
            let sun_dot = cam_fwd.dot(sun_d);
            let (sun_screen, sun_tint) = if is_starfighter && clip_s.w > 0.1 && sun_dot > 0.20 {
                let suv_x = (clip_s.x / clip_s.w) * 0.5 + 0.5;
                let suv_y = 0.5 - (clip_s.y / clip_s.w) * 0.5;
                let off_screen_fade = 1.0 - ((suv_x - 0.5).abs().max((suv_y - 0.5).abs()) - 0.52).clamp(0.0, 0.35) / 0.35;
                let facing = ((sun_dot - 0.25) / 0.75).clamp(0.0, 1.0) * off_screen_fade;
                (
                    [suv_x, suv_y, facing, aspect],
                    [uniforms.sun_color[0], uniforms.sun_color[1], uniforms.sun_color[2], 1.0],
                )
            } else {
                ([0.5, 0.5, 0.0, aspect], [1.0, 0.94, 0.82, 0.0])
            };
            let zero_s = [0.5, 0.5, 0.0, aspect];
            let zero_t = [0.0; 4];
            queue.write_buffer(&gpu.post_extract_buf, 0, bytemuck::bytes_of(&PostParams { texel: full_texel, dir_or_flag: [0.0, 0.0], sun_screen: zero_s, sun_tint: zero_t }));
            queue.write_buffer(&gpu.post_blur_h_buf, 0, bytemuck::bytes_of(&PostParams { texel: half_texel, dir_or_flag: [1.5, 0.0], sun_screen: zero_s, sun_tint: zero_t }));
            queue.write_buffer(&gpu.post_blur_v_buf, 0, bytemuck::bytes_of(&PostParams { texel: half_texel, dir_or_flag: [0.0, 1.5], sun_screen: zero_s, sun_tint: zero_t }));
            queue.write_buffer(&gpu.post_anam_buf, 0, bytemuck::bytes_of(&PostParams { texel: half_texel, dir_or_flag: [1.0, 0.0], sun_screen: zero_s, sun_tint: zero_t }));
            queue.write_buffer(
                &gpu.post_comp_buf,
                0,
                bytemuck::bytes_of(&PostParams {
                    texel: full_texel,
                    dir_or_flag: [if format.is_srgb() { 1.0 } else { 0.0 }, uniforms.params[0]],
                    sun_screen,
                    sun_tint,
                }),
            );

            // Pass 0 (Space Combat Only): 2048x2048 Directional System Star Shadow Map Depth Pass!
            if uniforms.sun_color[3] > 0.0001 {
                let mut sp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("phase_d_space_shadow_pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &gpu.shadow_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                if let (Some(sc), Some(ib)) = (gpu.space_cache.as_ref(), space_inst_buf.as_ref()) {
                    sp.set_pipeline(&gpu.shadow_tex_inst_pipe);
                    sp.set_bind_group(0, &gpu.shadow_uniform_bg, &[]);
                    sp.set_vertex_buffer(1, ib.slice(..));
                    for (id, range) in &space_inst_ranges {
                        // Never cast coarse world shadows from the close-up 3D cockpit, yoke, or pilot hands!
                        if matches!(
                            *id,
                            crate::space_combat::SpaceModelId::EbonHawkCockpit
                                | crate::space_combat::SpaceModelId::EbonHawkYoke
                                | crate::space_combat::SpaceModelId::PilotArmRight
                                | crate::space_combat::SpaceModelId::PilotArmLeft
                        ) {
                            continue;
                        }
                        if let Some(batches) = sc.models.get(id) {
                            for b in batches {
                                if !matches!(b.blend, BlendKind::Opaque | BlendKind::PunchThrough) || b.is_planet {
                                    continue;
                                }
                                sp.set_vertex_buffer(0, b.vb.slice(..));
                                sp.draw(0..b.count, range.clone());
                            }
                        }
                    }
                }
                if !dyn_gpu_bufs.is_empty() {
                    sp.set_pipeline(&gpu.shadow_tex_pipe);
                    sp.set_bind_group(0, &gpu.shadow_uniform_bg, &[]);
                    for (mk, vb, count) in &dyn_gpu_bufs {
                        if !matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough)
                            || mk.diffuse.starts_with("planet_")
                        {
                            continue;
                        }
                        sp.set_vertex_buffer(0, vb.slice(..));
                        sp.draw(0..*count, 0..1);
                    }
                }
                if let Some(vb) = &vb3d {
                    sp.set_pipeline(&gpu.shadow_mesh_pipe);
                    sp.set_bind_group(0, &gpu.shadow_uniform_bg, &[]);
                    sp.set_vertex_buffer(0, vb.slice(..));
                    sp.draw(0..verts_3d.len() as u32, 0..1);
                }
            }
        }

        // Pass 1 (Swoop Racing Only): Atmospheric Sky Gradient (Space Sky runs inside the unified 4x MSAA pass!)
        if !is_space {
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

        // Pass 2: 3D Depth-Buffered World (4x MSAA Linear HDR + Shadow Mapping in Space; Direct in Swoop!)
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("phase_d_3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: if is_space { &gpu.space_hdr.hdr_msaa_view } else { target },
                    resolve_target: is_space.then_some(&gpu.space_hdr.hdr_view),
                    ops: wgpu::Operations {
                        load: if is_space { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: if is_space { &gpu.space_hdr.depth_msaa_view } else { &gpu.depth_view },
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if is_space {
                rp.set_pipeline(&gpu.space_sky_pipe);
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.draw(0..3, 0..1);
            }

            if let (Some(_), Some(tc)) = (swoop_track, gpu.track_cache.as_ref()) {
                for sb in &tc.sky_batches {
                    rp.set_pipeline(gpu.pipe_for(sb.blend));
                    rp.set_bind_group(0, &gpu.sky_uniform_bg, &[]);
                    rp.set_bind_group(1, &sb.mat_bg, &[]);
                    rp.set_vertex_buffer(0, sb.vb.slice(..));
                    rp.draw(0..sb.count, 0..1);
                }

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
            }

            // 2c. GPU-Instanced Static High-Poly Cycles-Baked Starships & Planets (Opaque & Punch-Through!)
            if is_space
                && let (Some(sc), Some(ib)) = (gpu.space_cache.as_ref(), space_inst_buf.as_ref())
            {
                rp.set_pipeline(&gpu.space_tex_inst_opaque_pipe);
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.set_vertex_buffer(1, ib.slice(..));
                for (id, range) in &space_inst_ranges {
                    if let Some(batches) = sc.models.get(id) {
                        for b in batches {
                            if !matches!(b.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                                continue;
                            }
                            rp.set_bind_group(1, &b.mat_bg, &[]);
                            rp.set_vertex_buffer(0, b.vb.slice(..));
                            rp.draw(0..b.count, range.clone());
                        }
                    }
                }
            }

            // 2c-boarding. Opaque & Punch-Through Cycles-baked Pirate Freighter Interior GLB batches (4x MSAA HDR!)
            if is_space
                && !dyn_gpu_bufs.is_empty()
                && let Some(bc) = gpu.boarding_cache.as_ref()
            {
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if !matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = bc.mat_groups.get(mk) {
                        rp.set_pipeline(&gpu.space_tex_opaque_pipe);
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }

            // 2c-swoop. Opaque & Punch-Through dynamic retail KOTOR II models for Swoop Racing
            if !is_space
                && let Some(mats) = gpu.track_cache.as_ref().map(|tc| &tc.mat_groups)
            {
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if !matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = mats.get(mk) {
                        rp.set_pipeline(&gpu.tex_opaque_pipe);
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }

            // 2d. Untextured 3D geometry (Cylindrical Turret Barrels, Aerodynamic Warheads, Swoop Ramps/Mines)
            if let Some(vb) = &vb3d {
                rp.set_pipeline(if is_space { &gpu.space_mesh_pipe } else { &gpu.mesh_pipe });
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.draw(0..verts_3d.len() as u32, 0..1);
            }

            if let (Some(_), Some(tc)) = (swoop_track, gpu.track_cache.as_ref()) {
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
            }

            // 2f. Alpha & Additive GPU-Instanced Space Models + Swoop Dynamic Models
            if is_space
                && let (Some(sc), Some(ib)) = (gpu.space_cache.as_ref(), space_inst_buf.as_ref())
            {
                for (id, range) in &space_inst_ranges {
                    if let Some(batches) = sc.models.get(id) {
                        for b in batches {
                            if matches!(b.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                                continue;
                            }
                            rp.set_pipeline(gpu.space_inst_pipe_for(b.blend));
                            rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                            rp.set_bind_group(1, &b.mat_bg, &[]);
                            rp.set_vertex_buffer(0, b.vb.slice(..));
                            rp.set_vertex_buffer(1, ib.slice(..));
                            rp.draw(0..b.count, range.clone());
                        }
                    }
                }
            }
            if is_space
                && !dyn_gpu_bufs.is_empty()
                && let Some(bc) = gpu.boarding_cache.as_ref()
            {
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = bc.mat_groups.get(mk) {
                        rp.set_pipeline(gpu.space_tex_pipe_for(mk.blend));
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }
            if !is_space
                && let Some(mats) = gpu.track_cache.as_ref().map(|tc| &tc.mat_groups)
            {
                for (mk, vb, count) in &dyn_gpu_bufs {
                    if matches!(mk.blend, BlendKind::Opaque | BlendKind::PunchThrough) {
                        continue;
                    }
                    if let Some(bg) = mats.get(mk) {
                        rp.set_pipeline(gpu.pipe_for(mk.blend));
                        rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                        rp.set_bind_group(1, bg, &[]);
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.draw(0..*count, 0..1);
                    }
                }
            }

            // 2g. Volumetric HDR Additive Engines, RCS Air Bursts, Lasers, Proton Torpedoes & Explosions!
            if let Some(vba) = &vb_add {
                rp.set_pipeline(if is_space { &gpu.space_mesh_add_pipe } else { &gpu.mesh_add_pipe });
                rp.set_bind_group(0, &gpu.uniform_bg, &[]);
                rp.set_vertex_buffer(0, vba.slice(..));
                rp.draw(0..verts_add.len() as u32, 0..1);
            }
        }

        // Pass 2.5 (Space Combat Only): Multi-Pass HDR Bloom + Star Wars Anamorphic Streak Glare + ACES Filmic Composite!
        if is_space {
            let run_post = |enc: &mut wgpu::CommandEncoder, lbl: &str, dst: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, bg: &wgpu::BindGroup| {
                let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(lbl),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dst,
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
                rp.set_pipeline(pipe);
                rp.set_bind_group(0, bg, &[]);
                rp.draw(0..3, 0..1);
            };
            run_post(&mut enc, "space_bloom_extract", &gpu.space_hdr.bloom_a_view, &gpu.bloom_extract_pipe, &gpu.space_hdr.bg_extract);
            run_post(&mut enc, "space_bloom_blur_h", &gpu.space_hdr.bloom_b_view, &gpu.bloom_blur_pipe, &gpu.space_hdr.bg_blur_h);
            run_post(&mut enc, "space_bloom_blur_v", &gpu.space_hdr.bloom_a_view, &gpu.bloom_blur_pipe, &gpu.space_hdr.bg_blur_v);
            run_post(&mut enc, "space_anamorphic_h", &gpu.space_hdr.anam_view, &gpu.anamorphic_pipe, &gpu.space_hdr.bg_anam);
            run_post(&mut enc, "space_composite_aces", target, &gpu.composite_aces_pipe, &gpu.space_hdr.bg_composite);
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
            rp.set_bind_group(0, &gpu.hud_font_bg, &[]);
            rp.set_vertex_buffer(0, vb.slice(..));
            rp.draw(0..verts_2d.len() as u32, 0..1);
        }

        queue.submit(std::iter::once(enc.finish()));
    }
}

/// Renders one standalone headless PNG screenshot from any configured `PhaseDArcadeHost`.
fn render_host_screenshot(
    host: &mut PhaseDArcadeHost,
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

/// Renders one standalone headless RX 7900 XTX PNG screenshot of either Phase D 3D arcade mode.
/// Optional env vars `REDEMPTION_SWOOP_SHOT_U` (`0.0..1.0`) and `REDEMPTION_SWOOP_SHOT_DRIFT` (`1`/`-1`)
/// allow capturing exact banked-turn & mid-drift QA angles!
pub fn render_standalone_screenshot(
    req: ArcadeLaunch,
    size: (u32, u32),
    out_path: &std::path::Path,
) -> Result<(), String> {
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
    } else if let Some(ActiveArcade::Starfighter(sf)) = host.active.as_mut() {
        let default_mode = if std::env::var("REDEMPTION_START_COCKPIT").ok().as_deref() == Some("1") {
            "cockpit"
        } else {
            "chase"
        };
        let mode = std::env::var("REDEMPTION_SPACE_SHOT_MODE").unwrap_or_else(|_| default_mode.to_string());
        sf.setup_qa_shot(mode.trim());
    }
    render_host_screenshot(&mut host, size, out_path)
}

/// Renders one standalone headless PNG screenshot of the Pirate Cargo Freighter Boarding Module
/// (`--space-board <mission> --screenshot out.png`). Honors `REDEMPTION_BOARDING_SHOT_MODE`
/// (`umbilical`, `party`, `cockpit`, `confront`, `forcesight`, `skirmish`, `summary`; default `forcesight`).
pub fn render_space_boarding_screenshot(
    mission: StarfighterMission,
    size: (u32, u32),
    out: &std::path::Path,
) -> Result<(), String> {
    let mut host = PhaseDArcadeHost::new();
    host.launch_boarding(mission, true, false);
    if let Some(ActiveArcade::Boarding(b)) = host.active.as_mut() {
        let mode = std::env::var("REDEMPTION_BOARDING_SHOT_MODE").unwrap_or_else(|_| "forcesight".to_string());
        b.state.setup_qa_shot(mode.trim());
        b.state.step(1.0 / 30.0, &HashSet::new());
    }
    render_host_screenshot(&mut host, size, out)
}

/// Renders one standalone headless PNG screenshot of a mission's Post-Sortie Questgiver Ending
/// scene (`--space-quest <mission> --screenshot out.png`). Honors optional `REDEMPTION_QUEST_SHOT_CHOICE`
/// (`1`/`2`/`3`) to preview the chosen epilogue & G0-T0 economic report card.
pub fn render_space_quest_ending_screenshot(
    mission: StarfighterMission,
    size: (u32, u32),
    out: &std::path::Path,
) -> Result<(), String> {
    let mut host = PhaseDArcadeHost::new();
    let sortie = crate::space_quests::sample_sortie_summary(mission);
    host.launch_quest_ending(mission, sortie, None);
    if let Some(ActiveArcade::QuestEnding(q)) = host.active.as_mut() {
        if let Ok(mode_str) = std::env::var("REDEMPTION_QUEST_SHOT_MODE")
            && !mode_str.trim().is_empty()
        {
            q.state.setup_qa_shot(mode_str.trim());
        } else if let Ok(ch_str) = std::env::var("REDEMPTION_QUEST_SHOT_CHOICE")
            && let Ok(ch_idx) = ch_str.trim().parse::<usize>()
            && ch_idx >= 1
        {
            let _ = q.state.select_choice(ch_idx - 1);
        }
        q.state.step(0.05);
    }
    render_host_screenshot(&mut host, size, out)
}

/// Self-contained 48 kHz stereo `tsl-audio` engine for standalone `--space-combat` and
/// `--swoop-race` windows so Mark Griskey battle music, looping sublight engines, afterburners,
/// swiveling laser cannons, missile lock alerts, and explosions play automatically out of the box.
pub(crate) struct StandaloneArcadeAudio {
    mixer: std::sync::Arc<std::sync::Mutex<tsl_audio::mixer::Mixer>>,
    _output: Option<tsl_audio::output::Output>,
    system: tsl_audio::system::SoundSystem,
    minigame_music: Option<tsl_audio::system::SourceId>,
    loops_2d: HashMap<u32, (String, tsl_audio::system::SourceId, u8, f32)>,
    started: std::time::Instant,
    pump: bool,
}

impl StandaloneArcadeAudio {
    pub(crate) fn open() -> Option<Self> {
        let game = find_kotor_dir_for_arcade()?;
        let mut resman = tsl_resman::ResMan::new(&game);
        resman.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).ok()?;
        let _ = resman.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
        let groups = resman
            .read("prioritygroups", tsl_formats::ResType::from_extension("2da")?)
            .ok()
            .flatten()
            .and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok())
            .map(|t| tsl_audio::levels::PriorityGroups::from_2da(&t))
            .unwrap_or_default();
        let ini = std::fs::read_to_string(game.join("swkotor2.ini")).unwrap_or_default();
        let mut sliders = tsl_audio::levels::Sliders::from_ini(&ini);
        if sliders.music <= 0.05 {
            sliders.music = 0.85;
        }
        if sliders.effects <= 0.05 {
            sliders.effects = 0.90;
        }
        let null = std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1");
        let mixer = std::sync::Arc::new(std::sync::Mutex::new(tsl_audio::mixer::Mixer::new(48_000)));
        let output = if null {
            None
        } else {
            match tsl_audio::output::open(mixer.clone()) {
                Ok(out) => Some(out),
                Err(e) => {
                    eprintln!("warning: standalone arcade audio device failed ({e}); continuing silently");
                    None
                }
            }
        };
        let pump = output.is_none();
        let backend = tsl_audio::mixer::MixerBackend::new(
            mixer.clone(),
            resman,
            tsl_audio::files::SoundFiles::new(&game),
        );
        let system = tsl_audio::system::SoundSystem::new(Box::new(backend), groups, sliders);
        crate::sound_calls::enable();
        if !null {
            println!("audio: standalone space/swoop audio active (48 kHz stereo, KOTOR II StreamMusic + sounds.bif)");
        }
        Some(Self {
            mixer,
            _output: output,
            system,
            minigame_music: None,
            loops_2d: HashMap::new(),
            started: std::time::Instant::now(),
            pump,
        })
    }

    pub(crate) fn pump_calls(&mut self, dt: f32) {
        let now_ms = self.started.elapsed().as_millis() as u32;
        self.system.now_ms = now_ms;
        let calls = crate::sound_calls::take();
        for call in calls {
            match call {
                crate::sound_calls::Call::MinigameMusic(Some(name)) => {
                    let id = match self.minigame_music {
                        Some(id) => id,
                        None => {
                            let id = self.system.new_stream();
                            self.system.stream_set_group(id, tsl_audio::levels::group::STREAMS_MUSIC);
                            self.system.stream_set_looping(id, true);
                            self.minigame_music = Some(id);
                            id
                        }
                    };
                    let mut ms = self.system.stream_play(
                        id,
                        tsl_audio::files::Stream::Music,
                        &name,
                        tsl_audio::files::MP3,
                    );
                    if ms == 0 {
                        ms = self.system.stream_play(
                            id,
                            tsl_audio::files::Stream::Music,
                            &name,
                            tsl_audio::files::WAV,
                        );
                    }
                    if std::env::var_os("TSL_AUDIO_DEBUG").is_some_and(|v| v != "0") {
                        println!("audio: standalone music {name} ({ms} ms)");
                    }
                }
                crate::sound_calls::Call::MinigameMusic(None) => {
                    if let Some(id) = self.minigame_music.take() {
                        self.system.stream_stop(id);
                    }
                }
                crate::sound_calls::Call::Loop2d { channel, sound, group, volume, pitch_scale } => {
                    match sound {
                        Some(name) if volume > 0 => {
                            let need_new = match self.loops_2d.get_mut(&channel) {
                                Some((cur, src, cur_vol, cur_pitch)) if cur.eq_ignore_ascii_case(&name) => {
                                    if *cur_vol != volume {
                                        self.system.sample_set_volume(*src, volume);
                                        *cur_vol = volume;
                                    }
                                    if (pitch_scale - *cur_pitch).abs() > 0.015 {
                                        let _ = self.system.sample_set_fixed_variance(*src, pitch_scale);
                                        *cur_pitch = pitch_scale;
                                    }
                                    false
                                }
                                Some((_, old, _, _)) => {
                                    self.system.sample_remove(*old);
                                    true
                                }
                                None => true,
                            };
                            if need_new {
                                let src = self.system.new_sample();
                                self.system.sample_set_resref(src, &name);
                                self.system.sample_set_3d(src, false);
                                self.system.sample_set_group(src, group);
                                self.system.sample_set_looping(src, true);
                                self.system.sample_set_volume(src, volume);
                                let _ = self.system.sample_set_fixed_variance(src, pitch_scale);
                                self.system.sample_play(src, false);
                                self.loops_2d.insert(channel, (name, src, volume, pitch_scale));
                            }
                        }
                        _ => {
                            if let Some((_, src, _, _)) = self.loops_2d.remove(&channel) {
                                self.system.sample_remove(src);
                            }
                        }
                    }
                }
                crate::sound_calls::Call::OneShot2d { sound, group, volume } => {
                    self.system.play_one_shot_with(&tsl_audio::system::OneShot {
                        volume,
                        ..tsl_audio::system::OneShot::new(&sound, group)
                    });
                }
                crate::sound_calls::Call::OneShot { sound, at, group, pitch } => {
                    self.system.play_one_shot(&sound, group, Some(at), pitch);
                }
                crate::sound_calls::Call::Pause { kind, flag } => {
                    self.system.pause_request(kind, flag);
                }
                _ => {}
            }
        }
        self.system.render(now_ms);
        if self.pump {
            let rate = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).rate;
            let mut scratch = vec![0.0f32; 2 * (f64::from(dt.clamp(0.0, 0.1)) * rate as f64) as usize];
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(&mut scratch);
        }
    }

    pub(crate) fn shutdown(&mut self) {
        if let Some(id) = self.minigame_music.take() {
            self.system.stream_stop(id);
        }
        for (_, (_, src, _, _)) in self.loops_2d.drain() {
            self.system.sample_remove(src);
        }
        self._output = None;
    }
}

#[derive(Clone, Copy)]
enum StandaloneEntry {
    Arcade(ArcadeLaunch),
    SpaceBoarding(StarfighterMission),
    SpaceQuestEnding(StarfighterMission),
}

/// Runs a live interactive 60 FPS window for standalone `--swoop-race` or `--starfighter` CLI mode!
pub fn run_standalone_window(req: ArcadeLaunch, size: (u32, u32)) -> Result<(), String> {
    run_standalone_entries(vec![StandaloneEntry::Arcade(req)], size)
}

/// Runs a live interactive 60 FPS window directly inside the Pirate Cargo Freighter Boarding Module
/// (`--space-board [mission]`), transitioning seamlessly into the mission's Questgiver Ending debrief!
pub fn run_space_boarding_standalone(mission: StarfighterMission, size: (u32, u32)) -> Result<(), String> {
    run_standalone_entries(vec![StandaloneEntry::SpaceBoarding(mission)], size)
}

/// Runs a live interactive 60 FPS window directly on any mission's Post-Sortie Questgiver Ending
/// dialogue scene (`--space-quest <mission>`)!
pub fn run_space_quest_ending_standalone(mission: StarfighterMission, size: (u32, u32)) -> Result<(), String> {
    run_standalone_entries(vec![StandaloneEntry::SpaceQuestEnding(mission)], size)
}

/// Runs a seamless back-to-back gauntlet of space combat missions inside ONE persistent GPU/audio
/// window (`--starfighter all`), carrying earned credits and purchased AC8 upgrades cleanly from
/// sortie to sortie while logging each mission automatically!
pub fn run_standalone_space_gauntlet(
    missions: Vec<StarfighterMission>,
    size: (u32, u32),
) -> Result<(), String> {
    let queue: Vec<StandaloneEntry> = missions
        .into_iter()
        .map(|mission| {
            StandaloneEntry::Arcade(ArcadeLaunch::Starfighter {
                mission,
                loadout: tsl_sim::phase_d::SpaceLoadout::default(),
                campaign_segment: None,
            })
        })
        .collect();
    run_standalone_entries(queue, size)
}

fn run_standalone_entries(queue_in: Vec<StandaloneEntry>, size: (u32, u32)) -> Result<(), String> {
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::Instant;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::PhysicalKey;
    use winit::window::{Window, WindowAttributes, WindowId};

    let total_count = queue_in.len().max(1);
    let mut queue = VecDeque::from(queue_in);
    let Some(first_req) = queue.pop_front() else {
        return Ok(());
    };

    struct App {
        req: StandaloneEntry,
        queue: VecDeque<StandaloneEntry>,
        mission_idx: usize,
        total_count: usize,
        carried_loadout: Option<tsl_sim::phase_d::SpaceLoadout>,
        size: (u32, u32),
        window: Option<Arc<Window>>,
        surface: Option<wgpu::Surface<'static>>,
        device: Option<wgpu::Device>,
        queue_gpu: Option<wgpu::Queue>,
        config: Option<wgpu::SurfaceConfiguration>,
        #[cfg(feature = "pad")]
        pad: Option<crate::gamepad::GilrsPad>,
        audio: Option<StandaloneArcadeAudio>,
        host: PhaseDArcadeHost,
        minimized: bool,
        last: Instant,
    }

    impl App {
        fn window_title_for(&self, req: &StandaloneEntry) -> String {
            let name = match req {
                StandaloneEntry::Arcade(ArcadeLaunch::Swoop { track, .. }) => track.display_name().to_string(),
                StandaloneEntry::Arcade(ArcadeLaunch::Starfighter { mission, .. }) => mission.display_name().to_string(),
                StandaloneEntry::SpaceBoarding(mission) => format!("Boarding Module -- {}", mission.display_name()),
                StandaloneEntry::SpaceQuestEnding(mission) => format!("Quest Debrief -- {}", mission.display_name()),
            };
            if self.total_count > 1 {
                format!("Project Redemption — [{}/{}] {}", self.mission_idx, self.total_count, name)
            } else {
                format!("Project Redemption — {name}")
            }
        }

        fn launch_entry(&mut self, entry: StandaloneEntry, carry_camera: bool) {
            match entry {
                StandaloneEntry::Arcade(req) => {
                    self.host.launch(req);
                    self.host.set_starfighter_gauntlet_context(
                        (self.total_count > 1).then_some((self.mission_idx, self.total_count)),
                        carry_camera,
                    );
                }
                StandaloneEntry::SpaceBoarding(mission) => {
                    self.host.launch_boarding(mission, true, true);
                }
                StandaloneEntry::SpaceQuestEnding(mission) => {
                    let sortie = crate::space_quests::sample_sortie_summary(mission);
                    self.host.launch_quest_ending(mission, sortie, None);
                }
            }
        }

        /// Advances to the next queued mission in the same window (carrying over upgraded loadout &
        /// credits!), or shuts down audio and exits the event loop if the gauntlet is finished.
        fn advance_or_exit(&mut self, event_loop: &ActiveEventLoop) {
            if let Some(ArcadeCompletion::Starfighter { final_loadout, .. }) = self.host.take_completion() {
                self.carried_loadout = Some(final_loadout);
            }
            if let Some(mut next_req) = self.queue.pop_front() {
                self.mission_idx += 1;
                if let (
                    StandaloneEntry::Arcade(ArcadeLaunch::Starfighter { loadout, .. }),
                    Some(carried),
                ) = (&mut next_req, self.carried_loadout)
                {
                    *loadout = carried;
                }
                self.req = next_req;
                let title = self.window_title_for(&self.req);
                if let Some(w) = &self.window {
                    w.set_title(&title);
                }
                println!("phase_d_arcade: advancing gauntlet -> {title}");
                self.launch_entry(self.req, true);
                if let Some(a) = self.audio.as_mut() {
                    a.pump_calls(1.0 / 60.0);
                }
                self.last = Instant::now();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            } else {
                if let Some(a) = self.audio.as_mut() {
                    a.pump_calls(1.0 / 60.0);
                    a.shutdown();
                }
                event_loop.exit();
            }
        }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let title = self.window_title_for(&self.req);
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
            self.queue_gpu = Some(q);
            self.config = Some(cfg);
            if self.audio.is_none() {
                self.audio = StandaloneArcadeAudio::open();
            }
            self.launch_entry(self.req, false);
            if let Some(a) = self.audio.as_mut() {
                a.pump_calls(1.0 / 60.0);
            }
            self.last = Instant::now();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }

        fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CloseRequested => {
                    if let Some(a) = self.audio.as_mut() {
                        a.shutdown();
                    }
                    event_loop.exit();
                }
                WindowEvent::Focused(false) => {
                    self.host.on_focus_lost();
                }
                WindowEvent::Resized(ns) => {
                    self.minimized = ns.width == 0 || ns.height == 0;
                    if let (Some(dev), Some(surf), Some(cfg)) = (&self.device, &self.surface, &mut self.config)
                        && !self.minimized
                    {
                        cfg.width = ns.width;
                        cfg.height = ns.height;
                        surf.configure(dev, cfg);
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        let pressed = event.state == ElementState::Pressed;
                        if !(pressed && event.repeat) {
                            self.host.on_key(code, pressed);
                        }
                        if !self.host.is_active() {
                            self.advance_or_exit(event_loop);
                        }
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    self.host.on_mouse_button_kind(button, state == ElementState::Pressed);
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if let Some(cfg) = &self.config {
                        self.host.on_cursor_moved(
                            position.x as f32,
                            position.y as f32,
                            (cfg.width, cfg.height),
                        );
                    }
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let dt = (now - self.last).as_secs_f32().min(0.05);
                    self.last = now;
                    #[cfg(feature = "pad")]
                    {
                        use crate::gamepad::Pad;
                        if let Some(pad) = self.pad.as_mut()
                            && let Some(frame) = pad.poll()
                        {
                            let _ = self.host.on_pad(&frame);
                            if !self.host.is_active() {
                                self.advance_or_exit(event_loop);
                                return;
                            }
                        }
                    }
                    self.host.step(dt);
                    if let Some(a) = self.audio.as_mut() {
                        a.pump_calls(dt);
                    }
                    if !self.host.is_active() {
                        self.advance_or_exit(event_loop);
                        return;
                    }
                    #[cfg(feature = "pad")]
                    {
                        use crate::gamepad::Pad;
                        if let Some(pad) = self.pad.as_mut()
                            && let Some((left, right, ms)) = self.host.take_rumble()
                        {
                            pad.rumble(left, right, ms);
                        }
                    }
                    if !self.minimized
                        && let (Some(surf), Some(dev), Some(q), Some(cfg)) =
                            (&self.surface, &self.device, &self.queue_gpu, &self.config)
                    {
                        match surf.get_current_texture() {
                            Ok(frame) => {
                                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                                self.host.draw(dev, q, &view, cfg.format, (cfg.width, cfg.height));
                                frame.present();
                            }
                            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                                surf.configure(dev, cfg);
                            }
                            Err(_) => {}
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
    #[cfg(feature = "pad")]
    let pad = crate::gamepad::GilrsPad::new();
    let mut app = App {
        req: first_req,
        queue,
        mission_idx: 1,
        total_count,
        carried_loadout: None,
        size,
        window: None,
        surface: None,
        device: None,
        queue_gpu: None,
        config: None,
        #[cfg(feature = "pad")]
        pad,
        audio: None,
        host: PhaseDArcadeHost::new(),
        minimized: false,
        last: Instant::now(),
    };
    let res = event_loop.run_app(&mut app).map_err(|e| e.to_string());
    if let Some(a) = app.audio.as_mut() {
        a.shutdown();
    }
    res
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
        for _ in 0..30 { sf.step(1.0 / 30.0, &keys, true, false); }
        assert!(!sf.bolts.is_empty());
        assert!(!sf.missiles.is_empty());
        let (_, inst, v3, va, v2, _) = sf.build_scene(16.0 / 9.0);
        let total_3d = v3.len() + va.len() + inst.len() * 120;
        assert!(inst.len() >= 10, "expected rich GPU-instanced 3D space scene models, got {}", inst.len());
        assert!(total_3d > 1000, "expected rich 3D space scene geometry, got {total_3d}");
        assert!(v2.len() > 100);
    }

    #[test]
    fn ace_combat_8_gamepad_bindings_and_flight_assist_toggle() {
        use crate::gamepad::{PadFrame, button as b};
        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Starfighter {
            mission: StarfighterMission::OnderonBlockade,
            loadout: tsl_sim::phase_d::SpaceLoadout::default(),
            campaign_segment: None,
        });
        // 1. Exact user controller bindings:
        //    A = Blasters, B = Special Weapon / Guided Missile, X = Switch Weapon!
        let mut pad = PadFrame::default();
        pad.buttons = (1 << b::A) | (1 << b::B) | (1 << b::X);
        host.on_pad(&pad);
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(!sf.bolts.is_empty(), "Gamepad A must fire swiveling blasters");
            assert!(!sf.missiles.is_empty(), "Gamepad B must launch special weapon / guided ordnance");
            assert_eq!(sf.active_ordnance, crate::space_combat::OrdnanceKind::ProtonTorpedo, "Gamepad X must switch weapon");
        } else {
            panic!("expected Starfighter active");
        }

        // 2. Analog flight: LS X = Roll, LS Y = Pitch, RT = Yaw Right, LT = Yaw Left, RB + LB = SHARP HIGH-G TURN!
        let sharp_turn = PadFrame {
            left: (0.85, -0.90), // Roll Right + Pull Back Pitch Up
            triggers: (0.0, 0.95), // RT = Yaw Right
            buttons: (1 << b::RIGHT_SHOULDER) | (1 << b::LEFT_SHOULDER), // RB (Throttle) + LB (Brake) = SHARP TURN!
            ..Default::default()
        };
        for _ in 0..12 {
            host.on_pad(&sharp_turn);
            host.step(1.0 / 30.0);
        }
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(sf.high_g_active, "RB+LB while turning must trigger SHARP HIGH-G TURN");
            assert!(sf.forward().y > 0.15, "Pulling Left Stick Y back must pitch nose UP");
            assert!(sf.ang_vel.y < -0.2, "RT must yaw nose RIGHT (-Y angular velocity)");
            assert!(sf.ang_vel.z < -0.5, "Pushing Left Stick X right must roll RIGHT (-Z angular velocity)");
        }

        // 3. Y tap switches target; Y hold >= 0.28s activates Target-Tracking Camera!
        let target_before = if let Some(ActiveArcade::Starfighter(sf)) = &host.active { sf.locked_target } else { None };
        let y_down = PadFrame { buttons: 1 << b::Y, ..Default::default() };
        host.on_pad(&y_down);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_ne!(sf.locked_target, target_before, "Tapping Y must switch target");
            assert!(!sf.track_cam_held, "Short tap Y must not stick target-tracking camera");
        }
        host.on_pad(&y_down);
        for _ in 0..12 {
            host.step(1.0 / 30.0);
        }
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(sf.track_cam_held, "Holding Gamepad Y >= 0.28s must activate Target-Tracking Camera");
        }
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);

        // 4. D-Pad Up toggles Flight Assist OFF without deploying flares!
        let up_pad = PadFrame { hat: Some(0), ..Default::default() };
        host.on_pad(&up_pad);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(!sf.flight_assist, "D-Pad Up must toggle Flight Assist OFF");
            assert_eq!(sf.loadout.flares, tsl_sim::phase_d::MAX_COUNTERMEASURE_FLARES);
        }

        // 5. Simultaneous L3 + R3 deploys Flares WITHOUT toggling Flight Assist or Camera!
        let both = PadFrame { buttons: (1 << b::LEFT_STICK) | (1 << b::RIGHT_STICK), ..Default::default() };
        host.on_pad(&both);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(!sf.flight_assist, "L3+R3 flares must not accidentally toggle Flight Assist");
            assert_eq!(sf.loadout.flares, tsl_sim::phase_d::MAX_COUNTERMEASURE_FLARES - 1);
        }

        // 6. Select / View (`BACK` button on Razer Wolverine / Xbox) cycles 3-level Radar Zoom (Middle -> FullMap -> Nearby -> Middle)!
        let sel = PadFrame { buttons: 1 << b::BACK, ..Default::default() };
        host.on_pad(&sel);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(sf.radar_zoom, crate::space_combat::RadarZoom::FullMap, "Select must cycle Middle -> FullMap");
        }
        host.on_pad(&sel);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(sf.radar_zoom, crate::space_combat::RadarZoom::Nearby, "Select must cycle FullMap -> Nearby");
        }
        host.on_pad(&sel);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(sf.radar_zoom, crate::space_combat::RadarZoom::Middle, "Select must wrap Nearby -> Middle");
        }

        // 7. Pressing START pauses flight (NEVER exits/crashes!), and pressing START again resumes!
        let start_btn = PadFrame { buttons: 1 << b::START, ..Default::default() };
        host.on_pad(&start_btn);
        host.step(1.0 / 30.0);
        assert!(host.is_active(), "Pressing START must NOT exit or crash the game!");
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(sf.paused, "Pressing START must open the Pause Menu");
        }
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        host.on_pad(&start_btn);
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(!sf.paused, "Pressing START while paused must resume flight");
        }

        // 8. Force Pilot Powers on Controller: L3 alone (or D-Pad Left) = Slow-Mo Precognition,
        //    D-Pad Down = Force Barrier Shield Surge, D-Pad Right = Force Repulse Shockwave!
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        let l3_only = PadFrame { buttons: 1 << b::LEFT_STICK, ..Default::default() };
        host.on_pad(&l3_only);
        host.step(1.0 / 30.0);
        host.on_pad(&PadFrame::default());
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(sf.reflex_timer > 4.0, "Tapping L3 alone must trigger Force Slow-Mo Reflex!");
            assert!(sf.force < 70.0, "Force Reflex must consume 35 Force energy");
        }
        let dpad_dn = PadFrame { hat: Some(180), ..Default::default() };
        host.on_pad(&dpad_dn);
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert!(sf.shield_boost_timer > 3.0, "D-Pad Down must trigger Force Barrier Shield Surge!");
        }
    }

    #[test]
    fn swoop_host_launches_and_early_esc_forfeit_never_sets_record() {
        let mut host = PhaseDArcadeHost::new();
        assert!(!host.is_active());
        host.launch(ArcadeLaunch::Swoop {
            track: SwoopTrack::TelosOrbital,
            league: SwoopLeague::Standard,
            build: SwoopBuild::default(),
            best_cs: 0,
            master_unlocked: false,
            apex_unlocked: false,
        });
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
        let mut live = SwoopRaceState::new_live(
            SwoopTrack::TelosOrbital,
            SwoopLeague::Standard,
            SwoopBuild::default(),
            None,
            false,
            false,
        );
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

    #[test]
    fn swoop_bike_faces_forward_and_master_apex_gear6_moving_gates_work() {
        // 1. Verify KOTOR +Y (front prongs/windshield) maps strictly to -Z (forward) with det == +1!
        let ex = kotor_to_bike_local(Vec3::X);
        let ey = kotor_to_bike_local(Vec3::Y);
        let ez = kotor_to_bike_local(Vec3::Z);
        assert_eq!(ey, Vec3::NEG_Z, "KOTOR +Y forward nose must map to bike -Z forward");
        assert_eq!(ex, Vec3::X, "KOTOR +X right must stay +X right");
        assert_eq!(ez, Vec3::Y, "KOTOR +Z up must map to bike +Y up");
        assert!(ex.cross(ey).dot(ez) > 0.99, "kotor_to_bike_local must be strictly right-handed (det=+1)");

        // 2. Verify Master Class & Apex Overdrive unlock Gear 6 + animated sweeping plasma gates!
        let build = SwoopBuild { chassis: 2, engine: 3, thruster: 3, gyro: 3, vanes: 3, paint: 4 };
        let mut apex = SwoopRaceState::new_league(SwoopTrack::TelosOrbital, SwoopLeague::Apex, build);
        assert_eq!(apex.league.max_gear(), 6);
        let sweeper_idx = apex.obstacles.iter().position(|o| o.move_amp > 1.0).expect("Apex must include moving sweepers");
        assert!(apex.obstacles.iter().any(|o| o.is_hurdle), "Apex must include full-width jump hurdles");
        let lane0 = apex.obstacles[sweeper_idx].lane;
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        for i in 0..240 {
            if apex.player_heat() < 85.0 {
                keys.insert(KeyCode::KeyF);
            } else {
                keys.remove(&KeyCode::KeyF);
            }
            let pu = apex.racers[0].u;
            let hazard_ahead = apex
                .obstacles
                .iter()
                .any(|o| !o.is_ramp && !o.triggered && o.u >= pu && (o.u - pu) < 0.015);
            if hazard_ahead {
                keys.insert(KeyCode::Space);
            } else {
                keys.remove(&KeyCode::Space);
            }
            if apex.player_gear() < 6 && apex.racers[0].rpm >= 0.80 && i % 3 == 0 {
                keys.insert(KeyCode::KeyE);
            } else {
                keys.remove(&KeyCode::KeyE);
            }
            apex.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(apex.player_gear(), 6, "Apex Overdrive must shift all the way into Gear 6!");
        assert!(apex.top_speed_kmh > 750.0, "Apex Gear 6 + Boost must exceed 750 km/h (got {:.1})", apex.top_speed_kmh);
        assert!((apex.obstacles[sweeper_idx].lane - lane0).abs() > 0.5, "Moving plasma sweeper must sweep across lanes!");
    }

    #[test]
    fn swoop_fixes_hyper_drift_reset_boost_pad_once_spline_finiteness_and_rematch_queue() {
        // 1. Track spline stays finite across exact jump/ramp boundary u=0.74 and u=0.77.
        for track in [
            SwoopTrack::TelosOrbital,
            SwoopTrack::DantooineTriOval,
            SwoopTrack::OnderonColiseum,
            SwoopTrack::NarShaddaaGrandPrix,
        ] {
            for &u in &[0.0f32, 0.25, 0.50, 0.74, 0.77, 0.999] {
                let (p, fwd, right, up, bank, curv) = eval_circuit_frame(track, u);
                assert!(
                    p.is_finite() && fwd.is_finite() && right.is_finite() && up.is_finite() && bank.is_finite() && curv.is_finite(),
                    "{track:?} u={u} non-finite"
                );
            }
        }

        // 2. Releasing Hyper-Drift resets drift_charge & drift_tier so Shift cannot be tapped infinitely.
        let mut dr = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        dr.racers[0].u = 0.50;
        dr.racers[0].speed_mps = 100.0;
        let mut dkeys = HashSet::new();
        dkeys.insert(KeyCode::KeyW);
        dkeys.insert(KeyCode::KeyD);
        dkeys.insert(KeyCode::ShiftLeft);
        for _ in 0..45 {
            dr.step(1.0 / 30.0, &dkeys, false, false);
        }
        assert_eq!(dr.racers[0].drift_tier, 3);
        dkeys.remove(&KeyCode::ShiftLeft);
        dr.step(1.0 / 30.0, &dkeys, false, false);
        assert_eq!(dr.racers[0].drift_tier, 0, "drift_tier must clear on surge release");
        assert_eq!(dr.racers[0].drift_charge, 0.0, "drift_charge must clear on surge release");

        // 3. Boost pads trigger at most once per pad and never slow down a faster bike.
        let mut br = SwoopRaceState::new(SwoopTrack::TelosOrbital, SwoopBuild::default());
        br.obstacles.clear();
        let (pad_u, pad_lane, _) = br.boost_pads[0];
        br.racers[0].u = (pad_u - 0.001).max(0.0);
        br.racers[0].lane = pad_lane;
        br.racers[0].speed_mps = 110.0;
        let mut wkeys = HashSet::new();
        wkeys.insert(KeyCode::KeyW);
        for _ in 0..8 {
            br.step(1.0 / 60.0, &wkeys, false, false);
        }
        assert!(br.boost_pads[0].2, "crossing pad must set triggered flag");
        // Staying near the already-triggered pad cannot re-trigger its pad_boost_timer.
        br.racers[0].pad_boost_timer = 0.0;
        br.racers[0].u = pad_u;
        br.step(1.0 / 60.0, &wkeys, false, false);
        assert_eq!(br.racers[0].pad_boost_timer, 0.0, "already-triggered boost pad must not fire again");

        // 4. PhaseDArcadeHost: Pause (`KeyP`) freezes elapsed time, and Rematch (`KeyR`) queues prior finished run.
        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Swoop {
            track: SwoopTrack::TelosOrbital,
            league: SwoopLeague::Standard,
            build: SwoopBuild::default(),
            best_cs: 0,
            master_unlocked: false,
            apex_unlocked: false,
        });
        assert!(host.on_key(KeyCode::KeyP, true));
        if let Some(ActiveArcade::Swoop(r)) = &mut host.active {
            r.countdown_s = 0.0;
            assert!(r.paused);
            let t0 = r.elapsed;
            host.step(0.25);
            if let Some(ActiveArcade::Swoop(r2)) = &host.active {
                assert_eq!(r2.elapsed, t0, "paused Swoop race must not advance elapsed time");
            }
        }
        assert!(host.on_key(KeyCode::KeyP, true));
        if let Some(ActiveArcade::Swoop(r)) = &mut host.active {
            r.finished = true;
            r.finish_place = 1;
            r.elapsed = 34.5;
            r.best_lap_s = 34.5;
        }
        assert!(host.on_key(KeyCode::KeyR, true));
        assert!(host.is_active(), "rematch must keep Swoop active");
        let queued = host.take_completion().expect("rematch must preserve completed run outcome");
        match queued {
            ArcadeCompletion::Swoop { place, best_lap_s, .. } => {
                assert_eq!(place, 1);
                assert!((best_lap_s - 34.5).abs() < 0.01);
            }
            other => panic!("expected Swoop completion, got {other:?}"),
        }

        // 5. Starfighter Debrief [1] purchase charges exactly ONCE (no double-charge from key + step).
        host.launch(ArcadeLaunch::Starfighter {
            mission: StarfighterMission::OnderonBlockade,
            loadout: tsl_sim::phase_d::SpaceLoadout { credits: 5000, concussion: 4, ..Default::default() },
            campaign_segment: None,
        });
        if let Some(ActiveArcade::Starfighter(sf)) = &mut host.active {
            sf.phase = crate::space_combat::CombatPhase::Debrief;
            sf.won = true;
            sf.finished = true;
        }
        assert!(host.on_key(KeyCode::Digit1, true));
        let spent_after_key = match &host.active {
            Some(ActiveArcade::Starfighter(sf)) => sf.restock_spent,
            _ => panic!("expected Starfighter"),
        };
        assert!(spent_after_key > 0, "Debrief [1] must perform one purchase");
        host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(sf.restock_spent, spent_after_key, "Debrief [1] must NOT double-charge during step()");
        }

        // 6. Gauntlet Debrief Controller `A` -> FadeOut -> completion + next mission carries Cockpit camera & upgrades!
        if let Some(ActiveArcade::Starfighter(sf)) = &mut host.active {
            sf.camera_mode = crate::space_combat::SpaceCameraMode::Cockpit;
        }
        let pad_idle = crate::gamepad::PadFrame {
            buttons: 0,
            left: (0.0, 0.0),
            right: (0.0, 0.0),
            triggers: (0.0, 0.0),
            hat: None,
        };
        let pad_a = crate::gamepad::PadFrame {
            buttons: 1u32 << crate::gamepad::button::A,
            ..pad_idle
        };
        // First idle poll arms `pad_debrief_ready`, then fresh `A` press triggers smooth FadeOut!
        assert!(host.on_pad(&pad_idle));
        assert!(host.on_pad(&pad_a));
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(
                sf.phase,
                crate::space_combat::CombatPhase::FadeOut,
                "Pressing Controller A in Debrief must initiate exit FadeOut"
            );
        }
        for _ in 0..40 {
            if !matches!(host.active, Some(ActiveArcade::Starfighter(_))) {
                break;
            }
            host.step(1.0 / 30.0);
        }
        assert!(
            matches!(host.active, Some(ActiveArcade::QuestEnding(_))),
            "Winning OnderonBlockade FadeOut must hand off smoothly into its Questgiver Ending scene"
        );
        // Multi-beat KOTOR II Questgiver Ending: pick option 1 -> Reaction -> Closing -> Exit!
        assert!(host.on_key(KeyCode::Digit1, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(!host.is_active(), "Completing Questgiver Ending must exit cleanly so gauntlet advances to next mission");
        let done = host.take_completion().expect("completed gauntlet mission must emit ArcadeCompletion");
        let carried = match done {
            ArcadeCompletion::Starfighter { final_loadout, .. } => final_loadout,
            other => panic!("expected Starfighter completion, got {other:?}"),
        };
        host.launch(ArcadeLaunch::Starfighter {
            mission: StarfighterMission::RepublicConvoyEscort,
            loadout: carried,
            campaign_segment: None,
        });
        host.set_starfighter_gauntlet_context(Some((2, 9)), true);
        if let Some(ActiveArcade::Starfighter(sf)) = &host.active {
            assert_eq!(
                sf.camera_mode,
                crate::space_combat::SpaceCameraMode::Cockpit,
                "Next gauntlet mission must preserve player's Cockpit camera choice"
            );
            assert_eq!(sf.gauntlet_progress, Some((2, 9)));
        }
    }

    #[test]
    fn post_sortie_handoff_chains_telos_umbilical_to_boarding_and_questgiver_ending() {
        crate::space_quests::set_arcade_rpg_context(true, true);
        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Starfighter {
            mission: StarfighterMission::TelosExchangeAmbush,
            loadout: tsl_sim::phase_d::SpaceLoadout::default(),
            campaign_segment: None,
        });
        // Dock Flexible Boarding Umbilical on Iron Ledger and conclude FadeOut!
        if let Some(ActiveArcade::Starfighter(sf)) = &mut host.active {
            assert!(sf.umbilical_installed());
            sf.won = true;
            sf.finished = true;
            sf.ambush_resolution = tsl_sim::telos_ambush::AmbushResolution::UndividedBoard;
            sf.mission_obj.umbilical_docked = true;
            sf.phase = crate::space_combat::CombatPhase::Debrief;
            sf.begin_exit_fade();
        }
        for _ in 0..40 {
            if !matches!(host.active, Some(ActiveArcade::Starfighter(_))) {
                break;
            }
            host.step(1.0 / 30.0);
        }
        // Step 1: Must transition directly into playable Pirate Cargo Freighter BoardingState!
        assert!(
            matches!(host.active, Some(ActiveArcade::Boarding(_))),
            "Telos umbilical dock must transition directly into ActiveArcade::Boarding"
        );
        if let Some(ActiveArcade::Boarding(b)) = &mut host.active {
            assert_eq!(b.state.frigate_name, "IRON LEDGER");
            assert!(b.state.has_force_sight);
            // Complete boarding via Force Sight Lawgiver verdict!
            b.state.handle_key_pressed(KeyCode::Enter); // Intro -> PartySelect
            assert!(b.state.confirm_party()); // PartySelect -> CockpitWalk
            b.state.breach_cargo_bay_door(); // CockpitWalk -> CargoBayConfrontation
            b.state.choose_dialogue_reply(0); // -> ForceSightLineup
            b.state.apply_lawgiver_preset();
            let _ = b.state.commit_lineup_judgment();
        }
        // Pressing Enter on Boarding ResolutionSummary must chain directly into Lt. Grenn's Questgiver Ending!
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(
            matches!(host.active, Some(ActiveArcade::QuestEnding(_))),
            "Finishing boarding must transition directly into ActiveArcade::QuestEnding"
        );
        if let Some(ActiveArcade::QuestEnding(q)) = &host.active {
            assert_eq!(q.state.mission, StarfighterMission::TelosExchangeAmbush);
            assert!(q.boarding.is_some(), "Questgiver Ending must receive BoardingResult");
        }
        // Multi-beat Questgiver Ending: choice 1 -> ReactionAndCompanion -> ClosingRewards -> conclude!
        assert!(host.on_key(KeyCode::Digit1, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(!host.is_active());
        let done = host.take_completion().expect("Must emit ArcadeCompletion::Starfighter after full chain");
        assert!(matches!(
            done,
            ArcadeCompletion::Starfighter {
                mission: StarfighterMission::TelosExchangeAmbush,
                won: true,
                ..
            }
        ));
    }

    #[test]
    fn defeat_or_abort_exits_via_debrief_only_and_standalone_boarding_and_quest_sessions_run() {
        // 1. Defeat (won=false) skips Boarding & QuestEnding and exits cleanly!
        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Starfighter {
            mission: StarfighterMission::PeragusDebris,
            loadout: tsl_sim::phase_d::SpaceLoadout::default(),
            campaign_segment: None,
        });
        if let Some(ActiveArcade::Starfighter(sf)) = &mut host.active {
            sf.won = false;
            sf.finished = true;
            sf.phase = crate::space_combat::CombatPhase::Debrief;
            sf.begin_exit_fade();
        }
        for _ in 0..40 {
            if !host.is_active() {
                break;
            }
            host.step(1.0 / 30.0);
        }
        assert!(!host.is_active(), "Defeat/abort must exit immediately via DebriefOnly");
        assert!(matches!(
            host.take_completion(),
            Some(ArcadeCompletion::Starfighter { won: false, .. })
        ));

        // 2. Standalone Questgiver Ending session works interactively (3D debrief area + sculpted characters + multi-beat!)
        let sortie = crate::space_quests::sample_sortie_summary(StarfighterMission::UnknownRegionsVanguard);
        host.launch_quest_ending(StarfighterMission::UnknownRegionsVanguard, sortie, None);
        assert!(matches!(host.active, Some(ActiveArcade::QuestEnding(_))));
        if let Some(ActiveArcade::QuestEnding(q)) = &host.active {
            let (u, tb, _, _, v2) = q.state.build_scene(16.0 / 9.0, (1280, 720));
            assert!(u.bike_light_col[3] > 2.5, "QuestEnding must activate interior room PBR mode");
            assert!(!tb.is_empty(), "QuestEnding must emit Cycles PBR debrief area & character GLB batches");
            assert!(!v2.is_empty(), "QuestEnding must emit KOTOR II letterbox dialogue UI");
        }
        host.step(0.05);
        assert!(host.on_key(KeyCode::Digit2, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(!host.is_active());

        // 3. Standalone Boarding session (non-chaining) steps & finishes cleanly
        host.launch_boarding(StarfighterMission::NarShaddaaConvoy, true, false);
        assert!(matches!(host.active, Some(ActiveArcade::Boarding(_))));
        if let Some(ActiveArcade::Boarding(b)) = &mut host.active {
            assert_eq!(b.state.frigate_name, "LEDGER-1");
            b.state.setup_qa_shot("summary");
        }
        assert!(host.on_key(KeyCode::Enter, true));
        assert!(!host.is_active());
    }

    #[test]
    fn citadel_host_gates_start_and_esc_abort_and_docks_via_gamepad_a() {
        use crate::gamepad::{PadFrame, button as b};
        use tsl_sim::citadel_orbital::{
            CANON_MODULES_MASK, CitadelMissionKind, CitadelModuleId, CitadelOrbitalState,
            OrbitalVehicleId,
        };

        let owned = CitadelOrbitalState {
            discovered_mask: CANON_MODULES_MASK | CitadelModuleId::OuterTrade074.bit(),
            active_vehicle: OrbitalVehicleId::CorellianCx9,
            owned_vehicles_mask: OrbitalVehicleId::CorellianCx9.owned_bit().unwrap(),
            tsf_hangar_unlocked: true,
            ..CitadelOrbitalState::default()
        };

        // 1. Gamepad START & keyboard Escape require two-press confirmation during active flight!
        let mut host = PhaseDArcadeHost::new();
        host.launch_citadel(
            CitadelMissionKind::TsfInterdictionPatrol,
            CitadelOrbitalState {
                tsf_hangar_unlocked: true,
                ..CitadelOrbitalState::default()
            },
            Some(CitadelModuleId::Entertainment081),
        );
        // 1st START press arms confirmation without exiting!
        let start_frame = PadFrame {
            buttons: 1u32 << b::START,
            ..PadFrame::default()
        };
        assert!(host.on_pad(&start_frame));
        assert!(host.is_active(), "1st START press must arm confirmation, never insta-abort");
        assert!(host.on_pad(&PadFrame::default())); // release START
        host.step(1.0 / 30.0);
        // 2nd START press within 2.5 s confirms abort and exits with `succeeded == false`!
        assert!(host.on_pad(&start_frame));
        assert!(!host.is_active(), "2nd START press within 2.5 s must confirm abort");
        let aborted = host.take_completion().expect("Aborted patrol must emit ArcadeCompletion::Citadel");
        match aborted {
            ArcadeCompletion::Citadel(res) => {
                assert!(!res.succeeded, "Aborted patrol must never report succeeded");
                assert_eq!(res.docked_module, None);
                assert_eq!(res.runners_disabled, 0);
                assert_eq!(res.runners_destroyed, 0);
            }
            other => panic!("expected Citadel completion, got {other:?}"),
        }

        // 2. Keyboard Escape requires two presses too!
        let mut kb_host = PhaseDArcadeHost::new();
        kb_host.launch_citadel(
            CitadelMissionKind::FreeRoamDiscovery,
            owned,
            Some(CitadelModuleId::Entertainment081),
        );
        assert!(kb_host.on_key(KeyCode::Escape, true));
        assert!(kb_host.is_active(), "1st Escape must arm abort confirmation");
        assert!(kb_host.on_key(KeyCode::Escape, false));
        assert!(kb_host.on_key(KeyCode::Escape, true));
        assert!(!kb_host.is_active(), "2nd Escape within 2.5 s must confirm abort");

        // 3. Gamepad [A] inside docking corridor docks cleanly without firing blasters, and [A] disembarks!
        let mut dock_host = PhaseDArcadeHost::new();
        dock_host.launch_citadel(
            CitadelMissionKind::FreeRoamDiscovery,
            owned,
            Some(CitadelModuleId::Entertainment081),
        );
        if let Some(ActiveArcade::Citadel(c)) = &mut dock_host.active {
            let gate = CitadelModuleId::Docking126.spec().docking.entry_gate_pos();
            c.player_pos = glam::Vec3::from_array(gate);
            c.player_vel = glam::Vec3::ZERO;
            c.speed_mps = 8.0;
        }
        // First step detects Docking126 corridor candidate.
        dock_host.step(1.0 / 30.0);
        // D-Pad Right toggles hover assist via gamepad!
        assert!(dock_host.on_pad(&PadFrame {
            hat: Some(90),
            ..PadFrame::default()
        }));
        assert!(dock_host.on_pad(&PadFrame::default()));
        dock_host.step(1.0 / 30.0);
        if let Some(ActiveArcade::Citadel(c)) = &dock_host.active {
            assert!(c.hover_dock_assist, "D-Pad Right must toggle Hover-Dock Assist");
            assert_eq!(c.docking_candidate, Some(CitadelModuleId::Docking126));
        }

        // Press gamepad [A] in corridor -> clamps docked with zero stray blaster bolts!
        let a_frame = PadFrame {
            buttons: 1u32 << b::A,
            ..PadFrame::default()
        };
        assert!(dock_host.on_pad(&a_frame));
        dock_host.step(1.0 / 30.0);
        assert!(dock_host.on_pad(&PadFrame::default())); // release A
        if let Some(ActiveArcade::Citadel(c)) = &dock_host.active {
            assert_eq!(c.phase, crate::citadel_flight::CitadelFlightPhase::Docked);
            assert_eq!(c.docked_destination, Some(CitadelModuleId::Docking126));
            assert!(c.bolts.is_empty(), "Gamepad [A] dock must suppress primary blaster fire in corridor");
        } else {
            panic!("expected ActiveArcade::Citadel still open on Docked overlay");
        }

        // Pressing gamepad [A] on the Docked overlay disembarks cleanly!
        assert!(dock_host.on_pad(&a_frame));
        assert!(!dock_host.is_active());
        match dock_host.take_completion() {
            Some(ArcadeCompletion::Citadel(res)) => {
                assert!(res.succeeded);
                assert_eq!(res.docked_module, Some(CitadelModuleId::Docking126));
            }
            other => panic!("expected successful Docking126 Citadel completion, got {other:?}"),
        }
    }

    #[test]
    fn swoop_living_leaderboard_bounty_upset_banner_reclaim_and_rematch_sync() {
        let track = SwoopTrack::NarShaddaaGrandPrix;
        let snapshot = SwoopLeaderboardSnapshot {
            track,
            player_name: "Exile".to_string(),
            player_runs_s: vec![33.80, 34.45, 35.10, 36.20],
            comeback_tier: 2,
            rival_reclaim_active: true,
            rival_reclaim_name: "Nodobo",
            rival_reclaim_time_s: Some(33.25),
            reclaim_bounty_credits: 1750,
            upset_headline: Some(
                "[TRACK RECORD BROKEN] Nodobo reclaimed #1 on Nar Shaddaa Grand Prix -- beat 0:33.25 for 1,750 cr!"
                    .to_string(),
            ),
        };
        tsl_sim::phase_d::set_pending_swoop_board(snapshot);

        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Swoop {
            track,
            league: SwoopLeague::Standard,
            build: SwoopBuild { chassis: 2, engine: 3, thruster: 3, gyro: 3, vanes: 3, paint: 1 },
            best_cs: 3380,
            master_unlocked: true,
            apex_unlocked: false,
        });

        let Some(ActiveArcade::Swoop(race)) = host.active.as_mut() else {
            panic!("expected ActiveArcade::Swoop");
        };
        assert_eq!(race.target_record_s(), 33.25);
        assert_eq!(race.racers[2].name, "Nodobo", "active comeback rival must pace #1 on track");
        assert_eq!(race.racers[1].name, "Redros", "wingman rival must remain distinct canon pro");

        // 1. Countdown state shows HoloNet Upset Banner, Top-Right Rival Bounty card, and 7 sorted rows.
        let s_grid = race.living_hud_summary();
        assert!(s_grid.bounty_active_live);
        assert!(s_grid.show_upset_banner);
        let banner = s_grid.upset_banner_text.as_deref().expect("upset banner text");
        assert!(banner.is_ascii());
        assert!(banner.contains("NODOBO"));
        assert!(banner.contains("1,750 CR"));
        assert_eq!(s_grid.top_right_title, "RIVAL BOUNTY T2/3");
        assert_eq!(s_grid.top_right_badge, "1,750 CR");
        assert_eq!(s_grid.rows.len(), 7, "3 canon pros + 4 player runs = 7 living board rows");
        assert_eq!(s_grid.rows[0].name, "Nodobo");
        assert!(s_grid.rows[0].is_comeback_rival);
        let (_, _, _, _, hud_grid, _) = race.build_scene(16.0 / 9.0);
        assert!(hud_grid.len() > 200);
        assert!(hud_grid.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));

        // 2. After countdown + >5.5s of racing, opening HoloNet banner fades cleanly while Top-Right Bounty card stays live.
        race.skip_countdown();
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        for _ in 0..180 {
            race.step(1.0 / 30.0, &keys, false, false);
        }
        let s_mid = race.living_hud_summary();
        assert!(s_mid.bounty_active_live);
        assert!(!s_mid.show_upset_banner, "upset banner must fade cleanly after opening 5.5 s");

        // 3. Cross finish line faster than 33.25 s -> reclaims #1, awards 1,750 cr locally, updates Top-4!
        race.elapsed = 32.90;
        race.racers[0].u = 0.9995;
        race.racers[0].speed_mps = 140.0;
        race.step(1.0 / 30.0, &keys, false, false);
        assert!(race.finished);
        assert_eq!(race.finish_place, 1);
        let outcome = race.last_run_outcome.expect("finish must record SwoopRunOutcome");
        assert!(outcome.reclaimed_comeback_bounty);
        assert_eq!(outcome.reclaim_credits_awarded, 1750);
        assert!(outcome.new_personal_best);
        assert!(outcome.entered_top4);

        let s_fin = race.living_hud_summary();
        assert!(s_fin.reclaimed_bounty);
        assert!(!s_fin.bounty_active_live, "claimed bounty must clear immediately");
        assert!(s_fin.finish_header.is_ascii());
        assert!(s_fin.finish_header.contains("RECLAIMED"));
        assert!(s_fin.finish_header.contains("1,750 CR"));
        assert!(s_fin.finish_wire_strip.is_ascii());
        assert!(s_fin.finish_wire_strip.contains("HOLONET WIRE"));
        assert_eq!(s_fin.rows.len(), 7);
        assert!(s_fin.rows[0].is_player, "player must now lead #1 on living board");
        assert_eq!(race.leaderboard.player_runs_s.len(), 4, "Top-4 cap must hold");
        assert!((race.leaderboard.player_runs_s[0] - race.best_lap_s).abs() < 0.02);
        let (_, _, _, _, hud_fin, _) = race.build_scene(16.0 / 9.0);
        assert!(hud_fin.len() > 300);

        // 4. [R] Rematch carries updated Top-4 forward and NEVER double-offers the claimed bounty!
        assert!(host.on_key(KeyCode::KeyR, true));
        let Some(ActiveArcade::Swoop(rematch)) = host.active.as_ref() else {
            panic!("rematch must keep Swoop active");
        };
        let s_rematch = rematch.living_hud_summary();
        assert!(!s_rematch.bounty_active_live, "rematch must not re-offer claimed bounty");
        assert!(!s_rematch.show_upset_banner);
        assert_eq!(rematch.leaderboard.player_runs_s.len(), 4);
        assert!(rematch.leaderboard.player_runs_s[0] < 33.05);
    }

    #[test]
    fn swoop_master_league_and_mismatched_board_preserve_standard_bounty_isolation() {
        // 1. Mismatched pending board (Telos board when launching Onderon) falls back cleanly to Onderon canon pros.
        tsl_sim::phase_d::set_pending_swoop_board(SwoopLeaderboardSnapshot::default_for_track(
            SwoopTrack::TelosOrbital,
            Some(36.0),
        ));
        let mut host = PhaseDArcadeHost::new();
        host.launch(ArcadeLaunch::Swoop {
            track: SwoopTrack::OnderonColiseum,
            league: SwoopLeague::Standard,
            build: SwoopBuild::default(),
            best_cs: 0,
            master_unlocked: false,
            apex_unlocked: false,
        });
        if let Some(ActiveArcade::Swoop(r)) = host.active.as_ref() {
            assert_eq!(r.leaderboard.track, SwoopTrack::OnderonColiseum);
            assert_eq!(r.racers[2].name, "Jonra Far");
            assert_eq!(r.racers[1].name, "M'sadaar");
        } else {
            panic!("expected Onderon Swoop");
        }

        // 2. Master-league run during an active Standard upset NEVER claims or pollutes Standard Top-4/bounty.
        let upset = SwoopLeaderboardSnapshot {
            track: SwoopTrack::TelosOrbital,
            player_name: "Exile".to_string(),
            player_runs_s: vec![37.40],
            comeback_tier: 1,
            rival_reclaim_active: true,
            rival_reclaim_name: "Nikylitis",
            rival_reclaim_time_s: Some(36.85),
            reclaim_bounty_credits: 1000,
            upset_headline: Some(
                "[TRACK RECORD BROKEN] Nikylitis reclaimed #1 on Telos Citadel Skyway -- beat 0:36.85 for 1,000 cr!"
                    .to_string(),
            ),
        };
        let mut master = SwoopRaceState::new_live_with_board(
            SwoopTrack::TelosOrbital,
            SwoopLeague::Master,
            SwoopBuild { chassis: 2, engine: 3, thruster: 3, gyro: 3, vanes: 3, paint: 4 },
            Some(37.40),
            true,
            false,
            upset,
        );
        master.skip_countdown();
        assert_eq!(
            master.target_record_s(),
            SwoopTrack::TelosOrbital.league_record_s(SwoopLeague::Master)
        );
        master.elapsed = 30.80;
        master.racers[0].u = 0.9995;
        master.racers[0].speed_mps = 160.0;
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        master.step(1.0 / 30.0, &keys, false, false);
        assert!(master.finished);
        let m_out = master.last_run_outcome.expect("master outcome");
        assert!(!m_out.reclaimed_comeback_bounty);
        assert_eq!(m_out.reclaim_credits_awarded, 0);
        assert!(master.leaderboard.rival_reclaim_active, "Standard bounty must remain untouched");
        assert_eq!(master.leaderboard.player_runs_s, vec![37.40]);
        let m_sum = master.living_hud_summary();
        assert!(!m_sum.bounty_active_live);
        assert!(!m_sum.show_upset_banner);
        assert!(m_sum.finish_wire_strip.contains("UNCHANGED"));
        let (_, _, _, _, hud_m, _) = master.build_scene(16.0 / 9.0);
        assert!(hud_m.len() > 200);
    }
}
