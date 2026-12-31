// Main scene mesh, particle, and shadow-volume shaders:
// - vertex: per-vertex lighting, radial eye-distance fog coordinate, and environment reflection;
// - fragment: selects a combiner program from arb_modes.wgsl (prepended by gpu.rs) by the
//   draw's `program` code (`src/arb_dispatch.rs`), or fixed-function texture * colour when 0.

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

struct Light {
    // xyz position, w = 9 / (2 r^2): the attenuation's d^2 coefficient
    position: vec4<f32>,
    ambient: vec4<f32>,
    diffuse: vec4<f32>,
};

struct Draw {
    model: mat4x4<f32>,
    // rgb material diffuse, a = part alpha
    diffuse: vec4<f32>,
    ambient: vec4<f32>,
    // self-illumination (+ ambient * dynamic ambient for objects): env[93]
    emissive: vec4<f32>,
    // x = lightmapped, y = envmap mode (0 none, 1 cube, 2 2D), z = alpha test, w = lights
    params: vec4<f32>,
    // xy = uv offset, z = fogged (0/1), w = blending (0 normal, 1 additive, 2 punch-through)
    extra: vec4<f32>,
    // rgb the Gob's tint colour (UseTweakColor); w = 0 none, 1 flat program 0x4e, 2 environment
    // program 0x4f (src/tweak.rs)
    tint: vec4<f32>,
    lights: array<Light, 8>,
    // x = the fragment program's code (src/arb_dispatch.rs `wgsl_code`; 0 none); y = 1 for a skin's fog by hand
    // (RenderSkinnedVP), z and w its fog start and end.
    program: vec4<f32>,
    // program.env[1] and env[7] as the dispatcher uploads them for that program.
    c1: vec4<f32>,
    c7: vec4<f32>,
    // 3D model-bound trauma: x = blood, y = bruise, z = burn, w = is_head (> 0.5) or shadow apparition (< -0.5).
    trauma: vec4<f32>,
    // Up to 4 localized model-space wounds: xyz = local center, w = signed radius (+blood, -saber burn).
    wounds: array<vec4<f32>, 4>,
    // x = is_env_non_character (0/1), y = uv_pulse_hz, z = neon_emissive_boost, w = receive_sun_shadow (0/1)
    sun_flags: vec4<f32>,
    // Telos Polar Plateau (`261tel`) real-time snow accumulation: [accum_01, class_code, feet_z, frost_rim]
    polar_snow: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var tex_sampler: sampler;
@group(0) @binding(2) var sun_shadow_tex: texture_depth_2d;
@group(0) @binding(3) var sun_shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> draw: Draw;
@group(2) @binding(0) var diffuse_tex: texture_2d<f32>;
@group(2) @binding(1) var lightmap_tex: texture_2d<f32>;
@group(2) @binding(2) var env_cube: texture_cube<f32>;
@group(2) @binding(3) var env_2d: texture_2d<f32>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) uv1: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) uv0: vec2<f32>,
    @location(2) uv1: vec2<f32>,
    @location(3) reflection: vec3<f32>,
    @location(4) fog_distance: f32,
    @location(5) local_pos: vec3<f32>,
    @location(6) world_pos: vec3<f32>,
    @location(7) world_normal: vec3<f32>,
};

fn mesh_normal_matrix(m: mat4x4<f32>) -> mat3x3<f32> {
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
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    let n_raw = mesh_normal_matrix(draw.model) * v.normal;
    let n_len_sq = dot(n_raw, n_raw);
    let normal = select(vec3<f32>(0.0), n_raw * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
    out.clip = globals.view_proj * world;

    // SetupVertexProgramLights: start at env[89].xxxw = (0, 0, 0, 1), add each light, add
    // env[93], take alpha from env[94].w.
    // On interiors (`interior_light_boost > 0`), gently widen point-light throw radius and
    // directional radiance so overhead cabin/station fixtures genuinely illuminate characters
    // and props without over-brightening bright lightmapped rooms.
    let ib = clamp(globals.hemi_ground.w, 0.0, 1.0);
    let atten_scale = 1.0 / (1.0 + ib * 0.85);
    let amb_gain = 1.0 + ib * 0.05;
    let diff_gain = 1.0 + ib * 0.34;
    var colour = vec3<f32>(0.0);
    let count = i32(draw.params.w);
    for (var i = 0; i < 8; i++) {
        if (i >= count) {
            break;
        }
        let light = draw.lights[i];
        let to_light = light.position.xyz - world.xyz;
        let d2 = dot(to_light, to_light);
        let dir = to_light * inverseSqrt(max(d2, 1e-12));
        // DST/DP3 with (1, 0, 9 / (2 r^2), 1): 1 + 4.5 d^2 / r^2.
        let attenuation = 1.0 / (1.0 + light.position.w * atten_scale * d2);
        let n_dot_l = max(dot(normal, dir), 0.0);
        colour += attenuation * light.ambient.rgb * draw.ambient.rgb * amb_gain;
        colour += attenuation * n_dot_l * light.diffuse.rgb * draw.diffuse.rgb * diff_gain;
    }
    colour += draw.emissive.rgb;
    // result.color is clamped to [0, 1] on the way to the rasterizer.
    // Lightmapped meshes get no lights here (theirs are in the lightmap): only env[93].
    out.colour = vec4<f32>(clamp(colour, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(draw.diffuse.a, 0.0, 1.0));
    out.uv0 = v.uv0 + draw.extra.xy;
    out.uv1 = v.uv1;
    // camera's frame env[89..92] takes the eye position back to the world) times env[16].wxwx, with env[16] =
    // (0, 2, 3, 1) as every vertex-program draw of the AMD chain stores it (RenderEnvironmentMappedVP,
    // RenderEMLMVP, RenderSkinnedVP, DrawBumpedOutShellVP): (sqrt(x^2 + z^2), z).
    let code = i32(draw.program.x + 0.5);
    if (code == 13 || code == 14) {
        out.uv1 = vec2<f32>(sqrt(world.x * world.x + world.z * world.z), world.z);
    }
    let eye = world.xyz - globals.camera.xyz;
    out.reflection = reflect(eye, normal);
    out.fog_distance = length(eye);
    out.local_pos = v.position;
    out.world_pos = world.xyz;
    out.world_normal = normal;
    return out;
}

@vertex
fn vs_sun_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    let world = draw.model * vec4<f32>(v.position, 1.0);
    return globals.sun_view_proj * world;
}

struct SunShadowPunchOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv0: vec2<f32>,
};

