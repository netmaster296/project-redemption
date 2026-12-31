// Skinned-mesh vertex program evaluation on the GPU (positions, normals, fog, and reflection/hologram UVs).
//
// The skin: vertex.attrib[4] holds four bone slots and vertex.attrib[1] four weights (as stored: not renormalized);
// each slot picks three rows of program.env[18..68] (A0 = floor(slot * env[16].z), env[16] = (0, 2, 3, 1)), the
// position is the weighted sum of the rows' DP4s and the normal of their DP3s. The fog coordinate is the eye
// distance |modelview * p|; the secondary colour's x is (distance - fog start) * fog.params.w, the fog factor the
// fragment programs 3 and 0x14 lerp the fog colour with.

struct SkinVpIn {
    position: vec4<f32>,
    normal: vec4<f32>,
    // vertex.attrib[1] and vertex.attrib[4].
    weights: vec4<f32>,
    slots: vec4<f32>,
    tex0: vec4<f32>,
};

struct SkinVpState {
    // state.matrix.modelview[0] and state.matrix.mvp, by rows.
    mv: array<vec4<f32>, 4>,
    mvp: array<vec4<f32>, 4>,
    // state.fog.params: (density, start, end, 1 / (end - start)).
    fog: vec4<f32>,
    // program.env[16], env[89..92] (the camera frame), env[18..68] (the bones' rows).
    env16: vec4<f32>,
    env89: array<vec4<f32>, 4>,
    bones: array<vec4<f32>, 51>,
};

struct SkinVpOut {
    position: vec4<f32>,
    fogcoord: f32,
    // result.color.secondary.x.
    secondary: f32,
    tex0: vec4<f32>,
    // result.texcoord[1] (x and y only for the hologram skin).
    tex1: vec4<f32>,
};

