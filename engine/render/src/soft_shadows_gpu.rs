//! What "Soft Shadows" draws on the reference card (the passes soft_shadows.rs lifts: before the volumes
//! after the disc; section 7, "Soft Shadows"):
//!
//! 1. the frame is saved and the colour buffer cleared to (0, 0, 0, 0); the volumes and the darkening
//! disc (blend ONE, ZERO in this mode) then leave the shadow image alone in it: black, its alpha the darkening
//! 2. that image is drawn into a 512 x 512 RGBA8 FBO, one bilinear sample at each target
//! texel's centre under GL_CLAMP
//! 3. the saved frame is drawn back over the screen, texel for texel
//! 4. the 512 x 512 image is blurred into a second 512 x 512 FBO (cleared) by with its last argument 1:
//! seven quads of four taps one texel apart, program 0x256 summing tap times 0.4 x weight in all four channels
//! each quad's result (clamped to 0.. 1) added with glBlendFunc(SRC_ALPHA, ONE), so the alpha grows by the square
//! of each quad's sum
//! 5. the blur is stretched over the screen (GL_LINEAR, GL_CLAMP) with SRC_ALPHA, ONE_MINUS_SRC_ALPHA: the frame
//! darkened by the blurred alpha.
//!
//! [`reference`] is the CPU version the tests pin; [`SoftShadowsGpu`] draws it (src/soft_shadows.wgsl), in the scene's
//! frame (gpu.rs) when the option is on.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::glow::taps;
use crate::soft_shadows::TARGET_SIZE;

pub const WEIGHT_SCALE: f32 = 0.4;

/// The taps draws with its last argument 1: (dx, dy, weight x 0.4), the product as the x87 makes it and
/// stores it (exact in 53 bits, then rounded to a float: the f32 multiply's result).
pub fn soft_taps() -> [(i32, i32, f32); 28] {
    taps().map(|(dx, dy, w)| (dx, dy, WEIGHT_SCALE * w))
}

/// An RGBA image in GL's orientation (row 0 at the bottom), channels as 0 .. 1.
#[derive(Clone)]
struct Plane {
    width: usize,
    height: usize,
    px: Vec<[f32; 4]>,
}

fn mix(a: f32, b: f32, f: f32) -> f32 {
    a * (1.0 - f) + b * f
}

impl Plane {
    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 { [0.0; 4] } else { self.px[y as usize * self.width + x as usize] }
    }

    /// GL_LINEAR at texel-space (u, v) under GL_CLAMP (the coordinate clamped to half a texel past the edge).
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let u = u.clamp(-0.5, self.width as f32 - 0.5);
        let v = v.clamp(-0.5, self.height as f32 - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (self.texel(x0, y0), self.texel(x0 + 1, y0), self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
        std::array::from_fn(|k| mix(mix(a[k], b[k], fx), mix(c[k], d[k], fx), fy))
    }
}

/// A value written to an RGBA8 target: clamped, rounded to 8 bits, an exact tie going down (the GPU's, measured by
/// glow.rs's stage test).
fn store(x: f32) -> f32 {
    let v = x.clamp(0.0, 1.0) * 255.0;
    let below = v.floor();
    let r = if (v - below - 0.5).abs() < 1e-3 { below } else { v.round() };
    r / 255.0
}

/// The source position under target texel (x, y)'s centre.
fn position(src: &Plane, (x, y): (usize, usize), (width, height): (usize, usize)) -> (f32, f32) {
    ((x as f32 + 0.5) * src.width as f32 / width as f32 - 0.5, (y as f32 + 0.5) * src.height as f32 / height as f32 - 0.5)
}

fn from_rgba(rgba: &[u8], width: usize, height: usize) -> Plane {
    let mut px = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = &rgba[(height - 1 - y) * width * 4..][..width * 4];
        px.extend(row.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2], p[3]].map(|v| v as f32 / 255.0)));
    }
    Plane { width, height, px }
}

fn to_rgba(plane: &Plane) -> Vec<u8> {
    let mut out = Vec::with_capacity(plane.width * plane.height * 4);
    for y in (0..plane.height).rev() {
        for c in &plane.px[y * plane.width..][..plane.width] {
            out.extend(c.map(|v| (v * 255.0).round() as u8));
        }
    }
    out
}

