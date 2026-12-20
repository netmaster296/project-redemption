//! Every texture is GL_RGBA8 with GL_LINEAR and GL_CLAMP (0x2900), which samples the black border
//! halfway past the last texel; the captures show the capture machine's driver does that (a
//! frame value of 255 reads half of the last lookup entry: docs). [`reference`] is the CPU
//! version the tests pin to the game's numbers; [`Glow`] draws it on the GPU (src/glow.wgsl).

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// The red lookup's threshold and span.
pub const RED_THRESHOLD: u32 = 234;
/// The green and blue lookups' threshold and span (0xd8, 255 - 0xd8).
pub const GREEN_BLUE_THRESHOLD: u32 = 216;
/// The bright pass's target and the halvings after it.
pub const BRIGHT_SIZE: u32 = 512;
pub const DOWN_SIZES: [u32; 3] = [256, 128, 64];
pub const BLUR_SIZE: u32 = 256;
/// The blur quads' vertex alpha.
pub const BLUR_ALPHA: f32 = 0.35;
/// The tap grid's centre: tap (row, column) reads (column - 2, row - 2) texels away.
pub const TAP_CENTRE: i32 = 2;
/// The 25 weights at and the three zeros after them that the seventh quad reads.
pub const WEIGHTS: [f32; 28] = [
    0.12, 0.25, 0.29, 0.25, 0.12, //
    0.25, 0.49, 0.58, 0.49, 0.25, //
    0.29, 0.58, 0.67, 0.58, 0.29, //
    0.25, 0.49, 0.58, 0.49, 0.25, //
    0.12, 0.25, 0.29, 0.25, 0.12, //
    0.0, 0.0, 0.0,
];

/// One lookup table as fills it: 0 below `threshold`, else
/// `trunc((i - threshold) / (255 - threshold) * 255.0 * 0.7)`, the divisor a float, 0.7 the float
/// constant widened, 255.0 a double, stored by fistp with the
/// rounding control set to truncate (`or 0xc00`), at the game's 53-bit x87 precision.
pub fn lut(threshold: u32) -> [u8; 256] {
    let span = (255 - threshold) as f32 as f64;
    let mut out = [0u8; 256];
    for (i, v) in out.iter_mut().enumerate().skip(threshold as usize) {
        let x = (i as u32 - threshold) as f64 / span * 255.0 * 0.7f32 as f64;
        *v = x.trunc() as u8;
    }
    out
}

/// The 28 taps in the order draws them: (dx, dy, weight), dx and dy in source texels.
/// Tap t is row t / 5, column t % 5 of the table. The first tap of each quad (texture unit 0)
/// reads (column - 2, row - 2); the other three (units 1-3) swap the two ( computes
/// their s from the row and t from the column). The quads' first taps fall on a set that the swap
/// maps onto itself, and the table is symmetric, so the sum is still the plain 5 x 5 kernel.
pub fn taps() -> [(i32, i32, f32); 28] {
    let mut out = [(0, 0, 0.0); 28];
    for (t, tap) in out.iter_mut().enumerate() {
        let (row, column) = ((t / 5) as i32, (t % 5) as i32);
        let (dx, dy) = if t % 4 == 0 { (column - TAP_CENTRE, row - TAP_CENTRE) } else { (row - TAP_CENTRE, column - TAP_CENTRE) };
        *tap = (dx, dy, WEIGHTS[t]);
    }
    out
}

pub fn frame_buffer_enabled(ini: Option<&str>) -> bool {
    let Some(ini) = ini else { return true };
    let mut section = "";
    for line in ini.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
        } else if section.eq_ignore_ascii_case("Graphics Options")
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("Frame Buffer")
        {
            return atoi(value) != 0;
        }
    }
    true
}

/// The CRT's atoi: leading blanks, a sign, digits up to the first other character.
fn atoi(text: &str) -> i64 {
    let t = text.trim_start();
    let (sign, digits) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as i64));
    sign * n
}