fn skin_dp3(a: vec4<f32>, b: vec4<f32>) -> f32 {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

// RSQ takes the absolute value (ARB_vertex_program).
fn skin_rsq(x: f32) -> f32 {
    return inverseSqrt(abs(x));
}

// The skinned position (vReg9, w = env[16].w) and normal (vReg10) of the three texts' common start.
struct Skinned {
    position: vec4<f32>,
    normal: vec4<f32>,
};

fn skin_bones(v: SkinVpIn, s: SkinVpState) -> Skinned {
    var bones = s.bones;
    var r0 = v.slots * s.env16.zzzz;
    var p: array<vec4<f32>, 4>;
    var n: array<vec4<f32>, 4>;
    for (var k = 0; k < 4; k++) {
        // ARL A0.x, vReg0.k: floor.
        let a = i32(floor(r0[k]));
        let b0 = bones[clamp(a, 0, 50)];
        let b1 = bones[clamp(a + 1, 0, 50)];
        let b2 = bones[clamp(a + 2, 0, 50)];
        p[k] = vec4<f32>(dot(v.position, b0), dot(v.position, b1), dot(v.position, b2), 0.0);
        n[k] = vec4<f32>(skin_dp3(v.normal, b0), skin_dp3(v.normal, b1), skin_dp3(v.normal, b2), 0.0);
    }
    // MUL, then three MADs.
    var pos = v.weights.x * p[0];
    pos = p[1] * v.weights.y + pos;
    pos = p[2] * v.weights.z + pos;
    pos = p[3] * v.weights.w + pos;
    pos.w = s.env16.w;
    var nrm = v.weights.x * n[0];
    nrm = n[1] * v.weights.y + nrm;
    nrm = n[2] * v.weights.z + nrm;
    nrm = n[3] * v.weights.w + nrm;
    return Skinned(pos, nrm);
}

// The common middle: the clip position, the normal in eye space (normalized, w the RSQ times itself), the eye-space
// position (w = modelview[3].w) and the fog outputs.
struct SkinEye {
    clip: vec4<f32>,
    normal: vec4<f32>,
    eye: vec4<f32>,
    distance: f32,
    secondary: f32,
};

fn skin_eye(k: Skinned, s: SkinVpState) -> SkinEye {
    let clip = vec4<f32>(dot(s.mvp[0], k.position), dot(s.mvp[1], k.position), dot(s.mvp[2], k.position), dot(s.mvp[3], k.position));
    var nw = vec4<f32>(skin_dp3(s.mv[0], k.normal), skin_dp3(s.mv[1], k.normal), skin_dp3(s.mv[2], k.normal), 0.0);
    nw.w = skin_dp3(nw, nw);
    nw.w = skin_rsq(nw.w);
    nw = nw * nw.w;
    let eye = vec4<f32>(dot(s.mv[0], k.position), dot(s.mv[1], k.position), dot(s.mv[2], k.position), s.mv[3].w);
    // DP3, RSQ, RCP.
    let d = 1.0 / skin_rsq(skin_dp3(eye, eye));
    let secondary = (-s.fog.y + d) * s.fog.w;
    return SkinEye(clip, nw, eye, d, secondary);
}

fn vp_skin_plain(v: SkinVpIn, s: SkinVpState) -> SkinVpOut {
    let e = skin_eye(skin_bones(v, s), s);
    return SkinVpOut(e.clip, e.distance, e.secondary, v.tex0, vec4<f32>(0.0));
}

// times env[16].wxwx: (sqrt(x^2 + z^2), z) of the world position with env[16] = (0, 2, 3, 1).
fn vp_skin_holo(v: SkinVpIn, s: SkinVpState) -> SkinVpOut {
    let e = skin_eye(skin_bones(v, s), s);
    let w = vec4<f32>(dot(e.eye, s.env89[3]), dot(e.eye, s.env89[2]), dot(e.eye, s.env89[1]), dot(e.eye, s.env89[0]));
    var t = w * s.env16.wxwx;
    t.w = 1.0 / skin_rsq(skin_dp3(t, t));
    return SkinVpOut(e.clip, e.distance, e.secondary, v.tex0, vec4<f32>(t.w, w.z, 0.0, 0.0));
}

// N the eye-space normal), normalized, rotated to the world by env[92..90]; w = env[16].w.
fn vp_skin_cube(v: SkinVpIn, s: SkinVpState) -> SkinVpOut {
    let e = skin_eye(skin_bones(v, s), s);
    let r0 = skin_dp3(e.normal, -e.eye);
    let r1 = r0 * e.normal;
    let r2 = r1 * s.env16.y;
    var r3 = e.eye + r2;
    r3.w = skin_dp3(r3, r3);
    r3.w = skin_rsq(r3.w);
    r3 = r3 * r3.w;
    let r4 = vec4<f32>(skin_dp3(s.env89[3], r3), skin_dp3(s.env89[2], r3), skin_dp3(s.env89[1], r3), s.env16.w);
    return SkinVpOut(e.clip, e.distance, e.secondary, v.tex0, r4);
}

fn vp_skin(code: i32, v: SkinVpIn, s: SkinVpState) -> SkinVpOut {
    switch code {
        case 1: { return vp_skin_holo(v, s); }
        case 2: { return vp_skin_cube(v, s); }
        default: { return vp_skin_plain(v, s); }
    }
}

// ============================================================================
// Telos Polar Plateau (`261tel`) Real-Time Model Snow Accumulation & Sparkle
//
// Shared canonical WGSL evaluation matching `engine/render/src/polar_snow.rs` 1:1.
// Supports skinned bodies/robes (`class=1`), attached heads/hair (`class=2`,
// hairline-biased with strict face/eye protection), headgear/helmets (`class=3`),
// HK-50 assassination droids (`class=4`), and exposed polar props (`class=5`).
//
// `polar_snow` uniform packing (`vec4<f32>`):
//   x = progressive outdoor snow accumulation (0.0..=1.0; 0 disables completely)
//   y = PolarSnowClass code (1 body, 2 head/hair, 3 headgear, 4 HK-50, 5 prop)
//   z = character root ground Z (for height-biased shoulder/crown accumulation)
//   w = icy Fresnel frost-rim weight modulated by Arctic wind gusts (0.0..=1.0)
// ============================================================================

fn polar_snow_hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let d = dot(q, q.yxz + vec3<f32>(33.33));
    return fract((q.x + q.y) * q.z + d * 0.17);
}

