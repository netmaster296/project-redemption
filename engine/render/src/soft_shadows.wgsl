// Soft-shadow resampling and blur in GL bottom-up orientation (row 0 at the bottom), matching glow.wgsl:
// line up with the game's: a fragment at window row r of an H-row target is GL row H - 1 - r, a GL texel row y of an
// H-row texture is stored at row H - 1 - y. Filtering is done here to reproduce GL_LINEAR under GL_CLAMP (the
// coordinate clamped to the edge, the black transparent border mixed in past the last texel centre). All four channels.

struct Params {
    // Source width, height; destination width, height.
    size: vec4<f32>,
    taps: array<vec4<f32>, 28>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> p: Params;

struct SoftOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) quad: u32,
};

@vertex
fn vs_soft(@builtin(vertex_index) index: u32, @builtin(instance_index) quad: u32) -> SoftOut {
    var out: SoftOut;
    let xy = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    out.clip = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    out.quad = quad;
    return out;
}

// A source texel in GL rows, or GL_CLAMP's border (0, 0, 0, 0) outside the texture.
fn texel(x: i32, y: i32) -> vec4<f32> {
    let size = vec2<i32>(p.size.xy);
    if (x < 0 || y < 0 || x >= size.x || y >= size.y) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source, vec2<i32>(x, size.y - 1 - y), 0);
}

// GL_LINEAR at texel-space (u, v), texel centres at integers, under GL_CLAMP.
fn bilinear(uv: vec2<f32>) -> vec4<f32> {
    let c = clamp(uv, vec2<f32>(-0.5), p.size.xy - vec2<f32>(0.5));
    let base = floor(c);
    let f = c - base;
    let x0 = i32(base.x);
    let y0 = i32(base.y);
    let bottom = mix(texel(x0, y0), texel(x0 + 1, y0), f.x);
    let top = mix(texel(x0, y0 + 1), texel(x0 + 1, y0 + 1), f.x);
    return mix(bottom, top, f.y);
}

// The source position under this fragment's centre, in source texels: a quad over the whole target whose texture
// coordinates span the whole source (the rectangle texture's pixel coordinates or a 2D texture's 0 .. 1 alike).
fn source_position(frag: vec4<f32>) -> vec2<f32> {
    let gl = vec2<f32>(frag.x, p.size.w - frag.y);
    return gl * p.size.xy / p.size.zw - vec2<f32>(0.5);
}

// function: the texel times the colour (1, 1, 1, 1)).
@fragment
fn fs_resample(in: SoftOut) -> @location(0) vec4<f32> {
    return bilinear(source_position(in.clip));
}

// The saved frame drawn back over the screen, texel for texel (blend ONE, ZERO).
@fragment
fn fs_restore(in: SoftOut) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(in.clip.xy), 0);
}

// times their env parameters in all four channels, clamped as the fixed-point target takes it; the target adds it
// (SRC_ALPHA, ONE).
@fragment
fn fs_blur(in: SoftOut) -> @location(0) vec4<f32> {
    let at = source_position(in.clip);
    var sum = vec4<f32>(0.0);
    for (var j = 0u; j < 4u; j = j + 1u) {
        let tap = p.taps[in.quad * 4u + j];
        sum = sum + bilinear(at + tap.xy) * tap.z;
    }
    return clamp(sum, vec4<f32>(0.0), vec4<f32>(1.0));
}