/// An image in GL's orientation (row 0 at the bottom), channels as 0..1. The arithmetic is f32 in
/// the shader's order, so ties at the 8-bit stores fall the way the GPU's do.
struct Plane {
    width: usize,
    height: usize,
    rgb: Vec<[f32; 3]>,
}

/// WGSL's mix as the shader writes it.
fn mix(a: f32, b: f32, f: f32) -> f32 {
    a * (1.0 - f) + b * f
}

impl Plane {
    /// A texel, or GL_CLAMP's black border outside the image.
    fn texel(&self, x: i64, y: i64) -> [f32; 3] {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            [0.0; 3]
        } else {
            self.rgb[y as usize * self.width + x as usize]
        }
    }

    /// GL_LINEAR at texel-space (u, v) (texel centres at integers) under GL_CLAMP: the coordinate is
    /// clamped to the texture's edge, so the last half texel mixes in the border.
    fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let u = u.clamp(-0.5, self.width as f32 - 0.5);
        let v = v.clamp(-0.5, self.height as f32 - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (self.texel(x0, y0), self.texel(x0 + 1, y0), self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
        std::array::from_fn(|k| mix(mix(a[k], b[k], fx), mix(c[k], d[k], fx), fy))
    }
}

/// A colour written to an RGBA8 target: clamped, rounded to 8 bits, a tie (within the f32 error of
/// one) going down. That is what the GPU does: the_gpu_stages_match_the_reference's halvings put
/// every exact tie (four texels summing to 2 mod 4) at the lower value and round everything else
/// to the nearest. The game's frames sit about 3% under a round-half-up model too.
fn store(x: f32) -> f32 {
    let v = x.clamp(0.0, 1.0) * 255.0;
    let below = v.floor();
    let r = if (v - below - 0.5).abs() < 1e-3 { below } else { v.round() };
    r / 255.0
}

/// A 256-entry lookup texture read with GL_LINEAR and GL_CLAMP at coordinate `c`.
fn lookup(table: &[u8; 256], c: f32) -> f32 {
    let u = c.clamp(0.0, 1.0) * 256.0 - 0.5;
    let i0 = u.floor();
    let f = u - i0;
    let at = |i: i64| if (0..256).contains(&i) { table[i as usize] as f32 / 255.0 } else { 0.0 };
    mix(at(i0 as i64), at(i0 as i64 + 1), f)
}

/// Draws `src` into a `width` x `height` target, each texel sampled at its centre.
fn resample(src: &Plane, width: usize, height: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> Plane {
    let mut rgb = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = position(src, (x, y), (width, height));
            rgb.push(f(src.sample(u, v)).map(store));
        }
    }
    Plane { width, height, rgb }
}

/// The source position under target texel (x, y)'s centre, as the shader's source_position.
fn position(src: &Plane, (x, y): (usize, usize), (width, height): (usize, usize)) -> (f32, f32) {
    (
        (x as f32 + 0.5) * src.width as f32 / width as f32 - 0.5,
        (y as f32 + 0.5) * src.height as f32 / height as f32 - 0.5,
    )
}

/// The 256 x 256 blur of a frame (RGBA rows, top first), as RGBA rows, top first.
pub fn reference_blur(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let blur = blur_plane(rgba, width as usize, height as usize);
    to_rgba(&blur)
}

fn blur_plane(rgba: &[u8], width: usize, height: usize) -> Plane {
    stages(rgba, width, height).pop().expect("the blur")
}

