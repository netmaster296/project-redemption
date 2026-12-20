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
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    let normal = normalize((draw.model * vec4<f32>(v.normal, 0.0)).xyz);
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

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if (draw.diffuse.a <= 0.001) {
        discard;
    }
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv0);
    let lightmap = textureSample(lightmap_tex, tex_sampler, in.uv1);
    // Sample Holotex with a slight negative mip bias so scanlines stay crisp without harsh aliasing.
    let holotex = textureSampleBias(lightmap_tex, tex_sampler, in.uv1, -1.25);
    let r = normalize(in.reflection);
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
    rgb = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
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
