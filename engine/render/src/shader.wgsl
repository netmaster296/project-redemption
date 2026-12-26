// Main scene mesh, particle, and shadow-volume shaders:
// - vertex: per-vertex lighting, radial eye-distance fog coordinate, and environment reflection;
// - fragment: selects a combiner program from arb_modes.wgsl (prepended by gpu.rs) by the
//   draw's `program` code (`src/arb_dispatch.rs`), or fixed-function texture * colour when 0.

struct Globals {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    fog_colour: vec4<f32>,
    // near, far, enabled (0/1), unused
    fog: vec4<f32>,
    misc: vec4<f32>,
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
    // 3D model-bound trauma: x = blood, y = bruise, z = burn, w = is_head (1.0 on attached heads).
    trauma: vec4<f32>,
    // Up to 4 localized model-space wounds: xyz = local center, w = signed radius (+blood, -saber burn).
    wounds: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var tex_sampler: sampler;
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
        let attenuation = 1.0 / (1.0 + light.position.w * d2);
        let n_dot_l = max(dot(normal, dir), 0.0);
        colour += attenuation * light.ambient.rgb * draw.ambient.rgb;
        colour += attenuation * n_dot_l * light.diffuse.rgb * draw.diffuse.rgb;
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
    return out;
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
    var has_wounds = false;
    for (var k = 0; k < 4; k++) {
        if (abs(draw.wounds[k].w) > 0.001) {
            has_wounds = true;
        }
    }
    if (blood + bruise + burn <= 0.001 && !has_wounds) {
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
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if (draw.diffuse.a <= 0.001) {
        discard;
    }
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lightmap = textureSample(lightmap_tex, tex_sampler, in.uv1);
    // Sample Holotex with a slight negative mip bias so scanlines stay crisp without harsh aliasing.
    let holotex = textureSampleBias(lightmap_tex, tex_sampler, in.uv1, -1.25);
    let r_len_sq = dot(in.reflection, in.reflection);
    let r = select(vec3<f32>(0.0, 0.0, 1.0), in.reflection * inverseSqrt(r_len_sq), r_len_sq > 1e-10);
    let env_c = textureSample(env_cube, tex_sampler, r);
    let env_f = textureSample(env_2d, tex_sampler, r.xy);
    var env = env_c;
    if (draw.params.y > 1.5) {
        env = env_f;
    }
    // The program the dispatcher bound, on the textures its mode bound: unit 1 the lightmap (0x1a, 0x39, and
    // 0x16's and 0x3b's), the environment map (0x13, 0x14, 0x4f, 0x34, 0x3a) or Holotex (0x4b, 0x4c, bound in the
    // lightmap's slot); unit 2 the environment map of 0x16 and 0x3b. c0.a is the part's alpha (the environment
    // programs' env[0]); the secondary colour is the skins' fog factor (below).
    let code = i32(draw.program.x + 0.5);
    var t1 = lightmap;
    if (code == 13 || code == 14) {
        t1 = holotex;
    } else if (code == 2 || code == 5 || code == 8 || code == 12 || code == 15) {
        t1 = env;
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
    rgb = apply_creature_trauma(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), tex.rgb, in.local_pos);
    rgb = fog(rgb, in.fog_distance);
    if (draw.extra.w > 1.5) {
        alpha = 1.0;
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