/// Every target's contents in order: the bright pass, the three halvings, the blur.
fn stages(rgba: &[u8], width: usize, height: usize) -> Vec<Plane> {
    let frame = from_rgba(rgba, width, height);
    let (red, green_blue) = (lut(RED_THRESHOLD), lut(GREEN_BLUE_THRESHOLD));
    let s = BRIGHT_SIZE as usize;
    let mut out = vec![resample(&frame, s, s, |c| [lookup(&red, c[0]), lookup(&green_blue, c[1]), lookup(&green_blue, c[2])])];
    for size in DOWN_SIZES {
        let next = resample(out.last().expect("a stage"), size as usize, size as usize, |c| c);
        out.push(next);
    }
    let image = out.last().expect("the 64 x 64 stage");
    let n = BLUR_SIZE as usize;
    let mut blur = vec![[0.0f32; 3]; n * n];
    let taps = taps();
    for quad in taps.chunks(4) {
        for y in 0..n {
            for x in 0..n {
                let (base_u, base_v) = position(image, (x, y), (n, n));
                let mut sum = [0.0f32; 3];
                for &(dx, dy, w) in quad {
                    let c = image.sample(base_u + dx as f32, base_v + dy as f32);
                    for k in 0..3 {
                        sum[k] += w * c[k];
                    }
                }
                let dst = &mut blur[y * n + x];
                for k in 0..3 {
                    dst[k] = store(dst[k] + BLUR_ALPHA * sum[k].clamp(0.0, 1.0));
                }
            }
        }
    }
    out.push(Plane { width: n, height: n, rgb: blur });
    out
}

/// The frame with the glow added (RGBA rows, top first, alpha kept).
pub fn reference(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let blur = blur_plane(rgba, w, h);
    let mut out = rgba.to_vec();
    for y in 0..h {
        for x in 0..w {
            let (u, v) = position(&blur, (x, y), (w, h));
            let g = blur.sample(u, v);
            let px = &mut out[((h - 1 - y) * w + x) * 4..][..3];
            for k in 0..3 {
                px[k] = (store(px[k] as f32 / 255.0 + g[k]) * 255.0).round() as u8;
            }
        }
    }
    out
}

fn from_rgba(rgba: &[u8], width: usize, height: usize) -> Plane {
    let mut rgb = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = &rgba[(height - 1 - y) * width * 4..][..width * 4];
        rgb.extend(row.chunks_exact(4).map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]));
    }
    Plane { width, height, rgb }
}

fn to_rgba(plane: &Plane) -> Vec<u8> {
    let mut out = Vec::with_capacity(plane.width * plane.height * 4);
    for y in (0..plane.height).rev() {
        for c in &plane.rgb[y * plane.width..][..plane.width] {
            out.extend(c.map(|v| (v * 255.0).round() as u8));
            out.push(255);
        }
    }
    out
}

/// One pass's numbers for src/glow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    /// Source width and height, destination width and height.
    size: [f32; 4],
    /// The blend alpha the pass writes.
    misc: [f32; 4],
    taps: [[f32; 4]; 28],
}

/// The format every glow target has (GL_RGBA8).
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The glow's GPU side: its targets, the lookup texture and the five pipelines.
pub struct Glow {
    layout: wgpu::BindGroupLayout,
    bright: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    lut: wgpu::TextureView,
    /// 512, 256, 128, 64.
    chain: [wgpu::TextureView; 4],
    blurred: wgpu::TextureView,
    /// The same five targets' textures (512, 256, 128, 64, the blur), for reading them back.
    #[allow(dead_code)]
    textures: Vec<wgpu::Texture>,
    params: [wgpu::Buffer; 6],
    composite_group: Option<wgpu::BindGroup>,
}

