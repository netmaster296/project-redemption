// GL_LINEAR under GL_CLAMP (the coordinate clamped to the edge, the black border mixed in past the
// last texel centre) and GL_REPEAT for the scan noise.
//
// Two row conventions meet here. A render target (the frame copy, the 128 x 128 store, the
// distortion mask) is read in GL's orientation, row 0 at the bottom: GL row y of an H-row texture is
// stored at row H - 1 - y (`flip`). A loaded image (distortiontex, filmnoisetex, fx_Clair01,
// fx_Fury0n) is read as the mesh pipeline reads one: texture coordinate t is its stored row.

struct Params {
    // Frame width, height; the 128 x 128 store's width, height.
    size: vec4<f32>,
    // The colour matrix's rows (program 0x16's env 0..2, w unused).
    row_a: vec4<f32>,
    row_b: vec4<f32>,
    row_c: vec4<f32>,
    misc: vec4<f32>,
    // x: the video effect quad's margin (25); y: program 0x1024's env 7 alpha (0.5); z: its
    // "oneHalf" constant (0.500001); w: the distortion's divisor (10).
    video: vec4<f32>,
};

@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var store: texture_2d<f32>;
@group(0) @binding(2) var normal_map: texture_2d<f32>;
@group(0) @binding(3) var overlay: texture_2d<f32>;
@group(0) @binding(4) var noise: texture_2d<f32>;
@group(0) @binding(5) var mask: texture_2d<f32>;
@group(0) @binding(6) var<uniform> p: Params;

@vertex
fn vs_fx(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
}

// A texel, or GL_CLAMP's border (0, 0, 0, 0) outside the texture.
fn texel(t: texture_2d<f32>, x: i32, y: i32, flip: bool) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t));
    if (x < 0 || y < 0 || x >= size.x || y >= size.y) {
        return vec4<f32>(0.0);
    }
    var row = y;
    if (flip) {
        row = size.y - 1 - y;
    }
    return textureLoad(t, vec2<i32>(x, row), 0);
}

// GL_LINEAR + GL_CLAMP at texel-space (u, v), texel centres at integers.
fn linear_clamp(t: texture_2d<f32>, uv: vec2<f32>, flip: bool) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t));
    let c = clamp(uv, vec2<f32>(-0.5), size - vec2<f32>(0.5));
    let base = floor(c);
    let f = c - base;
    let x0 = i32(base.x);
    let y0 = i32(base.y);
    let bottom = mix(texel(t, x0, y0, flip), texel(t, x0 + 1, y0, flip), f.x);
    let top = mix(texel(t, x0, y0 + 1, flip), texel(t, x0 + 1, y0 + 1, flip), f.x);
    return mix(bottom, top, f.y);
}

// A normalised texture coordinate on a 2D texture (GL_LINEAR, GL_CLAMP).
fn sample_2d(t: texture_2d<f32>, st: vec2<f32>, flip: bool) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t));
    return linear_clamp(t, st * size - vec2<f32>(0.5), flip);
}

// A rectangle texture's pixel coordinate (the frame copy), GL rows.
fn sample_rect(t: texture_2d<f32>, st: vec2<f32>) -> vec4<f32> {
    return linear_clamp(t, st - vec2<f32>(0.5), true);
}

// GL_LINEAR + GL_REPEAT at a normalised coordinate (the scan noise), stored rows.
fn sample_repeat(t: texture_2d<f32>, st: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t));
    let isize = vec2<i32>(textureDimensions(t));
    let c = st * size - vec2<f32>(0.5);
    let base = floor(c);
    let f = c - base;
    let x0 = ((i32(base.x) % isize.x) + isize.x) % isize.x;
    let y0 = ((i32(base.y) % isize.y) + isize.y) % isize.y;
    let x1 = (x0 + 1) % isize.x;
    let y1 = (y0 + 1) % isize.y;
    let bottom = mix(textureLoad(t, vec2<i32>(x0, y0), 0), textureLoad(t, vec2<i32>(x1, y0), 0), f.x);
    let top = mix(textureLoad(t, vec2<i32>(x0, y1), 0), textureLoad(t, vec2<i32>(x1, y1), 0), f.x);
    return mix(bottom, top, f.y);
}

// This fragment's centre in GL pixels (row 0 at the bottom).
fn gl_pixel(frag: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(frag.x, p.size.y - frag.y);
}

@fragment
fn fs_matrix(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(frame, vec2<i32>(frag.xy), 0);
    return vec4<f32>(dot(c.rgb, p.row_a.xyz), dot(c.rgb, p.row_b.xyz), dot(c.rgb, p.row_c.xyz), c.a);
}

// Motion blur pass: blend stored previous frame with current frame; alpha is 1.
@fragment
fn fs_blur(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = gl_pixel(frag);
    let previous = sample_2d(store, g / p.size.xy, true);
    let c = textureLoad(frame, vec2<i32>(frag.xy), 0);
    let f = p.misc.x;
    return vec4<f32>(previous.rgb * f + c.rgb * (1.0 - f), 1.0);
}

// Downsample frame into the 128 x 128 store, sampling each texel at its centre; alpha 1.
@fragment
fn fs_store(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = vec2<f32>(frag.x, p.size.w - frag.y);
    let st = g * p.size.xy / p.size.zw;
    return vec4<f32>(sample_rect(frame, st).rgb, 1.0);
}

// Additive film-grain noise repeated 7.5 times down the screen (and across when misc.z < 0.5).
@fragment
fn fs_noise(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = gl_pixel(frag);
    let tile = p.misc.y;
    var s = 0.0;
    if (p.misc.z < 0.5) {
        s = tile * (1.0 - g.x / p.size.x);
    }
    let t = tile * (1.0 - g.y / p.size.y);
    let c = textureLoad(frame, vec2<i32>(frag.xy), 0);
    return vec4<f32>(c.rgb + sample_repeat(noise, vec2<f32>(s, t)).rgb, 1.0);
}

