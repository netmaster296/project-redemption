// Bloom/glow resampling and 28-tap blur in GL bottom-up orientation (row 0 at the bottom): a fragment
// at window row r of an H-row target is GL row H - 1 - r, and a GL texel row y of an H-row texture
// is stored at row H - 1 - y. Filtering is done here, not by a sampler, to reproduce GL_LINEAR
// under GL_CLAMP (the coordinate clamped to the edge, the black border mixed in past the last
// texel centre).

struct Params {
    // Source width, height; destination width, height.
    size: vec4<f32>,
    // x: the alpha the pass writes (the blur quads' 0.35, else 1).
    misc: vec4<f32>,
    // The blur's 28 taps: dx, dy (source texels), weight.
    taps: array<vec4<f32>, 28>,
};

@group(0) @binding(0) var source: texture_2d<f32>;
// 256 x 1: the red lookup in r, the green in g, the blue in b.
@group(0) @binding(1) var lookups: texture_2d<f32>;
@group(0) @binding(2) var<uniform> p: Params;

struct GlowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) quad: u32,
};

@vertex
fn vs_glow(@builtin(vertex_index) index: u32, @builtin(instance_index) quad: u32) -> GlowOut {
    var out: GlowOut;
    let xy = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    out.clip = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    out.quad = quad;
    return out;
}

// A source texel in GL rows, or GL_CLAMP's border (black) outside the texture.
fn texel(x: i32, y: i32) -> vec3<f32> {
    let size = vec2<i32>(p.size.xy);
    if (x < 0 || y < 0 || x >= size.x || y >= size.y) {
        return vec3<f32>(0.0);
    }
    return textureLoad(source, vec2<i32>(x, size.y - 1 - y), 0).rgb;
}

// GL_LINEAR at texel-space (u, v), texel centres at integers, under GL_CLAMP.
fn bilinear(uv: vec2<f32>) -> vec3<f32> {
    let c = clamp(uv, vec2<f32>(-0.5), p.size.xy - vec2<f32>(0.5));
    let base = floor(c);
    let f = c - base;
    let x0 = i32(base.x);
    let y0 = i32(base.y);
    let bottom = mix(texel(x0, y0), texel(x0 + 1, y0), f.x);
    let top = mix(texel(x0, y0 + 1), texel(x0 + 1, y0 + 1), f.x);
    return mix(bottom, top, f.y);
}

// The source position under this fragment's centre, in source texels: a quad over the whole
// target whose texture coordinates span the whole source.
fn source_position(frag: vec4<f32>) -> vec2<f32> {
    let gl = vec2<f32>(frag.x, p.size.w - frag.y);
    return gl * p.size.xy / p.size.zw - vec2<f32>(0.5);
}

// One 1D lookup texture (GL_LINEAR, GL_CLAMP) at coordinate c, channel k.
fn lookup(c: f32, k: i32) -> f32 {
    let u = clamp(c, 0.0, 1.0) * 256.0 - 0.5;
    let base = floor(u);
    let f = u - base;
    let i = i32(base);
    var a = 0.0;
    var b = 0.0;
    if (i >= 0 && i <= 255) {
        a = textureLoad(lookups, vec2<i32>(i, 0), 0)[k];
    }
    if (i + 1 >= 0 && i + 1 <= 255) {
        b = textureLoad(lookups, vec2<i32>(i + 1, 0), 0)[k];
    }
    return mix(a, b, f);
}

@fragment
fn fs_bright(in: GlowOut) -> @location(0) vec4<f32> {
    let c = bilinear(source_position(in.clip));
    return vec4<f32>(lookup(c.r, 0), lookup(c.g, 1), lookup(c.b, 2), 1.0);
}

@fragment
fn fs_resample(in: GlowOut) -> @location(0) vec4<f32> {
    return vec4<f32>(bilinear(source_position(in.clip)), 1.0);
}

@fragment
fn fs_blur(in: GlowOut) -> @location(0) vec4<f32> {
    let at = source_position(in.clip);
    var sum = vec3<f32>(0.0);
    for (var j = 0u; j < 4u; j = j + 1u) {
        let tap = p.taps[in.quad * 4u + j];
        sum = sum + tap.z * bilinear(at + tap.xy);
    }
    return vec4<f32>(clamp(sum, vec3<f32>(0.0), vec3<f32>(1.0)), p.misc.x);
}