fn polar_snow_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec3<f32>(3.0) - 2.0 * f);
    let nx00 = mix(
        polar_snow_hash3(i + vec3<f32>(0.0, 0.0, 0.0)),
        polar_snow_hash3(i + vec3<f32>(1.0, 0.0, 0.0)),
        u.x,
    );
    let nx10 = mix(
        polar_snow_hash3(i + vec3<f32>(0.0, 1.0, 0.0)),
        polar_snow_hash3(i + vec3<f32>(1.0, 1.0, 0.0)),
        u.x,
    );
    let nx01 = mix(
        polar_snow_hash3(i + vec3<f32>(0.0, 0.0, 1.0)),
        polar_snow_hash3(i + vec3<f32>(1.0, 0.0, 1.0)),
        u.x,
    );
    let nx11 = mix(
        polar_snow_hash3(i + vec3<f32>(0.0, 1.0, 1.0)),
        polar_snow_hash3(i + vec3<f32>(1.0, 1.0, 1.0)),
        u.x,
    );
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn polar_snow_fbm3(p: vec3<f32>) -> f32 {
    return polar_snow_noise3(p) * 0.64
        + polar_snow_noise3(p * 2.17 + vec3<f32>(5.3, 2.7, 8.1)) * 0.36;
}

/// Fast vertex-level upward-normal & height exposure helper for skinned vertices.
fn polar_snow_vertex_factor(world_pos: vec3<f32>, world_normal: vec3<f32>, polar_snow: vec4<f32>) -> f32 {
    let accum = clamp(polar_snow.x, 0.0, 1.0);
    if (accum <= 0.001 || polar_snow.y < 0.5) {
        return 0.0;
    }
    let n_len_sq = dot(world_normal, world_normal);
    let n = select(vec3<f32>(0.0, 0.0, 1.0), world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-8);
    let height_rel = max(world_pos.z - polar_snow.z, 0.0);
    let up_w = smoothstep(0.22, 0.76, n.z);
    let h_w = mix(0.32, 1.0, smoothstep(0.65, 1.45, height_rel));
    return clamp(up_w * h_w * accum, 0.0, 0.84);
}

struct PolarSnowPbrResult {
    albedo_lin: vec3<f32>,
    roughness: f32,
    metallic: f32,
    sparkle_lin: vec3<f32>,
    frost_rim_lin: vec3<f32>,
    coverage: f32,
};

