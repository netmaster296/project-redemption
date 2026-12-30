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
    // rgb = cool-sky hemisphere tint, w = fog_enabled (0/1)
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

@vertex
fn vs_pbr(v: PbrVertexIn) -> PbrVertexOut {
    var out: PbrVertexOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.view_proj * world;
    out.world_pos = world.xyz;
    let n = pbr_normal_matrix(draw.model) * v.normal;
    let t = (draw.model * vec4<f32>(v.tangent.xyz, 0.0)).xyz;
    let n_len = length(n);
    let t_len = length(t);
    out.world_normal = select(vec3<f32>(0.0, 0.0, 1.0), n / n_len, n_len > 1e-6);
    out.world_tangent = vec4<f32>(
        select(vec3<f32>(1.0, 0.0, 0.0), t / t_len, t_len > 1e-6),
        v.tangent.w
    );
    out.uv0 = v.uv0 + draw.uv_scroll_pulse.xy * globals.misc.x;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    out.local_pos = v.position;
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

    // glTF 2.0 baseColorFactor is already linear; only sRGB-encoded base_color_tex needs srgb_to_linear.
    var albedo = srgb_to_linear(base_sample.rgb) * max(draw.base_color.rgb, vec3<f32>(0.0));

    // Clamp minimum roughness to 0.10 to keep highlights grounded and MSAA-clean.
    var roughness = clamp(mr_sample.g * draw.pbr_params.y, 0.10, 1.0);
    let metallic = clamp(mr_sample.b * draw.pbr_params.x, 0.0, 1.0);
    let ao = mix(1.0, occ_sample, clamp(draw.pbr_params.w, 0.0, 1.0));
    var wound_ember = vec3<f32>(0.0);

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

    // Subtle ground-contact darkening near base (`local_pos.z` in 0..0.32m) anchors static props
    // and bodies, but is disabled on attached head meshes (`draw.trauma.w > 0.5`) whose local
    // origin sits at headhook so the chin/neck does not darken by 24% against the torso.
    let contact_ao = select(mix(0.76, 1.0, smoothstep(0.0, 0.32, in.local_pos.z)), 1.0, draw.trauma.w > 0.5);
    let int_amb_shadow = select(1.0, mix(1.0 - clamp(globals.sun_dir.w, 0.0, 1.0) * 0.34, 1.0, sun_vis), ib > 0.001);
    var linear_col = (ambient_diff + ambient_spec) * (contact_ao * int_amb_shadow) + direct_lo + rim + emissive;

    // Gentle shoulder roll-off keeps midtones 100% cohesive with vanilla KOTOR II rooms & characters.
    let peak = max(linear_col.r, max(linear_col.g, linear_col.b));
    linear_col = linear_col / (1.0 + 0.28 * peak);

    var rgb = linear_to_srgb(linear_col);
    // Match vanilla Force Sight monochrome luminance scaling (`SIGHT_SCALE = 0.65`) when active.
    if (globals.misc.z > 0.5) {
        let luma = dot(rgb, vec3<f32>(0.30, 0.59, 0.11)) * 0.65;
        rgb = vec3<f32>(luma);
    }
    rgb = apply_fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, alpha);
}