/// Steps 2 and 4 on the shadow image (RGBA rows, top first): the 512 x 512 image and its blur, in GL's orientation.
fn stages(mask: &[u8], width: usize, height: usize) -> (Plane, Plane) {
    let image = from_rgba(mask, width, height);
    let n = TARGET_SIZE as usize;
    let mut small = Plane { width: n, height: n, px: Vec::with_capacity(n * n) };
    for y in 0..n {
        for x in 0..n {
            let (u, v) = position(&image, (x, y), (n, n));
            small.px.push(image.sample(u, v).map(store));
        }
    }
    let mut blur = Plane { width: n, height: n, px: vec![[0.0; 4]; n * n] };
    let taps = soft_taps();
    for quad in taps.chunks(4) {
        for y in 0..n {
            for x in 0..n {
                let (bu, bv) = position(&small, (x, y), (n, n));
                let mut sum = [0.0f32; 4];
                for &(dx, dy, w) in quad {
                    let c = small.sample(bu + dx as f32, bv + dy as f32);
                    for k in 0..4 {
                        sum[k] += c[k] * w;
                    }
                }
                // Program 0x256's result as the fixed-point target takes it, blended SRC_ALPHA, ONE in every channel.
                let src = sum.map(|v| v.clamp(0.0, 1.0));
                let dst = &mut blur.px[y * n + x];
                for k in 0..4 {
                    dst[k] = store(dst[k] + src[k] * src[3]);
                }
            }
        }
    }
    (small, blur)
}

/// The 512 x 512 image and its blur of a shadow image (RGBA rows, top first), as RGBA rows, top first.
pub fn reference_stages(mask: &[u8], width: u32, height: u32) -> (Vec<u8>, Vec<u8>) {
    let (small, blur) = stages(mask, width as usize, height as usize);
    (to_rgba(&small), to_rgba(&blur))
}

/// The frame as leaves it: `frame` (the saved frame, RGBA rows top first) with the blur of `mask` (the
/// shadow image the volumes and the disc left) composited SRC_ALPHA, ONE_MINUS_SRC_ALPHA, in every channel.
pub fn reference(frame: &[u8], mask: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let (_, blur) = stages(mask, w, h);
    let mut out = frame.to_vec();
    for y in 0..h {
        for x in 0..w {
            let (u, v) = position(&blur, (x, y), (w, h));
            let s = blur.sample(u, v);
            let px = &mut out[((h - 1 - y) * w + x) * 4..][..4];
            for k in 0..4 {
                let d = px[k] as f32 / 255.0;
                px[k] = (store(s[k] * s[3] + d * (1.0 - s[3])) * 255.0).round() as u8;
            }
        }
    }
    out
}

/// One pass's numbers for src/soft_shadows.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    size: [f32; 4],
    taps: [[f32; 4]; 28],
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The soft shadows' GPU side: the saved frame, the shadow image's copy, the two 512 x 512 targets and the pipelines.
pub struct SoftShadowsGpu {
    layout: wgpu::BindGroupLayout,
    down: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    restore: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    small: wgpu::Texture,
    blurred: wgpu::Texture,
    screen: Option<((u32, u32), wgpu::Texture, wgpu::Texture)>,
    params: [wgpu::Buffer; 3],
    groups: Option<(wgpu::BindGroup, wgpu::BindGroup)>,
}