@vertex
fn vs_sun_shadow_punch(v: VertexIn) -> SunShadowPunchOut {
    var out: SunShadowPunchOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.sun_view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    return out;
}

@fragment
fn fs_sun_shadow_punch(in: SunShadowPunchOut) {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    if (tex.a * draw.diffuse.a <= draw.params.z) {
        discard;
    }
}

struct SunShadowInteriorOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_z: f32,
};

@vertex
fn vs_sun_shadow_interior(v: VertexIn) -> SunShadowInteriorOut {
    var out: SunShadowInteriorOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.sun_view_proj * world;
    out.world_z = world.z;
    return out;
}

@fragment
fn fs_sun_shadow_interior(in: SunShadowInteriorOut) {
    if (in.world_z > globals.hemi_sky.w) {
        discard;
    }
}

struct SunShadowPunchInteriorOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) world_z: f32,
};

@vertex
fn vs_sun_shadow_punch_interior(v: VertexIn) -> SunShadowPunchInteriorOut {
    var out: SunShadowPunchInteriorOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.sun_view_proj * world;
    out.uv0 = v.uv0 + draw.extra.xy;
    out.world_z = world.z;
    return out;
}

@fragment
fn fs_sun_shadow_punch_interior(in: SunShadowPunchInteriorOut) {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    if (in.world_z > globals.hemi_sky.w || tex.a * draw.diffuse.a <= draw.params.z) {
        discard;
    }
}