// Mark the distortion mask into stencil bit 0 (REPLACE 1, write mask 1, colour writes off).
@fragment
fn fs_mark(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = gl_pixel(frag);
    if (texel(mask, i32(frag.x), i32(g.y), true).r < 0.5) {
        discard;
    }
    return vec4<f32>(0.0);
}

// Video overlay pass: warp the stored frame by the distortion normal map and composite where
// the overlay (fx_Clair01 / fx_Fury0n) has alpha; blended SRC_ALPHA, ONE_MINUS_SRC_ALPHA with
// the overlay's alpha. The quad runs 25 pixels past every edge, so the coordinates are
// (position + 25) / (size + 50).
@fragment
fn fs_video(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = gl_pixel(frag);
    let margin = p.video.x;
    let uv = (g + vec2<f32>(margin)) / (p.size.xy + vec2<f32>(2.0 * margin));
    let n = sample_2d(normal_map, uv, false);
    let k = p.misc.w;
    let m = n.rgb * 2.0 - vec3<f32>(1.0);
    let o = sample_2d(overlay, uv, false);
    if (p.misc.z >= 0.5) {
        // KOTOR II Force telepathy / clairvoyance (`fx_Clair01` + `distortiontex`):
        // Animated undulating smoky gray telekinesis waves framing all four screen edges
        // while leaving the centre sharp and clear.
        let t = p.misc.z - 1.0;
        let c_uv = uv - vec2<f32>(0.5, 0.5);
        let dist = length(c_uv * vec2<f32>(1.15, 1.0));
        let angle = atan2(c_uv.y, c_uv.x);
        let w1 = sin(uv.y * 22.0 + t * 4.2 + sin(uv.x * 9.0 - t * 2.1));
        let w2 = cos(uv.x * 18.0 - t * 3.6 + cos(uv.y * 11.0 + t * 1.9));
        let radial = sin(dist * 28.0 - t * 5.0 + angle * 3.0);
        let uv_wavy = clamp(uv + vec2<f32>(w1 * 0.012, w2 * 0.012), vec2<f32>(0.0), vec2<f32>(1.0));
        let o_wavy = sample_2d(overlay, uv_wavy, false);
        // Stretch vertical border wisps slightly inward so telepathic waves curl visibly along the
        // dialogue letterbox seams (top/bottom ~13%) too while keeping the centre 100% clear.
        let uv_letterbox = clamp(vec2<f32>(uv_wavy.x, (uv_wavy.y - 0.5) * 1.28 + 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
        let o_lb = sample_2d(overlay, uv_letterbox, false);
        let cloud = max(max(o.a, o_wavy.a), o_lb.a * 0.78);
        let edge_mask = smoothstep(0.015, 0.42, cloud);
        let warp_x = m.x * k * 4.5 + (w1 * 0.018 + radial * 0.008) * edge_mask;
        let warp_y = m.y * k * 4.5 + (w2 * 0.018 + radial * 0.008) * edge_mask;
        let at_wavy = clamp(vec2<f32>(uv.x + warp_x, uv.y + warp_y), vec2<f32>(0.0), vec2<f32>(1.0));
        let warped = sample_2d(store, at_wavy, true).rgb;
        let luma = dot(warped, vec3<f32>(0.299, 0.587, 0.114));
        let desat = mix(warped, vec3<f32>(luma), 0.78);
        let crest = 0.5 + 0.5 * sin(dist * 34.0 - t * 4.8 + cloud * 6.5 + w1 * 1.4);
        let mist_col = mix(vec3<f32>(0.18, 0.19, 0.21), vec3<f32>(0.78, 0.80, 0.84), crest * 0.75 + max(o_wavy.r, o_lb.r) * 0.8);
        let col = mix(desat * 0.72 + vec3<f32>(0.08, 0.085, 0.095), mist_col, 0.58 * edge_mask);
        let alpha = clamp(edge_mask * (0.64 + 0.26 * crest), 0.0, 0.88);
        return vec4<f32>(col, alpha);
    }
    let at = vec2<f32>(m.x * k + m.z * uv.x, m.y * k + m.z * uv.y);
    let low = sample_2d(store, at, true);
    var keep = 0.0;
    if (o.a + p.video.y >= p.video.z) {
        keep = 1.0;
    }
    return vec4<f32>(low.rgb * keep + o.rgb, o.a);
}

// Screen-space distortion pass: sample the frame offset by the distortion normal map where
// stencil bit 0 is set (displacement scaled by W / 10 and H / 10 in pixels).
@fragment
fn fs_distort(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let g = gl_pixel(frag);
    // misc.z set: the scene's stencil decides (glStencilFunc(GL_LESS, 0, 1): its bit 0), not the mask image.
    if (p.misc.z < 0.5 && texel(mask, i32(frag.x), i32(g.y), true).r < 0.5) {
        discard;
    }
    let st = vec2<f32>(g.x / p.size.x, 1.0 - g.y / p.size.y);
    let n = sample_2d(normal_map, st, false);
    let m = n.rgb * 2.0 - vec3<f32>(1.0);
    let d = p.video.w;
    let at = vec2<f32>(m.x * (p.size.x / d) + m.z * g.x, m.y * (p.size.y / d) + m.z * g.y);
    // r0.xyz takes the frame's texel; r0.w is still the distortion texel's alpha (MOV r0.xyz, r2; MOV result.color, r0).
    return vec4<f32>(sample_rect(frame, at).rgb, n.a);
}
