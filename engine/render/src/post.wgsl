@group(0) @binding(0) var post_source: texture_2d<f32>;
@group(0) @binding(1) var post_sampler: sampler;
@group(0) @binding(2) var<uniform> post_params: vec4<f32>;

struct PostOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) index: u32) -> PostOut {
    var out: PostOut;
    let xy = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    out.clip = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(xy.x, 1.0 - xy.y);
    return out;
}

@fragment
fn fs_post(in: PostOut) -> @location(0) vec4<f32> {
    let c = textureSample(post_source, post_sampler, in.uv);
    let gamma = max(post_params.x, 0.001);
    return vec4<f32>(pow(max(c.rgb, vec3<f32>(0.0)), vec3<f32>(gamma)), 1.0);
}