impl Glow {
    /// `samples` and `depth` are those of the pass the composite draws in (the scene's).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, samples: u32, depth: Option<wgpu::TextureFormat>, target: wgpu::TextureFormat) -> Glow {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glow.wgsl").into()),
        });
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glow"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("glow"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        // glBlendFunc(SRC_ALPHA, ONE), as every glow draw sets it.
        let add = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let pipeline = |label: &str, entry: &str, format: wgpu::TextureFormat, samples: u32, depth: Option<wgpu::TextureFormat>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_glow"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(add), write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: Default::default(),
                depth_stencil: depth.map(|format| wgpu::DepthStencilState {
                    format,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                multiview: None,
                cache: None,
            })
        };
        let bright = pipeline("glow bright", "fs_bright", FORMAT, 1, None);
        let down = pipeline("glow down", "fs_resample", FORMAT, 1, None);
        let blur = pipeline("glow blur", "fs_blur", FORMAT, 1, None);
        let composite = pipeline("glow composite", "fs_resample", target, samples, depth);

        let texture = |label: &str, width: u32, height: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        // The three lookups side by side: red in r, green in g, blue in b, as program mode 1
        // adds the three 1D textures' texels.
        let (red, green_blue) = (lut(RED_THRESHOLD), lut(GREEN_BLUE_THRESHOLD));
        let texels: Vec<u8> = (0..256).flat_map(|i| [red[i], green_blue[i], green_blue[i], 0]).collect();
        let lut_texture = texture("glow lookups", 256, 1);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &lut_texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &texels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256 * 4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 },
        );
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let textures: Vec<wgpu::Texture> =
            [BRIGHT_SIZE, DOWN_SIZES[0], DOWN_SIZES[1], DOWN_SIZES[2], BLUR_SIZE].iter().map(|&s| texture("glow target", s, s)).collect();
        let chain = std::array::from_fn(|k| view(&textures[k]));
        let params = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glow params"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Glow {
            layout,
            bright,
            down,
            blur,
            composite,
            lut: view(&lut_texture),
            chain,
            blurred: view(&textures[4]),
            textures,
            params,
            composite_group: None,
        }
    }

    fn group(&self, device: &wgpu::Device, source: &wgpu::TextureView, params: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glow"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.lut) },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
            ],
        })
    }

    /// The bright pass, the three halvings and the blur of `source` (the frame, single-sampled,
    /// `size` pixels), recorded into `encoder`; then [`Glow::composite`] adds the result.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, source: &wgpu::TextureView, size: (u32, u32)) {
        let taps = taps().map(|(dx, dy, w)| [dx as f32, dy as f32, w, 0.0]);
        let params = |src: (u32, u32), dst: (u32, u32), alpha: f32| Params {
            size: [src.0 as f32, src.1 as f32, dst.0 as f32, dst.1 as f32],
            misc: [alpha, 0.0, 0.0, 0.0],
            taps,
        };
        let sizes = [BRIGHT_SIZE, DOWN_SIZES[0], DOWN_SIZES[1], DOWN_SIZES[2]];
        let square = |s: u32| (s, s);
        let all = [
            params(size, square(sizes[0]), 1.0),
            params(square(sizes[0]), square(sizes[1]), 1.0),
            params(square(sizes[1]), square(sizes[2]), 1.0),
            params(square(sizes[2]), square(sizes[3]), 1.0),
            params(square(sizes[3]), square(BLUR_SIZE), BLUR_ALPHA),
            params(square(BLUR_SIZE), size, 1.0),
        ];
        for (buffer, p) in self.params.iter().zip(&all) {
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(p));
        }
        let steps: [(&wgpu::RenderPipeline, &wgpu::TextureView, &wgpu::TextureView, u32); 5] = [
            (&self.bright, source, &self.chain[0], 1),
            (&self.down, &self.chain[0], &self.chain[1], 1),
            (&self.down, &self.chain[1], &self.chain[2], 1),
            (&self.down, &self.chain[2], &self.chain[3], 1),
            // Seven quads of four taps, added in order.
            (&self.blur, &self.chain[3], &self.blurred, 7),
        ];
        for (k, (pipeline, src, dst, quads)) in steps.into_iter().enumerate() {
            let group = self.group(device, src, &self.params[k]);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glow"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..quads);
        }
        self.composite_group = Some(self.group(device, &self.blurred, &self.params[5]));
    }

    /// Adds the blur over the frame, in a pass on the scene's target (after [`Glow::prepare`]).
    pub fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(group) = &self.composite_group {
            pass.set_pipeline(&self.composite);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// The glow over an RGBA image (rows top first) on the GPU: what the scene's frame gets, without a
/// scene (tests, tools).
pub fn apply_rgba(device: &wgpu::Device, queue: &wgpu::Queue, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("glow input"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        rgba,
    );
    let view = texture.create_view(&Default::default());
    let mut glow = Glow::new(device, queue, 1, None, FORMAT);
    let mut encoder = device.create_command_encoder(&Default::default());
    glow.prepare(device, queue, &mut encoder, &view, (width, height));
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glow composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        glow.composite(&mut pass);
    }
    queue.submit([encoder.finish()]);
    read_texture(device, queue, &texture, width, height)
}