impl SoftShadowsGpu {
    /// `samples`, `depth` and `target` are those of the pass the restore and the composite draw in (the scene's).
    pub fn new(device: &wgpu::Device, samples: u32, depth: Option<wgpu::TextureFormat>, target: wgpu::TextureFormat) -> SoftShadowsGpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("soft shadows"),
            source: wgpu::ShaderSource::Wgsl(include_str!("soft_shadows.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("soft shadows"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("soft shadows"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let component = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
        use wgpu::BlendFactor as F;
        // glBlendFunc sets the colour's and the alpha's factors alike.
        let both = |src, dst| wgpu::BlendState { color: component(src, dst), alpha: component(src, dst) };
        let pipeline = |label: &str, entry: &str, format: wgpu::TextureFormat, samples: u32, depth: Option<wgpu::TextureFormat>, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_soft"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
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
        let replace = both(F::One, F::Zero);
        let down = pipeline("soft shadows down", "fs_resample", FORMAT, 1, None, replace);
        let blur = pipeline("soft shadows blur", "fs_blur", FORMAT, 1, None, both(F::SrcAlpha, F::One));
        let restore = pipeline("soft shadows restore", "fs_restore", target, samples, depth, replace);
        let composite = pipeline("soft shadows composite", "fs_resample", target, samples, depth, both(F::SrcAlpha, F::OneMinusSrcAlpha));
        let small = target_texture(device, "soft shadows 512", TARGET_SIZE, TARGET_SIZE);
        let blurred = target_texture(device, "soft shadows blur", TARGET_SIZE, TARGET_SIZE);
        let params = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("soft shadows params"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        SoftShadowsGpu { layout, down, blur, restore, composite, small, blurred, screen: None, params, groups: None }
    }

    fn group(&self, device: &wgpu::Device, source: &wgpu::TextureView, params: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("soft shadows"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() },
            ],
        })
    }

    fn screen_textures(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.screen.as_ref().is_none_or(|s| s.0 != size) {
            let saved = target_texture(device, "soft shadows saved frame", size.0, size.1);
            let copy = target_texture(device, "soft shadows image", size.0, size.1);
            self.screen = Some((size, saved, copy));
        }
    }

    /// copy: the single-sampled frame into the saved frame (the caller then clears the colour target).
    pub fn save(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::Texture, size: (u32, u32)) {
        self.screen_textures(device, size);
        if let Some((_, saved, _)) = &self.screen {
            copy(encoder, frame, saved, size);
        }
    }

    /// first half: the shadow image (the single-sampled frame after the disc) copied, drawn into the
    /// 512 x 512 target and blurred into the second; then [`SoftShadowsGpu::composite`] draws the saved frame back and
    /// the blur over it in a pass on the scene's target.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::Texture, size: (u32, u32)) {
        self.screen_textures(device, size);
        let Some((_, saved, image)) = &self.screen else { return };
        copy(encoder, frame, image, size);
        let n = TARGET_SIZE as f32;
        let taps = soft_taps().map(|(dx, dy, w)| [dx as f32, dy as f32, w, 0.0]);
        let all = [
            Params { size: [size.0 as f32, size.1 as f32, n, n], taps },
            Params { size: [n, n, n, n], taps },
            Params { size: [n, n, size.0 as f32, size.1 as f32], taps },
        ];
        for (buffer, p) in self.params.iter().zip(&all) {
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(p));
        }
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let (small, blurred) = (view(&self.small), view(&self.blurred));
        for (pipeline, src, dst, params, quads) in [(&self.down, view(image), &small, &self.params[0], 1), (&self.blur, small.clone(), &blurred, &self.params[1], 7)] {
            let group = self.group(device, &src, params);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("soft shadows"),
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
        // The restore reads the saved frame texel for texel (its params' sizes are not used); the composite the blur.
        self.groups = Some((self.group(device, &view(saved), &self.params[2]), self.group(device, &blurred, &self.params[2])));
    }

    /// The saved frame drawn back (ONE, ZERO) and the blur over it (SRC_ALPHA, ONE_MINUS_SRC_ALPHA), in a pass on the
    /// scene's target (after [`SoftShadowsGpu::prepare`]).
    pub fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some((restore, blur)) = &self.groups {
            pass.set_pipeline(&self.restore);
            pass.set_bind_group(0, restore, &[]);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.composite);
            pass.set_bind_group(0, blur, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    #[cfg(test)]
    fn stage_textures(&self) -> [&wgpu::Texture; 2] {
        [&self.small, &self.blurred]
    }
}