fn sample_sun_shadow(world_pos: vec3<f32>, world_normal: vec3<f32>) -> f32 {
    let strength = globals.sun_dir.w;
    if (strength <= 0.001) {
        return 1.0;
    }
    let ndl = max(dot(world_normal, globals.sun_dir.xyz), 0.0);
    let normal_offset = mix(0.065, 0.015, ndl);
    let sp = globals.sun_view_proj * vec4<f32>(world_pos + world_normal * normal_offset, 1.0);
    let ndc = sp.xyz / max(sp.w, 1e-5);
    let edge = max(abs(ndc.x), abs(ndc.y));
    if (edge >= 0.99 || ndc.z <= 0.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let bias = max(globals.sun_colour.w, 0.00015) * mix(1.4, 0.55, ndl);
    let depth = ndc.z - bias;
    // 9-tap 3x3 tent-weighted PCF filter (weights 4/2/1, sum 16) for smooth diagonal shadow edges.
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

fn fog(colour: vec3<f32>, distance: f32) -> vec3<f32> {
    if (globals.fog.z < 0.5 || draw.extra.z < 0.5) {
        return colour;
    }
    // GL_LINEAR fog on the fog coordinate (the eye distance).
    let f = clamp((globals.fog.y - distance) / max(globals.fog.y - globals.fog.x, 1e-6), 0.0, 1.0);
    return mix(globals.fog_colour.rgb, colour, f);
}

fn trauma_hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(q, q.yxz + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z + d * 0.17);
}

fn trauma_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec3<f32>(3.0) - 2.0 * f);
    let n000 = trauma_hash3(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = trauma_hash3(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = trauma_hash3(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = trauma_hash3(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = trauma_hash3(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = trauma_hash3(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = trauma_hash3(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = trauma_hash3(i + vec3<f32>(1.0, 1.0, 1.0));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn trauma_fbm(p: vec3<f32>) -> f32 {
    return trauma_noise3(p) * 0.65 + trauma_noise3(p * 2.13 + vec3<f32>(7.1, 3.4, 5.7)) * 0.35;
}

fn apply_creature_trauma(base_rgb: vec3<f32>, tex_rgb: vec3<f32>, local_pos: vec3<f32>) -> vec3<f32> {
    let blood = draw.trauma.x;
    let bruise = draw.trauma.y;
    let burn = draw.trauma.z;
    let is_head = draw.trauma.w;
    if (blood + bruise + burn
        + abs(draw.wounds[0].w) + abs(draw.wounds[1].w)
        + abs(draw.wounds[2].w) + abs(draw.wounds[3].w) <= 0.001)
    {
        return base_rgb;
    }
    var col = base_rgb;
    let n_coarse = trauma_fbm(local_pos * 10.5);
    let n_fine = trauma_fbm(local_pos * 24.0 + vec3<f32>(2.3, 1.7, 4.1));

    if (is_head > 0.5) {
        // Attached KOTOR II head mesh (~0.20 m scale): strictly mask to the FRONT FACE below the
        // hairline using unlit diffuse albedo `tex_rgb` so silver/white hair stays 100% clean
        // while sunlit pale skin still shows realistic cheek/orbital bruises & dark arterial blood!
        let h_coarse = trauma_fbm(local_pos * 28.0 + vec3<f32>(1.3, 0.7, 2.1));
        let h_fine = trauma_fbm(local_pos * 58.0 + vec3<f32>(4.1, 2.9, 1.7));
        let front_mask = smoothstep(-0.005, 0.055, local_pos.y);
        let below_hair = 1.0 - smoothstep(0.065, 0.115, local_pos.z);
        let tex_min = min(tex_rgb.r, min(tex_rgb.g, tex_rgb.b));
        let tex_max = max(tex_rgb.r, max(tex_rgb.g, tex_rgb.b));
        let low_sat_bright = smoothstep(0.64, 0.80, tex_min) * (1.0 - smoothstep(0.10, 0.24, tex_max - tex_min));
        let not_white_hair = 1.0 - low_sat_bright;
        let face_mask = front_mask * below_hair * not_white_hair;
        if (bruise > 0.01 && face_mask > 0.01) {
            let b_patch = smoothstep(0.36 - bruise * 0.22, 0.66, h_coarse * 0.74 + h_fine * 0.26);
            let b_mask = clamp(b_patch * bruise * 0.78 * face_mask, 0.0, 0.72);
            let plum_core = col * vec3<f32>(0.34, 0.16, 0.28) + vec3<f32>(0.03, 0.008, 0.025);
            let bruise_ring = col * vec3<f32>(0.64, 0.40, 0.38);
            let b_col = mix(bruise_ring, plum_core, smoothstep(0.20, 0.72, b_patch));
            col = mix(col, b_col, b_mask);
        }
        if (blood > 0.01 && face_mask > 0.01) {
            // Subtle shaded dark-burgundy dermal blood streaks across brow/nose/jaw (zero neon paint!)
            let streak_n = trauma_fbm(vec3<f32>(local_pos.x * 52.0, local_pos.y * 44.0, local_pos.z * 14.0));
            let b_mask = smoothstep(0.50 - blood * 0.24, 0.74, streak_n) * blood * face_mask;
            let blood_col = mix(col * vec3<f32>(0.38, 0.10, 0.10) + vec3<f32>(0.08, 0.006, 0.006), col * vec3<f32>(0.22, 0.05, 0.06), smoothstep(0.2, 0.8, h_fine));
            col = mix(col, blood_col, clamp(b_mask * 0.78, 0.0, 0.74));
        }
    } else {
        // Body / robe / armor mesh: shaded dark-soaked cloth stains & tight cauterized saber burn seams!
        for (var k = 0; k < 4; k++) {
            let w = draw.wounds[k];
            let r = abs(w.w);
            if (r <= 0.001) {
                continue;
            }
            let d = length(local_pos - w.xyz) + (n_coarse - 0.5) * r * 0.70;
            if (w.w > 0.0) {
                let soak = smoothstep(r, r * 0.22, d);
                if (soak > 0.001) {
                    let stained = col * vec3<f32>(0.38, 0.16, 0.14) + vec3<f32>(0.032, 0.004, 0.004);
                    col = mix(col, stained, clamp(soak * 0.58, 0.0, 0.58));
                }
            } else {
                // Film-accurate cauterized lightsaber char with unmistakable glowing molten orange-amber stump rim!
                let char_mask = smoothstep(r, r * 0.26, d);
                let ember_ring = smoothstep(r * 0.90, r * 0.45, d) * smoothstep(r * 0.12, r * 0.40, d);
                let ember_core = smoothstep(r * 0.38, 0.0, d);
                if (char_mask > 0.001) {
                    col = mix(col, col * vec3<f32>(0.07, 0.05, 0.04), clamp(char_mask * 0.92, 0.0, 0.92));
                }
                if (ember_ring + ember_core > 0.001) {
                    col += vec3<f32>(1.00, 0.34, 0.04) * (ember_ring * (0.65 + 0.55 * n_fine) + ember_core * 0.55);
                }
            }
        }
        if (blood > 0.08) {
            let upper_band = smoothstep(0.65, 1.25, local_pos.z);
            let spatter = smoothstep(0.72 - blood * 0.14, 0.88, n_fine) * blood * upper_band * 0.34;
            let stained = col * vec3<f32>(0.38, 0.16, 0.14) + vec3<f32>(0.028, 0.004, 0.004);
            col = mix(col, stained, clamp(spatter, 0.0, 0.42));
        }
    }
    if (burn > 0.01) {
        let soot = smoothstep(0.42 - burn * 0.20, 0.78, n_coarse) * burn * 0.55;
        col = mix(col, col * vec3<f32>(0.18, 0.15, 0.14), clamp(soot, 0.0, 0.60));
    }
    return clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    if (draw.diffuse.a <= 0.001) {
        discard;
    }
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let code = i32(draw.program.x + 0.5);
    // Dedicated per-fragment system-star orbital shading for `154har` exterior warships (17),
    // Prime Malachor V globe (18), ILM hot-core ion thrusters (19), and Fresnel shields (20) —
    // zero effect on interior rooms, crew, or vanilla scenes.
    if (code == 17) {
        let n_len_sq = dot(in.world_normal, in.world_normal);
        var n = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
        if (!front_facing) {
            n = -n;
        }
        let sun_dir = normalize(draw.c1.xyz);
        let planet_dir = normalize(draw.c7.xyz);
        let view_dir = normalize(globals.camera.xyz - in.world_pos);
        let half_vec = normalize(sun_dir + view_dir);
        let sun_str = max(draw.c7.w, 0.5);
        // Calibrated unlit DIFFUSE * Cycles AO industrial albedo linearized for display gamma
        // (keeps sunlit gunmetal & Rendili crimson rich and sculpted with ZERO chalky grey wash!)
        let albedo = pow(clamp(tex.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.45)) * draw.diffuse.rgb;
        let ndotl_raw = dot(n, sun_dir);
        let terminator = smoothstep(-0.08, 0.14, ndotl_raw);
        let key = max(ndotl_raw, 0.0) * terminator * sun_str;
        let key_col = vec3<f32>(1.24, 1.10, 0.88);
        let alb_lum = dot(albedo, vec3<f32>(0.299, 0.587, 0.114));
        let spec = pow(max(dot(n, half_vec), 0.0), 34.0)
            * smoothstep(0.02, 0.22, ndotl_raw)
            * (0.12 + 0.38 * alb_lum)
            * sun_str;
        // Cool atmospheric cyan bounce from Malachor V below + deep dark space shadow side
        let planet_bounce = max(dot(n, planet_dir), 0.0) * vec3<f32>(0.10, 0.26, 0.48);
        let space_amb = vec3<f32>(0.022, 0.028, 0.044);
        // Subtle grazing star-rim silhouette separation against deep space
        let rim = pow(1.0 - max(dot(n, view_dir), 0.0), 3.4) * smoothstep(-0.35, 0.55, ndotl_raw) * 0.20;
        var lit = albedo * (space_amb + key * key_col + planet_bounce)
            + vec3<f32>(1.0, 0.95, 0.86) * spec
            + vec3<f32>(0.76, 0.86, 1.00) * rim
            + draw.emissive.rgb;
        // Live battle damage hull scorching & glowing molten internal hull fire cracks
        let dmg = clamp(draw.c1.w, 0.0, 1.0);
        if (dmg > 0.02) {
            let n1 = trauma_fbm(in.local_pos * 0.22 + vec3<f32>(1.7, 3.1, 0.9));
            let n2 = trauma_fbm(in.local_pos * 0.64 + vec3<f32>(5.3, 2.4, 7.1));
            let scorch = smoothstep(0.64 - dmg * 0.46, 0.84, n1) * dmg;
            lit = mix(lit, lit * vec3<f32>(0.15, 0.12, 0.11), clamp(scorch * 0.88, 0.0, 0.88));
            let pulse = 0.76 + 0.24 * sin(globals.misc.x * 7.8 + n1 * 9.0);
            let crack = smoothstep(0.76 - dmg * 0.30, 0.90, n2) * dmg * smoothstep(0.22, 0.82, dmg);
            lit += vec3<f32>(1.40, 0.42, 0.06) * crack * pulse;
        }
        return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    if (code == 18) {
        let n_len_sq = dot(in.world_normal, in.world_normal);
        let n = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
        let sun_dir = normalize(draw.c1.xyz);
        let view_dir = normalize(globals.camera.xyz - in.world_pos);
        let ndotl = dot(n, sun_dir);
        let day = smoothstep(-0.14, 0.24, ndotl) * (0.20 + 0.72 * max(ndotl, 0.0));
        let twilight = exp(-pow((ndotl + 0.02) * 5.0, 2.0)) * vec3<f32>(0.22, 0.13, 0.07);
        let night = vec3<f32>(0.036, 0.050, 0.078);
        let atmo_rim = pow(1.0 - max(dot(n, view_dir), 0.0), 3.0)
            * smoothstep(-0.15, 0.45, ndotl)
            * vec3<f32>(0.20, 0.52, 0.92);
        let lit = tex.rgb * (night + vec3<f32>(1.04, 1.00, 0.94) * day + twilight) + atmo_rim;
        return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    if (code == 19) {
        // ILM ion thruster exhaust: rich fiery outer plasma transitioning into a hot incandescent core!
        let n_len_sq = dot(in.world_normal, in.world_normal);
        let n = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
        let view_dir = normalize(globals.camera.xyz - in.world_pos);
        let vdot = clamp(abs(dot(n, view_dir)), 0.0, 1.0);
        let core = pow(vdot, 1.55);
        let flicker = 0.90 + 0.10 * sin(globals.misc.x * 26.0 + in.world_pos.x * 0.41 + in.world_pos.z * 0.73);
        let rim_col = draw.emissive.rgb;
        let hot_core = mix(rim_col * 1.4, vec3<f32>(1.0, 0.97, 0.88), 0.72);
        let glow = mix(rim_col * 0.72, hot_core, core) * flicker;
        return vec4<f32>(clamp(glow, vec3<f32>(0.0), vec3<f32>(1.0)), draw.diffuse.a);
    }
    if (code == 20) {
        // Translucent Star Wars deflector-shield impact ripple shell: transparent over the hull with
        // shimmering electric Fresnel rim & traveling plasma shockwave rings (NO opaque white blob!).
        let n_len_sq = dot(in.world_normal, in.world_normal);
        let n = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
        let view_dir = normalize(globals.camera.xyz - in.world_pos);
        let fresnel = pow(1.0 - clamp(abs(dot(n, view_dir)), 0.0, 1.0), 1.95);
        let wave = 0.45 + 0.55 * pow(0.5 + 0.5 * sin(in.uv0.y * 26.0 - globals.misc.x * 20.0), 3.0);
        let hex = 0.65 + 0.35 * abs(sin(in.uv0.x * 36.0) * cos(in.uv0.y * 24.0));
        let energy = clamp((fresnel * 0.85 + 0.14 * wave) * wave * hex, 0.0, 0.85);
        let col = mix(draw.emissive.rgb, vec3<f32>(0.92, 0.98, 1.0), fresnel * 0.38) * energy;
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), energy * draw.diffuse.a);
    }
    if (code == 21) {
        // Soft-edge procedural radial + turbulent Star Wars plasma explosion billboard (`pr_battle_fireball_*`):
        // strictly reaches 0.0 before r = 0.95 of the quad (ZERO hard rectangular quad edges, ZERO X-crosses!).
        let p = in.uv0 * 2.0 - vec2<f32>(1.0, 1.0);
        let r = length(p);
        if (r >= 0.95) {
            discard;
        }
        let seed = dot(in.world_pos, vec3<f32>(0.13, 0.07, 0.19));
        let n_coarse = trauma_fbm(vec3<f32>(p * 3.1, globals.misc.x * 1.45 + seed));
        let n_fine = trauma_fbm(vec3<f32>(p * 6.4 + vec2<f32>(3.1, 1.7), globals.misc.x * 2.25 - seed * 0.7));
        let turb = n_coarse * 0.65 + n_fine * 0.35;
        let r_billow = r + (turb - 0.5) * 0.24 * smoothstep(0.08, 0.72, r);
        let edge_guard = 1.0 - smoothstep(0.58, 0.94, r);
        let plume = (1.0 - smoothstep(0.18, 0.92, r_billow)) * edge_guard;
        let core = (1.0 - smoothstep(0.0, 0.38, r_billow)) * edge_guard;
        let sprite_lum = clamp(dot(tex.rgb, vec3<f32>(0.34, 0.50, 0.16)) * 0.65 + 0.55, 0.45, 1.25);
        let hot_white = vec3<f32>(1.00, 0.96, 0.82);
        let mid_orange = vec3<f32>(1.00, 0.48, 0.08);
        let outer_red = vec3<f32>(0.76, 0.15, 0.02);
        let ramp = mix(outer_red, mid_orange, smoothstep(0.18, 0.68, plume + turb * 0.22));
        let col = mix(ramp, hot_white, clamp(core * (0.85 + 0.30 * n_fine), 0.0, 1.0)) * draw.emissive.rgb * sprite_lum;
        let alpha = clamp((plume * (0.72 + 0.48 * turb) + core * 0.45) * edge_guard * draw.diffuse.a, 0.0, 1.0);
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
    }
    if (code == 22) {
        // Solid opaque non-see-through Star Wars war-room tactical holoprojector (`pr_mal_holo_projection`):
        // full depth_write=true with deep midnight-navy-cyan opaque core + crisp glowing cyan scanlines,
        // topographic contour bands, and luminous Fresnel edges (ZERO see-through bleed from windows/Relay Officer!).
        let n_len_sq = dot(in.world_normal, in.world_normal);
        var n = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-10);
        if (!front_facing) {
            n = -n;
        }
        let view_dir = normalize(globals.camera.xyz - in.world_pos);
        let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
        let rim = pow(1.0 - ndotv, 1.80);
        let scan = 0.78 + 0.22 * sin(in.local_pos.z * 168.0 - globals.misc.x * 4.2);
        let local_r = length(in.local_pos.xy);
        let is_globe = local_r < 0.265 && in.local_pos.z > 0.305 && in.local_pos.z < 0.785;
        var col: vec3<f32>;
        if (is_globe) {
            // Solid Malachor V tactical globe: deep midnight-navy opaque base + surface terrain crags
            // + crisp cyan latitude/longitude tactical grid + bright glowing electric-cyan rim!
            let topo = trauma_fbm(in.local_pos * 16.5 + vec3<f32>(1.2, 2.4, 0.7));
            let lat_line = smoothstep(0.90, 0.985, abs(sin(in.local_pos.z * 42.0)));
            let az = atan2(in.local_pos.y, in.local_pos.x);
            let lon_line = smoothstep(0.92, 0.99, abs(sin(az * 6.0)));
            let grid = max(lat_line, lon_line);
            let deep_core = vec3<f32>(0.032, 0.145, 0.265) * (0.62 + 0.78 * topo);
            let grid_glow = vec3<f32>(0.18, 0.84, 0.98) * grid * 0.44;
            let rim_glow = vec3<f32>(0.24, 0.90, 1.00) * rim * 0.82;
            col = (deep_core + grid_glow + rim_glow) * scan;
        } else {
            // Solid orbital coordinate rings, gravity well emitters & holo arcs: crisp cyan-edged solid bars!
            let ring_base = vec3<f32>(0.065, 0.34, 0.56) * (0.55 + 0.45 * ndotv);
            let ring_rim = vec3<f32>(0.24, 0.88, 1.00) * (0.34 + 0.62 * rim);
            col = (ring_base + ring_rim) * scan;
        }
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    // Uniform-gated secondary texture fetches: all `code` / `draw.params` predicates are
    // uniform and precede any non-uniform alpha-test discard, eliminating 2-4 unused
    // lightmap/holotex/envmap fetches per fragment on standard room & character meshes.
    let is_holo = (code == 13 || code == 14);
    var lightmap = vec4<f32>(0.0);
    if (!is_holo && (code == 1 || code == 3 || code == 7 || code == 9 || draw.params.x > 0.5)) {
        lightmap = textureSample(lightmap_tex, tex_sampler, in.uv1);
    }
    var env = vec4<f32>(0.0);
    // The program the dispatcher bound, on the textures its mode bound: unit 1 the lightmap (0x1a, 0x39, and
    // 0x16's and 0x3b's), the environment map (0x13, 0x14, 0x4f, 0x34, 0x3a) or Holotex (0x4b, 0x4c, bound in the
    // lightmap's slot); unit 2 the environment map of 0x16 and 0x3b. c0.a is the part's alpha (the environment
    // programs' env[0]); the secondary colour is the skins' fog factor (below).
    var t1 = lightmap;
    if (is_holo) {
        // Sample Holotex with a slight negative mip bias so scanlines stay crisp without harsh aliasing.
        t1 = textureSampleBias(lightmap_tex, tex_sampler, in.uv1, -1.25);
    } else if (code == 2 || code == 3 || code == 5 || code == 8 || code == 9 || code == 12 || code == 15) {
        let r_len_sq = dot(in.reflection, in.reflection);
        let r = select(vec3<f32>(0.0, 0.0, 1.0), in.reflection * inverseSqrt(r_len_sq), r_len_sq > 1e-10);
        if (draw.params.y > 1.5) {
            env = textureSample(env_2d, tex_sampler, r.xy);
        } else {
            env = textureSample(env_cube, tex_sampler, r);
        }
        if (code != 3 && code != 9) {
            t1 = env;
        }
    }
    // The secondary colour: a skin's fog by hand (RenderSkinnedVP, src/skin_vp.wgsl): (distance - fog start) *
    // fog.params.w, clamped as a colour; program.z and .w the GL fog start and end its vertex program reads.
    var v1 = vec4<f32>(0.0);
    if (draw.program.y > 0.5) {
        v1.x = clamp((in.fog_distance - draw.program.z) / max(draw.program.w - draw.program.z, 1e-6), 0.0, 1.0);
    }
    let fp = FpIn(tex, t1, env, in.colour, v1, vec4<f32>(0.0, 0.0, 0.0, in.colour.a), draw.c1, draw.c7);
    let out = fp_program(code, fp);
    var rgb = out.rgb;
    var alpha = out.a;
    // Material::SetBlendingMode: GL_GREATER against 0, or the area's AlphaTest for
    // punch-through.
    if (alpha <= draw.params.z) {
        discard;
    }
    // Pitch-Black Shadow Apparition mode (`draw.trauma.w < -0.5`, e.g. `261tel` "The White Silence"
    // shadowed Atris vision `pr_261_shadow`): 100% blacked-out velvety obsidian humanoid silhouette
    // with zero skin/cloth/eye bleed, faint pale-ice/violet Fresnel rim, subtle dark-Force
    // turbulence, and consistent distance fog across both skinned body and attached head meshes.
    if (draw.trauma.w < -0.5) {
        let wn_len_sq = dot(in.world_normal, in.world_normal);
        var n_app = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(wn_len_sq), wn_len_sq > 1e-8);
        if (!front_facing) {
            n_app = -n_app;
        }
        let to_cam = globals.camera.xyz - in.world_pos;
        let cam_len_sq = dot(to_cam, to_cam);
        let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_len_sq), cam_len_sq > 1e-8);
        let fres = pow(clamp(1.0 - abs(dot(n_app, view_dir)), 0.0, 1.0), 3.2);
        let turb = trauma_noise3(in.world_pos * 4.5 + vec3<f32>(0.0, 0.0, -globals.misc.x * 0.65));
        let void_core = vec3<f32>(0.012, 0.012, 0.018) * (0.85 + 0.30 * turb);
        let rim_col = vec3<f32>(0.68, 0.74, 0.96) * (0.09 * fres * (0.78 + 0.44 * turb));
        var app_rgb = void_core + rim_col;
        if (globals.fog.z >= 0.5) {
            let f = clamp((globals.fog.y - in.fog_distance) / max(globals.fog.y - globals.fog.x, 1e-6), 0.0, 1.0);
            app_rgb = mix(globals.fog_colour.rgb, app_rgb, f);
        }
        if (draw.extra.w > 1.5) {
            alpha = draw.diffuse.a;
        }
        return vec4<f32>(clamp(app_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
    }
    // Neon signage pulse & emissive boost (Nar Shaddaa / glowing props; skipped in holograms & Force Sight).
    if (code != 13 && code != 14 && globals.misc.z <= 0.5
        && (abs(draw.sun_flags.z - 1.0) > 0.001 || draw.sun_flags.y > 0.001))
    {
        let pulse = select(
            1.0,
            0.72 + 0.28 * sin(globals.misc.x * draw.sun_flags.y * 6.2831853),
            draw.sun_flags.y > 0.001
        );
        rgb = rgb * draw.sun_flags.z * pulse;
    }
    // Planetary directional sunlight, 9-tap tent PCF shadow map, hemisphere bounce, and non-character
    // surface micro-detail / subtle sunlit specular glint & Fresnel sheen.
    if (code != 13 && code != 14 && globals.misc.z <= 0.5
        && abs(draw.extra.w - 1.0) > 0.25
        && draw.sun_flags.w > 0.5
        && globals.misc.w > 0.5)
    {
        let wn_len_sq = dot(in.world_normal, in.world_normal);
        let n_world = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(wn_len_sq), wn_len_sq > 1e-8);
        let raw_ndl = dot(n_world, globals.sun_dir.xyz);
        let n_dot_sun = max(raw_ndl, 0.0);
        let sun_mag = clamp(max(globals.sun_colour.r, max(globals.sun_colour.g, globals.sun_colour.b)), 0.0, 1.0);
        let shadow_weight = clamp(globals.sun_dir.w, 0.0, 1.0);
        let ib = clamp(globals.hemi_ground.w, 0.0, 1.0);
        let is_emissive = max(draw.emissive.r, max(draw.emissive.g, draw.emissive.b)) > 0.35 || draw.sun_flags.z > 1.05;

        var lit_vis = 1.0;
        var spec_tint = globals.sun_colour.rgb;
        var spec_scale = 0.08;
        var spec_pow = 32.0;
        var lm_gate = 1.0;

        if (ib > 0.001) {
            // Enclosed ship / station interior lighting & ceiling-clipped real-time shadows:
            // preserve downward-facing ceilings & glowing lamp/computer surfaces, extract each
            // room's exact local fixture hue & light-pool mask from its baked lightmap, and
            // carve crisp grounded shadows beneath characters, seats, bulkheads, and props.
            let non_ceil = smoothstep(-0.55, -0.10, n_world.z);
            let rgb_peak = max(rgb.r, max(rgb.g, rgb.b));
            let emissive_guard = select(1.0 - smoothstep(0.68, 0.88, rgb_peak), 0.0, is_emissive);
            let lm_luma = dot(lightmap.rgb, vec3<f32>(0.30, 0.59, 0.11));
            lm_gate = select(0.85, clamp(lm_luma * 2.2, 0.16, 1.0), draw.params.x > 0.5);
            let pool_mask = select(0.75, smoothstep(0.12, 0.58, lm_luma), draw.params.x > 0.5);
            let fixture_col = select(
                vec3<f32>(1.0),
                clamp(lightmap.rgb / max(lm_luma, 0.16), vec3<f32>(0.58), vec3<f32>(1.42)),
                draw.params.x > 0.5
            );
            // Skip 9-tap PCF on interior ceilings and bright/emissive fixtures (bit-identical).
            var sun_vis = 1.0;
            if (non_ceil > 0.001 && emissive_guard > 0.001) {
                sun_vis = sample_sun_shadow(in.world_pos, n_world);
            }
            lit_vis = mix(1.0, sun_vis, non_ceil * emissive_guard);

            // Energy-conserving interior base scaling driven gently by room hemisphere mood:
            // dark/smoky interiors (e.g. `207tel` Cantina) mute non-emissive walls & floors so
            // glowing bar trims, bottles, Pazaak tables & amber sconce pools pop, while bright
            // lightmapped stations stay grounded and dark brushed-metal ships keep rich contrast.
            let hemi_luma = dot(globals.hemi_sky.rgb, vec3<f32>(0.30, 0.59, 0.11));
            let mood_scale = mix(0.68, 0.94, smoothstep(0.07, 0.24, hemi_luma));
            let base_scale = mix(1.0, mood_scale, emissive_guard);
            let shadow_atten = mix(1.0 - shadow_weight * 0.46 * non_ceil * emissive_guard, 1.0, lit_vis);
            let n_dot_key = clamp(raw_ndl * 0.70 + 0.30, 0.0, 1.0);
            let key_col = select(globals.sun_colour.rgb, vec3<f32>(0.50, 0.54, 0.58), sun_mag <= 0.01);
            // Scale local fixture throw by lightmap headroom so darker brushed-metal decks (like
            // the Ebon Hawk) gain rich chromatic fixture pools while already-bright baked rooms
            // (like Telos Citadel Station) stay crisp and tactile without bleaching to chalk.
            let lm_headroom = select(0.70, mix(1.0, 0.38, smoothstep(0.32, 0.78, lm_luma)), draw.params.x > 0.5);
            let pool_throw = tex.rgb * fixture_col * key_col
                * ((0.14 + 0.48 * n_dot_key) * (0.14 + 0.86 * pool_mask) * ib * 0.68 * lm_headroom * lit_vis * emissive_guard);

            let hemi_t = clamp(n_world.z * 0.5 + 0.5, 0.0, 1.0);
            let hemi_fill = mix(globals.hemi_ground.rgb, globals.hemi_sky.rgb, hemi_t);
            let hemi_add = tex.rgb * hemi_fill * (0.055 * lm_gate * emissive_guard);

            rgb = rgb * (base_scale * shadow_atten) + pool_throw + hemi_add;
            spec_tint = key_col * fixture_col;
            spec_scale = 0.085 * ib * (0.25 + 0.75 * pool_mask) * non_ceil * emissive_guard;
            spec_pow = 36.0;
        } else {
            // Outdoor planetary directional sunlight & 9-tap tent PCF shadows.
            // Skip 9-tap PCF on emissive signage and sun-averted backfaces (raw_ndl <= -0.04).
            var sun_vis = 1.0;
            if (!is_emissive && sun_mag > 0.01 && raw_ndl > -0.04) {
                sun_vis = sample_sun_shadow(in.world_pos, n_world);
            }
            lit_vis = sun_vis * smoothstep(-0.04, 0.14, raw_ndl);
            lm_gate = select(
                1.0,
                clamp(dot(lightmap.rgb, vec3<f32>(0.30, 0.59, 0.11)) * 2.2, 0.14, 1.0),
                draw.params.x > 0.5
            );
            let base_scale = mix(1.0, 0.74, sun_mag * lm_gate);
            let shadow_atten = mix(1.0, mix(1.0 - shadow_weight * 0.56 * lm_gate, 1.0, lit_vis), sun_mag);
            let sun_add = tex.rgb * globals.sun_colour.rgb * (n_dot_sun * sun_vis * lm_gate * 0.50);

            let hemi_t = clamp(n_world.z * 0.5 + 0.5, 0.0, 1.0);
            let hemi_fill = mix(globals.hemi_ground.rgb, globals.hemi_sky.rgb, hemi_t);
            let hemi_scale = select(0.18, mix(0.14, 0.26, 1.0 - lit_vis), sun_mag > 0.01);
            let hemi_add = tex.rgb * hemi_fill * (hemi_scale * lm_gate);

            rgb = rgb * (base_scale * shadow_atten) + sun_add + hemi_add;
        }

        // Non-character micro-detail & opaque-only Fresnel / sunlit or overhead-fixture specular glint.
        if (draw.sun_flags.x > 0.5 && globals.fog.w > 0.001) {
            let detail_str = clamp(globals.fog.w, 0.0, 0.5);
            let n_hi = trauma_noise3(in.world_pos * 10.5);
            let grain = 1.0 + (n_hi - 0.5) * 0.11 * (detail_str / 0.30);
            rgb *= grain;
            if (draw.extra.w > 1.5 && draw.params.z < 0.0 && draw.diffuse.a > 0.99) {
                let to_cam = globals.camera.xyz - in.world_pos;
                let cam_len_sq = dot(to_cam, to_cam);
                let v = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_len_sq), cam_len_sq > 1e-8);
                let fres = pow(clamp(1.0 - max(dot(n_world, v), 0.0), 0.0, 1.0), 4.2);
                let sheen_col = max(globals.hemi_sky.rgb, vec3<f32>(0.20, 0.23, 0.28));
                let sheen_scale = select(0.11, 0.032, ib > 0.001);
                rgb += sheen_col * fres * sheen_scale * (detail_str / 0.30) * mix(0.35, 1.0, lit_vis);
                if (sun_mag > 0.01 || ib > 0.001) {
                    let half_raw = globals.sun_dir.xyz + v;
                    let half_len_sq = dot(half_raw, half_raw);
                    let half_v = select(n_world, half_raw * inverseSqrt(half_len_sq), half_len_sq > 1e-8);
                    let spec_gate = select(sun_mag * lm_gate, 1.0, ib > 0.001);
                    let sun_spec = pow(max(dot(n_world, half_v), 0.0), spec_pow) * lit_vis * spec_gate;
                    rgb += spec_tint * (sun_spec * spec_scale * (detail_str / 0.30));
                }
            }
        }

        // Soft shoulder rolloff keeps non-emissive surfaces below glow.rs bloom threshold (0.847).
        if (!is_emissive) {
            let peak = max(rgb.r, max(rgb.g, rgb.b));
            if (peak > 0.66) {
                let excess = peak - 0.66;
                let compressed = 0.66 + (0.175 * excess) / (excess + 0.175);
                rgb = rgb * (compressed / peak);
            }
        }
    } else if (globals.misc.w > 0.5 && draw.sun_flags.x > 0.5 && abs(draw.extra.w - 1.0) > 0.25) {
        // Also keep non-emissive env-mapped outdoor snow/ice surfaces (e.g. `261teld` snowdrifts)
        // strictly below glow.rs's 0.847 green/blue bloom threshold so sunlit drifts never glow cyan.
        let is_em = max(draw.emissive.r, max(draw.emissive.g, draw.emissive.b)) > 0.35 || draw.sun_flags.z > 1.05;
        if (!is_em) {
            let peak = max(rgb.r, max(rgb.g, rgb.b));
            if (peak > 0.66) {
                let excess = peak - 0.66;
                let compressed = 0.66 + (0.170 * excess) / (excess + 0.170);
                rgb = rgb * (compressed / peak);
            }
        }
    }
    rgb = apply_creature_trauma(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), tex.rgb, in.local_pos);
    if (draw.polar_snow.x > 0.001 && draw.polar_snow.y >= 0.5) {
        let wn_sq_p = dot(in.world_normal, in.world_normal);
        var n_p = select(vec3<f32>(0.0, 0.0, 1.0), in.world_normal * inverseSqrt(wn_sq_p), wn_sq_p > 1e-8);
        if (!front_facing) {
            n_p = -n_p;
        }
        rgb = apply_polar_snow_srgb(
            rgb,
            in.world_pos,
            in.local_pos,
            n_p,
            globals.camera.xyz,
            globals.sun_dir.xyz,
            draw.polar_snow,
        );
    }
    rgb = fog(rgb, in.fog_distance);
    if (draw.extra.w > 1.5) {
        alpha = draw.diffuse.a;
    }
    return vec4<f32>(rgb, alpha);
}

// RGBA8 colours and texture coordinates, drawn without lighting through fixed-function
// GL_MODULATE (texture * colour), fogged unless Lighten. draw.params.z is the alpha test
// reference (Punch-Through), draw.extra.z whether fog applies.

struct ParticleIn {
    @location(0) position: vec3<f32>,
    @location(1) colour: vec4<f32>,
    @location(2) uv: vec2<f32>,
};

struct ParticleOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) fog_distance: f32,
};

@vertex
fn vs_particle(v: ParticleIn) -> ParticleOut {
    var out: ParticleOut;
    out.clip = globals.view_proj * vec4<f32>(v.position, 1.0);
    out.colour = v.colour;
    out.uv = v.uv;
    out.fog_distance = length(v.position - globals.camera.xyz);
    return out;
}

@fragment
fn fs_particle(in: ParticleOut) -> @location(0) vec4<f32> {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv);
    var rgb = tex.rgb * in.colour.rgb;
    var alpha = tex.a * in.colour.a;
    if (draw.params.z > 0.0 && alpha <= draw.params.z) {
        discard;
    }
    rgb = fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, alpha);
}

// Shadow volumes: positions only, into the stencil.
@vertex
fn vs_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return globals.view_proj * vec4<f32>(position, 1.0);
}

@fragment
fn fs_shadow() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
