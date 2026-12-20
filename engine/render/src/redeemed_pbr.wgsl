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
    // near, far, enabled (0/1), unused
    fog: vec4<f32>,
    // time, gamma exponent, Force sight (1 on), unused
    misc: vec4<f32>,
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
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var tex_sampler: sampler;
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
};

@vertex
fn vs_pbr(v: PbrVertexIn) -> PbrVertexOut {
    var out: PbrVertexOut;
    let world = draw.model * vec4<f32>(v.position, 1.0);
    out.clip = globals.view_proj * world;
    out.world_pos = world.xyz;
    let n = (draw.model * vec4<f32>(v.normal, 0.0)).xyz;
    let t = (draw.model * vec4<f32>(v.tangent.xyz, 0.0)).xyz;
    let n_len = length(n);
    let t_len = length(t);
    out.world_normal = select(vec3<f32>(0.0, 0.0, 1.0), n / n_len, n_len > 1e-6);
    out.world_tangent = vec4<f32>(
        select(vec3<f32>(1.0, 0.0, 0.0), t / t_len, t_len > 1e-6),
        v.tangent.w
    );
    out.uv0 = v.uv0;
    out.fog_distance = length(world.xyz - globals.camera.xyz);
    return out;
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
    if (globals.fog.z < 0.5 || draw.hemi_sky.w < 0.5) {
        return colour;
    }
    let f = clamp((globals.fog.y - distance) / max(globals.fog.y - globals.fog.x, 1e-6), 0.0, 1.0);
    return mix(globals.fog_colour.rgb, colour, f);
}