fn target_texture(device: &wgpu::Device, label: &str, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn copy(encoder: &mut wgpu::CommandEncoder, from: &wgpu::Texture, to: &wgpu::Texture, (width, height): (u32, u32)) {
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo { texture: from, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyTextureInfo { texture: to, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

/// The soft shadows over a frame and a shadow image (RGBA rows top first) on the GPU, without a scene (tests, tools).
pub fn apply_rgba(device: &wgpu::Device, queue: &wgpu::Queue, frame: &[u8], mask: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let make = |data: &[u8]| {
        device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("soft shadows input"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            data,
        )
    };
    let (target, shadow) = (make(frame), make(mask));
    let mut soft = SoftShadowsGpu::new(device, 1, None, FORMAT);
    let mut encoder = device.create_command_encoder(&Default::default());
    soft.save(device, &mut encoder, &target, (width, height));
    soft.prepare(device, queue, &mut encoder, &shadow, (width, height));
    {
        let view = target.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("soft shadows composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        soft.composite(&mut pass);
    }
    queue.submit([encoder.finish()]);
    crate::effects::read_back(device, queue, &target, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The weights times 0.4 as floats: the centre 0.67 x 0.4, the corner 0.12 x 0.4; the whole kernel 3.436.
    #[test]
    fn the_taps_are_the_glows_times_point_four() {
        let t = soft_taps();
        assert_eq!(t[12], (0, 0, 0.4f32 * 0.67f32));
        assert_eq!(t[0], (-2, -2, 0.4f32 * 0.12f32));
        assert_eq!(t[25].2 + t[26].2 + t[27].2, 0.0);
        let sum: f32 = t.iter().map(|x| x.2).sum();
        assert!((sum - 3.436).abs() < 1e-4, "{sum}");
        assert_eq!(crate::glow::WEIGHTS.len(), t.len());
    }

    /// A flat shadow of alpha a through the passes, worked by hand: the 512 image keeps a; quad q adds the square of
    /// its sum 0.4 a W_q to the alpha (SRC_ALPHA, ONE), each result stored to 8 bits; the colour stays black.
    /// a = 127/255 (the disc's centre), the quads' weights W_q = 0.91, 1.44, 1.61, 1.79, 1.81, 0.91, 0.12: sums 0.1813,
    /// 0.2869, 0.3207, 0.3566, 0.3606, 0.1813, 0.0239, squares 0.0329, 0.0823, 0.1029, 0.1272, 0.1300, 0.0329, 0.0006;
    /// stored after each: 8, 29, 55, 87, 120, 128, 128.
    #[test]
    fn a_flat_shadow_blurs_to_the_hand_worked_alpha() {
        let (w, h) = (640u32, 360u32);
        let mask: Vec<u8> = (0..w * h).flat_map(|_| [0, 0, 0, 127]).collect();
        let (small, blur) = reference_stages(&mask, w, h);
        let at = |img: &[u8], x: usize, y: usize| img[(y * 512 + x) * 4..][..4].to_vec();
        assert_eq!(at(&small, 256, 256), [0, 0, 0, 127]);
        assert_eq!(at(&blur, 256, 256), [0, 0, 0, 128]);
        // Over a white frame the composite darkens by 128/255: 255 x (1 - 0.50196) = 127.
        let frame: Vec<u8> = (0..w * h).flat_map(|_| [255, 255, 255, 255]).collect();
        let out = reference(&frame, &mask, w, h);
        let p = &out[((180 * w + 320) * 4) as usize..][..3];
        assert_eq!(p, &[127, 127, 127]);
    }

    /// No shadow, no change: a transparent image leaves the frame as it was (the blur is all zero).
    #[test]
    fn no_shadow_leaves_the_frame() {
        let (w, h) = (96u32, 64u32);
        let frame: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, (i % 13) as u8 * 19, 77, 255]).collect();
        let mask = vec![0u8; (w * h * 4) as usize];
        let out = reference(&frame, &mask, w, h);
        assert_eq!(out, frame);
    }

    /// The edges: GL_CLAMP mixes the transparent border into the taps past the image (a tap two texels out at the
    /// edge reads half the border), so a flat shadow's blur is weaker at the 512 image's edge than in its middle; and
    /// the coordinate clamp holds above the top bound and below the bottom one (release mode: the rustc 1.99 clamp
    /// fault fixed in rustc 1.100).
    #[test]
    fn the_border_weakens_the_edge() {
        let (w, h) = (512u32, 512u32);
        let mask: Vec<u8> = (0..w * h).flat_map(|_| [0, 0, 0, 100]).collect();
        let (_, blur) = reference_stages(&mask, w, h);
        let alpha = |x: usize, y: usize| blur[(y * 512 + x) * 4 + 3];
        assert!(alpha(0, 0) < alpha(1, 1) && alpha(1, 1) < alpha(256, 256), "{} {} {}", alpha(0, 0), alpha(1, 1), alpha(256, 256));
        let p = Plane { width: 2, height: 2, px: vec![[1.0; 4]; 4] };
        // Far past either edge the coordinate is held half a texel out: half the border, half the texel.
        assert_eq!(p.sample(500.0, 0.5), [0.5; 4]);
        assert_eq!(p.sample(-500.0, 0.5), [0.5; 4]);
        assert_eq!(p.sample(0.5, 1e9), [0.5; 4]);
        assert_eq!(p.sample(0.5, -1e9), [0.5; 4]);
        assert_eq!(store(7.5), 1.0);
        assert_eq!(store(-3.0), 0.0);
    }

    fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// A frame and a shadow image with a soft-edged disc, a hard block and a strip at the border.
    fn test_images(w: u32, h: u32) -> (Vec<u8>, Vec<u8>) {
        let frame: Vec<u8> = (0..w * h).flat_map(|i| [(i % 199) as u8, ((i / w) % 241) as u8, 180, 255]).collect();
        let mut mask = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - 200.0, y as f32 - 150.0);
                let r = (dx * dx + dy * dy).sqrt();
                let mut a = if r < 90.0 { (127.0 * (1.0 - r / 90.0)) as u8 } else { 0 };
                if (300..380).contains(&x) && (40..90).contains(&y) {
                    a = 255;
                }
                if x < 3 {
                    a = 90;
                }
                mask[((y * w + x) * 4 + 3) as usize] = a;
            }
        }
        (frame, mask)
    }

    /// The GPU's 512 image and blur against the CPU's.
    #[test]
    fn the_gpu_stages_match_the_reference() {
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let (w, h) = (640u32, 360u32);
        let (frame, mask) = test_images(w, h);
        let make = |data: &[u8]| {
            device.create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                data,
            )
        };
        let (target, shadow) = (make(&frame), make(&mask));
        let mut soft = SoftShadowsGpu::new(&device, 1, None, FORMAT);
        let mut encoder = device.create_command_encoder(&Default::default());
        soft.save(&device, &mut encoder, &target, (w, h));
        soft.prepare(&device, &queue, &mut encoder, &shadow, (w, h));
        queue.submit([encoder.finish()]);
        let (small, blur) = reference_stages(&mask, w, h);
        for (k, (cpu, texture)) in [small, blur].iter().zip(soft.stage_textures()).enumerate() {
            let gpu = crate::effects::read_back(&device, &queue, texture, 512, 512).expect("read back");
            let (mut worst, mut differ) = (0i32, 0usize);
            for (a, b) in cpu.iter().zip(&gpu) {
                let d = (*a as i32 - *b as i32).abs();
                worst = worst.max(d);
                differ += (d != 0) as usize;
            }
            eprintln!("stage {k}: worst {worst}, {differ} channels differ");
            // The blends land a level off near a tie in under 2% of the channels (as the glow's do).
            assert!(worst <= 2 && differ <= 512 * 512 * 4 / 50, "stage {k}: worst {worst}, {differ} differ");
        }
    }

    /// The whole composite on the GPU against the CPU.
    #[test]
    fn the_gpu_composite_matches_the_reference() {
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let (w, h) = (640u32, 360u32);
        let (frame, mask) = test_images(w, h);
        let cpu = reference(&frame, &mask, w, h);
        let gpu = apply_rgba(&device, &queue, &frame, &mask, w, h).expect("GPU soft shadows");
        let (mut worst, mut over_one) = (0i32, 0usize);
        for (a, b) in cpu.as_chunks::<4>().0.iter().zip(gpu.as_chunks::<4>().0.iter()) {
            for k in 0..3 {
                let d = (a[k] as i32 - b[k] as i32).abs();
                worst = worst.max(d);
                over_one += (d > 1) as usize;
            }
        }
        eprintln!("composite: worst {worst}, {over_one} channels off by more than 1");
        assert!(worst <= 3 && over_one < (w * h * 3 / 100) as usize, "worst {worst}, {over_one}");
        assert_ne!(cpu, frame, "the test image must darken the frame");
    }
}
