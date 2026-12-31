// Opt-in Tier-3 Cook-Torrance GGX PBR Character Shader (`redeemed_pbr.wgsl`).
//
// Strictly gated behind `--redeemed-pack` `[models]` `.glb` overrides; never compiled or
// bound in vanilla mode. Tuned deliberately to preserve KOTOR II's grounded, weathered
// post-war atmosphere: soft matte wool/linen robes, natural warm dermal wrap on skin,
// restrained Fresnel separation, dynamic area + lightsaber illumination, and full KOTOR II
// radial linear fog.

const PI: f32 = 3.14159265359;

struct Globals {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    fog_colour: vec4<f32>,
    // near, far, enabled (0/1), env_detail_strength
    fog: vec4<f32>,
    // time, gamma exponent, Force sight (1 on), sun_enabled (0/1)
    misc: vec4<f32>,
    sun_view_proj: mat4x4<f32>,
    // xyz = normalized dir TOWARD sun, w = shadow_strength
    sun_dir: vec4<f32>,
    // rgb = sun_diffuse * sun_intensity, w = shadow_bias
    sun_colour: vec4<f32>,
    // rgb = planetary upper hemi bounce, w = world-Z interior ceiling shadow clip (0 = outdoor)
    hemi_sky: vec4<f32>,
    // rgb = planetary lower hemi bounce, w = interior local-fixture light throw boost (0 = outdoor)
    hemi_ground: vec4<f32>,
};

struct PbrLight {
    // xyz = world position, w = 9 / (2 r^2) (KOTOR II attenuation d^2 coefficient)
    position: vec4<f32>,
    // rgb = diffuse radiance, w = 1.0 for far sun/directional light, 0.0 for point light
    diffuse: vec4<f32>,
    // rgb = ambient-only colour, w = unused
    ambient: vec4<f32>,
};

struct PbrDraw {
    model: mat4x4<f32>,
    // rgb = baseColorFactor, a = base alpha
    base_color: vec4<f32>,
    // rgb = emissiveFactor, w = alphaCutoff (< 0 disables mask discard)
    emissive_alpha: vec4<f32>,
    // x = metallicFactor, y = roughnessFactor, z = normalScale, w = occlusionStrength
    pbr_params: vec4<f32>,
    // rgb = scene dynamic ambient, w = active light count (0..=6)
    ambient_info: vec4<f32>,
    // rgb = cool-sky hemisphere tint, w = bitflags:
    //   bit 0 (1u): fog_enabled
    //   bit 1 (2u): furnace_pulse (Mining Furnace Boss HDR overdrive)
    //   bit 2..3 (4u, 8u): reserved (water)
    //   bit 4 (16u): melee weapon anisotropic sheen / vibro resonance (`pr_wpn_*`)
    //   bit 5 (32u): Force Sight `GobSight` highlight (`draw.sight_highlight`)
    //   bit 6 (64u): KOTOR II Hologram PBR mode (cyan scanline Fresnel projection)
    //   bit 7 (128u): Stage 0 PBR Skybox Dome (unlit, unfogged, unshadowed background)
    hemi_sky: vec4<f32>,
    // rgb = warm-ground hemisphere tint, w = skin SSS wrap weight (default 1.0)
    hemi_ground: vec4<f32>,
    lights: array<PbrLight, 6>,
    // 3D model-bound trauma: x = blood, y = bruise, z = burn, w = is_head
    trauma: vec4<f32>,
    // Localized model-space wounds: xyz = local center, w = signed radius (+blood, -saber burn)
    wounds: array<vec4<f32>, 4>,
    // xy = UV scroll velocity (uv/s), z = pulse_hz, w = emissive_boost
    uv_scroll_pulse: vec4<f32>,
    // Telos Polar Plateau (`261tel`) real-time snow accumulation: [accum_01, class_code, feet_z, frost_rim]
    polar_snow: vec4<f32>,
    // rgb = Force Sight GobSight highlight colour, a = pulsed glow intensity (active when hemi_sky.w bit 5 `32u` is set)
    sight_highlight: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var tex_sampler: sampler;
@group(0) @binding(2) var sun_shadow_tex: texture_depth_2d;
@group(0) @binding(3) var sun_shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> draw: PbrDraw;
@group(2) @binding(0) var base_color_tex: texture_2d<f32>;
@group(2) @binding(1) var normal_tex: texture_2d<f32>;
@group(2) @binding(2) var metallic_roughness_tex: texture_2d<f32>;
@group(2) @binding(3) var occlusion_tex: texture_2d<f32>;
@group(2) @binding(4) var emissive_tex: texture_2d<f32>;

struct PbrVertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct PbrVertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) fog_distance: f32,
    @location(5) local_pos: vec3<f32>,
};

fn pbr_normal_matrix(m: mat4x4<f32>) -> mat3x3<f32> {
    let c0 = m[0].xyz;
    let c1 = m[1].xyz;
    let c2 = m[2].xyz;
    let adj = mat3x3<f32>(cross(c1, c2), cross(c2, c0), cross(c0, c1));
    let det = dot(c0, adj[0]);
    if (abs(det) <= 1e-12) {
        return mat3x3<f32>(c0, c1, c2);
    }
    return adj * (1.0 / det);
}

fn water_hash22(p: vec2<f32>) -> vec2<f32> {
    let p3 = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.xx + p3.yz) * p3.zy + vec2<f32>(d * 0.19, d * 0.23));
}

fn water_voronoi(uv: vec2<f32>, t: f32) -> f32 {
    let n = floor(uv);
    let f = fract(uv);
    var md = 8.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let g = vec2<f32>(f32(i), f32(j));
            let h = water_hash22(n + g);
            let o = 0.5 + 0.42 * sin(t + 6.2831853 * h);
            let r = g + o - f;
            md = min(md, dot(r, r));
        }
    }
    return sqrt(md);
}

// Dual-layer chromatic Voronoi underwater caustics (razor-crisp refracted light filaments).
fn water_caustics_rgb(p: vec2<f32>, t: f32) -> vec3<f32> {
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    let p1 = p * 3.8 + vec2<f32>(t * 0.28, -t * 0.20);
    let p2 = (rot * p) * 5.9 + vec2<f32>(-t * 0.30, t * 0.24);
    // Subtle optical prism dispersion offset between R, G, B wavelengths.
    let cr1 = water_voronoi(p1 + vec2<f32>(0.042, 0.018), t * 1.9);
    let cg1 = water_voronoi(p1, t * 1.9);
    let cb1 = water_voronoi(p1 - vec2<f32>(0.042, 0.018), t * 1.9);
    let c2 = water_voronoi(p2, t * 2.4 + 1.7);
    let r_web = pow(clamp(min(cr1, c2) * 1.44, 0.0, 1.0), 3.6) * 0.82
              + pow(clamp((cr1 + c2) * 0.72, 0.0, 1.0), 4.8) * 0.78;
    let g_web = pow(clamp(min(cg1, c2) * 1.44, 0.0, 1.0), 3.6) * 0.82
              + pow(clamp((cg1 + c2) * 0.72, 0.0, 1.0), 4.8) * 0.78;
    let b_web = pow(clamp(min(cb1, c2) * 1.44, 0.0, 1.0), 3.6) * 0.82
              + pow(clamp((cb1 + c2) * 0.72, 0.0, 1.0), 4.8) * 0.78;
    return vec3<f32>(r_web, g_web, b_web);
}

// Analytic concentric radial ripple packet: returns (height_z, dh_dx, dh_dy, foam_energy).
fn water_radial_ripple(p: vec2<f32>, center: vec2<f32>, t: f32, phase_off: f32, strength: f32) -> vec4<f32> {
    let d = p - center;
    let r2 = dot(d, d);
    let r = sqrt(r2 + 0.0004);
    let dir = d / r;

    // Primary gravity ring (lambda ~ 0.165 m, natural fountain dispersion) + capillary overtone (lambda ~ 0.088 m).
    let atten1 = exp(-r * 1.25) / (1.0 + r * 1.95);
    let k1 = 38.0;
    let w1 = 5.4;
    let ph1 = k1 * r - w1 * t + phase_off;
    let s1 = sin(ph1);
    let c1 = cos(ph1);
    let a1 = 0.0098 * strength * atten1;
    let dh1_dr = a1 * (k1 * c1 - 1.55 * s1);

    let atten2 = exp(-r * 2.05) / (1.0 + r * 2.75);
    let k2 = 71.0;
    let w2 = 10.6;
    let ph2 = k2 * r - w2 * t + phase_off * 1.65 + 1.1;
    let s2 = sin(ph2);
    let c2 = cos(ph2);
    let a2 = 0.0042 * strength * atten2;
    let dh2_dr = a2 * (k2 * c2 - 2.35 * s2);

    let h = a1 * s1 + a2 * s2;
    let dh_dr = dh1_dr + dh2_dr;

    // Frothy aerated plunge core + animated expanding lacy impact foam rings.
    let ang = atan2(d.y, d.x);
    let wobble = 0.022 * sin(ang * 5.0 + t * 3.4 + phase_off)
               + 0.014 * cos(ang * 9.0 - t * 4.9);
    let rw = max(r + wobble, 0.0);
    let core_foam = exp(-rw * rw * 85.0) * 0.94;
    let ring1 = exp(-pow((rw - 0.145) * 14.5, 2.0))
              * (0.48 + 0.44 * sin(k1 * rw * 0.58 - w1 * t * 0.95 + ang * 2.0));
    let ring2 = exp(-pow((rw - 0.265) * 11.5, 2.0))
              * max(0.0, sin(k1 * rw - w1 * t + phase_off)) * 0.36;
    let foam = clamp((core_foam + max(ring1, 0.0) + ring2) * strength, 0.0, 1.35);

    return vec4<f32>(h, dir.x * dh_dr, dir.y * dh_dr, foam);
}

// Multi-directional Gerstner / capillary ambient wave field: returns (height_z, dh_dx, dh_dy).
fn water_gerstner_field(p: vec2<f32>, t: f32) -> vec3<f32> {
    var h = 0.0;
    var gx = 0.0;
    var gy = 0.0;

    let d0 = vec2<f32>(0.866, 0.500);
    let ph0 = dot(p, d0) * 18.0 - t * 4.4;
    h += 0.0024 * sin(ph0);
    let s0 = 0.0024 * 18.0 * cos(ph0);
    gx += d0.x * s0;
    gy += d0.y * s0;

    let d1 = vec2<f32>(-0.574, 0.819);
    let ph1 = dot(p, d1) * 27.0 - t * 5.8 + 1.3;
    h += 0.0016 * sin(ph1);
    let s1 = 0.0016 * 27.0 * cos(ph1);
    gx += d1.x * s1;
    gy += d1.y * s1;

    let d2 = vec2<f32>(0.342, -0.940);
    let ph2 = dot(p, d2) * 44.0 - t * 7.6 + 2.7;
    h += 0.00095 * sin(ph2);
    let s2 = 0.00095 * 44.0 * cos(ph2);
    gx += d2.x * s2;
    gy += d2.y * s2;

    let d3 = vec2<f32>(-0.927, -0.375);
    let ph3 = dot(p, d3) * 72.0 - t * 10.4 + 4.1;
    h += 0.00050 * sin(ph3);
    let s3 = 0.00050 * 72.0 * cos(ph3);
    gx += d3.x * s3;
    gy += d3.y * s3;

    return vec3<f32>(h, gx, gy);
}

// Smooth wall-pinning mask in local XY so basin vertex displacement never clips marble/steel rims.
fn water_basin_wall_damp(p: vec2<f32>, basin_kind: f32) -> f32 {
    if (basin_kind >= 0.5 && basin_kind < 1.5) {
        // Marble stadium fountain (`half_straight_x = 0.98`, inner radius `0.775`).
        let sx = max(abs(p.x) - 0.98, 0.0);
        let r_edge = length(vec2<f32>(sx, p.y));
        return smoothstep(0.775, 0.64, r_edge);
    }
    if (basin_kind >= 1.5 && basin_kind < 2.5) {
        // Circular metal fountain (`r_in = 0.728`, central spire plinth `r = 0.145`).
        let rc = length(p);
        return smoothstep(0.728, 0.61, rc) * smoothstep(0.145, 0.23, rc);
    }
    return 0.40;
}