fn polar_snow_eval_mask(
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    n: vec3<f32>,
    polar_snow: vec4<f32>,
) -> vec2<f32> {
    let accum = clamp(polar_snow.x, 0.0, 1.0);
    let cls = polar_snow.y;
    let feet_z = polar_snow.z;
    let n_clump = polar_snow_fbm3(local_pos * 18.0 + world_pos * 2.2);
    let n_grain = polar_snow_noise3(local_pos * 54.0 + vec3<f32>(3.1, 7.4, 1.9));
    let flake_breakup = smoothstep(0.36, 0.74, n_clump * 0.62 + n_grain * 0.38);
    let height_rel = max(world_pos.z - feet_z, 0.0);

    var up_lo = 0.38;
    var up_hi = 0.82;
    var region_w = 0.90;
    var max_cov = 0.58;
    var flake_floor = 0.22;
    if (cls < 1.5) {
        // Class 1: Humanoid Body -- crisp powdery snow flecks on shoulders/collar/cloak, subtle boot-cuff dusting.
        let shoulder_bias = smoothstep(0.88, 1.38, height_rel);
        let boot_cuff = (1.0 - smoothstep(0.05, 0.20, height_rel)) * 0.38;
        region_w = clamp(0.18 + 1.05 * shoulder_bias + boot_cuff, 0.0, 1.20);
        up_lo = 0.38;
        up_hi = 0.82;
        max_cov = 0.58;
        flake_floor = 0.22;
    } else if (cls < 2.5) {
        // Class 2: Head & Hair (`headhook`) -- powdery white flecks ON visible dark hair strands; face spared!
        let crown_hair = smoothstep(0.032, 0.095, local_pos.z);
        let back_hair = 1.0 - smoothstep(0.005, 0.058, local_pos.y);
        let front_face_guard =
            smoothstep(0.015, 0.062, local_pos.y) * (1.0 - smoothstep(0.058, 0.105, local_pos.z));
        let hair_zone = clamp(crown_hair * 0.94 + back_hair * 0.55, 0.0, 1.0)
            * (1.0 - front_face_guard * 0.98);
        region_w = 0.06 + 1.18 * hair_zone;
        up_lo = 0.38;
        up_hi = 0.82;
        max_cov = 0.54;
        flake_floor = 0.20;
    } else if (cls < 3.5) {
        // Class 3: Headgear / Helmets / Visors (`GoggleHook`).
        region_w = 0.55 + 0.65 * smoothstep(-0.02, 0.06, local_pos.z);
        up_lo = 0.30;
        up_hi = 0.74;
        max_cov = 0.68;
        flake_floor = 0.36;
    } else if (cls < 4.5) {
        // Class 4: HK-50 Assassination Droids -- sharp bright packed-snow ridges on dome, brow & pauldrons!
        let upper_chassis = smoothstep(0.84, 1.44, height_rel);
        region_w = 0.42 + 0.94 * upper_chassis;
        up_lo = 0.30;
        up_hi = 0.72;
        max_cov = 0.78;
        flake_floor = 0.48;
    } else {
        // Class 5: Exposed Polar Plateau architectural prop.
        region_w = 0.90;
        up_lo = 0.34;
        up_hi = 0.76;
        max_cov = 0.72;
        flake_floor = 0.42;
    }

    let raw_up = smoothstep(up_lo, up_hi, n.z + (n_clump - 0.5) * 0.22);
    let breakup_w = flake_floor + (1.0 - flake_floor) * flake_breakup;
    let coverage = clamp(raw_up * accum * region_w * breakup_w, 0.0, max_cov);
    return vec2<f32>(coverage, n_grain);
}

/// Applies real-time Arctic snow accumulation, glacial shadow depth, icy Fresnel frost rim, and
/// bloom-safe micro-crystalline snow sparkles onto sRGB colours (for `shader.wgsl` vanilla rigid
/// HK-50s, attached heads/hair, headgear, and skinned bodies).
fn apply_polar_snow_srgb(
    base_rgb: vec3<f32>,
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    world_normal: vec3<f32>,
    camera_pos: vec3<f32>,
    sun_dir: vec3<f32>,
    polar_snow: vec4<f32>,
) -> vec3<f32> {
    let accum = clamp(polar_snow.x, 0.0, 1.0);
    if (accum <= 0.001 || polar_snow.y < 0.5) {
        return base_rgb;
    }
    let n_len_sq = dot(world_normal, world_normal);
    let n = select(vec3<f32>(0.0, 0.0, 1.0), world_normal * inverseSqrt(n_len_sq), n_len_sq > 1e-8);
    let to_cam = camera_pos - world_pos;
    let cam_len_sq = dot(to_cam, to_cam);
    let v = select(vec3<f32>(0.0, 0.0, 1.0), to_cam * inverseSqrt(cam_len_sq), cam_len_sq > 1e-8);
    let s_len_sq = dot(sun_dir, sun_dir);
    let s = select(vec3<f32>(0.58, 0.62, 0.53), sun_dir * inverseSqrt(s_len_sq), s_len_sq > 1e-8);

    let mg = polar_snow_eval_mask(world_pos, local_pos, n, polar_snow);
    let coverage = mg.x;
    let n_grain = mg.y;

    let ndl = clamp(dot(n, s) * 0.5 + 0.5, 0.0, 1.0);
    let shadow_snow = vec3<f32>(0.56, 0.67, 0.80);
    let sunlit_snow = vec3<f32>(0.82, 0.835, 0.84);
    let snow_col = mix(shadow_snow, sunlit_snow, smoothstep(0.14, 0.80, ndl)) * (0.94 + 0.08 * n_grain);

    let half_raw = v + s;
    let half_sq = dot(half_raw, half_raw);
    let half_v = select(n, half_raw * inverseSqrt(half_sq), half_sq > 1e-8);
    let spark_rnd = polar_snow_hash3(floor(world_pos * 58.0 + local_pos * 24.0));
    let spark_mask = smoothstep(0.955, 0.995, spark_rnd);
    let glint = spark_mask * pow(max(dot(n, half_v), 0.0), 24.0) * coverage * 0.24;
    let sparkle = vec3<f32>(0.84, 0.92, 1.00) * glint;

    let ndv = clamp(abs(dot(n, v)), 0.0, 1.0);
    let fres = pow(1.0 - ndv, 3.6);
    let rim_up = smoothstep(-0.20, 0.65, n.z);
    let frost_rim = vec3<f32>(0.62, 0.78, 0.94) * (fres * rim_up * accum * clamp(polar_snow.w, 0.0, 1.0) * 0.16);

    return clamp(mix(base_rgb, snow_col, coverage) + sparkle + frost_rim, vec3<f32>(0.0), vec3<f32>(0.835));
}

