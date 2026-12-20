// Fragment combiner programs evaluated on the GPU; shader.wgsl's fs_main selects one by code.

struct FpIn {
    // TEX of texture[0..2] (whatever each program samples there).
    t0: vec4<f32>,
    t1: vec4<f32>,
    t2: vec4<f32>,
    // fragment.color.primary and .secondary.
    v0: vec4<f32>,
    v1: vec4<f32>,
    // program.env[0], [1], [7].
    c0: vec4<f32>,
    c1: vec4<f32>,
    c7: vec4<f32>,
};

fn dp3(a: vec4<f32>, b: vec4<f32>) -> f32 {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

fn fp_lightmap(i: FpIn) -> vec4<f32> {
    return vec4<f32>(i.t0.rgb * (i.v0.rgb + i.t1.rgb), i.v0.a * i.t0.a);
}

// a = c0.a (MOV r0.a, c[0]: the parameter's w).
fn fp_env(i: FpIn) -> vec4<f32> {
    let base = i.t0.rgb * i.v0.rgb;
    return vec4<f32>((1.0 - i.t0.a) * i.t1.rgb + base, i.c0.a);
}

// a = c0.a.
fn fp_env_decal(i: FpIn) -> vec4<f32> {
    let base = i.t0.rgb * i.v0.rgb;
    let decal = i.t0.a * base + (1.0 - i.t0.a) * i.t1.rgb;
    return vec4<f32>(i.v1.r * i.c1.rgb + (1.0 - i.v1.r) * decal, i.c0.a);
}

// rgb = v0 * t0 + t1 * t0 + t2 * (1 - t0.a), a = c0.a.
fn fp_env_lightmap(i: FpIn) -> vec4<f32> {
    let lit = i.t1.rgb * i.t0.rgb + i.v0.rgb * i.t0.rgb;
    return vec4<f32>(lit + i.t2.rgb * (1.0 - i.t0.a), i.c0.a);
}

fn fp_tint(i: FpIn) -> vec4<f32> {
    let offset = i.v0.rgb + (i.c1.rgb * 2.0 - vec3<f32>(1.0));
    return vec4<f32>(i.t0.rgb * offset, i.t0.a);
}

fn fp_tint_env(i: FpIn) -> vec4<f32> {
    let offset = i.v0.rgb + (i.c1.rgb * 2.0 - vec3<f32>(1.0));
    let lit = i.t0.rgb * offset;
    return vec4<f32>(i.t0.a * lit + (1.0 - i.t0.a) * i.t1.rgb, i.c1.a);
}

fn fp_grey(i: FpIn) -> vec4<f32> {
    let lit = i.t0 * i.v0;
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7) * i.c7.a), lit.a * i.c1.a);
}

// r0.a alone).
fn fp_grey_lightmap(i: FpIn) -> vec4<f32> {
    let lit = vec4<f32>(i.t0.rgb * i.v0.rgb + i.t0.rgb * i.t1.rgb, 0.0);
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7) * i.c7.a), i.t0.a);
}

fn fp_grey_env(i: FpIn) -> vec4<f32> {
    let lit = vec4<f32>(i.t1.rgb * (1.0 - i.t0.a) + i.t0.rgb * i.v0.rgb, 0.0);
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7) * i.c7.a), i.c1.a);
}

// dp3(t0 * v0 + t0 * t1 + t2 * (1 - t0.a), c7) * c7.a, a = c1.a.
fn fp_grey_env_lightmap(i: FpIn) -> vec4<f32> {
    let base = i.t0.rgb * i.v0.rgb + i.t0.rgb * i.t1.rgb;
    let lit = vec4<f32>(i.t2.rgb * (1.0 - i.t0.a) + base, 0.0);
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7) * i.c7.a), i.c1.a);
}

// a = t0.a * v0.a * c1.a.
fn fp_tint_grey(i: FpIn) -> vec4<f32> {
    let offset = i.v0.rgb + (i.c1.rgb * 2.0 - vec3<f32>(1.0));
    let lit = vec4<f32>(i.t0.rgb * offset, 0.0);
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7) * i.c7.a), i.t0.a * i.v0.a * i.c1.a);
}

// ONE_MINUS_SRC_ALPHA)): dp3(t0, c7) * c1 + c1 * c1.a, a = t0.a * c7.a.
fn fp_highlight(i: FpIn) -> vec4<f32> {
    let grey = dp3(i.t0, i.c7) * i.c1.rgb;
    return vec4<f32>(i.c1.rgb * i.c1.a + grey, i.t0.a * i.c7.a);
}

// * c1 + c1 * c1.a, a = c7.a.
fn fp_highlight_env(i: FpIn) -> vec4<f32> {
    let lit = vec4<f32>(i.t1.rgb * (1.0 - i.t0.a) + i.t0.rgb, 1.0);
    let grey = dp3(lit, i.c7) * i.c1.rgb;
    return vec4<f32>(i.c1.rgb * i.c1.a + grey, lit.a * i.c7.a);
}

// dp3(t0, c7) * t1, a = t1.a.
// Holotex encodes its 1-texel horizontal scanlines + scrolling interference band in t1.a
// (mean ~0.45, scanline troughs ~0.38, gaps ~0.52). With ONE, SRC_ALPHA blending, modulating
// the blue emission by the inverse alpha deviation keeps the exact Holotex scanlines visible
// even over dark rooms while preserving its blue tint and background transparency.
fn fp_holo(i: FpIn) -> vec4<f32> {
    let scan = clamp(1.0 + (0.45 - i.t1.a) * 1.15, 0.84, 1.16);
    return vec4<f32>(dp3(i.t0, i.c7) * i.t1.rgb * scan, i.t1.a);
}

// a = t1.a * c7.a.
fn fp_holo_sight(i: FpIn) -> vec4<f32> {
    let scan = clamp(1.0 + (0.45 - i.t1.a) * 1.15, 0.84, 1.16);
    let lit = vec4<f32>(dp3(i.t0, i.c7) * i.t1.rgb * scan, 0.0);
    return vec4<f32>(vec3<f32>(dp3(lit, i.c7)), i.t1.a * i.c7.a);
}

// The programs by the code a draw carries (src/arb_modes.rs `Program::code`; 0 is no program: fixed-function
// GL_MODULATE, t0 * v0).
// lerp(t0 * v0, c1, v1.r) (c1 the scene's fog colour, v1.r the skin program's fog factor), a = t0.a (MUL r0.rgb only:
// the vertex alpha is not in it).
fn fp_skin_fog(i: FpIn) -> vec4<f32> {
    let base = i.v0.rgb * i.t0.rgb;
    return vec4<f32>(i.v1.r * i.c1.rgb + (1.0 - i.v1.r) * base, i.t0.a);
}

fn fp_program(code: i32, i: FpIn) -> vec4<f32> {
    switch code {
        case 1: { return fp_lightmap(i); }
        case 2: { return fp_env(i); }
        case 3: { return fp_env_lightmap(i); }
        case 4: { return fp_tint(i); }
        case 5: { return fp_tint_env(i); }
        case 6: { return fp_grey(i); }
        case 7: { return fp_grey_lightmap(i); }
        case 8: { return fp_grey_env(i); }
        case 9: { return fp_grey_env_lightmap(i); }
        case 10: { return fp_tint_grey(i); }
        case 11: { return fp_highlight(i); }
        case 12: { return fp_highlight_env(i); }
        case 13: { return fp_holo(i); }
        case 14: { return fp_holo_sight(i); }
        case 15: { return fp_env_decal(i); }
        case 16: { return fp_skin_fog(i); }
        default: { return i.t0 * i.v0; }
    }
}