// Full basin wave state: returns (height_z, dh_dx, dh_dy, foam_energy).
fn eval_fountain_basin_wave(p: vec2<f32>, t: f32, basin_kind: f32, amp_scale: f32) -> vec4<f32> {
    var acc = vec4<f32>(0.0);
    if (basin_kind >= 0.5 && basin_kind < 1.5) {
        // Grand Marble Stadium Fountain: hero center spout + twin flanking wing spouts.
        acc += water_radial_ripple(p, vec2<f32>(0.0, 0.16), t, 0.0, 1.18);
        acc += water_radial_ripple(p, vec2<f32>(-0.98, 0.10), t, 2.09, 0.88);
        acc += water_radial_ripple(p, vec2<f32>(0.98, 0.10), t, 4.19, 0.88);
    } else if (basin_kind >= 1.5 && basin_kind < 2.5) {
        // Circular Metal Hydrological Fountain: 4 descending quadrant cascade impacts.
        acc += water_radial_ripple(p, vec2<f32>(0.36, -0.39), t, 0.0, 0.96);
        acc += water_radial_ripple(p, vec2<f32>(-0.38, -0.38), t, 1.57, 0.92);
        acc += water_radial_ripple(p, vec2<f32>(-0.38, 0.39), t, 3.14, 0.90);
        acc += water_radial_ripple(p, vec2<f32>(0.38, 0.36), t, 4.71, 0.86);
    } else {
        // Elevated helical cascade tray pools.
        acc += water_radial_ripple(p, vec2<f32>(0.0, 0.0), t, 0.6, 0.72);
    }
    let g = water_gerstner_field(p, t);
    acc.x += g.x;
    acc.y += g.y;
    acc.z += g.z;
    let damp = water_basin_wall_damp(p, basin_kind) * amp_scale;
    return vec4<f32>(acc.x * damp, acc.y * (0.45 + 0.55 * damp), acc.z * (0.45 + 0.55 * damp), acc.w);
}

// Multi-directional coastal ocean Gerstner swell + capillary chop field (world XY meters):
// returns (height_z, dh_dx, dh_dy, crest_energy).
fn ocean_gerstner_field(p: vec2<f32>, t: f32) -> vec4<f32> {
    var h = 0.0;
    var gx = 0.0;
    var gy = 0.0;
    var crest = 0.0;

    // Swell 0: gentle broad coastal ocean swell rolling shoreward (lambda ~ 10.5 m)
    let d0 = vec2<f32>(0.788, 0.616);
    let ph0 = dot(p, d0) * 0.60 - t * 1.35;
    h += 0.075 * sin(ph0);
    let s0 = 0.075 * 0.60 * cos(ph0);
    gx += d0.x * s0;
    gy += d0.y * s0;
    crest += max(sin(ph0), 0.0) * 0.40;

    // Swell 1: oblique cross-swell creating Mario Sunshine undulating sunlit diamond facets (lambda ~ 5.8 m)
    let d1 = vec2<f32>(-0.469, 0.883);
    let ph1 = dot(p, d1) * 1.08 - t * 1.85 + 1.1;
    h += 0.044 * sin(ph1);
    let s1 = 0.044 * 1.08 * cos(ph1);
    gx += d1.x * s1;
    gy += d1.y * s1;
    crest += max(sin(ph1), 0.0) * 0.35;

    // Wave 2: crisp wind-driven mid-chop (lambda ~ 2.7 m)
    let d2 = vec2<f32>(0.914, -0.407);
    let ph2 = dot(p, d2) * 2.32 - t * 2.85 + 2.4;
    h += 0.020 * sin(ph2);
    let s2 = 0.020 * 2.32 * cos(ph2);
    gx += d2.x * s2;
    gy += d2.y * s2;
    crest += max(sin(ph2), 0.0) * 0.25;

    // Wave 3: fine sunlit sparkle wavelets (lambda ~ 1.25 m)
    let d3 = vec2<f32>(-0.829, -0.559);
    let ph3 = dot(p, d3) * 5.05 - t * 4.30 + 3.9;
    h += 0.0085 * sin(ph3);
    let s3 = 0.0085 * 5.05 * cos(ph3);
    gx += d3.x * s3;
    gy += d3.y * s3;

    // Wave 4: micro-capillary glinting ripples (lambda ~ 0.58 m)
    let d4 = vec2<f32>(0.292, 0.956);
    let ph4 = dot(p, d4) * 10.8 - t * 6.40 + 0.7;
    h += 0.0032 * sin(ph4);
    let s4 = 0.0032 * 10.8 * cos(ph4);
    gx += d4.x * s4;
    gy += d4.y * s4;

    return vec4<f32>(h, gx, gy, clamp(crest, 0.0, 1.0));
}

@vertex
fn vs_pbr(v: PbrVertexIn) -> PbrVertexOut {
    var out: PbrVertexOut;
    var pos = v.position;
    let t = globals.misc.x;
    let w_mode = draw.uv_scroll_pulse.z;
    if (w_mode < -0.5) {
        if (w_mode > -1.5) {
            // Mode -1: Live 3D displaced basin liquid surface (concentric impact ripples + Gerstner waves).
            let wv = eval_fountain_basin_wave(pos.xy, t, draw.uv_scroll_pulse.x, max(draw.uv_scroll_pulse.y, 0.1));
            pos.z += wv.x;
        } else if (w_mode > -2.5) {
            // Mode -2: Falling parabolic water jet / cascade sheet subtle traveling liquid pulse.
            let flow_speed = max(draw.uv_scroll_pulse.x, 0.5);
            let shimmer_amp = clamp(draw.uv_scroll_pulse.y, 0.0, 0.025);
            let env = sin(clamp(v.uv0.y, 0.0, 1.0) * PI);
            let flutter = sin(v.uv0.y * 16.0 - t * flow_speed * 6.5 + v.uv0.x * 6.2831853) * 0.65
                        + cos(v.uv0.y * 29.0 - t * flow_speed * 10.2 - v.uv0.x * 12.56637) * 0.35;
            pos += v.normal * (shimmer_amp * env * flutter);
        } else if (w_mode > -3.5) {
            // Mode -3: Ballistic splash crown subtle rhythmic burst expansion.
            let env = sin(clamp(v.uv0.y, 0.0, 1.0) * PI);
            let pulse = sin(t * 7.8 + v.uv0.x * 18.849556) * 0.55 + cos(t * 12.4 - v.uv0.x * 31.415927) * 0.45;
            pos += v.normal * (0.008 * env * pulse);
            pos.z += 0.006 * clamp(v.uv0.y, 0.0, 1.0) * sin(t * 9.5 + v.uv0.x * 12.56637);
        } else if (w_mode <= -4.5 && w_mode > -5.5) {
            // Mode -5: Super Mario Sunshine coastal ocean surface swells (damped cleanly near shore UVs).
            let w_probe = (draw.model * vec4<f32>(pos, 1.0)).xyz;
            let ow = ocean_gerstner_field(w_probe.xy, t);
            let amp = clamp(draw.uv_scroll_pulse.y, 0.1, 2.0);
            pos.z += ow.x * amp;
        }
        out.uv0 = v.uv0;
    } else {
        out.uv0 = v.uv0 + draw.uv_scroll_pulse.xy * t;
    }
    let v_flags = u32(max(draw.hemi_sky.w, 0.0) + 0.5);
    // Bit 4 (`16u`, reserved for melee weapons): lore-accurate high-frequency ultrasonic
    // micro-tremor along blade flat (±X), strictly damped to zero across the hand grip (|z| < 0.14m).
    if ((v_flags & 16u) != 0u && w_mode > 4.0) {
        let blade_span = smoothstep(0.14, 0.42, abs(pos.z));
        let tremor = sin(pos.z * 58.0 - t * 42.0) * 0.65
                   + sin(pos.z * 112.0 + t * 76.0) * 0.35;
        pos.x += tremor * 0.00055 * blade_span;
    }
    let world = draw.model * vec4<f32>(pos, 1.0);
    out.clip = globals.view_proj * world;
    out.world_pos = world.xyz;
    let n = pbr_normal_matrix(draw.model) * v.normal;
    let t_vec = (draw.model * vec4<f32>(v.tangent.xyz, 0.0)).xyz;
    let n_len = length(n);
    let t_len = length(t_vec);
    out.world_normal = select(vec3<f32>(0.0, 0.0, 1.0), n / n_len, n_len > 1e-6);
    out.world_tangent = vec4<f32>(
        select(vec3<f32>(1.0, 0.0, 0.0), t_vec / t_len, t_len > 1e-6),
        v.tangent.w
    );
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    out.local_pos = pos;
    return out;
}

@vertex
fn vs_pbr_shadow(v: PbrVertexIn) -> @builtin(position) vec4<f32> {
    let world = draw.model * vec4<f32>(v.position, 1.0);
    return globals.sun_view_proj * world;
}

struct PbrShadowMaskOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv0: vec2<f32>,
};

@vertex
fn vs_pbr_shadow_mask(v: PbrVertexIn) -> PbrShadowMaskOut {
    var out: PbrShadowMaskOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.sun_view_proj * world;
    out.uv0 = v.uv0 + draw.uv_scroll_pulse.xy * globals.misc.x;
    return out;
}

@fragment
fn fs_pbr_shadow_mask(in: PbrShadowMaskOut) {
    let alpha = textureSample(base_color_tex, tex_sampler, in.uv0).a * draw.base_color.a;
    if (draw.emissive_alpha.w >= 0.0 && alpha < draw.emissive_alpha.w) {
        discard;
    }
    if (alpha <= 0.001) {
        discard;
    }
}

// Pass 1 depth-only pre-pass for Hologram PBR meshes (`ColorWrites::empty()`,
// `depth_write_enabled = true`, `CompareFunction::LessEqual`). Preserves alpha-mask cutouts
// (hair, brows, eyelashes) so interior limbs/backfaces never double-blend in Pass 2.
@fragment
fn fs_pbr_hologram_depth(in: PbrVertexOut) -> @location(0) vec4<f32> {
    let alpha = textureSample(base_color_tex, tex_sampler, in.uv0).a * draw.base_color.a;
    if (draw.emissive_alpha.w >= 0.0 && alpha < draw.emissive_alpha.w) {
        discard;
    }
    if (alpha <= 0.001) {
        discard;
    }
    return vec4<f32>(0.0);
}

fn sample_pbr_sun_shadow(world_pos: vec3<f32>, world_normal: vec3<f32>) -> f32 {
    if (globals.misc.w < 0.5 || globals.sun_dir.w <= 0.001) {
        return 1.0;
    }
    let ndl = max(dot(world_normal, globals.sun_dir.xyz), 0.0);
    let normal_offset = mix(0.055, 0.015, ndl);
    let sp = globals.sun_view_proj * vec4<f32>(world_pos + world_normal * normal_offset, 1.0);
    let ndc = sp.xyz / max(sp.w, 1e-5);
    let edge = max(abs(ndc.x), abs(ndc.y));
    if (edge >= 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let bias = max(globals.sun_colour.w, 0.00015) * mix(1.4, 0.55, ndl);
    let depth = ndc.z - bias;
    // 9-tap 3x3 tent-weighted PCF filter matching shader.wgsl
    let step = 1.15 / 2048.0;
    var acc = textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv, depth) * 4.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, 0.0), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, 0.0), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(0.0, step), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(0.0, -step), depth) * 2.0;
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(step, -step), depth);
    acc += textureSampleCompareLevel(sun_shadow_tex, sun_shadow_sampler, uv + vec2<f32>(-step, -step), depth);
    let pcf = acc * 0.0625;
    let fade = 1.0 - smoothstep(0.84, 0.99, edge);
    return mix(1.0, pcf, fade);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

fn ggx_ndf(n_dot_h: f32, a2: f32) -> f32 {
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn smith_ggx_geom(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) * 0.125;
    let gv = n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-5);
    let gl = n_dot_l / max(n_dot_l * (1.0 - k) + k, 1e-5);
    return gv * gl;
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let f = pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
    return f0 + (vec3<f32>(1.0) - f0) * f;
}

fn apply_fog(colour: vec3<f32>, distance: f32) -> vec3<f32> {
    let flags = u32(max(draw.hemi_sky.w, 0.0) + 0.5);
    if (globals.fog.z < 0.5 || (flags & 1u) == 0u) {
        return colour;
    }
    let f = clamp((globals.fog.y - distance) / max(globals.fog.y - globals.fog.x, 1e-6), 0.0, 1.0);
    return mix(globals.fog_colour.rgb, colour, f);
}

fn pbr_hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(q, q.yxz + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z + d * 0.17);
}

