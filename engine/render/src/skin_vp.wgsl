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