/// An RGBA8 texture's texels, rows top first.
fn read_texture(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut encoder = device.create_command_encoder(&Default::default());
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glow readback"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::Wait).map_err(|e| format!("GPU poll: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        out.extend_from_slice(&mapped[y * row as usize..][..(width * 4) as usize]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables builds, every non-zero entry (computed by hand from its x87 code:
    /// trunc(k / 21.0f * 255.0 * 0.7f) and trunc(k / 39.0f *...)). A rounding fistp would give
    /// 17, 34, 51... for red; the game truncates.
    #[test]
    fn the_lookups_are_the_games() {
        let red = lut(RED_THRESHOLD);
        let green_blue = lut(GREEN_BLUE_THRESHOLD);
        assert!(red[..235].iter().all(|&v| v == 0));
        assert_eq!(&red[234..], &[0, 8, 16, 25, 33, 42, 50, 59, 67, 76, 84, 93, 101, 110, 118, 127, 135, 144, 152, 161, 169, 178]);
        assert!(green_blue[..217].iter().all(|&v| v == 0));
        assert_eq!(
            &green_blue[216..],
            &[
                0, 4, 9, 13, 18, 22, 27, 32, 36, 41, 45, 50, 54, 59, 64, 68, 73, 77, 82, 86, 91, 96, 100, 105, 109, 114, 118, 123, 128, 132, 137, 141,
                146, 151, 155, 160, 164, 169, 173, 178
            ]
        );
    }

    /// GL_CLAMP with GL_LINEAR: a value of 1.0 reads halfway into the black border (half the last
    /// entry); 254/255 reads between entries 254 and 255.
    #[test]
    fn the_lookup_reads_the_border_at_full_scale() {
        let red = lut(RED_THRESHOLD);
        assert!((lookup(&red, 1.0) * 255.0 - 89.0).abs() < 1e-4);
        let u = 254.0f64 / 255.0 * 256.0 - 0.5;
        let expected = 169.0 * (255.0 - u) + 178.0 * (u - 254.0);
        assert!((lookup(&red, 254.0 / 255.0) as f64 * 255.0 - expected).abs() < 1e-3);
        assert_eq!(lookup(&red, 233.0 / 255.0), 0.0);
    }

    /// The taps draws: quad k's first tap at (column - 2, row - 2), the other three
    /// transposed; t = 1 (row 0, column 1) reads (-2, -1); the three after the table weigh 0.
    #[test]
    fn the_taps_are_the_games() {
        let taps = taps();
        assert_eq!(taps[0], (-2, -2, 0.12));
        assert_eq!(taps[1], (-2, -1, 0.25));
        assert_eq!(taps[4], (2, -2, 0.12));
        assert_eq!(taps[5], (-1, -2, 0.25));
        assert_eq!(taps[8], (1, -1, 0.49));
        assert_eq!(taps[12], (0, 0, 0.67));
        assert_eq!(taps[25].2 + taps[26].2 + taps[27].2, 0.0);
        // The effective kernel is the table itself: every offset once, with its weight.
        let mut kernel = [[0.0f32; 5]; 5];
        for &(dx, dy, w) in &taps[..25] {
            kernel[(dy + 2) as usize][(dx + 2) as usize] += w;
        }
        for (r, row) in kernel.iter().enumerate() {
            for (c, &w) in row.iter().enumerate() {
                assert_eq!(w, WEIGHTS[r * 5 + c], "offset ({}, {})", c as i32 - 2, r as i32 - 2);
            }
        }
        let sum: f32 = WEIGHTS.iter().sum();
        assert!((sum - 8.59).abs() < 1e-4);
    }

    #[test]
    fn the_ini_switch() {
        assert!(frame_buffer_enabled(None));
        assert!(frame_buffer_enabled(Some("[Graphics Options]\nBrightness=57\n")));
        assert!(frame_buffer_enabled(Some("[Graphics Options]\nFrame Buffer=1\n")));
        assert!(!frame_buffer_enabled(Some("[Graphics Options]\r\nFrame Buffer=0\r\n")));
        assert!(!frame_buffer_enabled(Some("[graphics options]\nframe buffer = 0x1\n")));
        assert!(frame_buffer_enabled(Some("[Game Options]\nFrame Buffer=0\n[Graphics Options]\n")));
        assert!(frame_buffer_enabled(Some("[Graphics Options]\nFrame Buffer= 2 \n")));
    }

    /// A flat green 220 frame, worked by hand through the game's steps: the lookup at 220/255
    /// (u = 220.36: entries 18 and 22, 18 x 0.637 + 22 x 0.363 = 19.45) stores 19; the halvings keep
    /// it; the seven quads add 0.35 x 19 x (0.91, 1.44, 1.61, 1.79, 1.81, 0.91, 0.12) = 6.05, 9.58
    /// 10.71, 11.90, 12.04, 6.05, 0.80, each sum stored to 8 bits: 6, 16, 27, 39, 51, 57, 58.
    #[test]
    fn a_flat_frame_blurs_to_the_hand_worked_value() {
        let (w, h) = (64u32, 36u32);
        let frame: Vec<u8> = (0..w * h).flat_map(|_| [100, 220, 30, 255]).collect();
        let blur = reference_blur(&frame, w, h);
        // The middle, away from the border.
        let px = &blur[(128 * 256 + 128) * 4..][..3];
        assert_eq!(px, &[0, 58, 0]);
        // Red 100 and blue 30 are under their thresholds.
        let out = reference(&frame, w, h);
        assert_eq!(&out[((18 * w + 32) * 4) as usize..][..3], &[100, 255, 30]);
    }

    /// A red-only source glows red only (151HAR's panels): its green 147 and blue 72 are under 216.
    #[test]
    fn a_red_panel_glows_red_only() {
        let (w, h) = (320u32, 180u32);
        let mut frame: Vec<u8> = (0..w * h).flat_map(|_| [20, 30, 40, 255]).collect();
        for y in 80..100 {
            for x in 140..180 {
                frame[((y * w + x) * 4) as usize..][..3].copy_from_slice(&[250, 147, 72]);
            }
        }
        let out = reference(&frame, w, h);
        let at = |x: u32, y: u32| &out[((y * w + x) * 4) as usize..][..3];
        // 5 pixels above the panel: red raised, green and blue untouched.
        let p = at(160, 75);
        assert!(p[0] > 40, "{p:?}");
        assert_eq!(&p[1..], &[30, 40]);
        // Far away nothing changes.
        assert_eq!(at(10, 10), &[20, 30, 40]);
    }

    fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    fn test_frame(w: u32, h: u32) -> Vec<u8> {
        let mut frame: Vec<u8> = (0..w * h).flat_map(|i| [(i % 61) as u8, (i % 53) as u8, 40, 255]).collect();
        for y in 0..h {
            for x in 0..w {
                let p = &mut frame[((y * w + x) * 4) as usize..][..4];
                if (100..112).contains(&y) && (50..400).contains(&x) {
                    p[..3].copy_from_slice(&[255, 255, 255]);
                }
                if (200..230).contains(&y) && (300..600).contains(&x) {
                    let g = 200 + ((x - 300) * 55 / 300) as u8;
                    p[..3].copy_from_slice(&[g, g, 240]);
                }
                // A strip against the border, where GL_CLAMP's black edge shows.
                if x < 6 {
                    p[..3].copy_from_slice(&[240, 250, 230]);
                }
            }
        }
        frame
    }

    /// Each GPU target against the CPU's: the bright pass, the halvings, the blur.
    #[test]
    fn the_gpu_stages_match_the_reference() {
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let (w, h) = (640u32, 360u32);
        let frame = test_frame(w, h);
        let texture = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &frame,
        );
        let mut glow = Glow::new(&device, &queue, 1, None, FORMAT);
        let mut encoder = device.create_command_encoder(&Default::default());
        glow.prepare(&device, &queue, &mut encoder, &texture.create_view(&Default::default()), (w, h));
        queue.submit([encoder.finish()]);
        let cpu = stages(&frame, w as usize, h as usize);
        for (k, (plane, target)) in cpu.iter().zip(&glow.textures).enumerate() {
            let gpu = read_texture(&device, &queue, target, plane.width as u32, plane.height as u32).expect("read back");
            let cpu = to_rgba(plane);
            let (mut worst, mut differ, mut sum) = (0i32, 0usize, 0i64);
            for (a, b) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                for c in 0..3 {
                    let d = b[c] as i32 - a[c] as i32;
                    worst = worst.max(d.abs());
                    differ += (d != 0) as usize;
                    sum += d as i64;
                }
            }
            eprintln!("stage {k} ({}x{}): worst {worst}, {differ} channels differ, net {sum}", plane.width, plane.height);
            // The halving from the GPU's own 512 stage, in integers: a tie (four texels summing to
            // 2 mod 4) is stored at the lower value, everything else at the nearest.
            if k == 1 {
                let big = read_texture(&device, &queue, &glow.textures[0], 512, 512).expect("read back");
                let mut hist = std::collections::BTreeMap::new();
                for y in 0..256usize {
                    for x in 0..256usize {
                        for c in 0..3 {
                            let t = |xx: usize, yy: usize| big[(yy * 512 + xx) * 4 + c] as u32;
                            let s4 = t(2 * x, 2 * y) + t(2 * x + 1, 2 * y) + t(2 * x, 2 * y + 1) + t(2 * x + 1, 2 * y + 1);
                            let g = gpu[(y * 256 + x) * 4 + c] as u32;
                            *hist.entry((s4 % 4, g as i64 - (s4 / 4) as i64)).or_insert(0u32) += 1;
                        }
                    }
                }
                eprintln!("(sum mod 4, gpu - floor(sum/4)) -> count: {hist:?}");
                for (&(rest, step), &n) in &hist {
                    assert_eq!(step, (rest == 3) as i64, "{n} halvings with sum mod 4 = {rest} stored floor + {step}");
                }
            }
            // The blur's seven blends on the GPU land a level off in under 2% of the channels
            // (the blend unit's own precision near a tie); the stages before it agree but for a
            // handful (under 0.1%) that f32 puts on the other side of a rounding.
            let limit = plane.width * plane.height * 3 / if k == 4 { 50 } else { 1000 };
            assert!(worst <= 2 && differ <= limit, "stage {k}: worst {worst}, {differ} channels differ");
        }
    }

    /// The GPU passes against the CPU reference on a frame with saturated and graded strips.
    #[test]
    fn the_gpu_glow_matches_the_reference() {
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let (w, h) = (640u32, 360u32);
        let frame = test_frame(w, h);
        let cpu = reference(&frame, w, h);
        let gpu = apply_rgba(&device, &queue, &frame, w, h).expect("GPU glow");
        let mut worst = 0i32;
        let mut over_one = 0usize;
        for (i, (a, b)) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)).enumerate() {
            for k in 0..3 {
                let d = (a[k] as i32 - b[k] as i32).abs();
                if d > worst {
                    eprintln!("x {} y {} k {k}: frame {} cpu {} gpu {}", i as u32 % w, i as u32 / w, frame[i * 4 + k], a[k], b[k]);
                }
                worst = worst.max(d);
                over_one += (d > 1) as usize;
            }
        }
        // The blur's blends (see the stage test) carried through the composite.
        assert!(worst <= 3 && over_one < (w * h * 3 / 100) as usize, "worst {worst}, {over_one} channels off by more than 1");
        assert_ne!(cpu, frame, "the test frame must glow");
    }
}