fn pbr_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec3<f32>(3.0) - 2.0 * f);
    let nx00 = mix(pbr_hash3(i + vec3<f32>(0.0, 0.0, 0.0)), pbr_hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let nx10 = mix(pbr_hash3(i + vec3<f32>(0.0, 1.0, 0.0)), pbr_hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let nx01 = mix(pbr_hash3(i + vec3<f32>(0.0, 0.0, 1.0)), pbr_hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let nx11 = mix(pbr_hash3(i + vec3<f32>(0.0, 1.0, 1.0)), pbr_hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn pbr_fbm(p: vec3<f32>) -> f32 {
    return pbr_noise3(p) * 0.65 + pbr_noise3(p * 2.13 + vec3<f32>(7.1, 3.4, 5.7)) * 0.35;
}

// Bit 4 (`16u`, reserved for melee weapons): directional brushed/honed anisotropic blade sheen
// plus lore-accurate 3951 BBY ultrasonic standing-wave edge resonance when `uv_scroll_pulse.z > 4.0`.
fn compute_weapon_blade_sheen_and_resonance(
    local_pos: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    n_dot_v: f32,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    ao: f32,
    sky_total: vec3<f32>,
    extra_ambient: vec3<f32>,
) -> vec3<f32> {
    let sheen_strength = draw.uv_scroll_pulse.w;
    if (metallic < 0.50 || sheen_strength < 0.15) {
        return vec3<f32>(0.0);
    }
    // Lengthwise blade tangent (local +Z mapped to world space) for crisp running honed-steel glint.
    let axis_raw = (draw.model * vec4<f32>(0.0, 0.0, 1.0, 0.0)).xyz;
    let axis_proj = axis_raw - n * dot(axis_raw, n);
    let axis_len_sq = dot(axis_proj, axis_proj);
    let t_blade = select(vec3<f32>(0.0, 0.0, 1.0), axis_proj * inverseSqrt(axis_len_sq), axis_len_sq > 1e-8);

    // Dual-key directional anisotropic sheen (overhead/sun + gentle camera-offset key) so honed
    // cutting bevels catch bright liquid-steel highlights even in dim station corridors.
    let key_dir = normalize(select(vec3<f32>(0.35, 0.45, 0.82), globals.sun_dir.xyz, globals.misc.w > 0.5));
    let h1 = normalize(v + key_dir);
    let t_dot_h1 = dot(t_blade, h1);
    let sin_th1 = sqrt(max(1.0 - t_dot_h1 * t_dot_h1, 0.0));
    let aniso_exp = mix(42.0, 9.0, clamp(roughness, 0.10, 0.80));
    let aniso1 = pow(sin_th1, aniso_exp) * max(dot(n, h1), 0.0);

    let key2_dir = normalize(v + vec3<f32>(0.18, -0.14, 0.55));
    let h2 = normalize(v + key2_dir);
    let t_dot_h2 = dot(t_blade, h2);
    let sin_th2 = sqrt(max(1.0 - t_dot_h2 * t_dot_h2, 0.0));
    let aniso2 = pow(sin_th2, aniso_exp * 0.75) * max(dot(n, h2), 0.0);

    // Razor bevel mask: lowest roughness sits on the hollow-ground cutting bevel (0.12..0.22)
    // while fuller & spine sit rougher (0.30..0.44), creating crisp light-catching edge separation.
    let edge_sharpness = smoothstep(0.36, 0.14, roughness);
    let steel_tint = mix(vec3<f32>(0.84, 0.89, 0.96), albedo * 1.15, 0.55);
    let env_drive = max(sky_total + extra_ambient * 0.65, vec3<f32>(0.24, 0.27, 0.32));
    var out_col = steel_tint * env_drive * ((aniso1 * 0.68 + aniso2 * 0.34) * (0.45 + 0.85 * edge_sharpness) * sheen_strength * ao);

    // Crisp cool-steel horizon reflection kick on razor bevels so edges read sharp and dangerous.
    let refl_edge = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), 2.8) * edge_sharpness;
    out_col += steel_tint * env_drive * (refl_edge * 0.28 * sheen_strength * ao);

    // Lore-accurate 3951 BBY ultrasonic vibro-resonance (ONLY when pulse_hz > 4.0 on vibro-blades,
    // vibrocutters, vibroswords, vibro double-blades, force pikes, and Arg'garok!).
    if (draw.uv_scroll_pulse.z > 4.0) {
        let blade_span = smoothstep(0.11, 0.30, abs(local_pos.z));
        let bevel_mask = smoothstep(0.31, 0.14, roughness) * blade_span;
        if (bevel_mask > 0.001) {
            let t_res = globals.misc.x;
            // Multi-harmonic ultrasonic standing-wave interference nodes running along blade edge
            let h_a = sin(local_pos.z * 44.0 - t_res * 26.0);
            let h_b = sin(local_pos.z * 83.0 + t_res * 41.0);
            let h_c = sin(local_pos.z * 142.0 - t_res * 64.0);
            let standing = abs(h_a * 0.54 + h_b * 0.30 + h_c * 0.16);
            let node_glint = smoothstep(0.52, 0.98, standing);
            // High-frequency acoustic micro-shimmer along the cutting bevel (silvery-ice steel-cyan,
            // strictly bloom-safe and grounded — NEVER a cartoon lightsaber glow!).
            let graze = 0.38 + 0.62 * pow(clamp(1.0 - n_dot_v, 0.0, 1.0), 1.9);
            let res_col = vec3<f32>(0.64, 0.86, 1.00);
            let res_intensity = bevel_mask * graze * (0.09 + 0.26 * node_glint) * min(sheen_strength, 1.35);
            out_col += res_col * min(res_intensity, 0.36);
        }
    }
    return out_col;
}

// Polar Plateau (`261tel`) real-time upward-normal snow & frost accumulation helper for `@polar-plateau`.
// Kept self-contained with zero change to `PbrDraw` byte layout until final integration wires
// `polar_snow: vec4<f32>` (`[accum_01, class_code, model_z_ref, frost_rim]`) simultaneously across
// `PbrDrawUniform` (`redeemed_glb.rs`), `DrawUniform` (`gpu.rs`), `shader.wgsl`, and `sun_shadow.rs`.
fn apply_polar_snow(
    albedo: vec3<f32>,
    roughness: f32,
    n_world: vec3<f32>,
    v_world: vec3<f32>,
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    polar_snow: vec4<f32>,
) -> vec4<f32> {
    let accum = clamp(polar_snow.x, 0.0, 1.0);
    if (accum <= 0.001) {
        return vec4<f32>(albedo, roughness);
    }
    let class_code = i32(polar_snow.y + 0.5);
    let feet_z = polar_snow.z;
    let frost_rim = clamp(polar_snow.w, 0.0, 1.0);
    let height_rel = max(world_pos.z - feet_z, 0.0);
    let snow_n = pbr_fbm(local_pos * 18.0 + world_pos * 2.2);
    let flake_n = pbr_noise3(local_pos * 54.0 + vec3<f32>(3.1, 7.4, 1.9));
    let flake_breakup = smoothstep(0.36, 0.74, snow_n * 0.62 + flake_n * 0.38);
    // Bias accumulation onto hair/crown/headgear/shoulders/HK-50 domes while sparing front face/eyes!
    var up_lo = 0.38;
    var up_hi = 0.82;
    var region_mask = 0.90;
    var max_cov = 0.58;
    var flake_floor = 0.22;
    if (class_code == 1) {
        let shoulder_bias = smoothstep(0.88, 1.38, height_rel);
        let boot_cuff = (1.0 - smoothstep(0.05, 0.20, height_rel)) * 0.38;
        region_mask = clamp(0.18 + 1.05 * shoulder_bias + boot_cuff, 0.0, 1.20);
    } else if (class_code == 2) {
        // Head/hair: crisp white powdery snow flecks ON visible dark hair strands; face spared!
        let crown = smoothstep(0.032, 0.095, local_pos.z);
        let back_hair = 1.0 - smoothstep(0.005, 0.058, local_pos.y);
        let front_face = smoothstep(0.015, 0.062, local_pos.y) * (1.0 - smoothstep(0.058, 0.105, local_pos.z));
        let hair_zone = clamp(crown * 0.94 + back_hair * 0.55, 0.0, 1.0) * (1.0 - front_face * 0.98);
        region_mask = 0.06 + 1.18 * hair_zone;
        up_lo = 0.38;
        up_hi = 0.82;
        max_cov = 0.54;
        flake_floor = 0.20;
    } else if (class_code == 3) {
        // Headgear/helmets collect crisp snow caps across top crown
        region_mask = 0.55 + 0.65 * smoothstep(-0.02, 0.06, local_pos.z);
        up_lo = 0.30;
        up_hi = 0.74;
        max_cov = 0.68;
        flake_floor = 0.36;
    } else if (class_code == 4) {
        // HK-50 droid chassis dome, shoulders, collar plates
        region_mask = 0.42 + 0.94 * smoothstep(0.84, 1.44, height_rel);
        up_lo = 0.30;
        up_hi = 0.72;
        max_cov = 0.78;
        flake_floor = 0.48;
    } else {
        up_lo = 0.34;
        up_hi = 0.76;
        max_cov = 0.72;
        flake_floor = 0.42;
    }
    let up = smoothstep(up_lo, up_hi, n_world.z + (snow_n - 0.5) * 0.22);
    let breakup_w = flake_floor + (1.0 - flake_floor) * flake_breakup;
    let snow_cov = clamp(up * accum * region_mask * breakup_w, 0.0, max_cov);
    // Linear powdery snow albedo (bloom-safe sRGB ~[0.78, 0.83, 0.86] -> linear ~[0.58, 0.66, 0.74]).
    let snow_alb = vec3<f32>(0.58, 0.66, 0.74) * (0.92 + 0.12 * flake_n);
    let ndv = max(dot(n_world, v_world), 0.0);
    let frost = pow(clamp(1.0 - ndv, 0.0, 1.0), 3.6) * smoothstep(-0.20, 0.65, n_world.z) * frost_rim * accum * 0.16;
    let out_alb = mix(albedo, snow_alb, snow_cov) + vec3<f32>(0.32, 0.54, 0.78) * frost;
    let out_rough = mix(roughness, 0.82 - 0.14 * flake_n, snow_cov);
    return vec4<f32>(clamp(out_alb, vec3<f32>(0.0), vec3<f32>(0.80)), clamp(out_rough, 0.12, 0.95));
}

@fragment
fn fs_pbr(in: PbrVertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    // Hoist all implicit-derivative texture samples into uniform control flow before any
    // non-uniform `discard` or per-fragment branch (strict WGSL/WebGPU uniformity compliance).
    // Uniform-gate optional maps (`occlusion_tex`, `emissive_tex`, `normal_tex`) so draws with
    // zero factor/strength skip wasted texture bandwidth & sRGB power math (~95% skip emissive).
    let base_sample = textureSample(base_color_tex, tex_sampler, in.uv0);
    let mr_sample = textureSample(metallic_roughness_tex, tex_sampler, in.uv0);
    var occ_sample = 1.0;
    if (draw.pbr_params.w > 0.001) {
        occ_sample = textureSample(occlusion_tex, tex_sampler, in.uv0).r;
    }
    let has_emissive = max(draw.emissive_alpha.r, max(draw.emissive_alpha.g, draw.emissive_alpha.b)) > 0.001;
    var emissive_sample = vec3<f32>(0.0);
    if (has_emissive) {
        emissive_sample = srgb_to_linear(textureSample(emissive_tex, tex_sampler, in.uv0).rgb);
    }
    let has_normal_map = draw.pbr_params.z > 0.001;
    var nm_sample = vec3<f32>(0.5, 0.5, 1.0);
    if (has_normal_map) {
        nm_sample = textureSample(normal_tex, tex_sampler, in.uv0).xyz;
    }

    let alpha = base_sample.a * draw.base_color.a;
    if (draw.emissive_alpha.w >= 0.0 && alpha < draw.emissive_alpha.w) {
        discard;
    }
    if (alpha <= 0.001) {
        discard;
    }

    // ------------------------------------------------------------------------
    // Native KOTOR II Cyan Scanline Fresnel Hologram Path (bit 6 = `64u` in `hemi_sky.w`).
    // Drawn in Pass 2 after `fs_pbr_hologram_depth` with `ONE, SRC_ALPHA` (or `SRC_ALPHA, ONE`
    // in Force Sight), preserving crisp alpha-mask hair/brows/lashes and zero double-blending.
    // ------------------------------------------------------------------------
    let flags_holo = u32(max(draw.hemi_sky.w, 0.0) + 0.5);
    if ((flags_holo & 64u) != 0u) {
        let ng_len_sq_h = dot(in.world_normal, in.world_normal);
        var n_h = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(ng_len_sq_h), ng_len_sq_h > 1e-10);
        if (!front_facing) {
            n_h = -n_h;
        }
        if (has_normal_map) {
            let t_raw_h = in.world_tangent.xyz - n_h * dot(in.world_tangent.xyz, n_h);
            let t_len_sq_h = dot(t_raw_h, t_raw_h);
            if (t_len_sq_h > 1e-6) {
                let t_h = t_raw_h * inverseSqrt(t_len_sq_h);
                let b_h = cross(n_h, t_h) * select(1.0, -1.0, in.world_tangent.w < 0.0);
                let nm_h = nm_sample * 2.0 - vec3<f32>(1.0);
                var ts_h = vec3<f32>(nm_h.xy * draw.pbr_params.z, nm_h.z);
                let xy2_h = dot(ts_h.xy, ts_h.xy);
                if (ts_h.z <= 0.0 && xy2_h < 1.0) {
                    ts_h.z = sqrt(max(1.0 - xy2_h, 0.0));
                }
                let ts_len_sq_h = dot(ts_h, ts_h);
                let ts_nh = select(vec3<f32>(0.0, 0.0, 1.0), ts_h * inverseSqrt(ts_len_sq_h), ts_len_sq_h > 1e-10);
                let wn_h = t_h * ts_nh.x + b_h * ts_nh.y + n_h * ts_nh.z;
                let wn_len_sq_h = dot(wn_h, wn_h);
                n_h = select(n_h, wn_h * inverseSqrt(wn_len_sq_h), wn_len_sq_h > 1e-10);
            }
        }

        let to_cam_h = globals.camera.xyz - in.world_pos;
        let cam_len_sq_h = dot(to_cam_h, to_cam_h);
        let v_h = select(vec3<f32>(0.0, 0.0, 1.0), to_cam_h * inverseSqrt(cam_len_sq_h), cam_len_sq_h > 1e-10);
        let ndv_h = max(dot(n_h, v_h), 0.0);
        let fresnel_h = pow(clamp(1.0 - ndv_h, 0.0, 1.0), 2.2);

        // Luminance from base albedo + subtle camera-key and upward projector NdotL shading so
        // eyes, cheekbones, brows, and uniform details remain crisp and readable.
        let albedo_srgb_h = clamp(
            base_sample.rgb * linear_to_srgb(max(draw.base_color.rgb, vec3<f32>(0.0))),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let luma_h = dot(albedo_srgb_h, vec3<f32>(0.299, 0.587, 0.114));
        let emis_luma_h = select(
            0.0,
            dot(
                linear_to_srgb(emissive_sample * max(draw.emissive_alpha.rgb, vec3<f32>(0.0))),
                vec3<f32>(0.299, 0.587, 0.114),
            ) * 0.25,
            has_emissive,
        );
        let key_dir_h = normalize(v_h + vec3<f32>(0.18, 0.14, 0.42));
        let ndl_key_h = max(dot(n_h, key_dir_h), 0.0);
        let proj_up_h = clamp(-n_h.z * 0.5 + 0.5, 0.0, 1.0);
        let shade_h = clamp(0.32 + 0.46 * ndl_key_h + 0.14 * proj_up_h, 0.25, 1.0);
        let detail_h = clamp((0.18 + 0.82 * luma_h) * shade_h + emis_luma_h, 0.12, 1.0);

        // World-space vertical (+Z) animated horizontal scanlines + slow interference drift +
        // subtle non-strobing projector micro-flicker (~4.5% modulation).
        let t_h = globals.misc.x;
        let fine_wave_h = 0.5 + 0.5 * sin(in.world_pos.z * 260.0 - t_h * 7.2);
        let fine_scan_h = mix(0.76, 1.14, fine_wave_h * fine_wave_h);
        let drift_band_h = 0.5 + 0.5 * sin(in.world_pos.z * 14.0 - t_h * 2.1);
        let band_boost_h = 0.94 + 0.14 * pow(drift_band_h, 3.0);
        let flicker_h = 1.0 + 0.026 * sin(t_h * 13.7) + 0.019 * sin(t_h * 23.3 + 1.4);
        let scan_mod_h = fine_scan_h * band_boost_h * flicker_h;

        // Authentic KOTOR II holographic cyan palette with hue-preserving peak cap <= 0.70 so
        // `holo_rgb + holo_trans * bg` stays vivid over dark rooms and unclipped over bright walls.
        let holo_core = vec3<f32>(0.18, 0.78, 1.0);
        let holo_rim = vec3<f32>(0.55, 0.95, 1.0);
        var holo_rgb = (holo_core * (0.18 + 0.56 * detail_h) + holo_rim * (fresnel_h * 0.42)) * scan_mod_h;
        let holo_peak = max(holo_rgb.r, max(holo_rgb.g, holo_rgb.b));
        if (holo_peak > 0.70) {
            holo_rgb *= (0.70 / holo_peak);
        }

        // Hologram density (0 = open center/trough, 1 = dense Fresnel rim/scanline crest);
        // respects per-instance `gob.alpha` / blend alpha for seamless holocall materialize/fade.
        let holo_density = clamp(fresnel_h * 0.55 + fine_wave_h * 0.35 + drift_band_h * 0.10, 0.0, 1.0);
        let holo_fade = clamp(alpha, 0.0, 1.0);

        if (globals.misc.z > 0.5) {
            // Force Sight (`SRC_ALPHA, ONE`): apply alignment highlight smoothly or monochrome luminance.
            let sight_scan = clamp(0.78 + 0.28 * fine_wave_h, 0.72, 1.08) * flicker_h;
            let sight_alpha = clamp(mix(0.52, 0.76, holo_density) * 0.75 * holo_fade, 0.0, 0.76);
            if ((flags_holo & 32u) != 0u) {
                let sig_intensity = clamp(luma_h * 0.55 + draw.sight_highlight.a * 0.65 + fresnel_h * 0.35, 0.0, 1.0);
                var sig_rgb = draw.sight_highlight.rgb * (sig_intensity * sight_scan);
                let sig_peak = max(sig_rgb.r, max(sig_rgb.g, sig_rgb.b));
                if (sig_peak > 0.72) {
                    sig_rgb *= (0.72 / sig_peak);
                }
                return vec4<f32>(sig_rgb, sight_alpha);
            }
            let mono_luma = clamp((0.18 + 0.52 * detail_h + 0.30 * fresnel_h) * sight_scan, 0.0, 0.72);
            return vec4<f32>(vec3<f32>(mono_luma), sight_alpha);
        }

        // Standard KOTOR II hologram blend (`ONE, SRC_ALPHA`): `out.rgb + out.a * bg`.
        // `out.a` is background transmittance (`1 - opacity`) matching vanilla Holotex density:
        // 0.24..0.48 background show-through (52%..76% opacity), fading to 1.0 when `gob.alpha -> 0`.
        let holo_trans = mix(0.48, 0.24, holo_density);
        let out_holo_rgb = holo_rgb * holo_fade;
        let out_holo_alpha = mix(1.0, holo_trans, holo_fade);
        return vec4<f32>(out_holo_rgb, out_holo_alpha);
    }

    // ------------------------------------------------------------------------
    // Stage 0 PBR Skybox Background Path (bit 7 = `128u` in `hemi_sky.w`).
    // Drawn at Stage 0 (`depth_write_enabled = false`) BEFORE Stage 1 rooms & cockpit glass.
    // 100% unfogged, 100% unshadowed, zero hemisphere crushing or ground-contact AO; prefers
    // authored emissive radiance when present (e.g. `pr_tel_ascent_sky.glb`) else unlit albedo.
    // ------------------------------------------------------------------------
    if ((flags_holo & 128u) != 0u) {
        var sky_lin = srgb_to_linear(base_sample.rgb) * max(draw.base_color.rgb, vec3<f32>(0.0));
        if (has_emissive) {
            let sky_boost = select(1.0, draw.uv_scroll_pulse.w, draw.uv_scroll_pulse.w > 0.0);
            sky_lin = emissive_sample * max(draw.emissive_alpha.rgb, vec3<f32>(0.0)) * sky_boost;
        }
        var sky_rgb = linear_to_srgb(sky_lin);
        if (globals.misc.z > 0.5) {
            let luma_sky = dot(sky_rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65;
            sky_rgb = vec3<f32>(luma_sky);
        }
        return vec4<f32>(sky_rgb, alpha);
    }

    // ------------------------------------------------------------------------
    // Dedicated Liquid-Physics Path (strictly uniform-gated on `draw.uv_scroll_pulse.z < -0.5`;
    // zero cost or change to any non-water PBR!).
    //   Mode -1 (-1.5..-0.5): Fountain basin surface (concentric ripples + Gerstner + Fresnel + Beer-Lambert + caustics + foam)
    //   Mode -2 (-2.5..-1.5): Parabolic falling water jets & cascade sheets (gravity-accelerated turbulent flow)
    //   Mode -3 (-3.5..-2.5): Ballistic splash crowns & rising sparkling droplets
    //   Mode -4 (-4.5..-3.5): Submerged fountain stone/pebbles with live chromatic Voronoi caustics (continues into PBR below)
    //   Mode -5 (-5.5..-4.5): Super Mario Sunshine coastal ocean water (turquoise -> cerulean -> deep sapphire, sparkles, surf foam)
    //   Mode -6 (<= -5.5)   : Coastal seabed / wet rock / beach sand with world-space chromatic Voronoi caustics (continues below)
    // ------------------------------------------------------------------------
    let w_mode = draw.uv_scroll_pulse.z;
    if ((w_mode < -0.5 && w_mode > -3.5) || (w_mode <= -4.5 && w_mode > -5.5)) {
        let t = globals.misc.x;
        let to_cam_w = globals.camera.xyz - in.world_pos;
        let cam_len_sq_w = dot(to_cam_w, to_cam_w);
        let v_w = select(vec3<f32>(0.0, 0.0, 1.0), to_cam_w * inverseSqrt(cam_len_sq_w), cam_len_sq_w > 1e-10);
        let ng_sq_w = dot(in.world_normal, in.world_normal);
        var ng_w = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(ng_sq_w), ng_sq_w > 1e-10);
        if (!front_facing) {
            ng_w = -ng_w;
        }
        let ib_w = clamp(globals.hemi_ground.w, 0.0, 1.0);
        let sun_en_w = globals.misc.w > 0.5;
        var plan_sky_w = vec3<f32>(0.0);
        var plan_gnd_w = vec3<f32>(0.0);
        if (sun_en_w) {
            let ps_w = select(0.35, 0.24, ib_w > 0.001);
            plan_sky_w = srgb_to_linear(globals.hemi_sky.rgb) * ps_w;
            plan_gnd_w = srgb_to_linear(globals.hemi_ground.rgb) * ps_w;
        }
        let sky_col_w = draw.hemi_sky.rgb + plan_sky_w;
        let gnd_col_w = draw.hemi_ground.rgb + plan_gnd_w;
        let light_count_w = i32(draw.ambient_info.w + 0.5);
        let atten_scale_w = 1.0 / (1.0 + ib_w * 0.85);
        let pt_boost_w = 1.0 + ib_w * 0.34;
        let has_sun_w = sun_en_w && max(globals.sun_colour.r, max(globals.sun_colour.g, globals.sun_colour.b)) > 0.001;
        let sun_lin_w = select(vec3<f32>(0.0), srgb_to_linear(globals.sun_colour.rgb), has_sun_w);

        var water_lin = vec3<f32>(0.0);
        var out_alpha = alpha;

        if (w_mode > -1.5) {
            // === MODE -1: BASIN WATER SURFACE ===
            let basin_kind = draw.uv_scroll_pulse.x;
            let amp_scale = max(draw.uv_scroll_pulse.y, 0.15);
            let depth_scale = max(draw.uv_scroll_pulse.w, 0.25);
            let p_xy = in.local_pos.xy;

            // Evaluate analytic concentric ripples + multi-directional Gerstner waves + micro-capillary detail.
            let wv = eval_fountain_basin_wave(p_xy, t, basin_kind, amp_scale);
            let micro_n1 = pbr_noise3(vec3<f32>(p_xy * 26.0 + vec2<f32>(t * 1.4, -t * 1.1), t * 1.8));
            let micro_n2 = pbr_noise3(vec3<f32>(p_xy * 26.0 + vec2<f32>(0.15 + t * 1.4, -t * 1.1), t * 1.8));
            let micro_n3 = pbr_noise3(vec3<f32>(p_xy * 26.0 + vec2<f32>(t * 1.4, 0.15 - t * 1.1), t * 1.8));
            let mgx = (micro_n2 - micro_n1) * 0.16;
            let mgy = (micro_n3 - micro_n1) * 0.16;

            // Crisp analytic ripple curvature catching overhead highlights & reflections!
            let n_loc = normalize(vec3<f32>(-(wv.y * 1.85 + mgx), -(wv.z * 1.85 + mgy), 1.0));
            let nw_raw = pbr_normal_matrix(draw.model) * n_loc;
            let nw_sq = dot(nw_raw, nw_raw);
            let n_w = select(vec3<f32>(0.0, 0.0, 1.0), nw_raw * inverseSqrt(nw_sq), nw_sq > 1e-10);
            let ndv = max(dot(n_w, v_w), 0.001);

            // Physical water Schlick Fresnel (IOR 1.333 -> F0 = 0.02).
            let fres_w = 0.02 + 0.98 * pow(clamp(1.0 - ndv, 0.0, 1.0), 5.0);

            // Baked depth mask from occlusion channel (0 = shallow basin rim, 1 = deep open pool).
            let depth01 = clamp(occ_sample, 0.0, 1.0);
            let optical_depth = (0.12 + 1.05 * depth01) * depth_scale;
            // Rich jewel-like Beer-Lambert exponential absorption: turquoise shallows -> deep cerulean-teal core.
            let beer_t = exp(-optical_depth * vec3<f32>(2.90, 0.62, 0.30));
            let shallow_col = vec3<f32>(0.055, 0.42, 0.50);
            let deep_col = vec3<f32>(0.009, 0.115, 0.245);
            var body_col = mix(deep_col, shallow_col, clamp(beer_t.g * 0.88, 0.0, 1.0));

            // Dual-layer chromatic Voronoi caustics shimmering in the refracted volume + crest subsurface emerald glow.
            let refr_p = p_xy + n_loc.xy * 0.14;
            let caust = water_caustics_rgb(refr_p, t);
            let crest_sss = pow(clamp(wv.x * 85.0 + 0.30, 0.0, 1.0), 2.0) * 0.28;
            let volume_light = (sky_col_w + gnd_col_w) * 0.62 + vec3<f32>(0.14, 0.24, 0.30);
            body_col = body_col * volume_light
                     + caust * vec3<f32>(0.24, 0.68, 0.80) * (0.34 + 0.48 * depth01)
                     + vec3<f32>(0.04, 0.38, 0.48) * crest_sss;

            // Frothy bubbly impact foam rings + subtle capillary rim meniscus.
            let bubble_f = pbr_fbm(vec3<f32>(p_xy * 21.0 - n_loc.xy * 1.1, t * 2.2));
            let bubble_hi = pbr_noise3(vec3<f32>(p_xy * 46.0, t * 3.5));
            let lacy = smoothstep(0.32, 0.78, bubble_f * 0.62 + bubble_hi * 0.38);
            let impact_foam = clamp(wv.w * (0.50 + 0.80 * lacy), 0.0, 1.0);
            let rim_meniscus = smoothstep(0.20, 0.02, depth01) * (0.16 + 0.28 * lacy);
            let foam = clamp(impact_foam + rim_meniscus * 0.42, 0.0, 1.0);

            // Razor-crisp mirror-smooth GGX specular highlights from all scene lights + overhead room fixtures!
            let w_rough = mix(0.032, 0.44, foam);
            let a_w = w_rough * w_rough;
            let a2_w = max(a_w * a_w, 1e-5);
            let f0_w = vec3<f32>(0.02);
            var spec_acc = vec3<f32>(0.0);
            var foam_diff = vec3<f32>(0.0);
            var extra_amb_w = vec3<f32>(0.0);

            for (var i = 0; i < 6; i++) {
                if (i >= light_count_w) {
                    break;
                }
                let light = draw.lights[i];
                let to_l = light.position.xyz - in.world_pos;
                let d2 = dot(to_l, to_l);
                let l = to_l * inverseSqrt(max(d2, 1e-12));
                let is_sun_l = light.diffuse.w > 0.5;
                let atten = select(1.0 / (1.0 + light.position.w * atten_scale_w * d2), 1.0, is_sun_l);
                extra_amb_w += light.ambient.rgb * atten;
                let rad = light.diffuse.rgb * atten * select(pt_boost_w, 1.0, is_sun_l);
                let ndl = max(dot(n_w, l), 0.0);
                if (ndl > 0.0) {
                    let h_raw = v_w + l;
                    let h = select(n_w, h_raw * inverseSqrt(max(dot(h_raw, h_raw), 1e-10)), dot(h_raw, h_raw) > 1e-10);
                    let ndh = max(dot(n_w, h), 0.0);
                    let hdv = max(dot(h, v_w), 0.0);
                    let ndf = ggx_ndf(ndh, a2_w);
                    let geom = smith_ggx_geom(ndv, ndl, w_rough);
                    let fres_l = fresnel_schlick(hdv, f0_w);
                    spec_acc += ((ndf * geom * fres_l) / max(4.0 * ndv * ndl, 1e-4)) * rad * ndl * (3.4 * (1.0 - foam * 0.65));
                    foam_diff += rad * ndl;
                }
            }
            if (has_sun_w) {
                let l_s = globals.sun_dir.xyz;
                let ndl_s = max(dot(n_w, l_s), 0.0);
                if (ndl_s > 0.0) {
                    let h_raw = v_w + l_s;
                    let h = select(n_w, h_raw * inverseSqrt(max(dot(h_raw, h_raw), 1e-10)), dot(h_raw, h_raw) > 1e-10);
                    let ndh = max(dot(n_w, h), 0.0);
                    let hdv = max(dot(h, v_w), 0.0);
                    let ndf = ggx_ndf(ndh, a2_w);
                    let geom = smith_ggx_geom(ndv, ndl_s, w_rough);
                    let fres_s = fresnel_schlick(hdv, f0_w);
                    let key_g = select(0.75, 0.55, ib_w > 0.001);
                    spec_acc += ((ndf * geom * fres_s) / max(4.0 * ndv * ndl_s, 1e-4)) * sun_lin_w * (key_g * ndl_s * 3.2 * (1.0 - foam * 0.65));
                    foam_diff += sun_lin_w * (key_g * ndl_s);
                }
            }

            // Crisp architectural skylight / atrium reflection + sparkling wave-crest mirror glints!
            let refl = reflect(-v_w, n_w);
            let sky_t = smoothstep(-0.18, 0.58, refl.z);
            // High-contrast overhead atrium skylight strips & zenith glare lobes so curved concentric ripples gleam!
            let glint_dir_a = normalize(vec3<f32>(0.32, 0.42, 0.85));
            let glint_dir_b = normalize(vec3<f32>(-0.40, -0.28, 0.87));
            let crest_glint = pow(max(dot(refl, glint_dir_a), 0.0), 34.0) * 1.15
                            + pow(max(dot(refl, glint_dir_b), 0.0), 28.0) * 0.85;
            let skylight_ribs = pow(clamp(0.5 + 0.5 * cos(refl.x * 11.0 + refl.y * 6.0), 0.0, 1.0), 10.0)
                              * smoothstep(0.22, 0.78, refl.z) * 0.55;
            let refl_base = mix(
                vec3<f32>(0.02, 0.07, 0.12) + gnd_col_w * 0.30,
                sky_col_w * 1.25 + extra_amb_w * 0.60 + vec3<f32>(0.14, 0.28, 0.38),
                sky_t
            );
            let refl_col = refl_base + vec3<f32>(0.78, 0.94, 1.00) * (skylight_ribs + crest_glint * 0.85);
            // Add crisp directional specular sparkles directly onto grazing ripple slopes
            spec_acc += vec3<f32>(0.82, 0.96, 1.00) * (crest_glint * 0.42 * (1.0 - foam * 0.80));

            // Combine deep crystal-clear underwater body + Fresnel mirror reflection + crisp specular glints.
            let refl_weight = clamp(fres_w * 1.28 + 0.05, 0.0, 0.94) * (1.0 - foam * 0.72);
            let clear_water = mix(body_col, refl_col, refl_weight) + spec_acc;

            // Frothy white-cyan aerated foam shading.
            let foam_albedo = vec3<f32>(0.80, 0.90, 0.94);
            let foam_lit = foam_albedo * (sky_col_w * 0.82 + gnd_col_w * 0.30 + extra_amb_w * 0.60 + foam_diff * 0.52 + vec3<f32>(0.18, 0.23, 0.27));
            water_lin = mix(clear_water, foam_lit, foam);

            // Physical alpha: crystal-clear looking down over caustic-lit pebbles, gleaming at grazing angles, frothy at plunges!
            let spec_luma = clamp(max(spec_acc.r, max(spec_acc.g, spec_acc.b)), 0.0, 1.0);
            let edge_feather = smoothstep(0.0, 0.06, depth01);
            out_alpha = clamp((0.23 + 0.22 * depth01 * min(depth_scale, 1.15) + 0.66 * fres_w + 0.48 * spec_luma) * (0.65 + 0.35 * edge_feather) + foam * 0.60, 0.16, 0.94);
        } else if (w_mode > -2.5) {
            // === MODE -2: PARABOLIC FALLING WATER JETS & CASCADE SHEETS ===
            // U = circumference / cross-width [0..1], V = normalized gravity fall progress (0 = nozzle, 1 = pool impact).
            let flow_speed = max(draw.uv_scroll_pulse.x, 0.8);
            let aero_gain = max(draw.uv_scroll_pulse.w, 0.6);
            let u = in.uv0.x;
            let v_fall = clamp(in.uv0.y, 0.0, 1.0);

            // Periodic azimuthal coordinates prevent ANY seam along cylindrical jet tubes!
            let ang = u * 6.2831853;
            let cu = cos(ang);
            let su = sin(ang);
            // Gravity acceleration stretches streaks longer as v_fall approaches 1.0!
            let v_accel = v_fall * (1.22 - 0.32 * v_fall);
            let s_fast = v_accel * 5.2 - t * flow_speed * 2.55;
            let s_med = v_accel * 9.4 - t * flow_speed * 3.80;
            let s_fine = v_accel * 16.5 - t * flow_speed * 5.60;

            let n_core = pbr_fbm(vec3<f32>(cu * 2.6, su * 2.6, s_fast));
            let n_rib = pbr_fbm(vec3<f32>(cu * 5.2 + 3.1, su * 5.2 - 1.7, s_med));
            let n_spray = pbr_noise3(vec3<f32>(cu * 9.0 + 7.2, su * 9.0 + 2.5, s_fine));

            // High-contrast rushing liquid ribbons (clear glassy cyan gaps between sparkling white-water threads!)
            let streak_a = smoothstep(0.36, 0.80, n_core * 0.52 + n_rib * 0.48);
            let streak_b = smoothstep(0.50, 0.86, n_rib * 0.48 + n_spray * 0.52);
            let lip_glint = exp(-v_fall * v_fall * 24.0) * 0.42;
            let plunge_aeration = smoothstep(0.52, 0.96, v_fall) * 0.72;
            let foam_j = clamp((streak_b * 0.72 + plunge_aeration * (0.50 + 0.50 * streak_a) + lip_glint * 0.45) * aero_gain, 0.0, 1.0);

            // Flowing normal perturbation in tangent space for glossy liquid ripples along the falling column!
            let t_raw_j = in.world_tangent.xyz - ng_w * dot(in.world_tangent.xyz, ng_w);
            let t_sq_j = dot(t_raw_j, t_raw_j);
            var n_j = ng_w;
            if (t_sq_j > 1e-6) {
                let tj = t_raw_j * inverseSqrt(t_sq_j);
                let bj = cross(ng_w, tj) * select(1.0, -1.0, in.world_tangent.w < 0.0);
                let du = (n_rib - 0.5) * 0.68 + (n_spray - 0.5) * 0.30;
                let dv = (n_core - 0.5) * 0.54 + (n_spray - 0.5) * 0.24;
                n_j = normalize(ng_w + tj * du + bj * dv);
            }
            let ndv_j = max(dot(n_j, v_w), 0.001);
            let fres_j = 0.02 + 0.98 * pow(clamp(1.0 - ndv_j, 0.0, 1.0), 3.2);

            // Glossy specular catch from overhead room lights + sun + skylight glint!
            var spec_j = vec3<f32>(0.0);
            var diff_j = vec3<f32>(0.0);
            let r_j = mix(0.042, 0.34, foam_j);
            let a2_j = max(r_j * r_j * r_j * r_j, 1e-5);
            for (var i = 0; i < 6; i++) {
                if (i >= light_count_w) {
                    break;
                }
                let light = draw.lights[i];
                let to_l = light.position.xyz - in.world_pos;
                let d2 = dot(to_l, to_l);
                let l = to_l * inverseSqrt(max(d2, 1e-12));
                let is_sun_l = light.diffuse.w > 0.5;
                let atten = select(1.0 / (1.0 + light.position.w * atten_scale_w * d2), 1.0, is_sun_l);
                let rad = light.diffuse.rgb * atten * select(pt_boost_w, 1.0, is_sun_l);
                let ndl = max(dot(n_j, l), 0.0);
                let wrap_l = max(dot(n_j, l) * 0.6 + 0.4, 0.0);
                diff_j += rad * wrap_l;
                if (ndl > 0.0) {
                    let h = normalize(v_w + l);
                    let ndh = max(dot(n_j, h), 0.0);
                    let hdv = max(dot(h, v_w), 0.0);
                    let ndf = ggx_ndf(ndh, a2_j);
                    let geom = smith_ggx_geom(ndv_j, ndl, r_j);
                    let fres_l = fresnel_schlick(hdv, vec3<f32>(0.02));
                    spec_j += ((ndf * geom * fres_l) / max(4.0 * ndv_j * ndl, 1e-4)) * rad * ndl * 2.8;
                }
            }
            if (has_sun_w) {
                let l_s = globals.sun_dir.xyz;
                let ndl_s = max(dot(n_j, l_s), 0.0);
                diff_j += sun_lin_w * (0.35 * max(dot(n_j, l_s) * 0.6 + 0.4, 0.0));
                if (ndl_s > 0.0) {
                    let h = normalize(v_w + l_s);
                    let ndh = max(dot(n_j, h), 0.0);
                    let hdv = max(dot(h, v_w), 0.0);
                    let ndf = ggx_ndf(ndh, a2_j);
                    let geom = smith_ggx_geom(ndv_j, ndl_s, r_j);
                    let fres_s = fresnel_schlick(hdv, vec3<f32>(0.02));
                    spec_j += ((ndf * geom * fres_s) / max(4.0 * ndv_j * ndl_s, 1e-4)) * sun_lin_w * (0.60 * ndl_s * 2.5);
                }
            }
            let refl_j = reflect(-v_w, n_j);
            let sky_glint_j = pow(clamp(refl_j.z, 0.0, 1.0), 16.0) * (0.55 + 0.45 * streak_a);

            let env_j = sky_col_w * 0.90 + gnd_col_w * 0.30 + diff_j * 0.42 + vec3<f32>(0.18, 0.25, 0.30);
            let liquid_core = vec3<f32>(0.06, 0.44, 0.58) * env_j;
            let aerated_white = vec3<f32>(0.86, 0.94, 0.98) * env_j;
            let edge_sheen = vec3<f32>(0.76, 0.94, 1.00) * (fres_j * (0.95 + 0.55 * streak_a) + sky_glint_j * 0.65);
            water_lin = mix(liquid_core, aerated_white, foam_j * 0.86) + edge_sheen + spec_j;

            // Glassy transparent core with vivid rushing ribbons & bright curved Fresnel rim!
            let end_fade = smoothstep(1.0, 0.88, v_fall) * smoothstep(0.0, 0.035, v_fall);
            let base_j_alpha = 0.20 + 0.40 * streak_a + 0.42 * foam_j + 0.52 * fres_j + 0.25 * sky_glint_j;
            out_alpha = clamp(base_j_alpha * end_fade * base_sample.a, 0.0, 0.94);
            if (out_alpha <= 0.008) {
                discard;
            }
        } else if (w_mode > -3.5) {
            // === MODE -3: BALLISTIC SPLASH CROWN & RISING SPARKLING DROPLETS ===
            // U = azimuth [0..1], V = vertical height [0..1] along curved splash cone.
            let u = in.uv0.x;
            let vh = clamp(in.uv0.y, 0.0, 1.0);
            let ang = u * 6.2831853;
            let cu = cos(ang);
            let su = sin(ang);

            // Base frothy aerated splash collar pulsing around the impact zone (vh = 0..0.38).
            let collar_n = pbr_fbm(vec3<f32>(cu * 4.2, su * 4.2, vh * 5.0 - t * 4.8));
            let collar = smoothstep(0.44, 0.04, vh) * smoothstep(0.0, 0.08, vh) * smoothstep(0.28, 0.78, collar_n);

            // Two staggered rings of ballistic droplets rising & falling along z(tau) = 4*tau*(1-tau)!
            var drops = 0.0;
            let segs_a = 14.0;
            let cell_a = floor(u * segs_a);
            let fu_a = fract(u * segs_a) - 0.5;
            let rnd_a = water_hash22(vec2<f32>(cell_a, 1.37));
            let tau_a = fract(t * (1.75 + 0.65 * rnd_a.x) + rnd_a.y);
            let v_ball_a = 0.14 + 0.78 * (4.0 * tau_a * (1.0 - tau_a));
            let d_a = length(vec2<f32>(fu_a * 1.45, (vh - v_ball_a) * 4.8));
            drops += smoothstep(0.32, 0.06, d_a) * sin(tau_a * PI);

            let segs_b = 22.0;
            let cell_b = floor(fract(u + 0.37) * segs_b);
            let fu_b = fract(fract(u + 0.37) * segs_b) - 0.5;
            let rnd_b = water_hash22(vec2<f32>(cell_b, 5.91));
            let tau_b = fract(t * (2.35 + 0.75 * rnd_b.x) + rnd_b.y);
            let v_ball_b = 0.10 + 0.84 * (4.0 * tau_b * (1.0 - tau_b));
            let d_b = length(vec2<f32>(fu_b * 1.65, (vh - v_ball_b) * 5.6));
            drops += smoothstep(0.26, 0.05, d_b) * sin(tau_b * PI) * 0.92;

            // Soft aerated mist halo rising gently at low height.
            let mist_n = pbr_noise3(vec3<f32>(cu * 2.5, su * 2.5, vh * 2.8 - t * 2.4));
            let mist = smoothstep(0.75, 0.12, vh) * smoothstep(0.0, 0.14, vh) * mist_n * 0.24;

            let splash_mask = clamp(collar * 0.78 + drops * 1.05 + mist, 0.0, 1.0) * smoothstep(1.0, 0.82, vh);
            if (splash_mask <= 0.015) {
                discard;
            }
            let env_s = sky_col_w * 0.95 + gnd_col_w * 0.30 + vec3<f32>(0.34, 0.42, 0.46);
            let sparkle = clamp(drops * 0.55, 0.0, 0.65);
            water_lin = vec3<f32>(0.74, 0.88, 0.94) * env_s + vec3<f32>(0.55, 0.72, 0.80) * sparkle;
            out_alpha = clamp(splash_mask * 0.86, 0.0, 0.90);
        } else if (w_mode <= -4.5 && w_mode > -5.5) {
            // === MODE -5: SUPER MARIO SUNSHINE COASTAL OCEAN SURFACE (PBR GLB WATER) ===
            let depth01 = clamp(occ_sample, 0.0, 1.0);
            let depth_scale = max(draw.uv_scroll_pulse.w, 0.5);
            let amp = clamp(draw.uv_scroll_pulse.y, 0.2, 2.0);
            let p_xy = in.world_pos.xy;
            let ow = ocean_gerstner_field(p_xy, t);
            let cap1 = pbr_noise3(vec3<f32>(p_xy * 2.8 + vec2<f32>(t * 0.55, -t * 0.42), t * 0.75));
            let cap2 = pbr_noise3(vec3<f32>(p_xy * 2.8 + vec2<f32>(0.18 + t * 0.55, -t * 0.42), t * 0.75));
            let cap3 = pbr_noise3(vec3<f32>(p_xy * 2.8 + vec2<f32>(t * 0.55, 0.18 - t * 0.42), t * 0.75));
            let n_oc = normalize(vec3<f32>(
                -(ow.y * 1.45 * amp + (cap2 - cap1) * 0.22),
                -(ow.z * 1.45 * amp + (cap3 - cap1) * 0.22),
                1.0
            ));
            let ndv_o = max(dot(n_oc, v_w), 0.001);
            let fres_o = 0.02 + 0.98 * pow(clamp(1.0 - ndv_o, 0.0, 1.0), 4.6);

            // Crystal-clear turquoise -> vibrant cerulean -> deep royal sapphire Beer-Lambert gradient
            let opt_d = (0.08 + 2.6 * depth01) * depth_scale;
            let shallow_aqua = vec3<f32>(0.055, 0.76, 0.80);
            let mid_cerulean = vec3<f32>(0.018, 0.40, 0.78);
            let deep_sapphire = vec3<f32>(0.008, 0.11, 0.38);
            let mid_col = mix(shallow_aqua, mid_cerulean, smoothstep(0.06, 0.48, depth01));
            var body_o = mix(mid_col, deep_sapphire, smoothstep(0.42, 0.96, depth01));
            let beer_o = exp(-opt_d * vec3<f32>(1.65, 0.34, 0.16));

            // Dual-layer chromatic Voronoi caustics visible through translucent shallows
            let caust_o = water_caustics_rgb(p_xy * 0.24 + n_oc.xy * 0.20, t * 0.95);
            let shallow_vis = smoothstep(0.75, 0.02, depth01);
            let sun_drive = select(vec3<f32>(0.55, 0.70, 0.78), sun_lin_w * 0.85 + sky_col_w * 0.85, has_sun_w);
            body_o = body_o * (sun_drive * 0.68 + vec3<f32>(0.10, 0.22, 0.28))
                   + caust_o * vec3<f32>(0.36, 0.90, 0.98) * beer_o * (0.48 * shallow_vis)
                   + vec3<f32>(0.05, 0.56, 0.60) * (ow.w * 0.24 * (0.35 + 0.65 * shallow_vis));

            // Animated coastal surf foam along shallow shore band + subtle swell whitecaps
            let foam_n = pbr_fbm(vec3<f32>(p_xy * 1.15 - n_oc.xy * 0.8, t * 0.85));
            let surf_wave = 0.5 + 0.5 * sin(depth01 * 28.0 - t * 2.8 + foam_n * 3.2);
            let shore_foam = smoothstep(0.24, 0.02, depth01) * smoothstep(0.26, 0.76, surf_wave * 0.62 + foam_n * 0.58);
            let crest_foam = smoothstep(0.72, 0.96, ow.w * (0.65 + 0.55 * foam_n)) * 0.42;
            let foam_o = clamp(shore_foam + crest_foam, 0.0, 1.0);

            // Crisp sun-glint GGX specular + glittering diamond wave sparkles
            var spec_o = vec3<f32>(0.0);
            let sun_l = normalize(select(vec3<f32>(0.55, -0.45, 0.70), globals.sun_dir.xyz, has_sun_w));
            let h_o = normalize(v_w + sun_l);
            let ndh_o = max(dot(n_oc, h_o), 0.0);
            let glint_broad = pow(ndh_o, 180.0) * 1.45;
            let sparkle_cell = pbr_noise3(vec3<f32>(p_xy * 7.5 + n_oc.xy * 2.4, t * 2.6));
            let glint_diamond = pow(ndh_o, 420.0) * smoothstep(0.54, 0.88, sparkle_cell) * 3.2;
            let glint_col = select(vec3<f32>(0.95, 0.96, 0.90), sun_lin_w * 1.15 + vec3<f32>(0.25, 0.25, 0.20), has_sun_w);
            spec_o += glint_col * ((glint_broad + glint_diamond) * (1.0 - foam_o * 0.85));

            let refl_o = reflect(-v_w, n_oc);
            let sky_grad = smoothstep(-0.08, 0.62, refl_o.z);
            let refl_col_o = mix(
                vec3<f32>(0.10, 0.36, 0.54),
                sky_col_w * 1.35 + vec3<f32>(0.18, 0.42, 0.66),
                sky_grad
            );
            let clear_o = mix(body_o, refl_col_o, clamp(fres_o * 1.10, 0.0, 0.88)) + spec_o;
            let foam_lit_o = vec3<f32>(0.88, 0.95, 0.98) * (sun_drive * 0.62 + vec3<f32>(0.22, 0.26, 0.28));
            water_lin = mix(clear_o, foam_lit_o, foam_o);
            let spec_luma_o = clamp(max(spec_o.r, max(spec_o.g, spec_o.b)), 0.0, 1.0);
            out_alpha = clamp(0.18 + 0.64 * smoothstep(0.0, 0.78, depth01) + 0.58 * fres_o + 0.45 * spec_luma_o + foam_o * 0.68, 0.14, 0.96);
        }

        // Gentle bloom-safe shoulder roll-off matching `fs_pbr` tone curve.
        let peak_w = max(water_lin.r, max(water_lin.g, water_lin.b));
        water_lin = water_lin / (1.0 + 0.30 * peak_w);
        var rgb_w = linear_to_srgb(water_lin);
        if (globals.misc.z > 0.5) {
            let luma_w = dot(rgb_w, vec3<f32>(0.30, 0.59, 0.11)) * 0.65;
            rgb_w = vec3<f32>(luma_w);
        }
        rgb_w = apply_fog(rgb_w, in.fog_distance);
        return vec4<f32>(rgb_w, out_alpha);
    }

    // glTF 2.0 baseColorFactor is already linear; only sRGB-encoded base_color_tex needs srgb_to_linear.
    var albedo = srgb_to_linear(base_sample.rgb) * max(draw.base_color.rgb, vec3<f32>(0.0));

    // Clamp minimum roughness to 0.10 to keep highlights grounded and MSAA-clean.
    var roughness = clamp(mr_sample.g * draw.pbr_params.y, 0.10, 1.0);
    var metallic = clamp(mr_sample.b * draw.pbr_params.x, 0.0, 1.0);
    let ao = mix(1.0, occ_sample, clamp(draw.pbr_params.w, 0.0, 1.0));
    var wound_ember = vec3<f32>(0.0);

    // Mode -4 (`-4.5 < w_mode <= -3.5`): Wet darkened damp waterline & submerged glossiness on fountain bed/pebbles.
    if (w_mode <= -3.5 && w_mode > -4.5) {
        let water_z = draw.uv_scroll_pulse.x;
        let wet_mask = 1.0 - smoothstep(water_z - 0.01, water_z + 0.045, in.local_pos.z);
        albedo = mix(albedo, albedo * vec3<f32>(0.64, 0.74, 0.78), wet_mask);
        roughness = mix(roughness, 0.16, wet_mask * 0.78);
    } else if (w_mode <= -5.5) {
        // Mode -6 (`w_mode <= -5.5`): World-space wet coastal sand/basalt shoreline splash darkening.
        let water_z = draw.uv_scroll_pulse.x;
        let wave_wash = 0.08 * sin(globals.misc.x * 1.45 + in.world_pos.x * 0.35 + in.world_pos.y * 0.25);
        let wet_mask = 1.0 - smoothstep(water_z - 0.04, water_z + 0.42 + wave_wash, in.world_pos.z);
        albedo = mix(albedo, albedo * vec3<f32>(0.56, 0.62, 0.66), wet_mask);
        roughness = mix(roughness, 0.18, wet_mask * 0.82);
    }

    // 3D model-bound battle trauma (facial bruises, wet arterial blood streaks, robe blood soak & saber burns).
    let t_blood = draw.trauma.x;
    let t_bruise = draw.trauma.y;
    let t_burn = draw.trauma.z;
    if (t_blood + t_bruise + t_burn > 0.001
        || abs(draw.wounds[0].w) + abs(draw.wounds[1].w) + abs(draw.wounds[2].w) + abs(draw.wounds[3].w) > 0.001)
    {
        let n_c = pbr_fbm(in.local_pos * 10.5);
        let n_f = pbr_fbm(in.local_pos * 24.0 + vec3<f32>(2.3, 1.7, 4.1));
        let is_face_region = (draw.trauma.w > 0.5) || (in.local_pos.z > 1.46 && draw.hemi_ground.w > 0.45);
        if (is_face_region) {
            let hc = pbr_fbm(in.local_pos * 28.0 + vec3<f32>(1.3, 0.7, 2.1));
            let hf = pbr_fbm(in.local_pos * 58.0 + vec3<f32>(4.1, 2.9, 1.7));
            let alb_min = min(albedo.r, min(albedo.g, albedo.b));
            let alb_max = max(albedo.r, max(albedo.g, albedo.b));
            let low_sat_bright = smoothstep(0.38, 0.62, alb_min) * (1.0 - smoothstep(0.08, 0.20, alb_max - alb_min));
            let not_white_hair = 1.0 - low_sat_bright;
            let attached_front = smoothstep(-0.005, 0.055, in.local_pos.y) * (1.0 - smoothstep(0.065, 0.115, in.local_pos.z));
            let body_face_front = smoothstep(0.005, 0.065, in.local_pos.y) * (1.0 - smoothstep(1.66, 1.73, in.local_pos.z));
            let front_face = select(body_face_front, attached_front, draw.trauma.w > 0.5) * not_white_hair;
            if (t_bruise > 0.01 && front_face > 0.01) {
                let b_patch = smoothstep(0.42 - t_bruise * 0.22, 0.68, hc * 0.74 + hf * 0.26);
                let b_mask = clamp(b_patch * t_bruise * 0.76 * front_face, 0.0, 0.72);
                let plum = albedo * vec3<f32>(0.28, 0.10, 0.22) + vec3<f32>(0.012, 0.003, 0.010);
                albedo = mix(albedo, plum, b_mask);
            }
            if (t_blood > 0.01 && front_face > 0.01) {
                let streak_n = pbr_fbm(vec3<f32>(in.local_pos.x * 56.0, in.local_pos.y * 48.0, in.local_pos.z * 16.0));
                let bm = clamp(smoothstep(0.54 - t_blood * 0.24, 0.76, streak_n) * t_blood * 0.76 * front_face, 0.0, 0.74);
                let blood_lin = mix(albedo * vec3<f32>(0.26, 0.04, 0.04) + vec3<f32>(0.04, 0.002, 0.002), vec3<f32>(0.032, 0.002, 0.002), hf);
                albedo = mix(albedo, blood_lin, bm);
                roughness = mix(roughness, 0.24, bm * 0.65);
            }
        }
        for (var k = 0; k < 4; k++) {
            let w = draw.wounds[k];
            let r = abs(w.w);
            if (r <= 0.001) {
                continue;
            }
            let d = length(in.local_pos - w.xyz) + (n_c - 0.5) * r * 0.78;
            if (w.w > 0.0) {
                let soak = clamp(smoothstep(r, r * 0.22, d) * 0.58, 0.0, 0.58);
                let stained = albedo * vec3<f32>(0.28, 0.08, 0.07) + vec3<f32>(0.016, 0.002, 0.002);
                albedo = mix(albedo, stained, soak);
                roughness = mix(roughness, 0.30, soak * 0.55);
            } else {
                let cm = clamp(smoothstep(r, r * 0.35, d) * 0.90, 0.0, 0.90);
                let er = smoothstep(r * 0.92, r * 0.56, d) * smoothstep(r * 0.18, r * 0.50, d);
                albedo = mix(albedo, albedo * vec3<f32>(0.05, 0.035, 0.03), cm);
                wound_ember += vec3<f32>(0.85, 0.14, 0.012) * er * (0.45 + 0.35 * n_f);
            }
        }
        if (t_burn > 0.01) {
            let soot = clamp(smoothstep(0.42 - t_burn * 0.20, 0.78, n_c) * t_burn * 0.55, 0.0, 0.60);
            albedo = mix(albedo, albedo * vec3<f32>(0.12, 0.10, 0.09), soot);
        }
    }

    // Construct orthonormal TBN and apply tangent-space normal map (skipped when normalScale == 0).
    let ng_len_sq = dot(in.world_normal, in.world_normal);
    var n_geom = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(ng_len_sq), ng_len_sq > 1e-10);
    if (!front_facing) {
        n_geom = -n_geom;
    }
    var n = n_geom;
    if (has_normal_map) {
        let t_raw = in.world_tangent.xyz - n_geom * dot(in.world_tangent.xyz, n_geom);
        let t_len_sq = dot(t_raw, t_raw);
        if (t_len_sq > 1e-6) {
            let t = t_raw * inverseSqrt(t_len_sq);
            let b = cross(n_geom, t) * select(1.0, -1.0, in.world_tangent.w < 0.0);
            let nm_tex = nm_sample * 2.0 - vec3<f32>(1.0);
            var ts = vec3<f32>(nm_tex.xy * draw.pbr_params.z, nm_tex.z);
            // Reconstruct Z if normal map was stored with 2 channels or unnormalized.
            let xy2 = dot(ts.xy, ts.xy);
            if (ts.z <= 0.0 && xy2 < 1.0) {
                ts.z = sqrt(max(1.0 - xy2, 0.0));
            }
            let ts_len_sq = dot(ts, ts);
            let ts_n = select(vec3<f32>(0.0, 0.0, 1.0), ts * inverseSqrt(ts_len_sq), ts_len_sq > 1e-10);
            let wn = t * ts_n.x + b * ts_n.y + n_geom * ts_n.z;
            let wn_len_sq = dot(wn, wn);
            n = select(n_geom, wn * inverseSqrt(wn_len_sq), wn_len_sq > 1e-10);
        }
    }

    let to_cam = globals.camera.xyz - in.world_pos;
    let cam_len_sq = dot(to_cam, to_cam);
    let v = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_len_sq), cam_len_sq > 1e-10);
    let n_dot_v = max(dot(n, v), 0.001);

    // Telos Polar Plateau (`261tel`) real-time snow accumulation on remodeled `.glb` heads/hair/bodies/props!
    if (draw.polar_snow.x > 0.001 && draw.polar_snow.y >= 0.5) {
        let snow_res = apply_polar_snow(albedo, roughness, n, v, in.world_pos, in.local_pos, draw.polar_snow);
        let snow_shift = clamp(length(snow_res.rgb - albedo) * 1.4, 0.0, 0.92);
        albedo = snow_res.rgb;
        roughness = snow_res.w;
        metallic = metallic * (1.0 - snow_shift);
    }

    // KOTOR II cohesive matte realism: zero glossy plastic sheen on wool, linen, leather, or skin!
    // Dielectric F0 drops cleanly toward matte wool/velvet at high roughness while preserving crisp
    // brushed-metal reflectance on weathered Beskar armor, gold filigree, buckles, and wet eyes.
    let matte_cloth = smoothstep(0.42, 0.78, roughness) * (1.0 - metallic);
    let dielectric_f0 = vec3<f32>(mix(0.032, 0.008, matte_cloth));
    let f0 = mix(dielectric_f0, albedo, metallic);
    let spec_damp = mix(mix(0.38, 0.04, matte_cloth), 0.94, metallic);

    // Subtle organic skin wrap only on skin band (softens shadow terminator without waxy shine).
    let skin_band = (1.0 - smoothstep(0.02, 0.12, metallic))
                  * smoothstep(0.34, 0.44, roughness)
                  * (1.0 - smoothstep(0.62, 0.76, roughness))
                  * draw.hemi_ground.w;
    let sss_tint = vec3<f32>(0.92, 0.40, 0.26);

    let a = roughness * roughness;
    let a2 = max(a * a, 1e-4);

    var direct_lo = vec3<f32>(0.0);
    var extra_ambient = vec3<f32>(0.0);
    let light_count = i32(draw.ambient_info.w + 0.5);
    let ib = clamp(globals.hemi_ground.w, 0.0, 1.0);
    let sun_enabled = globals.misc.w > 0.5;
    let raw_sun_ndl = dot(n, globals.sun_dir.xyz);
    let raw_sun_ndl_geom = dot(n_geom, globals.sun_dir.xyz);
    let back_cutoff = select(-0.05, -0.26, skin_band > 0.001);
    // Skip 9-tap PCF on outdoor sun-averted backfaces (self-shadowed) and whenever sun shadows are off.
    var sun_vis = 1.0;
    if (sun_enabled && globals.sun_dir.w > 0.001) {
        if (ib <= 0.001 && raw_sun_ndl <= back_cutoff && raw_sun_ndl_geom <= back_cutoff) {
            sun_vis = 0.0;
        } else {
            sun_vis = sample_pbr_sun_shadow(in.world_pos, n_geom);
        }
    }
    let sun_shadow_atten = mix(1.0 - clamp(globals.sun_dir.w, 0.0, 1.0) * 0.72, 1.0, sun_vis);
    let atten_scale = 1.0 / (1.0 + ib * 0.85);
    let point_rad_boost = 1.0 + ib * 0.34;

    for (var i = 0; i < 6; i++) {
        if (i >= light_count) {
            break;
        }
        let light = draw.lights[i];
        let to_light = light.position.xyz - in.world_pos;
        let d2 = dot(to_light, to_light);
        let l = to_light * inverseSqrt(max(d2, 1e-12));
        // Authentic KOTOR II radial attenuation: 1 / (1 + 4.5 d^2 / r^2), widened gently on
        // interiors (`interior_light_boost > 0`) so overhead fixtures throw richer pools onto
        // PBR characters, companions, seats, workbenches, and security stations.
        let is_sun_light = light.diffuse.w > 0.5;
        let atten = select(1.0 / (1.0 + light.position.w * atten_scale * d2), 1.0, is_sun_light);

        extra_ambient += light.ambient.rgb * atten;

        var radiance = light.diffuse.rgb * atten * select(point_rad_boost, 1.0, is_sun_light);
        if (is_sun_light && sun_enabled) {
            radiance *= sun_shadow_atten;
        }
        let max_rad = max(radiance.r, max(radiance.g, radiance.b));
        if (max_rad < 1e-4) {
            continue;
        }

        let raw_n_dot_l = dot(n, l);
        let n_dot_l = max(raw_n_dot_l, 0.0);

        if (n_dot_l > 0.0) {
            let h_raw = v + l;
            let h_len_sq = dot(h_raw, h_raw);
            let h = select(n, h_raw * inverseSqrt(h_len_sq), h_len_sq > 1e-10);
            let n_dot_h = max(dot(n, h), 0.0);
            let h_dot_v = max(dot(h, v), 0.0);

            let ndf = ggx_ndf(n_dot_h, a2);
            let geom = smith_ggx_geom(n_dot_v, n_dot_l, roughness);
            let fres = fresnel_schlick(h_dot_v, f0);

            let spec = (ndf * geom * fres) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
            let kd = (vec3<f32>(1.0) - fres) * (1.0 - metallic);
            direct_lo += (kd * albedo + spec * PI * spec_damp) * radiance * n_dot_l;
        }

        // Subtle warm wrap-diffuse skin subsurface scatter across terminator.
        if (skin_band > 0.001) {
            let wrap = clamp((raw_n_dot_l + 0.26) / 1.26, 0.0, 1.0);
            let scatter = max(wrap - n_dot_l, 0.0);
            direct_lo += albedo * sss_tint * radiance * (scatter * 0.22 * skin_band);
        }
    }

    // Directional planetary sun / overhead interior fixture key modulated by 9-tap tent PCF shadow.
    // Skip GGX & SSS ALU completely on shadowed fragments (`sun_vis <= 0.001`, bit-identical).
    let has_sun_col = sun_enabled && max(globals.sun_colour.r, max(globals.sun_colour.g, globals.sun_colour.b)) > 0.001;
    var sun_lin = vec3<f32>(0.0);
    if (has_sun_col && sun_vis > 0.001) {
        sun_lin = srgb_to_linear(globals.sun_colour.rgb);
        let l = globals.sun_dir.xyz;
        let key_gain = select(0.55, 0.30, ib > 0.001);
        let sun_rad = sun_lin * (key_gain * sun_vis);
        let ndl = max(raw_sun_ndl, 0.0);
        if (ndl > 0.0) {
            let h_raw = v + l;
            let h_len_sq = dot(h_raw, h_raw);
            let h = select(n, h_raw * inverseSqrt(h_len_sq), h_len_sq > 1e-10);
            let ndh = max(dot(n, h), 0.0);
            let hdv = max(dot(h, v), 0.0);
            let ndf = ggx_ndf(ndh, a2);
            let geom = smith_ggx_geom(n_dot_v, ndl, roughness);
            let fres = fresnel_schlick(hdv, f0);
            let spec = (ndf * geom * fres) / max(4.0 * n_dot_v * ndl, 1e-4);
            let kd = (vec3<f32>(1.0) - fres) * (1.0 - metallic);
            direct_lo += (kd * albedo + spec * PI * spec_damp) * sun_rad * ndl;
        }
        if (skin_band > 0.001) {
            let wrap = clamp((raw_sun_ndl + 0.26) / 1.26, 0.0, 1.0);
            let scatter = max(wrap - ndl, 0.0);
            direct_lo += albedo * sss_tint * sun_rad * (scatter * 0.22 * skin_band);
        }
    }

    // Grounded KOTOR II hemisphere ambient (+Z up) calibrated to match vanilla `shader.wgsl` exposure.
    let hemi_t = clamp(n.z * 0.5 + 0.5, 0.0, 1.0);
    var plan_sky = vec3<f32>(0.0);
    var plan_gnd = vec3<f32>(0.0);
    if (sun_enabled) {
        let plan_scale = select(0.35, 0.24, ib > 0.001);
        plan_sky = srgb_to_linear(globals.hemi_sky.rgb) * plan_scale;
        plan_gnd = srgb_to_linear(globals.hemi_ground.rgb) * plan_scale;
    }
    let sky_total = draw.hemi_sky.rgb + plan_sky;
    let gnd_total = draw.hemi_ground.rgb + plan_gnd;
    let hemi_env = mix(gnd_total, sky_total, hemi_t) + extra_ambient;
    // Split-sum IBL energy: matte cloth stays strictly 0.0 (zero plastic sheen); brushed durasteel,
    // beskar, bronze, and Sith chrome retain full physically grounded metallic environment reflectance.
    let metal_env_weight = mix(0.94, 0.66, roughness);
    let env_spec_mask = mix(0.06 * (1.0 - matte_cloth) * (1.0 - roughness), metal_env_weight, metallic);
    let k_s_env = fresnel_schlick(n_dot_v, f0) * env_spec_mask;
    let k_d_env = (vec3<f32>(1.0) - k_s_env) * (1.0 - metallic);
    let ambient_diff = k_d_env * albedo * hemi_env * ao;

    // Environment reflection strictly for brushed metals & glossy eye corneas (ZERO plastic sheen on robes/skin!).
    // Smooth metals get a crisp sky-vs-ground horizon reflection break + subtle overhead key-light
    // reflection lobe so chrome/beskar/durasteel plates read unmistakably metallic under both
    // indoor station fixtures and outdoor planetary sun without blowing out bloom.
    var ambient_spec = vec3<f32>(0.0);
    if (env_spec_mask > 0.0001) {
        let refl = reflect(-v, n);
        let refl_band_w = mix(0.20, 0.78, roughness);
        let refl_t = smoothstep(-refl_band_w, refl_band_w, refl.z);
        let env_gnd_col = gnd_total * mix(0.56, 0.82, roughness) + extra_ambient * 0.42;
        let env_sky_col = sky_total * mix(1.38, 1.08, roughness) + extra_ambient * 0.88;
        var env_spec_col = mix(env_gnd_col, env_sky_col, refl_t);
        if (metallic > 0.05 && has_sun_col && sun_vis > 0.001) {
            let refl_sun = max(dot(refl, globals.sun_dir.xyz), 0.0);
            if (refl_sun > 0.001) {
                let lobe_exp = mix(18.0, 4.0, roughness);
                let lobe_gain = select(0.36, 0.26, ib > 0.001) * mix(1.0, 0.30, roughness) * sun_vis;
                env_spec_col += sun_lin * (pow(refl_sun, lobe_exp) * lobe_gain);
            }
        }
        ambient_spec = k_s_env * env_spec_col * ao;
    }

    // Subtle metallic edge catch only on real metal armor/hardware (ZERO studio rim halo on cloth or skin!).
    var rim = vec3<f32>(0.0);
    if (metallic > 0.001) {
        let rim_pow = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), 4.6);
        rim = (sky_total + extra_ambient * 0.35) * (rim_pow * 0.072 * metallic * (1.0 - roughness * 0.55) * ao);
    }

    // Grounded emissive response: steady 1.05x on signage/consoles/props; 2.8 Hz furnace-heart
    // HDR overdrive ONLY when bit 1 of `hemi_sky.w` is set (Prototype Mining Furnace Boss).
    // glTF 2.0 emissiveFactor is already linear; only emissive_tex needs srgb_to_linear.
    var emissive = wound_ember;
    if (has_emissive) {
        let emissive_base = emissive_sample * max(draw.emissive_alpha.rgb, vec3<f32>(0.0));
        let flags_em = u32(max(draw.hemi_sky.w, 0.0) + 0.5);
        let furnace_pulse_on = (flags_em & 2u) != 0u;
        let furnace_throb = select(1.0, 1.03 + 0.15 * sin(globals.misc.x * 2.8 * 2.0 * PI), furnace_pulse_on);
        let emissive_scale = select(1.05, 2.4 * furnace_throb, furnace_pulse_on);
        let pulse_hz = draw.uv_scroll_pulse.z;
        let neon_pulse = select(1.0, 0.72 + 0.28 * sin(globals.misc.x * pulse_hz * 2.0 * PI), pulse_hz > 0.001);
        let emissive_boost = select(1.0, draw.uv_scroll_pulse.w, draw.uv_scroll_pulse.w > 0.0);
        emissive += emissive_base * emissive_scale * emissive_boost * neon_pulse;
    }

    // Mode -4 (`-4.5 < w_mode <= -3.5`): Live projected chromatic Voronoi underwater caustics on submerged fountain bed & pebbles!
    if (w_mode <= -3.5 && w_mode > -4.5) {
        let water_z = draw.uv_scroll_pulse.x;
        let caust_gain = max(draw.uv_scroll_pulse.y, 0.3);
        let sub_depth = water_z - in.local_pos.z;
        if (sub_depth > -0.005) {
            let sub_fade = smoothstep(-0.005, 0.028, sub_depth);
            let up_facing = clamp(n.z * 0.78 + 0.22, 0.0, 1.0);
            let t_c = globals.misc.x;
            // Subtle refraction warp from basin ripples above.
            let c_wv = eval_fountain_basin_wave(in.local_pos.xy, t_c, draw.uv_scroll_pulse.w, 0.75);
            let caust_c = water_caustics_rgb(in.local_pos.xy + c_wv.yz * 0.12, t_c);
            let beer_sub = exp(-max(sub_depth, 0.0) * vec3<f32>(2.2, 0.45, 0.22));
            let caust_rad = caust_c * vec3<f32>(0.50, 0.96, 1.08) * beer_sub * (sub_fade * up_facing * caust_gain * 1.65);
            direct_lo += (albedo * 1.85 + vec3<f32>(0.16, 0.28, 0.32)) * caust_rad;
        }
    } else if (w_mode <= -5.5) {
        // Mode -6 (`w_mode <= -5.5`): World-space sunlit chromatic Voronoi underwater caustics on coastal seabed & wet basalt!
        let water_z = draw.uv_scroll_pulse.x;
        let caust_gain = max(draw.uv_scroll_pulse.y, 0.5);
        let sub_depth = water_z - in.world_pos.z;
        if (sub_depth > -0.05) {
            let sub_fade = smoothstep(-0.05, 0.16, sub_depth);
            let up_facing = clamp(n.z * 0.80 + 0.20, 0.0, 1.0);
            let t_c = globals.misc.x;
            let ow_c = ocean_gerstner_field(in.world_pos.xy, t_c);
            let caust_c = water_caustics_rgb(in.world_pos.xy * 0.26 + ow_c.yz * 0.32, t_c * 0.95);
            let beer_sub = exp(-max(sub_depth, 0.0) * vec3<f32>(0.68, 0.18, 0.10));
            let caust_rad = caust_c * vec3<f32>(0.42, 0.96, 1.08) * beer_sub * (sub_fade * up_facing * caust_gain * (0.28 + 0.72 * sun_vis) * 1.55);
            direct_lo += (albedo * 1.65 + vec3<f32>(0.14, 0.26, 0.30)) * caust_rad;
        }
    }

    // Subtle ground-contact darkening near base (`local_pos.z` in 0..0.32m) anchors static props
    // and bodies, but is disabled on attached head meshes (`draw.trauma.w > 0.5`) and held melee
    // weapons (bit 4 = `16u` in `hemi_sky.w`) whose local origin sits inside the character's hand.
    let flags_fs = u32(max(draw.hemi_sky.w, 0.0) + 0.5);
    let is_weapon_mat = (flags_fs & 16u) != 0u;
    var weapon_sheen = vec3<f32>(0.0);
    if (is_weapon_mat) {
        weapon_sheen = compute_weapon_blade_sheen_and_resonance(
            in.local_pos,
            n,
            v,
            n_dot_v,
            albedo,
            metallic,
            roughness,
            ao,
            sky_total,
            extra_ambient,
        );
    }
    let contact_ao = select(
        mix(0.76, 1.0, smoothstep(0.0, 0.32, in.local_pos.z)),
        1.0,
        draw.trauma.w > 0.5 || is_weapon_mat,
    );
    let int_amb_shadow = select(1.0, mix(1.0 - clamp(globals.sun_dir.w, 0.0, 1.0) * 0.34, 1.0, sun_vis), ib > 0.001);
    var linear_col = (ambient_diff + ambient_spec) * (contact_ao * int_amb_shadow) + direct_lo + rim + weapon_sheen + emissive;

    // Gentle shoulder roll-off keeps midtones 100% cohesive with vanilla KOTOR II rooms & characters.
    let peak = max(linear_col.r, max(linear_col.g, linear_col.b));
    linear_col = linear_col / (1.0 + 0.28 * peak);

    var rgb = linear_to_srgb(linear_col);
    // Keep non-emissive Arctic sunlit snow/glacier PBR surfaces (`261tel`) strictly below KOTOR II's
    // per-channel `glow.wgsl` LUT threshold (`0.847`) so cool blue-tinted snow highlights NEVER
    // trigger an electric royal-blue bloom halo around `pr_tel_polar_door` or snowy outfits!
    let max_emis = max(emissive.r, max(emissive.g, emissive.b));
    let cool_arctic_sun = globals.misc.w > 0.5 && globals.sun_colour.b > globals.sun_colour.r * 1.05;
    if ((draw.polar_snow.y > 0.5 || cool_arctic_sun) && max_emis < 0.12) {
        rgb = min(rgb, vec3<f32>(0.805));
    }
    // Match vanilla Force Sight highlight (`fp_highlight`) for creatures and monochrome luminance
    // scaling (`SIGHT_SCALE = 0.65`) for non-highlighted objects (droids, doors, rooms, props).
    if (globals.misc.z > 0.5) {
        if ((flags_fs & 32u) != 0u) {
            let sight_luma = dot(linear_to_srgb(albedo), vec3<f32>(0.30, 0.59, 0.11));
            rgb = clamp(
                draw.sight_highlight.rgb * (sight_luma + draw.sight_highlight.a),
                vec3<f32>(0.0),
                vec3<f32>(1.0),
            );
        } else {
            let luma = dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65;
            rgb = vec3<f32>(luma);
        }
    }
    rgb = apply_fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, alpha);
}
