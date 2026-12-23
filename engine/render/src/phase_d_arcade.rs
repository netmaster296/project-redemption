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

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3, Vec4};
use tsl_sim::phase_d::{ArcadeLaunch, StarfighterMission, SwoopBuild, SwoopTrack};
use wgpu::util::DeviceExt;
use winit::keyboard::KeyCode;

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
    /// `rgb` = linear color; `a > 0.5` = emissive unlit plasma/neon glow; `a <= 0.5` = lit PBR-like.
    col: [f32; 4],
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
    params: [f32; 4], // x=time, y=mode(0=swoop,1=space), z=reflex_tint, w=0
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
    var col = mix(u.sky_horizon.rgb, u.sky_top.rgb, pow(y, 0.65));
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
        // Swoop planetary horizon glow band + distant sun/neon rim
        let hglow = exp(-pow((y - 0.14) * 7.5, 2.0));
        col += u.sky_accent.rgb * hglow * 0.62;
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
};

struct VOut3D {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) norm: vec3<f32>,
    @location(2) col: vec4<f32>,
};

@vertex
fn vs_3d(in: VIn3D) -> VOut3D {
    var out: VOut3D;
    out.clip = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.norm = in.norm;
    out.col = in.col;
    return out;
}

@fragment
fn fs_3d(in: VOut3D) -> @location(0) vec4<f32> {
    let dist = length(in.world_pos - u.cam_pos.xyz);
    let fog_max = select(420.0, 1400.0, u.params.y > 0.5);
    let fog_f = clamp((dist - fog_max * 0.35) / (fog_max * 0.65), 0.0, 0.85);
    if (in.col.a > 0.5) {
        // Unlit emissive glow (boost pads, laser bolts, thrusters, neon accents)
        let em = mix(in.col.rgb, u.sky_horizon.rgb, fog_f * 0.35);
        return vec4<f32>(em, 1.0);
    }
    let n = normalize(in.norm);
    let l = normalize(u.light_dir.xyz);
    let v = normalize(u.cam_pos.xyz - in.world_pos);
    let h = normalize(l + v);
    let diff = max(dot(n, l), 0.0);
    let hemi = 0.24 + 0.22 * (n.y * 0.5 + 0.5);
    let spec = pow(max(dot(n, h), 0.0), 28.0) * 0.42;
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.24;
    let lit = in.col.rgb * (hemi + diff * 0.88) + vec3<f32>(1.0, 0.96, 0.92) * spec + u.sky_accent.rgb * rim;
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

    fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n_arr = if n.length_squared() < 1e-6 {
            [0.0, 1.0, 0.0]
        } else {
            n.to_array()
        };
        self.verts.push(Vert3D { pos: a.to_array(), norm: n_arr, col });
        self.verts.push(Vert3D { pos: b.to_array(), norm: n_arr, col });
        self.verts.push(Vert3D { pos: c.to_array(), norm: n_arr, col });
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: [f32; 4]) {
        self.push_tri(a, b, c, col);
        self.push_tri(a, c, d, col);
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

// --- #9 NASCAR Banked Oval Swoop Racing Simulation --------------------------------------------------

#[derive(Clone, Debug)]
struct SwoopRacer {
    s: f32,             // Track parameter [0, TAU) — grows continuously across laps!
    lane: f32,          // Lateral offset from centerline [-10.0, +10.0] m
    speed_mps: f32,     // Forward speed along centerline (m/s)
    roll: f32,          // Visual banking lean
    heat: f32,          // 0..100 engine heat
    overheated: bool,
    boosting: bool,
    drafting: bool,
    livery: [f32; 3],
    ai_target_lane: f32,
    ai_base_speed: f32,
}

#[derive(Clone, Debug)]
pub struct SwoopRaceState {
    pub track: SwoopTrack,
    pub build: SwoopBuild,
    pub elapsed: f32,
    pub finished: bool,
    pub finish_place: u8,
    pub best_lap_s: f32,
    lap_start_s: f32,
    last_lap: u32,
    racers: Vec<SwoopRacer>, // index 0 = player, 1..4 = AI NASCAR rivals
    boost_pads: Vec<(f32, f32)>, // (s_rad, lane)
}

impl SwoopRaceState {
    pub fn new(track: SwoopTrack, build: SwoopBuild) -> Self {
        let base_top = build.top_speed_kmh() / 3.6;
        let mut racers = vec![SwoopRacer {
            s: 0.02,
            lane: -2.2,
            speed_mps: base_top * 0.52,
            roll: 0.0,
            heat: 12.0,
            overheated: false,
            boosting: false,
            drafting: false,
            livery: build.livery_rgb(),
            ai_target_lane: 0.0,
            ai_base_speed: base_top,
        }];
        let ai_specs = [
            (0.085, 2.4, [0.95, 0.56, 0.12], 0.94),
            (0.145, -3.0, [0.20, 0.86, 0.96], 0.97),
            (0.205, 1.4, [0.76, 0.24, 0.95], 1.00),
        ];
        let diff_mul = match track {
            SwoopTrack::TelosOrbital => 0.92,
            SwoopTrack::DantooineTriOval => 0.97,
            SwoopTrack::OnderonColiseum => 1.02,
            SwoopTrack::NarShaddaaGrandPrix => 1.06,
        };
        for (s0, lane, col, mul) in ai_specs {
            racers.push(SwoopRacer {
                s: s0,
                lane,
                speed_mps: 118.0 * mul * diff_mul * 0.65,
                roll: 0.0,
                heat: 0.0,
                overheated: false,
                boosting: false,
                drafting: false,
                livery: col,
                ai_target_lane: lane,
                ai_base_speed: 116.0 * mul * diff_mul,
            });
        }
        let boost_pads = vec![
            (0.32, -3.5),
            (1.18, 3.2),
            (2.25, -2.5),
            (3.46, 3.5),
            (4.42, -3.0),
            (5.55, 2.0),
        ];
        Self {
            track,
            build,
            elapsed: 0.0,
            finished: false,
            finish_place: 1,
            best_lap_s: 99.0,
            lap_start_s: 0.0,
            last_lap: 1,
            racers,
            boost_pads,
        }
    }

    /// Parametric banked NASCAR oval / tri-oval geometry at angle `theta`:
    /// returns `(center_pos, tangent, right, up, bank_rad)`.
    fn track_frame(&self, theta: f32) -> (Vec3, Vec3, Vec3, Vec3, f32) {
        let (rx, rz, tri) = match self.track {
            SwoopTrack::TelosOrbital => (155.0, 92.0, 0.0),
            SwoopTrack::DantooineTriOval => (170.0, 98.0, 18.0),
            SwoopTrack::OnderonColiseum => (145.0, 88.0, 8.0),
            SwoopTrack::NarShaddaaGrandPrix => (185.0, 108.0, 14.0),
        };
        let pos = |t: f32| {
            let x = rx * t.cos();
            let z = rz * t.sin() + tri * (2.0 * t).sin().max(0.0) * 0.45;
            let y = 5.5 * (t.sin().abs()).powf(1.4);
            Vec3::new(x, y, z)
        };
        let p0 = pos(theta);
        let p1 = pos(theta + 0.005);
        let fwd = (p1 - p0).normalize();
        // High-speed banked turns on the oval ends (max 24 deg banking!)
        let corner_factor = theta.cos().abs().powf(1.8);
        let bank = 0.42 * corner_factor;
        let flat_right = fwd.cross(Vec3::Y).normalize();
        let right = (flat_right * bank.cos() + Vec3::Y * bank.sin()).normalize();
        let up = right.cross(fwd).normalize();
        (p0, fwd, right, up, bank)
    }

    pub fn player_lap(&self) -> u32 {
        ((self.racers[0].s / TAU).floor() as u32 + 1).min(self.track.laps())
    }

    pub fn player_place(&self) -> u8 {
        let ps = self.racers[0].s;
        let ahead = self.racers.iter().skip(1).filter(|r| r.s > ps).count();
        (ahead as u8 + 1).min(4)
    }

    pub fn player_speed_kmh(&self) -> f32 {
        self.racers[0].speed_mps * 3.6
    }

    pub fn player_heat(&self) -> f32 {
        self.racers[0].heat
    }

    pub fn player_drafting(&self) -> bool {
        self.racers[0].drafting
    }

    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>) {
        let dt = dt.clamp(0.0, 0.05);
        if self.finished {
            return;
        }
        self.elapsed += dt;

        // Player inputs
        let steer = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 });
        let throttle: f32 = if keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) {
            -0.65
        } else if keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) {
            1.0
        } else {
            0.78 // NASCAR auto-cruise throttle keeps flow exhilarating!
        };
        let want_boost = keys.contains(&KeyCode::Space) || keys.contains(&KeyCode::ShiftLeft);

        let top_mps = self.build.top_speed_kmh() / 3.6;
        let boost_mps = self.build.boost_bonus_kmh() / 3.6;
        let grip = self.build.steering_responsiveness();
        let draft_bonus = self.build.draft_bonus_pct();

        // Check slipstream drafting behind any AI rival (ahead by 0.015..0.11 rad, within 2.8m lane!)
        let p_s = self.racers[0].s;
        let p_lane = self.racers[0].lane;
        let in_draft = self.racers.iter().skip(1).any(|ai| {
            let ds = ai.s - p_s;
            ds > 0.015 && ds < 0.115 && (ai.lane - p_lane).abs() < 2.9
        });

        // Update player racer
        {
            let p = &mut self.racers[0];
            p.drafting = in_draft;
            if p.overheated {
                p.heat = (p.heat - 28.0 * dt).max(0.0);
                if p.heat < 35.0 {
                    p.overheated = false;
                }
                p.boosting = false;
            } else if want_boost && throttle > 0.0 {
                p.boosting = true;
                let heat_rate = 29.0 - (self.build.thruster as f32) * 3.5;
                p.heat = (p.heat + heat_rate * dt).min(100.0);
                if p.heat >= 99.5 {
                    p.overheated = true;
                    p.boosting = false;
                }
            } else {
                p.boosting = false;
                p.heat = (p.heat - (20.0 + self.build.thruster as f32 * 3.0) * dt).max(0.0);
            }

            let mut target_speed = top_mps * throttle.max(0.25);
            if p.boosting {
                target_speed += boost_mps;
            }
            if p.drafting {
                target_speed *= 1.0 + draft_bonus;
            }
            if p.overheated {
                target_speed *= 0.72;
            }

            // Boost pad pickup check
            let s_mod = p.s.rem_euclid(TAU);
            for &(ps_pad, pl_pad) in &self.boost_pads {
                if (s_mod - ps_pad).abs() < 0.045 && (p.lane - pl_pad).abs() < 2.2 {
                    p.speed_mps = (p.speed_mps + 42.0).min(top_mps + boost_mps * 1.35);
                }
            }

            let accel = if target_speed > p.speed_mps { 58.0 } else { 44.0 };
            p.speed_mps += (target_speed - p.speed_mps).clamp(-accel * dt, accel * dt);

            p.lane += steer * 15.5 * grip * dt;
            // Wall-scrape penalty on outer/inner NASCAR barriers
            if p.lane.abs() > 10.2 {
                p.lane = p.lane.clamp(-10.2, 10.2);
                p.speed_mps *= 0.965;
            }
            let target_roll = -steer * 0.44;
            p.roll += (target_roll - p.roll) * (9.0 * dt).min(1.0);

            // Convert speed_mps to angular velocity along oval perimeter (~880m loop)
            let ds = (p.speed_mps * dt) / 142.0;
            p.s += ds;

            let cur_lap = ((p.s / TAU).floor() as u32) + 1;
            if cur_lap > self.last_lap {
                let lap_time = self.elapsed - self.lap_start_s;
                if lap_time > 1.0 && lap_time < self.best_lap_s {
                    self.best_lap_s = lap_time;
                }
                self.lap_start_s = self.elapsed;
                self.last_lap = cur_lap;
                if cur_lap > self.track.laps() {
                    self.finished = true;
                    self.finish_place = self.player_place();
                }
            }
        }

        // Update 3 AI NASCAR rivals (smooth drafting, lane weaving, rubber-band competitiveness)
        let player_s = self.racers[0].s;
        for i in 1..self.racers.len() {
            let r = &mut self.racers[i];
            let gap = player_s - r.s;
            let pace = r.ai_base_speed * (1.0 + (gap * 0.14).clamp(-0.08, 0.12));
            r.speed_mps += (pace - r.speed_mps) * (2.5 * dt).min(1.0);
            r.s += (r.speed_mps * dt) / 142.0;
            let wave = ((self.elapsed * 0.65 + i as f32 * 2.1).sin()) * 5.2;
            r.ai_target_lane = wave;
            let dl = r.ai_target_lane - r.lane;
            r.lane += dl.clamp(-4.2 * dt, 4.2 * dt);
            r.roll = (-dl * 0.08).clamp(-0.32, 0.32);
            r.boosting = gap > 0.18;
        }
    }

    fn build_scene(&self, aspect: f32) -> (Uniforms3D, Vec<Vert3D>, Vec<Vert2D>, (u32, u32)) {
        let mut mb = MeshBuilder::new();
        let segs = 96usize;
        let half_w = 12.2f32;

        // 1. Banked NASCAR Oval Track Ribbon + Center Dashed Stripes + Double Steel Guardrails
        for i in 0..segs {
            let t0 = TAU * (i as f32) / (segs as f32);
            let t1 = TAU * ((i + 1) as f32) / (segs as f32);
            let (p0, _, r0, u0, _) = self.track_frame(t0);
            let (p1, _, r1, u1, _) = self.track_frame(t1);

            let road_col = if i % 2 == 0 {
                [0.10, 0.11, 0.14, 0.0]
            } else {
                [0.12, 0.13, 0.16, 0.0]
            };
            mb.push_quad(
                p0 - r0 * half_w,
                p0 + r0 * half_w,
                p1 + r1 * half_w,
                p1 - r1 * half_w,
                road_col,
            );

            // Glowing lane guide lines
            let stripe_col = if i % 4 == 0 {
                [0.18, 0.88, 1.0, 1.0]
            } else {
                [0.95, 0.62, 0.14, 1.0]
            };
            for &lx in &[-half_w + 0.6, half_w - 0.6] {
                mb.push_quad(
                    p0 + r0 * (lx - 0.18) + u0 * 0.06,
                    p0 + r0 * (lx + 0.18) + u0 * 0.06,
                    p1 + r1 * (lx + 0.18) + u1 * 0.06,
                    p1 + r1 * (lx - 0.18) + u1 * 0.06,
                    stripe_col,
                );
            }
            if i % 2 == 0 {
                mb.push_quad(
                    p0 - r0 * 0.22 + u0 * 0.06,
                    p0 + r0 * 0.22 + u0 * 0.06,
                    p1 + r1 * 0.22 + u1 * 0.06,
                    p1 - r1 * 0.22 + u1 * 0.06,
                    [0.90, 0.92, 0.96, 1.0],
                );
            }

            // Inner & outer banked safety guardrails
            let rail_col = [0.46, 0.50, 0.58, 0.0];
            for &side in &[-1.0f32, 1.0] {
                let b0 = p0 + r0 * (side * half_w);
                let b1 = p1 + r1 * (side * half_w);
                mb.push_quad(b0, b1, b1 + u1 * 1.9, b0 + u0 * 1.9, rail_col);
                // Top neon safety rail ribbon
                let n_col = if side > 0.0 {
                    [1.0, 0.36, 0.14, 1.0]
                } else {
                    [0.16, 0.82, 1.0, 1.0]
                };
                mb.push_quad(
                    b0 + u0 * 1.9,
                    b1 + u1 * 1.9,
                    b1 + u1 * 2.25,
                    b0 + u0 * 2.25,
                    n_col,
                );
            }

            // Stadium floodlight towers / Nar Shaddaa skyline monoliths every 6 segments
            if i % 6 == 0 {
                let outer = p0 + r0 * (half_w + 8.5);
                let xf = Mat4::from_translation(outer + Vec3::new(0.0, 14.0, 0.0));
                mb.push_box(xf, Vec3::new(2.4, 18.0, 2.4), [0.14, 0.16, 0.22, 0.0]);
                let top = Mat4::from_translation(outer + Vec3::new(0.0, 32.5, 0.0));
                mb.push_box(top, Vec3::new(3.0, 0.9, 3.0), [0.24, 0.92, 1.0, 1.0]);
            }
        }

        // 2. Start/Finish Grand Prix Gantry Arch at theta = 0
        {
            let (p0, fwd, r0, u0, _) = self.track_frame(0.0);
            let rot = Mat4::from_cols(
                r0.extend(0.0),
                u0.extend(0.0),
                fwd.extend(0.0),
                Vec4::W,
            );
            for &side in &[-1.0f32, 1.0] {
                let pillar = Mat4::from_translation(p0 + r0 * (side * (half_w + 1.2)) + u0 * 6.5) * rot;
                mb.push_box(pillar, Vec3::new(0.85, 6.8, 0.95), [0.22, 0.25, 0.32, 0.0]);
            }
            let beam = Mat4::from_translation(p0 + u0 * 12.6) * rot;
            mb.push_box(beam, Vec3::new(half_w + 2.0, 1.25, 1.1), [0.88, 0.16, 0.14, 0.0]);
            let strip = Mat4::from_translation(p0 + u0 * 11.2) * rot;
            mb.push_box(strip, Vec3::new(half_w + 1.2, 0.26, 1.18), [1.0, 0.84, 0.20, 1.0]);
        }

        // 3. Glowing Cyan Chevron Boost Pads on Track Surface
        for &(ps, pl) in &self.boost_pads {
            let (p0, fwd, r0, u0, _) = self.track_frame(ps);
            let rot = Mat4::from_cols(r0.extend(0.0), u0.extend(0.0), fwd.extend(0.0), Vec4::W);
            let xf = Mat4::from_translation(p0 + r0 * pl + u0 * 0.12) * rot;
            mb.push_box(xf, Vec3::new(1.85, 0.06, 4.8), [0.12, 0.94, 1.0, 1.0]);
            let inner = Mat4::from_translation(p0 + r0 * pl + u0 * 0.18) * rot;
            mb.push_box(inner, Vec3::new(0.85, 0.05, 3.4), [1.0, 0.94, 0.45, 1.0]);
        }

        // 4. All 4 Detailed 3D Swoop Racer Bikes (Player + 3 AI Rivals!)
        for r in &self.racers {
            let (p0, fwd, right, up, _) = self.track_frame(r.s.rem_euclid(TAU));
            let pos = p0 + right * r.lane + up * 1.15;
            let basis = Mat4::from_cols(right.extend(0.0), up.extend(0.0), fwd.extend(0.0), Vec4::W);
            let xf = Mat4::from_translation(pos) * basis * Mat4::from_rotation_z(r.roll);

            // Sleek sculpted cowling wedge in bike's live livery color!
            mb.push_wedge(xf, 0.62, 0.36, 2.25, [r.livery[0], r.livery[1], r.livery[2], 0.0]);
            // Twin side turbine pods
            for &sx in &[-0.58f32, 0.58] {
                mb.push_box(
                    xf * Mat4::from_translation(Vec3::new(sx, -0.04, -0.45)),
                    Vec3::new(0.20, 0.22, 1.05),
                    [0.24, 0.27, 0.34, 0.0],
                );
                // Twin forward repulsor booms
                mb.push_box(
                    xf * Mat4::from_translation(Vec3::new(sx * 0.65, -0.06, 1.55)),
                    Vec3::new(0.08, 0.08, 1.15),
                    [0.72, 0.76, 0.84, 0.0],
                );
                // Blazing afterburner plasma exhaust plumes!
                let plume_len = if r.boosting || r.drafting { 1.95 } else { 0.78 };
                let plume_col = if r.boosting {
                    [0.18, 0.95, 1.0, 1.0]
                } else if r.drafting {
                    [1.0, 0.84, 0.22, 1.0]
                } else {
                    [1.0, 0.48, 0.14, 1.0]
                };
                mb.push_box(
                    xf * Mat4::from_translation(Vec3::new(sx, -0.04, -1.55 - plume_len * 0.45)),
                    Vec3::new(0.14, 0.14, plume_len * 0.5),
                    plume_col,
                );
            }
            // Rider silhouette + helmet
            mb.push_box(
                xf * Mat4::from_translation(Vec3::new(0.0, 0.48, -0.35)),
                Vec3::new(0.26, 0.38, 0.36),
                [0.14, 0.14, 0.18, 0.0],
            );
            mb.push_box(
                xf * Mat4::from_translation(Vec3::new(0.0, 0.92, -0.22)),
                Vec3::new(0.18, 0.18, 0.20),
                [0.86, 0.88, 0.92, 0.0],
            );
        }

        // Dynamic behind-the-bike chase camera
        let p = &self.racers[0];
        let (p0, fwd, right, up, _) = self.track_frame(p.s.rem_euclid(TAU));
        let bike_pos = p0 + right * p.lane + up * 1.15;
        let cam_back = if p.boosting { 7.6 } else { 6.4 };
        let cam_pos = bike_pos - fwd * cam_back + up * 2.55;
        let cam_target = bike_pos + fwd * 14.0 + up * 0.8;
        let fov_deg: f32 = if p.boosting { 72.0 } else { 62.0 };
        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.25, 1200.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, up);

        let (sky_top, sky_hor, sky_acc) = match self.track {
            SwoopTrack::TelosOrbital => ([0.04, 0.12, 0.24, 1.0], [0.16, 0.38, 0.56, 1.0], [0.22, 0.86, 1.0, 1.0]),
            SwoopTrack::DantooineTriOval => ([0.14, 0.24, 0.44, 1.0], [0.78, 0.54, 0.28, 1.0], [1.0, 0.72, 0.24, 1.0]),
            SwoopTrack::OnderonColiseum => ([0.10, 0.06, 0.22, 1.0], [0.46, 0.20, 0.38, 1.0], [1.0, 0.48, 0.20, 1.0]),
            SwoopTrack::NarShaddaaGrandPrix => ([0.03, 0.02, 0.10, 1.0], [0.20, 0.08, 0.28, 1.0], [1.0, 0.26, 0.58, 1.0]),
        };

        let uniforms = Uniforms3D {
            view_proj: (proj * view).to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: Vec3::new(0.45, 0.82, 0.35).normalize().extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 0.0, 0.0, 0.0],
        };

        // Crisp 2D Telemetry HUD (1280x720 virtual space)
        let mut hud = Hud2D::new(1280, 720);
        // Top-center Grand Prix banner
        hud.rect(340.0, 14.0, 600.0, 56.0, [0.03, 0.05, 0.09, 0.80]);
        hud.rect_outline(340.0, 14.0, 600.0, 56.0, 2.0, [0.18, 0.84, 1.0, 0.90]);
        hud.text_centered(640.0, 22.0, 2.2, [1.0, 0.86, 0.26, 1.0], self.track.display_name());
        let stats = format!(
            "POS {}/4   LAP {}/{}   TIME {:05.1}S",
            self.player_place(),
            self.player_lap(),
            self.track.laps(),
            self.elapsed
        );
        hud.text_centered(640.0, 46.0, 2.0, [0.85, 0.96, 1.0, 1.0], &stats);

        // Slipstream Drafting / Boost Banner
        if self.racers[0].drafting {
            hud.rect(470.0, 82.0, 340.0, 28.0, [0.12, 0.26, 0.08, 0.84]);
            hud.rect_outline(470.0, 82.0, 340.0, 28.0, 2.0, [1.0, 0.86, 0.20, 1.0]);
            let dtxt = format!("SLIPSTREAM DRAFT +{:.0}%", self.build.draft_bonus_pct() * 100.0);
            hud.text_centered(640.0, 89.0, 2.0, [1.0, 0.94, 0.40, 1.0], &dtxt);
        }

        // Bottom-right Speedometer & Engine Heat Bar
        hud.rect(948.0, 588.0, 308.0, 110.0, [0.03, 0.05, 0.09, 0.82]);
        hud.rect_outline(948.0, 588.0, 308.0, 110.0, 2.0, [0.18, 0.84, 1.0, 0.85]);
        let spd = format!("{:03.0} KM/H", self.player_speed_kmh());
        hud.text(968.0, 602.0, 3.6, [0.22, 0.96, 1.0, 1.0], &spd);
        hud.text(968.0, 636.0, 1.6, [0.76, 0.84, 0.92, 1.0], self.build.chassis_name());
        hud.text(968.0, 656.0, 1.5, [1.0, 0.68, 0.22, 1.0], if self.racers[0].overheated { "OVERHEAT!" } else { "ENGINE HEAT" });
        hud.rect(968.0, 672.0, 268.0, 14.0, [0.10, 0.12, 0.16, 0.95]);
        let hf = (self.racers[0].heat / 100.0).clamp(0.0, 1.0);
        let hcol = if self.racers[0].overheated || hf > 0.80 {
            [1.0, 0.20, 0.18, 1.0]
        } else if hf > 0.50 {
            [1.0, 0.68, 0.16, 1.0]
        } else {
            [0.18, 0.88, 1.0, 1.0]
        };
        hud.rect(968.0, 672.0, 268.0 * hf, 14.0, hcol);

        // Bottom-left Controls Bar
        hud.rect(24.0, 662.0, 560.0, 36.0, [0.03, 0.05, 0.09, 0.78]);
        hud.rect_outline(24.0, 662.0, 560.0, 36.0, 1.5, [0.22, 0.62, 0.80, 0.75]);
        hud.text(38.0, 673.0, 1.8, [0.85, 0.92, 0.98, 1.0], "A/D STEER | W/S THROTTLE | SPACE BOOST | ESC EXIT");

        if self.finished {
            hud.rect(360.0, 270.0, 560.0, 160.0, [0.04, 0.06, 0.12, 0.92]);
            hud.rect_outline(360.0, 270.0, 560.0, 160.0, 3.0, [1.0, 0.82, 0.22, 1.0]);
            let fin = format!("CHECKERED FLAG! FINISH #{}", self.finish_place);
            hud.text_centered(640.0, 300.0, 3.0, [1.0, 0.88, 0.28, 1.0], &fin);
            hud.text_centered(640.0, 355.0, 2.0, [0.85, 0.96, 1.0, 1.0], "PRESS ENTER OR ESC TO COLLECT PRIZE");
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
        self.pending_completion = None;
        self.active = Some(match req {
            ArcadeLaunch::Swoop { track, build } => ActiveArcade::Swoop(SwoopRaceState::new(track, build)),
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
                set_key(&mut self.keys, KeyCode::KeyS, lt > 0.20 || ly < -0.25);
                set_key(&mut self.keys, KeyCode::Space, has(b::A));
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
                    place: if s.finished { s.finish_place } else { s.player_place() },
                    best_lap_s: s.best_lap_s.min(s.elapsed.max(1.0)),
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
    }

    pub fn step(&mut self, dt: f32) {
        match &mut self.active {
            Some(ActiveArcade::Swoop(s)) => s.step(dt, &self.keys),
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
    fn swoop_nascar_physics_boost_heat_and_drafting() {
        let build = SwoopBuild {
            chassis: 2,
            engine: 3,
            thruster: 2,
            gyro: 2,
            vanes: 3,
            paint: 1,
        };
        let mut race = SwoopRaceState::new(SwoopTrack::NarShaddaaGrandPrix, build);
        let start_s = race.racers[0].s;
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        keys.insert(KeyCode::Space);
        for _ in 0..45 {
            race.step(1.0 / 30.0, &keys);
        }
        assert!(race.racers[0].s > start_s + 0.5, "swoop must advance around oval");
        assert!(race.player_speed_kmh() > 450.0, "upgraded boosted swoop must exceed 450 km/h");
        assert!(race.player_heat() > 25.0, "boosting must raise engine heat");

        let (_, v3, v2, _) = race.build_scene(16.0 / 9.0);
        assert!(v3.len() > 2000, "banked 3D oval + 4 swoop bikes must emit rich 3D geometry");
        assert!(v2.len() > 100, "speedometer HUD must emit 2D vertices");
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
}