/// Linear-space Cook-Torrance PBR material modifier for `redeemed_pbr.wgsl`: converts snow-covered
/// metallic/cloth surfaces to powdery dielectric snow (`roughness ~0.78..0.86`, `metallic -> 0`)
/// while emitting subtle icy micro-sparkles and wind-chilled Fresnel frost rim.
fn apply_polar_snow_pbr(
    albedo_lin: vec3<f32>,
    roughness: f32,
    metallic: f32,
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    sun_dir: vec3<f32>,
    polar_snow: vec4<f32>,
) -> PolarSnowPbrResult {
    let accum = clamp(polar_snow.x, 0.0, 1.0);
    if (accum <= 0.001 || polar_snow.y < 0.5) {
        return PolarSnowPbrResult(albedo_lin, roughness, metallic, vec3<f32>(0.0), vec3<f32>(0.0), 0.0);
    }
    let mg = polar_snow_eval_mask(world_pos, local_pos, n, polar_snow);
    let coverage = mg.x;
    let n_grain = mg.y;

    // Linear powdery snow albedo (sRGB ~[0.78, 0.84, 0.90] -> linear ~[0.58, 0.68, 0.79]).
    let snow_alb_lin = vec3<f32>(0.58, 0.68, 0.79) * (0.92 + 0.14 * n_grain);
    let out_albedo = mix(albedo_lin, snow_alb_lin, coverage);
    let out_rough = clamp(mix(roughness, 0.82 - 0.12 * n_grain, coverage), 0.10, 0.94);
    let out_metal = clamp(metallic * (1.0 - coverage * 0.92), 0.0, 1.0);

    let s_len_sq = dot(sun_dir, sun_dir);
    let s = select(vec3<f32>(0.58, 0.62, 0.53), sun_dir * inverseSqrt(s_len_sq), s_len_sq > 1e-8);
    let half_raw = v + s;
    let half_sq = dot(half_raw, half_raw);
    let half_v = select(n, half_raw * inverseSqrt(half_sq), half_sq > 1e-8);
    let spark_rnd = polar_snow_hash3(floor(world_pos * 58.0 + local_pos * 24.0));
    let spark_mask = smoothstep(0.955, 0.995, spark_rnd);
    let glint = spark_mask * pow(max(dot(n, half_v), 0.0), 28.0) * coverage * 0.32;
    let sparkle_lin = vec3<f32>(0.68, 0.84, 1.00) * glint;

    let ndv = clamp(abs(dot(n, v)), 0.0, 1.0);
    let fres = pow(1.0 - ndv, 3.6);
    let rim_up = smoothstep(-0.20, 0.65, n.z);
    let frost_rim_lin = vec3<f32>(0.32, 0.54, 0.78) * (fres * rim_up * accum * clamp(polar_snow.w, 0.0, 1.0) * 0.16);

    return PolarSnowPbrResult(out_albedo, out_rough, out_metal, sparkle_lin, frost_rim_lin, coverage);
}