@fragment
fn fs_pbr(in: PbrVertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let base_sample = textureSample(base_color_tex, tex_sampler, in.uv0);
    let alpha = base_sample.a * draw.base_color.a;
    if (draw.emissive_alpha.w >= 0.0 && alpha < draw.emissive_alpha.w) {
        discard;
    }
    if (alpha <= 0.001) {
        discard;
    }

    let albedo = srgb_to_linear(base_sample.rgb) * srgb_to_linear(draw.base_color.rgb);
    let mr_sample = textureSample(metallic_roughness_tex, tex_sampler, in.uv0);
    let occ_sample = textureSample(occlusion_tex, tex_sampler, in.uv0).r;
    let emissive_sample = srgb_to_linear(textureSample(emissive_tex, tex_sampler, in.uv0).rgb);

    // Clamp minimum roughness to 0.10 to keep highlights grounded and MSAA-clean.
    let roughness = clamp(mr_sample.g * draw.pbr_params.y, 0.10, 1.0);
    let metallic = clamp(mr_sample.b * draw.pbr_params.x, 0.0, 1.0);
    let ao = mix(1.0, occ_sample, clamp(draw.pbr_params.w, 0.0, 1.0));

    // Construct orthonormal TBN and apply tangent-space normal map.
    var n_geom = normalize(in.world_normal);
    if (!front_facing) {
        n_geom = -n_geom;
    }
    let t_raw = in.world_tangent.xyz - n_geom * dot(in.world_tangent.xyz, n_geom);
    let t_len_sq = dot(t_raw, t_raw);
    var n = n_geom;
    if (t_len_sq > 1e-6) {
        let t = t_raw * inverseSqrt(t_len_sq);
        let b = cross(n_geom, t) * select(1.0, -1.0, in.world_tangent.w < 0.0);
        let nm_tex = textureSample(normal_tex, tex_sampler, in.uv0).xyz * 2.0 - vec3<f32>(1.0);
        var ts = vec3<f32>(nm_tex.xy * draw.pbr_params.z, nm_tex.z);
        // Reconstruct Z if normal map was stored with 2 channels or unnormalized.
        let xy2 = dot(ts.xy, ts.xy);
        if (ts.z <= 0.0 && xy2 < 1.0) {
            ts.z = sqrt(max(1.0 - xy2, 0.0));
        }
        let ts_n = normalize(ts);
        n = normalize(t * ts_n.x + b * ts_n.y + n_geom * ts_n.z);
    }

    let v = normalize(globals.camera.xyz - in.world_pos);
    let n_dot_v = max(dot(n, v), 0.001);

    // Matte dielectric restraint: keep weathered Jedi wool & linen fabrics softly matte (never shiny plastic).
    let fabric_damp = mix(1.0, 0.55, smoothstep(0.55, 0.85, roughness));
    let dielectric_f0 = vec3<f32>(0.04 * fabric_damp);
    let f0 = mix(dielectric_f0, albedo, metallic);

    // Gentle warm subsurface skin wrap active only in the natural skin roughness/dielectric band.
    let skin_band = (1.0 - smoothstep(0.02, 0.12, metallic))
                  * smoothstep(0.32, 0.42, roughness)
                  * (1.0 - smoothstep(0.62, 0.78, roughness))
                  * draw.hemi_ground.w;
    let sss_tint = vec3<f32>(0.95, 0.38, 0.24);

    let a = roughness * roughness;
    let a2 = max(a * a, 1e-4);

    var direct_lo = vec3<f32>(0.0);
    var extra_ambient = vec3<f32>(0.0);
    let light_count = i32(draw.ambient_info.w + 0.5);

    for (var i = 0; i < 6; i++) {
        if (i >= light_count) {
            break;
        }
        let light = draw.lights[i];
        let to_light = light.position.xyz - in.world_pos;
        let d2 = dot(to_light, to_light);
        let l = to_light * inverseSqrt(max(d2, 1e-12));
        // Authentic KOTOR II radial attenuation: 1 / (1 + 4.5 d^2 / r^2).
        let atten = select(1.0 / (1.0 + light.position.w * d2), 1.0, light.diffuse.w > 0.5);

        extra_ambient += light.ambient.rgb * atten;

        let radiance = light.diffuse.rgb * atten;
        let max_rad = max(radiance.r, max(radiance.g, radiance.b));
        if (max_rad < 1e-4) {
            continue;
        }

        let raw_n_dot_l = dot(n, l);
        let n_dot_l = max(raw_n_dot_l, 0.0);

        if (n_dot_l > 0.0) {
            let h = normalize(v + l);
            let n_dot_h = max(dot(n, h), 0.0);
            let h_dot_v = max(dot(h, v), 0.0);

            let ndf = ggx_ndf(n_dot_h, a2);
            let geom = smith_ggx_geom(n_dot_v, n_dot_l, roughness);
            let fres = fresnel_schlick(h_dot_v, f0);

            let spec = (ndf * geom * fres) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
            let kd = (vec3<f32>(1.0) - fres) * (1.0 - metallic);
            // Scale by PI so 1.0 KOTOR II area/saber lights match surrounding room exposure cleanly.
            direct_lo += (kd * albedo + spec * PI * 0.85) * radiance * n_dot_l;
        }

        // Subtle warm wrap-diffuse skin subsurface scatter across terminator.
        if (skin_band > 0.001) {
            let wrap = clamp((raw_n_dot_l + 0.30) / 1.30, 0.0, 1.0);
            let scatter = max(wrap - n_dot_l, 0.0);
            direct_lo += albedo * sss_tint * radiance * (scatter * 0.28 * skin_band);
        }
    }

    // Grounded KOTOR II hemisphere ambient (+Z up): cool-sky top / warm-ground bounce anchored to room ambient.
    let hemi_t = clamp(n.z * 0.5 + 0.5, 0.0, 1.0);
    let hemi_env = mix(draw.hemi_ground.rgb, draw.hemi_sky.rgb, hemi_t) + extra_ambient;
    let k_s_env = fresnel_schlick(n_dot_v, f0) * (1.0 - roughness * 0.65);
    let k_d_env = (vec3<f32>(1.0) - k_s_env) * (1.0 - metallic);
    let ambient_diff = k_d_env * albedo * hemi_env * ao;

    // Restrained metallic/glossy environment reflection from hemisphere gradient (no harsh mirror chrome).
    let refl = reflect(-v, n);
    let refl_t = clamp(refl.z * 0.5 + 0.5, 0.0, 1.0);
    let env_spec_col = mix(draw.hemi_ground.rgb * 0.85, draw.hemi_sky.rgb * 1.15, refl_t);
    let ambient_spec = k_s_env * env_spec_col * ao * (0.45 + 0.55 * metallic);

    // Subtle, grounded Fresnel edge separation matching room ambience (never loud neon!).
    let rim_pow = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), 4.2);
    let rim_col = mix(draw.hemi_sky.rgb, vec3<f32>(0.55, 0.62, 0.72), 0.25);
    let rim = rim_col * (rim_pow * 0.11 * (1.0 - roughness * 0.55) * ao);

    let emissive = emissive_sample * srgb_to_linear(draw.emissive_alpha.rgb);

    var linear_col = ambient_diff + ambient_spec + direct_lo + rim + emissive;

    // Gentle shoulder roll-off keeps midtones faithful to vanilla KOTOR II while preventing harsh clipping.
    let peak = max(linear_col.r, max(linear_col.g, linear_col.b));
    linear_col = linear_col / (1.0 + 0.22 * peak);

    var rgb = linear_to_srgb(linear_col);
    rgb = apply_fog(rgb, in.fog_distance);
    return vec4<f32>(rgb, alpha);
}
